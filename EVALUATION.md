# Evaluate & Set Up Corrosion with Your AI Agent

Follow these steps in order when a user asks you to evaluate or set up Corrosion for their household.

## 1. Explain the hard limit first

Before inspecting any server or files, state this plainly:

- **Corrosion never transcodes VOD video or audio and never remuxes containers on the fly.**
- Every player must decode the file as stored. Incompatible device profiles receive `NoCompatibleStream`.
- Files that do not direct-play can be remuxed once, off-peak, at idle priority — or left on Jellyfin for runtime conversion.
- Ask two questions right away:
  1. Which TV apps, mobile apps, and browsers does the household use?
  2. Do they already run Jellyfin, or are they starting from scratch?

## 2. Audit compatibility (no SSH required)

Read [FEATURES.md](FEATURES.md) and [docs/HOW-TO-USE.md](docs/HOW-TO-USE.md). Always ask for explicit approval before inspecting any server, database, log, or media folder.

### If the user already runs Jellyfin

- Audit a read-only, WAL-checkpointed `jellyfin.db` snapshot, 30 days of `FFmpeg.*.log` files, and media codecs.
- **If you do not have direct access to the Jellyfin host**, give the user the exact read-only SQLite, 30-day FFmpeg log, and zero-filename `ffprobe` commands from [docs/HOW-TO-USE.md](docs/HOW-TO-USE.md#1-audit-the-normal-playback-path-first) so they can run them locally.
- Ask **only for redacted aggregate counts**. Never request filenames, paths, raw logs, URLs, account identifiers, or secrets.

### If the user is starting without Jellyfin (greenfield)

Flag these three requirements before auditing files:

1. **Metadata and parental controls:** Corrosion scans local `.nfo` files and sidecar artwork; it does not scrape TMDB or TVDB. Generate `.nfo` files (including `<mpaa>` ratings) and posters with tinyMediaManager, Radarr, or Sonarr. Any account with a parental rating cap hides unrated titles and is blocked from Live TV (`403`).
2. **HTTPS hostname for passkeys:** Browser sign-in is passkey-only. WebAuthn rejects bare LAN IPs (`http://192.168.x.x` or `https://192.168.x.x`). Offer the zero-open-port options in [docs/HOW-TO-USE.md](docs/HOW-TO-USE.md#https-on-a-private-lan-zero-open-ports): own domain + DNS-01 Let's Encrypt via Caddy/nginx on the LAN, Tailscale HTTPS (`tailscale cert` behind nginx/Caddy — never raw `tailscale serve`), or local DNS with a trusted CA. Pick the final hostname before registering passkeys.
3. **Clients:** Use the embedded Web UI or a Jellyfin-compatible TV app such as Swiftfin, Infuse, or Neptune.

Give the user the standalone zero-filename `ffprobe` codec summary command from [docs/HOW-TO-USE.md](docs/HOW-TO-USE.md#greenfield-or-no-agent-access-codec-audit).

### Compatibility report & remux plan

- Estimate direct-play and `NoCompatibleStream` percentages **per device** (TV apps and web browsers separately). Mark anything unproven as **unknown** — never invent numbers.
- Check subtitles, API routes, Live TV (`MPEG-TS` or unencrypted HLS with TS segments), and sign-in methods separately.
- For incompatible files (MKV, `hev1`-tagged HEVC, DTS/TrueHD, surround audio with no stereo AAC track), propose an ingest-time remux plan using `remux-direct-play.sh` from [docs/HOW-TO-USE.md](docs/HOW-TO-USE.md#preparing-a-direct-play-library-optional-ingest-remux):
  - Copy video (`-c:v copy`), tag HEVC as `hvc1` (`-tag:v hvc1`), apply `-movflags +faststart` within the size limit.
  - Keep compatible surround audio or convert DTS/TrueHD/FLAC/PCM to E-AC-3, and ensure a stereo AAC 192 kbps track for browsers.
  - Extract text subtitles to external `.srt` (flag PGS bitmap subtitles as needing OCR or replacement).
  - Run at idle priority (`nice -n 19`, `ionice -c 3`), dry-run first on a staged pilot copy (never in place on a live Jellyfin library), archive originals before replacement, and never delete originals before playback is verified on every target device.
  - Note clearly that remuxing changes the container and audio, but cannot add a missing video decoder (e.g., HEVC in a browser without hardware decode).

## 3. Small in-scope fixes vs. larger gaps

- If a small, in-scope Rust compatibility fix closes a verified gap, follow [CONTRIBUTING.md](CONTRIBUTING.md): reproduce it with a failing synthetic test, patch it, and run the Cargo feature matrix.
- Explain larger gaps honestly and keep Jellyfin (or another player) as the fallback for them.

## 4. Select only the Cargo features needed

Start from `--no-default-features` and enable only the islands the household uses:

- Skip `live-tv` if nobody watches Live TV.
- Skip `oidc` if local passkeys cover browser access.
- Include `jellyfin-import` only for an approved one-time snapshot import (then rebuild without it).

## 5. Gate every live change on separate approval

Get explicit, separate approval before installing binaries, creating config files, touching reverse proxies, or starting services:

- Keep Corrosion state private (mode `0600`) and media mounts read-only.
- If Jellyfin is present, leave it running untouched and place Corrosion on a separate port and HTTPS origin.
- Test one device first (browse, seek, subtitles, resume, and parental caps).
- Report the exact build command, test results, remaining gaps, and rollback steps.
