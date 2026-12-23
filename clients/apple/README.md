# Corrosion for Apple TV, iPhone, iPad and Mac

One SwiftUI codebase, three app targets, direct play through the system player. Spec: [docs/native-clients.md](../../docs/native-clients.md).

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
./scripts/test.sh --filter E2ETests  # real-server journeys; needs `cargo build` first (see ../e2e/README.md)
swift run CorrosionMac               # the Mac app from the package, unsigned
```

Xcode targets:

```sh
brew install xcodegen
xcodegen generate
open Corrosion.xcodeproj   # set the team on each target, then run
```

Build the Apple TV app and run the kit and UI tests on the Apple TV Simulator. The `Corrosion TV` scheme includes both test targets, so ⌘U in Xcode runs the same tests:

```sh
xcodebuild build -project Corrosion.xcodeproj -scheme "Corrosion TV" -destination 'generic/platform=tvOS' CODE_SIGNING_ALLOWED=NO
xcodebuild test -project Corrosion.xcodeproj -scheme "Corrosion TV" -destination 'platform=tvOS Simulator,name=Apple TV 4K (3rd generation)'
```

The E2E tests start the server with `Process` and compile on macOS only.

Enable the iCloud capability with Key-value storage on the tvOS and iOS targets for the signing team. The Keychain items use `kSecAttrSynchronizable` and need no extra entitlement.

## Sign-in

1. Enter the server. The app shows a six-digit code and `https://<host>/#/connect`.
2. On a phone, open that page, enter the code and approve. The app polls every 2 s and signs in.
3. Fallback: "Use an app password" with a user name and a password made on the web under Connect a TV.

On iPhone, iPad and Mac, **Sign in with Passkey** does steps 1 and 2 on the same device: the app starts the code and opens `https://<host>/#/connect?code=<code>&return=corrosion` in a system browser sheet (`ASWebAuthenticationSession`), which shares the device's passkeys and browser sign-in. The person approves there; the app signs in through its own polling, so no token passes through a URL. It needs an `https://` server with a trusted certificate. Closing the sheet keeps the code on screen for another device.

A session saved on one device appears on the person's other Apple devices through iCloud Keychain. Recent servers and the last user name sync through iCloud key-value storage.

## Platform behavior

| | Apple TV | iPhone and iPad | Mac |
|---|---|---|---|
| Navigation | Top tab bar ending in Search, Settings behind a gear in the top-trailing corner. Borderless lockups with the system highlight; season tabs select on focus. Only the focused button is white and it lifts with a shadow; labels never wrap; Start Over, Watched and Favorite are round glyphs that open into labeled pills on focus | Bottom tabs on iPhone, sidebar on iPad | Sidebar window, hover physics |
| VOD player | `AVPlayerViewController` with title and Info metadata and a Subtitles menu, full-screen cover | System `VideoPlayer`, Subtitles menu over it | System player in a sheet with Close |
| Live TV guide | Time grid: channels down, 30-minute slots across, muted preview of the focused channel after 2 s | Channel cards | Channel cards |
| Foldable iPhone | — | Clamshell (iOS 27.1+): video on the upper half; the lower half holds scrubber, transport, captions, audio, speed, AirPlay, chapters and episodes, or the Live TV channel list | — |
| Live TV | Custom HUD: the first swipe or D-pad press up/down reveals a channel picker, later swipes step it and it tunes 1.2 s after the last one (click tunes at once), swipe left or right opens the Guide drawer, hold Select for the last channel, Play/Pause. In the drawer, Full guide or moving left past its edge expands the time grid. Menu steps back: picker, full guide to drawer, drawer, then the player | Swipe up/down zaps, swipe left opens the Guide | ↑/↓ zap, Space pauses, G guide, L last channel, Esc closes |

## Verification status

| Target | Status |
|---|---|
| tvOS | Compiles for device and Simulator with Xcode 26.3 (tvOS 26.2 SDK) and Xcode 27.3 (tvOS 27.3 SDK). Kit and UI tests pass on the tvOS 26.2 and 27.3 Simulators. Installs, signs and launches on an Apple TV 4K (AppleTV6,2) on tvOS 27. |
| iOS | Compiles for device with Xcode 27.3 (iOS 27.3 SDK). Not yet run on an iPhone. |
| macOS | `swift build` and all 77 tests, E2E included, pass on macOS 27.3. The E2E live-window test needs `ffmpeg` on the host. A macOS 15 host compiles the tests but cannot load them, because the deployment target is macOS 26. |
