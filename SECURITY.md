# Security policy

Report a vulnerability in private. Use [GitHub Private Vulnerability Reporting](https://github.com/isolson/corrosion/security/advisories/new).
Do not open a public issue for a security problem.

## Supported versions

The latest commit on `main` and the latest `0.1.x` release receive fixes.

## What the server enforces

Each rule below has an automated test under `src/tests/`.

### Sign-in

- Browser sign-in uses a passkey. The web UI has no password login.
- The session cookie is `__Host-session` on an HTTPS origin. It is `HttpOnly`, `Secure` and `SameSite=Lax`. A session expires after 30 idle days.
- The configured `api_key` serves loopback automation only. A request through the reverse proxy carries `X-Corrosion-Public`, and the key is refused on it.
- `POST /auth/bootstrap` and `POST /auth/setup-code` accept loopback requests only, never a request marked `X-Corrosion-Public`. The first administrator passkey closes `/auth/bootstrap` permanently.

### Parental rating caps

- A missing, unknown or unrated rating gets the maximum score. Every cap hides such titles.
- The strictest rating among a series, season and episode applies.
- A capped account, or an account with Live TV denied, gets `403` on every Live TV route.

### Media and artwork

- Media reads are read-only. The server opens every path component with `O_NOFOLLOW`. It follows no symlink and accepts no `..` component.
- Artwork decodes run under `image` limits: 64 MiB of allocation and 8192 px on each side. Four decodes run at once. A permit stays held until the result is cached, even after the client disconnects.
- Channel logo fetches resolve DNS per hop and connect only to public unicast addresses. Private, loopback, link-local, CGNAT, IPv4-mapped and other non-`2000::/3` IPv6 ranges are refused. Redirects stop after five hops and never downgrade HTTPS to HTTP. The body is capped at 2 MiB. Only bytes that `image` decodes are re-encoded and served.

### Anonymous artwork

- Native clients load `/Items/{id}/Images/*?tag=...` without a token. The current image tag is the capability.
- The tag is compared in constant time against the exact current tag. A missing, stale or wrong tag returns `401`, for known and unknown item IDs alike.
- An authenticated request keeps the parental check. A capped account gets `404` for a hidden title and `403` for a Live TV logo.
