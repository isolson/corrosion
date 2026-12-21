<p align="center"><img src="assets/github-hero.webp" alt="Corrosion — The happy path to Jellyfin, Fin, and TV, with a normalized footprint comparison against a full transcoding server" width="100%"></p>
<p align="center">A Rust server for direct-play movies, series and optional Live TV, with a Jellyfin-compatible API subset and an embedded web player.</p>
<p align="center"><a href="FEATURES.md">Features &amp; limits</a> · <a href="docs/HOW-TO-USE.md">Setup guide</a> · <a href="EVALUATION.md">AI evaluation</a> · <a href="CONTRIBUTING.md">Contribute</a> · <a href="SUPPORT.md">Support</a> · <a href="PRIVACY.md">Privacy</a> · <a href="SECURITY.md">Security</a> · <a href="LICENSE">MIT License</a></p>

> **Direct play only — no transcoding, no on-the-fly remuxing, zero FFmpeg.** Files stream as stored (`NoCompatibleStream` otherwise). [Remux once off-peak](docs/HOW-TO-USE.md#preparing-a-direct-play-library-optional-ingest-remux), or keep Jellyfin running beside it for anything that needs conversion.

## Why Corrosion

Auditing a month of playback logs on my own Jellyfin server showed nearly every session was already the **happy path** — a TV app or browser playing a file it could already decode — while still paying the RAM, startup, and maintenance cost of a full transcoding stack.

Corrosion keeps **only the features I need and none I don't**, cutting server code and complexity by **over 95%**: one static Linux binary that boots in milliseconds and idles in ~10 MiB of RAM ([reproduce with `scripts/measure.py`](scripts/measure.py)).

| Included | Left out |
|---|---|
| Byte-range streaming, resume, Up Next, `.nfo` & `.srt`/`.vtt`; Infuse/Swiftfin/Neptune API; typo search, EPG timeline/grid, foldable postures | VOD HLS temp files, music, plugins, SyncPlay, trickplay, intro skip |
| Passkey-only browser auth, TV Quick Connect & app passwords, strict parental caps, 1,000+ user lookup | Legacy browser passwords and TMDB/TVDB scraping |
| Compile-out Cargo islands: `live-tv` (M3U + XMLTV ring buffer), `oidc` SSO, `jellyfin-import` | Any disabled island — its code and dependencies drop out at build time |

## Evaluate & set up with your AI agent

Paste into Claude Code, Codex, or your agent (no SSH needed — gives local read-only commands and asks only for redacted counts):

```text
Check out https://github.com/isolson/corrosion and follow EVALUATION.md
```

## Quickstart

1. **Install** a static Linux binary from [Releases](https://github.com/isolson/corrosion/releases) or build with `cargo build --release --locked` ([feature flags](docs/HOW-TO-USE.md#2-build-and-configure)).
2. **Configure** `~/.config/corrosion/server.json` (`0600`) with an API key, read-only media paths, and a LAN HTTPS `origin` ([DNS-01 & Tailscale guide](docs/HOW-TO-USE.md#https-on-a-private-lan-zero-open-ports)).
3. **Start & pair:** run `corrosion server.json setup-code`, start `corrosion server.json`, register your passkey at `/#setup`, and pair a TV with Quick Connect.
