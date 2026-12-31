# Corrosion for Apple TV, iPhone, iPad and Mac

One SwiftUI codebase, three app targets, direct play through the system player. Spec: [docs/native-clients.md](../../docs/native-clients.md).
App Store Connect text, review notes and screenshot list: [app-store.md](app-store.md).

## Layout

| Path | Content |
|---|---|
| `Sources/CorrosionKit` | API client, models, Keychain and iCloud stores, device profile, Home and guide composition, BlurHash, WebVTT. No UI. |
| `Sources/CorrosionUI` | Screens and view models. `RootView` is the whole app. `#if os()` picks tabs, focus and input per platform. |
| `Apps/{tvOS,iOS,macOS,Shared}` | `@main` entry points and process setup. |
| `Tests/CorrosionKitTests` | Swift Testing suites against a scripted `MockTransport`. |
| `project.yml` | XcodeGen spec: `Corrosion TV` (tvOS 26), `Corrosion` (iOS 26), `Corrosion Mac` (macOS 26). |

## Build and test on a Mac

```sh
swift build                          # kit, UI and the macOS app
./scripts/test.sh                    # swift test; adds the Command Line Tools' Swift Testing paths when Xcode is absent
./scripts/test.sh --filter E2ETests  # real-server journeys; needs one initial `cargo build`, then harness rebuilds (see ../e2e/README.md)
./scripts/check-mac-sandbox.sh       # XcodeGen, sandbox, privacy strings and linked APIs
swift run CorrosionMac               # the Mac app from the package, unsigned
```

Xcode targets (`Corrosion.xcodeproj` is generated from `project.yml` and untracked):

```sh
brew install xcodegen
xcodegen generate
open Corrosion.xcodeproj   # set the team on each target, then run
```

For CLI builds and tests, use `./scripts/xcodebuild.sh`: it runs `xcodegen generate` first and then forwards arguments to `xcodebuild -project Corrosion.xcodeproj "$@"`.

Build the Apple TV app and run the kit and UI tests on the Apple TV Simulator. The `Corrosion TV` scheme includes both test targets, so ⌘U in Xcode runs the same tests:

```sh
./scripts/xcodebuild.sh build -scheme "Corrosion TV" -destination 'generic/platform=tvOS' CODE_SIGNING_ALLOWED=NO
./scripts/xcodebuild.sh test -scheme "Corrosion TV" -destination 'platform=tvOS Simulator,name=Apple TV 4K (4th generation)'
```

On Xcode 26.3 (tvOS 26.2 Simulator), use `name=Apple TV 4K (3rd generation),OS=26.2`.

The E2E tests start the server with `Process` and compile on macOS only.

Enable the iCloud capability with Key-value storage on the tvOS and iOS targets for the signing team. The Keychain items use `kSecAttrSynchronizable` and need no extra entitlement.

Enable App Group `group.io.github.isolson.corrosion` on both iOS and tvOS apps and their extensions (`CorrosionWidget` and `CorrosionTopShelf`).

## Sign-in

1. Enter the server. The app shows a six-digit code and `https://<host>/#/connect`.
2. On a phone, open that page, enter the code and approve. The app polls every 2 s and signs in.
3. Fallback: "Use an app password" with a user name and a password made on the web under Connect a TV.

On iPhone, iPad and Mac, **Sign in with Passkey** does steps 1 and 2 on the same device: the app starts the code and opens `https://<host>/#/connect?code=<code>&return=corrosion` in a system browser sheet (`ASWebAuthenticationSession`), which shares the device's passkeys and browser sign-in. The person approves there; the app signs in through its own polling, so no token passes through a URL. It needs an `https://` server with a trusted certificate. Closing the sheet keeps the code on screen for another device.

A session saved on one device appears on the person's other Apple devices through iCloud Keychain. Recent servers and the last user name sync through iCloud key-value storage.

## Platform behavior

| | Apple TV | iPhone and iPad | Mac |
|---|---|---|---|
| Navigation | Top tab bar ending in Search, Settings behind a gear in the top-trailing corner. Matches appear below the keyboard as you type or dictate. Move down from the keyboard to browse them. Borderless lockups with the system highlight; season tabs select on focus. Only the focused button is white and it lifts with a shadow; labels never wrap; Start Over, Watched and Favorite are round glyphs that open into labeled pills on focus | Bottom tabs on iPhone, sidebar on iPad | Top tabs, trackpad focus in fullscreen. In Couch Mode buttons behave as on Apple TV: only the focused one is white, and Start Over, Watched and Favorite open from round glyphs into labeled pills |
| VOD player | `AVPlayerViewController` with title and Info metadata and a Subtitles menu, full-screen cover. When an episode with a next episode reaches its credits (a "Credits" or "Outro" chapter in the last quarter of the runtime, otherwise 20 s before the end), an Up Next card slides into the bottom-right corner over full-screen video with the next episode's still, "Up Next", season/episode code, title, and a focused Play icon. A thin ring closes over a 15 s countdown (shorter if the episode ends first) and starts the next episode when it completes; Select plays at once, Menu hides the card so the credits play to the end before the player closes, and seeking back out of the credits removes the card until playback reaches them again. With **Play next episode automatically** off, the card still appears without a ring or countdown and Select plays the next episode | System playback controls and AirPlay. Tap the video to show or hide Close, Quality and Subtitles. These hide after three seconds of playback. | In-window player with a focusable HUD in Couch Mode |
| Live TV guide | Preview and programme on top with the playlist's categories under the programme, then the time grid: channels down, 30-minute slots across, muted preview of the focused channel after 2 s. Moving up from the categories opens a search field there that filters the guide; Menu clears it, then closes it | Channel cards | Channel cards in a window. In Couch Mode, the Apple TV guide; Search, `/` or voice search opens its search field |
| Foldable iPhone | — | Clamshell (iOS 27.1+): video on the upper half; the lower half holds scrubber, transport, captions, audio, speed, AirPlay, chapters and episodes, or the Live TV channel list | — |
| Live TV | Custom HUD: the first swipe or D-pad press up/down reveals a channel picker, later swipes step it and it tunes 1.2 s after the last one (click tunes at once), swipe left or right opens the Guide drawer, hold Select for the last channel, Play/Pause. Home releases Live TV leases after 0.5 s and returning retunes the channel. When the server offers a sharper feed, a Better Picture pill appears beside LIVE (Apple TV only): first Select shows the HUD, second presses the pill to load behind the picture (12 s limit, up to two leases; a pause over 12 s closes the hidden lease and Play restarts the change), wait for a ready frame, and swap without stopping playback, or press again to cancel or go back. Feeds are not time-aligned, so a swap can jump a few seconds; the choice is remembered per channel. Upgrade errors or drops fall back to the standard picture; a failed return keeps the sharp picture with "All streams are in use" on `429` or "Couldn't go back" on other failures. In the drawer, Full guide or moving left past its edge expands the time grid. Menu steps back: picker, full guide to drawer, drawer, then the player | Swipe up/down zaps, swipe left opens the Guide | The Apple TV surf picker: ↑/↓ or a one-finger swipe reveals it, later presses step it and it tunes 1.2 s after the last one (Return tunes at once). ←/→ or a sideways swipe opens the Guide drawer, Space pauses, G guide, L last channel. In Couch Mode, Full guide or moving left past the drawer expands the time grid. Esc closes the picker, the full guide, the drawer, then the player |

**Settings → Playback** holds **Play next episode automatically** (default on) and **Ask if I'm still watching** (default off, disabled while autoplay is off). When enabled, autoplay pauses after 3 ended episodes or 90 minutes without viewer input and shows **Continue watching** or **Stop** (no timeout; Menu stops on Apple TV). Older saved playback settings load with it off.

## Mac Couch Mode

Sign in first. Enter fullscreen to hide the cursor and navigate by focus. To use the same controls in a window, turn on **Settings → Trackpad → Couch Mode outside fullscreen**. Preferences belong to the current macOS user. A restricted account can use the keyboard on screen without Accessibility permission or an administrator password.

| Trackpad gesture | Result |
|---|---|
| Swipe one finger | Move focus. Flick to cross a shelf. During playback, swipe horizontally to seek 10 seconds (one second with the progress bar focused). In Live TV, swipe vertically to step the channel picker and horizontally to open the guide. |
| Click one finger | Select the highlighted control. With the channel picker up, tune its channel. With the player controls hidden, toggle playback. |
| Tap two fingers | Go back. Dismiss input, clear a filter, close the guide or exit playback. |
| Click two fingers | Play or pause, including while the guide is open. |
| Swipe two fingers left or right | Toggle the live guide or recall the previous channel. |
| Swipe two fingers up or down | Adjust player volume only after enabling it under Trackpad. Leave it off for external volume and TV control. The app then posts public local distributed notifications (`userInfo: nil`) that a separate utility can listen for: `io.github.isolson.corrosion.volumeGesture` (`up` or `down`), `io.github.isolson.corrosion.tvWake` (when Couch Mode activates, playback starts, or Home is triggered), `io.github.isolson.corrosion.tvStandby`, and `io.github.isolson.corrosion.tvPowerQuery`. When a utility replies on `io.github.isolson.corrosion.tvPowerStatus` (`on`, `standby`, `waking`, `entering-standby`, or `unknown`), Settings displays TV status with Wake TV and TV standby actions. |
| Force click or tap three fingers | Start on-device voice search or filter Live TV. |
| Click three fingers | Return to Movies and release playback. |
| Tap four fingers | Open the keyboard. Select the search field for the same keyboard. |
| Click four fingers | Switch between the clickpad and the normal pointer. |

Use the bundled Mac app for voice. Approve Microphone and Speech Recognition for the viewing account if allowed. Corrosion opens the keyboard when a mic, permission or local recognition is unavailable. The bare SwiftPM executable also takes this path. Back cancels listening. The app does not send audio to the media server. Search text uses the same hints request as typed text.

Live TV shows the Apple TV guide in Couch Mode: the muted preview with the programme info beside it, the playlist's categories under the programme, then the time grid. Swipes and arrows move by rows and half hours, and moving past either edge pages the grid. Up from the top row reaches the categories.

While Live TV is up, search (the remote's search, `/`, voice search, or up from the top row without categories) opens a search field beside the categories and filters channels and shows in place. While it holds a term, a × inside the field clears it and keeps the field open. Back clears the term, then closes the field and returns to the grid.

The preview tunes the focused channel after 2 s and releases its lease when you open a player, leave Live TV, or close, minimize or cover the window, or hide the app. Switching to another app keeps it. Administrators refresh channels from Settings → Server. Click tunes full screen and keeps the preview's stream. A Mac window outside Couch Mode keeps the channel cards.

The app handles events delivered to its active window. System gestures and account restrictions can reserve some trackpad gestures. Switching apps, opening a sheet or leaving fullscreen restores the pointer. The arrow keys, Return, Space, Escape, G, L and / remain available.

## Verification status

| Target | Status |
|---|---|
| tvOS | Earlier builds compiled for device and Simulator with Xcode 26.3 (tvOS 26.2 SDK) and Xcode 27.3 (tvOS 27.3 SDK), passed kit and UI tests on Simulator, and launched on an Apple TV 4K (AppleTV6,2) on tvOS 27. With Better Picture, generic tvOS builds succeed with Xcode 27.3 (tvOS 27.3 SDK, `xcodebuild` with `CODE_SIGNING_ALLOWED=NO`) and macOS unit and E2E tests pass; it has not been tested on a real Apple TV. |
| iOS | Compiles for device and Simulator with Xcode 27.3 (iOS 27.3 SDK). Verified on iPhone, iPad and iPhone Duo Simulators; not yet run on a physical iPhone. |
| macOS | `swift build` and local tests, E2E included, pass on macOS 27.3. The E2E live-window test needs `ffmpeg` on the host. A macOS 15 host compiles the tests but cannot load them, because the deployment target is macOS 26. |
