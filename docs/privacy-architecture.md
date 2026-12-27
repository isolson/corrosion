# Privacy invariants and data lifecycle

## Architecture invariants

- Self-hosted only. Do not add central servers, analytics, telemetry export, advertising, or third-party tracking SDKs.
- The web app uses its own server. Apple and Android clients use the Corrosion or Jellyfin server selected at sign-in.

## Data boundaries

- **Server host:** Stores media, watch history, resume positions, account records, and sanitized request logs locally only.
- **Client devices:** Store auth credentials locally; send device metadata and playback progress to the server.
- **Optional external egress:** Browser contacts configured OIDC IdP when SSO is enabled; server contacts configured Live TV playlist, EPG, and logo URLs when `live-tv` is enabled.
- **Apple sync:** iCloud Keychain may sync sign-in sessions; iCloud KVS may sync recent server URLs and last usernames (under Apple terms).
- **Android TV backup:** Android Auto Backup may back up recent server URLs and usernames; encrypted sessions remain local and excluded from backup.

## On your Apple devices

- Voice search on Mac uses the microphone and on-device speech recognition. The app sends no audio to any server. It sends only the search text to your server.
- On Apple TV, iPhone and iPad, the app stores up to eight recently added titles locally for the Home Screen. Apple TV uses poster URLs without sign-in tokens to load artwork from your server. Anyone viewing the Home Screen may see these titles.
- On iPhone and iPad, the app stores up to eight Up Next titles and their progress on the device for the Home Screen widget. The app caches resized artwork for Recently Added and Up Next in the shared App Group. Neither widget makes network requests.
- On iPhone, iPad and Mac, the app adds recent titles to the device's Spotlight index.
- Sign-out or a change of account clears the Top Shelf and widget data and the Spotlight entries.
- Handoff sends the open title's name, ID, server and playback position to your other Apple devices through Apple.

## Data removal and reset procedures

- **Clear client session:** App `Settings → Sign out`; browser sign out + clear site data.
- **Clear saved servers:** Sign out on Apple devices. Clear app storage on Android TV. Check OS sync and backups separately.
- **Revoke device remotely:** `Account → Connect a TV → Connected devices` (or `DELETE /account/devices/{id}`).
- **Delete non-admin account:** `Admin → Users` (or `DELETE /account/users/{id}`).
- **Full server reset (destroys all accounts and watch history; preserves media, indexes, logs, backups):**
  1. Stop `corrosion` on host via SSH.
  2. Delete configured `state.json`.
  3. Restart server and re-run admin passkey setup.
  4. Delete `state.json.library`, `state.json.meta`, `thumb-cache`, `subtitle-cache`, `artwork`, logs, or backups separately if requested.

## Reporting

- General privacy questions: [GitHub Issues](https://github.com/isolson/corrosion/issues) (strip all personal data and credentials).
- Security/privacy vulnerabilities: [Private Vulnerability Reporting](https://github.com/isolson/corrosion/security/advisories/new).
