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

## Android phone and TV emulators

On a fresh API 34 virtual device, install the APK and run `python3 clients/e2e/android_touch.py emulator-5554` with its actual adb serial. The test uses Quick Connect against a disposable server and checks video presentation, media keys, live leases and system search intents. Use the stock Android TV Home launcher with default channels for the Recently Added and sign-out checks. Phone runs cover the system output picker, keyboard controls, picture-in-picture and launcher shortcuts. TV runs cover the D-pad, playback options, the channel picker, preview hand-off and in-player time grid without a second tune. Both test search and channel links. Use `--links-only` to run just sign-in and link checks. See [Android build and benchmark instructions](../android-tv/README.md#phone-and-tv-emulator-checks).

The harness's `--playback-sample` flag requires ffmpeg. It supplies a two-minute H.264/AAC movie so playback lasts through lifecycle and steady-state frame checks. Omit the flag for the standard mixed-format library.
