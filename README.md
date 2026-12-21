<p align="center"><img src="assets/github-hero.webp" alt="Corrosion — The happy path to Jellyfin, Fin, and TV, with a normalized footprint comparison against a full transcoding server" width="100%"></p>
<p align="center">A Jellyfin server replacement in Rust for direct-play movies, series and optional Live TV, with a compatible API subset and an embedded web player.</p>
<p align="center"><a href="FEATURES.md">Features &amp; limits</a> · <a href="docs/HOW-TO-USE.md">Setup guide</a> · <a href="https://github.com/isolson/corrosion/releases">Releases</a> · <a href="scripts/measure.py">Benchmarks</a> · <a href="SECURITY.md">Security</a></p>

Built to meet and improve the utilized features and usage patterns of my server and nothing more — cutting server code and complexity by **over 95%**. Incompatible files can be [remuxed once off-peak](docs/HOW-TO-USE.md#preparing-a-direct-play-library-optional-ingest-remux), or left on Jellyfin running beside it.

- [x] Byte-range playback, resume, Up Next, `.nfo` metadata, and `.srt`/`.vtt` subtitles
- [x] Infuse, Swiftfin, Neptune, and the built-in web UI (EPG timeline, typo search, foldable postures)
- [x] Passkey-only browser auth, TV Quick Connect & app passwords, strict parental rating caps
- [x] Compile-out Cargo islands: `live-tv` (M3U + XMLTV), `oidc` SSO, `jellyfin-import`

**Left out:** transcoding, on-the-fly remuxing, FFmpeg, VOD HLS temp files, legacy passwords, music, plugins, SyncPlay, trickplay, and metadata scraping.

## Evaluate & set up with your AI agent

```text
Check out https://github.com/isolson/corrosion and follow EVALUATION.md
```
