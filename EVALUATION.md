# Corrosion evaluation guidance

Guidance for agents evaluating Corrosion fit before deployment. Pair with [FEATURES.md](FEATURES.md) for capability boundaries and [docs/HOW-TO-USE.md](docs/HOW-TO-USE.md) once approved for setup.

## Live-only evaluation

Count distinct simultaneous channels per M3U and viewers per channel separately. For 200 distinct feeds at 8 Mb/s each, budget 1.6 Gb/s inbound and the same outbound for one viewer each, plus overhead. Verify sustained throughput, file descriptors, buffer memory and provider allowances on the intended hardware. The loopback test checks admission and media delivery with small synthetic segments.

## Hard limit

- **Zero VOD transcoding and zero on-the-fly remuxing.** Clients must decode stored container and codecs directly; mismatches return `NoCompatibleStream`.
- Incompatible files require a one-time off-peak ingest remux ([remux guidance](docs/HOW-TO-USE.md#preparing-a-direct-play-library-optional-ingest-remux)) or keeping Jellyfin/Plex running side-by-side.
- Never print, commit, or log secrets, API keys, tokens, cookies, passwords, or IPTV M3U/EPG/stream URLs.

## Initial triage

Establish context before touching any host:
- **Migration source:** Jellyfin migrator, Plex migrator, or greenfield (no server yet).
- **Apple Home Screen check.** Open the signed-in app, then verify Recently Added on Apple TV’s top row and in the iOS widget. Switch profiles and check that restricted titles disappear.
- **Clients:** Target TV apps (Infuse, Swiftfin, Neptune, Roku, Android TV, Channels, TellyFlip, Moonfin), mobile apps, and browsers.
- **Native playback:** Compare available playable versions in descending bitrate order. Versions without a bitrate follow known bitrates.
- **Optional islands:** Whether Live TV or OIDC SSO are needed.

## Greenfield planning (no existing server)

No SSH audit applies before hardware/media exist. Align on upfront prerequisites, then hand off to [docs/HOW-TO-USE.md](docs/HOW-TO-USE.md) (skipping import):
- **Media profile:** Plan ingest for MP4 with H.264 or `hvc1`-tagged HEVC, compatible audio (`aac`/`ac3`/`eac3` plus stereo AAC for browsers), and external `.srt`/`.vtt` subtitles.
- **Local metadata:** Corrosion never scrapes TMDB/TVDB. Plan `.nfo` (including `<mpaa>` tags) and sidecar artwork via Sonarr, Radarr, or tinyMediaManager (`Movies/Film/{Film.mp4,Film.nfo,poster.jpg}`; `Shows/Series/{tvshow.nfo,poster.jpg,Season 1/S01E01.{mp4,nfo}}`). Any parental rating cap hides unrated titles and returns `403` on Live TV.
- **Passkey origin:** Web sign-in is passkey-only; WebAuthn rejects bare LAN IPs. Pick a trusted LAN HTTPS hostname ([LAN HTTPS options](docs/HOW-TO-USE.md#https-on-a-private-lan-zero-open-ports)) before registering passkeys.
- **Minimal build:** Start from `--no-default-features`; add `live-tv` or `oidc` only if needed.

## Migrator audit (Jellyfin or Plex)

Get approval before inspection. SSH is optional. The operator can run [scripts/audit.py](scripts/audit.py) locally with Python 3 and ffprobe and share only redacted counts. Keep paths, names, raw logs and IDs private.

- For Jellyfin, use SQLite online backup to make a private, checkpointed snapshot. Run `python3 scripts/audit.py --db /audit/jellyfin.db --logs /audit/logs --days 30 --expect-root /media/Movies --media /media/Movies`. Repeat both root flags for each library. Preserve log timestamps.
- For media alone, use `python3 scripts/audit.py --media /media/Movies`. The default probes 25 files per root. Use `--max-files 0` for all files or `--verbose` for profile counts.
- Check the install type, existing servers, tuner and DVR needs, proxy and SSO. Compare `db.playback_30d` with VOD and Live TV log counts. Check missing evidence below.

Use SSH only when authorized. Keep all inspection read-only and leave the existing server untouched.

- **Media codecs (Jellyfin and Plex):** Audit media roots read-only with `ffprobe` for container family, video codec/tag, audio codecs/channel counts, and subtitle types (sample a small subfolder first on slow NAS; aggregate counts without printing paths or filenames).
- **Jellyfin DB:** Query a read-only, WAL-checkpointed snapshot of `jellyfin.db` (refuse non-empty `-wal`; never query an active WAL DB directly). Inspect schema columns first, then audit `Users` (incl. rating caps), `Devices`, `ActivityLogs`, `UserData` (played/resume/favorites), `BaseItems` types, `TrickplayInfos`, and `MediaSegments`. Flag post-retirement metadata upfront: `import-metadata` snapshots existing titles only, so retiring Jellyfin requires enabling Radarr/Sonarr Kodi (XBMC)/Emby `.nfo` + artwork export (or tinyMediaManager) for newly added media.
- **Jellyfin FFmpeg logs:** Scan the last 30 days of `FFmpeg.*.log` for stream-copy vs re-encode modes (first signal only — includes subtitle conversion and Live TV; absent logs do not prove direct play).
- **Jellyfin proxy traffic:** Correlate reverse-proxy logs over the same 30-day UTC window (strip queries/fragments, normalize IDs in memory; compare `/Videos/{id}/stream` incl. `206` bytes vs HLS bytes; separate `/LiveTv/*` and `/LiveStreams/*`; flag direct LAN `:8096` bypass or short log rotation as `unknown`).
- **Plex host:** Audit a read-only snapshot of `com.plexapp.plugins.library.db` and recent Plex Media Server logs for active clients, video/audio transcode frequency, managed-user restrictions, and DVR/Live TV usage. Flag migration deltas up front: `jellyfin-import` is Jellyfin-only (Plex users/watch state start fresh), and Plex libraries need `.nfo` (with `<mpaa>`) + sidecar artwork generated via Sonarr, Radarr, or tinyMediaManager.

## Verdict and approval gate

Compare findings against [FEATURES.md](FEATURES.md) and report:
- **Per-device compatibility:** Direct-play vs `NoCompatibleStream` estimates for TV apps and browsers separately; mark unproven items `unknown` (never fabricate numbers). Evaluate subtitles, API routes, Live TV (`MPEG-TS` or unencrypted HLS with TS segments), and auth separately.
- **Minimal Cargo features:** Start from `--no-default-features`; include `live-tv` or `oidc` only if evidenced, and `jellyfin-import` only for a one-shot Jellyfin migration (rebuild without it afterward).
- **Prep vs fallback:** Distinguish files fixable via off-peak ingest remux (MKV, `hev1` HEVC, DTS/TrueHD, surround without stereo AAC — never adding missing hardware video decoders), small in-scope Rust fixes ([CONTRIBUTING.md](CONTRIBUTING.md): failing synthetic test → minimal patch → Cargo feature matrix), and out-of-scope/transcode needs left on side-by-side Jellyfin/Plex.
- **Mutation gate:** Obtain explicit operator approval before installing binaries, writing configs, editing proxy rules, remuxing files, or starting services via [docs/HOW-TO-USE.md](docs/HOW-TO-USE.md). Pilot on one device beside the existing server so rollback is pointing that client back.

For Apple pilots, record whether you tested the [native app](docs/native-clients.md) or a Home Screen web shortcut. Both use the rusted play mark. Only the native iOS and macOS apps use the layered Liquid Glass icon.

### Evaluation rubric and gap worksheet

Keep the evaluation brief short (one screen, ~25–35 lines). Finish Phase 1 with one clear verdict before building, remuxing or touching live hosts:

| Verdict | When it fits |
|---|---|
| **Worth testing alongside Jellyfin before migrating** | Primary devices direct-play the library (minimal 30-day VOD video transcodes) and no hard blockers apply to target users. Trial Corrosion on one TV alongside Jellyfin for faster start, browse and Live TV before cutting over completely. |
| **Remux first, then test alongside Jellyfin** | Mismatches are container, audio or tag-only (MKV on Apple/Web, DTS/TrueHD/AC-3 without AAC 2.0, `hev1` HEVC MP4s, `.avi`/`.ts` without NFO) and video codecs already match target devices. |
| **Stay on Jellyfin** | Required users or devices hit hard blockers: mandatory per-folder or tag VOD isolation for active accounts, pervasive runtime video transcoding (e.g. AV1/10-bit H.264 on unsupported hardware), required Live TV DVR/HDHomeRun, or non-US parental ratings on capped accounts without converting ratings. |

Map non-zero `signals` from `scripts/audit.py` in context (weigh counts against library/account totals):

| Signal | Impact | Action |
|---|---|---|
| `legacy_db_schema` | Jellyfin 10.10 or older splits `library.db`; `import` requires Jellyfin 10.11+ unified `jellyfin.db`. | Upgrade Jellyfin to 10.11+ before importing, or start fresh with `.nfo` metadata. |
| `no_logs_in_window` / `unknown_logs` | Missing, short-retention or ambiguous FFmpeg logs; transcode rate is unknown, not zero. | Check log retention and permissions, or test playback directly on one device. |
| `folder_restricted_users` / `active_folder_restricted_users` / `preference_restricted_users` | Corrosion has no per-folder or tag VOD isolation; `import` blocks Live TV on restricted accounts but exposes all VOD folders. | Hard blocker if active accounts must stay isolated to specific folders; otherwise confirm household acceptability. |
| `live_tv_restricted_users` | Accounts with channel or Live TV restrictions lose Live TV entirely on import (no per-channel allowlists). | Confirm whether those accounts need specific channels or none at all. |
| `disabled_users` / `multiple_admins` | `import` skips disabled accounts and does not copy Jellyfin admin flags. | Not blockers; re-grant extra administrators in `#/admin` after import. |
| `non_us_ratings_with_capped_users` / `unrated_with_capped_users` | Capped users cannot see non-US or unrated movies/series. | Add US `<mpaa>` ratings in `.nfo` or Jellyfin before moving capped accounts. |
| `path_mismatch_unmatched` | `import` matches by exact absolute path (check `path_match.ratio`: 1 stale item in 8,000 is noise; low ratio means a Docker/host mount mismatch). | Align `movies`/`shows` paths with Jellyfin before running `import`. |
| `vod_video_transcodes` / `live_tv_transcodes` / `av1_or_vc1` / `h264_10bit` | Runtime video encoding or codecs many TVs reject. | Correlate device and file; upgrade the player or stay on Jellyfin for those clients. |
| `vod_audio_only_transcodes` / `hev1_tags` / `unprobed_containers` | Container, audio or tag mismatch (or `.avi`/`.ts` lacking `.nfo` streams). | Plan an off-peak dry run of the [ingest remux](docs/HOW-TO-USE.md#preparing-a-direct-play-library-optional-ingest-remux) on staged copies. |
| `symlinks_skipped` / `unindexed_video` / `probe_failures` | Symlinks (`O_NOFOLLOW`), `.wmv`/`.mpg`/`.m2ts`/`.iso` files and corrupt files are skipped or unprobed. | Replace symlinks with real mounts/hardlinks, remux unindexed files, or check bad files. |
| `bitmap_only_subtitles` / `non_vtt_srt_sidecars` | Sidecar `.srt`/`.vtt` and embedded text subs work as is; files with only PGS/VobSub have no `DeliveryUrl` and sidecar `.ass`/`.ssa` are skipped. | Add `.srt`/`.vtt` replacements (or OCR) only for files that lack a text subtitle track and need captions. |
| `boxsets` / `audio_items` / `dvr_recordings` | Collections, music libraries and Live TV DVR recordings stay out of Corrosion. | Confirm whether household relies on them or handles music elsewhere (e.g. Navidrome). |

Use one row per observed behavior to track remaining unknowns against [FEATURES.md](FEATURES.md). Mark each requirement supported, blocked or unknown.

| Record | Evidence to enter | Decision or test |
|---|---|---|
| Client and version | Device alias, active routes, methods, status | Replay both route shapes locally |
| Playback | File alias, container, video, audio, subtitle, FFmpeg mode | Direct play, hardware upgrade, offline remux or `NoCompatibleStream` |
| Live TV | TS or HLS, peak slots, channel IDs, guide priority | Map channels and inject provider failures |
| Access | Sign-in method, rating cap, folder/tag rules, watch counts | Verify each account and device |
| Other features | Actual requests, missing periods | Require, defer or collect more evidence |

Remux changes the container. It cannot add HEVC or 10-bit H.264 support to a device. For a small gap, follow [CONTRIBUTING.md](CONTRIBUTING.md). Keep Jellyfin available for unsupported playback.
