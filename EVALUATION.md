# Corrosion evaluation guidance

Guidance for agents evaluating Corrosion fit before deployment. Pair with [FEATURES.md](FEATURES.md) for capability boundaries and [docs/HOW-TO-USE.md](docs/HOW-TO-USE.md) once approved for setup.

## Hard limit

- **Zero VOD transcoding and zero on-the-fly remuxing.** Clients must decode stored container and codecs directly; mismatches return `NoCompatibleStream`.
- Incompatible files require a one-time off-peak ingest remux ([remux guidance](docs/HOW-TO-USE.md#preparing-a-direct-play-library-optional-ingest-remux)) or keeping Jellyfin/Plex running side-by-side.
- Never print, commit, or log secrets, API keys, tokens, cookies, passwords, or IPTV M3U/EPG/stream URLs.

## Initial triage

Establish context before touching any host:
- **Migration source:** Jellyfin migrator, Plex migrator, or greenfield (no server yet).
- **Clients:** Target TV apps (Infuse, Swiftfin, Neptune, Roku, Android TV, Channels, TellyFlip, Moonfin), mobile apps, and browsers.
- **Optional islands:** Whether Live TV or OIDC SSO are needed.

## Greenfield planning (no existing server)

No SSH audit applies before hardware/media exist. Align on upfront prerequisites, then hand off to [docs/HOW-TO-USE.md](docs/HOW-TO-USE.md) (skipping import):
- **Media profile:** Plan ingest for MP4 with H.264 or `hvc1`-tagged HEVC, compatible audio (`aac`/`ac3`/`eac3` plus stereo AAC for browsers), and external `.srt`/`.vtt` subtitles.
- **Local metadata:** Corrosion never scrapes TMDB/TVDB. Plan `.nfo` (including `<mpaa>` tags) and sidecar artwork via Sonarr, Radarr, or tinyMediaManager (`Movies/Film/{Film.mp4,Film.nfo,poster.jpg}`; `Shows/Series/{tvshow.nfo,poster.jpg,Season 1/S01E01.{mp4,nfo}}`). Any parental rating cap hides unrated titles and returns `403` on Live TV.
- **Passkey origin:** Web sign-in is passkey-only; WebAuthn rejects bare LAN IPs. Pick a trusted LAN HTTPS hostname ([LAN HTTPS options](docs/HOW-TO-USE.md#https-on-a-private-lan-zero-open-ports)) before registering passkeys.
- **Minimal build:** Start from `--no-default-features`; add `live-tv` or `oidc` only if needed.

## Migrator audit over SSH (Jellyfin or Plex)

Assume the operator provides full SSH access to the existing media host. Keep all inspection read-only and leave the existing server untouched.

### Media codec distribution (Jellyfin and Plex)

Probe media roots with `ffprobe` (sample a small subfolder first on slow NAS storage); output counts by container, video/audio codecs, and audio channels without printing paths or filenames:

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

`unknown` counts failed probes; empty output indicates path, permission, or missing-tool issues.

### Jellyfin host audit

- **SQLite snapshot:** Never query an active WAL DB directly. Use a consistent backup or `sqlite3 <live_db> ".backup '/audit/jellyfin.db'"` (remove `/audit` after). Fail closed if `-wal` is non-empty; check schema columns (adapt rating field if needed) and inspect inventory/caps/features:

```sh
test ! -s /audit/jellyfin.db-wal && sqlite3 -readonly -bail /audit/jellyfin.db <<'SQL'
PRAGMA query_only=ON;
SELECT m.name, group_concat(p.name) FROM sqlite_schema m JOIN pragma_table_info(m.name) p
  WHERE m.type='table' AND m.name IN ('Users','Devices','ActivityLogs','UserData','TrickplayInfos','MediaSegments','BaseItems') GROUP BY m.name;
SELECT rowid, LastActivityDate, MaxParentalRatingScore FROM Users ORDER BY LastActivityDate DESC;
SELECT u.rowid, count(*), max(d.DateLastActivity) FROM Devices d JOIN Users u ON d.UserId=u.Id GROUP BY u.rowid;
SELECT u.rowid, a.Type, count(*), max(a.DateCreated) FROM ActivityLogs a JOIN Users u ON a.UserId=u.Id GROUP BY u.rowid,a.Type;
SELECT u.rowid, sum(s.Played), sum(s.PlaybackPositionTicks>0), sum(s.IsFavorite) FROM UserData s JOIN Users u ON s.UserId=u.Id GROUP BY u.rowid;
SELECT Type, count(*) FROM BaseItems GROUP BY Type;
SELECT 'trickplay', count(*) FROM TrickplayInfos;
SELECT 'segments', count(*) FROM MediaSegments;
SQL
```

- **30-day FFmpeg logs:** Count recent `FFmpeg.*.log` files by mode (`encode` vs `copy` vs `unknown`); treat as a first signal only (includes subtitle burn and Live TV; absent logs do not prove direct play):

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

- **Proxy traffic correlation:** Filter reverse-proxy logs by Jellyfin vhost and 30-day UTC window; strip queries/fragments and normalize IDs in memory; compare `/Videos/{id}/stream` (incl. `206`) bytes against HLS bytes; separate Live TV routes (`/LiveTv/*`, `/LiveStreams/*`); correlate `FFmpeg.*.log` windows to devices. Note direct LAN `:8096` bypass or short log rotation as `unknown`.

### Plex host audit

- Inspect read-only copies/snapshots of `com.plexapp.plugins.library.db` and recent Plex Media Server logs for active client apps, video vs audio transcode frequency, managed-user rating restrictions, and DVR/Live TV usage.
- Flag migration deltas up front: `jellyfin-import` is Jellyfin-only (Plex users and watch state start fresh), and Plex libraries need external `.nfo` (with `<mpaa>`) + sidecar artwork generated via Sonarr, Radarr, or tinyMediaManager.

## Verdict and approval gate

Compare findings against [FEATURES.md](FEATURES.md) and report:
- **Per-device compatibility:** Direct-play vs `NoCompatibleStream` estimates for TV apps and browsers separately; mark unproven items `unknown` (never fabricate numbers). Evaluate subtitles, API routes, Live TV (`MPEG-TS` or unencrypted HLS with TS segments), and auth separately.
- **Minimal Cargo features:** Start from `--no-default-features`; include `live-tv` or `oidc` only if evidenced, and `jellyfin-import` only for a one-shot Jellyfin migration (rebuild without it afterward).
- **Prep vs fallback:** Distinguish files fixable via off-peak ingest remux (MKV, `hev1` HEVC, DTS/TrueHD, surround without stereo AAC — never adding missing hardware video decoders), small in-scope Rust fixes ([CONTRIBUTING.md](CONTRIBUTING.md): failing synthetic test → minimal patch → Cargo feature matrix), and out-of-scope/transcode needs left on side-by-side Jellyfin/Plex.
- **Mutation gate:** Obtain explicit operator approval before installing binaries, writing configs, editing proxy rules, remuxing files, or starting services via [docs/HOW-TO-USE.md](docs/HOW-TO-USE.md). Pilot on one device beside the existing server so rollback is pointing that client back.
