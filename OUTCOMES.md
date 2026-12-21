# Corrosion outcomes and acceptance criteria

Target deployment: standalone Rust media and Live TV server at `https://tv.example.com`.
Defines required outcomes, hard constraints, and automated verification criteria. Internal architecture remains implementer-defined.

---

## 1. Direct-play VOD (zero VOD transcoding)

### Required outcomes
- Index and serve movie and TV series libraries from configured read-only directories (local `.nfo`, sidecar artwork, external subtitles, stream metadata).
- Serve target Jellyfin clients:
  - Apple TV / iOS / Android: Neptune, Channels, TellyFlip, Moonfin, Jellyfin iOS, Jellyfin Android TV.
  - Roku: HEVC-capable Jellyfin Roku client.
  - Automation: `GET /Sessions`, `POST /Library/Refresh`, `POST /Items/{id}/Refresh`, `GET /System/Info`, `GET /health`.
- Implement v10 and v12 Jellyfin browse/discovery routes:
  - `/Users/{id}/Views`, `/UserViews`, `/Users/{id}/Items`, `/Items`, `/Users/{id}/Items/{id}`, `/Items/{id}`, `/Items/Latest`, `/Users/{id}/Items/Latest`, `/UserItems/Resume`, `/Users/{id}/Items/Resume`, `/Shows/NextUp`, `/Shows/{id}/Seasons`, `/Shows/{id}/Episodes`, `/Items/{id}/Similar`, `/Movies/Recommendations`, `/Genres`, `/Items/Filters`, `/Items/Counts`, `/Search/Hints`.
  - Artwork delivery: `/Items/{id}/Images/{Primary,Backdrop,Logo,Thumb}` with sizing/format parameters.
  - Empty compatibility stubs: `/SyncPlay/List`, `/MediaSegments/{id}`, `/SpecialFeatures`, `/LocalTrailers`, `/ThemeSongs`, `/ThemeMedia`, `/AdditionalParts`.
- Stream VOD via `GET`/`HEAD /Videos/{id}/stream` with `206 Partial Content` byte-range seeking and external subtitles (`WebVTT`/`SRT`).
- Track per-user state: played (`/Users/{id}/PlayedItems/{id}`), resume position and playback reporting (`/Sessions/Playing`, `/Sessions/Playing/Progress`, `/Sessions/Playing/Stopped`, `/Sessions/Capabilities/Full`), favorites, and optional parental rating caps (`MaxParentalRatingScore`).
- **Parental rating rule:**
  - Only uncapped accounts (`MaxParentalRatingScore == None`) may view or play unrated movies, series, or episodes.
  - Keep library views visible to all accounts.
  - Season inherits series rating only when the season lacks a rating tag.
  - Apply the strictest explicit rating across series, season, and episode; an explicitly unrated season blocks its episodes for every capped account.
  - Treat missing/empty ratings, `NR`, `Unrated`, `Not Rated`, and every unrecognized label (including `TV-PG-BOGUS`) as unrated.
  - Deny unrated items across browse, item detail, playback negotiation, and streaming for every configured cap (including `0` and `u32::MAX`). No numeric score or parent rating overrides this rule.
- Provide one-shot read-only import of users and per-user watch state (played, resume, favorites) from `jellyfin.db`.

### Hard constraint: zero VOD transcoding
- Never transcode or remux VOD files on the fly.
- In `POST /Items/{id}/PlaybackInfo`, validate container, video codec, and audio codec against `DeviceProfile.DirectPlayProfiles`.
- On mismatch (e.g., HEVC on non-HEVC client), return `ErrorCode: "NoCompatibleStream"` with empty `MediaSources`.
- Reject VOD HLS routes (`/Videos/{id}/master.m3u8`, `/Videos/{id}/main.m3u8`, `/Videos/{id}/hls1/...`) cleanly without spawning a transcoder.

### Non-goals
- No VOD transcoding or VOD HLS generation.
- No music/audio libraries.
- No trickplay, intro-skipper/media segments, user playlists, SyncPlay, or plugin runtime.

---

## 2. Live TV / IPTV

### Required outcomes
- Support M3U tuners, multiple prioritized XMLTV EPG sources, and explicit channel-to-guide mapping.
- Implement Jellyfin Live TV endpoints for Roku, Android TV, Apple TV (Neptune, TellyFlip, Channels), and Web UI:
  - `/LiveTv/Channels`, `/LiveTv/Programs`, `/LiveTv/Programs/Recommended`, `/LiveTv/Programs/{id}`, `/DisplayPreferences/livetv`, live stream playback (`live.m3u8`, segments, direct stream), `/LiveStreams/Close`, `DELETE /Videos/ActiveEncodings`.
- Validate XMLTV payloads before replacing existing guide data; HTTP 200 HTML, empty bodies, or malformed XML must never wipe a valid guide.
- Send configured custom `User-Agent` on all upstream M3U, probe, and stream requests.

### Reliability requirements (must be proven by fault-injection tests)
1. **No global tune-in blocking:** Slow/stalled open on Channel A must not delay Channel B. Enforce connect, response-header, and first-media-byte deadlines.
2. **Fast HTTP error rejection:** Upstream 403, 404, 5xx, or non-media (e.g., HTML) bodies fail immediately; never buffer as media or report as open.
3. **Atomic slot limits + shared upstream:** Enforce configured connection limits atomically across MPEG-TS and HLS. Concurrent viewers on one channel share one upstream connection.
4. **Bounded buffer + clean joins:** Keep per-channel buffering bounded in memory (zero temp files); start late joiners on valid packet/keyframe boundaries.
5. **Isolated leases + zero leaks:** Assign unique viewer leases. Closing a stale viewer must never disrupt other viewers. Reap disconnected/abandoned viewers and close idle upstreams promptly.
6. **Automatic upstream reconnect:** Recover transient upstream drops/stalls automatically while keeping downstream viewers attached.
7. **Zero credential leakage:** Never emit M3U, EPG, or stream URLs in logs, errors, HTTP responses, telemetry, or unredacted caches.

---

## 3. Authentication and embedded Web UI

### Web UI boundary and visual target
- Keep browser assets in `web/`, embedded in the binary. Use HTTP/JSON for app APIs and standard browser redirects for OIDC. Test against local fixtures.
- Visual fidelity target: match Apple TV app layout, typography, frosted pill nav, full-bleed hero carousel, 16:9 Up Next cards, 2:3 poster rails, spring button physics, focus/hover elevation, and transitions per [docs/apple-tv-ui-spec.md](docs/apple-tv-ui-spec.md). Keep Rust API unchanged for presentation-only edits.

### Auth & UI outcomes
- **Passkeys (WebAuthn):** Only local browser sign-in method. Remove web password form; reject `POST /auth/password` with 404/405. Gate initial admin bootstrap to configured loopback `api_key` or offline `setup-code`.
- **Passkey invites:** Admin-issued onboarding/recovery for existing accounts. 15m TTL, single-use, signs in user on completion. Reject expired, revoked, invalid, or used links. Keep invite pool bounded and isolated. Strip fragment on page load; send token only in `POST` bodies; omit tokens from lists and logs.
- **Generic OIDC:** Configurable discovery, PKCE/state/nonce validation, and verified `sub` → user ID mapping.
- **Web player:** Browse movies, series, Live TV; direct-play compatible media; display clear error on incompatible codecs.
- **Quick Connect:** Implement `GET /QuickConnect/Enabled`, `POST /QuickConnect/Initiate`, `GET /QuickConnect/Connect`, `POST /QuickConnect/Authorize`, `POST /Users/AuthenticateWithQuickConnect`. Signed-in user previews TV/app before approval; rate-limit previews and failed approvals per user ID across sessions; only admins choose another profile; TV inherits chosen profile's rating cap.
- **Operator/account controls:** Inspect sessions, tuner slots, and EPG health; trigger library/EPG refreshes; manage users, devices, and revocable app passwords.
- **Compatibility fallbacks:**
  - App passwords accepted only at `POST /Users/AuthenticateByName` (returns native access token, no browser cookie). Format: 4×4 unambiguous chars, exact case/hyphen match, digest-only storage.
  - Display app password label, created/last-used timestamps, and active status. Revoking an app password immediately terminates all its sessions and Live TV leases. Report app, device, user, sign-in method, last activity, and current title in `/account/devices` and `/Sessions`.
  - Support `Authorization: MediaBrowser ... Token="..."` API keys for loopback automation.
  - Support `GET /System/Info/Public` and `GET /Users/Public`.

---

## 4. Observability, deployment, and verification

- Emit sanitized JSONL request telemetry on `stderr` (`time`, normalized `route`, `method`, `client`/`device`/`version`, `status`, `bytes`, `latency_ms`, direct-play rejection `reason`). Redact tokens, passwords, API keys, and provider URLs.
- Build static Linux `x86_64-unknown-linux-musl` binary for deployment behind reverse proxy (e.g., nginx/Caddy on Debian 12).
- Maintain offline automated test coverage for every capability:
  - VOD indexing, `.nfo`/artwork/subtitles, byte-range streaming, watch state, parental caps, `jellyfin.db` import.
  - Direct-play `NoCompatibleStream` negotiation (including HEVC on non-HEVC profile) and VOD HLS rejection.
  - Live TV mock-provider fault suite covering all 7 reliability requirements.
  - Auth E2E: Passkey (WebAuthn), mock OIDC IdP, Quick Connect full flow, app-password fallback, API key auth.
  - Web UI asset serving, API integration, and secret-redaction assertions.
