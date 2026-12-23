# Corrosion features

This matrix tells you which devices to try and which features to compile.
Compare it with [30 days of real playback](docs/HOW-TO-USE.md) before you move a device over.
[OUTCOMES.md](OUTCOMES.md) defines the acceptance criteria.

## Always-on Core

| Area | Behavior |
|---|---|
| Library and metadata | Corrosion scans local `.nfo` files (`<premiered>`, `<aired>`, `<mpaa>` including `Rated ` / `US:` prefixes) and sidecar images (including series-root `seasonNN-poster.*` and `season-specials-poster.*`); it doesn't scrape TMDB or TVDB. A Sonarr multi-episode `.nfo` with several `<episodedetails>` documents uses the first episode's fields, joins the episode titles with ` / ` and keeps the strictest `<mpaa>`. Without a Jellyfin import, generate artwork and `.nfo` files with `<mpaa>` using tinyMediaManager, Radarr or Sonarr. Accounts with a rating cap see only titles whose recognized rating falls within the cap. |
| Automatic scans and genres | Optional periodic scans pick up manual additions. Local rules can select a single genre for each movie and series. Seasons and episodes inherit the series genre. [Configuration](docs/HOW-TO-USE.md#automatic-scans-and-genre-rules). |
| Movies and series | Scans local folders for `.mp4`, `.m4v`, `.mov`, `.mkv`, `.webm`, `.avi` and `.ts` files, plus external `.srt` and `.vtt` subtitles. Built-in header readers probe `mp4`, `m4v`, `mov`, `mkv` and `webm`; `.avi` and `.ts` rely on `.nfo` stream metadata for codec info and duration. Symlinks are skipped (`O_NOFOLLOW`). Serves byte ranges for seeking, and tracks favorites, resume positions and played items per user. Without an NFO or imported title, a file name becomes a clean title: release tags such as `1080p`, `x264` and Radarr's `Bluray-1080p` are cut, and a closing `(2010)` becomes the movie's year. |
| Chapters | Reads chapter marks from Matroska and WebM (the default edition) and from the MP4 `chpl` list that ffmpeg and mp4v2 write. Items with chapters carry Jellyfin `Chapters` (`StartPositionTicks`, `Name`); items without them omit the field. Web catalog pages use `EnableChapters=false` to skip chapter lists. Item details always include available chapters. A QuickTime chapter text track is not listed as a subtitle. |
| Subtitles | Serves sidecar `.srt` and `.vtt` files (not `.ass`/`.ssa` sidecars) and embedded SubRip, ASS/SSA, WebVTT and `mov_text` tracks from MKV, WebM, MP4, M4V and MOV as WebVTT. Every deliverable track has a `DeliveryUrl`; embedded tracks keep `IsExternal: false`. Converted text lives in a 64 MiB disk cache at `<state_dir>/subtitle-cache`. Image subtitles (PGS, VobSub, DVB) have no `DeliveryUrl`: use OCR or a text replacement. |
| Jellyfin API subset | Supports the v10 and v12 route shapes for views, search, details, episodes, Next Up, playback reports and sessions. Automation and Radarr/Sonarr Connect hooks can check health and request a library refresh (`POST /Library/Refresh` or `POST /Library/Media/Updated`). |
| Direct play | Checks `DeviceProfile.DirectPlayProfiles` (container, video codec, audio codec), `MaxWidth`, `MaxHeight`, `MaxStreamingBitrate` and `MaxAudioChannels` during `PlaybackInfo`. Automatic audio selection skips commentary when a film track exists. An explicit compatible audio track selection still works. An incompatible profile gets `NoCompatibleStream` with an empty `MediaSources` array. Dolby Vision MP4 with an HDR10, SDR or HLG base layer plays as HEVC or H.264; Dolby Vision without a base layer (such as profile 5) needs `dvh1`/`dvhe` or a `VideoRangeType` condition with `DOVI`. Other `CodecProfiles` (such as H.264 10-bit or `hev1` vs `hvc1` MP4 tags) and `SubtitleProfiles` are not validated server-side, so check them in the audit and on device. VOD HLS requests are rejected. |
| Parental controls and rating caps | Recognizes US MPAA and TV ratings only (`APPROVED`, `G`, `PG`, `PG-13`, `R`, `NC-17`, `TV-Y`, `TV-Y7`, `TV-Y7-FV`, `TV-G`, `TV-PG`, `TV-14`, `TV-MA`, `TV-X`, `TV-AO`, with `Rated `/`US:`/`USA:` prefixes and standard TV descriptors). Any rating cap blocks Live TV (`403`) and every missing movie/series rating, non-US or unknown label, or explicitly unrated rating, including empty `<mpaa>`, `NR` and `Unrated`. The strictest of the series, season and episode ratings wins; seasons and episodes inherit their parent rating only when their own rating tag is absent. Library views stay visible, and the cap is enforced through playback. |
| Browser access | Local sign-in uses a passkey. WebAuthn requires an HTTPS hostname on the LAN; a bare LAN IP fails, and the `localhost` exception works only on the same machine. |
| Passkey setup | A one-time setup code (`corrosion CONFIG setup-code` offline, or loopback `POST /auth/setup-code` while running) registers the first administrator passkey at `/#setup`. The code lasts 24 hours and allows five attempts. Once that passkey exists, `/auth/bootstrap` and setup codes close permanently. An administrator can issue a single-use passkey invite for an existing account; it expires after 24 hours or a restart. |
| Account management | Administrators manage users, invites and server controls from a separate `#/admin` portal, and can grant or revoke administrator access on other users (`POST /account/users/{id}/admin`). Only an administrator assigns a Quick Connect code, app password or passkey invite to another user. `GET /account/users?q=&limit=&offset=` searches users with exact, prefix, then substring ranking. `GET /account` returns a bounded `Users` list and `UsersTotal`, and `GET /account/devices?all=1` returns the hub device list. The web pickers show chips for up to 8 users and switch to a searchable combobox above that, so a server with 1,000 or more users stays usable. |
| TV and native app access | Preview and approve a six-digit Quick Connect code; administrators can choose the TV profile. Older clients use a revocable lowercase app password in three groups of three characters (`xxx-xxx-xxx`). The web UI has no password login. Configure `apple_app_ids` and `android_apps` in `server.json` to serve `/.well-known/apple-app-site-association` and `/.well-known/assetlinks.json` and enable native in-app discoverable passkeys (`POST /auth/passkey/login` + `finish` with `native: true`). Without native domain association, the Apple app falls back to `#/connect?code=…&return=corrosion` in a system browser sheet, returning to `corrosion://connected` after the explicit Approve tap. |
| Web UI | The executable embeds an Apple TV–style interface: a featured title, poster rows, Up Next, a Search tab, an A–Z jump row for the D-pad, playback controls, account management and a TV connection screen. BlurHash placeholders fill posters before the image loads. It follows the Apple TV app's remote behavior: in Live TV, ↑/↓ reveal and step a channel picker that tunes once the presses stop, and ←/→ open the Guide drawer; on a detail page, focusing a season shows its episodes, and Start Over, Watched and Favorite open from round glyphs into labeled pills. On a Surface Duo or an Android foldable, the Clamshell posture puts video on the upper screen and controls plus the live channel list on the lower one; the Tent posture shows full-bleed video with controls at the bottom. |
| Search | Pure-Rust ranked search with typo tolerance in the Search tab and `/Search/Hints`. It folds case and Latin diacritics, ranks title words above prefixes, compact titles, typos and overview text, and includes Live TV channels. Short words and numbers never fuzzy-match. |
| Artwork and caching | Resized artwork lives in a 256 MiB bounded disk cache at `<state_dir>/thumb-cache`. Static assets carry an `ETag` and return `304`. Scripts, styles and the manifest use `public, no-cache`; icons use `public, max-age=86400`. |
| Operations | Sanitized JSONL on stderr. Each request records a normalized route, method, allowlisted client label (including `Swiftfin`, `Infuse`, `Jellyfin Media Player`, `Jellyfin Web`, `Findroid`, `Streamyfin`, `Roku`, `Android TV`, `Apple TV`, `Neptune`, `Channels`, `TellyFlip`, `Moonfin` and Corrosion clients), device label, version, status, bytes and latency, and playback rejections include a reason. Unknown client strings log as `other`. Protect proxy logs separately. |

## Optional feature islands

Cargo enables all three by default. Each size below is Core plus **only** the named island.
The [measurement procedure](README.md#reproduce-the-measurements) uses unstripped static Linux releases.

| Island | What it adds | Total bytes | When to skip it |
|---|---|---:|---|
| Core alone | No tuner, identity provider or importer. | 9,111,280 | Start here for local video and passkeys. |
| `live-tv` | M3U tuners, prioritized XMLTV guides, channel mapping, shared slots, MPEG-TS and HLS, guide controls and `/LiveTv/*`. The M3U `group-title` becomes the channel's `Tags` entry, so the guide filters by category. From 891 px the web Live TV page is the Guide time grid alone (channels down, half-hour slots across, arrow keys between programmes); narrower windows get an on-now channel list. The group pills sit under the programme details. On Live TV the nav Search button (or `/`) opens a channel and show search field in the guide instead of the Search page; it hides again when empty, and Escape clears it, then closes it. A sideways swipe or Shift+wheel moves the grid half an hour, and the Now chip returns. The in-player Guide drawer has the same filter. In a Guide window at least 600 px tall, only the rows scroll. On a big screen (from 1280×760 px) the Guide works like the Apple TV guide: a muted live preview of the focused or hovered channel tunes after 2 s beside the programme details, and opening the previewed channel hands its lease to the player. Any account with a rating cap gets `403` for Live TV. Adds CRC, HTTP streaming and [hls.js](web/hls.LICENSE). | 13,970,680 | Skip it if nobody watches live channels. |
| `oidc` | OpenID Connect discovery, redirect and callback with PKCE, state, nonce and subject mapping. Adds `openidconnect` and an HTTPS client. | 13,747,464 | Skip it if local passkeys cover browser access. |
| `jellyfin-import` | Reads a consistent Jellyfin 10.11+ unified `jellyfin.db` snapshot once and copies users, caps, played state, favorites and resume positions by exact path and type. Disabled accounts are skipped; Jellyfin admin flags are not imported (grant extra admins in `#/admin`); per-folder restrictions block Live TV only and still expose all VOD folders. The repeatable `import-metadata` command copies artwork, ratings, overviews, genres, episode numbers and BlurHash values into `state.json.meta`. Adds `rusqlite` and bundled SQLite. | 10,846,320 | Skip it for a new library, Jellyfin 10.10 or older (split `library.db`), or after the import. The server keeps its own JSON state. |

Live TV and OIDC share HTTP and TLS dependencies, so their sizes don't add directly.
Core uses XML for NFO files, and the local test client uses HTTP in every build.
Inspect the production graph with `cargo tree --no-default-features -e normal`.

### Live TV limits

Any parental rating cap blocks Live TV (`403`).
Viewers on the same channel share one upstream connection, each with a separate lease. The tuner limits simultaneous connections and retries interrupted streams.
A channel keeps up to six segments in its ring, each at most 8 MiB, and writes no temporary media files.
An invalid XMLTV response leaves the last valid guide intact. Sources must be MPEG-TS or unencrypted HLS with TS segments.

- **Max streams.** An administrator sets the provider limit from **Account → Server** or `POST /account/tuner` with `{"slots": n}`, where `n` is 1 to 16. The value persists in `state.json` and overrides `tuner.slots`. New tunes use the new limit at once; a lower limit never interrupts a stream in progress.
- **Refresh channels.** An administrator reloads playlists, guides and logo references with **Refresh guide** in the Admin portal, **Refresh channels** in Apple Settings → Server or `POST /LiveTv/Refresh`. Successful refreshes repeat every four hours, and failures retry sooner with backoff.
- **Leases.** One device holds at most two leases; a third tune evicts that device's oldest. A direct MPEG-TS viewer that stops reading is reaped after the `idle_ms` window, so a stalled client frees its slot.
- **Guide intake.** XMLTV streams through the parser and is never held whole. Gzip is detected by magic bytes, so both `Content-Encoding: gzip` and `.xml.gz` files work, and a `<!DOCTYPE>` is accepted. Limits: 1 GiB decoded, 512 MiB on the wire, 128 MiB per playlist, 1 MiB per XML event.
- **Channel logos.** The playlist `tvg-logo` wins and the XMLTV `<icon>` is the fallback. The server fetches each logo itself behind SSRF guards: public unicast addresses only, every redirect hop checked, at most five hops, never HTTPS to HTTP, a 2 MiB body cap and a 5 second deadline. Only bytes that decode as an image are re-encoded, cached and served at `/Items/{id}/Images/Primary`.
- **HTTP stream redirects.** `tuner.allow_http_stream_redirects` defaults to `false`. Set it to `true` only for a provider whose HTTPS stream URLs redirect to plain-HTTP edge servers. Playlists and guides never downgrade.

### Runtime switches

To disable Live TV, omit `tuner` or leave `playlists` and `guides` empty. To disable OIDC, set `oidc` to `null` or omit it.
Inactive routes return 404 and the UI hides their controls. Existing OIDC sessions can't authenticate while OIDC is inactive.
A build without an island rejects active settings for it, and a build without the importer rejects the import command.
Only a rebuild removes the code and its dependencies.

## What stays out

- **VOD transcoding and on-the-fly container remuxing.** Both need conversion jobs and output management. Corrosion sends each file as stored, so the file must already use a container and codecs the player direct-plays. Chromium and other open-source browsers typically can't play Dolby AC-3 or E-AC-3 audio, and most can't play HEVC or MKV without licensed decoders. Native TV and mobile apps decode a much wider set. Remux or convert such files once at ingest with the [recipe in the guide](docs/HOW-TO-USE.md#preparing-a-direct-play-library-optional-ingest-remux), or keep Jellyfin available for the clients that need conversion.
- **VOD HLS generation and WAN bitrate transcoding.** Corrosion rejects VOD HLS requests. A client that caps `MaxStreamingBitrate` below the file's bitrate receives `NoCompatibleStream`.
- **Per-folder, per-channel and tag access control.** Corrosion uses parental rating caps and an account-level Live TV switch; it does not isolate VOD libraries by folder or tag.
- **Collections (BoxSets), multi-version movie merging and People/Cast metadata.** Every video file in a movie folder indexes as its own title.
- **Live TV DVR recordings and HDHomeRun tuners.** Live TV supports M3U playlists and XMLTV guides only, with no scheduled recordings.
- **Music and audio libraries.** They need a separate catalog and playback model. Movies and episodes still carry their audio tracks.
- **Plugins, trickplay and intro detection.** Plugins need an extension runtime; trickplay and intro detection need extra media analysis and storage.
- **SyncPlay and user playlists.** Both need additional shared state. M3U tuner inputs remain available with Live TV.
- **Symlinked media and sidecar `.ass`/`.ssa` files.** Media scans skip symlinks (`O_NOFOLLOW`). Embedded ASS/SSA tracks convert to WebVTT; sidecar subtitles must be `.srt` or `.vtt`.

Some clients poll unused endpoints such as SyncPlay and media segments. The empty compatibility responses don't implement those features.
These boundaries are what keep the server small: **9,315 lines of Rust against 208,464 lines of C#** in [Jellyfin 10.11.0](https://github.com/jellyfin/jellyfin/releases/tag/v10.11.0).
Scope and language both differ, so the count can't isolate the effect of either.

## Native clients

**Preview (pre-hardware E2E).** The [first-party clients](clients/) still need end-to-end tests on physical devices.
For v0.1.0, use the embedded Web UI or a Jellyfin-compatible TV app. See the [native build notes](docs/native-clients.md).

| Client | Behavior | Verified |
|---|---|---|
| [Apple](clients/apple/) | SwiftUI and AVFoundation on tvOS 26, iOS 26 and macOS 26. Two-step Corrosion/Jellyfin sign-in with native passkeys and Quick Connect, direct play (plus Jellyfin HLS fallback), Live TV with guide, iOS Picture in Picture, Now Playing, AirPlay, pull-to-refresh, context menus, haptics, Dynamic Type, Up Next WidgetKit widget, Quick Actions, Handoff, Siri/Spotlight, reachability, iPadOS keyboard shortcuts, foldable Clamshell playback deck, and macOS [Couch Mode](clients/apple/README.md#mac-couch-mode) (trackpad navigation, on-device voice search, on-screen keyboard, and the Apple TV Live TV guide with a muted preview). | Unit tests, real-server `CorrosionE2ETests`, and iOS/tvOS/macOS Xcode builds pass. |
| [Android](clients/android-tv/) | One Compose and Media3 APK supports Android TV D-pad navigation and foldable layouts. | All 88 JVM tests pass. The headless Android TV API 34 emulator also passes the end-to-end test. |

## Client verification

Baseline expectations for evaluating common Jellyfin clients. Hardware, OS version and app build still decide real playback — test one device before moving the household.

| Client family | Typical direct-play baseline | Sign-in | Watch-outs |
|---|---|---|---|
| Embedded Web UI (Chrome / Edge / Firefox) | MP4 (`h264`, `hvc1` HEVC when OS/hardware decoder is present, `aac` 2.0); limited Dolby audio | Passkey or OIDC (HTTPS hostname required) | Add a stereo AAC track for Dolby-only files; HEVC depends on OS/GPU decoder (no software fallback). |
| Embedded Web UI (Safari / Apple) | MP4 (`h264`, `hvc1` HEVC, Dolby Vision MP4 with compatible base, `aac`/`ac3`/`eac3`) | Passkey or OIDC | Rejects MKV and `hev1` HEVC tags. |
| Apple TV / iOS third-party (Swiftfin, Infuse, Neptune) | Infuse and VLC-based players decode MKV/DTS/PGS natively; AVFoundation-based players need MP4 (`hvc1` HEVC/H.264) + AAC/AC-3/E-AC-3 | Quick Connect (Swiftfin, Neptune) or app password (Infuse, older builds) | Test subtitle rendering and Live TV on the exact app version. |
| Jellyfin Android TV / Findroid / Streamyfin | Wide container/codec support (MP4/MKV, H.264/HEVC, AAC/AC-3/E-AC-3, often DTS/Opus passthrough) | Quick Connect or app password | Narrow hardware codecs vary by TV stick; verify 10-bit H.264 and PGS. |
| Jellyfin Roku | MP4/MKV with H.264/HEVC (device-dependent), AAC/AC-3/E-AC-3 | Quick Connect or app password | Strict remote bitrate caps trigger `NoCompatibleStream`; check DTS/TrueHD. |
| Jellyfin Media Player (desktop) | Wide software/hardware decoding via mpv (MP4/MKV, most codecs and subtitles) | Quick Connect or app password | Verify app version against Corrosion's v10/v12 route subset. |

| Evidence | What it covers |
|---|---|
| Local Rust tests | Synthetic media, Jellyfin requests, rating limits, sign-in, a mock identity provider, a read-only database fixture and tuner fault injection. |
| Local audit tests | `scripts/test_audit.py` proves offline DB, log and media auditing plus strict redaction on synthetic fixtures. |
| Local Chromium | The embedded UI, virtual passkeys, Quick Connect, app passwords, direct play, codec rejection and live playback. The VOD-only check opens Account without a tuner. |
| Physical devices | None of these tests certify hardware. Verify Infuse, Swiftfin, Neptune, Jellyfin Media Player, Android TV and Roku on the actual device and app version. |

Check each required container, video codec, audio track and subtitle format. Record gaps with the [contribution checklist](CONTRIBUTING.md).
