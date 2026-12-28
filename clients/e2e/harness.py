#!/usr/bin/env python3
"""Boot a real Corrosion server for client end-to-end tests.

Runs `cargo build --bin corrosion` before starting the default
`target/debug/corrosion` (pass `--bin` with another path to skip building).
Builds a synthetic library (movies, a series, NFOs, artwork, subtitles),
runs a loopback Live TV provider (M3U, XMLTV, logos, MPEG-TS), starts the
`corrosion` binary with a temporary config, signs in the first
administrator through the loopback bootstrap, creates a PG-capped kid, and
prints one JSON line with everything a client suite needs. It then waits
until stdin closes or it receives SIGTERM, and removes the temporary files.

Usage: harness.py [--bin PATH] [--keep]
"""
import argparse
import http.client
import http.server
import json
import os
import secrets
import shutil
import signal
import socket
import struct
import subprocess
import sys
import tempfile
import threading
import time
import zlib
from datetime import datetime, timedelta, timezone

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
FIXTURES = os.path.join(ROOT, "tests", "fixtures")


def free_port():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def png(width, height, rgb):
    """A solid-color RGBA PNG without any imaging library."""
    def chunk(tag, data):
        body = tag + data
        return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body) & 0xFFFFFFFF)
    row = b"\x00" + bytes(rgb + (255,)) * width
    raw = row * height
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b""))


def write(path, data):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    mode = "wb" if isinstance(data, bytes) else "w"
    with open(path, mode) as f:
        f.write(data)


def xml(tag, fields):
    inner = "".join(f"<{k}>{v}</{k}>" for k, v in fields)
    return f"<{tag}>{inner}</{tag}>\n"


MOVIES = [
    # folder, file fixture, rating, year, genres, color
    ("Harbor Lights (2023)", "h264-aac.mp4", "PG-13", 2023, ["Drama", "Romance"], (40, 80, 160)),
    ("Blue Night (2021)", "hevc-ac3.mp4", "R", 2021, ["Drama", "Thriller"], (20, 20, 90)),
    ("Deep Field (2019)", "h264-dts.mkv", "PG", 2019, ["Drama", "Science Fiction"], (90, 60, 20)),
    # Three chapters: a Nero chpl list plus a QuickTime chapter track, as ffmpeg writes them.
    ("Alpha Rising (2020)", "h264-aac-chapters.mp4", "PG", 2020, ["Action"], (160, 40, 40)),
    ("9 Lives (2017)", "h264-aac.mp4", "G", 2017, ["Family", "Action"], (40, 160, 80)),
]

SERIES = [
    ("Tides", "TV-14", ["Drama"], [(1, 1, "Pilot"), (1, 2, "Undertow"), (2, 1, "Slack Water")]),
    ("Sprouts", "TV-Y", ["Family"], [(1, 1, "Seeds"), (1, 2, "Roots")]),
]


def playback_sample(tmp):
    """A deterministic 720p30 direct-play sample long enough for lifecycle and frame checks."""
    path = os.path.join(tmp, "playback.mp4")
    subprocess.run([
        "ffmpeg", "-v", "error", "-f", "lavfi", "-i", "testsrc2=size=1280x720:rate=30",
        "-f", "lavfi", "-i", "anullsrc=channel_layout=stereo:sample_rate=48000",
        "-t", "120", "-c:v", "libx264", "-preset", "ultrafast", "-threads", "2",
        "-pix_fmt", "yuv420p", "-b:v", "3M", "-c:a", "aac", "-movflags", "+faststart", path,
    ], check=True, timeout=240)
    return path


def build_library(lib, sample=None):
    for folder, fixture, rating, year, genres, color in MOVIES:
        title = folder.rsplit(" (", 1)[0]
        stem = os.path.join(lib, "Movies", folder, folder)
        os.makedirs(os.path.dirname(stem), exist_ok=True)
        if sample:
            os.link(sample, stem + ".mp4")
        else:
            shutil.copyfile(os.path.join(FIXTURES, fixture), stem + os.path.splitext(fixture)[1])
        write(stem + ".nfo", xml("movie", [("title", title), ("year", year), ("premiered", f"{year}-05-01"),
                                           ("mpaa", rating), ("plot", f"{title}: a synthetic film."), ("runtime", 118)]
                                 + [("genre", g) for g in genres]))
        base = os.path.join(lib, "Movies", folder)
        write(os.path.join(base, "poster.png"), png(20, 30, color))
        write(os.path.join(base, "fanart.png"), png(32, 18, color))
        write(os.path.join(base, "logo.png"), png(40, 10, (240, 240, 240)))
        write(stem + ".en.srt", "1\n00:00:01,000 --> 00:00:04,000\nHello from " + title + "\n\n2\n00:00:05,000 --> 00:00:08,000\nSecond <i>cue</i>\n")
    for name, rating, genres, episodes in SERIES:
        base = os.path.join(lib, "Shows", name)
        write(os.path.join(base, "tvshow.nfo"), xml("tvshow", [("title", name), ("mpaa", rating), ("plot", f"{name}, a synthetic series.")]
                                                    + [("genre", g) for g in genres]))
        write(os.path.join(base, "poster.png"), png(20, 30, (70, 70, 70)))
        write(os.path.join(base, "fanart.png"), png(32, 18, (70, 70, 70)))
        for season, number, title in episodes:
            stem = os.path.join(base, f"Season {season:02d}", f"{name} S{season:02d}E{number:02d}")
            os.makedirs(os.path.dirname(stem), exist_ok=True)
            if sample:
                os.link(sample, stem + ".mp4")
            else:
                shutil.copyfile(os.path.join(FIXTURES, "h264-aac.mp4"), stem + ".mp4")
            write(stem + ".nfo", xml("episodedetails", [("title", title), ("season", season), ("episode", number),
                                                        ("plot", f"{title}."), ("runtime", 42)]))


def live_source(tmp):
    """A continuous MPEG-TS for the mock channel. With ffmpeg on the host, two
    minutes of test pattern with one keyframe per second, so players see a real
    timeline; otherwise the eight-second repository fixture, looped."""
    override = os.environ.get("CORROSION_E2E_TS")
    if override:
        with open(override, "rb") as f:
            return f.read()
    ffmpeg = shutil.which("ffmpeg")
    if ffmpeg:
        out = os.path.join(tmp, "pattern.ts")
        cmd = [ffmpeg, "-loglevel", "error", "-f", "lavfi", "-i", "testsrc=size=640x360:rate=25",
               "-f", "lavfi", "-i", "anullsrc=channel_layout=stereo:sample_rate=48000", "-t", "120",
               "-pix_fmt", "yuv420p", "-c:v", "libx264", "-preset", "veryfast", "-tune", "zerolatency", "-g", "25", "-keyint_min", "25",
               "-sc_threshold", "0", "-b:v", "300k", "-c:a", "aac", "-b:a", "64k", "-f", "mpegts", out]
        if subprocess.run(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=120).returncode == 0:
            with open(out, "rb") as f:
                return f.read()
    with open(os.path.join(FIXTURES, "live.ts"), "rb") as f:
        return f.read()


class Provider(http.server.ThreadingHTTPServer):
    daemon_threads = True
    allow_reuse_address = True


def ts_timeline(data):
    """(byte offset, seconds) for every packet that starts a PES with a PTS, plus
    the media duration. Lets the provider release bytes at exactly real time."""
    points = []
    for i in range(0, len(data) - 188, 188):
        p = data[i:i + 188]
        if p[0] != 0x47 or not (p[1] & 0x40):
            continue
        afc = (p[3] >> 4) & 3
        off = 4 + (1 + p[4] if afc & 2 else 0)
        if p[off:off + 3] != b"\x00\x00\x01" or len(p) < off + 14 or not (p[off + 7] & 0x80):
            continue
        b = p[off + 9:off + 14]
        pts = ((b[0] & 0x0e) << 29) | (b[1] << 22) | ((b[2] & 0xfe) << 14) | (b[3] << 7) | (b[4] >> 1)
        points.append((i, pts / 90000))
    if len(points) < 2:
        return [(0, 0.0)], 2.0
    base = min(t for _, t in points)
    points = [(o, t - base) for o, t in points]
    duration = max(t for _, t in points) + 1 / 25
    return points, duration


def make_provider_handler(base, ts_bytes):
    timeline, ts_duration = ts_timeline(ts_bytes)
    now = datetime.now(timezone.utc).replace(second=0, microsecond=0)

    def stamp(d):
        return d.strftime("%Y%m%d%H%M%S +0000")

    programmes = [
        ("news", now - timedelta(hours=1), now + timedelta(hours=1), "Today"),
        ("news", now + timedelta(hours=1), now + timedelta(hours=2), "Late Edition"),
        ("sports", now - timedelta(minutes=30), now + timedelta(minutes=30), "Match Day"),
        ("sports", now + timedelta(minutes=30), now + timedelta(minutes=90), "Highlights"),
    ]
    guide = "<tv>" + "".join(f"<channel id='{c}'><display-name>{n}</display-name></channel>" for c, n in [("news", "News"), ("sports", "Sports Net")])
    guide += "".join(f"<programme channel='{c}' start='{stamp(s)}' stop='{stamp(e)}'><title>{t}</title></programme>" for c, s, e, t in programmes) + "</tv>"
    playlist = ("#EXTM3U\n"
                f'#EXTINF:-1 tvg-id="news" tvg-logo="{base}/logo-news.png",News\n{base}/stream/news\n'
                f'#EXTINF:-1 tvg-id="sports" tvg-logo="{base}/logo-sports.png",Sports Net\n{base}/stream/sports\n')
    logos = {"/logo-news.png": png(64, 64, (200, 60, 60)), "/logo-sports.png": png(128, 32, (60, 160, 60))}

    class Handler(http.server.BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass

        def do_GET(self):
            if self.path == "/list":
                self.reply(200, "audio/x-mpegurl", playlist.encode())
            elif self.path == "/guide":
                self.reply(200, "application/xml", guide.encode())
            elif self.path in logos:
                self.reply(200, "image/png", logos[self.path])
            elif self.path.startswith("/stream/"):
                self.stream()
            else:
                self.reply(404, "text/plain", b"no")

        def do_HEAD(self):
            # Sports Net has a sharper feed.
            found = self.path == "/stream/sports/better"
            self.send_response(200 if found else 404)
            if found:
                self.send_header("X-Quality", "1080p60")
            self.end_headers()

        def reply(self, status, ctype, body):
            self.send_response(status)
            self.send_header("Content-Type", ctype)
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def stream(self):
            # Release each packet no earlier than its own timestamp says, loop after loop.
            self.send_response(200)
            self.send_header("Content-Type", "video/mp2t")
            if self.path == "/stream/sports":
                self.send_header("Link", '<sports/better>; rel="alternate"')
            self.end_headers()
            started = time.monotonic()
            loops = 0
            try:
                while True:
                    cursor = 0
                    for offset, seconds in timeline[1:] + [(len(ts_bytes), ts_duration)]:
                        due = started + loops * ts_duration + seconds
                        delay = due - time.monotonic()
                        if delay > 0:
                            time.sleep(delay)
                        self.wfile.write(ts_bytes[cursor:offset])
                        self.wfile.flush()
                        cursor = offset
                    loops += 1
            except (BrokenPipeError, ConnectionResetError):
                pass

    return Handler


def request(base, method, path, body=None, headers=None):
    conn = http.client.HTTPConnection(base.split("//")[1], timeout=10)
    data = json.dumps(body).encode() if body is not None else None
    h = {"Content-Type": "application/json", "Accept": "application/json", **(headers or {})}
    conn.request(method, path, data, h)
    r = conn.getresponse()
    raw = r.read()
    conn.close()
    return r.status, dict(r.getheaders()), raw


def wait_for(predicate, timeout, what):
    deadline = time.time() + timeout
    while time.time() < deadline:
        try:
            if predicate():
                return
        except (ConnectionRefusedError, OSError, json.JSONDecodeError):
            pass
        time.sleep(0.2)
    sys.exit(f"harness: timed out waiting for {what}")


DEFAULT_BIN = os.path.join(ROOT, "target", "debug", "corrosion")


def find_cargo():
    # Xcode and Android Studio do not inherit the interactive shell PATH.
    candidates = [shutil.which("cargo"), os.path.expanduser("~/.cargo/bin/cargo"), "/opt/homebrew/opt/rustup/bin/cargo"]
    return next((c for c in candidates if c and os.access(c, os.X_OK)), None)


def build_server():
    cargo = find_cargo()
    if not cargo:
        sys.exit("harness: cargo not found; install Rust or pass --bin")
    # Prepend cargo's bin dir so rustup's proxy resolves rustc; send cargo stdout to stderr to keep stdout JSON-only.
    env = dict(os.environ, PATH=os.pathsep.join([os.path.dirname(cargo), os.environ.get("PATH", "")]))
    if subprocess.run([cargo, "build", "--quiet", "--bin", "corrosion"], cwd=ROOT, env=env, stdout=sys.stderr).returncode:
        sys.exit("harness: cargo build failed")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--bin", default=DEFAULT_BIN)
    parser.add_argument("--keep", action="store_true")
    parser.add_argument("--playback-sample", action="store_true")
    args = parser.parse_args()
    if os.path.realpath(args.bin) == os.path.realpath(DEFAULT_BIN):
        build_server()
    if not os.path.exists(args.bin):
        sys.exit(f"harness: no server binary at {args.bin}")

    tmp = tempfile.mkdtemp(prefix="corrosion-e2e-")
    lib = os.path.join(tmp, "library")
    build_library(lib, playback_sample(tmp) if args.playback_sample else None)

    provider_port = free_port()
    provider_base = f"http://127.0.0.1:{provider_port}"
    ts_bytes = live_source(tmp)
    provider = Provider(("127.0.0.1", provider_port), make_provider_handler(provider_base, ts_bytes))
    threading.Thread(target=provider.serve_forever, daemon=True).start()

    port = free_port()
    base = f"http://localhost:{port}"  # the passkey RP ID must be a host name
    api_key = secrets.token_hex(32)
    os.makedirs(os.path.join(tmp, "state"), mode=0o700)
    config = {
        "listen": f"127.0.0.1:{port}",
        "origin": base,
        "state": os.path.join(tmp, "state", "state.json"),
        "api_key": api_key,
        "movies": [os.path.join(lib, "Movies")],
        "shows": [os.path.join(lib, "Shows")],
        "tuner": {"playlists": [provider_base + "/list"], "guides": [provider_base + "/guide"], "mapping": {},
                  "slots": 2, "user_agent": "Corrosion E2E", "deadline_ms": 1000, "idle_ms": 8000,
                  "allow_http_stream_redirects": False},
        "oidc": None,
    }
    config_path = os.path.join(tmp, "config.json")
    write(config_path, json.dumps(config))
    os.chmod(config_path, 0o600)
    log_path = os.path.join(tmp, "requests.jsonl")
    log = open(log_path, "wb")
    server = subprocess.Popen([args.bin, config_path], stdout=subprocess.DEVNULL, stderr=log)

    def cleanup(*_):
        server.terminate()
        try:
            server.wait(5)
        except subprocess.TimeoutExpired:
            server.kill()
        provider.shutdown()
        log.close()
        if not args.keep:
            shutil.rmtree(tmp, ignore_errors=True)
        sys.exit(0)

    signal.signal(signal.SIGTERM, cleanup)
    signal.signal(signal.SIGINT, cleanup)

    wait_for(lambda: request(base, "GET", "/health")[0] == 200, 20, "health")
    wait_for(lambda: json.loads(request(base, "GET", "/health")[2])["scanning"] is False, 60, "library scan")

    status, headers, body = request(base, "POST", "/auth/bootstrap", {}, {"X-Emby-Token": api_key})
    if status not in (200, 204):
        sys.exit(f"harness: bootstrap failed with {status}: {body[:200]!r}")
    cookie = headers.get("Set-Cookie", headers.get("set-cookie", "")).split(";")[0]
    if not cookie:
        sys.exit("harness: bootstrap set no cookie")
    auth = {"Cookie": cookie}

    status, _, body = request(base, "POST", "/account/users", {"Username": "Junior", "MaxParentalRatingScore": 10}, auth)
    if status not in (200, 204):
        sys.exit(f"harness: kid user failed with {status}: {body[:200]!r}")
    _, _, body = request(base, "GET", "/account", None, auth)
    account = json.loads(body)
    users = {u["Name"]: u["Id"] for u in account["Users"]}

    wait_for(lambda: len(json.loads(request(base, "GET", "/LiveTv/Channels", None, auth)[2])["Items"]) == 2, 30, "live channels")
    wait_for(lambda: len(json.loads(request(base, "GET", "/LiveTv/Programs?IsAiring=true", None, auth)[2])["Items"]) == 2, 30, "guide")

    print(json.dumps({
        "baseURL": base,
        "apiKey": api_key,
        "cookie": cookie,
        "adminId": users["admin"],
        "adminName": "admin",
        "kidId": users["Junior"],
        "kidName": "Junior",
        "requestsLog": log_path,
        "tempDir": tmp,
        "provider": provider_base,
        "titles": {"movies": [m[0].rsplit(" (", 1)[0] for m in MOVIES], "series": [s[0] for s in SERIES]},
    }), flush=True)

    # Stay up until the test process closes our stdin or sends SIGTERM.
    try:
        sys.stdin.read()
    except KeyboardInterrupt:
        pass
    cleanup()


if __name__ == "__main__":
    main()
