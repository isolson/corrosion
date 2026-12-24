# Corrosion reference

This reference documents the exact configuration schemas, CLI commands, Web UI navigation labels, operator HTTP routes, and runtime limits implemented in the server.
For deployment walkthroughs, see [HOW-TO-USE.md](HOW-TO-USE.md).

## Configuration (`server.json`)

Corrosion reads a single JSON configuration file passed as its first CLI argument. It reads no environment variables for server configuration.
Both the top-level config and nested `android_apps` and `tuner` objects use `deny_unknown_fields`: **any unknown key prevents startup**, and error messages intentionally omit config values so secrets never leak to stderr.

### Top-level keys

| Key | Type | Default | Feature | Validation and behavior |
|---|---|---|---|---|
| `listen` | string | `"127.0.0.1:8096"` | Core | TCP `host:port` bind address. Examples use `127.0.0.1:8097` to avoid colliding with Jellyfin on `8096`. |
| `origin` | string | `"https://tv.example.com"` | Core | Public origin without a trailing slash. Its host is the WebAuthn relying party ID (`rpId`). HTTPS origins set `__Host-session`; HTTP origins (for local `localhost` testing only) set `session`. |
| `state` | string (path) | `"corrosion.db"` | Core | Path to the JSON state file (written mode `0600`). Sidecar files and caches are created beside it. |
| `api_key` | string | *(required)* | Core | Loopback automation key. Startup fails unless length is **at least 24 characters**. Refused on requests marked `X-Corrosion-Public`. |
| `movies` | string[] | `[]` | Core | Read-only movie library root directories. |
| `shows` | string[] | `[]` | Core | Read-only TV series library root directories. |
| `scan_interval_seconds` | integer (`u32`) | `0` | Core | Periodic library scan interval. Must be `0` (disabled) or **at least `60`**. |
| `genre_rules_file` | string \| `null` | `null` | Core | Optional path to a strict `genres.json` file (see [Genre rules schema](#genre-rules-genresjson)). Missing or invalid files prevent startup. |
| `apple_app_ids` | string[] | `[]` | Core | Enables `/.well-known/apple-app-site-association` and advertises `NativePasskeyApple: true` on `/System/Info/Public`. Format: `<10-char uppercase/digit Team ID>.<bundle.id>` (bundle segments `[A-Za-z0-9-]+`, at least one dot). |
| `android_apps` | object[] | `[]` | Core | Enables `/.well-known/assetlinks.json`, appends Android `android:apk-key-hash:` WebAuthn origins, and advertises `NativePasskeyAndroid: true`. See [Native passkeys](#native-passkeys-apple-and-android). |
| `tuner` | object | `{}` (inactive) | `live-tv` | Live TV tuner settings. In builds without `live-tv`, empty `playlists` and `guides` are accepted; non-empty sources fail startup. |
| `oidc` | object \| `null` | `null` | `oidc` | OpenID Connect settings. In builds without `oidc`, `null` or omission is accepted; any non-null object fails startup. |

### Native passkeys (Apple and Android)

Each entry in `android_apps` uses strict fields (`deny_unknown_fields`):

| Key | Type | Validation |
|---|---|---|
| `package_name` | string | Dot-separated Java package name (at least one dot; each segment starts with an ASCII letter followed by ASCII alphanumerics or `_`). |
| `sha256_cert_fingerprints` | string[] | Non-empty list of SHA-256 certificate fingerprints: either 32 colon-separated hex byte pairs (`AA:BB:...`) or 64 contiguous hex characters. |

Example snippet inside `server.json` (replace placeholders with your own Team ID, bundle ID, package name, and signing fingerprint):

```json
{
  "apple_app_ids": ["ABCDE12345.io.github.isolson.corrosion"],
  "android_apps": [
    {
      "package_name": "io.github.isolson.corrosion.tv",
      "sha256_cert_fingerprints": [
        "00:11:22:33:44:55:66:77:88:99:AA:BB:CC:DD:EE:FF:00:11:22:33:44:55:66:77:88:99:AA:BB:CC:DD:EE:FF"
      ]
    }
  ]
}
```

### Live TV (`tuner`) object

Requires the `live-tv` Cargo feature when `playlists` or `guides` is non-empty. Uses `deny_unknown_fields`.

| Key | Type | Default | Behavior |
|---|---|---|---|
| `playlists` | string[] | `[]` | Private M3U playlist URLs. |
| `guides` | string[] | `[]` | Private XMLTV guide URLs in priority order (plain or gzipped). |
| `mapping` | object (`string → string`) | `{}` | Maps each M3U `tvg-id` to an XMLTV channel ID. |
| `user_agent` | string | `"Corrosion"` | `User-Agent` header sent on upstream playlist, guide, probe, and stream requests. |
| `slots` | integer | `1` | Simultaneous upstream provider connections. Overridden at runtime (`1..=16`) by `POST /account/tuner` persisted in `state.json`. |
| `deadline_ms` | integer (`u64`) | `5000` | Connect, response-header, and first-media-byte deadline in milliseconds (must be `> 0`). |
| `idle_ms` | integer (`u64`) | `18000` | Viewer inactivity window in milliseconds before an idle lease is reaped (must be `>= 2`). |
| `allow_http_stream_redirects` | boolean | `false` | Allows media stream URLs (never playlists or guides) to follow an HTTPS-to-HTTP redirect. |

### OpenID Connect (`oidc`) object

Requires the `oidc` Cargo feature when non-null.

| Key | Type | Behavior |
|---|---|---|
| `issuer` | string | HTTPS OIDC discovery issuer URL. |
| `client_id` | string | Registered OIDC client identifier. |
| `client_secret` | string \| `null` | Optional confidential client secret (`null` for public PKCE clients). |
| `subjects` | object (`string → string`) | Maps verified OIDC `sub` claims to existing local Corrosion user IDs. |

### Genre rules (`genres.json`)

When `genre_rules_file` is configured, Corrosion parses it strictly at startup (`deny_unknown_fields` on all structs). Every top-level key is required:

| Key | Type | Validation |
|---|---|---|
| `overrides` | `Pick[]` | Highest-priority title overrides; wins over `assignments`. |
| `assignments` | `Pick[]` | Saved per-title assignments; wins over `rules`. |
| `rules` | `Rule[]` | First matching rule wins. Each rule needs non-empty `genre` and at least one non-empty entry across `all`, `any`, or `phrases`. |
| `fallback` | string | Non-empty fallback genre for unmatched items. |

Each `Pick` requires `kind` (`"Movie"` or `"Series"`), non-empty `title`, `year` (`1800..=2100`), and non-empty `genre`, with no duplicate `(kind, normalized title, year)` within `overrides` or within `assignments`.

## CLI commands and state files

Usage:

```sh
corrosion CONFIG [setup-code|import|import-metadata jellyfin.db [METADATA_DIR]]
```

| Command | Required feature | Behavior and exit behavior |
|---|---|---|
| `corrosion CONFIG` | Core | Starts the HTTP server, serves from the saved library index, and scans in the background. |
| `corrosion CONFIG setup-code` | Core | Mints a one-time `XXXXX-XXXXX` administrator setup code offline and prints it to stdout. Exits `1` if the server is already listening on `listen` or if the administrator already has a passkey. |
| `corrosion CONFIG import <jellyfin.db> [METADATA_DIR]` | `jellyfin-import` | Scans libraries, imports users, rating caps, watch state, and metadata from a WAL-checkpointed `jellyfin.db` snapshot, and prints a JSON report. Run only while Corrosion is stopped. Exits `2` if compiled without `jellyfin-import`. |
| `corrosion CONFIG import-metadata <jellyfin.db> [METADATA_DIR]` | `jellyfin-import` | Repeatable metadata and artwork import into `<state>.meta` and `<state_dir>/artwork`. Safe beside a running server. Exits `2` if compiled without `jellyfin-import`. |

Files and directories written beside `state` (for example `<dir>/state.json`):

- `<state>` (`0600`): users, passkeys, app-password digests, sessions, watch state, runtime `tuner_slots`
- `<state>.library` (`0600`): persisted media scan index
- `<state>.meta` (`0600`): imported Jellyfin metadata and BlurHashes
- `<dir>/thumb-cache/`: bounded resized artwork cache
- `<dir>/subtitle-cache/`: bounded extracted WebVTT cache
- `<dir>/artwork/` (`0700`): imported Jellyfin artwork copies

## Web UI navigation and labels

Exact labels in the embedded Web UI (`web/index.html` and `web/account.js`):

| Task | Web UI path | Primary button labels |
|---|---|---|
| First-time admin setup | `/#setup` (or **First-time setup** on sign-in while active) | **Continue with Passkey** |
| Browser sign-in | `/` | **Continue with Passkey** (and **Single Sign-On** when OIDC is enabled) |
| Invite redemption | `/#invite=<token>` | **Continue with passkey** |
| Quick Connect (TV code) | **Connect a TV** (`#/connect`) → **TV Code** | **Continue** (auto-submits on 6th digit) → **Connect this TV** / **Not my TV** |
| Create app password | **Connect a TV** (`#/connect`) → **App Password** | **Create app password** |
| View or revoke devices | **Connect a TV** (`#/connect`) → **Connected devices** | **Revoke** |
| Manage users, invites, and server | **Account** → **Open Admin** (`#/admin`) | **Invite user**, **Users** (**Save**, **Make admin** / **Remove admin**, **Remove**), **Server** (**Refresh library**, **Refresh guide**, **Check status**, **Max streams**) |

## Operator and auth HTTP routes

Beyond the Jellyfin-compatible catalog, playback, and Live TV routes listed in [OUTCOMES.md](../OUTCOMES.md) and [docs/native-clients.md](native-clients.md), Corrosion serves these operator, health, and authentication routes:

| Method and path | Auth / scope | Purpose |
|---|---|---|
| `GET /health` | Unauthenticated | Returns `{"healthy":true,"scanning":bool}`. |
| `GET /System/Info/Public` | Unauthenticated | Server metadata plus `BootstrapAvailable`, `SetupCodeActive`, `NativePasskeyApple`, `NativePasskeyAndroid`. |
| `GET /.well-known/apple-app-site-association` | Unauthenticated | Served when `apple_app_ids` is non-empty; otherwise `404`. |
| `GET /.well-known/assetlinks.json` | Unauthenticated | Served when `android_apps` is non-empty; otherwise `404`. |
| `POST /auth/setup-code` | Loopback `api_key` only | Mints a one-time setup code while running; closed permanently once admin has a passkey. |
| `POST /auth/bootstrap` | Loopback `api_key` only | Loopback administrator session bootstrap; closed permanently once admin has a passkey. |
| `POST /auth/setup/{start,finish}` | Unauthenticated (with active code) | Completes first-time administrator passkey registration. |
| `POST /auth/passkey/{register,login,finish}` | Register: signed-in; Login/Finish: unauthenticated | WebAuthn passkey ceremonies (`native: true` returns a bearer token without setting a cookie). |
| `POST /auth/invite/{inspect,start,finish}` | Unauthenticated (token in POST body) | Redeems a single-use passkey invite. |
| `GET /auth/oidc`, `GET /auth/oidc/callback` | Unauthenticated (`oidc` enabled) | Starts and completes OIDC PKCE sign-in. |
| `GET /account`, `GET /account/devices`, `DELETE /account/devices/{id}`, `POST /account/logout` | Signed-in user | Account snapshot, device list (`?all=1` for admin hub), device/password revocation, sign-out. |
| `GET /account/quickconnect/{code}`, `POST /account/passwords` | Signed-in user | Quick Connect device preview and per-user app password creation (`user_id` override is admin-only). |
| `GET /account/users`, `POST /account/users`, `DELETE /account/users/{id}`, `POST /account/users/{id}/admin` | Administrator | Searchable user listing (`?q=&limit=&offset=`), user creation/removal, admin role grant/revoke. |
| `GET /account/invites`, `POST /account/invites`, `DELETE /account/invites/{id}` | Administrator | List, create, and revoke single-use passkey invites. |
| `POST /account/tuner` | Administrator (`live-tv`) | Updates runtime `slots` (`{"slots": 1..=16}`) persisted in `state.json`. |
| `POST /Library/Refresh`, `POST /Library/Media/Updated`, `POST /Items/{id}/Refresh`, `POST /LiveTv/Refresh`, `GET /LiveTv/Status`, `GET /Sessions` | Administrator | On-demand library/guide refresh, tuner status, and active session inspection. |

Compatibility notes:

- **`POST /auth/password` does not exist** (returns `404`). Native clients sign in with app passwords through `POST /Users/AuthenticateByName`.
- **`GET /auth/providers` does not exist.** The server toggles the **Single Sign-On** button in `web/index.html` via server-side `{{oidc}}` template substitution.

## Verified runtime limits and formats

| Area | Implemented limit or format |
|---|---|
| Setup code | `XXXXX-XXXXX` (`ABCDEFGHJKLMNPQRSTUVWXYZ23456789`), 24-hour lifetime, 5 attempts, digest-only storage. |
| Passkey invites | Single-use, expires after **24 hours** or server restart, maximum **128** active invites. |
| Quick Connect code | 6 digits, 5-minute lifetime, max 256 pending codes globally, 10 previews/min and 10 failed approvals/min per user. |
| App passwords | Three groups of three lowercase characters (`xxx-xxx-xxx`) from `abcdefghjkmnpqrstuvwxyz23456789` (omits `0`, `1`, `i`, `l`, `o`), matched case-sensitively with hyphens, digest-only storage. |
| Browser sessions | Expire after **30 idle days**. Cookie is `__Host-session` on `https://` origins (`HttpOnly`, `Secure`, `SameSite=Lax`) and `session` on `http://` origins. |
| Live TV segment ring | Per channel: max segment **8 MiB**, max ring **48 MiB**, up to **32** active segments (retaining at least `3 × target_duration` per RFC 8216), plus up to **4** recently evicted segments kept briefly within the 48 MiB cap. |
| Live TV leases and intake | Max **2** leases per device token; runtime slots `1..=16`; playlist cap **128 MiB**; XMLTV cap **512 MiB** wire / **1 GiB** decoded / **1 MiB** per XML event; channel refresh every **4 hours** on success. |
| Channel logos | Public unicast IPs only, max **5** redirects (never HTTPS → HTTP), **2 MiB** body cap, **5 s** deadline, max **4** concurrent fetches, **16 MiB** / 64-entry raw cache (120 s TTL). |
| Media streaming and caches | **256 KiB** stream chunks; **256 MiB** disk `thumb-cache`; **32 MiB** / 2,048-entry RAM artwork cache; **4** concurrent image decodes (`8192×8192` px, 64 MiB allocation cap); **64 MiB** disk `subtitle-cache` (max **2** concurrent extraction passes). |
