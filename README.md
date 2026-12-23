<p align="center"><img src="assets/github-hero.webp" alt="Corrosion — direct-play Rust media server" width="100%"></p>
<h1 align="center">Corrosion</h1>
<p align="center">A small Rust server for direct-play movies, series and optional Live TV, with a Jellyfin-compatible API subset and an embedded web player.</p>
<p align="center"><a href="FEATURES.md">Features and limits</a> · <a href="docs/HOW-TO-USE.md">Setup guide</a> · <a href="SUPPORT.md">Support</a> · <a href="PRIVACY.md">Privacy</a> · <a href="CONTRIBUTING.md">Contribute</a> · <a href="SECURITY.md">Security</a> · <a href="LICENSE">MIT License</a></p>

> **Direct play only. Corrosion never transcodes and never remuxes on the fly.**
> Video and audio go out exactly as stored, so every device has to decode the container and codecs itself.
> [Prepare files once, off-peak](docs/HOW-TO-USE.md#preparing-a-direct-play-library-optional-ingest-remux), or keep Jellyfin around for the playback that needs conversion. The two servers run happily side by side.

| Local measurement | Default build | VOD-only Core |
|---|---:|---:|
| Static Linux x86-64 musl release | 17.5 MB | 9.1 MB |
| Cold start to HTTP 200 on `GET /health` | ~7 ms | ~7 ms |
| Idle resident memory (empty library) | 9.7 MiB | 8.6 MiB |

The server is **9,315 lines of production Rust**, plus **10,149 lines of web UI**.
Startup and memory are macOS medians with an empty library; a real library adds startup scan time and resident memory for the catalog index and artwork cache.
Exact figures and the procedure are under [Reproduce the measurements](#reproduce-the-measurements).

## Why Corrosion

Most home media servers are built around the hard case: a file the player can't handle, so FFmpeg rewrites it in real time while you watch. That machinery is what makes them large. Corrosion bets on the other case. If your TV already decodes your files, the server only needs to check the device profile, hand out byte ranges for seeking and remember where everyone stopped. That fits in one static Rust executable that starts in milliseconds and idles under 10 MiB with an empty library, with no FFmpeg, no temporary media files and nothing to clean up.

Files that don't fit get fixed once, not on every play. A remux at idle priority during off-peak hours swaps the container and audio track, and from then on the file direct-plays everywhere. Anything that truly needs transcoding stays on Jellyfin, which keeps running beside Corrosion on its own port.

## What's inside

- **Direct-play VOD with a Jellyfin API subset.** Corrosion scans local folders for media, `.nfo` files, sidecar artwork and external subtitles. It serves byte ranges for seeking and tracks favorites, resume positions and played state per user. Views, search, details, episodes, Next Up, playback reports and sessions follow the v10 and v12 route shapes, so Jellyfin TV apps such as Swiftfin, Infuse and Neptune can connect. A device profile that can't play the file gets `NoCompatibleStream` instead of a broken stream.
- **Embedded Web UI.** An Apple TV–style interface ships inside the binary: a featured title, poster rows, Up Next, typo-tolerant search, an A–Z jump row for the D-pad and BlurHash placeholders while posters load. Live TV is a time-grid guide (an on-now list on phones) with category pills taken from the M3U `group-title`, and Search on the Live TV tab searches the guide in place. On a big screen, the guide plays a muted live preview of the focused channel, as on Apple TV. On a Surface Duo or an Android foldable, the player uses the Clamshell and Tent postures, with video on the upper screen and controls and the channel list on the lower one.
- **Live TV without FFmpeg.** The optional `live-tv` island adds M3U tuners, prioritized XMLTV guides and channel mapping. Viewers on the same channel share one upstream connection and a bounded in-memory buffer. Sources must be MPEG-TS or unencrypted HLS with TS segments.
- **Passkeys first, with parental controls.** The first administrator signs in with a passkey, never a password, using a one-time setup code. TVs pair with a six-digit Quick Connect code or a revocable app password; the optional `oidc` island adds single sign-on. Rating caps hide unrated titles, hold through playback and block Live TV with `403`. The administrator's user lookup stays usable past 1,000 accounts.
- **Non-destructive Jellyfin import.** The optional `jellyfin-import` island reads a consistent Jellyfin 10.11+ `jellyfin.db` snapshot once and copies users, rating caps, played state, favorites and resume positions by exact media path. A separate, repeatable command imports artwork and metadata. Jellyfin itself is never touched.

## Trade-offs

- **Check TV apps and browsers separately.** Many browsers play H.264 and AAC in MP4 but not HEVC, MKV or Dolby audio. A remux can change the container, but it can't add a decoder the device doesn't have.
- **Optional automatic library updates.** [Schedule scans and choose one genre per title](docs/HOW-TO-USE.md#automatic-scans-and-genre-rules) without changing source files.
- **Bring your own metadata.** Corrosion reads `.nfo` files and sidecar artwork; it doesn't scrape TMDB or TVDB. Generate them with tinyMediaManager, Radarr or Sonarr, or import them from Jellyfin.
- **US ratings and shared VOD libraries.** Parental caps recognize US MPAA and TV ratings only; non-US and missing ratings stay hidden from capped accounts. Corrosion has no per-folder library isolation, Collections/BoxSets or Live TV DVR.
- **Passkeys need an HTTPS hostname.** WebAuthn rejects a bare LAN IP. The setup guide covers [zero-open-port HTTPS on a private LAN](docs/HOW-TO-USE.md#https-on-a-private-lan-zero-open-ports).
- **Live TV is MPEG-TS or unencrypted HLS with TS segments.** Any account with a rating cap is blocked from Live TV entirely.
- **It's a subset of the Jellyfin API.** Test your app version on one device before you move the household.

## Quickstart

Download a prebuilt static Linux binary from [Releases](https://github.com/isolson/corrosion/releases), or [build from source](#build-from-source).

1. **Get the binary.** Pick `corrosion-linux-x86_64-musl` for every feature or `corrosion-core-linux-x86_64-musl` for VOD only. Verify it against `SHA256SUMS.txt`, make it executable and put it on your `PATH` as `corrosion`. If you run Jellyfin, leave it alone; Corrosion uses its own port and origin. Starting fresh? [Prepare your library and hostname](docs/HOW-TO-USE.md#starting-without-jellyfin-greenfield) first.
2. **Configure.** Copy the [example configuration](docs/HOW-TO-USE.md#2-build-and-configure) to `~/.config/corrosion/server.json` with mode 0600. Set a private API key, a writable state path and read-only media paths. Corrosion writes `state.json`, the library index `state.json.library` and the imported metadata `state.json.meta` with mode 0600, creates `thumb-cache` and `subtitle-cache` directories beside them, and adds an `artwork` directory on import.
3. **Set the HTTPS origin and mint a setup code.** [Set up HTTPS on your private LAN](docs/HOW-TO-USE.md#https-on-a-private-lan-zero-open-ports) and put the final HTTPS URL in `origin` before you register any passkey. Then mint the one-time code. It prints once as `XXXXX-XXXXX`, lasts 24 hours and allows five attempts.

   ```sh
   corrosion "$HOME/.config/corrosion/server.json" setup-code
   ```

4. **Start it and check health.** Corrosion serves from the saved index immediately and scans the library in the background; `scanning` flips to `false` when the scan finishes.

   ```sh
   corrosion "$HOME/.config/corrosion/server.json"
   curl -fsS http://127.0.0.1:8097/health   # {"healthy":true,"scanning":true}
   ```

5. **Create the first passkey and pair a TV.** Open `/#setup` at your HTTPS origin, enter the code and register the administrator passkey. Pair one TV with Quick Connect and check seek, subtitles and resume. If you use Jellyfin, point that TV back at it if any required check fails.

Watch state doesn't sync between servers. To bring it over, [import once before first use](docs/HOW-TO-USE.md#3-import-once-and-run). Artwork and metadata import is [repeatable](docs/HOW-TO-USE.md#import-metadata-and-artwork) at any time.

## Evaluate and set up with your AI agent

Hand this prompt to a coding agent with a local checkout and it will audit your real playback history, estimate how much of your library direct-plays per device, plan any remux, and walk the setup with you. It needs no SSH access and asks only for redacted counts, never filenames, URLs or secrets.

<details>
<summary><strong>Copy the evaluation and setup prompt</strong></summary>

```text
1. Explain this limit first. Corrosion never transcodes VOD video or audio
   and never remuxes on the fly. Each device must decode the stored file.
   Plan a one-time off-peak remux at idle priority if needed. Ask which TV
   apps and browsers we use, and whether we run Jellyfin (which version) or
   start from scratch.

2. Read FEATURES.md and docs/HOW-TO-USE.md. Get approval before inspection.
   Ask only for redacted counts. Never request filenames, paths, usernames,
   raw logs, URLs, IDs or secrets.

   With Jellyfin, have me run `python3 scripts/audit.py` locally against a
   clean WAL-checkpointed `jellyfin.db` snapshot (`--db`, plus `--expect-root`
   for each configured media root), 30 days of `FFmpeg.*.log` files (`--logs`),
   and media roots (`--media`; defaults to a fast 25-file strided probe per
   root while summarizing the full library from the DB and full-tree walk).
   Check high-level server facts too (tuner type, DVR, proxy, any running
   Corrosion instance — redacted).

   Without Jellyfin, flag three requirements before the audit, then have me
   run `python3 scripts/audit.py --media ...`:
   - Generate local `.nfo` files with US `<mpaa>` ratings and sidecar artwork
     using tinyMediaManager, Radarr or Sonarr. Corrosion does not scrape
     metadata. Rating caps hide unrated/non-US titles and block Live TV (403).
   - Local browser sign-in uses passkeys. WebAuthn needs an HTTPS hostname,
     never a bare LAN IP. Offer Tailscale HTTPS (`*.ts.net`), a domain with
     DNS-01 TLS via Caddy/nginx on the LAN, or local DNS with a trusted CA.
   - For v0.1.0, use the embedded Web UI or a Jellyfin-compatible TV app such
     as Swiftfin, Infuse or Neptune (the first-party Apple/Android apps are
     preview).

3. Deliver a concise, one-screen evaluation brief (target 25–35 lines, never
   dump raw JSON) before changing anything:
   - **Verdict (1–2 sentences):** Choose one:
     - Worth testing alongside Jellyfin before migrating
     - Remux first, then test alongside Jellyfin
     - Stay on Jellyfin
   - **Key counts:** Active accounts/devices, 30-day VOD vs Live TV plays and
     FFmpeg transcode/remux counts (`no_logs_in_window` = unknown, not zero),
     direct-play and `NoCompatibleStream` estimates per primary device, and
     only the triggered `signals` that materially affect this server.
   - **Unknowns & next step (3–5 bullets):** Missing checks (such as log
     permissions, tuner type, or one-device testing) and recommended Cargo
     features. Wait for my go-ahead before building, remuxing or deploying.

4. Only after approval:
   - For remuxable mismatches, plan a dry run of `remux-direct-play.sh` on
     staged copies under `nice` and `ionice` (`-c:v copy`, `-tag:v hvc1`,
     `-movflags +faststart` within limit, E-AC-3 + AAC 2.0 192 kbps).
     Embedded text subtitles play as is; PGS needs OCR or replacement.
     Archive originals; never delete before verification.
   - For small in-scope Rust fixes, follow CONTRIBUTING.md: failing synthetic
     test first, minimal patch, full feature matrix.
   - Start with `--no-default-features`; add `live-tv` or `oidc` only as
     needed, and `jellyfin-import` only for a one-time Jellyfin 10.11+ import
     (passing `METADATA_DIR` when importing from a moved snapshot).
   - Get separate approval for live changes. Use private state, read-only
     media, a separate port and origin, and leave Jellyfin running during
     the trial. Test one device, inspect `requests.jsonl`, and report
     results, gaps and rollback.
```

</details>

## Native clients

**Preview (awaiting physical-device end-to-end testing).** For v0.1.0, use the embedded Web UI or an existing Jellyfin-compatible TV app.
The [first-party apps](clients/) use Quick Connect and the system player. See the [build notes](docs/native-clients.md).

- **[Apple](clients/apple/)** targets tvOS 26, iOS 26 and macOS 26 with SwiftUI. On Mac, [Couch Mode](clients/apple/README.md#mac-couch-mode) adds trackpad navigation, on-device voice search, an on-screen keyboard and the Apple TV Live TV guide with a muted preview. The tvOS and iOS targets require Xcode.
- **[Android](clients/android-tv/)** supports Android TV and foldables with Compose and Media3. All 88 JVM tests pass, along with an end-to-end run on a headless Android TV API 34 emulator.

## Build from source

Pick one command and run it from the repository root. Cargo combines comma-separated features, and the [feature matrix](FEATURES.md) lists what each island adds in dependencies, size and runtime switches. For a static Linux release, see [Reproduce the measurements](#reproduce-the-measurements).

| Use | Command |
|---|---|
| All three islands | `cargo build --release --locked` |
| Core only | `cargo build --release --no-default-features --locked` |
| Core and Live TV | `cargo build --release --no-default-features --features live-tv --locked` |
| Core and single sign-on | `cargo build --release --no-default-features --features oidc --locked` |
| Core and one-time import | `cargo build --release --no-default-features --features jellyfin-import --locked` |
| Live TV and single sign-on after import | `cargo build --release --no-default-features --features live-tv,oidc --locked` |

## Reproduce the measurements

<details>
<summary>Binary sizes, startup, resident memory and source counts</summary>

The exact figures behind the summary table:

| Measurement | Default build | VOD-only Core |
|---|---:|---:|
| Static Linux x86-64 musl release | 17,464,408 bytes | 9,111,280 bytes |
| Cold start to HTTP 200 on `GET /health` | 6.971 ms | 6.796 ms |
| Idle resident memory (empty library) | 9,904 KiB | 8,816 KiB |

Use Rust 1.100.1, the checked-in lockfile and the standard release profile. Keep the binaries unstripped.
On x86-64 Linux, install a C compiler and `musl-tools`. The reported build used the Rust linker and Zig 0.15.2 as the cross C toolchain on macOS.

```sh
rustup target add x86_64-unknown-linux-musl
export CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld
target=x86_64-unknown-linux-musl
bin="target/$target/release/corrosion"
cargo build --locked --release --target "$target"
file "$bin" && wc -c < "$bin"
cargo build --locked --release --target "$target" --no-default-features
file "$bin" && wc -c < "$bin"
```

For the macOS cross-build, run this setup before the commands above, with Zig 0.15.2 on PATH.

```sh
tools=$(mktemp -d)
cat > "$tools/cc" <<'SH'
#!/bin/bash
exec zig cc -target x86_64-linux-musl "${@/--target=x86_64-unknown-linux-musl/--target=x86_64-linux-musl}"
SH
printf '%s\n' '#!/bin/sh' 'exec zig ar "$@"' > "$tools/ar"
chmod +x "$tools/cc" "$tools/ar"
export CC_x86_64_unknown_linux_musl="$tools/cc"
export AR_x86_64_unknown_linux_musl="$tools/ar"
```

For the runtime figures, build native executables. The reported host was an Apple M4 Pro running macOS 26.4.

```sh
cargo build --release --locked
cp target/release/corrosion target/full
cargo build --release --locked --no-default-features
cp target/release/corrosion target/core
python3 scripts/measure.py target/full target/core
```

The [measurement script](scripts/measure.py) starts 11 fresh processes per build with empty state, no media, no tuner sources and no OIDC.
It times each launch through the first successful loopback health response, retrying every 0.5 ms while the connection is refused, then reads RSS with `ps` one second later.
The OS file cache stays warm across runs, and both timing and RSS vary by host and load.

Source counts include comments and blank lines across all features.
They cover `src/**/*.rs` except `src/tests.rs`, `src/tests/` and trailing test modules, plus the HTML, CSS and JavaScript in `web/` except the vendored `hls.js`. Build tools are excluded.

For a sense of scope, [Jellyfin 10.11.0](https://github.com/jellyfin/jellyfin/releases/tag/v10.11.0) has 208,464 lines of C# by the filter below, **22.4 times** Corrosion's Rust count.
The ratio compares source volume only; the two servers cover different features.

```sh
rev=877251bcaec3780d44b7657c54684dc28646b1c3
archive=$(mktemp)
curl -fsSL "https://codeload.github.com/jellyfin/jellyfin/tar.gz/$rev" -o "$archive"
python3 scripts/measure.py --jellyfin "$archive"
```

The script counts `.cs` files outside the top-level `tests/` and `fuzz/` directories and skips files with `<auto-generated` in the first 1,000 bytes. Neither count includes a web client.

</details>
