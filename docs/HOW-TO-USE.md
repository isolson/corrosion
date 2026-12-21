# Agent evaluation and setup runbook

**Hard limit:** Corrosion never transcodes VOD video/audio and never remuxes on the fly. Every client must decode stored container and codecs directly. Keep Jellyfin running alongside Corrosion for any device requiring runtime conversion.

**Execution model:** Assume the operator provides full SSH access (host, user, elevation) to inspect, evaluate, deploy, and configure the target system.
- Run Section 1 read-only over SSH first. Report per-device direct-play estimates, gaps, feature selection, and remux/deployment plan.
- Obtain operator approval before mutating live services, configs, proxy rules, or media files.
- Never print, commit, or log secrets, API keys, tokens, cookies, passwords, or IPTV M3U/EPG/stream URLs.

## 1. Audit playback over SSH

Connect to the target host over SSH and run read-only diagnostics:
- **Existing Jellyfin host:** Leave Jellyfin untouched. Run Jellyfin snapshot audit, 30-day FFmpeg log audit, codec audit, detailed DB queries, and traffic correlation below.
- **Greenfield host (no Jellyfin):** Check [greenfield prerequisites](#starting-without-jellyfin-greenfield), then run [Codec audit](#codec-audit).

### Jellyfin snapshot and 30-day FFmpeg audit

Never copy or query an active SQLite DB with an uncheckpointed `-wal` directly. Use an existing consistent backup or create a consistent snapshot via `sqlite3 <live_jellyfin_db> ".backup '/audit/jellyfin.db'"` (clean up `/audit` after evaluation). Fail closed if `-wal` is non-empty:

```sh
test ! -s /audit/jellyfin.db-wal && sqlite3 -readonly -bail /audit/jellyfin.db <<'SQL'
PRAGMA query_only=ON;
SELECT 'accounts', count(*) FROM Users;
SELECT 'devices', count(*) FROM Devices;
SELECT 'items', count(*) FROM BaseItems;
SQL
```

Scan Jellyfin `FFmpeg.*.log` files modified within the last 30 days on the host (read-only; point at Jellyfin's log dir or copy preserving mtimes):

```sh
python3 - /audit/logs 2>/dev/null <<'PYTHON'
from collections import Counter
from pathlib import Path
import re, sys, time

counts = Counter()
now = time.time()
for log in Path(sys.argv[1]).rglob("FFmpeg.*.log"):
    if not log.is_file() or not 0 <= now - log.stat().st_mtime < 30 * 86400:
        continue
    modes = set()
    with log.open(errors="replace") as lines:
        for line in lines:
            if not re.match(r"\s*Stream #.* -> #", line):
                continue
            if "(copy)" in line:
                modes.add("copy")
            elif re.search(r"\(.* -> .*\)", line):
                modes.add("encode")
    counts["encoded" if "encode" in modes else "copy" if modes else "unknown"] += 1
print(dict(counts))
PYTHON
```

Treat counts as a first signal only (logs include subtitle burn/conversion and Live TV; absent logs do not prove direct play). Confirm UTC window and stream types under [Match traffic to playback](#match-traffic-to-playback).

### Codec audit

Run over SSH on the host holding the media (test a small subfolder first on slow NAS storage). Outputs file counts grouped by container family, stream codecs, and audio channel count without printing filenames or paths:

```sh
python3 - /media 2>/dev/null <<'PYTHON'
from collections import Counter
from pathlib import Path
import json, subprocess, sys

counts = Counter()
for path in Path(sys.argv[1]).rglob("*"):
    if path.suffix.lower() not in {".mp4", ".m4v", ".mov", ".mkv", ".webm", ".avi", ".ts"}:
        continue
    if path.is_symlink() or not path.is_file():
        continue
    result = subprocess.run([
        "ffprobe", "-v", "quiet", "-protocol_whitelist", "file",
        "-show_entries", "format=format_name:stream=codec_type,codec_name,channels",
        "-of", "json", str(path.absolute())
    ], stdout=subprocess.PIPE)
    if result.returncode:
        counts["unknown"] += 1
        continue
    data = json.loads(result.stdout)
    row = [data["format"]["format_name"]]
    for stream in data["streams"]:
        kind = stream.get("codec_type", "unknown")
        codec = stream.get("codec_name", "unknown")
        channels = f'/{stream.get("channels", "?")}ch' if kind == "audio" else ""
        row.append(f"{kind}={codec}{channels}")
    counts[" ".join(row)] += 1
for row, count in counts.most_common():
    print(count, row)
PYTHON
```

- `unknown` = failed `ffprobe`. Empty output = invalid path, permissions, or missing `ffprobe`.
- Estimate direct-play vs `NoCompatibleStream` percentages per target client; verify a real sample on each physical device.

### Starting without Jellyfin (greenfield)

1. **Local metadata:** Corrosion never scrapes TMDB/TVDB. Verify or configure tinyMediaManager, Radarr, or Sonarr to emit `.nfo` + sidecar artwork:
   - Movies: `Movies/Film/{Film.mp4, Film.nfo, poster.jpg}`.
   - Series: `Shows/Series/{tvshow.nfo, poster.jpg}` and `Shows/Series/Season 1/{S01E01.mp4, S01E01.nfo}`.
   - Verify `<mpaa>` tags; any parental rating cap hides unrated titles and returns `403` on Live TV.
2. **HTTPS hostname:** Provision a trusted hostname per [HTTPS on a private LAN](#https-on-a-private-lan-zero-open-ports) and set `origin` before registering passkeys.
3. **Target client:** Use embedded Web UI or Swiftfin/Infuse/Neptune. Run [Codec audit](#codec-audit), then proceed to [Build and configure](#2-build-and-configure) (skip import).

### Detailed Jellyfin audit

1. Confirm target devices, accounts, and 30-day UTC window (record start, end, and any log rotation gaps).
2. Inspect schema first over SSH; adapt column names (e.g., `MaxParentalRatingScore`) to the host's Jellyfin version:

```sh
sqlite3 -readonly /audit/jellyfin.db <<'SQL'
PRAGMA query_only=ON;
SELECT m.name, group_concat(p.name)
FROM sqlite_schema m JOIN pragma_table_info(m.name) p
WHERE m.type='table' AND m.name IN
 ('Users','Devices','ActivityLogs','UserData','TrickplayInfos','MediaSegments','BaseItems')
GROUP BY m.name;
SQL
```

3. Run applicable inventory queries with `sqlite3 -readonly`:

```sql
SELECT rowid, LastActivityDate, MaxParentalRatingScore FROM Users ORDER BY LastActivityDate DESC;
SELECT u.rowid, count(*), max(d.DateLastActivity)
  FROM Devices d JOIN Users u ON d.UserId=u.Id GROUP BY u.rowid;
SELECT u.rowid, a.Type, count(*), max(a.DateCreated)
  FROM ActivityLogs a JOIN Users u ON a.UserId=u.Id GROUP BY u.rowid,a.Type;
SELECT u.rowid, sum(s.Played), sum(s.PlaybackPositionTicks>0), sum(s.IsFavorite)
  FROM UserData s JOIN Users u ON s.UserId=u.Id GROUP BY u.rowid;
SELECT Type,count(*) FROM BaseItems GROUP BY Type;
SELECT count(*) FROM TrickplayInfos;
SELECT count(*) FROM MediaSegments;
```

4. Keep credentials, provider URLs, raw headers, FFmpeg commands, and full DB rows out of emitted reports. Filter timestamped logs to the 30-day UTC window; mark missing evidence `unknown`.

### Match traffic to playback

1. Filter reverse proxy logs on the host by Jellyfin vhost and UTC window; exclude scanners, probes, other hosts, and failed auth.
2. Strip query strings and fragments in memory; normalize item/user/session IDs to placeholders; group by method, route, status, and User-Agent family with request counts and response bytes.
3. Compare successful `/Videos/{id}/stream` bytes (including `206`) against HLS playlist/segment bytes. Separate live channels (`/LiveTv/*`, live playlists, `/LiveStreams/Open`, `/LiveStreams/Close`). HLS alone does not prove transcoding.
4. Correlate each `FFmpeg.*.log` UTC interval, input, and output session against playback events and device records; mark ambiguous matches `unknown`.
5. Classify stream mapping: video encoder = video transcode; video copy + audio encoder = audio conversion; copy both = remux/passthrough; classify live streams separately.
6. Check for direct LAN `:8096` bypass or short log rotation. If additional telemetry is required, get operator approval before changing logging; capture only allowlisted sanitized JSON fields (time, normalized route, method, status, bytes, client family, device alias, version) and discard `Authorization`, cookies, query strings (`api_key`, tokens), bodies, and provider URLs before storage.

### Gap worksheet

Compare every observed client requirement against [FEATURES.md](../FEATURES.md); mark `supported`, `blocked`, or `unknown`:

| Record | Required evidence | Resolution |
|---|---|---|
| Client & version | Device, active routes, methods, status codes | Replay v10/v12 route shapes locally |
| Playback | Container, video, audio, subtitle, FFmpeg mode | Direct play, hardware upgrade, ingest remux, or `NoCompatibleStream` |
| Live TV | TS or HLS, peak slots, channel IDs, guide priority | Map channels; verify fault-tolerance limits |
| Access | Auth method, rating cap, watch counts | Verify per account and device |
| Other features | Observed requests, log gaps | Require, defer, or collect more evidence |

Remuxing changes containers only; it cannot add codec decode support to hardware. For small in-scope Rust fixes, follow [CONTRIBUTING.md](../CONTRIBUTING.md). Keep Jellyfin running for unsupported clients.

### Preparing a direct-play library (optional ingest remux)

Target direct-play profile:
- `.mp4` container + `-movflags +faststart` (files ≤8 GiB by default).
- Video copied (`-c:v copy`, never re-encoded); HEVC tagged `-tag:v hvc1`; omit tag for H.264; skip AV1.
- Copy `aac`/`ac3`/`eac3`; convert `dts`/`truehd`/`flac`/`pcm*`/`mlp`/`opus`/`vorbis` to E-AC-3 640 kbps; append AAC 2.0 192 kbps if no AAC stream exists (`PlaybackInfo` selects first matching audio track).
- Extract first text subtitle (`subrip`/`ass`/`ssa`/`webvtt`/`mov_text`) to sidecar `.srt` (Corrosion converts `.srt` to WebVTT on request). Exclude PGS bitmap subtitles (OCR or replace externally).

**Pilot rule:** Never run in-place on an active Jellyfin library during a side-by-side trial (`.mkv` → `.mp4` breaks Jellyfin paths and watch state). Stage a small copy first.

Deploy as `remux-direct-play.sh` (`shellcheck`-clean; dry-run by default; `APPLY=1` writes; moves originals to `ARCHIVE_DIR`, never deletes):

```sh
#!/usr/bin/env bash
# remux-direct-play.sh FILE...  Remux to a direct-play MP4 with no video re-encode.
# Dry run by default. Set APPLY=1 to write. Originals move under ARCHIVE_DIR, never rm.
set -euo pipefail

APPLY="${APPLY:-0}"
ARCHIVE_DIR="${ARCHIVE_DIR:-/srv/media/.remux-archive}"
FASTSTART_MAX_BYTES="${FASTSTART_MAX_BYTES:-8589934592}" # 8 GiB. faststart rewrites the file once.

# Re-exec at idle CPU and I/O priority so live playback and NAS I/O keep their share.
if [ -z "${REMUX_NICED:-}" ]; then
  export REMUX_NICED=1
  if command -v ionice >/dev/null 2>&1; then exec nice -n 19 ionice -c 3 "$0" "$@"; fi
  exec nice -n 19 "$0" "$@"
fi

log() { printf '%s\n' "$*" >&2; }
probe() { ffprobe -v error -select_streams "$2" -show_entries stream="$3" -of csv=p=0 "$1"; }

remux_one() {
  local in="$1" dir base stem ext out tmp
  dir=$(cd -- "$(dirname -- "$in")" && pwd); base=$(basename -- "$in"); stem="${base%.*}"; ext="${base##*.}"
  out="$dir/$stem.mp4"; tmp="$dir/.remux.$stem.mp4" # dotfiles stay out of the Corrosion scan

  local vcodec vtag
  vcodec=$(probe "$in" v:0 codec_name); vtag=$(probe "$in" v:0 codec_tag_string)
  case "$vcodec" in
    h264|hevc) ;;
    av1) log "SKIP $in: AV1 video. Most TV apps and Safari refuse it."; return 0 ;;
    *) log "SKIP $in: video codec $vcodec is not H.264 or HEVC"; return 0 ;;
  esac
  if [ -e "$out" ] && [ "$out" != "$in" ]; then log "SKIP $in: $out exists"; return 0; fi

  # Audio: copy aac/ac3/eac3, convert other surround to E-AC-3 640k, add AAC 2.0 if none exists.
  local -a args=(-map 0:v:0 -c:v copy)
  [ "$vcodec" = hevc ] && args+=(-tag:v hvc1)
  local acodecs a i=0 has_aac=0 convert=0
  acodecs=$(probe "$in" a codec_name)
  while IFS= read -r a; do
    [ -n "$a" ] || continue
    args+=(-map "0:a:$i")
    case "$a" in
      aac) has_aac=1; args+=("-c:a:$i" copy) ;;
      ac3|eac3) args+=("-c:a:$i" copy) ;;
      dts|truehd|flac|pcm*|mlp|opus|vorbis) convert=1; args+=("-c:a:$i" eac3 "-b:a:$i" 640k) ;;
      *) log "SKIP $in: audio codec $a has no MP4 mapping"; return 0 ;;
    esac
    i=$((i + 1))
  done <<<"$acodecs"
  if [ "$i" -eq 0 ]; then log "SKIP $in: no audio stream"; return 0; fi
  if [ "$has_aac" -eq 0 ]; then args+=(-map 0:a:0 "-c:a:$i" aac "-ac:a:$i" 2 "-b:a:$i" 192k); fi

  # Compliant already: MP4, H.264 or hvc1 HEVC, an AAC track, no audio to convert.
  if [ "$ext" = mp4 ] && [ "$has_aac" -eq 1 ] && [ "$convert" -eq 0 ] \
     && { [ "$vcodec" = h264 ] || [ "$vtag" = hvc1 ]; }; then
    log "OK   $in: already direct-play"; return 0
  fi

  # Subtitles: first text track to a .srt sidecar. Explicit -map keeps bitmap tracks out of the MP4.
  local sidx srt=""
  sidx=$(probe "$in" s codec_name | grep -nE '^(subrip|ass|ssa|webvtt|mov_text)$' | head -n1 | cut -d: -f1 || true)
  if [ -n "$sidx" ] && [ ! -e "$dir/$stem.srt" ]; then srt="$dir/$stem.srt"; fi

  local size
  size=$(stat -c %s -- "$in" 2>/dev/null || stat -f %z -- "$in")
  if [ "$size" -le "$FASTSTART_MAX_BYTES" ]; then
    args+=(-movflags +faststart)
  else
    log "NOTE $in: over FASTSTART_MAX_BYTES. faststart skipped to avoid a second full copy."
  fi

  if [ "$APPLY" != 1 ]; then
    log "PLAN $in -> $out${srt:+ + $srt}"
    log "     ffmpeg -i IN ${args[*]} OUT"
    return 0
  fi

  if ! ffmpeg -nostdin -v error -y -i "$in" "${args[@]}" "$tmp"; then
    rm -f -- "$tmp"; log "FAIL $in: ffmpeg error. Original untouched."; return 1
  fi
  if [ -n "$srt" ]; then
    ffmpeg -nostdin -v error -y -i "$in" -map "0:s:$((sidx - 1))" -c:s srt "$srt" || log "WARN $in: subtitle extract failed"
  fi

  # Verify one video stream and a positive duration.
  local dur
  dur=$(ffprobe -v error -show_entries format=duration -of csv=p=0 "$tmp")
  if [ -z "$(probe "$tmp" v:0 codec_name)" ] || ! awk -v d="$dur" 'BEGIN{exit !(d>0)}'; then
    rm -f -- "$tmp"; log "FAIL $in: output failed verification. Original untouched."; return 1
  fi

  # Archive under the original's absolute path so equal basenames never collide. Fail closed.
  local arch="$ARCHIVE_DIR/${dir#/}/$base"
  if [ -e "$arch" ]; then rm -f -- "$tmp"; log "FAIL $in: $arch exists. Original untouched."; return 1; fi
  mkdir -p -- "$(dirname -- "$arch")"
  if ! mv -- "$in" "$arch"; then rm -f -- "$tmp"; log "FAIL $in: archive move failed. Original untouched."; return 1; fi
  if [ -e "$in" ] || [ -e "$out" ]; then
    log "FAIL $in: target still occupied. Output left at $tmp, original at $arch."; return 1
  fi
  mv -- "$tmp" "$out"
  log "DONE $out"
}

if [ "$#" -eq 0 ]; then log "usage: APPLY=1 $0 FILE..."; exit 64; fi
if ! command -v ffmpeg >/dev/null || ! command -v ffprobe >/dev/null; then log "ffmpeg and ffprobe required"; exit 69; fi
[ "$APPLY" = 1 ] || log "DRY RUN. Set APPLY=1 to write files."
status=0
for f in "$@"; do remux_one "$f" || status=1; done
exit "$status"
```

Script invariants:
- Re-execs under `nice -n 19` + `ionice -c 3`.
- Writes hidden `.remux.*.mp4` (ignored by Corrosion scanner), verifies video stream + positive duration via `ffprobe`, archives original at `$ARCHIVE_DIR/<abs_dir>/<base>` (fail-closed on collision), swaps verified `.mp4` into place.
- Run dry run before `APPLY=1`:

```sh
./remux-direct-play.sh /srv/staging/Movies/*/*.mkv
APPLY=1 ARCHIVE_DIR=/srv/archive ./remux-direct-play.sh /srv/staging/Movies/*/*.mkv
```

- Wire into Radarr/Sonarr post-import hook or Tdarr/FileFlows/Unmanic if automating ingest. Retain archived originals until verified on every client device.

## 2. Build and configure

Obtain operator approval before installing binaries or writing configs on the host.

Either fetch a verified prebuilt static binary from GitHub Releases (`corrosion-linux-x86_64-musl` or `corrosion-core-linux-x86_64-musl`, check `SHA256SUMS.txt`), or build from source (on x86-64 Linux with Rust + C compiler + `musl-tools`; for macOS cross-build see [CONTRIBUTING.md](../CONTRIBUTING.md#cross-build-and-measurements)):

```sh
rustup target add x86_64-unknown-linux-musl
export CARGO_BUILD_TARGET=x86_64-unknown-linux-musl
```

Select the minimal feature build matching the audit (each command overwrites the binary):

| Required features | Command |
|---|---|
| Core only | `cargo build --release --locked --no-default-features` |
| Core + Live TV | `cargo build --release --locked --no-default-features --features live-tv` |
| Core + OIDC | `cargo build --release --locked --no-default-features --features oidc` |
| Core + one-time import | `cargo build --release --locked --no-default-features --features jellyfin-import` |
| Core + Live TV + OIDC | `cargo build --release --locked --no-default-features --features live-tv,oidc` |
| All three islands | `cargo build --release --locked` |

Append `,jellyfin-import` temporarily when migrating from Jellyfin; rebuild/redeploy without it after import completes. For local dev builds: `unset CARGO_BUILD_TARGET && cargo build --locked` (`BIN=target/debug/corrosion`; on Homebrew prepend `/opt/homebrew/opt/rustup/bin`).

Deploy binary to host over SSH and initialize private config (`0600`) and writable state dir (service user gets read-only media access; Corrosion writes `state.json`, `state.json.library`, and `state.json.meta` as `0600` plus `thumb-cache/` and `artwork/`):

```sh
BIN=target/x86_64-unknown-linux-musl/release/corrosion
umask 077
mkdir -p "$HOME/.config/corrosion"
CFG="$HOME/.config/corrosion/server.json"
```

Write `$CFG` (`0600`) with a generated ≥32-byte random `api_key` (never echo the key to logs or shell history):

```json
{
  "listen": "127.0.0.1:8097",
  "origin": "https://tv.example.com",
  "state": "/var/lib/corrosion/state.json",
  "api_key": "",
  "movies": ["/media/Movies"],
  "shows": ["/media/Shows"],
  "tuner": {
    "playlists": [], "guides": [], "mapping": {"station": "guide-id"},
    "slots": 1, "user_agent": "Corrosion", "deadline_ms": 5000, "idle_ms": 18000,
    "allow_http_stream_redirects": false
  },
  "oidc": null
}
```

Configuration rules:
- Single JSON file; zero environment variable overrides.
- Core build: omit `tuner` and `oidc` (or leave inactive).
- `live-tv`: populate private M3U URLs in `playlists`, prioritized XMLTV URLs in `guides` (gzip/DOCTYPE supported; caps 1 GiB decoded, 512 MiB wire), map M3U `tvg-id` → XMLTV channel ID in `mapping` (`group-title` → guide category), set `slots` (overridable later via `POST /account/tuner`). Keep `allow_http_stream_redirects: false` unless provider HTTPS stream URLs redirect to HTTP edges (playlists/guides never downgrade).
- `origin`: final public HTTPS URL without trailing slash. Hostname becomes WebAuthn `rpId`; never change after passkey registration. Always set explicitly (default fallback is `https://tv.example.com`).
- `oidc`: replace `null` with object below, register `<origin>/auth/oidc/callback` with IdP, map verified `sub` → existing Corrosion user ID, and restart:

```json
{"issuer":"<issuer HTTPS URL>","client_id":"corrosion","client_secret":null,"subjects":{"example-subject":"local-user-id"}}
```

## 3. Import once and run

Skip import on greenfield installs. Requires `jellyfin-import`.

1. Stop Corrosion if running; back up existing state. Ensure configured `movies`/`shows` paths match Jellyfin's absolute paths.
2. Verify checkpointed WAL snapshot (`/audit/jellyfin.db`, empty `-wal`) contains `Users(Id,Username,MaxParentalRatingScore)`, `UserData(UserId,ItemId,Played,PlaybackPositionTicks,IsFavorite)`, and `BaseItems(Id,Path,Type)`.
3. Run one-shot import over SSH:

```sh
"$BIN" "$CFG" import /audit/jellyfin.db
```

- Opens DB read-only; fails if rating column is missing. Matches movies, episodes, series, and seasons by type and path; merges played/favorite across `CustomDataKey` and keeps furthest resume tick.
- Verify output counters against audit: `skipped`, `skipped_disabled`, `live_tv_restricted`, `folder_restricted`, `preference_restricted`, `meta_items`, `artwork_copied`, `artwork_missing`. (Accounts without full Live TV/channel/folder access get Live TV denied.)
- Also runs the metadata/artwork import step automatically.
4. Start single instance; recreate device auth and verify parental rating caps before user sign-in.

### Import metadata and artwork

Repeatable command (requires `jellyfin-import`). Writes `<state>.meta` and copies artwork to `<state_dir>/artwork` (`0700`) without modifying `state.json` (safe while server runs; applied on next library scan):

```sh
"$BIN" "$CFG" import-metadata /audit/jellyfin.db /audit/metadata
```

- Omit `METADATA_DIR` if `jellyfin.db` sits in Jellyfin's `data` dir beside `metadata`.
- Imports only items under configured `movies`/`shows`. Missing, symlinked, >25 MiB, or out-of-root artwork increments `artwork_missing`.
- WAL DB in read-only dir opens immutable (refuses non-empty `-wal`). Zero matched items leaves prior `.meta` untouched.

### Start and supervise

```sh
"$BIN" "$CFG" 2>>"$HOME/.config/corrosion/requests.jsonl"
```

- Binds immediately, serves saved `state.json.library`, scans in background (`GET /health` reports `{"healthy":true,"scanning":true}` until done), refreshes tuners every 4h when playlists exist.
- Supervise under `systemd` on approved hosts. Leave `MemoryHigh=`/`MemoryMax=` unset by default; if setting caps on a shared host, size for full library scan + concurrent Live TV viewers and verify zero OOM kills via `systemctl status`.

## 4. Run beside Jellyfin

Leave Jellyfin on its existing port/hostname. Bind Corrosion to a separate loopback port and distinct HTTPS hostname.

### HTTPS on a private LAN (zero open ports)

Passkeys (WebAuthn) require a trusted HTTPS hostname. Bare LAN IPs (`http://192.168.1.50:8097`, `https://192.168.1.50`) and bypassed self-signed certs fail WebAuthn. Set final `origin` in `server.json` before registering any passkey.

#### Option A: Own domain + DNS-01 (recommended for households)

No VPN client required on TVs/phones.
1. Add split-DNS `A` record (`tv.example.com` → LAN IP) in router, Pi-hole, or AdGuard Home (or public DNS if RFC1918 records are allowed).
2. Set `"origin": "https://tv.example.com"` in `server.json`.
3. Configure Caddy with provider DNS module (e.g., `caddy-dns/cloudflare` + zone-scoped `CF_API_TOKEN` with `Zone.Zone:Read`, `Zone.DNS:Edit`):

```caddyfile
tv.example.com {
    tls {
        dns cloudflare {env.CF_API_TOKEN}
    }
    log {
        output discard
    }
    @compressible not path /auth/* /QuickConnect/*
    encode @compressible gzip
    reverse_proxy 127.0.0.1:8097 {
        header_up X-Corrosion-Public 1
        header_up X-Real-IP {remote_host}
        flush_interval -1
    }
}
```

- Or with nginx: issue cert via `certbot certonly --dns-<provider> -d tv.example.com` and attach to the nginx config below.
- Reload proxy only after config validation and operator approval.

#### Option B: Tailscale HTTPS ($0 domain cost)

Requires Tailscale on every client device.
- **Never point `tailscale serve` directly at `http://127.0.0.1:8097`:** omits `X-Corrosion-Public: 1` and `X-Real-IP`, exposing loopback-only endpoints to tailnet peers.
1. Enable MagicDNS and HTTPS Certificates in Tailscale.
2. Set `"origin": "https://tv.example-tailnet.ts.net"` in `server.json`.
3. Terminate TLS in nginx (`tailscale cert <fqdn>` + cron/systemd timer renewal before 90d expiry + reload) or Caddy (remove `tls` block and grant Caddy `tailscaled` cert access). Keep proxy headers, disable access logs, disable compression on `/auth/` and `/QuickConnect/`.

### Proxy rules and nginx configuration

Mandatory proxy invariants:
- `access_log off;` on the Corrosion vhost (protects HLS `LiveStreamId` query capability; rely on sanitized `requests.jsonl`).
- Forward `X-Corrosion-Public: 1` (blocks `api_key` and `/auth/bootstrap` from proxy traffic) and `X-Real-IP` (trusted only from loopback with `X-Corrosion-Public` for rate limiting `/auth/` and `/QuickConnect/Initiate`).
- `proxy_buffering off;` (or Caddy `flush_interval -1`) for Live TV streaming.
- Enable gzip for JSON/JS/CSS/SVG; disable gzip on `/auth/` and `/QuickConnect/` (codes/tokens).

```nginx
# /etc/nginx/snippets/corrosion-proxy.conf
access_log off;
proxy_pass http://127.0.0.1:8097;
proxy_http_version 1.1;
proxy_set_header Host $host;
proxy_set_header X-Forwarded-Proto https;
proxy_set_header X-Corrosion-Public 1;
proxy_set_header X-Real-IP $remote_addr;
proxy_buffering off;
proxy_read_timeout 120s;
```

```nginx
# inside the tv.example.com server block
gzip on;
gzip_min_length 1024;
gzip_types application/json text/javascript application/javascript text/css image/svg+xml;

location ~ ^/(auth|QuickConnect)/ {
    gzip off;
    include snippets/corrosion-proxy.conf;
}
location / {
    include snippets/corrosion-proxy.conf;
}
```

### Register first admin and verify playback

- `/auth/bootstrap` and `POST /auth/setup-code` accept loopback only and close permanently once the first admin passkey exists. HTTPS sets `__Host-session` (30d idle TTL).
1. Validate proxy config (`nginx -t` / `caddy validate`), reload with approval, verify `curl -fsS https://<origin>/health`.
2. Mint a one-time setup code (`XXXXX-XXXXX`, 24h TTL, 5 attempts, digest-stored) over SSH:
   - Offline (before start; refuses if listening):
     ```sh
     "$BIN" "$CFG" setup-code
     ```
   - Online (loopback with `API_KEY` loaded from private config without logging):
     ```sh
     curl -fsS -X POST http://127.0.0.1:8097/auth/setup-code -H "X-Emby-Token: $API_KEY"
     ```
   - Deliver the code and `https://<origin>/#setup` to the operator to register the `admin` passkey (case/hyphens/spaces ignored). Verify sign-out and passkey sign-in as `admin`.
   - Alternative loopback invite (admin `Id` is always `fe33aa1c45244eff8b212fe6dbd319cb`; confirm via `GET /Users/Me`; 15m TTL, single use):
     ```sh
     curl -fsS http://127.0.0.1:8097/Users/Me -H "X-Emby-Token: $API_KEY"
     curl -fsS -X POST http://127.0.0.1:8097/account/invites \
       -H "X-Emby-Token: $API_KEY" -H 'Content-Type: application/json' \
       -d '{"user_id":"fe33aa1c45244eff8b212fe6dbd319cb"}'
     ```
3. Configure users, parental rating caps, and passkey invites (or OIDC subjects). Re-auth legacy sessions lacking sign-in method/password link after upgrades (existing app passwords stay valid).
4. Pair one pilot TV via Quick Connect (`Account → Approve a TV`, 5m TTL) or app password.
5. Verify browse, seek, subtitles, resume, disconnect, Search typo tolerance, D-pad A–Z jump, and (if enabled) Live TV tuning, logos, `Max streams`, and refresh controls.

### User invites

- Create: admin sends `POST /account/invites` with `{"user_id": "<id>"}`. Token and relative `url` (`/#invite=<token>`) return once only.
- Deliver `<origin><url>` privately. Redemption clears URL fragment and submits token in POST body only; existing passkeys stay valid.
- Manage: `GET /account/invites` (list), `DELETE /account/invites/{id}` (revoke). Limits: single-use, 15m TTL or cleared on restart, max 128 active.

### Connect a TV

- Preview: `GET /account/quickconnect/{code}` returns device, app, version, expiry (10 previews/min and 10 failed approvals/min per user ID, persistent across sign-ins).
- Approve: `POST /QuickConnect/Authorize?Code={code}` (admins may pass `{"user_id": "<id>"}` for another profile). User search endpoint: `GET /account/users?q=&limit=&offset=` (UI uses chips ≤8 users, combobox >8, scales past 1,000 users).
- App passwords (non-Quick-Connect clients): create under `Account → Devices & app passwords` with device label; 4×4 groups excluding `0,O,1,I,L`; exact uppercase + hyphens; native Jellyfin auth only.
- Inspect/revoke: `GET /account/devices` (`device_label`, `created_at`, `last_used_at`, `App`, `connected`, `ever_connected`) and admin `GET /Sessions`. Deleting a session disconnects one client; deleting an app password immediately revokes all its sessions and Live TV leases.

### Verify devices and rollback

Inspect `requests.jsonl` over SSH after pilot playback:

```sh
LOG="$HOME/.config/corrosion/requests.jsonl"
jq -Rr 'fromjson? | select(.status == 404 or .reason != null) |
  [.client,.version,.method,.route,.status,.reason] | @tsv' "$LOG" | sort | uniq -c
```

- Investigate every unexpected `404` or non-null `reason` (unknown labels normalize to `other` or `{id}`).
- Reproduce confirmed gaps offline with synthetic fixtures per [CONTRIBUTING.md](../CONTRIBUTING.md).
- Migrate remaining devices only after pilot checks pass.
- **Rollback:** Point client back to Jellyfin (watch state does not sync after import).
