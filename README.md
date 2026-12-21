<p align="center"><img src="assets/github-hero.webp" alt="Corrosion — the happy path media server: visual footprint comparison showing Corrosion against a full transcoding media server across codebase, idle RAM, cold start, and runtime footprint" width="100%"></p>
<h1 align="center">Corrosion</h1>
<p align="center">A direct-play-only Rust media server with a Jellyfin-compatible API subset, an embedded Apple TV–style web player, and optional zero-FFmpeg Live TV.</p>
<p align="center"><a href="FEATURES.md">Features &amp; limits</a> · <a href="docs/HOW-TO-USE.md">Setup guide</a> · <a href="EVALUATION.md">AI evaluation</a> · <a href="SUPPORT.md">Support</a> · <a href="PRIVACY.md">Privacy</a> · <a href="SECURITY.md">Security</a> · <a href="LICENSE">MIT</a></p>

> **Direct play only — no transcoding and no on-the-fly remuxing.**
> Corrosion serves your media files exactly as stored. Every player must decode the file itself, or it gets `NoCompatibleStream`. [Remux incompatible files once, off-peak](docs/HOW-TO-USE.md#preparing-a-direct-play-library-optional-ingest-remux), or keep Jellyfin running alongside Corrosion for playback that needs conversion.

## The problem

Most home media servers are engineered around the worst case: a client that can't decode a file, so FFmpeg has to rewrite video and audio in real time while you watch. Supporting that edge case pulls in a heavy runtime, hundreds of thousands of lines of code, temp transcode directories, plugins, music catalogs, trickplay generators, and background jobs.

In my living room, almost none of that runs. Modern TVs, Apple TV apps, and browsers already decode my library directly — yet I was still paying the memory, complexity, and maintenance tax for a full transcoding stack and dozens of features I never used.

## The solution

Corrosion keeps **only the features I actually use** and leaves everything else out.

- **No runtime transcoding or FFmpeg.** Check the client's device profile, serve HTTP byte ranges for instant seeking, and save where everyone left off. Any file that doesn't direct-play gets remuxed **once, off-peak at idle priority** — never when someone hits Play.
- **Compile out what you don't use.** Live TV, OpenID Connect, and one-time Jellyfin import are optional Cargo feature islands. Leave them out and their code and dependencies vanish from the binary.
- **Run safely beside Jellyfin.** Mount media read-only, keep private state on a separate port and HTTPS origin, and point one TV at Corrosion. Anything that truly needs real-time transcoding stays on Jellyfin.

Dropping runtime transcoding and unused subsystems cuts the server codebase by **95.5%** compared to Jellyfin 10.11.0 (9,315 lines of Rust vs. 208,464 lines of C#), producing a single static Linux executable — embedded web UI included — with minimal RAM usage and instant startup. See [Reproduce the measurements](#reproduce-the-measurements) for exact numbers and scripts.

## Only what's needed — nothing that isn't

| Included | Intentionally left out |
|---|---|
| Direct-play movies & TV shows (byte-range streaming, resume, Up Next, favorites, `.nfo` metadata, `.srt`/`.vtt` subtitles, BlurHash artwork) | VOD transcoding & on-the-fly container remuxing |
| Jellyfin API subset (v10 & v12 shapes) for apps like Infuse, Swiftfin, and Neptune | VOD HLS generation & temp transcode files |
| Embedded Apple TV–style Web UI (fuzzy search, D-pad A–Z jump, Live TV EPG timeline & grid, Surface Duo / Android foldable Clamshell & Tent postures) | Music / audio libraries & playlists |
| Passkey-only browser sign-in, Quick Connect & revocable app passwords for TVs, strict parental rating caps (blocking unrated titles & Live TV), 1,000+ user admin lookup | Legacy browser password logins |
| Optional `live-tv` (M3U + `group-title` categories, streaming XMLTV, shared bounded ring buffer, SSRF-hardened channel logos — zero FFmpeg) | Plugins, SyncPlay, trickplay, intro detection |
| Optional `oidc` SSO & `jellyfin-import` (read-only one-time snapshot + repeatable metadata/artwork import) | Built-in TMDB/TVDB scraping (bring `.nfo` or import from Jellyfin) |

## Evaluate & set up with your AI agent

Paste this into Claude Code, Codex, or your coding agent of choice. It needs **no SSH access** — it gives you read-only local commands to run yourself and asks only for redacted counts:

```text
Check out https://github.com/isolson/corrosion and follow EVALUATION.md
```

## Quickstart

Download a prebuilt static Linux binary from [Releases](https://github.com/isolson/corrosion/releases) (`corrosion-linux-x86_64-musl` for all features, or `corrosion-core-linux-x86_64-musl` for VOD only) — or [build from source](#build-from-source).

1. **Install the binary.** Verify against `SHA256SUMS.txt`, make it executable, and place it on your `PATH` as `corrosion`. Leave Jellyfin running if you use it; starting from scratch? [Prepare your library and hostname](docs/HOW-TO-USE.md#starting-without-jellyfin-greenfield) first.
2. **Create `server.json` (mode `0600`).** Copy the [example config](docs/HOW-TO-USE.md#2-build-and-configure) to `~/.config/corrosion/server.json` with a private API key, writable state path, and read-only media paths.
3. **Set your HTTPS origin and mint a setup code.** Passkeys require an HTTPS hostname (never a bare LAN IP) — see [zero-open-port LAN HTTPS](docs/HOW-TO-USE.md#https-on-a-private-lan-zero-open-ports) for Caddy DNS-01 and Tailscale options. Put your final URL in `origin`, then mint the one-time setup code (valid 24 hours, 5 attempts):

   ```sh
   corrosion "$HOME/.config/corrosion/server.json" setup-code
   ```

4. **Start Corrosion and check health.** It serves immediately from the cached index and scans media in the background:

   ```sh
   corrosion "$HOME/.config/corrosion/server.json"
   curl -fsS http://127.0.0.1:8097/health   # {"healthy":true,"scanning":true}
   ```

5. **Register your passkey and pair one TV.** Open `/#setup` at your HTTPS origin, enter the setup code, and create the administrator passkey. Pair a TV with Quick Connect and verify seek, subtitles, and resume.

Watch state doesn't sync back to Jellyfin. To migrate it once before first use, see [import once and run](docs/HOW-TO-USE.md#3-import-once-and-run); metadata and artwork import is [repeatable](docs/HOW-TO-USE.md#import-metadata-and-artwork).

## Build from source

Compile only the feature islands you need from the repository root (see [FEATURES.md](FEATURES.md) for per-island dependencies and sizes):

| Build | Command |
|---|---|
| All islands (default) | `cargo build --release --locked` |
| VOD Core only | `cargo build --release --no-default-features --locked` |
| Core + Live TV | `cargo build --release --no-default-features --features live-tv --locked` |
| Core + OIDC | `cargo build --release --no-default-features --features oidc --locked` |
| Core + one-time Jellyfin import | `cargo build --release --no-default-features --features jellyfin-import --locked` |
| Core + Live TV + OIDC | `cargo build --release --no-default-features --features live-tv,oidc --locked` |

## Trade-offs to know upfront

- **Browsers vs. TV apps:** Most open-source browsers play H.264 + AAC in MP4, not HEVC, MKV, or Dolby audio. Remuxing fixes containers and audio, but can't add a missing video decoder.
- **Metadata:** Corrosion reads local `.nfo` files and sidecar artwork (or imports them from Jellyfin). It doesn't scrape TMDB/TVDB.
- **Passkeys:** First-boot admin setup is passkey-only and requires a trusted HTTPS hostname (no bare LAN IPs).
- **Live TV:** Accepts MPEG-TS or unencrypted HLS with TS segments only; any rating-capped account is blocked from Live TV (`403`).
- **Jellyfin API subset:** Test your specific TV app version on one device before moving the household.

## Reproduce the measurements

<details>
<summary>Exact sizes, startup latency, idle RSS, and source counts</summary>

| Measurement | Default build | VOD-only Core |
|---|---:|---:|
| Static Linux x86-64 musl release (unstripped) | 17,464,408 bytes (17.5 MB) | 9,111,280 bytes (9.1 MB) |
| Cold start to HTTP 200 on `GET /health` | 6.971 ms | 6.796 ms |
| Idle resident memory (RSS) | 9,904 KiB (9.7 MiB) | 8,816 KiB (8.6 MiB) |
| Production Rust server (`src/**/*.rs`, excl. tests) | 9,315 lines | — |
| Embedded Web UI (`web/`, excl. vendored `hls.js`) | 10,149 lines | — |

Use Rust 1.100.1, the checked-in lockfile, and the standard release profile. On x86-64 Linux, install a C compiler and `musl-tools` (the reported build used `rust-lld` and Zig 0.15.2 on macOS):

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

Runtime medians (11 fresh processes, empty state, Apple M4 Pro on macOS 26.4; warm OS file cache):

```sh
cargo build --release --locked && cp target/release/corrosion target/full
cargo build --release --locked --no-default-features && cp target/release/corrosion target/core
python3 scripts/measure.py target/full target/core
```

For scope comparison, [Jellyfin 10.11.0](https://github.com/jellyfin/jellyfin/releases/tag/v10.11.0) has 208,464 lines of C# under the same non-test, non-generated filter (**22.4×** Corrosion's Rust server, or a **95.5%** code reduction — comparing source volume only, as feature sets differ):

```sh
rev=877251bcaec3780d44b7657c54684dc28646b1c3
archive=$(mktemp)
curl -fsSL "https://codeload.github.com/jellyfin/jellyfin/tar.gz/$rev" -o "$archive"
python3 scripts/measure.py --jellyfin "$archive"
```

</details>
