# Corrosion setup and operations guidance

Guidance for agents deploying and operating Corrosion over operator-provided SSH after evaluation ([EVALUATION.md](../EVALUATION.md)). Obtain explicit operator approval before modifying live services, configs, proxy rules, or media files. Never print, commit, or log secrets or provider URLs.

## Build and configuration

Either install a verified static release binary (`corrosion-linux-x86_64-musl` or `corrosion-core-linux-x86_64-musl`, checked against `SHA256SUMS.txt`), or build static Linux `x86_64-unknown-linux-musl` from source (Linux needs Rust + C compiler + `musl-tools`; macOS cross-build in [CONTRIBUTING.md](../CONTRIBUTING.md#cross-build-and-measurements)):

```sh
rustup target add x86_64-unknown-linux-musl
export CARGO_BUILD_TARGET=x86_64-unknown-linux-musl
```

| Capability | Command |
|---|---|
| Core only | `cargo build --release --locked --no-default-features` |
| Core + Live TV | `cargo build --release --locked --no-default-features --features live-tv` |
| Core + OIDC | `cargo build --release --locked --no-default-features --features oidc` |
| Core + one-time import | `cargo build --release --locked --no-default-features --features jellyfin-import` |
| Core + Live TV + OIDC | `cargo build --release --locked --no-default-features --features live-tv,oidc` |
| All islands | `cargo build --release --locked` |

Append `,jellyfin-import` only for the one-shot import, then rebuild/redeploy without it. Local debug build: `unset CARGO_BUILD_TARGET && cargo build --locked` (`BIN=target/debug/corrosion`; Homebrew: prepend `/opt/homebrew/opt/rustup/bin`).

### Configuration invariants

- Single JSON file (`0600`, dir `umask 077`); zero environment variable overrides.
- Service account needs private writable state dir and read-only media access. Corrosion writes `state.json`, `state.json.library`, and `state.json.meta` as `0600` alongside `thumb-cache/` and `artwork/`.
- Generate `api_key` with ≥32 random bytes privately (never echo to shell history or logs).
- Set `origin` explicitly to the final public HTTPS URL (no trailing slash). Its host becomes the WebAuthn `rpId`; changing it invalidates existing passkeys (fallback default: `https://tv.example.com`).
- Core builds omit `tuner` and `oidc` (or leave inactive).
- `live-tv`: private M3U URLs in `playlists`, prioritized XMLTV URLs in `guides` (gzip/DOCTYPE supported; caps 1 GiB decoded, 512 MiB wire), `tvg-id` → XMLTV channel ID in `mapping` (`group-title` → guide category), shared `slots` (runtime override via `POST /account/tuner`). Keep `allow_http_stream_redirects: false` unless provider HTTPS stream URLs redirect to HTTP edges (playlists/guides never downgrade).
- `oidc`: replace `null` with object below, register `<origin>/auth/oidc/callback` at IdP, map verified `sub` → Corrosion user ID, restart.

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

```json
{"issuer":"<issuer HTTPS URL>","client_id":"corrosion","client_secret":null,"subjects":{"example-subject":"local-user-id"}}
```

## Preparing a direct-play library (optional ingest remux)

Target profile:
- `.mp4` with `-movflags +faststart` (files ≤8 GiB by default).
- Video copied (`-c:v copy`), HEVC tagged `-tag:v hvc1`, no tag on H.264, skip AV1.
- Copy `aac`/`ac3`/`eac3`; convert `dts`/`truehd`/`flac`/`pcm*`/`mlp`/`opus`/`vorbis` to E-AC-3 640k; append AAC 2.0 192k if no AAC track exists (`PlaybackInfo` picks first matching track).
- Extract first text subtitle (`subrip`/`ass`/`ssa`/`webvtt`/`mov_text`) to sidecar `.srt` (converted to WebVTT on request); omit PGS bitmap tracks (OCR or replace externally).
- Never run in place on an active Jellyfin/Plex library during a side-by-side trial (`.mkv` → `.mp4` breaks existing server paths/watch state); stage a pilot copy first. Retain archived originals until verified on every device.

`remux-direct-play.sh` (`shellcheck`-clean; re-execs under `nice -n 19` + `ionice -c 3`; dry run by default, `APPLY=1` writes; stages to hidden `.remux.*.mp4` ignored by Corrosion scanner; verifies video stream + duration; archives originals under `$ARCHIVE_DIR/<abs_dir>/<base>` failing closed on collision; never runs `rm` on originals):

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

```sh
./remux-direct-play.sh /srv/staging/Movies/*/*.mkv
APPLY=1 ARCHIVE_DIR=/srv/archive ./remux-direct-play.sh /srv/staging/Movies/*/*.mkv
```

Automate ongoing ingest via Radarr/Sonarr post-import hooks or Tdarr/FileFlows/Unmanic.

## Jellyfin import and service runtime

Skip import for greenfield and Plex installs. Import requires `jellyfin-import`.

- **One-shot user/watch-state import:** Stop Corrosion, back up state, keep absolute `movies`/`shows` paths identical to Jellyfin, use a checkpointed WAL snapshot (`/audit/jellyfin.db`, empty `-wal`) with `Users(Id,Username,MaxParentalRatingScore)`, `UserData(UserId,ItemId,Played,PlaybackPositionTicks,IsFavorite)`, and `BaseItems(Id,Path,Type)`:

```sh
"$BIN" "$CFG" import /audit/jellyfin.db
```

  - Opens DB read-only; fails if rating column is absent. Matches by type/path, merges played/favorite across `CustomDataKey`, keeps furthest resume tick, skips disabled accounts, denies Live TV for restricted accounts, and runs metadata/artwork import automatically.
  - Cross-check reported counters (`skipped`, `skipped_disabled`, `live_tv_restricted`, `folder_restricted`, `preference_restricted`, `meta_items`, `artwork_copied`, `artwork_missing`) against audit.
- **Repeatable metadata/artwork import:** Writes `<state>.meta` and `<state_dir>/artwork` (`0700`) without touching `state.json` (safe while running; applied on next scan). Omit `METADATA_DIR` if `jellyfin.db` sits beside `metadata`. Missing/symlinked/>25 MiB/out-of-root images count in `artwork_missing`; zero matches preserve existing `.meta`; WAL DB in read-only dir opens immutable (refuses non-empty `-wal`):

```sh
"$BIN" "$CFG" import-metadata /audit/jellyfin.db /audit/metadata
```

- **Run & supervise:**

```sh
"$BIN" "$CFG" 2>>"$HOME/.config/corrosion/requests.jsonl"
```

  - Serves immediately from saved `state.json.library` while scanning in background (`GET /health` reports `{"healthy":true,"scanning":true}` until done); refreshes tuners every 4h when playlists exist.
  - Supervise via `systemd` on approved hosts; leave `MemoryHigh=`/`MemoryMax=` unset by default (if capped on a shared host, size for full scan + Live TV viewers and verify zero OOM kills via `systemctl status`).

## HTTPS on a private LAN (zero open ports)

Keep existing Jellyfin/Plex on its own port/hostname; give Corrosion a separate loopback port and trusted HTTPS origin. WebAuthn rejects bare LAN IPs and bypassed self-signed certs.

- **Own domain + DNS-01 (household default, no VPN on clients):** Split-DNS `A` record (`tv.example.com` → LAN IP) in router/Pi-hole/AdGuard Home (or public DNS if RFC1918 allowed). Terminate TLS with Caddy + DNS plugin (zone-scoped token) or Certbot DNS plugin + nginx:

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

- **Tailscale HTTPS ($0 domain cost; requires Tailscale on every client):** Enable MagicDNS + HTTPS Certificates, set `origin` to `https://<node>.<tailnet>.ts.net`, terminate TLS in nginx (`tailscale cert <fqdn>` + renewal timer before 90d expiry) or Caddy (`tailscaled` cert integration, no `tls` block). **Never point `tailscale serve` directly at `127.0.0.1:8097`** — it omits `X-Corrosion-Public: 1` and `X-Real-IP`, exposing loopback-only endpoints to tailnet peers.

### Reverse proxy invariants (nginx reference)

- `access_log off;` (protects HLS `LiveStreamId` query capability; rely on sanitized `requests.jsonl`).
- Set `X-Corrosion-Public: 1` (blocks `api_key` and `/auth/bootstrap` from proxy traffic) and `X-Real-IP` (trusted only from loopback with `X-Corrosion-Public` for rate limiting `/auth/` and `/QuickConnect/Initiate`).
- `proxy_buffering off;` (or Caddy `flush_interval -1`) for Live TV.
- Gzip JSON/JS/CSS/SVG; disable gzip on `/auth/` and `/QuickConnect/`. Validate (`nginx -t` / `caddy validate`) before reloading with approval.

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

## Auth bootstrap, devices, and pilot verification

- **First admin passkey:** `/auth/bootstrap` and `POST /auth/setup-code` are loopback-only and close permanently once the admin passkey exists. HTTPS sets `__Host-session` (30d idle TTL). Mint a one-time setup code (`XXXXX-XXXXX`, 24h TTL, 5 attempts, digest-stored) offline before start or online via loopback `API_KEY`, then have operator register at `https://<origin>/#setup`:

```sh
# offline (refuses if server is listening)
"$BIN" "$CFG" setup-code
# online (loopback)
curl -fsS -X POST http://127.0.0.1:8097/auth/setup-code -H "X-Emby-Token: $API_KEY"
```

  - Alternative loopback invite (admin `Id` is always `fe33aa1c45244eff8b212fe6dbd319cb`; confirm via `GET /Users/Me`; single-use, 15m TTL):

```sh
curl -fsS -X POST http://127.0.0.1:8097/account/invites \
  -H "X-Emby-Token: $API_KEY" -H 'Content-Type: application/json' \
  -d '{"user_id":"fe33aa1c45244eff8b212fe6dbd319cb"}'
```

- **User invites:** Admin `POST /account/invites` (`{"user_id":"<id>"}`) returns token + relative `/#invite=<token>` once; `GET /account/invites` lists; `DELETE /account/invites/{id}` revokes. Single-use, 15m TTL or cleared on restart, max 128 active; browser strips fragment and posts token in body only.
- **TV pairing:**
  - Quick Connect: preview via `GET /account/quickconnect/{code}` (10 previews/min and 10 failed approvals/min per user ID, persistent across sign-ins); approve via `POST /QuickConnect/Authorize?Code={code}` (admins may set `{"user_id":"<id>"}`; user lookup via `GET /account/users?q=&limit=&offset=`, scales past 1,000 users).
  - App passwords (non-Quick-Connect clients): 4×4 groups excluding `0,O,1,I,L`, exact uppercase + hyphens, native Jellyfin auth only. Inspect via `GET /account/devices` and admin `GET /Sessions`. Deleting a session disconnects one client; deleting an app password immediately revokes all its sessions and Live TV leases.
- **Pilot verification & rollback:** Verify `GET /health` over HTTPS, pair one pilot TV, test browse, seek, subtitles, resume, parental caps, Search typo tolerance, D-pad A–Z jump, and Live TV (if enabled). Audit telemetry over SSH for unexpected `404` or non-null `reason`:

```sh
LOG="$HOME/.config/corrosion/requests.jsonl"
jq -Rr 'fromjson? | select(.status == 404 or .reason != null) |
  [.client,.version,.method,.route,.status,.reason] | @tsv' "$LOG" | sort | uniq -c
```

  - Unknown client labels normalize to `other` or `{id}`. Reproduce confirmed gaps offline per [CONTRIBUTING.md](../CONTRIBUTING.md). Migrate further devices only after pilot passes. Rollback: point pilot device back to Jellyfin/Plex (watch state does not sync post-import).
