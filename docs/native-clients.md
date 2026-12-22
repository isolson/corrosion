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

## 2. Sign-in

1. **Quick Connect (primary).** `POST /QuickConnect/Initiate` → `{Code, Secret}`. Show the six-digit code and the server host with the instruction to open `https://<host>/#/connect` on a phone. Poll `GET /QuickConnect/Connect?secret=` every 2 s until `Authenticated` is `true`. Then `POST /Users/AuthenticateWithQuickConnect {Secret}` → `{AccessToken, User, ServerId, SessionInfo}`. Initiate is rate limited per address; show "Try again in a minute." on 429.
2. **App password (fallback).** `POST /Users/AuthenticateByName {Username, Pw}` with a password of four groups of four characters. The server returns the same shape.
3. Every request after sign-in carries `Authorization: MediaBrowser Client="<name>", Device="<device name>", DeviceId="<stable id>", Version="<app version>", Token="<token>"`. Send the same header without `Token` before sign-in, so the server records the client on Initiate.
4. `GET /Users/Me` validates a stored token on launch. A 401 clears the session and returns to sign-in. `Policy.IsAdministrator` enables operator controls, `Policy.EnableLiveTvAccess` shows Live TV. `GET /Users/Public` returns `[]`: no profile picker.
5. Approving a TV code needs a browser session, so the phone apps open the web UI for approval. They do not approve codes natively.

## 3. Credential storage

| Platform | Token | Server history |
|---|---|---|
| Apple | Keychain generic password, `kSecAttrSynchronizable` so iCloud Keychain carries it to the user's other devices. One stored session per server. `DeviceId` stays per device, not synced. | `NSUbiquitousKeyValueStore`: recent server URLs and the last user name per server. |
| Android TV | AES-GCM with an Android Keystore key. Ciphertext in `noBackupFilesDir`. Not synced. A restore asks for Quick Connect again. | Auto Backup of non-secret server history only. |

Revoking a device or app password on the web signs out every synced Apple device that shares the token.

## 4. Catalog requests

All list requests omit `UserId`; the token identifies the user. Pages: `StartIndex`, `Limit` (max 100 on `/Items`).

| Screen | Requests |
|---|---|
| Home (Movies, Shows) | `GET /Items?Recursive=true&IncludeItemTypes=Movie|Series&SortBy=DateCreated&SortOrder=Descending&Limit=60` (Recently Added), `SortBy=SortName` (A–Z), `GET /Items/Latest?IncludeItemTypes=Movie&Limit=20`, `GET /UserItems/Resume`, `GET /Shows/NextUp` |
| Hero pool | Movies and series with a backdrop and no resume position. Daily seeded shuffle, at most 6 slides, newest first. Auto-advance 8 s, paused on focus and while playing. Play on a series plays its Resume item, else Next Up, else first episode. |
| Up Next | Movies tab: Resume items of type Movie. Shows tab: Resume episodes, then Next Up without S1E1, deduplicated by `Id`. Card progress is `PlaybackPositionTicks / RunTimeTicks`. Selecting a card plays at once. |
| Genre shelves | Group a daily `SortBy=Random&Seed=<YYYY-MM-DD>&Limit=300` sample plus the Recently Added page, deduplicated by `Id`, by `Genres`. Keep genres with 3 or more titles, sorted by name. Order each shelf ascending by `rank("<YYYY-MM-DD>\|<genre>\|<Id>")`, ties by `Id`: FNV-1a 64 over the UTF-8 bytes, then one SplitMix64 step, compared unsigned. Titles already in the first 6 cards of a shelf above move behind unseen titles. |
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
5. VOD URL: `MediaSources[0].DirectStreamUrl` plus `&api_key=<token>` (the system players send no headers). Subtitles: `MediaStreams[]` of type `Subtitle` with a `DeliveryUrl` (WebVTT). The Apple clients fetch and render WebVTT cues over the player. Android TV lists every such track, external or embedded, as an ExoPlayer side-loaded track in the player's CC menu. Its player shows the title, the episode or year and rating, and the description above the controls.
6. Reporting: `POST /Sessions/Playing`, `POST /Sessions/Playing/Progress` every 15 s and on pause or seek, `POST /Sessions/Playing/Stopped` on exit, each with `{ItemId, PositionTicks, PlaySessionId, MediaSourceId, IsPaused}`. The server marks an item played at 90 %. Resume starts at `UserData.PlaybackPositionTicks`.
7. Episodes auto-advance to the next episode in series order (season, then episode number). A setting turns this off.

## 6. Live TV

1. Guide: `GET /LiveTv/Channels` (sorted by `Number`), `GET /LiveTv/Programs?IsAiring=true`, then `GET /LiveTv/Programs?MinStartDate=<now>&Limit=<4 × channels>` for the next programme. Refresh every 60 s while visible. Keep stale rows on failure with an inline Retry.
2. Tune: `POST /Items/{channelId}/PlaybackInfo` → `MediaSources[0].LiveStreamId` (lease) and `Path` (`/Videos/{id}/live.m3u8?LiveStreamId=`). The lease authorizes the playlist and segments; no token needed on those URLs.
3. HUD: channel logo, number, name, current programme with a time bar, LIVE pill, previous/next/last channel, Guide drawer. Chrome hides after 3 s unless paused or the drawer is open.
4. Zapping: up and down (Siri Remote swipe or D-pad) move through the channel list and wrap. Apple: up is the previous row, down the next, like the guide list. Android TV: Up and Channel Up go to the higher channel number, matching TV remotes. Close the previous lease and wait for the response before tuning the next channel. A banner shows the new channel for 2.4 s.
5. Stop: `POST /LiveStreams/Close?LiveStreamId=`. One device holds at most two leases; the server evicts the oldest.
6. Failures (502, 504, player error): "Channel unavailable right now." and close the lease.
7. Android TV guide: a time grid with channels down and 30-minute slots across, a now line and the focused programme on top. Moving past the right edge pages 30 minutes forward; moving past the left edge pages back, never before now. Programmes come from `GET /LiveTv/Programs?MinEndDate=&MaxStartDate=&StartIndex=&Limit=`, paged, six hours ahead, refetched every 5 minutes. Rows are clipped to the window and gaps are filled. A leading country tag (`US: `, `UK|`) is dropped from channel names.
8. Android TV guide preview: muted, tunes the focused channel after focus rests 2 s. It holds at most one lease, closes the old lease before each tune, and closes the lease of a tune that focus has moved past. Select hands the open lease to full screen without a second tune. Leaving the guide or the app closes the lease.
9. Android TV player keys: Up/Down zap, Left is the last channel, Right opens a strip of channel logos (Select tunes, Back closes), Select, Guide or Menu opens the Guide drawer.

## 7. Buttons and glyphs

Every button that shows text also shows a glyph, matched to the web UI's set (`icon(...)` in `web/*.js`) and to platform expectations: play (Play, Resume, Play now), check (Watched, Done), refresh (Retry, Refresh), x (Close, Cancel), tv (Connect with a code), user (sign in, account, switch), grid (All Movies A–Z), back, info (More Info), key (app password), heart (Favorite), exit (Sign out), undo (Last channel), list (Guide), restart (Start Over). SF Symbols on Apple, Material icons on Android. Tabs carry glyphs. Letter chips, season chips, pager dots and menu rows are selectors and stay text-only.

## 8. Verification on this host

The development host has Swift 6.3 with the macOS SDK only. `swift build` and `scripts/test.sh` prove `CorrosionKit`, `CorrosionUI` and the macOS app compile and the logic tests pass.

End-to-end: [clients/e2e/harness.py](../clients/e2e/README.md) boots the real server with a synthetic library, a loopback Live TV provider, an administrator session and a PG-capped kid. `CorrosionE2ETests` and the Android `e2e` package run every journey above against it: sign-in both ways, Home, detail, A–Z, search, tagged anonymous artwork, direct play with ranges and subtitles, resume and played state, Next Up, `NoCompatibleStream`, live tune, segments, zap and lease release, parental isolation and telemetry labels. Image and media fetches arrive at the server without a `MediaBrowser` header, so telemetry labels them `other`; every API call is labeled with the client name. The tvOS and iOS targets use the same sources behind `#if os()` and are not compiled here; build them with Xcode after `xcodegen generate`. The Android app compiles and its unit tests run with the SDK installed by `brew install --cask android-commandlinetools`. The headless Android TV API 34 emulator smoke test in [clients/e2e/README.md](../clients/e2e/README.md) passes. Fold postures are proven by unit tests on `classifyPosture`, not on physical foldables.
