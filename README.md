<p align="center"><img src="assets/github-hero.webp" alt="Corrosion — The happy path to Jellyfin, Fin, and TV, with a normalized footprint comparison against a full transcoding server" width="100%"></p>
<p align="center">A Jellyfin server replacement in Rust for direct-play movies, series and optional Live TV, with a compatible API subset and an embedded web player.</p>
<p align="center"><a href="FEATURES.md">Features &amp; limits</a> · <a href="docs/HOW-TO-USE.md">Setup guide</a> · <a href="https://github.com/isolson/corrosion/releases">Releases</a> · <a href="scripts/measure.py">Benchmarks</a> · <a href="SECURITY.md">Security</a></p>

Built around the happy path from a month of real Jellyfin server usage, Corrosion keeps **only the features I need and none I don't** — cutting server code and complexity by **over 95%**. Incompatible files can be [remuxed once off-peak](docs/HOW-TO-USE.md#preparing-a-direct-play-library-optional-ingest-remux), or left on Jellyfin running beside it.

| Included | Left out |
|---|---|
| Byte-range playback, resume, Up Next, `.nfo` metadata, `.srt`/`.vtt` subtitles, Infuse / Swiftfin / Neptune | Transcoding, on-the-fly remuxing, FFmpeg, VOD HLS temp files |
| Passkey-only web auth, TV Quick Connect & app passwords, strict parental caps | Legacy browser passwords, music, plugins, SyncPlay, trickplay, intro skip |
| Compile-out Cargo islands: `live-tv`, `oidc`, `jellyfin-import` | Built-in TMDB / TVDB scraping |

## Evaluate & set up with your AI agent

```text
Check out https://github.com/isolson/corrosion and follow EVALUATION.md
```
