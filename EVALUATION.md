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

- **Media codecs (Jellyfin and Plex):** Audit media roots read-only with `ffprobe` for container family, video codec/tag, audio codecs/channel counts, and subtitle types (sample a small subfolder first on slow NAS; aggregate counts without printing paths or filenames).
- **Jellyfin DB:** Query a read-only, WAL-checkpointed snapshot of `jellyfin.db` (refuse non-empty `-wal`; never query an active WAL DB directly). Inspect schema columns first, then audit `Users` (incl. rating caps), `Devices`, `ActivityLogs`, `UserData` (played/resume/favorites), `BaseItems` types, `TrickplayInfos`, and `MediaSegments`.
- **Jellyfin FFmpeg logs:** Scan the last 30 days of `FFmpeg.*.log` for stream-copy vs re-encode modes (first signal only — includes subtitle conversion and Live TV; absent logs do not prove direct play).
- **Jellyfin proxy traffic:** Correlate reverse-proxy logs over the same 30-day UTC window (strip queries/fragments, normalize IDs in memory; compare `/Videos/{id}/stream` incl. `206` bytes vs HLS bytes; separate `/LiveTv/*` and `/LiveStreams/*`; flag direct LAN `:8096` bypass or short log rotation as `unknown`).
- **Plex host:** Audit a read-only snapshot of `com.plexapp.plugins.library.db` and recent Plex Media Server logs for active clients, video/audio transcode frequency, managed-user restrictions, and DVR/Live TV usage. Flag migration deltas up front: `jellyfin-import` is Jellyfin-only (Plex users/watch state start fresh), and Plex libraries need `.nfo` (with `<mpaa>`) + sidecar artwork generated via Sonarr, Radarr, or tinyMediaManager.

## Verdict and approval gate

Compare findings against [FEATURES.md](FEATURES.md) and report:
- **Per-device compatibility:** Direct-play vs `NoCompatibleStream` estimates for TV apps and browsers separately; mark unproven items `unknown` (never fabricate numbers). Evaluate subtitles, API routes, Live TV (`MPEG-TS` or unencrypted HLS with TS segments), and auth separately.
- **Minimal Cargo features:** Start from `--no-default-features`; include `live-tv` or `oidc` only if evidenced, and `jellyfin-import` only for a one-shot Jellyfin migration (rebuild without it afterward).
- **Prep vs fallback:** Distinguish files fixable via off-peak ingest remux (MKV, `hev1` HEVC, DTS/TrueHD, surround without stereo AAC — never adding missing hardware video decoders), small in-scope Rust fixes ([CONTRIBUTING.md](CONTRIBUTING.md): failing synthetic test → minimal patch → Cargo feature matrix), and out-of-scope/transcode needs left on side-by-side Jellyfin/Plex.
- **Mutation gate:** Obtain explicit operator approval before installing binaries, writing configs, editing proxy rules, remuxing files, or starting services via [docs/HOW-TO-USE.md](docs/HOW-TO-USE.md). Pilot on one device beside the existing server so rollback is pointing that client back.
