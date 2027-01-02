# Corrosion setup and operations guidance

Guidance for agents deploying and operating Corrosion over operator-provided SSH after evaluation ([EVALUATION.md](../EVALUATION.md)). Obtain explicit operator approval before modifying live services, configs, proxy rules, or media files. Never print, commit, or log secrets or provider URLs.

## Watching Live TV together

Tune the same channel on the same Corrosion server and match the Better Picture setting. Updated Apple, Android and supported web players line up automatically once the stream buffers, even across accounts and networks. A new channel can jump once as it starts. During playback, smaller speed changes gradually correct drift. A half-second difference can take about 100 seconds to close. After buffering, a two-second gap can take about seven minutes. The player keeps adjusting while the gap shrinks. If a large gap persists, pause and resume that screen to let it try again. Slow connections may fall out of sync. Pausing affects only that screen. Play brings it back into sync. TV and soundbar processing can add delay after playback.

## Live TV only

Use a build with `live-tv`. Set `movies` and `shows` to `[]` or omit both. Supply private M3U addresses in `tuner.playlists`. A configured library path keeps mixed mode even if the directory is empty. Restart after config edits.

- Omit `playlist_slots` for unlimited sources. For three playlists, `"playlist_slots": [4, 0, 12]` limits the first and third to four and twelve distinct channels. Zero means unlimited. Keep entries aligned with playlist order. Channel IDs after the first playlist include the source position, so existing favorites for those channels may need updating.
- `"slots": 0` removes the global limit. A saved Admin → Server → Max streams setting overrides configuration across restarts. Select Unlimited there to clear an old cap. Positive global limits and source limits both apply. Full sources return HTTP 429 for new channels. Existing viewers share one upstream per channel.
- Admin → Users grants the user manager role. Managers can create and remove standard users, issue their first passkey invites, set rating limits and toggle Live TV. Only admins grant roles or change server settings. Rating caps and imported restrictions still deny Live TV. `POST /account/users` takes `Username` and optional booleans `IsUserManager` and `EnableLiveTvAccess`.
- Inspect redacted per-source `Used` and `Limit` in `GET /LiveTv/Status`. Refresh retries and stream reconnects are automatic. A restart clears cached channels. There is no automatic substitution of another provider’s feed.

## Build and configuration

- **Binary:** Install a verified static Linux release binary (`corrosion-linux-x86_64-musl` or `corrosion-core-linux-x86_64-musl`, checked against `SHA256SUMS.txt`), or build static `x86_64-unknown-linux-musl` from source (`cargo build --release --locked` with `--no-default-features` plus only needed comma-separated islands from `live-tv`, `oidc`, `jellyfin-import`; macOS cross-build notes in [CONTRIBUTING.md](../CONTRIBUTING.md#cross-build-and-measurements)). Append `,jellyfin-import` only for one-shot migration, then rebuild without it.
- **Config file invariants:** Single JSON file (`0600`, dir `0700`); zero environment variable overrides; unknown JSON keys are rejected (`deny_unknown_fields`). Service user gets private writable state dir and read-only media mounts. Corrosion writes `state.json`, `state.json.library`, and `state.json.meta` as `0600` alongside `thumb-cache/`, `subtitle-cache/` and `artwork/`.
- **Core keys & defaults:** `listen` (default `127.0.0.1:8096`; use e.g. `127.0.0.1:8097` beside Jellyfin), `origin` (default `https://tv.example.com`; explicit public HTTPS URL without trailing slash — becomes WebAuthn `rpId`, never change after passkey registration), `state` (default `corrosion.db`), `api_key` (runtime minimum `24` chars, use `≥32` random bytes, never echo to logs/history), `movies` (array of paths), `shows` (array of paths). Omit `tuner` and `oidc` (or leave inactive) for Core builds.
- **`live-tv` (`tuner` object):** `playlists` (private M3U URLs), `guides` (prioritized XMLTV URLs; gzip/`<!DOCTYPE>` supported; caps 1 GiB decoded, 512 MiB wire), `mapping` (M3U `tvg-id` → XMLTV channel ID; `group-title` becomes guide category), `slots` (default `0` in live-only mode and `1` otherwise, runtime override via `POST /account/tuner`), `user_agent` (default `"Corrosion"`), `deadline_ms` (default `5000`), `idle_ms` (default `18000`), `allow_http_stream_redirects` (default `false`; enable only when HTTPS stream URLs redirect to HTTP edges; playlists/guides never downgrade). A stream response may include a same-origin `Link: <...>; rel="alternate"` header whose `HEAD` returns `X-Quality` (≤16 chars) for Better Picture; opening an alternate feed uses a spare slot and returns `429` when full or when the device already holds two leases, without evicting active streams.
- **`oidc` object:** `issuer` (HTTPS discovery URL), `client_id`, optional `client_secret`, `subjects` (verified `sub` → Corrosion user ID). Register `<origin>/auth/oidc/callback` at IdP and restart after config edits.

```json
{
  "listen": "127.0.0.1:8097",
  "origin": "https://tv.example.com",
  "state": "/var/lib/corrosion/state.json",
  "api_key": "REPLACE_WITH_32_RANDOM_BYTES_HEX",
  "movies": ["/srv/media/Movies"],
  "shows": ["/srv/media/Shows"],
  "tuner": {
    "playlists": [], "guides": [], "mapping": {},
    "slots": 1, "user_agent": "Corrosion", "deadline_ms": 5000, "idle_ms": 18000,
    "allow_http_stream_redirects": false
  },
  "oidc": null
}
```

### Automatic scans and genre rules

The web app reuses Movies and Shows for one minute. After an automatic scan, revisit the tab after a minute or reload the page to see new titles immediately. A manual library refresh in the same browser tab clears both cached lists.

Both settings are optional. Add either or both to the server configuration.

```json
{
  "scan_interval_seconds": 900,
  "genre_rules_file": "/etc/corrosion/genres.json"
}
```

A positive interval of at least 60 seconds enables automatic library scans. Zero disables the timer. The timer waits for the interval after each scheduled scan and skips a tick if another scan is running. Startup and explicit refreshes work independently. Put manual additions in a configured library. TV episodes need a series folder.

For local request automation, set `"request_inventory": true` and use a scan interval below 30 minutes. Restart to apply. The first scan reads older NFO entries once. Send the MediaBrowser API key from loopback to `GET /Library/RequestInventory/Movie/{tmdb}` or `GET /Library/RequestInventory/Series/{tvdb}`. The response covers configured roots and gives episode positions with TVDB IDs. A running scan, incomplete evidence or a scan at least 30 minutes old returns 503. A visible symlink or an unindexed video format also blocks inventory. A configured media root with no indexed video blocks inventory unless it holds a real `.staging` directory, not a symlink; the importer's `.staging` folder on the mounted disk proves the mount. Create `.staging` only on the mounted disk, never on the bare mount point. Hold acquisition until the next complete scan. Verify playback separately.

Keep the rules file private. Restart after changing it. A missing or invalid configured file prevents startup. This example uses fictional titles.

```json
{
  "overrides": [{"kind":"Series","title":"City Clinic","year":2021,"genre":"Medical"}],
  "assignments": [{"kind":"Movie","title":"Far Away","year":2020,"genre":"Adventure"}],
  "rules": [
    {"genre":"Family","all":["Family","Animation"]},
    {"genre":"Mystery","any":["Mystery"],"phrases":["private detective"]},
    {"genre":"Comedy","any":["Comedy"]}
  ],
  "fallback":"Unclassified"
}
```

1. Overrides take priority over saved assignments. Both match type, normalized title and year. If a year is unavailable, the title must have only one match for that type.
2. The first matching rule wins. All tags in `all` must match. If you also specify `any` or `phrases`, at least one of those tags or phrases must match. Phrases match whole words in the title or overview. Rules never learn from earlier picks.
3. If a movie loses its tags after a container change, the previous genre can fill a gap when the directory, file stem and title still match and the years agree when known. Otherwise unmatched items use the fallback. Each scan checks again.

Corrosion applies the result to browsing and search. It leaves media, NFO files, parental ratings and source genres intact. Remove the rules setting and restart to restore source genres.

## Preparing a direct-play library (optional ingest remux)

Use the [codec audit](../scripts/audit-codecs.py) and [FFmpeg log audit](../scripts/audit-ffmpeg-logs.py) for grouped counts. The [remux script](../scripts/remux-direct-play.sh) prints a plan by default. Test it on a staged copy. Set `ARCHIVE_DIR` and `APPLY=1` only when you intend to move originals and write MP4 files.

- **Target profile:** `.mp4` with `-movflags +faststart` (skip above size cap, e.g. 8 GiB, to avoid a second full copy); video copied (`-c:v copy`, never re-encoded) with `-tag:v hvc1` on HEVC only (skip AV1); copy `aac`/`ac3`/`eac3`, convert `dts`/`truehd`/`flac`/`pcm*`/`mlp`/`opus`/`vorbis` to E-AC-3 640k, append stereo AAC 192k if no AAC track exists (automatic selection skips commentary when possible); extract first text subtitle (`subrip`/`ass`/`ssa`/`webvtt`/`mov_text`) to sidecar `.srt` (served as WebVTT on request); omit PGS bitmap subtitles (OCR or replace externally).
- **Safety invariants:** Run at idle priority (`nice -n 19`, `ionice -c 3`). Dry-run first on a staged pilot copy — never run in place on an active Jellyfin/Plex library during side-by-side evaluation (`.mkv` → `.mp4` breaks existing server paths/watch state). Write to a hidden temp dotfile (ignored by Corrosion scanner), verify video stream and positive duration with `ffprobe`, archive originals under full source path (fail closed on collision, never `rm`), swap verified `.mp4` into place, and retain originals until verified on all client devices.
- **Ongoing ingest & metadata:** Wire remuxing into Radarr/Sonarr post-import hooks or Tdarr/FileFlows/Unmanic once validated. Before retiring Jellyfin (and for greenfield/Plex libraries), enable Radarr/Sonarr **Kodi (XBMC) / Emby** metadata (`.nfo` with `<mpaa>`/`<aired>`, posters, series-root `seasonNN-poster.jpg`, and `<stem>-thumb.jpg`) or tinyMediaManager, and trigger loopback `POST /Library/Refresh` (after remux) or `POST /Library/Media/Updated` with `X-Emby-Token`.

## Jellyfin import and service runtime

Skip import for greenfield and Plex installs; import requires `jellyfin-import` and a unified Jellyfin 10.11+ database.

- **One-shot import:** Stop Corrosion, back up state, match Jellyfin's absolute `movies`/`shows` paths, verify a checkpointed WAL snapshot (empty `-wal`) containing `Users` (with rating column), `UserData`, and `BaseItems`, and run `corrosion CONFIG import <snapshot.db> [METADATA_DIR]`. Supply the metadata directory for a relocated snapshot. Opens DB read-only, matches by type/path, merges played/favorite across `CustomDataKey`, keeps furthest resume tick, skips disabled accounts, restricts Live TV on limited accounts, and also imports metadata/artwork. Re-grant extra administrators in `#/admin`. Check rating caps and confirm that restricted users may see all VOD folders. Verify output counters (`skipped`, `skipped_disabled`, `live_tv_restricted`, `folder_restricted`, `preference_restricted`, `meta_items`, `artwork_copied`, `artwork_missing`) against the audit.
- **Repeatable metadata/artwork import:** Run `corrosion CONFIG import-metadata <snapshot.db> [METADATA_DIR]` (omit `METADATA_DIR` if `jellyfin.db` sits beside `metadata`). Writes `<state>.meta` and `<state_dir>/artwork` (`0700`) without touching `state.json` (safe while running; applied on next scan). Missing, symlinked, >25 MiB, or out-of-root images count in `artwork_missing`; zero matches preserve existing `.meta`; WAL DB in read-only dir opens immutable (refuses non-empty `-wal`).
- **Repeatable password import:** Stop Corrosion first because a running server does not reread state, then run `corrosion CONFIG import-passwords <jellyfin.db>`. Gives each Corrosion user the password of the Jellyfin user with the same name (ignoring case) as one revocable app password labelled `"Jellyfin password"`, so existing native apps keep the old username and password. Stores the Jellyfin PBKDF2-SHA512 hash, not a plain digest. Skips disabled users, users with no match, empty passwords, and unsupported hashes, and prints counters (`imported`, `skipped_disabled`, `no_user`, `no_password`, `unsupported`). A rerun replaces the hash and restores a password that was revoked. Web sign-in still needs a passkey, app passwords never give admin rights, and users without a passkey need a setup invite.
- **Device import:** With Corrosion stopped, run `corrosion CONFIG import-devices <jellyfin.db>` once after `import-passwords` using the same snapshot. Signed-in native apps can keep using their tokens and old Jellyfin user IDs. Corrosion stores only token digests and skips disabled users, Jellyfin Web, and users without a matching account and imported password. Revoke one device to end its session or revoke the Jellyfin password to end all linked sessions. Corrosion refuses repeat imports, so revoked sessions cannot be restored by rerunning the command.
- **Runtime & supervision:** Launch `corrosion CONFIG` with `stderr` JSONL redirected to a private `requests.jsonl`. Serves immediately from `state.json.library` while scanning in background (`GET /health` returns `{"healthy":true,"scanning":true}` until finished) and refreshes tuners every 4h when playlists exist. On `SIGTERM` or `SIGINT`, Corrosion closes active Live TV streams, drains in-flight requests for up to 5 seconds, and flushes buffered watch progress to `state.json` before exiting. Supervise via `systemd` on approved hosts; leave `MemoryHigh=`/`MemoryMax=` unset by default (size for full scan + Live TV viewers if constrained; verify zero OOM kills via `systemctl status`).

## HTTPS on a private LAN (zero open ports)

Leave existing Jellyfin/Plex on its own port/origin; give Corrosion a separate loopback port and trusted HTTPS origin. WebAuthn rejects bare LAN IPs and bypassed self-signed certs.

- **Own domain + DNS-01 (household default, no client VPN):** Split-DNS `A` record (`tv.example.com` → LAN IP) in router/Pi-hole/AdGuard Home (or public DNS if RFC1918 allowed). Terminate TLS with Caddy + zone-scoped DNS plugin or Certbot DNS plugin + nginx.
- **Tailscale HTTPS ($0 domain cost; Tailscale required on every client):** Enable MagicDNS + HTTPS Certificates, set `origin` to `https://<node>.<tailnet>.ts.net`, terminate TLS in nginx (`tailscale cert` + renewal timer before 90d expiry) or Caddy (`tailscaled` cert integration). **Never point `tailscale serve` directly at `127.0.0.1:8097`** — it omits `X-Corrosion-Public: 1` and `X-Real-IP`, exposing loopback-only endpoints to tailnet peers.
- **Mandatory proxy invariants:** Disable access logs on the Corrosion vhost (protects HLS `LiveStreamId` query capability; rely on sanitized `requests.jsonl`), forward `X-Corrosion-Public: 1` (blocks `api_key` and `/auth/bootstrap` from proxy traffic) and `X-Real-IP` (trusted only from loopback with `X-Corrosion-Public` for rate limiting `/auth/` and `/QuickConnect/Initiate`), disable proxy buffering (`proxy_buffering off` / Caddy `flush_interval -1`) for Live TV, enable gzip for JSON/JS/CSS/SVG, disable gzip on `/auth/` and `/QuickConnect/`, and validate proxy config before reloading with approval.

```nginx
access_log off;
proxy_buffering off;
proxy_read_timeout 120s;
send_timeout 10m;
proxy_set_header X-Corrosion-Public 1;
proxy_set_header X-Real-IP $remote_addr;
proxy_pass http://127.0.0.1:8097;
```

## Auth bootstrap, devices, and pilot verification

Follow the [operations guide](OPERATIONS.md) for the passkey, pairing, recovery and verification steps.

- **First admin passkey:** `/auth/bootstrap` and `POST /auth/setup-code` accept loopback only and close permanently once the first admin passkey exists (`__Host-session`, 30d idle TTL). Mint a one-time setup code (`XXXXX-XXXXX`, 24h TTL, 5 attempts, digest-stored) offline before start (`corrosion CONFIG setup-code`, refuses if listening) or online via loopback `POST /auth/setup-code` with `X-Emby-Token`, then have the operator register at `https://<origin>/#setup`. Alternative loopback invite: `POST /account/invites` for fixed admin ID `fe33aa1c45244eff8b212fe6dbd319cb` (confirm via `GET /Users/Me`; single-use, 24h TTL).
- **User invites:** Use the Admin portal (`#/admin`) for users and administrator grants. Admin `POST /account/invites` (`{"user_id":"<id>"}`) returns token + relative `/#invite=<token>` once; manage via `GET /account/invites` and `DELETE /account/invites/{id}` (single-use, 24h TTL persisted across restarts, max 128 active; browser clears fragment and posts token in body only).
- **TV pairing:**
  - Quick Connect: enter the six-digit code within five minutes under Account → Connect a TV → TV Code. Check the preview via `GET /account/quickconnect/{code}` (10 previews/min and 10 failed approvals/min per user ID, persistent across sign-ins); approve via `POST /QuickConnect/Authorize?Code={code}` (admins may specify `user_id`; user search `GET /account/users?q=&limit=&offset=`, scales past 1,000 users).
  - App passwords (non-Quick-Connect clients): native Jellyfin auth only, never give admin rights; web sign-in still needs a passkey, and users without a passkey need a setup invite. Generated passwords use three groups of three lowercase characters (`xxx-xxx-xxx`), match case and hyphens exactly, and store only digests. An imported `"Jellyfin password"` stores the Jellyfin PBKDF2-SHA512 hash, not a plain digest; the user chose this password, so it can be weaker than a generated one. Inspect/revoke via `GET /account/devices` and admin `GET /Sessions`; revoking a password immediately terminates all its sessions and Live TV leases.
- **Pilot verification & rollback:** Verify HTTPS `GET /health`, pair one pilot TV, test browse, seek, subtitles, resume, parental caps, Search typo tolerance, D-pad A–Z jump, and Live TV (if enabled). Audit `requests.jsonl` over SSH for unexpected `status == 404` or non-null `reason` (unknown labels normalize to `other` or `{id}`). Reproduce confirmed gaps offline per [CONTRIBUTING.md](../CONTRIBUTING.md); migrate remaining devices only after pilot passes. Rollback: point pilot device back to Jellyfin/Plex (watch state does not sync post-import).
