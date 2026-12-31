# Corrosion for Android and Android TV

Kotlin, Material 3 for touch, Compose for TV and Media3 ExoPlayer. See [docs/native-clients.md](../../docs/native-clients.md).

## Build and test

```bash
export JAVA_HOME=/path/to/jdk-17-or-21
echo "sdk.dir=$HOME/Library/Android/sdk" > local.properties   # platform 35, build-tools 35.0.0
./gradlew assembleDebug        # app/build/outputs/apk/debug/app-debug.apk
./gradlew testDebugUnitTest    # JVM tests, MockWebServer, no network
```

## End-to-end suite (real server)

`app/src/test/.../e2e/ServerE2ETest` boots `clients/e2e/harness.py` against `target/debug/corrosion` (run `cargo build` once at the repo root so the suite does not skip; on each run the harness rebuilds the default binary with `cargo build --bin corrosion`) and drives the app's own `CorrosionApi`, `Auth`, composers, `Playback`, reporter and `LivePlayerViewModel`: Quick Connect, app password, Home, A–Z, search, artwork, direct play, progress, Next Up, Live TV tune/zap/close, kid isolation and request telemetry.

```bash
./gradlew testDebugUnitTest --tests '*e2e*'
```

Without the binary or `python3` the suite is skipped (JUnit Assume), so `./gradlew testDebugUnitTest` stays green on hosts without Rust. With the `--tests '*e2e*'` filter alone, Gradle reports "No tests found" when the suite skips; that is expected.

## Phone and TV emulator checks

Use a fresh disposable API 34 phone or Android TV emulator with adb, Python, Cargo and ffmpeg on PATH. Build with `./gradlew assembleBenchmark` for release optimization and a local development signature. Install `app/build/outputs/apk/benchmark/app-benchmark.apk` on the emulator. From the repository root run `python3 clients/e2e/android_touch.py emulator-5554` using the serial from `adb devices`.

The test signs in to a temporary loopback server, plays a 720p30 movie and a 360p25 live channel, checks system media controls and verifies lease cleanup. Phones exercise touch and picture-in-picture. TV uses the D-pad and checks the muted guide preview and both directions of a Better Picture switch. Use the stock Android TV Home launcher with its default channels to check Recently Added, opening details and clearing recommendations after sign-out. Clear the test app's data before repeating. For a build predating the media controls, use `--baseline` and lock the phone in landscape before launch.

For widgets, run `python3 clients/e2e/android_widgets.py emulator-5554` on a fresh, signed-out phone emulator with JDK 17 and Android SDK 35 (`ANDROID_HOME`, Build Tools 35.0.0). It temporarily installs a widget host, grants it binding access and removes it after checking artwork, both tap destinations and sign-out.

Compare the same emulator, orientation, host load and build type. SurfaceFlinger reports presented frames and the longest gap. The input-to-frame estimate includes server tuning, polling and adb overhead. CPU measures the app process as a percentage of one core and excludes system decoders. PSS includes the app's share of shared memory. Emulator measurements cannot establish hardware codec support or performance on a physical device.

Add `--diagnostics` for a second sustained playback sample, guest codec and compositor CPU, UI frame stats and a memory breakdown at Home and during playback. Benchmark builds also report the time from initial buffering to the first rendered frame, rebuffer intervals and decoder totals for each session. Decoder totals include startup and playback transitions. Regular debug and release builds omit the listener.

## Run on a device

```bash
adb connect <tv-ip>:5555          # enable Developer options > Network debugging on the TV
adb install -r app/build/outputs/apk/debug/app-debug.apk
adb shell am start -n io.github.isolson.corrosion.tv/.TvActivity
```

The app shows in the Android TV launcher row as "Corrosion" (Leanback banner).

## Sign-in

1. Enter the server (`tv.example.com` becomes `https://tv.example.com`). The last servers show as pills.
2. The TV shows a six-digit Quick Connect code. On a phone, open `https://<host>/#/connect` and enter it. The TV polls every 2 s and signs in when approved. An expired code is replaced at once.
3. Fallback: "Use an app password" takes a user name and an app password made on the web Account page.
4. Cleartext is allowed so LAN servers by IP work (a network security config cannot match IP ranges). Sign-in warns when an `http://` server is outside private, link-local and `.local`/`.lan` ranges, because stream URLs carry `api_key`.

The token is sealed with an AES-GCM Android Keystore key in `noBackupFilesDir`. Only server history is in Auto Backup, so a restored device asks for Quick Connect again.

## Layout

- `data/`: `CorrosionApi` (OkHttp, `MediaBrowser` header), DTOs, `SessionStore`, `ServerHistory`, `Auth`.
- `domain/`: pure Kotlin. `HomeComposer` (hero shuffle bit-identical to the web), `GuideComposer`, `DeviceProfile`, `Playback`, `PlaybackReporter`, `BlurHash`.
- `ui/`: Compose screens. Each back-stack entry owns its ViewModels, so leaving the live player closes its lease.

## Shortcuts and links

On a phone or tablet, hold the launcher icon for Search, Live TV, Movies and Shows. The available shortcuts follow the signed-in profile. Signing out removes them.

When signed in, open `corrosion://movies`, `corrosion://shows`, `corrosion://live`, `corrosion://settings` or `corrosion://search?q=Harbor`. Use `corrosion://item/<id>` for details, `corrosion://play/<id>` to play and `corrosion://tune/<id>` for a channel. Links refer to the current server.

## Android TV Home

On launchers that support channels, open Corrosion after signing in to populate **Recently Added**. Select a poster to open details. Use the launcher’s channel settings to hide the row. Signing out removes the titles and revokes access to their posters.

## Phone and tablet widgets

Add **Recently Added** or **Up Next** from your launcher. Open Corrosion to fill or refresh the widgets. Recently Added opens movie or series details. Up Next starts playback. Resize a widget to see more titles. Sign-out clears both widgets.

## Touch and playback

Phones use bottom navigation. Larger screens use a navigation rail. Pull down to refresh Home, an A–Z grid, a title page or the channel list. Hold a poster, Up Next card or episode to play, resume, start over, open details or change its watched and favorite status. Episode actions also link to the series. Filter the guide or the player drawer by channel number, channel name, programme or group. Tap video for controls, swipe vertically to change channel or swipe left for the guide. Go live returns to the live edge.

On supported phones and tablets, press Home during active playback for picture-in-picture. Pausing before Home exits playback. A five-second pause in the floating live player frees the tuner. Play retunes the channel. Android TV releases the stream on Home. Full-screen and picture-in-picture playback respond to system play and pause controls.

Open Options during a movie or episode to change speed, pick available quality, audio and subtitle tracks, or jump to chapters and episodes. Quality changes keep the playhead and pause state. Episodes auto-advance in series order from the beginning while **Autoplay next episode** is on in Settings (`Autoplay next episode: On/Off`, default on); turn on **Ask if I'm still watching** (`Ask if I'm still watching: On/Off`, default off) to pause autoplay after 3 ended episodes or 90 minutes without viewer input (**Continue watching** or **Stop**, no timeout). If a playing live stream fails, the app tries once to reconnect. A second failure within a minute or a failure while paused offers Retry.

On Android 14 and later, scroll the touch controls to Audio output to open the system device picker. A brief notice identifies metered or cellular playback. An offline banner clears when a network becomes available.

With a hardware keyboard, Ctrl+1, Ctrl+2 and Ctrl+3 open Movies, Shows and Live TV. Ctrl+F opens Search and Ctrl+comma opens Settings. During playback, Space toggles playback, M toggles mute and Escape closes the player. For movies and episodes, Left and Right skip ten seconds and C toggles captions. These playback shortcuts stay out of text fields and dialogs. After using touch, press Tab to give the keyboard focus.

## Remote keys

Guide: a time grid with a muted live preview. The preview tunes the focused channel after 2 s; Select plays it full screen on the same lease. Right at the last block pages 30 minutes forward, Left at the first block pages back to now.

Above the grid sit only the preview, the focused programme and, under it, the group pills from the M3U `group-title` (shown with two or more groups, All first). Up from the top row moves to the selected pill. The Search key, `/` on a keyboard or Up from the pills opens a search field in the pills row; without pills, Up from the top row opens it; typing filters the grid by channel and show. Back clears the term, then closes the field and returns to the grid. Admins refresh channels from the web Admin portal.

In the live player, press D-pad Up or Down to show the current channel and its neighbors. Press again to browse, then Select to tune or wait 1.2 seconds. Back cancels. Channel Up and Down switch immediately. Up goes to the higher channel number and both directions wrap. Left or the Last Channel key returns to the previous channel. Right opens the channel strip. Select another channel to tune, or select the current channel to pause or resume. Hold Select or press Guide or Menu to open the guide drawer. Choose Full guide or press Left in the drawer to browse the time grid while the current channel keeps playing. Select tunes and Back returns to the drawer. Fast Forward returns to the live edge. Back closes the strip or drawer, then the player.

On channels with **Better Picture**, press Select to reveal the controls and again to switch feeds. Select during loading to cancel. The TV remembers your choice for that profile and channel. Switching feeds can skip or repeat a few seconds. A long pause releases the extra tuner until you resume. Without an offer, Select plays or pauses. The remote’s Play/Pause key works on every channel.

VOD player: the title, episode or year, and description show with the controls. The CC button lists available subtitle tracks. Press Menu or press Up with the controls hidden to open Options.

## Verified on the emulator

API 34 phone and Android TV emulators with two virtual CPUs and 1,536 MiB of memory (2026-12-27) ran the optimized benchmark build against synthetic media. Both covered Quick Connect, direct-play movies, live channels, system playback controls, search links, switching linked channels and lease cleanup. Phone checks covered touch, PiP pause and resume, full-screen restoration, launcher shortcuts and sign-out. TV checks included the Leanback launcher, muted guide preview, playback options, D-pad channel browsing, cancellation, Select, timed tuning and switching to Better Picture and back with a single media session.

Android TV API 34 emulator against `clients/e2e/harness.py` (2026-12-21): sign-in, Home, focus from the far right of a long row into a shorter row, search, VOD playback with the title line and a side-loaded WebVTT track picked from the CC menu, the guide grid with paging and the preview, the hand-off to full screen (one `PlaybackInfo`, one lease), the channel strip, last channel, and lease release on Back and on Home.

Not verified without a TV: MKV/HEVC/DTS playback, `MediaCodecList` narrowing, Keystore encryption, banner and launcher row, layout on a real 4K panel.
