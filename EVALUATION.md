# Agent evaluation and setup checklist

Execute these steps in order when asked to evaluate or deploy Corrosion. Assume the operator provides full SSH access to the target host.

## 1. State the hard limit and scope

State up front before inspecting any host:
- **Zero VOD transcoding and zero on-the-fly remuxing.** Clients must decode stored container and codecs directly; incompatible profiles return `NoCompatibleStream`.
- Incompatible files require a one-time off-peak ingest remux at idle priority, or leaving Jellyfin running beside Corrosion for runtime conversion.

Confirm with the operator:
1. Target TV apps, mobile apps, and browsers.
2. Existing Jellyfin deployment vs greenfield setup.
3. SSH connection details and authorization for read-only inspection.

## 2. Audit compatibility over SSH (read-only)

Read [FEATURES.md](FEATURES.md) and [docs/HOW-TO-USE.md](docs/HOW-TO-USE.md). Run all audit commands directly over SSH in read-only mode. Never print, commit, or log secrets, tokens, API keys, passwords, or IPTV M3U/EPG/stream URLs.

### Existing Jellyfin host
- Leave Jellyfin running untouched.
- Run the read-only WAL-checkpointed `jellyfin.db` inventory, 30-day `FFmpeg.*.log` scan, `ffprobe` codec audit, detailed DB queries, and proxy traffic matching from [docs/HOW-TO-USE.md](docs/HOW-TO-USE.md#1-audit-playback-over-ssh).

### Greenfield host (no Jellyfin)
Verify these requirements before running [Codec audit](docs/HOW-TO-USE.md#codec-audit):
1. **Local metadata & ratings:** Corrosion never scrapes TMDB/TVDB. Verify or plan `.nfo` (with `<mpaa>`) and sidecar artwork via tinyMediaManager, Radarr, or Sonarr. Any parental rating cap hides unrated titles and returns `403` on Live TV.
2. **HTTPS hostname for passkeys:** Web sign-in is passkey-only; WebAuthn rejects bare LAN IPs. Select a zero-open-port option from [docs/HOW-TO-USE.md](docs/HOW-TO-USE.md#https-on-a-private-lan-zero-open-ports) (own domain + DNS-01 via Caddy/nginx, or Tailscale HTTPS via `tailscale cert`/Caddy — never raw `tailscale serve` to loopback) before registering passkeys.
3. **Clients:** Embedded Web UI or Jellyfin-compatible TV apps (Swiftfin, Infuse, Neptune).

### Compatibility report and remux plan
- Estimate direct-play vs `NoCompatibleStream` percentages **per device** (TV apps and browsers separately). Mark unproven items `unknown`; never guess.
- Evaluate subtitles, API routes, Live TV (`MPEG-TS` or unencrypted HLS with TS segments), and auth separately.
- For incompatible files (MKV, `hev1` HEVC, DTS/TrueHD, surround without stereo AAC), plan an ingest remux using `remux-direct-play.sh` from [docs/HOW-TO-USE.md](docs/HOW-TO-USE.md#preparing-a-direct-play-library-optional-ingest-remux):
  - `-c:v copy`, `-tag:v hvc1` for HEVC, `-movflags +faststart` within size cap.
  - Keep `aac`/`ac3`/`eac3` or convert surround to E-AC-3 640k; ensure AAC 2.0 192k for browsers.
  - Extract text subtitles to `.srt`; flag PGS bitmap tracks for OCR/replacement.
  - Run under `nice -n 19` + `ionice -c 3`, dry-run first on a staged pilot copy (never in place on an active Jellyfin library), archive originals, never delete originals before verifying playback on every target device.
  - Note: remuxing cannot add missing hardware video decoders (e.g., HEVC on non-HEVC browsers/devices).

## 3. In-scope fixes vs larger gaps

- For small in-scope Rust gaps, follow [CONTRIBUTING.md](CONTRIBUTING.md): add a failing offline synthetic test, patch, and run the full Cargo feature matrix.
- Document out-of-scope or larger gaps explicitly and keep Jellyfin (or another client) as fallback.

## 4. Minimize Cargo features

Start from `--no-default-features` and enable only required islands:
- Omit `live-tv` if Live TV is unused.
- Omit `oidc` if passkeys cover browser auth.
- Add `jellyfin-import` only for an approved one-time snapshot import; rebuild without it afterward.

## 5. Gate all host mutations on approval

Obtain explicit operator approval before installing binaries, writing configs, modifying proxy rules, starting services, or remuxing files over SSH:
- Keep config and state private (`0600`) and media read-only.
- Leave Jellyfin untouched on its existing port/origin; place Corrosion on a separate port and HTTPS origin.
- Pilot on one device first (browse, seek, subtitles, resume, parental caps, `requests.jsonl` audit).
- Report exact build command, verification results, remaining gaps, and rollback steps.
