# Corrosion for Android and Android TV

Kotlin, Compose for TV (`androidx.tv:tv-material`), Media3 ExoPlayer. Direct play only. Spec: [docs/native-clients.md](../../docs/native-clients.md).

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

## Phone emulator check

On a fresh portrait API 34 phone emulator with the debug APK installed, run `python3 clients/e2e/android_touch.py emulator-5554` from the repository root (use the serial from `adb devices`). Requires adb, Python, Cargo and ffmpeg on PATH. The check signs in to a temporary loopback server, taps Live TV and News, then verifies presented video frames with SurfaceFlinger. The sample frame rate depends on host load and graphics emulation. Use a disposable emulator since it retains the temporary sign-in.

## Run on a device

```bash
adb connect <tv-ip>:5555          # enable Developer options > Network debugging on the TV
adb install -r app/build/outputs/apk/debug/app-debug.apk
adb shell am start -n io.github.isolson.corrosion.tv/.MainActivity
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

## Remote keys

Guide: a time grid with a muted live preview. The preview tunes the focused channel after 2 s; Select plays it full screen on the same lease. Right at the last block pages 30 minutes forward, Left at the first block pages back to now.

Above the grid sit only the preview, the focused programme and, under it, the group pills from the M3U `group-title` (shown with two or more groups, All first). Up from the top row moves to the selected pill. The Search key, `/` on a keyboard or Up from the pills opens a search field in the pills row; without pills, Up from the top row opens it; typing filters the grid by channel and show. Back clears the term, then closes the field and returns to the grid. Admins refresh channels from the web Admin portal.

Live player: D-pad Up / Channel Up = next channel, Down / Channel Down = previous (both wrap). Left or the Last Channel key returns to the previous channel. Right opens the channel strip along the bottom; Select tunes. Select, Guide or Menu opens the Guide drawer. Back closes the strip or drawer, then the player.

VOD player: the title, episode or year, and description show with the controls. The CC button lists every subtitle track the server delivers.

## Verified on the emulator

Android TV API 34 emulator against `clients/e2e/harness.py` (2026-12-21): sign-in, Home, focus from the far right of a long row into a shorter row, search, VOD playback with the title line and a side-loaded WebVTT track picked from the CC menu, the guide grid with paging and the preview, the hand-off to full screen (one `PlaybackInfo`, one lease), the channel strip, last channel, and lease release on Back and on Home.

Not verified without a TV: MKV/HEVC/DTS playback, `MediaCodecList` narrowing, Keystore encryption, banner and launcher row, layout on a real 4K panel.
