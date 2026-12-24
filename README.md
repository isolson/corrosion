<p align="center"><img src="assets/github-hero.webp" alt="Corrosion — The happy path to Jellyfin, Fin, and TV, with a normalized footprint comparison against a full transcoding server" width="100%"></p>
<p align="center">A Jellyfin server replacement in Rust for direct-play movies, series and optional Live TV, with a compatible API subset and an embedded web player.</p>
<p align="center"><a href="FEATURES.md">Features &amp; limits</a> · <a href="docs/HOW-TO-USE.md">Setup guide</a> · <a href="https://github.com/isolson/corrosion/releases">Releases</a> · <a href="scripts/measure.py">Benchmarks</a> · <a href="SECURITY.md">Security</a> · <a href="PRIVACY.md">Privacy</a> · <a href="SUPPORT.md">Support</a> · <a href="CONTRIBUTING.md">Contribute</a></p>

Built to meet and improve the utilized features and usage patterns of my server and nothing more — **9,315 lines of production Rust** vs 208,464 lines of C# in Jellyfin 10.11.0 (cutting server code by **over 95%**). Incompatible files can be [remuxed once off-peak](docs/HOW-TO-USE.md#preparing-a-direct-play-library-optional-ingest-remux), or left on Jellyfin running beside it.

| Local measurement ([reproduce](scripts/measure.py)) | Default build | VOD-only Core |
|---|---:|---:|
| Static Linux `x86_64-unknown-linux-musl` release | 17.5 MB | 9.1 MB |
| Cold start to `200` on `GET /health` | ~7 ms | ~7 ms |
| Idle RSS (empty library) | 9.7 MiB | 8.6 MiB |

- [x] Native Apple and Android clients select the highest-bitrate playable version first and can fall back to other versions
- [x] [Pre-encoded fallback versions](docs/multi-version-contract.md) and web quality selection that keeps paused videos paused
- [x] Byte-range playback, resume, Up Next, `.nfo` metadata, and sidecar or embedded text subtitles
- [x] Infuse, Swiftfin, Neptune, and the built-in web UI (EPG timeline, typo search, foldable postures)
- [x] Passkey-only browser auth, TV Quick Connect & app passwords, strict parental rating caps
- [x] Compile-out Cargo islands: `live-tv` (M3U + XMLTV), `oidc` SSO, `jellyfin-import`

**Left out:** transcoding, on-the-fly remuxing, FFmpeg, VOD HLS temp files, legacy passwords, music, plugins, SyncPlay, trickplay, and metadata scraping.

## Quickstart

Download and verify a [release binary](https://github.com/isolson/corrosion/releases) (or `cargo build --release --locked --no-default-features`), create a `0600` [config file](docs/HOW-TO-USE.md#build-and-configuration), and [configure HTTPS](docs/HOW-TO-USE.md#https-on-a-private-lan-zero-open-ports). Run these commands, then register the first admin passkey at `https://<origin>/#setup`:

```sh
corrosion server.json setup-code       # prints one-time XXXXX-XXXXX code
corrosion server.json 2>>requests.jsonl &
curl -fsS http://127.0.0.1:8097/health # {"healthy":true,"scanning":true}
```

## Evaluate & set up with your AI agent

Run the [local audit](EVALUATION.md#migrator-audit-jellyfin-or-plex) and share only redacted counts. No SSH access required.

```text
Check out https://github.com/isolson/corrosion and follow EVALUATION.md
```
