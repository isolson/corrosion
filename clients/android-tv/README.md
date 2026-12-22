# Corrosion for Android TV

Kotlin, Compose for TV (`androidx.tv:tv-material`), Media3 ExoPlayer. Direct play only. Spec: [docs/native-clients.md](../../docs/native-clients.md).

## Build and test

```bash
export JAVA_HOME=/path/to/jdk-17-or-21
echo "sdk.dir=$HOME/Library/Android/sdk" > local.properties   # platform 35, build-tools 35.0.0
./gradlew assembleDebug        # app/build/outputs/apk/debug/app-debug.apk
./gradlew testDebugUnitTest    # JVM tests, MockWebServer, no network
```

## End-to-end suite (real server)

`app/src/test/.../e2e/ServerE2ETest` boots `clients/e2e/harness.py` against `target/debug/corrosion` (run `cargo build` at the repo root first) and drives the app's own `CorrosionApi`, `Auth`, composers, `Playback`, reporter and `LivePlayerViewModel`: Quick Connect, app password, Home, A–Z, search, artwork, direct play, progress, Next Up, Live TV tune/zap/close, kid isolation and request telemetry.

```bash
./gradlew testDebugUnitTest --tests '*e2e*'
```

Without the binary or `python3` the suite is skipped (JUnit Assume), so `./gradlew testDebugUnitTest` stays green on hosts without Rust. With the `--tests '*e2e*'` filter alone, Gradle reports "No tests found" when the suite skips; that is expected.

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

Live player: D-pad Up / Channel Up = next channel, Down / Channel Down = previous (both wrap). Left, Guide or Menu opens the Guide drawer. Last Channel key returns to the previous channel. Back closes the drawer, then the player.

## Not verified without a device

No emulator or TV was available. Unverified: focus traversal and restoration, D-pad zapping, ExoPlayer playback (MKV/HEVC/DTS, HLS live, side-loaded WebVTT), `MediaCodecList` narrowing, Keystore encryption, banner and launcher row, layout on a real 1080p/4K panel.
