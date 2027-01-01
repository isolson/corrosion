# Corrosion feature matrix

Use this matrix with [EVALUATION.md](EVALUATION.md) to evaluate device compatibility and select Cargo features. Acceptance criteria: [OUTCOMES.md](OUTCOMES.md).

## Always-on Core

| Area | Enforced behavior |
|---|---|
| Library and metadata | Corrosion scans local `.nfo` files (`<premiered>`, `<aired>`, `<mpaa>` including `Rated ` / `US:` prefixes, and movie `<set>` as Kodi/Radarr `<set><name>Name</name>…</set>` or legacy `<set>Name</set>`) and sidecar images (including series-root `seasonNN-poster.*` and `season-specials-poster.*`); it doesn't scrape TMDB or TVDB. A Sonarr multi-episode `.nfo` with several `<episodedetails>` documents uses the first episode's fields, joins the episode titles with ` / ` and keeps the strictest `<mpaa>`. On `/Items/{id}/Similar`, a movie in a multi-movie `.nfo` set lists every visible movie in the set first in release order (premiere date, then year), keeping the open movie in its place, followed by shared-genre matches and then the rest; if a set has only one movie or a rating cap hides every other movie in it, the open movie is omitted and results rank by genre. Sets do not create BoxSet items or a Collections view. The web, Apple and Android TV apps show 12 items under "You Might Also Like", and selecting the open movie stays on the page. Without a Jellyfin import, generate artwork and `.nfo` files with `<mpaa>` using tinyMediaManager, Radarr or Sonarr. Accounts with a rating cap see only titles whose recognized rating falls within the cap. |
| Automatic scans and genres | Optional periodic scans pick up manual additions. Local rules can select a single genre for each movie and series. Seasons and episodes inherit the series genre. [Configuration](docs/HOW-TO-USE.md#automatic-scans-and-genre-rules). |
| Movies and series | Scans local folders for `.mp4`, `.m4v`, `.mov`, `.mkv`, `.webm`, `.avi` and `.ts` files, plus external `.srt` and `.vtt` subtitles. Built-in header readers probe `mp4`, `m4v`, `mov`, `mkv` and `webm`; `.avi` and `.ts` rely on `.nfo` stream metadata for codec info and duration. Symlinks are skipped (`O_NOFOLLOW`). Serves byte ranges for seeking, and tracks favorites, resume positions and played items per user. Without an NFO or imported title, a file name becomes a clean title: release tags such as `1080p`, `x264` and Radarr's `Bluray-1080p` are cut, and a closing `(2010)` becomes the movie's year. |
| Chapters | Reads chapter marks from Matroska and WebM (the default edition) and from the MP4 `chpl` list that ffmpeg and mp4v2 write. Items with chapters carry Jellyfin `Chapters` (`StartPositionTicks`, `Name`); items without them omit the field. Web catalog pages use `EnableChapters=false` to skip chapter lists. Item details always include available chapters. A QuickTime chapter text track is not listed as a subtitle. |
| Subtitles | Serves sidecar `.srt` and `.vtt` files (not `.ass`/`.ssa` sidecars) and embedded SubRip, ASS/SSA, WebVTT and `mov_text` tracks from MKV, WebM, MP4, M4V and MOV as WebVTT. Every deliverable track has a `DeliveryUrl`; embedded tracks keep `IsExternal: false`. Converted text lives in a 64 MiB disk cache at `<state_dir>/subtitle-cache`. Image subtitles (PGS, VobSub, DVB) have no `DeliveryUrl`: use OCR or a text replacement. |
| Jellyfin API subset | Implements v10 and v12 route shapes for views, search, item details, episodes, Next Up, playback reports, sessions, health, and library refresh (`POST /Library/Refresh`, `POST /Library/Media/Updated`). |
| Direct play | Checks `DeviceProfile.DirectPlayProfiles` (container, video codec, audio codec), `MaxWidth`, `MaxHeight`, `MaxStreamingBitrate` and `MaxAudioChannels` during `PlaybackInfo`. Automatic audio selection skips commentary when a film track exists. An explicit compatible audio track selection still works. An incompatible profile gets `NoCompatibleStream` with an empty `MediaSources` array. Dolby Vision MP4 with an HDR10, SDR or HLG base layer plays as HEVC or H.264; Dolby Vision without a base layer (such as profile 5) needs `dvh1`/`dvhe` or a `VideoRangeType` condition with `DOVI`. Other `CodecProfiles` (such as H.264 10-bit or `hev1` vs `hvc1` MP4 tags) and `SubtitleProfiles` are not validated server-side, so check them in the audit and on device. VOD HLS requests are rejected. |
| Parental controls and rating caps | Recognizes US MPAA and TV ratings only (`APPROVED`, `G`, `PG`, `PG-13`, `R`, `NC-17`, `TV-Y`, `TV-Y7`, `TV-Y7-FV`, `TV-G`, `TV-PG`, `TV-14`, `TV-MA`, `TV-X`, `TV-AO`, with `Rated `/`US:`/`USA:` prefixes and standard TV descriptors). Any rating cap blocks Live TV (`403`) and every missing movie/series rating, non-US or unknown label, or explicitly unrated rating, including empty `<mpaa>`, `NR` and `Unrated`. The strictest of the series, season and episode ratings wins; seasons and episodes inherit their parent rating only when their own rating tag is absent. Library views stay visible, and the cap is enforced through playback. |
| Browser auth | Passkeys (WebAuthn) only; no web password login. Requires trusted HTTPS hostname on LAN (bare LAN IPs fail; `localhost` works only locally). |
| Passkey setup | A one-time setup code (`corrosion CONFIG setup-code` offline, or loopback `POST /auth/setup-code` while running) registers the first administrator passkey at `/#setup`. The code lasts 24 hours and allows five attempts. Once that passkey exists, `/auth/bootstrap` and setup codes close permanently. An administrator can issue a single-use passkey invite for an existing account; it lasts 24 hours across restarts unless explicitly revoked. |
| Account management | Administrators manage users, invites and server controls from a separate `#/admin` portal, and can grant or revoke administrator access on other users (`POST /account/users/{id}/admin`). Only an administrator assigns a Quick Connect code, app password or passkey invite to another user. `GET /account/users?q=&limit=&offset=` searches users with exact, prefix, then substring ranking. `GET /account` returns a bounded `Users` list and `UsersTotal`, and `GET /account/devices?all=1` returns the hub device list. The web pickers show chips for up to 8 users and switch to a searchable combobox above that, so a server with 1,000 or more users stays usable. |
| TV and native app access | Preview and approve a six-digit Quick Connect code; administrators can choose the TV profile. Older clients use a revocable lowercase app password in three groups of three characters (`xxx-xxx-xxx`). The web UI has no password login. Configure `apple_app_ids` and `android_apps` in `server.json` to serve `/.well-known/apple-app-site-association` and `/.well-known/assetlinks.json` and enable native in-app discoverable passkeys (`POST /auth/passkey/login` + `finish` with `native: true`). Without native domain association, the Apple app falls back to `#/connect?code=…&return=corrosion` in a system browser sheet, returning to `corrosion://connected` after the explicit Approve tap. |
| Web UI | The executable embeds an Apple TV–style interface: a featured title, poster rows, Up Next, a Search tab, an A–Z jump row for the D-pad, playback controls, account management and a TV connection screen. Movies and Shows reuse cached shelves and refresh stale data in the background. BlurHash placeholders fill posters before the image loads. Ended episodes show an "Up next in 5" card naming the next episode in series order (with Play now and Cancel, which closes the player) and start it from the beginning; with autoplay off, the player stays on the ended episode. **Account → Playback** saves two switches per browser (`localStorage`): **Play next episode automatically** (default on) and **Ask if I'm still watching** (default off, disabled while autoplay is off). It follows the Apple TV app's remote behavior: in Live TV, ↑/↓ reveal and step a channel picker that tunes once the presses stop, and ←/→ open the Guide drawer; on a detail page, focusing a season shows its episodes, and Start Over, Watched and Favorite open from round glyphs into labeled pills. On a Surface Duo or an Android foldable, the Clamshell posture puts video on the upper screen and controls plus the live channel list on the lower one; the Tent posture shows full-bleed video with controls at the bottom. |
| Search | Pure-Rust typo-tolerant ranked search in Search tab and `/Search/Hints`. Case/Latin-diacritic folding; ranks title words > prefixes > compact titles > typos > overview; includes Live TV channels; no fuzzy match on short words/numbers. |
| Artwork & static cache | Resized artwork cached in 256 MiB bounded disk cache at `<state_dir>/thumb-cache`. Static assets send `ETag` + `304`; scripts/styles/manifest use `public, no-cache`; icons use `public, max-age=86400`. |
| Operations | Sanitized JSONL on stderr. Each request records a normalized route, method, allowlisted client label (including `Swiftfin`, `Infuse`, `Jellyfin Media Player`, `Jellyfin Web`, `Findroid`, `Streamyfin`, `Roku`, `Android TV`, `Apple TV`, `Neptune`, `Channels`, `TellyFlip`, `Moonfin` and Corrosion clients), device label, version, status, bytes and latency, and playback rejections include a reason. Unknown client strings log as `other`. Protect proxy logs separately. |

## Optional Cargo feature islands

Default build enables all three islands. Sizes below are unstripped static `x86_64-unknown-linux-musl` releases ([measurement procedure](CONTRIBUTING.md#cross-build-and-measurements)) for Core plus **only** the named island.

| Island | Additions | Total bytes | Selection rule |
|---|---|---:|---|
| Core (`--no-default-features`) | Local VOD, passkeys, Quick Connect, app passwords, embedded UI. | 9,111,280 | Default starting target; add islands only when required. |
| `live-tv` | M3U tuners, prioritized XMLTV guides, channel mapping, shared slots, MPEG-TS and HLS, guide controls and `/LiveTv/*`. The M3U `group-title` becomes the channel's `Tags` entry, so the guide filters by category. From 891 px the web Live TV page is the Guide time grid alone (channels down, half-hour slots across, arrow keys between programmes); narrower windows get an on-now channel list. The group pills sit under the programme details. On Live TV the nav Search button (or `/`) opens a channel and show search field in the guide instead of the Search page; it hides again when empty, and Escape clears it, then closes it. A sideways swipe or Shift+wheel moves the grid half an hour, and the Now chip returns. The in-player Guide drawer has the same filter. In a Guide window at least 600 px tall, only the rows scroll. On a big screen (from 1280×760 px) the Guide works like the Apple TV guide: a muted live preview of the focused or hovered channel tunes after 2 s beside the programme details, and opening the previewed channel hands its lease to the player. Any account with a rating cap gets `403` for Live TV. Adds CRC, HTTP streaming and [hls.js](web/hls.LICENSE). | 13,970,680 | Skip it if nobody watches live channels. |
| `oidc` | OIDC discovery, redirect/callback with PKCE, state, nonce, subject mapping. Adds `openidconnect` + HTTPS client. | 13,747,464 | Enable only if external SSO is required beyond passkeys. |
| `jellyfin-import` | Reads a consistent Jellyfin 10.11+ unified `jellyfin.db` snapshot once and copies users, caps, played state, favorites and resume positions by exact path and type. Disabled accounts are skipped; Jellyfin admin flags are not imported (grant extra admins in `#/admin`); per-folder restrictions block Live TV only and still expose all VOD folders. The repeatable `import-metadata` command copies artwork, ratings, overviews, genres, episode numbers and BlurHash values into `state.json.meta`. Adds `rusqlite` and bundled SQLite. | 10,846,320 | Skip it for a new library, Jellyfin 10.10 or older (split `library.db`), or after the import. The server keeps its own JSON state. |

- `live-tv` and `oidc` share HTTP/TLS deps (sizes are non-additive).
- Core includes XML parsing (`.nfo`). Inspect Core production deps: `cargo tree --no-default-features -e normal`.

### Live TV constraints

- Any rating cap returns `403` on all Live TV routes.
- Concurrent viewers on the same channel share one upstream connection with independent leases; optional global and per-playlist limits count distinct upstream channels; interrupted streams reconnect automatically.
- Apple, Android and supported web players on the same server automatically align playback across accounts and networks. Each screen pauses independently. Standard and Better Picture feeds have separate clocks. See [Watching Live TV together](docs/HOW-TO-USE.md#watching-live-tv-together).
- Per-channel ring buffer: ≤6 segments, ≤8 MiB each, zero temp files.
- Invalid XMLTV responses preserve the last valid guide. Sources must be MPEG-TS or unencrypted HLS with TS segments.
- **Max streams:** `POST /account/tuner` `{"slots": n}` (or Admin → Server), `0` for unlimited or a positive integer, persists in `state.json`, overrides `tuner.slots`. Applies to new tunes immediately without dropping active streams.
- **Refresh:** `POST /LiveTv/Refresh` (or Refresh guide in Admin). Auto-refreshes every 4h on success; retries with backoff on failure.
- **Live-only mode** activates with playlists and no configured library paths. A failed playlist refresh keeps that source’s last working channels in memory while other sources update. User managers can maintain standard accounts and their Live TV permissions.
- **Leases:** A positive global limit without `playlist_slots` keeps the legacy two leases per device (third evicts oldest). Idle direct MPEG-TS viewers reap after `idle_ms`.
- **Better Picture:** When a stream response sends a same-origin `Link: <...>; rel="alternate"` header whose `HEAD` returns `X-Quality` (≤16 characters), `GET /LiveStreams/Better?LiveStreamId=` returns that label and an `OpenToken` without taking a slot. `POST /LiveStreams/Open` opens the alternate feed on its own hub and lease (2× first-keyframe wait), returning `429` when no slot is free or the device already holds two leases, without evicting any viewer or dropping an existing lease. Feeds are not time-aligned, so a swap can jump a few seconds.
- **Guide intake:** Streaming XMLTV parser (never buffers whole document); gzip detected by magic bytes (`.xml.gz` or `Content-Encoding: gzip`); accepts `<!DOCTYPE>`. Caps: 1 GiB decoded, 512 MiB wire, 128 MiB playlist, 1 MiB XML event.
- **Channel logos:** Priority `tvg-logo` > XMLTV `<icon>`. Server-fetched with SSRF guards: public unicast per hop, ≤5 redirects, no HTTPS→HTTP downgrade, 2 MiB max, 5 s deadline; decoded and re-encoded via `image`, served at `/Items/{id}/Images/Primary`.
- **HTTP stream redirects:** `tuner.allow_http_stream_redirects` defaults to `false`. Enable only when provider HTTPS stream URLs redirect to HTTP edge servers. Playlists/guides never downgrade.

### Runtime switches

- Disable Live TV at runtime: omit `tuner` or leave `playlists`/`guides` empty.
- Disable OIDC at runtime: omit `oidc` or set `null`.
- Inactive feature routes return `404`; UI hides controls; existing OIDC sessions fail while OIDC is inactive.
- Builds compiled without an island reject active config or CLI commands for that island. Rebuild to strip code/deps.

## Out of scope (do not implement)

- **VOD transcoding / on-the-fly remuxing:** Serve files as stored. Browsers typically reject AC-3/E-AC-3, HEVC, and MKV; native TV/mobile apps support wider codecs. Use [ingest remux](docs/HOW-TO-USE.md#preparing-a-direct-play-library-optional-ingest-remux) or run Jellyfin beside Corrosion.
- **VOD HLS generation:** Reject VOD HLS routes.
- **Per-folder, per-channel and tag access control.** Corrosion uses parental rating caps and an account-level Live TV switch; it does not isolate VOD libraries by folder or tag.
- **Collections (BoxSets), multi-version movie merging and People/Cast metadata.** Every video file in a movie folder indexes as its own title; movie `.nfo` `<set>` tags only order "You Might Also Like" and do not create BoxSet items or a Collections view.
- **Live TV DVR recordings and HDHomeRun tuners.** Live TV supports M3U playlists and XMLTV guides only, with no scheduled recordings.
- **Symlinked media and sidecar `.ass`/`.ssa` files.** Media scans skip symlinks (`O_NOFOLLOW`). Embedded ASS/SSA tracks convert to WebVTT; sidecar subtitles must be `.srt` or `.vtt`.
- **Music/audio libraries:** Out of scope (movies/episodes keep their audio tracks).
- **Metadata scraping:** Out of scope. Generate `.nfo` (with `<mpaa>`) and sidecar artwork externally via Radarr/Sonarr Kodi/Emby metadata or tinyMediaManager.
- **Plugins, trickplay, intro detection, SyncPlay, user playlists:** Out of scope. Keep empty compatibility stubs for polled routes only.
- Footprint reference: 9,315 Rust LOC vs 208,464 C# LOC in [Jellyfin 10.11.0](https://github.com/jellyfin/jellyfin/releases/tag/v10.11.0) (different scope and language).

## Native clients

**Preview (pre-hardware E2E).** The [first-party clients](clients/) still need end-to-end tests on physical devices.
Native Apple and Android players order playable versions by descending bitrate for initial selection and fallback, with unknown bitrates last.
Web, Apple (iOS/iPadOS/tvOS/macOS) and Android TV all support episode autoplay and the opt-in **Ask if I'm still watching** setting (default off; pauses autoplay after 3 ended episodes or 90 minutes without viewer input, offering **Continue watching** and **Stop** with no timeout).

For v0.1.0, use the embedded Web UI or a Jellyfin-compatible TV app. See the [native build notes](docs/native-clients.md).

| Client | Behavior | Verified |
|---|---|---|
| [Apple](clients/apple/) | SwiftUI and AVFoundation on tvOS 26, iOS 26 and macOS 26. Layered Liquid Glass icon on iPhone, iPad and Mac, parallax icon on Apple TV. Two-step Corrosion/Jellyfin sign-in with native passkeys and Quick Connect, direct play (plus Jellyfin HLS fallback), Live TV with guide and Apple TV Better Picture (loads an alternate feed behind the playing picture with a 12 s limit, frame-ready swap, per-channel memory, and fallback to the standard picture), iOS Picture in Picture, compact icon title actions on narrow iPhones, Now Playing, AirPlay, pull-to-refresh, context menus, haptics, Dynamic Type, Recently Added on Apple TV Top Shelf and in the default iOS widget, optional Up Next widget, Quick Actions, Handoff, Siri/Spotlight, reachability, iPadOS keyboard shortcuts, foldable Clamshell playback deck, and macOS [Couch Mode](clients/apple/README.md#mac-couch-mode) (trackpad navigation, on-device voice search, on-screen keyboard, and the Apple TV Live TV guide with a muted preview). | macOS unit tests and real-server `CorrosionE2ETests` pass; Better Picture compiles for generic tvOS with Xcode 27.3 (tvOS 27.3 SDK, `CODE_SIGNING_ALLOWED=NO`) but has not been tested on a real Apple TV. |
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

## Verification levels

| Layer | Scope |
|---|---|
| Local Rust tests | Synthetic media, Jellyfin v10/v12 routes, rating caps, auth, mock OIDC IdP, read-only SQLite fixture, Live TV fault injection. |
| Local audit tests | `scripts/test_audit.py` proves offline DB, log and media auditing plus strict redaction on synthetic fixtures. |
| Local Chromium (`tests/browser.cjs`, `tests/ui-eval`) | Embedded UI, virtual passkeys, Quick Connect, app passwords, direct play, codec rejection, episode autoplay and still-watching prompt, live playback, VOD-only Account check. |
| Physical hardware | Not covered by automated tests. Verify Infuse, Swiftfin, Neptune, Jellyfin Media Player, Android TV, and Roku on target hardware/app versions for every required container, codec, audio track, and subtitle format. File gaps per [CONTRIBUTING.md](CONTRIBUTING.md). |
