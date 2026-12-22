# Native clients: Apple TV, iOS, macOS, Android TV and Android foldables

Bottom line: `clients/apple/` holds one SwiftUI codebase with three app targets (tvOS, iOS, macOS) on a shared `CorrosionKit` package. `clients/android-tv/` holds one Kotlin Compose app for Android TV, phones and foldables. Both speak the Jellyfin-compatible API of this server, direct play only, and follow the product grammar of [apple-tv-ui-spec.md](apple-tv-ui-spec.md). Acceptance criteria: [OUTCOMES.md § 5](../OUTCOMES.md#5-native-clients).

## 1. Layout and toolchains

| Path | Content | Build | Verify |
|---|---|---|---|
| `clients/apple/Package.swift` | `CorrosionKit` (API, models, session, playback logic), `CorrosionUI` (SwiftUI screens), `CorrosionMac` (macOS executable) | `swift build` | `scripts/test.sh` runs the Swift Testing suites on macOS with a mock transport |
| `clients/apple/project.yml` | XcodeGen spec: `Corrosion TV` (tvOS 26), `Corrosion` (iOS 26), `Corrosion Mac` (macOS 26) | `xcodegen generate`, then Xcode | Xcode needed for tvOS and iOS |
| `clients/android-tv/` | Gradle Kotlin DSL, Compose for TV (`androidx.tv:tv-material`), Media3 ExoPlayer, Jetpack `WindowManager` for fold postures | `./gradlew assembleDebug` | `./gradlew testDebugUnitTest` with MockWebServer |

Client names sent in the `MediaBrowser` header: `Corrosion tvOS`, `Corrosion iOS`, `Corrosion macOS`, `Corrosion Android TV`.

Minimum OS is 26 on every Apple platform (operator decision, 2026-12-20), so Liquid Glass (`glassEffect`) is used directly with no availability fallbacks.

### Android postures

The one APK serves Android TV, phones, tablets and foldables. Android TV (`UI_MODE_TYPE_TELEVISION`) always resolves to the Normal posture, so the Leanback D-pad layout is unchanged. Other devices classify a posture from the window size and the Jetpack `WindowManager` `FoldingFeature`.

| Posture | Trigger | Layout |
|---|---|---|
| Clamshell, Tabletop | Horizontal hinge or fold, half-opened or separating | Video on the upper screen. Playback controls and the Live TV channel switcher on the lower screen. The hinge stays black. |
| Book | Vertical hinge or fold | Video on the left screen. Controls and channels on the right screen. |
| Tent | Compact landscape touchscreen with no active fold | Full-bleed video. Touch gestures and auto-hiding controls at the bottom. |

### iPhone Duo clamshell

On iOS 27.1 and later the player reads the fold from UIKit. `UIView.reservedRegions(kind: .division)` places it and `UIHingeInteraction` reports the hinge status. A fold across the screen with the hinge part open is the Clamshell posture: video on the upper half, a control deck on the lower half and nothing on the fold. Flat, closed or book postures keep the full-screen player. The decision is `Clamshell.resolve(folds:partOpen:)`, covered by `ClamshellTests`.

| Player | Lower half |
|---|---|
| Movies and episodes | Title and episode, AirPlay, a scrubber with elapsed and remaining time, back 10 s, play or pause, forward 10 s, next episode, a one-tap captions toggle, caption language, audio track (when the file has more than one), speed from 0.5× to 2×, the file's chapters (the playing one marked; a tap seeks to it), and the series' episodes. |
| Live TV | Close, the playing channel with its programme progress, previous and next channel, last channel, pause, Go live, AirPlay, the category and search filter, and the channel list. Swipes on the deck scroll it; swipes on the picture still zap. |

## 2. Sign-in

1. **Quick Connect (primary).** `POST /QuickConnect/Initiate` → `{Code, Secret}`. Show the six-digit code and the server host with the instruction to open `https://<host>/#/connect` on a phone. Poll `GET /QuickConnect/Connect?secret=` every 2 s until `Authenticated` is `true`. Then `POST /Users/AuthenticateWithQuickConnect {Secret}` → `{AccessToken, User, ServerId, SessionInfo}`. Initiate is rate limited per address; show "Try again in a minute." on 429.
2. **Passkey app link (iPhone, iPad, Mac).** On an `https://` server, `approvalURL(code:)` opens `https://<host>[:<port>]#/connect?code=<6 digits>&return=corrosion` in `ASWebAuthenticationSession` (callback scheme `corrosion`, shared browser cookies so passkeys and existing web sessions apply). The web Connect page accepts six ASCII digits only, fills the keypad without focus, strips the query from history so `#/connect` remains, and loads `GET /account/quickconnect/<code>` (after passkey sign-in if signed out; OIDC redirects drop the fragment). Approval always requires an explicit tap; after `POST /QuickConnect/Authorize` succeeds, `return=corrosion` navigates to the fixed `corrosion://connected` to close the sheet (every other `return` value is ignored). The app still signs in via Quick Connect polling (`POST /Users/AuthenticateWithQuickConnect`), so no token passes through a URL. Closing the sheet keeps the code on screen for another device.
3. **App password (fallback).** `POST /Users/AuthenticateByName {Username, Pw}` with a password of four groups of four characters. The server returns the same shape.
4. Every request after sign-in carries `Authorization: MediaBrowser Client="<name>", Device="<device name>", DeviceId="<stable id>", Version="<app version>", Token="<token>"`. Send the same header without `Token` before sign-in, so the server records the client on Initiate.
5. `GET /Users/Me` validates a stored token on launch. A 401 clears the session and returns to sign-in. `Policy.IsAdministrator` enables operator controls, `Policy.EnableLiveTvAccess` shows Live TV. `GET /Users/Public` returns `[]`: no profile picker.
6. Approving a TV code needs a browser session, so native apps open the web UI (or the passkey sheet above) for approval and never approve codes directly.

## 3. Credential storage

| Platform | Token | Server history |
|---|---|---|
| Apple | Keychain generic password, `kSecAttrSynchronizable` so iCloud Keychain carries it to the user's other devices. One stored session per server. `DeviceId` stays per device, not synced. | `NSUbiquitousKeyValueStore`: recent server URLs and the last user name per server. |
| Android TV | AES-GCM with an Android Keystore key. Ciphertext in `noBackupFilesDir`. Not synced. A restore asks for Quick Connect again. | Auto Backup of non-secret server history only. |

Revoking a device or app password on the web signs out every synced Apple device that shares the token.

## 4. Catalog requests

All list requests omit `UserId`; the token identifies the user. Pages: `StartIndex`, `Limit` (`/Items` has no 100-item cap; `/Items/Latest` and `/Search/Hints` cap at 100, `/Items/{id}/Similar` at 50).

| Screen | Requests |
|---|---|
| Home (Movies, Shows) | `GET /Items?Recursive=true&IncludeItemTypes=Movie|Series&SortBy=DateCreated&SortOrder=Descending&Limit=60` (Recently Added), `SortBy=SortName` (A–Z), `GET /Items?Recursive=true&IncludeItemTypes=Movie|Series&SortBy=Random&Seed=<YYYY-MM-DD>&Limit=300` (daily seeded sample for genre shelves), `GET /Items/Latest?IncludeItemTypes=Movie&Limit=20`, `GET /UserItems/Resume`, `GET /Shows/NextUp` |
| Hero pool | Movies and series with a backdrop and no resume position. Daily seeded shuffle, at most 6 slides, newest first. Auto-advance 8 s, paused on focus and while playing. Play on a series plays its Resume item, else Next Up, else first episode. |
| Up Next | Movies tab: Resume items of type Movie. Shows tab: Resume episodes, then Next Up without S1E1, deduplicated by `Id`. Card progress is `PlaybackPositionTicks / RunTimeTicks`. Selecting a card plays at once. |
| Genre shelves | Combine a daily `SortBy=Random&Seed=<YYYY-MM-DD>&Limit=300` sample (falling back to the recent page on failure) with the Recently Added page, deduplicated by `Id`; group by `Genres`; keep genres with 3 or more titles, sorted by name. Order each shelf ascending by `rank("<YYYY-MM-DD>|<genre>|<Id>")`, ties by `Id`, and move titles already shown in the hero, Up Next, or the first 6 cards of an earlier shelf behind unseen titles. |
| Seeded random (`Seed`) | On `GET /Items?SortBy=Random&Seed=<string>`, the server orders matching items ascending by unsigned `rank("<Seed>|<Id>")`, ties by `Id`, before applying `StartIndex` and `Limit`. `rank(key)` hashes UTF-8 bytes with FNV-1a 64 (offset `0xcbf29ce484222325`, prime `0x100000001b3`) followed by one SplitMix64 step (`state += 0x9e3779b97f4a7c15`, `z = (z ^ z>>30) * 0xbf58476d1ce4e5b9`, `z = (z ^ z>>27) * 0x94d049bb133111eb`, `z ^ z>>31`). Without `Seed`, `SortBy=Random` shuffles per request. Older servers ignore `Seed`. |
| A–Z jump | `NameStartsWith=<letter>`, `NameLessThan=A` for `#`. |
| Detail | `GET /Items/{id}`, series: `GET /Shows/{id}/Seasons`, `GET /Shows/{id}/Episodes` (match episodes by `ParentId` or `ParentIndexNumber`), `GET /Items/{id}/Similar` |
| Watched, favorite | `POST|DELETE /Users/{uid}/PlayedItems/{id}`, `/Users/{uid}/FavoriteItems/{id}` |
| Search | `GET /Search/Hints?SearchTerm=&Limit=36`, debounce 180 ms, drop out-of-order replies. Hints are full items with `ItemId` added and include Live TV channels. Group: Top Result, Movies, TV Shows, Episodes, Live TV. |
| Artwork | `GET /Items/{id}/Images/{Primary|Backdrop|Thumb|Logo}?maxWidth=&format=jpg&tag=`. The exact `tag` authorizes the request, so the system image loaders need no header (server [#24](https://github.com/isolson/corrosion/pull/24)). Decode `ImageBlurHashes[type][tag]` as the placeholder. Episode art falls back to the series backdrop via `ParentBackdropItemId`. |

## 5. Playback

1. `POST /Items/{id}/PlaybackInfo` with the platform device profile. Only `DeviceProfile.DirectPlayProfiles[]` with `Type`, `Container`, `VideoCodec`, `AudioCodec` constrains the answer. No transcoding profiles.
2. Apple profile: containers `mp4,m4v,mov`; video `h264,hevc`; audio `aac,ac3,eac3,alac,flac,mp3`. AVFoundation plays no MKV and no DTS.
3. Android TV profile: containers `mp4,m4v,mov,mkv,webm,ts`; video `h264,hevc,vp9,av1`; audio `aac,ac3,eac3,mp3,opus,vorbis,flac,dts`. Narrow video codecs with `MediaCodecList` at runtime. Keep AC-3, E-AC-3 and DTS when the output supports passthrough, because most TVs decode them downstream.
4. `ErrorCode: "NoCompatibleStream"` shows "Can't play this title on this device." with one Close action. Never a spinner.
5. VOD URL: `MediaSources[0].DirectStreamUrl` plus `&api_key=<token>` (the system players send no headers). Subtitles: any `MediaStreams[]` entry with `Type: "Subtitle"` and a `DeliveryUrl` is deliverable as WebVTT (sidecar with `IsExternal: true`, or embedded text with `IsExternal: false` and `DeliveryMethod: "External"`). Image subtitles omit `DeliveryUrl`. Append `?api_key=<token>` to `DeliveryUrl` when the player sends no headers. Apple clients fetch and render WebVTT cues over the player (with a Subtitles menu in the tvOS transport bar); Android TV adds every such track, external or embedded, as an ExoPlayer side-loaded track in the player's CC menu. Both TV players show the title, episode or year and rating, and description in the player info/controls.
6. Reporting: `POST /Sessions/Playing`, `POST /Sessions/Playing/Progress` every 15 s and on pause or seek, `POST /Sessions/Playing/Stopped` on exit, each with `{ItemId, PositionTicks, PlaySessionId, MediaSourceId, IsPaused}`. The server marks an item played at 90 %. Resume starts at `UserData.PlaybackPositionTicks`.
7. Episodes auto-advance to the next episode in series order (season, then episode number). A setting turns this off.

## 6. Live TV

1. Guide: `GET /LiveTv/Channels` (sorted by `Number`).
   - **Time grid (Apple TV, Android TV, wide web):** channels down, 30-minute slots across, a now line, and the focused programme on top; drop a leading country tag (`US: `, `UK|`) from channel names. Moving past the right edge pages 30 minutes forward; moving past the left edge pages back, never before now. Page `GET /LiveTv/Programs?MinEndDate=<start>&MaxStartDate=<end>&StartIndex=<offset>&Limit=<pageSize>` with RFC 3339 UTC bounds (default page size 1000). The server returns inclusive matches (`EndDate >= MinEndDate && StartDate <= MaxStartDate`); clients clip to `[start, end)`, fill gaps, and stop when `Items` is empty or fetched reaches `TotalRecordCount`. Fetch 6 hours ahead and refresh on window moves or after 5 minutes; keep stale rows on failure.
   - **Card guide (phone, tablet, Android touch postures, Mac, player drawer):** `GET /LiveTv/Programs?IsAiring=true`, then `GET /LiveTv/Programs?MinStartDate=<now>&Limit=<4 × channels>` for the next programme. Refresh every 60 s while visible. Keep stale rows on failure with an inline Retry.
2. Live preview (Apple TV and Android TV guides): muted preview tunes the focused channel after focus rests 2 s. Hold at most one lease on the client: close and await `POST /LiveStreams/Close?LiveStreamId=` before every new `POST /Items/{channelId}/PlaybackInfo`, close any superseded in-flight lease immediately, release on leaving the guide or app, and hand off an already-tuned HLS lease to the full-screen player on Select without a second tune.
3. Tune: `POST /Items/{channelId}/PlaybackInfo` → `MediaSources[0].LiveStreamId` (lease) and `Path` (`/Videos/{id}/live.m3u8?LiveStreamId=`). The lease authorizes the playlist and segments; no token needed on those URLs.
4. HUD: channel logo, number, name, current programme with a time bar, LIVE pill, previous/next/last channel, Guide drawer, and a bottom channel logo strip (Right opens on Apple TV and Android TV; Select tunes, Back/Menu closes). Chrome hides after 3 s unless paused or an overlay is open.
5. Zapping: up and down (Siri Remote swipe or D-pad) move through the channel list and wrap; Left returns to the last channel; Select, Guide or Menu opens the Guide drawer on TV. Apple: up is the previous row, down the next, like the guide list. Android TV: Up and Channel Up go to the higher channel number, matching TV remotes. Close the previous lease and wait for the response before tuning the next channel. A banner shows the new channel for 2.4 s.
6. Stop and lease limits: `POST /LiveStreams/Close?LiveStreamId=`. The server allows at most two leases per device token, evicting the oldest, and reclaims the caller's other-channel leases when provider slots are full. Clients still hold at most one active lease and close before tuning another channel.
7. Failures (`429`, `502`, `504`, player error): "Channel unavailable right now." (or "Channel unavailable" in preview) and close any held lease.

## 7. Buttons and glyphs

Every button that shows text also shows a glyph, matched to the web UI's set (`icon(...)` in `web/*.js`) and to platform expectations: play (Play, Resume, Play now), check (Watched, Done), refresh (Retry, Refresh), x (Close, Cancel), tv (Connect with a code), user (sign in, account, switch), grid (All Movies A–Z), back, info (More Info), key (app password), heart (Favorite), exit (Sign out), undo (Last channel), list (Guide), restart (Start Over). SF Symbols on Apple, Material icons on Android. Tabs carry glyphs. Letter chips, season chips, pager dots and menu rows are selectors and stay text-only.

## 8. Verification on this host

The development host has Swift 6.3 with the macOS SDK only. `swift build` and `scripts/test.sh` prove `CorrosionKit`, `CorrosionUI` and the macOS app compile and the logic tests pass.

End-to-end: [clients/e2e/harness.py](../clients/e2e/README.md) boots the real server with a synthetic library, a loopback Live TV provider, an administrator session and a PG-capped kid. `CorrosionE2ETests` and the Android `e2e` package run every journey above against it: sign-in both ways, Home, detail, A–Z, search, tagged anonymous artwork, direct play with ranges and subtitles, resume and played state, Next Up, `NoCompatibleStream`, live tune, segments, zap and lease release, parental isolation and telemetry labels. Image and media fetches arrive at the server without a `MediaBrowser` header, so telemetry labels them `other`; every API call is labeled with the client name. The tvOS and iOS targets use the same sources behind `#if os()` and are not compiled here; build them with Xcode after `xcodegen generate`. The Android app compiles and its unit tests run with the SDK installed by `brew install --cask android-commandlinetools`. The headless Android TV API 34 emulator smoke test in [clients/e2e/README.md](../clients/e2e/README.md) passes. Fold postures are proven by unit tests on `classifyPosture`, not on physical foldables.
