# Corrosion feature matrix

Use this matrix with the SSH playback audit in [docs/HOW-TO-USE.md](docs/HOW-TO-USE.md) to evaluate device compatibility and select Cargo features. Acceptance criteria: [OUTCOMES.md](OUTCOMES.md).

## Always-on Core

| Area | Enforced behavior |
|---|---|
| Library & metadata | Scans local `.nfo` files and sidecar images; never scrapes TMDB/TVDB. Greenfield libraries require external generation (tinyMediaManager, Radarr, Sonarr) with `<mpaa>` tags. Capped accounts see only titles with recognized ratings within cap. |
| Movies & series | Scans local media folders and external subtitles (`.srt`, `.vtt`); serves HTTP byte ranges (`206`) for seeking; tracks per-user favorites, resume positions, and played state. |
| Jellyfin API subset | Implements v10 and v12 route shapes for views, search, item details, episodes, Next Up, playback reports, sessions, health, and library refresh. |
| Direct play | Evaluates source container/codecs against `DeviceProfile.DirectPlayProfiles`. Incompatible clients receive `NoCompatibleStream` + empty `MediaSources`. Rejects VOD HLS requests. |
| Parental rating caps | Any cap blocks Live TV (`403`) and hides/denies missing, unknown, or unrated titles (`NR`, `Unrated`, `Not Rated`, unrecognized labels). Strictest of series/season/episode applies; season inherits series rating only if its own tag is absent. Library views remain visible; cap enforces through playback. |
| Browser auth | Passkeys (WebAuthn) only; no web password login. Requires trusted HTTPS hostname on LAN (bare LAN IPs fail; `localhost` works only locally). |
| Passkey bootstrap & invites | First admin registers at `/#setup` with one-time setup code (`corrosion CONFIG setup-code` offline or loopback `POST /auth/setup-code` online; 24h TTL, 5 attempts). Closes `/auth/bootstrap` and setup codes permanently on success. Admins issue single-use passkey invites for existing accounts (15m TTL or cleared on restart). |
| Account management | Admin-only assignment of Quick Connect codes, app passwords, or passkey invites to other users. `GET /account/users?q=&limit=&offset=` ranks exact > prefix > substring. `GET /account` returns bounded `Users` + `UsersTotal`; `GET /account/devices?all=1` returns hub devices. Web pickers render chips for ≤8 users, searchable combobox above 8 (scales past 1,000 accounts). |
| TV auth | 6-digit Quick Connect with device preview (admins pick target profile). Fallback: revocable 4×4 app passwords for legacy Jellyfin clients. |
| Web UI | Embedded Apple TV-style UI: hero, poster shelves, Up Next, Search tab, D-pad A–Z jump row, player controls, Account, Connect a TV, BlurHash placeholders. Foldable posture support (Surface Duo / Android foldables): Clamshell splits video top / controls+channels bottom; Tent shows full-bleed video + bottom controls. |
| Search | Pure-Rust typo-tolerant ranked search in Search tab and `/Search/Hints`. Case/Latin-diacritic folding; ranks title words > prefixes > compact titles > typos > overview; includes Live TV channels; no fuzzy match on short words/numbers. |
| Artwork & static cache | Resized artwork cached in 256 MiB bounded disk cache at `<state_dir>/thumb-cache`. Static assets send `ETag` + `304`; scripts/styles/manifest use `public, no-cache`; icons use `public, max-age=86400`. |
| Telemetry | Sanitized JSONL on `stderr`: normalized route, method, client/device labels, version, status, bytes, latency, playback rejection `reason`. Disable proxy access logs separately. |

## Optional Cargo feature islands

Default build enables all three islands. Sizes below are unstripped static `x86_64-unknown-linux-musl` releases ([measurement procedure](CONTRIBUTING.md#cross-build-and-measurements)) for Core plus **only** the named island.

| Island | Additions | Total bytes | Selection rule |
|---|---|---:|---|
| Core (`--no-default-features`) | Local VOD, passkeys, Quick Connect, app passwords, embedded UI. | 9,111,280 | Default starting target; add islands only when required. |
| `live-tv` | M3U tuners, prioritized XMLTV guides, channel mapping, shared slots, MPEG-TS/HLS proxy, `/LiveTv/*`, Guide EPG + on-now Grid + category filter (`group-title` → `Tags`), in-player Guide drawer. Adds CRC, HTTP streaming, [hls.js](web/hls.LICENSE). Capped accounts get `403`. | 13,970,680 | Enable only if Live TV is required. |
| `oidc` | OIDC discovery, redirect/callback with PKCE, state, nonce, subject mapping. Adds `openidconnect` + HTTPS client. | 13,747,464 | Enable only if external SSO is required beyond passkeys. |
| `jellyfin-import` | One-shot read-only `jellyfin.db` import (users, caps, played, favorites, resume by path/type) + repeatable `import-metadata` (artwork, ratings, overviews, genres, episode numbers, BlurHash → `state.json.meta`). Adds `rusqlite` + bundled SQLite. | 10,846,320 | Enable only for Jellyfin migration; rebuild without it after import. |

- `live-tv` and `oidc` share HTTP/TLS deps (sizes are non-additive).
- Core includes XML parsing (`.nfo`). Inspect Core production deps: `cargo tree --no-default-features -e normal`.

### Live TV constraints

- Any rating cap returns `403` on all Live TV routes.
- Concurrent viewers on the same channel share one upstream connection with independent leases; slot limit enforces globally; interrupted streams reconnect automatically.
- Per-channel ring buffer: ≤6 segments, ≤8 MiB each, zero temp files.
- Invalid XMLTV responses preserve the last valid guide. Sources must be MPEG-TS or unencrypted HLS with TS segments.
- **Max streams:** `POST /account/tuner` `{"slots": n}` (or Account → Server), `1..=16`, persists in `state.json`, overrides `tuner.slots`. Applies to new tunes immediately without dropping active streams.
- **Refresh:** `POST /LiveTv/Refresh` (or Live TV tab). Auto-refreshes every 4h on success; retries with backoff on failure.
- **Leases:** ≤2 leases per device (3rd evicts oldest). Idle direct MPEG-TS viewers reap after `idle_ms`.
- **Guide intake:** Streaming XMLTV parser (never buffers whole document); gzip detected by magic bytes (`.xml.gz` or `Content-Encoding: gzip`); accepts `<!DOCTYPE>`. Caps: 1 GiB decoded, 512 MiB wire, 128 MiB playlist, 1 MiB XML event.
- **Channel logos:** Priority `tvg-logo` > XMLTV `<icon>`. Server-fetched with SSRF guards: public unicast per hop, ≤5 redirects, no HTTPS→HTTP downgrade, 2 MiB max, 5 s deadline; decoded and re-encoded via `image`, served at `/Items/{id}/Images/Primary`.
- **HTTP stream redirects:** `tuner.allow_http_stream_redirects` defaults to `false`. Enable only when provider HTTPS stream URLs redirect to HTTP edge servers. Playlists/guides never downgrade.

### Runtime switches

- Disable Live TV at runtime: omit `tuner` or leave `playlists`/`guides` empty.
- Disable OIDC at runtime: omit `oidc` or set `null`.
- Inactive feature routes return `404`; UI hides controls; existing OIDC sessions fail while OIDC is inactive.
- Builds compiled without an island reject active config or CLI commands for that island. Rebuild to strip code/deps.

## Out of scope (do not implement)

- **VOD transcoding / on-the-fly remuxing:** Serve files as stored. Browsers typically reject AC-3/E-AC-3, HEVC, and MKV; native TV/mobile apps support wider codecs. Use [ingest remux](docs/HOW-TO-USE.md#preparing-a-direct-play-library-optional-ingest-remux) or run Jellyfin beside Corrosion.
- **VOD HLS generation:** Reject VOD HLS routes.
- **Music/audio libraries:** Out of scope (movies/episodes keep their audio tracks).
- **Plugins, trickplay, intro detection, SyncPlay, user playlists:** Out of scope. Keep empty compatibility stubs for polled routes only.
- Footprint reference: 9,315 Rust LOC vs 208,464 C# LOC in [Jellyfin 10.11.0](https://github.com/jellyfin/jellyfin/releases/tag/v10.11.0) (different scope and language).

## Verification levels

| Layer | Scope |
|---|---|
| Local Rust tests | Synthetic media, Jellyfin v10/v12 routes, rating caps, auth, mock OIDC IdP, read-only SQLite fixture, Live TV fault injection. |
| Local Chromium (`tests/browser.cjs`, `tests/ui-eval`) | Embedded UI, virtual passkeys, Quick Connect, app passwords, direct play, codec rejection, live playback, VOD-only Account check. |
| Physical hardware | Not covered by automated tests. Verify Infuse, Swiftfin, Neptune, Jellyfin Media Player, Android TV, and Roku on target hardware/app versions for every required container, codec, audio track, and subtitle format. File gaps per [CONTRIBUTING.md](CONTRIBUTING.md). |
