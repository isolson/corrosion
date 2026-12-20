<p align="center"><img src="assets/github-hero.webp" alt="Corrosion — direct-play Rust media server" width="100%"></p>
<h1 align="center">Corrosion</h1>
<p align="center">A Rust server for direct-play movies, series and optional Live TV, with a Jellyfin-compatible API subset and an embedded web player.</p>
<p align="center"><a href="FEATURES.md">Features and limits</a> · <a href="docs/HOW-TO-USE.md">Setup guide</a> · <a href="SUPPORT.md">Support</a> · <a href="PRIVACY.md">Privacy</a> · <a href="CONTRIBUTING.md">Contribute</a> · <a href="SECURITY.md">Security</a> · <a href="LICENSE">MIT License</a></p>

> **Direct play only. No transcoding and no on-the-fly remuxing.**
> Corrosion sends video and audio as stored. Each device must support the container and codecs.
> [Prepare files once off-peak](docs/HOW-TO-USE.md#preparing-a-direct-play-library-optional-ingest-remux) or keep Jellyfin for playback that needs transcoding.
> You can use Jellyfin alone or run both servers side by side.

| Local measurement | Default | VOD-only Core |
|---|---:|---:|
| Static Linux x86-64 musl release | 17,464,408 bytes | 9,111,280 bytes |
| Cold process start to HTTP 200 on `GET /health` | 6.971 ms | 6.796 ms |
| Idle resident memory | 9,904 KiB | 8,816 KiB |

The repository has **9,263 lines of production Rust** and **8,069 lines of web UI**.
Startup and memory are native macOS medians with an empty library. A real scan adds startup time.
[Reproduce the measurements](#reproduce-the-measurements).

## Why Corrosion

If your TV already decodes your files, one small Rust executable can serve your library.
Corrosion checks the device profile, serves byte ranges for seeking and saves each viewer’s position.
An incompatible profile gets `NoCompatibleStream`.

**v0.1.0 ships the Rust server and embedded Web UI.** Use the Web UI or a Jellyfin-compatible TV app such as Swiftfin, Infuse or Neptune.
Test your app version on one device first. The server implements a subset of the Jellyfin API.

Neither VOD nor Live TV starts FFmpeg. Live viewers share a bounded in-memory buffer.
Playback creates no temporary media files.

The web UI has a Live TV guide with an EPG timeline, an on-now grid and category pills from the M3U `group-title`.
On a Surface Duo or an Android foldable, the player uses the Clamshell and Tent postures: video on the upper screen, controls and the live channel list on the lower screen.
Administrators assign Quick Connect codes, app passwords and passkey invites to other users through a searchable lookup that scales to 1,000 users.

## Tradeoffs

Check TV apps and browsers separately. Many browsers play H.264 and AAC in MP4 but lack support for HEVC, MKV or Dolby audio.
An offline remux can change the container. It cannot add a missing video decoder.

The first administrator signs in with a passkey, never a password. A one-time setup code starts that flow.
Live TV accepts only MPEG-TS or unencrypted HLS with TS segments.

## Evaluate & Set Up with Your AI Agent

Paste this prompt into a coding agent with a local checkout. The agent does not need SSH access.

```text
1. Explain this limit first. Corrosion never transcodes VOD video or audio
   and never remuxes on the fly. Each device must decode the stored file.
   Plan a one-time off-peak remux at idle priority if needed. Keep Jellyfin
   for runtime conversion. Which TV apps and browsers do we use? Do we run
   Jellyfin or start from scratch?
2. Read FEATURES.md and docs/HOW-TO-USE.md. Get approval before inspection.
   With Jellyfin, audit a read-only WAL-checkpointed jellyfin.db snapshot,
   30 days of FFmpeg.*.log files and media codecs. Without host access, give me
   the exact read-only SQLite, log and ffprobe commands from the guide.
   I will run them locally. Ask only for redacted counts. Never request
   filenames, paths, raw logs, URLs, IDs or secrets.
   Without Jellyfin, flag three requirements before the audit.
   - Generate local .nfo files with <mpaa> and sidecar artwork using
     tinyMediaManager, Radarr or Sonarr. Corrosion does not scrape metadata.
     Rating caps hide unrated titles and block Live TV (403).
   - Local browser sign-in uses passkeys. WebAuthn needs an HTTPS hostname,
     never a bare LAN IP. Offer Tailscale HTTPS (*.ts.net), a domain with
     DNS-01 TLS via Caddy/nginx on the LAN, or local DNS with a trusted CA.
   - Use the embedded Web UI or a Jellyfin-compatible TV app such as Swiftfin, Infuse or Neptune.
   Give me the standalone ffprobe command that prints no filenames.
   Estimate direct play and NoCompatibleStream percentages per device.
   Mark unknowns. Check subtitles, routes, Live TV and sign-in separately.
   For mismatches, plan a dry run of remux-direct-play.sh on staged copies
   under nice and ionice. Copy video (-c:v copy), tag HEVC (-tag:v hvc1),
   use -movflags +faststart within the size limit, keep or convert surround
   to E-AC-3 as needed and ensure AAC 2.0 at 192 kbps. Extract text to .srt.
   PGS needs OCR or replacement. Archive originals. Never delete before verification.
3. For small in-scope Rust fixes, follow CONTRIBUTING.md. Start with a failing
   synthetic test, patch and run the feature matrix. List larger gaps and fallbacks.
4. Start with --no-default-features. Add live-tv or oidc only as needed.
   Use jellyfin-import only for an approved one-time snapshot import.
5. Get separate approval for live changes. Use private state and read-only media
   in either setup. Leave Jellyfin running if present. Use a separate port and origin.
   Test one device. Report the build command, results, gaps and rollback steps.
```

## Feature islands

Choose one build from the repository root. Cargo combines comma-separated features.
The [feature matrix](FEATURES.md) lists dependencies, sizes and runtime switches.

| Use | Command |
|---|---|
| All three islands | `cargo build --release --locked` |
| Core only | `cargo build --release --no-default-features --locked` |
| Core and Live TV | `cargo build --release --no-default-features --features live-tv --locked` |
| Core and single sign-on | `cargo build --release --no-default-features --features oidc --locked` |
| Core and one-time import | `cargo build --release --no-default-features --features jellyfin-import --locked` |
| Live TV and single sign-on after import | `cargo build --release --no-default-features --features live-tv,oidc --locked` |

## Quickstart

1. If you run Jellyfin, leave it running. Otherwise, [prepare your library and hostname](docs/HOW-TO-USE.md#starting-without-jellyfin-greenfield). Build Corrosion with one command above.
2. Copy the [example configuration](docs/HOW-TO-USE.md#2-build-and-configure) to `~/.config/corrosion/server.json`. Set mode 0600. Set a private API key, writable state path and read-only media paths. Corrosion writes `state.json`, the library index `state.json.library` and the imported metadata `state.json.meta` with mode 0600. It creates a `thumb-cache` directory beside them, and an `artwork` directory on import.
3. Mint the one-time setup code. It prints once as `XXXXX-XXXXX`, lasts 24 hours and allows five attempts.

   ```sh
   target/release/corrosion "$HOME/.config/corrosion/server.json" setup-code
   ```

4. [Set up HTTPS on a private LAN](docs/HOW-TO-USE.md#https-on-a-private-lan-zero-open-ports). Set `origin` in `server.json` to your final HTTPS URL before you register passkeys. Start Corrosion on loopback.

   ```sh
   target/release/corrosion "$HOME/.config/corrosion/server.json"
   ```

5. In another terminal, run `curl -fsS http://127.0.0.1:8097/health`. Expect `{"healthy":true,"scanning":true}`. Corrosion serves at once from the saved index and scans the library in the background. `scanning` becomes `false` when the scan ends.
6. Open `/#setup` at your HTTPS origin. Enter the code and create the first administrator passkey. Pair one TV with Quick Connect. Check seek, subtitles and resume. If you use Jellyfin, switch that TV back if a required check fails.

Watch state does not sync between servers. For a one-time import, [import before first use](docs/HOW-TO-USE.md#3-import-once-and-run). Artwork and metadata import is [repeatable](docs/HOW-TO-USE.md#import-metadata-and-artwork) at any time.

## Reproduce the measurements

<details>
<summary>Binary sizes, startup, resident memory and source counts</summary>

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

For the macOS cross-build, run this setup before the commands above. Put Zig 0.15.2 on PATH.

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

For runtime measurements, build native executables. The reported host was an Apple M4 Pro with macOS 26.4.

```sh
cargo build --release --locked
cp target/release/corrosion target/full
cargo build --release --locked --no-default-features
cp target/release/corrosion target/core
python3 scripts/measure.py target/full target/core
```

The [measurement script](scripts/measure.py) starts 11 fresh processes per build with empty state, no media, no tuner sources and no OIDC.
It times process launch through the first successful loopback health response. It waits 0.5 ms between refused connections.
It reads RSS with `ps` one second later. The OS file cache stays warm across runs. Timing and RSS vary by host and load.

Source counts include comments and blank lines across all features.
Count `src/**/*.rs` except `src/tests.rs`, `src/tests/` and trailing test modules. Exclude build tools.
Count HTML, CSS and JavaScript in `web/` except vendored `hls.js`.

For a scope comparison, [Jellyfin 10.11.0](https://github.com/jellyfin/jellyfin/releases/tag/v10.11.0) has 208,464 C# lines by the filter below.
That is **22.5 times** Corrosion’s Rust server count. This ratio compares source volume only. The two servers cover different features.

```sh
rev=877251bcaec3780d44b7657c54684dc28646b1c3
archive=$(mktemp)
curl -fsSL "https://codeload.github.com/jellyfin/jellyfin/tar.gz/$rev" -o "$archive"
python3 scripts/measure.py --jellyfin "$archive"
```

The script counts `.cs` files outside the top-level `tests/` and `fuzz/` directories.
It excludes files with `<auto-generated` in the first 1,000 bytes. Neither server count includes a web client.

</details>
