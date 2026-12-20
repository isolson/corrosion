# Corrosion features

Use this matrix to decide which devices to try and which features to compile.
Compare it with [30 days of playback](docs/HOW-TO-USE.md) before you switch a device.
[OUTCOMES.md](OUTCOMES.md) defines the acceptance criteria.

## Always-on Core

| Area | Behavior |
|---|---|
| Library and metadata | Corrosion scans local `.nfo` files and sidecar images. It does not scrape TMDB or TVDB. Without a Jellyfin import, use tinyMediaManager, Radarr or Sonarr to generate artwork and `.nfo` files with `<mpaa>`. Accounts with rating caps see only titles with recognized ratings within the cap. |
| Movies and series | Scan local folders for media and external subtitles. Serve byte ranges for seeking. Track favorites, resume positions and played items per user. |
| Jellyfin API subset | Support v10 and v12 route shapes for views, search, details, episodes, Next Up, playback reports and sessions. Automation can check health and request library refreshes. |
| Direct play | Check the device profile against the source during playback negotiation. An incompatible profile gets `NoCompatibleStream` and an empty `MediaSources` array. Reject VOD HLS requests. |
| Parental controls and rating caps | Any rating cap blocks Live TV (`403`). Every cap blocks missing, unknown and explicit unrated ratings, including `NR` and `Unrated`. Apply the strictest series, season and episode rating. A season inherits the series rating only if the tag is absent. Keep library views visible. Enforce the cap through playback. |
| Browser access | Use a passkey for local sign-in. WebAuthn requires an HTTPS hostname on the LAN. A bare LAN IP fails. The `localhost` exception works only on the same machine. |
| Passkey setup | A one-time setup code (`corrosion CONFIG setup-code` offline, or loopback `POST /auth/setup-code` while running) registers the first administrator passkey at `/#setup`. The code lasts 24 hours and allows five attempts. The first administrator passkey closes `/auth/bootstrap` and setup codes permanently. An administrator can issue a single-use passkey invite for an existing account. It expires after 15 minutes or a restart. |
| Account management | Only an administrator assigns a Quick Connect code, app password or passkey invite to another user. `GET /account/users?q=&limit=&offset=` searches users with exact, prefix then substring ranking. `GET /account` returns a bounded `Users` list and `UsersTotal`. `GET /account/devices?all=1` returns the hub device list. The web pickers show chips up to 8 users and a searchable combobox above that, so a server with 1,000 or more users stays usable. |
| TV access | Preview and approve a six-digit Quick Connect code. Administrators can choose the TV profile. For older clients, use a revocable app password with four groups of four characters. The web UI has no password login. |
| Web UI | The executable embeds an Apple TV–style interface with a featured title, poster rows, Up Next, a Search tab, an A–Z jump row for the D-pad, playback controls, account management and a TV connection screen. BlurHash placeholders fill posters before the image loads. On a Surface Duo or an Android foldable, the player uses the Clamshell posture: video on the upper screen, controls and the live channel list on the lower screen. The Tent posture shows full-bleed video with controls at the bottom. |
| Search | Pure-Rust ranked search with typo tolerance in the Search tab and `/Search/Hints`. It folds case and Latin diacritics, ranks title words above prefixes, compact titles, typos and overview text, and includes Live TV channels. Short words and numbers never fuzzy-match. |
| Artwork and caching | Resized artwork lives in a 256 MiB bounded disk cache at `<state_dir>/thumb-cache`. Static assets carry an `ETag` and return `304`. Scripts, styles and the manifest use `public, no-cache`. Icons use `public, max-age=86400`. |
| Operations | Read sanitized JSONL on stderr. Each request records a normalized route, method, client and device labels, version, status, bytes and latency. Playback rejections include a reason. Protect proxy logs separately. |

## Optional feature islands

Cargo enables all three by default. Each size below includes Core and **only** the named island.
The [measurement procedure](README.md#reproduce-the-measurements) uses unstripped static Linux releases.

| Island | What it adds | Total bytes | When to skip it |
|---|---|---:|---|
| Core alone | No tuner, identity provider or importer | 9,111,280 | Start here for local video and passkeys. |
| `live-tv` | Any account with a rating cap gets `403` for Live TV. M3U tuners, prioritized XMLTV guides, channel mapping, shared slots, MPEG-TS and HLS, guide controls and `/LiveTv/*`. The M3U `group-title` becomes the channel's `Tags` entry, so the guide filters by category. The web Live TV page offers a `Guide` EPG timeline and an on-now `Grid` view with a quick channel and show filter. The in-player Guide drawer has the same filter. Adds CRC, HTTP streaming and [hls.js](web/hls.LICENSE). | 13,970,680 | Skip it if nobody watches live channels. |
| `oidc` | OpenID Connect discovery, redirect and callback, PKCE, state, nonce and subject mapping. Adds `openidconnect` and an HTTPS client. | 13,747,464 | Skip it if local passkeys cover browser access. |
| `jellyfin-import` | Read a consistent `jellyfin.db` snapshot once. Copy users, caps, played state, favorites and resume positions by path and type. The repeatable `import-metadata` command copies artwork, ratings, overviews, genres, episode numbers and BlurHash values into `state.json.meta`. Adds `rusqlite` and bundled SQLite. | 10,846,320 | Skip it for a new library or after import. The server keeps its own JSON state. |

Live TV and OIDC share HTTP and TLS dependencies. Their sizes do not add directly.
Core uses XML for NFO files. The local test client also uses HTTP in every build.
Inspect the production graph with `cargo tree --no-default-features -e normal`.

### Live TV limits

Any parental rating cap blocks Live TV (`403`).
Viewers on the same channel share an upstream connection. Each viewer gets a separate lease.
The tuner limits simultaneous connections and retries interrupted streams.
A channel keeps up to six segments in its ring, each at most 8 MiB. It writes no temporary media files.
Invalid XMLTV responses leave the last valid guide intact. Use MPEG-TS or unencrypted HLS with TS segments.

- **Max streams.** An administrator sets the provider limit from **Account → Server** or `POST /account/tuner` with `{"slots": n}`, `n` from 1 to 16. The value persists in `state.json` and overrides `tuner.slots`. New tunes use the new limit at once. A lower limit never interrupts a stream in progress.
- **Refresh channels.** An administrator reloads playlists, guides and logo references from the Live TV tab or `POST /LiveTv/Refresh`. Successful refreshes repeat every four hours. Failures retry sooner with backoff.
- **Leases.** One device holds at most two leases. A third tune evicts that device's oldest lease. A direct MPEG-TS viewer that stops reading is reaped after the `idle_ms` window, so a stalled client frees its slot.
- **Guide intake.** XMLTV streams to the parser and is never held whole. Gzip is detected by magic bytes, so `Content-Encoding: gzip` and `.xml.gz` files both work. A `<!DOCTYPE>` is accepted. Limits: 1 GiB decoded, 512 MiB on the wire, 128 MiB per playlist, 1 MiB per XML event.
- **Channel logos.** The playlist `tvg-logo` wins. The XMLTV `<icon>` is the fallback. The server fetches each logo itself with SSRF guards: public unicast addresses only, every redirect hop checked, at most five hops, never HTTPS to HTTP, 2 MiB body cap, 5 second deadline. Only bytes that decode as an image are re-encoded, cached and served at `/Items/{id}/Images/Primary`.
- **HTTP stream redirects.** `tuner.allow_http_stream_redirects` defaults to `false`. Set it to `true` only for a provider whose HTTPS stream URLs redirect to plain-HTTP edge servers. Playlists and guides never downgrade.

### Runtime switches

Omit `tuner` or leave `playlists` and `guides` empty. Set `oidc` to `null` or omit it.
Inactive routes return 404 and the UI hides their controls. Existing OIDC sessions cannot authenticate while OIDC is inactive.
A build without an island rejects active settings for it. A build without the importer rejects the import command.
Only a rebuild removes code and dependencies.

## What stays out

- VOD transcoding and on-the-fly VOD container remuxing. Both require conversion jobs and output management. Corrosion sends each file as stored, so the file must already use a container and codecs that the player direct-plays. Chromium and other open-source browsers typically cannot play Dolby AC-3 or E-AC-3 audio, and most cannot play HEVC or MKV without licensed decoders. Native TV and mobile apps decode a wider set directly. Remux or convert such files once at ingest with the [recipe in the guide](docs/HOW-TO-USE.md#preparing-a-direct-play-library-optional-ingest-remux), or keep Jellyfin available for clients that need conversion.
- VOD HLS generation. Corrosion rejects VOD HLS requests.
- Music and audio libraries require a separate catalog and playback model. Movies and episodes still include audio tracks.
- Plugins require an extension runtime. Trickplay and intro detection require extra media analysis and storage.
- SyncPlay sessions and user playlists require additional shared state. M3U tuner inputs remain available with Live TV.

Some clients poll unused endpoints such as SyncPlay and media segments. Empty compatibility responses do not implement those features.
These boundaries help keep the server small. The measured source comparison is **9,263 Rust lines versus 208,464 C# lines** in [Jellyfin 10.11.0](https://github.com/jellyfin/jellyfin/releases/tag/v10.11.0).
Scope and language both differ. This count cannot isolate the effect of either one.

## Client verification

| Evidence | What it covers |
|---|---|
| Local Rust tests | Synthetic media, Jellyfin requests, rating limits, sign-in, a mock identity provider, a read-only database fixture and tuner fault injection. |
| Local Chromium | Embedded UI, virtual passkeys, Quick Connect, app passwords, direct play, codec rejection and live playback. The VOD-only check opens Account without a tuner. |
| Physical devices | No hardware certification from these tests. Verify Neptune, Channels, TellyFlip, Moonfin, Jellyfin iOS, Android TV and Roku on the actual device and app version. |

Check each required container, video codec, audio track and subtitle format. Record gaps with the [contribution checklist](CONTRIBUTING.md).
