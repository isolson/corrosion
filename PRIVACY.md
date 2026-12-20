# Corrosion Privacy Policy

Corrosion is self-hosted software. The developer runs no central servers and receives no personal data from your use of Corrosion.
Corrosion collects no analytics or telemetry. It includes no third-party advertising or tracking SDKs.

## Where your data goes

The embedded web app and the Apple and Android apps connect only to the Corrosion server you select for sign-in and playback.
Use a server you trust. Its administrator controls access to your data.

- Your server stores your media, watch history, playback positions, account records and server logs on your hardware.
- Your devices store sign-in credentials. The apps send device details and playback progress to your server.
- If you use single sign-on, your browser contacts the identity provider your administrator selects.
- If you enable Live TV, your server contacts the sources you configure for channels, guide data and logos.

## Device sync and backup

Apple devices can sync sign-in sessions through your iCloud Keychain.
The iCloud Key-Value Store can sync recent server addresses and the last username for each server.
Apple’s privacy terms apply to these services.

Android TV can back up recent server addresses and usernames through Android Auto Backup.
The app keeps the encrypted sign-in session on the device and excludes it from backups.

The developer cannot access your iCloud data or Android backups.

## How to remove data

1. To remove the active session from the app, select **Settings → Sign out**. In the web app, sign out and clear the site data.
2. To remove saved servers, use the app’s removal option if available. Sign-out alone does not clear server history. Check your device settings for synced data and backups.
3. In the web app, open **Account → Connect a TV → Connected devices**. Remove the session or app password to revoke access.
4. To delete a nonadministrator account and its watch history, ask the administrator to remove it under **Account → Users**.

**A server reset removes accounts and watch history for every user.** Only the administrator can perform this reset.
Stop the server before you delete its configured state file, usually `state.json`.
Set up the administrator account again after restart.
The reset leaves media files, library indexes, logs and backups intact. Delete these separately if necessary.

## Contact

Ask general privacy questions in [GitHub Issues](https://github.com/isolson/corrosion/issues).
Anyone can read a public issue. Omit personal data and credentials.
Use [Private Vulnerability Reporting](https://github.com/isolson/corrosion/security/advisories/new) for security or privacy vulnerabilities.
