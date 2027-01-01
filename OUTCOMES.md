# Corrosion outcomes and acceptance criteria

Target deployment: standalone Rust media and Live TV server at `https://tv.example.com`.
Defines required outcomes, hard constraints, and automated verification criteria. Internal architecture remains implementer-defined.

---

## 1. Direct-play VOD (zero VOD transcoding)

### Required outcomes
- With periodic scans enabled, discover manual additions and later metadata without a refresh request. Optional genre rules apply to the warm index and each scan. Preserve source tags and rating restrictions. See the genre tests in `src/tests/scan.rs`.
- Index and serve movie and TV series libraries from configured filesystem directories (reading local `.nfo` metadata, local artwork, external subtitles, and media stream metadata, including embedded subtitle tracks).
- Serve target Jellyfin clients:
  - **Apple TV / iOS / Android / Desktop:** Swiftfin, Infuse, Neptune, Channels, TellyFlip, Moonfin, Jellyfin iOS, Jellyfin Android TV, Findroid, Streamyfin, Jellyfin Media Player, Jellyfin Web.
  - Roku: HEVC-capable Jellyfin Roku client.
  - Automation: `GET /Sessions`, `POST /Library/Refresh`, `POST /Library/Media/Updated`, `POST /Items/{id}/Refresh`, `GET /System/Info`, `GET /health`.
- Implement v10 and v12 Jellyfin browse/discovery routes:
  - `/Users/{id}/Views`, `/UserViews`, `/Users/{id}/Items`, `/Items`, `/Users/{id}/Items/{id}`, `/Items/{id}`, `/Items/Latest`, `/Users/{id}/Items/Latest`, `/UserItems/Resume`, `/Users/{id}/Items/Resume`, `/Shows/NextUp`, `/Shows/{id}/Seasons`, `/Shows/{id}/Episodes`, `/Items/{id}/Similar`, `/Movies/Recommendations`, `/Genres`, `/Items/Filters`, `/Items/Counts`, `/Search/Hints`.
  - Artwork delivery: `/Items/{id}/Images/{Primary,Backdrop,Logo,Thumb}` with sizing/format parameters.
  - Empty compatibility stubs: `/SyncPlay/List`, `/MediaSegments/{id}`, `/SpecialFeatures`, `/LocalTrailers`, `/ThemeSongs`, `/ThemeMedia`, `/AdditionalParts`.
- Stream VOD via `GET`/`HEAD /Videos/{id}/stream` with `206 Partial Content` byte-range seeking and external subtitles (`WebVTT`/`SRT`).
- **Chapters.** A Matroska or WebM file's default edition (else its first visible, unordered edition) and an MP4 `chpl` list become `Chapters: [{StartPositionTicks, Name}]` in start order, without hidden or disabled chapters. A file without chapters has no `Chapters` field. A QuickTime chapter text track (named by another track's `tref/chap`) is not a `MediaStreams` entry. `src/tests/scan.rs` and the E2E harness cover both containers.
- **Embedded text subtitles.** A SubRip, ASS/SSA, WebVTT or `mov_text` track inside an MKV, WebM, MP4, M4V or MOV file appears in `MediaStreams` with `IsExternal: false`, `IsTextSubtitleStream: true`, `DeliveryMethod: "External"` and `DeliveryUrl: "/Videos/{id}/{id}/Subtitles/{index}/Stream.vtt"`. It keeps the container's `Language`, `Title`, `IsDefault` and `IsForced` and adds a `DisplayTitle`. That route converts the track to WebVTT under normal auth and rating checks. One pass over the file converts every text track. At most two passes run at once. Results are cached in `<state_dir>/subtitle-cache`, keyed by path, device, inode, size, mtime and stream index. Corrosion never writes beside or into a media file. Image subtitles (PGS, VobSub, DVB) and encrypted tracks are listed without a `DeliveryUrl`, and their route returns `404`. Client rule: a Subtitle stream with a `DeliveryUrl` is deliverable as WebVTT at that URL, whatever `IsExternal` says.
- Track per-user state: played (`/Users/{id}/PlayedItems/{id}`), resume position and playback reporting (`/Sessions/Playing`, `/Sessions/Playing/Progress`, `/Sessions/Playing/Stopped`, `/Sessions/Capabilities/Full`), favorites, and optional parental rating caps (`MaxParentalRatingScore`).
- **Parental rating rule:**
  - Only uncapped accounts (`MaxParentalRatingScore == None`) may view or play unrated movies, series, or episodes.
  - Keep library views visible to all accounts.
  - Season or episode inherits its parent rating only when it lacks a rating tag of its own (matching Kodi/Sonarr/Jellyfin `tvshow.nfo` metadata).
  - Apply the strictest explicit rating across series, season, and episode; an explicitly unrated season or episode blocks playback for every capped account.
  - Treat missing movie/series ratings, empty `<mpaa>` tags, `NR`, `Unrated`, `Not Rated`, and every unrecognized label (including `TV-PG-BOGUS`) as unrated.
  - Deny unrated items across browse, item detail, playback negotiation, and streaming for every configured cap (including `0` and `u32::MAX`). No numeric score or parent rating overrides an explicit unrated tag.
- Provide one-shot read-only import of users and per-user watch state (played, resume, favorites) from `jellyfin.db`.
- Provide repeatable read-only password import (`corrosion CONFIG import-passwords <jellyfin.db>`). Stop Corrosion first because a running server does not reread state. Match Jellyfin and Corrosion usernames ignoring case, and give each matched user one revocable app password labelled `"Jellyfin password"` so existing native apps keep the old username and password. Skip disabled users, unmatched users, empty passwords, and unsupported hashes, and print JSON counters (`imported`, `skipped_disabled`, `no_user`, `no_password`, `unsupported`). A rerun replaces the hash and restores a revoked password.
- Provide read-only device import (`corrosion CONFIG import-devices <jellyfin.db>`) after password import with Corrosion stopped. Match usernames ignoring ASCII case, skip disabled users and Jellyfin Web, and require an imported Jellyfin password. Store only token digests, accept the old user ID only for its imported session, and grant no admin rights. Support individual and password-wide revocation. Corrosion refuses repeat imports, so revoked sessions cannot be restored by rerunning the command.

### Hard constraint: zero VOD transcoding
- Never transcode or remux VOD files on the fly.
- During `POST /Items/{id}/PlaybackInfo`, Corrosion evaluates the item's container, video codec, and audio codec against the client's `DeviceProfile.DirectPlayProfiles`. Automatic audio selection skips commentary when any non-commentary audio track exists. An explicit `AudioStreamIndex` can select any compatible track.
- On mismatch (e.g., HEVC on non-HEVC client), return `ErrorCode: "NoCompatibleStream"` with empty `MediaSources`.
- Reject VOD HLS routes (`/Videos/{id}/master.m3u8`, `/Videos/{id}/main.m3u8`, `/Videos/{id}/hls1/...`) cleanly without spawning a transcoder.

### Non-goals
- No VOD transcoding or VOD HLS generation.
- No music/audio libraries.
- No trickplay, intro-skipper/media segments, user playlists, SyncPlay, metadata scraping, or plugin runtime.

---

## 2. Live TV / IPTV

### Required outcomes
- With playlists and no movie or show paths, skip VOD indexing, advertise `Policy.LiveOnly`, open eligible clients on Live TV and expose a Jellyfin `livetv` collection. Preserve mixed mode when a path is configured.
- Verify 200 independent uncapped channel leases and media segments on loopback. Enforce optional source limits independently and retain each failed source’s previous channels. See `src/tests/tuner.rs`.
- Support M3U tuners, multiple prioritized XMLTV EPG sources, and explicit channel-to-guide mapping.
- Implement Jellyfin Live TV endpoints for Roku, Android TV, Apple TV (Neptune, TellyFlip, Channels), and Web UI:
  - `/LiveTv/Channels`, `/LiveTv/Programs`, `/LiveTv/Programs/Recommended`, `/LiveTv/Programs/{id}`, `/DisplayPreferences/livetv`, live stream playback (`live.m3u8`, segments, direct stream), `/LiveStreams/Better`, `/LiveStreams/Open`, `/LiveStreams/Close`, `DELETE /Videos/ActiveEncodings`.
- **Better Picture (alternate feed):** When an upstream stream response sends a same-origin `Link: <...>; rel="alternate"` header and `HEAD` on that URL returns a valid `X-Quality` label (≤16 characters), `GET /LiveStreams/Better?LiveStreamId=` offers that label and an `OpenToken` to the lease owner without taking a slot. `POST /LiveStreams/Open` opens the alternate feed on its own hub and lease, returning `429` when no slot is free or the device already holds two leases, without evicting any viewer or dropping an existing lease.
- Validate XMLTV payloads before replacing existing guide data; HTTP 200 HTML, empty bodies, or malformed XML must never wipe a valid guide.
- Send configured custom `User-Agent` on all upstream M3U, probe, and stream requests.

### Reliability requirements (must be proven by fault-injection tests)
1. **No global tune-in blocking:** Slow/stalled open on Channel A must not delay Channel B. Enforce connect, response-header, and first-media-byte deadlines.
2. **Fast HTTP error rejection:** Upstream 403, 404, 5xx, or non-media (e.g., HTML) bodies fail immediately; never buffer as media or report as open.
3. **Atomic slot limits + shared upstream:** Enforce configured connection limits atomically across MPEG-TS and HLS. Concurrent viewers on one channel share one upstream connection.
4. **Bounded buffer + clean joins:** Keep per-channel buffering bounded in memory (zero temp files); start late joiners on valid packet/keyframe boundaries.
5. **Isolated leases + zero leaks:** Assign unique viewer leases. Closing a stale viewer must never disrupt other viewers. Reap disconnected/abandoned viewers and close idle upstreams promptly.
6. **Automatic upstream reconnect:** Recover transient upstream drops/stalls automatically while keeping downstream viewers attached.
7. **Zero credential leakage:** Never emit M3U, EPG, or stream URLs in logs, errors, HTTP responses, telemetry, or unredacted caches.

---

## 3. Authentication and embedded Web UI

### Web UI boundary and visual target
- Keep browser assets in `web/`, embedded in the binary. Use HTTP/JSON for app APIs and standard browser redirects for OIDC. Test against local fixtures.
- Visual fidelity target: match Apple TV app layout, typography, frosted pill nav, full-bleed hero carousel opening on the newest eligible movie or series across both tabs, 16:9 Up Next cards, 2:3 poster rails, spring button physics, focus/hover elevation, and transitions per [docs/apple-tv-ui-spec.md](docs/apple-tv-ui-spec.md). Keep Rust API unchanged for presentation-only edits.

### Auth & UI outcomes
- **Movies and Shows.** Switching between fresh, cached tabs makes no library requests and never dims the page. After a watch-state change, show the cached tab immediately and refresh it in the background.
- **Phones.** Every screen works on iPhone Duo folded (466×678), iPhone Duo unfolded (890×626), iPhone (390×844) and compact (320×568). That covers sign-in, Connect a TV, Home, Movies and Shows A–Z, Search, detail, player, Live TV, Settings and the admin rows. Screens have no horizontal overflow and no floating chrome over content at rest. Touch targets are at least 44 px. Text is at least 12 px and inputs at least 16 px, and axe-core finds no serious or critical WCAG 2.2 AA violations. With the soft keyboard open (466×298 and 390×414), the focused input stays on screen and uncovered. `tests/browser.cjs` `phones()` checks every case.
- **Big-screen Live TV guide.** A TV-connected computer or a large window gets the Apple TV guide. From 891 px the Live TV page is the Guide grid alone: no title, channel count, view switcher, axis buttons or Refresh button (the Admin portal refreshes the guide). From 1280×760 px, the Guide grid shows a muted 16:9 live preview at the top left, the focused programme beside it (channel number and name, LIVE badge, title, time range, overview) with the group pills under it, the half-hour axis below, and the channel × time grid in the rest of the window. Narrower windows keep the programme details without video. On the Live TV tab, the nav Search button and `/` open a search field in the guide that filters in place and never navigates to `#/search`; other tabs keep the Search page. The field hides when it is empty and loses focus. Escape clears the term, and a second Escape closes the field and returns focus to the programme on now. Up from the top row reaches the open field, else the selected pill; Down from a pill enters the grid. A sideways swipe or Shift+wheel pages the window half an hour; the Now chip returns to now and hands focus to the grid. Phones keep the title, field and pills above the channel list. From 891×600 px only the rows scroll, in their own region; the top never moves, keyboard focus moves keep the focused row in view, and no row draws or takes a click above the axis or behind the nav. Shorter windows scroll the page under a sticky head with the same guarantee. The preview tunes the focused or hovered channel after it rests for 2 s, the same dwell as the Apple TV and Android TV guides, and shows the channel logo, a spinner or "Channel unavailable" until video plays. It holds at most one lease: it closes the old lease before every tune, closes a superseded lease, and stops when the page leaves the Live tab or the Guide view, hides, or opens the player. Opening the previewed channel hands its lease and stream to the player without a second `PlaybackInfo`; opening another channel closes the preview lease first. `tests/browser.cjs` `liveGuide()` checks every case.
- **Passkeys (WebAuthn):** Only local browser sign-in method. Remove web password form; reject `POST /auth/password` with 404/405. Gate initial admin bootstrap to configured loopback `api_key` or offline `setup-code`.
- **Passkey invites:** Admin-issued onboarding/recovery for existing accounts. 24h TTL persisted across restarts (digest-stored in `state.json`), single-use, revoked only on explicit cancellation/revocation, signs in user on completion. Reject expired, revoked, invalid, or used links. Keep invite pool bounded and isolated. Strip fragment on page load; send token only in `POST` bodies; omit tokens from lists and logs.
- **Generic OIDC:** Configurable discovery, PKCE/state/nonce validation, and verified `sub` → user ID mapping.
- **Web player:** Browse movies, series, Live TV; direct-play compatible media; display clear error on incompatible codecs. When an episode ends with autoplay on, show an "Up next in 5" card naming the next episode in series order (season, then episode number) with **Play now** and **Cancel** (closes the player) and start the next episode from the beginning; with autoplay off, stay on the ended episode. Under **Account → Playback**, save **Play next episode automatically** (default on) and **Ask if I'm still watching** (default off, disabled while autoplay is off) per browser in `localStorage`. `tests/browser.cjs` `autoplay()` covers the switches, countdown order, Cancel, prompt after 3 episodes, no timeout and reset on answer.
- **App sign-in link:** `#/connect?code=<6 digits>&return=corrosion` fills the code and shows the preview, after passkey sign-in if needed. It never approves without a tap, because a link can carry another person's code. After a successful approval, `return=corrosion` navigates to exactly `corrosion://connected`. Any other value is ignored, and so is any code that isn't exactly six digits.
- **Quick Connect:** Implement `GET /QuickConnect/Enabled`, `POST /QuickConnect/Initiate`, `GET /QuickConnect/Connect`, `POST /QuickConnect/Authorize`, `POST /Users/AuthenticateWithQuickConnect`. Signed-in user previews TV/app before approval; rate-limit previews and failed approvals per user ID across sessions; only admins choose another profile; TV inherits chosen profile's rating cap.
- **User managers** can create, invite and remove standard users and set viewing permissions. Only administrators may grant roles or operate tuners. Test delegated access in `src/tests/identity.rs`.
- **Operator and account controls:** Separate the Admin portal (`#/admin`) from the viewer UI. View active sessions, inspect active Live TV tuner slots and EPG guide health, trigger library/EPG refreshes, manage users (including granting and revoking administrator access) and active devices, and generate/revoke per-user app passwords.
- **Compatibility fallbacks:**
  - Accept per-user app passwords only at `POST /Users/AuthenticateByName`. Return a native access token without a browser cookie. App passwords never give admin rights; web sign-in still needs a passkey, and users without a passkey need a setup invite. Generated passwords use three groups of three unambiguous lowercase characters (`xxx-xxx-xxx`), match case and hyphens exactly, and store only digests. An imported `"Jellyfin password"` stores the Jellyfin PBKDF2-SHA512 hash, not a plain digest; the user chose this password, so it can be weaker than a generated one.
  - Display app password label, created/last-used timestamps, and active status. Revoking an app password immediately terminates all its sessions and Live TV leases. Report app, device, user, sign-in method, last activity, and current title in `/account/devices` and `/Sessions`.
  - Support `Authorization: MediaBrowser ... Token="..."` API keys for loopback automation.
  - Support `GET /System/Info/Public`, `GET /System/Ping`, `POST /System/Ping`, `GET /Branding/Configuration`, and `GET /Users/Public`.

---

## 4. Observability, deployment, and verification

- Provide a read-only, strictly redacted local Jellyfin evaluation script (`scripts/audit.py`) covering snapshot schema detection (10.11+ unified vs 10.10 split), WAL refusal, 30-day VOD/Live playback, device/permission/rating/path-match and `MediaStreamInfos` summaries, fail-closed FFmpeg log categorization (VOD vs Live TV), and fast strided per-root `ffprobe` media summaries — verified offline with synthetic fixtures and redaction canaries (`scripts/test_audit.py`).
- Emit structured, sanitized request telemetry (normalized route, allowlisted client app/device/version including `Swiftfin`, `Infuse`, `Jellyfin Media Player`, `Jellyfin Web`, `Jellyfin for Android TV`, `Findroid`, `Streamyfin` and first-party/household clients, status, bytes, latency, direct-play rejection reason) with tokens, passwords, API keys, and provider URLs strictly redacted.
- Build static Linux `x86_64-unknown-linux-musl` binary for deployment behind reverse proxy (e.g., nginx/Caddy on Debian 12). Handle `SIGTERM`/`SIGINT` cleanly by closing active Live TV streams, draining in-flight HTTP requests (bounded to 5 seconds), and flushing buffered watch progress to `state.json` before exiting.
- Maintain offline automated test coverage for every capability:
  - VOD indexing, `.nfo`/artwork/subtitles, byte-range streaming, watch state, parental caps, `jellyfin.db` import.
  - Direct-play `NoCompatibleStream` negotiation (including HEVC on non-HEVC profile) and VOD HLS rejection.
  - Live TV mock-provider fault suite covering all 7 reliability requirements.
  - Auth E2E: Passkey (WebAuthn), mock OIDC IdP, Quick Connect full flow, app-password fallback, API key auth.
  - Web UI asset serving, API integration, and secret-redaction assertions.

## 5. Native clients

Implementation notes: [docs/native-clients.md](docs/native-clients.md).

### Outcomes
- Apple TV Top Shelf, the Android TV Home channel and the Recently Added widgets on iOS and Android show the signed-in profile’s newest movies and series together. Selection opens details. On iOS and Android, Up Next opens playback. Both widgets show cached artwork in full color across Home Screen appearances and fall back to text. Clear widget lists, TV recommendations and access to cached posters on sign-out or account change.
- Ship first-party clients for Apple TV, iPhone and iPad, macOS and Android TV under `clients/`. Each one follows its platform's navigation, focus and player conventions and the product grammar of [docs/apple-tv-ui-spec.md](docs/apple-tv-ui-spec.md).
- Sign in with Quick Connect first and an app password as the fallback. Keep the session in the platform keystore. On Apple platforms, sync the session and server history through iCloud so a second device signs in without a new code.
- Browse Movies, Shows, Up Next, genres, search and detail with seasons and episodes. Play by direct play through the system player, resume, report progress, mark played and favorite. On iOS title pages, keep Play or Resume labeled and switch Start Over, Watched and Favorite to VoiceOver-labeled icons when full labels do not fit, stacking or scrolling at large accessibility text sizes.
- Select playable VOD versions in descending bitrate order for initial playback and fallback. Put unknown bitrates last and keep server order for ties.
- Auto-advance episodes in series order (season, then episode number) from the beginning when autoplay is on (default on: **Play next episode automatically** on Apple and web, **Autoplay next episode: On/Off** on Android TV). With opt-in **Ask if I'm still watching** enabled (`Ask if I'm still watching: On/Off` on Android TV; default off; disabled while autoplay is off on Apple and web), ask just before autoplay would advance once 3 episodes have ended or 90 minutes have passed since the viewer last interacted (starting a title themselves, pausing, resuming, seeking, pressing a key or remote button, or clicking on web; each interaction resets the count and clock, while autoplay rolling on by itself does not). The prompt names the next episode (`code · name`), offers **Continue watching** (plays it and counts as interaction) and **Stop** (closes the player), and never times out; on Apple TV, Menu stops. Apple settings saved before this option still load with it off.
- Watch Live TV with a guide, a player HUD, channel zapping and lease release on exit. On Apple apps, a playing stream that fails retunes once by itself and stops on a second failure within a minute (a paused stream does not restart); a stopped stream shows only a Retry button (VoiceOver reads the reason), focused on Apple TV while Menu/Back closes the player.
- On Apple TV and Android TV, offer a Better Picture pill beside LIVE when the server reports a sharper feed: first click shows the HUD, second presses the pill to load the alternate feed behind the playing picture (12 s limit, up to two leases while loading; a pause over 12 s closes the hidden lease and Play restarts the change), wait for a frame ready before swapping, remember the choice per channel, and keep or fall back to the standard picture on `429`, timeout, error, or drop (a failed return keeps the sharp picture with "All streams are in use" on `429` or "Couldn't go back" on other failures). Feeds are not time-aligned, so a swap can jump a few seconds. On Apple TV, pressing Home releases Live TV leases after 0.5 s and returning retunes the channel.
- On Android, allow links into the signed-in profile's sections, search, titles and channels. Phone shortcuts reflect section access and clear on sign-out. Android system search opens the same results as a search link. Only the system search provider can request in-memory suggestions from the active profile. Switching linked channels retains a single player and closes the old lease before tuning.
- On Android phones, sign in, navigate tabs and start playback by touch in portrait. Long-press a title for playback, detail and library actions. Pull to refresh Home, library, detail or the live list without discarding the last good results on failure. Hidden playback controls must not poll the playhead.
- On Android touch devices, keyboard section shortcuts respect profile access and focused editors keep their keys. On Android 14 and later, open the system audio output picker from playback. Show offline and metered playback notices without blocking LAN playback or probing an external host.
- On supported Android touch devices, Home during playback enters picture-in-picture without restarting video or opening another lease. On Android TV, Home releases playback. Only full playback owns system media controls.
- Android playback supports speed, available quality versions, audio tracks, subtitles, chapters and episode selection. A failed playing live stream retunes once, then offers Retry on a second failure within a minute. A paused stream never restarts by itself.
- On the Android TV guide, keep only the muted preview, the focused programme, the M3U group pills and the time axis above the grid. Search filters the grid in place by channel and show while Live TV is selected. Channel refresh stays in the web Admin portal. In the player, Full guide or Left in the drawer expands the time grid over the playing channel. Browsing never tunes a preview. Back returns to the drawer and Select tunes once.
- On Apple TV, Android TV, the Mac and the web player, change channels from a remote or keyboard the same way: the first up or down reveals a channel picker, later presses step it, and it tunes once they stop or at once on Select.
- On Mac, browse, search, play and change channels with a trackpad alone. Restore the pointer outside the active window and keep the display awake during playback.
- In Mac Couch Mode, show the Apple TV Live TV guide: a muted preview and programme info above a channel × time grid with the same paging and the same single preview lease. A Mac window outside Couch Mode keeps the channel cards. Guide rows never draw over the header, the preview or the tab bar.
- On Apple TV and in Mac Couch Mode, keep the guide's header to the preview, the programme info and the playlist's categories under it. Search on Live TV filters the guide in place from a field beside the categories, shown only while in use or holding a term. Back clears it, then closes it. Channel refresh lives in Settings, not the guide.
- On a foldable iPhone in Clamshell, show video on the upper half and the player controls (or the Live TV channel list) on the lower half, with nothing on the fold.
- Show the direct-play incompatibility as a clear message, never a hang.

### Acceptance
- Automated tests with mock servers cover sign-in (Quick Connect polling, app password, 401 recovery), credential lifecycle, home composition, resume, playback reporting payloads, guide now/next, guide group pills and in-guide search, zapping order and lease release. `ClamshellTests` cover the fold posture decision. `StillWatchingTests` (Apple, including backwards-compatible `PlaybackSettings` decoding) and `StillWatchingTest` (Android TV) prove the 3-episode / 90-minute threshold, interaction reset and opt-in behavior.
- `SessionTests` and `CouchTests` prove the surf picker reveals first, steps, and tunes only on commit, on Apple TV and in Mac Couch Mode. Android `ChannelPickerTest` covers timing, wrapping and cancellation. `tests/browser.cjs` proves the same on the web player.
- `BetterPictureTests`, `IOSPlayerTests`, and `CorrosionE2ETests` prove the Apple TV Better Picture pill, two-click activation, 12 s limit, frame-ready wait, pause release, `429` handling, per-channel memory, live swap, fallback behavior, and single auto-retune before showing Retry. Neither Better Picture nor this Live TV retry focus change has been built for tvOS or tested on a real Apple TV.
- Mac tests cover gesture classification, focus, search and keyboard fallback, lease ordering and display assertions. `CouchGuideTests` prove the guide appears only in Couch Mode, its header holds only the preview, the programme and the categories, search opens beside the categories and filters in place, its × shows only with a term and clears it without closing the field, Back clears and then closes it, the remote steers and pages the grid, the preview holds one lease through window, hide and player changes (and keeps playing across an app switch) and hands it to the player, the in-player drawer expands into the grid and back, and the rows scroll in a clipped view. `GuideGridClipTests` prove the clipping on Apple TV, and `GuideSearchTests` the Back order on both. `clients/apple/scripts/check-mac-sandbox.sh` checks sandbox settings and linked APIs.
- `swift build` and `swift test` pass for the shared package and the macOS app. `./gradlew assembleDebug testDebugUnitTest` passes for Android TV.
- Keep the weathered play mark optically centered on Apple launchers. The paint must remain visible above the steel on iPhone, iPad and Mac. Apple TV retains separate parallax layers.
- The tvOS and iOS targets build in Xcode from `clients/apple/project.yml`. Record any target not built on the development host in the PR.
