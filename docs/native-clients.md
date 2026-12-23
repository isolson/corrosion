# Native clients: Apple TV, iOS, macOS, Android TV and Android foldables

Bottom line: `clients/apple/` holds one SwiftUI codebase with three app targets (tvOS, iOS + WidgetKit extension, macOS) on a shared `CorrosionKit` package. `clients/android-tv/` holds one Kotlin Compose app for Android TV, phones and foldables. Both speak the Jellyfin-compatible API of this server (direct play only against Corrosion; optional HLS fallback when connected to a Jellyfin server) and follow the product grammar of [apple-tv-ui-spec.md](apple-tv-ui-spec.md). Acceptance criteria: [OUTCOMES.md § 5](../OUTCOMES.md#5-native-clients).

## 1. Layout and toolchains

| Path | Content | Build | Verify |
|---|---|---|---|
| `clients/apple/Package.swift` | `CorrosionKit` (API, models, session, playback logic), `CorrosionUI` (SwiftUI screens), `CorrosionMac` (macOS executable) | `swift build` | `scripts/test.sh` runs the Swift Testing suites on macOS with a mock transport |
| `clients/apple/project.yml` | XcodeGen spec: `Corrosion TV` (tvOS 26), `Corrosion` (iOS 26) + `CorrosionWidget` (WidgetKit Up Next extension), `Corrosion Mac` (macOS 26) | `xcodegen generate`, then Xcode | Xcode builds tvOS, iOS, widget and macOS targets |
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

### iOS, iPadOS and macOS native integration

- **Playback and system media:** iOS VOD playback uses `AVPlayerViewController` (with an inline WebVTT subtitle overlay; system PiP and external AirPlay do not display the inline overlay) for automatic Picture in Picture and native transport controls; Live TV attaches `AVPictureInPictureController` to its `AVPlayerLayer` and releases the tuner lease (including any in-flight channel switch) after a 500 ms grace period whenever backgrounded without active PiP (including if PiP closes while backgrounded), re-tuning on foreground return. Both VOD and Live TV publish `MPNowPlayingInfoCenter` metadata and artwork and respond to `MPRemoteCommandCenter` (Lock Screen, Control Center, AirPods), manage `AVAudioSession` interruptions and headphone disconnect auto-pause, expose an `AVRoutePickerView` AirPlay button in the HUD, and hide the status bar and home indicator during full-screen playback.
- **Browsing and tactile polish:** Home, Library grids, Detail, and Live TV support pull-to-refresh (`.refreshable`); poster cards, Up Next cards, episode rows, and grid tiles expose long-press context menus (Play/Resume, Start Over, More Info, Go to Series, Watched, Favorite); iOS adds `.sensoryFeedback` haptics and `@ScaledMetric`-backed Dynamic Type fonts.
- **System integration:** Registered `corrosion://` deep links (`play/<id>`, `item/<id>`, `live`, `tune/<id>`, `search?q=`, `movies`, `shows`, `settings`), Home Screen Quick Actions (`UIApplicationShortcutItems`), an iOS `CorrosionWidget` Up Next WidgetKit extension backed by App Group `group.io.github.isolson.corrosion` (display metadata only, scoped by server + user ID and cleared on every sign-out, 401, or account switch), Handoff (`io.github.isolson.corrosion.viewItem` and `playItem`, validating server identity and clamping resume ticks), CoreSpotlight indexing of Up Next and Recently Added titles (scoped per account and cleared on account transitions), App Intents / Siri shortcuts (`SearchCorrosionIntent`, `OpenLiveTVIntent`, `OpenMoviesIntent`, `OpenShowsIntent`), `NWPathMonitor` reachability (offline banner and cellular streaming notice rendered over both browse and player screens), and iPadOS/macOS hardware keyboard shortcuts (`⌘1`–`⌘3`, `⌘F`, `⌘,`, Space, arrows, `C`, `M`, Escape).

### iPhone Duo clamshell

On iOS 27.1 and later the player reads the fold from UIKit. `UIView.reservedRegions(kind: .division)` places it and `UIHingeInteraction` reports the hinge status. A fold across the screen with the hinge part open is the Clamshell posture: video on the upper half, a control deck on the lower half and nothing on the fold. Flat, closed or book postures keep the full-screen player. The decision is `Clamshell.resolve(folds:partOpen:)`, covered by `ClamshellTests`.

| Player | Lower half |
|---|---|
| Movies and episodes | Title and episode, AirPlay, a scrubber with elapsed and remaining time, back 10 s, play or pause, forward 10 s, next episode, a one-tap captions toggle, caption language, audio track (when the file has more than one), speed from 0.5× to 2×, the file's chapters (the playing one marked; a tap seeks to it), and the series' episodes. |
| Live TV | Close, the playing channel with its programme progress, previous and next channel, last channel, pause, Go live, AirPlay, the category and search filter, and the channel list. Swipes on the deck scroll it; swipes on the picture still zap. |

## 2. Sign-in

1. **Two-step server detection.** Enter the server URL and tap **Continue**. The client probes `GET /System/Info/Public` (Corrosion sets `BootstrapAvailable`/`SetupCodeActive`; Jellyfin doesn't) and `GET /QuickConnect/Enabled`, then adapts the auth screen to the server.
2. **Native passkeys (Corrosion on iOS, macOS, and Android phones/foldables).** Configure `apple_app_ids` and/or `android_apps` in `server.json` (validated at startup) so Corrosion serves `/.well-known/apple-app-site-association` and `/.well-known/assetlinks.json`, appends Android `android:apk-key-hash:` origins to WebAuthn, and advertises `NativePasskeyApple`/`NativePasskeyAndroid` in `/System/Info/Public`. Registration ceremonies request `residentKey: "preferred"` so registration prefers discoverable credentials while keeping non-resident security keys working. Clients call `POST /auth/passkey/login` with `{}` (or `{"Username": "..."}` as a fallback for pre-existing non-discoverable credentials) and `POST /auth/passkey/finish` with `{"native": true}` to receive a bearer token directly (with no browser session cookie). Native Apple passkeys require an Xcode build configured and signed with your server's `webcredentials:<host>` Associated Domains entitlement in `clients/apple/project.yml`; unsigned or unassociated builds fall back automatically to the web sheet below. Android phones/foldables use AndroidX `CredentialManager`.
3. **Passkey web-sheet fallback (Corrosion on iPhone, iPad, Mac).** When native passkeys aren't configured or associated, `approvalURL(code:)` opens `https://<host>[:<port>][/<base>]#/connect?code=<6 digits>&return=corrosion` in `ASWebAuthenticationSession` (callback scheme `corrosion`, shared browser cookies). Approval always requires an explicit tap; after `POST /QuickConnect/Authorize` succeeds, `return=corrosion` navigates to `corrosion://connected` and the app signs in via Quick Connect polling.
4. **Quick Connect.** `POST /QuickConnect/Initiate` → `{Code, Secret}`. Poll `GET /QuickConnect/Connect?secret=` every 2 s until `Authenticated` is `true`, then `POST /Users/AuthenticateWithQuickConnect {Secret}`. Corrosion servers point users to `https://<host>/#/connect`; Jellyfin servers point users to **Jellyfin → Quick Connect**.
5. **Password / app password.** `POST /Users/AuthenticateByName {Username, Pw}` works identically for Corrosion app passwords (`XXXX-XXXX-XXXX-XXXX`) and Jellyfin account passwords (primary on Jellyfin, optional on Corrosion). Both Apple (`.textContentType`) and Android (`AutofillNode`) expose OS password-manager autofill on the username and password fields.
6. Every request after sign-in carries `Authorization: MediaBrowser Client="<name>", Device="<device name>", DeviceId="<stable id>", Version="<app version>", Token="<token>"`. Send the same header without `Token` before sign-in, so the server records the client on Initiate. Keep the values printable ASCII: write `’` as `'` and drop other characters. The server also reads UTF-8 values, but other servers and proxies may drop the header.
7. `GET /Users/Me` validates a stored token on launch. A 401 clears the session and returns to sign-in. `Policy.IsAdministrator` enables operator controls, `Policy.EnableLiveTvAccess` shows Live TV.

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
| Up Next | `/UserItems/Resume` lists items with a position, most recently played first. Movies tab: Resume items of type Movie. Shows tab: Resume episodes, then Next Up without S1E1, deduplicated by `Id`. Card progress is `PlaybackPositionTicks / RunTimeTicks`. Selecting a card plays at once. |
| Genre shelves | Combine a daily `SortBy=Random&Seed=<YYYY-MM-DD>&Limit=300` sample (falling back to the recent page on failure) with the Recently Added page, deduplicated by `Id`; group by `Genres`; keep genres with 3 or more titles, sorted by name. Order each shelf ascending by `rank("<YYYY-MM-DD>|<genre>|<Id>")`, ties by `Id`, and move titles already shown in the hero, Up Next, or the first 6 cards of an earlier shelf behind unseen titles. Apple clients fix the hero and Up Next set at the day's first load, so a title watched since keeps its spot in its genre row. |
| Seeded random (`Seed`) | On `GET /Items?SortBy=Random&Seed=<string>`, the server orders matching items ascending by unsigned `rank("<Seed>|<Id>")`, ties by `Id`, before applying `StartIndex` and `Limit`. `rank(key)` hashes UTF-8 bytes with FNV-1a 64 (offset `0xcbf29ce484222325`, prime `0x100000001b3`) followed by one SplitMix64 step (`state += 0x9e3779b97f4a7c15`, `z = (z ^ z>>30) * 0xbf58476d1ce4e5b9`, `z = (z ^ z>>27) * 0x94d049bb133111eb`, `z ^ z>>31`). Without `Seed`, `SortBy=Random` shuffles per request. Older servers ignore `Seed`. |
| A–Z jump | `NameStartsWith=<letter>`, `NameLessThan=A` for `#`. |
| Detail | `GET /Items/{id}`, series: `GET /Shows/{id}/Seasons`, `GET /Shows/{id}/Episodes` (match episodes by `ParentId` or `ParentIndexNumber`), `GET /Items/{id}/Similar` |
| Watched, favorite | `POST|DELETE /UserPlayedItems/{id}`, `/UserFavoriteItems/{id}` (with 404 fallback to `/Users/{uid}/PlayedItems/{id}` and `/Users/{uid}/FavoriteItems/{id}` for older Jellyfin servers). List endpoints request `Fields=Overview,Genres,DateCreated` so Jellyfin returns genres and overviews. |
| Search | `GET /Search/Hints?SearchTerm=&Limit=36`, debounce 180 ms, drop out-of-order replies. Decodes both Corrosion's full items and Jellyfin's flat `SearchHint` fields (`ItemId`, `PrimaryImageTag`, `BackdropImageTag`, `BackdropImageItemId`, `Series`). Group: Top Result, Movies, TV Shows, Episodes, Live TV. |
| Artwork | `GET /Items/{id}/Images/{Primary|Backdrop|Thumb|Logo}?maxWidth=&format=jpg&tag=`. The exact `tag` authorizes the request, so the system image loaders need no header (server [#24](https://github.com/isolson/corrosion/pull/24)). Decode `ImageBlurHashes[type][tag]` as the placeholder. Episode art falls back to the series backdrop via `ParentBackdropItemId`. |

## 5. Playback

1. `POST /Items/{id}/PlaybackInfo` with `DeviceProfile` (`DirectPlayProfiles`, HLS `TranscodingProfiles`, and external WebVTT `SubtitleProfiles`), `AutoOpenLiveStream: true`, `AllowVideoStreamCopy: true`, and `AllowAudioStreamCopy: true`. Corrosion evaluates only `DirectPlayProfiles` and still answers `NoCompatibleStream` for unsupported files; Jellyfin uses `DirectPlayProfiles` for direct play, `SubtitleProfiles` for WebVTT `DeliveryUrl`s, and `TranscodingProfiles` for HLS remux/transcode fallback.
2. Apple direct-play profile: containers `mp4,m4v,mov`; video `h264,hevc`; audio `aac,ac3,eac3,alac,flac,mp3`. AVFoundation plays no MKV and no DTS directly; on Jellyfin, incompatible titles fall back to `TranscodingUrl` (HLS TS).
3. Android TV direct-play profile: containers `mp4,m4v,mov,mkv,webm,ts`; video `h264,hevc,vp9,av1`; audio `aac,ac3,eac3,mp3,opus,vorbis,flac,dts`. Narrow video codecs with `MediaCodecList` at runtime. Keep AC-3, E-AC-3 and DTS when the output supports passthrough, because most TVs decode them downstream.
4. `ErrorCode: "NoCompatibleStream"` (or a source with neither direct play nor `TranscodingUrl`) shows "Can't play this title on this device." with one Close action. Never a spinner.
5. VOD URL: `MediaSources[0].DirectStreamUrl` when present (Corrosion), else `/Videos/{id}/stream?Static=true&MediaSourceId=...&DeviceId=...` when `SupportsDirectPlay` is `true` (Jellyfin), else `TranscodingUrl` (Jellyfin HLS), appending `api_key=<token>` if not already present (preserving any reverse-proxy base path). Subtitles: any `MediaStreams[]` entry with `Type: "Subtitle"` and a `DeliveryUrl` is deliverable as external text (`WebVTT`/`SRT`); `api_key` is appended when absent. Image subtitles omit `DeliveryUrl`. Apple clients fetch and render WebVTT cues over the player (with a Subtitles menu in the tvOS transport bar); Android TV adds every such track, external or embedded, as an ExoPlayer side-loaded track in the player's CC menu. Both TV players show the title, episode or year and rating, and description in the player info/controls.
6. Reporting: `POST /Sessions/Playing`, `POST /Sessions/Playing/Progress` every 15 s and on pause or seek, `POST /Sessions/Playing/Stopped` on exit, each with `{ItemId, PositionTicks, PlaySessionId, MediaSourceId, IsPaused}`. The server marks an item played at 90 %. Resume starts at `UserData.PlaybackPositionTicks`.
7. Episodes auto-advance to the next episode in series order (season, then episode number). A setting turns this off.

### Mac trackpad controls

[Mac Couch Mode](../clients/apple/README.md#mac-couch-mode) uses AppKit events in the signed-in window. Fullscreen enables it automatically. The player overlays the browser in that window so system sheets can release the cursor. Live zaps and recall share the same serialized lease handling as keyboard commands. An IOKit display assertion follows AVPlayer’s playing state.

Voice input requires local Speech recognition. Partial and final results update the same query as the in-app keyboard. A restricted account can use the keyboard when microphone or Speech access is blocked. Player volume gestures default to off.

## 6. Live TV

1. Guide: `GET /LiveTv/Channels` (sorted by `Number`).
   - **Time grid (Apple TV, Android TV, wide web):** channels down, 30-minute slots across, a now line, and the focused programme on top; drop a leading country tag (`US: `, `UK|`) from channel names. Moving past the right edge pages 30 minutes forward; moving past the left edge pages back, never before now. Page `GET /LiveTv/Programs?MinEndDate=<start>&MaxStartDate=<end>&StartIndex=<offset>&Limit=<pageSize>` with RFC 3339 UTC bounds (default page size 1000). The server returns inclusive matches (`EndDate >= MinEndDate && StartDate <= MaxStartDate`); clients clip to `[start, end)`, fill gaps, and stop when `Items` is empty or fetched reaches `TotalRecordCount`. Fetch 6 hours ahead and refresh on window moves or after 5 minutes; keep stale rows on failure.
   - **Card guide (phone, tablet, Android touch postures, Mac, player drawer):** `GET /LiveTv/Programs?IsAiring=true`, then `GET /LiveTv/Programs?MinStartDate=<now>&Limit=<4 × channels>` for the next programme. Refresh every 60 s while visible. Keep stale rows on failure with an inline Retry.
2. Live preview (Apple TV and Android TV guides): muted preview tunes the focused channel after focus rests 2 s. Hold at most one lease on the client: close and await `POST /LiveStreams/Close?LiveStreamId=` before every new `POST /Items/{channelId}/PlaybackInfo`, close any superseded in-flight lease immediately, release on leaving the guide or app, and hand off an already-tuned HLS lease to the full-screen player on Select without a second tune.
3. Tune: `POST /Items/{channelId}/PlaybackInfo` (`AutoOpenLiveStream: true`, `EnableDirectPlay: false`, `EnableDirectStream: false`, `EnableTranscoding: true`) → `MediaSources[0].LiveStreamId` (lease) and HLS `TranscodingUrl` (Corrosion returns `/Videos/{id}/live.m3u8?LiveStreamId=`, lease-authorized with no token; Jellyfin returns `/videos/{id}/master.m3u8?...&api_key=`). Apple's guide refresh calls `POST /LiveTv/Refresh` and falls back to Jellyfin's `RefreshGuide` scheduled task on `404`.
4. HUD: channel logo, number, name, current programme with a time bar, LIVE pill, previous/next/last channel, and Guide drawer. Android TV adds a bottom channel logo strip (Right opens, Select tunes, Back closes). On Apple TV the Guide drawer expands into the full time grid (Full guide, or moving left past the drawer's edge) over the playing channel, without a preview lease; Menu returns to the drawer. Chrome hides after 3 s unless paused or an overlay is open.
5. Zapping: up and down (Siri Remote swipe or D-pad) move through the channel list and wrap. Apple TV: the first swipe or D-pad press up or down only reveals a surf picker (the target channel between its neighbours, programme and an arrow for the direction). Each later swipe or press steps it one channel, and it tunes 1.2 s after the last one or at once on Select. The player shows no gesture hint text; Menu or 3 s without a step closes it untouched. Swipe left or right opens the Guide drawer and holding Select returns to the last channel. Android TV: Left returns to the last channel; Select, Guide or Menu opens the Guide drawer. Apple: up is the previous row, down the next, like the guide list. Android TV: Up and Channel Up go to the higher channel number, matching TV remotes. Close the previous lease and wait for the response before tuning the next channel. A banner shows the new channel for 2.4 s.
6. Stop and lease limits: `POST /LiveStreams/Close?LiveStreamId=`. The server allows at most two leases per device token, evicting the oldest, and reclaims the caller's other-channel leases when provider slots are full. Clients still hold at most one active lease and close before tuning another channel.
7. Failures (`429`, `502`, `504`, player error): "Channel unavailable right now." (or "Channel unavailable" in preview) and close any held lease.

## 7. Buttons and glyphs

Every button that shows text also shows a glyph, matched to the web UI's set (`icon(...)` in `web/*.js`) and to platform expectations: play (Play, Resume, Play now), check (Watched, Done), refresh (Retry, Refresh), x (Close, Cancel), tv (Connect with a code), user (sign in, account, switch), grid (All Movies A–Z), back, info (More Info), key (app password), heart (Favorite), exit (Sign out), undo (Last channel), list (Guide), restart (Start Over). SF Symbols on Apple, Material icons on Android. Tabs carry glyphs. Letter chips, season chips, pager dots and menu rows are selectors and stay text-only.

## 8. Verification on this host

`swift build` and `clients/apple/scripts/test.sh` compile `CorrosionKit`, `CorrosionUI`, and `CorrosionMac` and run the Swift Testing suites (`CorrosionKitTests`, `CorrosionUITests`, and `CorrosionE2ETests`). With Xcode installed, `xcodegen generate` followed by `xcodebuild` builds the `Corrosion` (iOS + `CorrosionWidget`), `Corrosion TV` (tvOS), and `Corrosion Mac` targets.

End-to-end: [clients/e2e/harness.py](../clients/e2e/README.md) boots the real server with a synthetic library, a loopback Live TV provider, an administrator session and a PG-capped kid. `CorrosionE2ETests` and the Android `e2e` package run every journey above against it: sign-in both ways, Home, detail, A–Z, search, tagged anonymous artwork, direct play with ranges and subtitles, resume and played state, Next Up, `NoCompatibleStream`, live tune, segments, zap and lease release, parental isolation and telemetry labels. Image and media fetches arrive at the server without a `MediaBrowser` header, so telemetry labels them `other`; every API call is labeled with the client name. The Android app compiles and its unit tests run with the SDK installed by `brew install --cask android-commandlinetools`. The headless Android TV API 34 emulator smoke test in [clients/e2e/README.md](../clients/e2e/README.md) passes. Fold postures are proven by unit tests on `classifyPosture`, not on physical foldables.
