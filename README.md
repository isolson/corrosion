<p align="center"><img src="assets/github-hero.webp" alt="Corrosion: direct-play media server in Rust — Jellyfin-compatible API; search and details under 1 ms (40x+ faster than Jellyfin), library browsing under 5 ms (5x+ faster), and ~20x smaller server codebase" width="100%"></p>
<p align="center"><a href="FEATURES.md">Features &amp; limits</a> · <a href="docs/HOW-TO-USE.md">Setup guide</a> · <a href="https://github.com/isolson/corrosion/releases">Releases</a> · <a href="docs/native-clients.md">Native apps (preview)</a> · <a href="SUPPORT.md">Support</a> · <a href="PRIVACY.md">Privacy</a> · <a href="CONTRIBUTING.md">Contribute</a> · <a href="SECURITY.md">Security</a> · <a href="docs/MEASUREMENTS.md">Benchmarks</a> · <a href="LICENSE">MIT</a></p>

> **Direct play only. Corrosion never transcodes and never remuxes on the fly.**
> Video and audio go out exactly as stored. [Prepare files once at ingest](docs/HOW-TO-USE.md#preparing-a-direct-play-library-optional-ingest-remux) instead of converting on every play.

**Considering a move from Jellyfin?** Run the [local audit](EVALUATION.md#migrator-audit-jellyfin-or-plex) or give your agent this prompt.

```text
Read EVALUATION.md and FEATURES.md at https://github.com/isolson/corrosion.
Run the read-only Jellyfin audit without changing anything. Report only
redacted counts, mark unknowns, and recommend whether to migrate now,
after specific fixes, or not at all.
```

## What's inside

- **Direct-play VOD & Jellyfin API subset.** Scans local folders for media, `.nfo` metadata, sidecar artwork and subtitles (`.srt`, `.vtt` and embedded text tracks), serves byte ranges for seeking, and tracks resume, favorites and Next Up across v10/v12 routes for Swiftfin, Infuse, Neptune and [preview Apple/Android apps](docs/native-clients.md). Native clients try the highest-bitrate playable version first and can fall back to other versions.
- **Apple apps.** The rusted play button appears in layers of Liquid Glass on iPhone, iPad and Mac. On Apple TV, it moves as you focus the app.
- **Apple Home Screen.** Highlight Corrosion in the top row on Apple TV or add the Recently Added widget on iPhone or iPad to see new movies and shows. Select a title to open its details.
- **Embedded Web UI.** Ships inside the binary with an Apple TV–style layout, typo-tolerant search, A–Z D-pad jump, BlurHash posters, a Live TV time-grid guide and foldable postures.
- **Passkeys & parental controls.** Passkey-only browser sign-in over HTTPS (see [zero-open-port LAN HTTPS](docs/HOW-TO-USE.md#https-on-a-private-lan-zero-open-ports)), TV Quick Connect and app passwords, optional `oidc` SSO, and strict rating caps that hide unrated titles and block Live TV (`403`).
- **Optional Cargo features.** Start with VOD-only Core (`--no-default-features`, 9.1 MB static musl binary) and add `live-tv` (M3U + XMLTV without FFmpeg), `oidc` or one-time `jellyfin-import` only as needed. Full breakdown and limits in [FEATURES.md](FEATURES.md).

## Live TV only

Configure one or more M3U playlists and leave both `movies` and `shows` empty. Corrosion skips library scans, opens the guide in its web, Apple and Android TV apps, and exposes a Live TV library to Jellyfin clients. [Set optional limits per playlist and delegate user management](docs/HOW-TO-USE.md#live-tv-only).

## Quickstart

1. **Install.** Download and verify `corrosion-linux-x86_64-musl` (or VOD-only `corrosion-core-linux-x86_64-musl`) from [Releases](https://github.com/isolson/corrosion/releases), or build from source with `cargo build --release --locked` (`--no-default-features` for Core).
2. **Configure.** Copy the [example config](docs/HOW-TO-USE.md#build-and-configuration) to `~/.config/corrosion/server.json` (`0600`) with your HTTPS `origin`, private `api_key`, writable `state` path and read-only media paths.
3. **Migrate (optional).** Before first start, [import users, rating caps, watch state and artwork](docs/HOW-TO-USE.md#jellyfin-import-and-service-runtime) with a build that includes `jellyfin-import`. Starting fresh? Follow the [greenfield guide](EVALUATION.md#greenfield-planning-no-existing-server).
4. **Start & pair.** Mint the one-time setup code, start Corrosion and open `/#setup` at your HTTPS origin to [create the admin passkey and pair a TV](docs/OPERATIONS.md).
   ```sh
   corrosion ~/.config/corrosion/server.json setup-code
   corrosion ~/.config/corrosion/server.json
   ```
