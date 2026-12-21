<p align="center"><img src="assets/github-hero.webp" alt="Corrosion — The happy path to Jellyfin, Fin, and TV, with a normalized technical footprint comparison against a full transcoding server across server source, idle RSS, cold boot, and runtime distribution" width="100%"></p>
<h1 align="center">Corrosion</h1>
<p align="center">A Rust server for direct-play movies, series and optional Live TV, with a Jellyfin-compatible API subset and an embedded web player.</p>
<p align="center"><a href="FEATURES.md">Features &amp; limits</a> · <a href="docs/HOW-TO-USE.md">Setup guide</a> · <a href="EVALUATION.md">AI evaluation</a> · <a href="https://github.com/isolson/corrosion/releases">Releases</a> · <a href="SUPPORT.md">Support</a> · <a href="PRIVACY.md">Privacy</a> · <a href="SECURITY.md">Security</a> · <a href="LICENSE">MIT License</a></p>

> **Direct play only — no transcoding or on-the-fly remuxing.** Corrosion serves files as stored (`NoCompatibleStream` otherwise). [Remux once off-peak](docs/HOW-TO-USE.md#preparing-a-direct-play-library-optional-ingest-remux), or keep Jellyfin running beside it for playback that needs conversion.

## Why Corrosion

Most home media servers are built around the hard case: real-time FFmpeg transcoding, plugins, music libraries, trickplay, and background jobs. Auditing a month of real playback logs on my own Jellyfin server showed nearly every session was already the **happy path** — a capable TV app or browser direct-playing a file it already understood — while still paying the RAM, startup, and maintenance cost of a full transcoding stack.

Corrosion keeps **only the features I need and none I don't**, cutting server code and complexity by **over 95%**. One static Linux binary (web player embedded, zero FFmpeg, zero .NET, zero temp files) boots in milliseconds, idles in ~10 MiB of RAM, mounts media read-only beside Jellyfin, and compiles out unused Cargo feature islands (`live-tv`, `oidc`, `jellyfin-import`) at build time.

| Included | Intentionally left out |
|---|---|
| Direct-play movies & series (byte ranges, resume, Up Next, `.nfo` metadata, `.srt`/`.vtt` subtitles) | VOD transcoding, on-the-fly remuxing, and VOD HLS temp files |
| Jellyfin API subset (Infuse, Swiftfin, Neptune) + embedded web UI (typo search, EPG timeline/grid, foldable postures) | Music libraries, playlists, plugins, SyncPlay, trickplay, intro skip |
| Passkey-only browser auth, TV Quick Connect & app passwords, strict parental caps, 1,000+ user admin lookup | Legacy browser passwords and built-in TMDB/TVDB scraping |
| Optional islands: `live-tv` (M3U + XMLTV + ring buffer, no FFmpeg), `oidc` SSO, `jellyfin-import` | Everything else — disable any island to strip its code & deps |

## Evaluate & set up with your AI agent

Paste into Claude Code, Codex, or your coding agent (needs **no SSH access** — gives read-only local commands and asks only for redacted counts):

```text
Check out https://github.com/isolson/corrosion and follow EVALUATION.md
```

## Quickstart

1. **Install:** Grab a static Linux binary from [Releases](https://github.com/isolson/corrosion/releases) (full or VOD-only core) or build from source (`cargo build --release --locked`, see [feature flags](docs/HOW-TO-USE.md#2-build-and-configure)).
2. **Configure:** Create `~/.config/corrosion/server.json` (`0600`) with a private API key, read-only media paths, and your LAN HTTPS `origin` ([zero-open-port DNS-01 & Tailscale guide](docs/HOW-TO-USE.md#https-on-a-private-lan-zero-open-ports)).
3. **Run & pair:** Mint a one-time setup code (`corrosion server.json setup-code`), start `corrosion server.json`, register your passkey at `/#setup`, and pair a TV with Quick Connect.

Full walkthrough, greenfield setup, and one-time Jellyfin import: [docs/HOW-TO-USE.md](docs/HOW-TO-USE.md) · Feature matrix & trade-offs: [FEATURES.md](FEATURES.md) · Reproduce footprint numbers: [scripts/measure.py](scripts/measure.py) · [Contribute](CONTRIBUTING.md)
