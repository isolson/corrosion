# Client end-to-end harness

`harness.py` boots a real `corrosion` process for client test suites. No mocks of the server: real HTTP, real library scan, real Live TV leases.

What it creates in a temporary directory:

- Movies: Harbor Lights (PG-13, H.264/AAC MP4, `.en.srt`, logo), Blue Night (R, HEVC/AC-3 MP4), Deep Field (PG, H.264/DTS MKV), Alpha Rising (PG), 9 Lives (G). Each has `poster.png`, `fanart.png`, an NFO with year, rating, plot and genres.
- Series: Tides (TV-14; S01E01 Pilot, S01E02 Undertow, S02E01 Slack Water) and Sprouts (TV-Y, two episodes).
- Live TV: a loopback provider with an M3U (News, Sports Net, PNG logos), an XMLTV guide with a current and a next programme per channel, and a paced MPEG-TS stream.
- Accounts: the first administrator (`admin`) signed in through the loopback bootstrap, and `Junior` with parental cap 10, so no Live TV.

Run it by hand:

```sh
python3 clients/e2e/harness.py --keep < /dev/null   # prints one JSON line, exits, keeps the folder
```

Before starting the default `target/debug/corrosion`, the harness runs `cargo build --bin corrosion` (sending cargo output to stderr and checking `PATH`, `~/.cargo/bin` and `/opt/homebrew/opt/rustup/bin`). Passing `--bin PATH` to a different binary skips the build. Both client suites still skip when `target/debug/corrosion` does not exist yet, so run `cargo build` once before your first suite run.

A suite starts it as a child process, reads the first stdout line (`baseURL`, `apiKey`, `cookie`, `adminId`, `kidId`, `requestsLog`, …), and closes the child's stdin when done. The `cookie` is the administrator's web session for phone-side calls such as approving a Quick Connect code or minting an app password. `requestsLog` is the server's telemetry JSONL.

Suites that use it:

| Suite | Run |
|---|---|
| `clients/apple/Tests/CorrosionE2ETests` | `clients/apple/scripts/test.sh --filter E2ETests` (skipped when `target/debug/corrosion` is missing) |
| `clients/android-tv` e2e package | `./gradlew testDebugUnitTest --tests '*e2e*'` |

## Android TV emulator smoke test

No device is needed for a real on-screen pass. Once (Homebrew host): `brew install --cask android-commandlinetools`, then `sdkmanager "emulator" "system-images;android-34;android-tv;arm64-v8a" "cmdline-tools;latest"` and `avdmanager create avd -n corrosion_tv -k "system-images;android-34;android-tv;arm64-v8a" -d tv_1080p`.

```sh
emulator -avd corrosion_tv -no-window -no-audio -no-boot-anim -no-snapshot -gpu swiftshader_indirect &
sleep 100000 | python3 clients/e2e/harness.py --keep > /tmp/harness.json &   # the emulator reaches the host at 10.0.2.2
adb install -r clients/android-tv/app/build/outputs/apk/debug/app-debug.apk
adb shell am start -n io.github.isolson.corrosion.tv/.MainActivity
adb shell input text "http://10.0.2.2:$(python3 -c 'import json;print(json.load(open("/tmp/harness.json"))["baseURL"].rsplit(":",1)[1])')"
adb shell input keyevent KEYCODE_ENTER
adb exec-out screencap -p > code.png          # read the six-digit code
curl -X POST -H "Cookie: $(python3 -c 'import json;print(json.load(open("/tmp/harness.json"))["cookie"])')" \
  -H 'Content-Type: application/json' -d '{"code":"<code>","user_id":"<adminId>"}' "$(python3 -c 'import json;print(json.load(open("/tmp/harness.json"))["baseURL"])')/QuickConnect/Authorize"
```

Then drive with `adb shell input keyevent KEYCODE_DPAD_*`, screenshot with `screencap`, watch `adb logcat` for `ExoPlaybackException`, and read `/LiveTv/Status` with the cookie to see leases come and go. Verified on 2026-12-21: sign-in, Home with artwork and row focus, search, VOD playback with title line and side-loaded WebVTT CC picker, guide time grid with paging, muted preview hand-off to full screen on one lease, channel strip, last channel, and lease release on Back and Home.
