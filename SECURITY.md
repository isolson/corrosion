# Security policy and enforced invariants

## Vulnerability reporting

- Report vulnerabilities privately via [GitHub Private Vulnerability Reporting](https://github.com/isolson/corrosion/security/advisories/new).
- Never open a public issue or PR disclosing an unpatched vulnerability.
- Supported branches: `main` HEAD and latest `0.1.x` release.

## Server security invariants

Preserve every invariant below. Each has automated coverage under `src/tests/`.

### Sign-in
- Browser auth uses passkeys (WebAuthn) only; never expose web password login.
- On HTTPS origins, set session cookie `__Host-session` with `HttpOnly; Secure; SameSite=Lax`; expire after 30 idle days.
- Restrict configured `api_key` to loopback automation; reject it on any request carrying `X-Corrosion-Public`.
- Restrict `POST /auth/bootstrap` and `POST /auth/setup-code` to loopback (reject `X-Corrosion-Public`). Close `/auth/bootstrap` and setup codes permanently once the first admin passkey is registered.

### Parental rating caps
- Assign missing, unknown, and explicitly unrated titles the maximum score so every cap hides/denies them.
- Enforce the strictest rating across series, season, and episode.
- Return `403` on every Live TV route for capped accounts or accounts with Live TV denied.

### Media and artwork
- Open media read-only, opening every path component with `O_NOFOLLOW`; reject symlinks and `..` components.
- Enforce `image` decode limits: 64 MiB allocation max, 8192 px max per side, 4 concurrent decode permits held until result is cached (including after client disconnect).
- Enforce SSRF guards on channel logo fetches: resolve DNS per hop; allow public unicast only (reject private, loopback, link-local, CGNAT, IPv4-mapped, and non-`2000::/3` IPv6); ≤5 redirects; never downgrade HTTPS→HTTP; 2 MiB body cap; 5 s deadline; serve only bytes decoded and re-encoded via `image`.

### Anonymous artwork
- Native clients fetch `/Items/{id}/Images/*?tag=...` without auth tokens; the exact current image tag acts as the capability.
- Compare tags in constant time; return `401` on missing, stale, or invalid tags for known and unknown item IDs alike.
- Authenticated artwork requests enforce parental checks: `404` for hidden titles, `403` for Live TV logos.
