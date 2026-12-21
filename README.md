<p align="center"><img src="assets/github-hero.webp" alt="Corrosion — The happy path to Jellyfin, Fin, and TV, with a normalized technical footprint comparison against a full transcoding server across server source, idle RSS, cold boot, and runtime distribution" width="100%"></p>
<h1 align="center">Corrosion</h1>
<p align="center">A Rust server for direct-play movies, series and optional Live TV, with a Jellyfin-compatible API subset and an embedded web player.</p>
<p align="center"><a href="FEATURES.md">Features and limits</a> · <a href="docs/HOW-TO-USE.md">Setup guide</a> · <a href="EVALUATION.md">AI evaluation</a> · <a href="SUPPORT.md">Support</a> · <a href="PRIVACY.md">Privacy</a> · <a href="CONTRIBUTING.md">Contribute</a> · <a href="SECURITY.md">Security</a> · <a href="LICENSE">MIT License</a></p>

> **Direct play only. No transcoding and no on-the-fly remuxing.**
> Corrosion sends video and audio exactly as stored, so each device must decode the container and codecs itself. Anything incompatible gets `NoCompatibleStream`. [Prepare files once, off-peak](docs/HOW-TO-USE.md#preparing-a-direct-play-library-optional-ingest-remux), or keep Jellyfin running beside Corrosion for playback that needs conversion.

## The problem

Most home media servers are built around the hard case: a device that can't decode a file, so FFmpeg rewrites it in real time while you watch. Supporting that edge case brings a heavy runtime, a massive codebase, temporary transcode storage, plugins, music libraries, trickplay generators, and background jobs.

Before building Corrosion, I audited a month of real playback logs on my own Jellyfin server. Nearly every living-room session was already the **happy path** — a capable TV app or browser direct-playing a file it already understood. Yet I was still carrying the memory, startup, complexity, and maintenance cost of a full transcoding stack and dozens of features I never touched.

## The solution

Corrosion keeps **only the features I actually need and none I don't** — cutting server code and complexity by **over 95%** compared to a full Jellyfin server.

- **Direct play only, zero FFmpeg.** Corrosion checks the client's device profile, serves HTTP byte ranges for seeking, and tracks each viewer's resume position. Files that don't direct-play get remuxed **once, off-peak at idle priority**, instead of burning CPU every time someone presses Play.
- **Compile out anything you don't use.** Live TV, OpenID Connect, and one-time Jellyfin import are optional Cargo feature islands. Skip an island and its code and dependencies disappear from the binary.
- **Run peacefully beside Jellyfin.** One small static Linux executable (web player embedded, zero .NET, zero temp media files) boots in milliseconds and idles in ~10 MiB of RAM. Mount media read-only, run on a separate port and HTTPS origin, and keep Jellyfin for the edge cases that truly need transcoding.

## Only what's needed — nothing that isn't

| Included | Intentionally left out |
|---|---|
| Direct-play movies and series (byte ranges, resume, Up Next, favorites, `.nfo` metadata, `.srt`/`.vtt` subtitles, BlurHash placeholders) | VOD transcoding and on-the-fly container remuxing |
| Jellyfin API subset (v10 and v12 shapes) for apps like Infuse, Swiftfin, and Neptune | VOD HLS generation and temporary transcode files |
| Embedded Apple TV–style Web UI (typo-tolerant search, D-pad A–Z jump, Live TV EPG timeline & on-now grid, Surface Duo / Android foldable Clamshell & Tent postures) | Music / audio libraries and playlists |
| Passkey-only browser auth, Quick Connect & revocable app passwords for TVs, strict parental rating caps (hiding unrated titles and blocking Live TV), scalable 1,000+ user admin lookup | Legacy browser password login |
| Optional `live-tv` (M3U + `group-title` categories, streaming XMLTV, shared bounded in-memory ring buffer, SSRF-hardened channel logos — no FFmpeg) | Plugins, SyncPlay, trickplay, intro detection |
| Optional `oidc` SSO and `jellyfin-import` (read-only one-time snapshot + repeatable metadata and artwork import) | Built-in TMDB/TVDB scraping (bring `.nfo` files or import from Jellyfin) |

## Evaluate & set up with your AI agent

Paste this into Claude Code, Codex, or your coding agent of choice. It needs **no SSH access** — it gives you read-only local commands to run yourself and asks only for redacted counts:

```text
Check out https://github.com/isolson/corrosion and follow EVALUATION.md
```

## Quickstart

Download a prebuilt static Linux binary from [Releases](https://github.com/isolson/corrosion/releases) (`corrosion-linux-x86_64-musl` for all features, or `corrosion-core-linux-x86_64-musl` for VOD only) — or [build from source](#build-from-source).

1. **Install the binary.** Verify against `SHA256SUMS.txt`, make it executable, and put it on your `PATH` as `corrosion`. Leave Jellyfin running if you use it; starting from scratch? [Prepare your library and hostname](docs/HOW-TO-USE.md#starting-without-jellyfin-greenfield) first.
2. **Create `server.json` (mode `0600`).** Copy the [example configuration](docs/HOW-TO-USE.md#2-build-and-configure) to `~/.config/corrosion/server.json` with a private API key, writable state path, and read-only media paths.
3. **Set your HTTPS origin and mint a setup code.** Passkeys require an HTTPS hostname, never a bare LAN IP — see [HTTPS on a private LAN (zero open ports)](docs/HOW-TO-USE.md#https-on-a-private-lan-zero-open-ports) for Caddy DNS-01 and Tailscale options. Put your final URL in `origin`, then mint the one-time code (valid 24 hours, 5 attempts):

   ```sh
   corrosion "$HOME/.config/corrosion/server.json" setup-code
   ```

4. **Start Corrosion and check health.** It serves immediately from the cached index and scans media in the background:

   ```sh
   corrosion "$HOME/.config/corrosion/server.json"
   curl -fsS http://127.0.0.1:8097/health   # {"healthy":true,"scanning":true}
   ```

5. **Create the first passkey and pair one TV.** Open `/#setup` at your HTTPS origin, enter the code, and register the administrator passkey. Pair a TV with Quick Connect and check seek, subtitles, and resume.

Watch state does not sync between servers. To migrate it once before first use, see [import once and run](docs/HOW-TO-USE.md#3-import-once-and-run); metadata and artwork import is [repeatable](docs/HOW-TO-USE.md#import-metadata-and-artwork).

## Build from source

Choose one build from the repository root. Cargo combines comma-separated features; [FEATURES.md](FEATURES.md) lists per-island dependencies and switches.

| Use | Command |
|---|---|
| All three islands | `cargo build --release --locked` |
| Core only | `cargo build --release --no-default-features --locked` |
| Core and Live TV | `cargo build --release --no-default-features --features live-tv --locked` |
| Core and single sign-on | `cargo build --release --no-default-features --features oidc --locked` |
| Core and one-time import | `cargo build --release --no-default-features --features jellyfin-import --locked` |
| Live TV and single sign-on after import | `cargo build --release --no-default-features --features live-tv,oidc --locked` |

## Trade-offs

- **Check TV apps and browsers separately.** Many browsers play H.264 and AAC in MP4, not HEVC, MKV, or Dolby audio. Remuxing fixes containers and audio, but can't add a missing video decoder.
- **Bring your own metadata.** Corrosion reads local `.nfo` files and sidecar artwork (or imports them from Jellyfin). It does not scrape TMDB or TVDB.
- **Passkey-only first sign-in.** WebAuthn requires a trusted HTTPS hostname on the LAN.
- **Live TV format bounds.** Accepts MPEG-TS or unencrypted HLS with TS segments only; any account with a rating cap is blocked from Live TV (`403`).
- **Jellyfin API subset.** Test your app version on one device before moving the household.

## Reproduce the measurements

<details>
<summary>Run scripts/measure.py on your own build</summary>

Build static `x86_64-unknown-linux-musl` executables (requires a C compiler and `musl-tools` on Linux, or Zig + `rust-lld` on macOS) and inspect their size directly:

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

Measure cold start to `HTTP 200 /health`, idle RSS (11-run medians, empty state, warm OS file cache), and production source volume with [scripts/measure.py](scripts/measure.py):

```sh
cargo build --release --locked && cp target/release/corrosion target/full
cargo build --release --locked --no-default-features && cp target/release/corrosion target/core
python3 scripts/measure.py target/full target/core
```

Compare non-test, non-generated server source volume against Jellyfin 10.11.0 (scope and language differ; compares source volume only):

```sh
rev=877251bcaec3780d44b7657c54684dc28646b1c3
archive=$(mktemp)
curl -fsSL "https://codeload.github.com/jellyfin/jellyfin/tar.gz/$rev" -o "$archive"
python3 scripts/measure.py --jellyfin "$archive"
```

</details>
