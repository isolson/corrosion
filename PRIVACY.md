# Privacy invariants and data lifecycle

## Architecture invariants

- Self-hosted only. Do not add central servers, analytics, telemetry export, advertising, or third-party tracking SDKs.
- Embedded web, Apple, and Android clients connect only to the operator-configured Corrosion server.

## Data boundaries

- **Server host:** Stores media, watch history, resume positions, account records, and sanitized request logs locally only.
- **Client devices:** Store auth credentials locally; send device metadata and playback progress to the server.
- **Optional external egress:** Browser contacts configured OIDC IdP when SSO is enabled; server contacts configured Live TV playlist, EPG, and logo URLs when `live-tv` is enabled.
- **Apple sync:** iCloud Keychain may sync sign-in sessions; iCloud KVS may sync recent server URLs and last usernames (under Apple terms).
- **Android TV backup:** Android Auto Backup may back up recent server URLs and usernames; encrypted sessions remain local and excluded from backup.

## Data removal and reset procedures

- **Clear client session:** App `Settings → Sign out`; browser sign out + clear site data.
- **Clear saved servers:** Remove server entry in app; clear OS sync/backup if required.
- **Revoke device remotely:** `Account → Connect a TV → Connected devices` (or `DELETE /account/devices/{id}`).
- **Delete non-admin account:** `Account → Users` (or `DELETE /account/users/{id}`).
- **Full server reset (destroys all accounts and watch history; preserves media, indexes, logs, backups):**
  1. Stop `corrosion` on host via SSH.
  2. Delete configured `state.json`.
  3. Restart server and re-run admin passkey setup.
  4. Delete `state.json.library`, `state.json.meta`, `thumb-cache`, `artwork`, logs, or backups separately if requested.

## Reporting

- General privacy questions: [GitHub Issues](https://github.com/isolson/corrosion/issues) (strip all personal data and credentials).
- Security/privacy vulnerabilities: [Private Vulnerability Reporting](https://github.com/isolson/corrosion/security/advisories/new).
