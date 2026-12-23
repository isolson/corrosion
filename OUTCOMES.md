# Corrosion outcomes and acceptance criteria

Corrosion is a standalone Rust media and Live TV server targeted at `https://tv.example.com`.
This document states desired outcomes, hard constraints, and observable acceptance tests. It intentionally leaves internal architecture and design choices to the implementer.

---

## 1. Direct-play VOD (zero VOD transcoding)

### Outcomes
- With periodic scans enabled, discover manual additions and later metadata without a refresh request. Optional genre rules apply to the warm index and each scan. Preserve source tags and rating restrictions. See the genre tests in `src/tests/scan.rs`.
- Index and serve movie and TV series libraries from configured filesystem directories (reading local `.nfo` metadata, local artwork, external subtitles, and media stream metadata, including embedded subtitle tracks).
- Serve standard Jellyfin clients used in the household:
  - **Apple TV / iOS / Android / Desktop:** Swiftfin, Infuse, Neptune, Channels, TellyFlip, Moonfin, Jellyfin iOS, Jellyfin Android TV, Findroid, Streamyfin, Jellyfin Media Player, Jellyfin Web.
  - **Roku:** HEVC-capable Jellyfin Roku client.
  - **Internal automation:** scheduled jobs (`GET /Sessions`, `POST /Library/Refresh`, `POST /Library/Media/Updated`, `POST /Items/{id}/Refresh`, `GET /System/Info`, `GET /health`).
- Support core Jellyfin browse and discovery flows across both v10 and v12 route shapes used by those clients:
  - Library views (`/Users/{id}/Views`, `/UserViews`), item listing and detail (`/Users/{id}/Items`, `/Items`, `/Users/{id}/Items/{id}`, `/Items/{id}`), `/Items/Latest` and `/Users/{id}/Items/Latest`, `/UserItems/Resume` and `/Users/{id}/Items/Resume`, `/Shows/NextUp`, `/Shows/{id}/Seasons`, `/Shows/{id}/Episodes`, `/Items/{id}/Similar`, `/Movies/Recommendations`, `/Genres`, `/Items/Filters`, `/Items/Counts`, `/Search/Hints`.
  - Artwork delivery (`/Items/{id}/Images/{Primary,Backdrop,Logo,Thumb}`) with requested sizing/format handling.
  - Clean stub responses for client-polled unused endpoints (`/SyncPlay/List`, `/MediaSegments/{id}`, `/SpecialFeatures`, `/LocalTrailers`, `/ThemeSongs`, `/ThemeMedia`, `/AdditionalParts`).
- Direct-play video streaming via `GET` and `HEAD /Videos/{id}/stream` with HTTP `206 Partial Content` byte-range seeking and external subtitle delivery (`WebVTT` / `SRT`).
- **Chapters.** A Matroska or WebM file's default edition (else its first visible, unordered edition) and an MP4 `chpl` list become `Chapters: [{StartPositionTicks, Name}]` in start order, without hidden or disabled chapters. A file without chapters has no `Chapters` field. A QuickTime chapter text track (named by another track's `tref/chap`) is not a `MediaStreams` entry. `src/tests/scan.rs` and the E2E harness cover both containers.
- **Embedded text subtitles.** A SubRip, ASS/SSA, WebVTT or `mov_text` track inside an MKV, WebM, MP4, M4V or MOV file appears in `MediaStreams` with `IsExternal: false`, `IsTextSubtitleStream: true`, `DeliveryMethod: "External"` and `DeliveryUrl: "/Videos/{id}/{id}/Subtitles/{index}/Stream.vtt"`. It keeps the container's `Language`, `Title`, `IsDefault` and `IsForced` and adds a `DisplayTitle`. That route converts the track to WebVTT under normal auth and rating checks. One pass over the file converts every text track. At most two passes run at once. Results are cached in `<state_dir>/subtitle-cache`, keyed by path, device, inode, size, mtime and stream index. Corrosion never writes beside or into a media file. Image subtitles (PGS, VobSub, DVB) and encrypted tracks are listed without a `DeliveryUrl`, and their route returns `404`. Client rule: a Subtitle stream with a `DeliveryUrl` is deliverable as WebVTT at that URL, whatever `IsExternal` says.
- Track per-user playback state: played status (`/Users/{id}/PlayedItems/{id}`), resume position and active playback reporting (`/Sessions/Playing`, `/Sessions/Playing/Progress`, `/Sessions/Playing/Stopped`, `/Sessions/Capabilities/Full`), favorites, and optional parental rating caps (`MaxParentalRatingScore`).
- **Parental rating rule.** Only accounts with no cap (`MaxParentalRatingScore == None`) can see or play unrated movies, series or episodes. Keep library views visible to all users. A season or episode inherits its parent rating only when it has no rating tag of its own (matching Kodi/Sonarr/Jellyfin `tvshow.nfo` metadata). Apply the strictest explicit rating across the series, season and episode. A multi-episode NFO takes the strictest rating of its episodes. An explicitly unrated season or episode blocks playback for every capped user. Treat missing ratings on movies/series, empty `<mpaa>` tags, `NR`, `Unrated`, `Not Rated`, and every unrecognized label (including `TV-PG-BOGUS`) as unrated. Deny them in browse, item details, playback negotiation and streaming for every configured cap, including `0` and `u32::MAX`. A numeric score or parent rating cannot override an explicit unrated tag.
- Support one-shot read-only import of users and per-user watch state (played, resume position, favorites) from an existing Jellyfin SQLite database (`jellyfin.db`).

### Hard constraint: no VOD transcoding
- Corrosion does **not** transcode VOD files.
- During `POST /Items/{id}/PlaybackInfo`, Corrosion evaluates the item's container, video codec, and audio codec against the client's `DeviceProfile.DirectPlayProfiles`. Automatic audio selection skips commentary when any non-commentary audio track exists. An explicit `AudioStreamIndex` can select any compatible track.
- If the client cannot direct-play the item (for example, an HEVC file requested by a non-HEVC device such as a Peloton tablet), `PlaybackInfo` returns a clean Jellyfin incompatibility error (`ErrorCode: "NoCompatibleStream"`, empty `MediaSources`) so the client displays a playback error to the user instead of hanging.
- Direct requests to VOD HLS transcode routes (`/Videos/{id}/master.m3u8`, `/Videos/{id}/main.m3u8`, `/Videos/{id}/hls1/...`) are rejected cleanly with a clear error status rather than spawning a transcoder.

### Explicit non-goals
- No VOD transcoding or VOD HLS generation.
- No music/audio libraries (handled by Navidrome).
- No trickplay generation, intro-skipper/media segments, user playlists, SyncPlay sessions, or third-party plugin runtime.

---

## 2. Robust Live TV / IPTV

### Outcomes
- Support M3U tuner sources and multiple prioritized XMLTV EPG guide sources with explicit channel-to-guide mapping.
- Expose standard Jellyfin Live TV endpoints used by Roku, Android TV, Apple TV (Neptune, TellyFlip, Channels), and the Web UI:
  - `/LiveTv/Channels`, `/LiveTv/Programs`, `/LiveTv/Programs/Recommended`, `/LiveTv/Programs/{id}`, `/DisplayPreferences/livetv`, live stream playback (`live.m3u8` / segments / direct stream), `/LiveStreams/Close`, and `DELETE /Videos/ActiveEncodings`.
- Validate downloaded XMLTV data before replacing an existing guide. An HTTP 200 HTML login page, empty response, or malformed XML must never wipe a valid existing guide.
- Send the configured custom tuner `User-Agent` on all upstream M3U, probe, and stream requests.

### Reliability and fault-tolerance requirements
Every failure mode observed in upstream Jellyfin Live TV must be prevented and verified by automated fault-injection tests:
1. **No global tune-in blocking:** A slow or stalled upstream open on Channel A must not block or delay tune-in on Channel B. Connect, response-header, and first-media-byte deadlines must be enforced.
2. **Reject HTTP errors fast:** Upstream HTTP 403, 404, 5xx, or non-media (e.g., HTML) bodies must fail immediately and never be buffered as media or reported as an open stream.
3. **Strict provider connection limits with shared viewing:** Configured simultaneous connection limits must be enforced atomically across both MPEG-TS and HLS upstreams. Multiple concurrent viewers watching the same channel must share a single upstream provider connection.
4. **Bounded buffer and clean joins:** Per-channel buffering must stay strictly bounded in memory/storage (no unbounded temp files), and late joiners must start cleanly on valid stream packet/keyframe boundaries.
5. **Isolated viewer leases and zero tuner leaks:** Each viewer receives a unique lease identifier. Closing a stale viewer must never interrupt another viewer's stream. Disconnected clients or abandoned HLS viewers must release their leases and close idle upstream connections promptly.
6. **Automatic upstream reconnect:** Transient upstream drops or stalls must recover automatically by reconnecting upstream while keeping attached downstream viewers alive.
7. **Zero credential leakage:** Provider M3U, EPG, and stream URLs must never appear in logs, error messages, HTTP responses, telemetry, or unredacted caches.

---

## 3. Authentication and built-in Web UI (`tv.example.com`)

### Web Media UI boundary and visual acceptance

- **Initial release.** Keep the browser code and assets in `web/`. Embed them in the binary. Use HTTP/JSON for account, catalog, playback, guide and operator controls. Use standard browser redirects for OIDC. Test the flows with local fixtures.
- **Follow-up visual target.** Match the Apple TV app on Apple TV pixel-for-pixel at the reference viewport. Match layout, typography, translucent glass pill navigation, full-bleed hero carousel, 16:9 Up Next cards and 2:3 poster rails. Match the spring response of buttons, focus and hover elevation, and smooth view transitions.
- Verify the visual pass with approved reference captures, screenshot comparisons and keyboard, pointer and reduced-motion tests. Keep the Rust API unchanged for presentation changes.
- **Phones.** Every screen works on iPhone Duo folded (466×678), iPhone Duo unfolded (890×626), iPhone (390×844) and compact (320×568). That covers sign-in, Connect a TV, Home, Movies and Shows A–Z, Search, detail, player, Live TV, Settings and the admin rows. Screens have no horizontal overflow and no floating chrome over content at rest. Touch targets are at least 44 px. Text is at least 12 px and inputs at least 16 px, and axe-core finds no serious or critical WCAG 2.2 AA violations. With the soft keyboard open (466×298 and 390×414), the focused input stays on screen and uncovered. `tests/browser.cjs` `phones()` checks every case.
- **Big-screen Live TV guide.** A TV-connected computer or a large window gets the Apple TV guide. From 891 px the Live TV page is the Guide grid alone: no title, channel count, view switcher, axis buttons or Refresh button (the Admin portal refreshes the guide). From 1280×760 px, the Guide grid shows a muted 16:9 live preview at the top left, the focused programme beside it (channel number and name, LIVE badge, title, time range, overview) with the group pills under it, the half-hour axis below, and the channel × time grid in the rest of the window. Narrower windows keep the programme details without video. On the Live TV tab, the nav Search button and `/` open a search field in the guide that filters in place and never navigates to `#/search`; other tabs keep the Search page. The field hides when it is empty and loses focus. Escape clears the term, and a second Escape closes the field and returns focus to the programme on now. Up from the top row reaches the open field, else the selected pill; Down from a pill enters the grid. A sideways swipe or Shift+wheel pages the window half an hour; the Now chip returns to now and hands focus to the grid. Phones keep the title, field and pills above the channel list. From 891×600 px only the rows scroll, in their own region; the top never moves, keyboard focus moves keep the focused row in view, and no row draws or takes a click above the axis or behind the nav. Shorter windows scroll the page under a sticky head with the same guarantee. The preview tunes the focused or hovered channel after it rests for 2 s, the same dwell as the Apple TV and Android TV guides, and shows the channel logo, a spinner or "Channel unavailable" until video plays. It holds at most one lease: it closes the old lease before every tune, closes a superseded lease, and stops when the page leaves the Live tab or the Guide view, hides, or opens the player. Opening the previewed channel hands its lease and stream to the player without a second `PlaybackInfo`; opening another channel closes the preview lease first. `tests/browser.cjs` `liveGuide()` checks every case.

### Outcomes
- Serve a mobile-friendly built-in Web UI directly from the Corrosion server at `https://tv.example.com`:
  - **Passkeys (WebAuthn)** are the local browser sign-in method. Remove the password form and reject `POST /auth/password` with 404 or 405. Only the configured API key can start administrator setup.
  - **Passkey invites** let an administrator onboard or recover an existing account. A link expires in 24 hours. Allow one successful registration and sign in that user. Reject expired, revoked, invalid and used links. Keep the invite pool bounded and separate from other login flows. Clear the invite fragment on page load. Send the token only in POST bodies. Hide tokens from lists and logs.
  - **Generic OIDC:** Configurable standard OpenID Connect login ready to connect to any identity provider (discovery, PKCE/state/nonce validation, user mapping).
  - **Web player:** Browse movies, shows, and Live TV; direct-play compatible media in browser; show a clear error when the browser cannot direct-play a file's codec.
  - **Quick Connect approval:** A signed-in user can preview the TV and app before approving a six-digit code. Limit previews and failed approvals by user ID across sessions. Only administrators can select another profile. Apply the selected profile’s rating cap to the TV.
  - **App sign-in link:** `#/connect?code=<6 digits>&return=corrosion` fills the code and shows the preview, after passkey sign-in if needed. It never approves without a tap, because a link can carry another person's code. After a successful approval, `return=corrosion` navigates to exactly `corrosion://connected`. Any other value is ignored, and so is any code that isn't exactly six digits.
  - **Operator and account controls:** Separate the Admin portal (`#/admin`) from the viewer UI. View active sessions, inspect active Live TV tuner slots and EPG guide health, trigger library/EPG refreshes, manage users (including granting and revoking administrator access) and active devices, and generate/revoke per-user app passwords.
- **Jellyfin Quick Connect (primary client auth):**
  - Implement `GET /QuickConnect/Enabled`, `POST /QuickConnect/Initiate`, `GET /QuickConnect/Connect`, `POST /QuickConnect/Authorize`, and `POST /Users/AuthenticateWithQuickConnect` so standard Jellyfin TV/mobile clients sign in without typing passwords.
- **Compatibility fallbacks:**
  - Accept per-user app passwords only at `POST /Users/AuthenticateByName`. Return a native access token without a browser cookie. Generate three groups of three unambiguous lowercase characters (`xxx-xxx-xxx`). Match case and hyphens exactly. Store only digests.
  - Show each app password label, creation time, last sign-in and active session status. Revoking a password must immediately revoke all its sessions and Live TV leases. Report the app, device, user, sign-in method, last activity and current title in `/account/devices` and active playback in `/Sessions`.
  - Support API keys via `Authorization: MediaBrowser ... Token="..."` for automation clients.
  - Support `GET /System/Info/Public` and `GET /Users/Public` as expected by Jellyfin client onboarding flows.

---

## 4. Observability, deployment, and verification

### Outcomes
- Emit structured, sanitized request telemetry (normalized route, allowlisted client app/device/version including `Swiftfin`, `Infuse`, `Jellyfin Media Player`, `Jellyfin Web`, `Findroid`, `Streamyfin` and first-party/household clients, status, bytes, latency, direct-play rejection reason) with tokens, passwords, API keys, and provider URLs strictly redacted.
- Provide a read-only, strictly redacted local Jellyfin evaluation script (`scripts/audit.py`) covering snapshot schema detection (10.11+ unified vs 10.10 split), WAL refusal, 30-day VOD/Live playback, device/permission/rating/path-match and `MediaStreamInfos` summaries, fail-closed FFmpeg log categorization (VOD vs Live TV), and fast strided per-root `ffprobe` media summaries — verified offline with synthetic fixtures and redaction canaries (`scripts/test_audit.py`).
- Build as a standalone Rust binary targeting Linux `x86_64-unknown-linux-musl` for Debian 12 behind nginx at `tv.example.com`.
- Provide comprehensive automated tests covering every desired capability above locally without live host access:
  - VOD library indexing, `.nfo`/artwork/subtitle handling (including embedded text subtitle fields, WebVTT conversion, cache reuse and image-subtitle exclusion on synthetic MKV and MP4 files), byte-range streaming, watch state, parental rating filtering, and `jellyfin.db` import.
  - Direct-play negotiation returning `NoCompatibleStream` for unsupported codecs (including HEVC on non-HEVC clients) and refusing VOD HLS transcode requests.
  - Live TV mock-provider fault suite proving every reliability requirement (stalled open isolation, 403/HTML rejection, shared single-slot multi-viewer fanout, slot limit enforcement, stale-close isolation, disconnect leak cleanup, upstream drop reconnect, XMLTV bad-payload protection, custom `User-Agent`, and zero URL leakage in logs).
  - Auth end-to-end tests: Passkey (WebAuthn) flow, generic OIDC flow against a local mock IdP, Quick Connect initiate → web authorize → client token exchange, app-password fallback, and API key auth.
  - Web UI asset serving, API integration, and secret-redaction checks.

---

## 5. Native clients

Implementation notes: [docs/native-clients.md](docs/native-clients.md).

### Outcomes
- Ship first-party clients for Apple TV, iPhone and iPad, macOS and Android TV under `clients/`. Each one follows its platform's navigation, focus and player conventions and the product grammar of [docs/apple-tv-ui-spec.md](docs/apple-tv-ui-spec.md).
- Sign in with Quick Connect first and an app password as the fallback. Keep the session in the platform keystore. On Apple platforms, sync the session and server history through iCloud so a second device signs in without a new code.
- Browse Movies, Shows, Up Next, genres, search and detail with seasons and episodes. Play by direct play through the system player, resume, report progress, mark played and favorite.
- Watch Live TV with a guide, a player HUD, channel zapping and lease release on exit.
- On the Android TV guide, keep only the muted preview, the focused programme, the M3U group pills and the time axis above the grid. Search filters the grid in place by channel and show while Live TV is selected. Channel refresh stays in the web Admin portal.
- On Apple TV, the Mac and the web player, change channels from a remote or keyboard the same way: the first up or down reveals a channel picker, later presses step it, and it tunes once they stop or at once on Select.
- On Mac, browse, search, play and change channels with a trackpad alone. Restore the pointer outside the active window and keep the display awake during playback.
- In Mac Couch Mode, show the Apple TV Live TV guide: a muted preview and programme info above a channel × time grid with the same paging and the same single preview lease. A Mac window outside Couch Mode keeps the channel cards. Guide rows never draw over the header, the preview or the tab bar.
- On Apple TV and in Mac Couch Mode, keep the guide's header to the preview, the programme info and the playlist's categories under it. Search on Live TV filters the guide in place from a field beside the categories, shown only while in use or holding a term. Back clears it, then closes it. Channel refresh lives in Settings, not the guide.
- On a foldable iPhone in Clamshell, show video on the upper half and the player controls (or the Live TV channel list) on the lower half, with nothing on the fold.
- Show the direct-play incompatibility as a clear message, never a hang.

### Acceptance
- Automated tests with mock servers cover sign-in (Quick Connect polling, app password, 401 recovery), credential lifecycle, home composition, resume, playback reporting payloads, guide now/next, guide group pills and in-guide search, zapping order and lease release. `ClamshellTests` cover the fold posture decision.
- `SessionTests` and `CouchTests` prove the surf picker reveals first, steps, and tunes only on commit, on Apple TV and in Mac Couch Mode. `tests/browser.cjs` proves the same on the web player.
- Mac tests cover gesture classification, focus, search and keyboard fallback, lease ordering and display assertions. `CouchGuideTests` prove the guide appears only in Couch Mode, its header holds only the preview, the programme and the categories, search opens beside the categories and filters in place, its × shows only with a term and clears it without closing the field, Back clears and then closes it, the remote steers and pages the grid, the preview holds one lease through window, hide and player changes (and keeps playing across an app switch) and hands it to the player, the in-player drawer expands into the grid and back, and the rows scroll in a clipped view. `GuideGridClipTests` prove the clipping on Apple TV, and `GuideSearchTests` the Back order on both. `clients/apple/scripts/check-mac-sandbox.sh` checks sandbox settings and linked APIs.
- `swift build` and `swift test` pass for the shared package and the macOS app. `./gradlew assembleDebug testDebugUnitTest` passes for Android TV.
- The tvOS and iOS targets build in Xcode from `clients/apple/project.yml`. Record any target not built on the development host in the PR.
