# Corrosion Privacy Policy

Corrosion is self-hosted software. The developer runs no central servers and receives no personal data from your use of Corrosion.
It collects no analytics or telemetry and includes no third-party advertising or tracking SDKs.

## Where your data goes

The embedded web app connects only to the Corrosion server that serves it.
The Apple and Android apps connect only to the server you choose at sign-in: a Corrosion server or a Jellyfin server.
Use a server you trust. Its administrator controls access to your data.

- Your server stores your media, watch history, playback positions, account records and server logs on your own hardware.
- Your devices store your sign-in credentials. The apps send device details and playback progress to your server.
- If you use single sign-on, your browser contacts the identity provider your administrator selected.
- If Live TV is enabled, your server contacts the sources you configured for channels, guide data and logos.

## On your Apple devices

- Voice search on Mac uses the microphone and on-device speech recognition. The app sends no audio to any server. It sends only the search text to your server.
- On iPhone and iPad, the app stores up to eight Up Next titles and their progress on the device for the Home Screen widget. The widget makes no network requests.
- On iPhone, iPad and Mac, the app adds recent titles to the device's Spotlight index.
- Sign-out or a change of account clears the widget data and the Spotlight entries.
- Handoff sends the open title's name, ID, server and playback position to your other Apple devices through Apple.

## Device sync and backup

Apple devices can sync sign-in sessions through your iCloud Keychain.
The iCloud Key-Value Store can sync recent server addresses and the last username used on each server.
Apple's privacy terms apply to both services.

Android TV can back up recent server addresses and usernames through Android Auto Backup.
The encrypted sign-in session stays on the device and is excluded from backups.

The developer cannot access your iCloud data or Android backups.

## How to remove data

1. To remove the active session from the app, choose **Settings → Sign out**. In the web app, sign out and clear the site data.
2. On Apple devices, sign-out also removes that server and its user name from the saved list. On Android TV, sign-out keeps the saved servers: clear the app's storage to remove them. Check your device settings for synced data and backups.
3. In the web app, open **Account → Connect a TV → Connected devices** and remove the session or app password to revoke its access.
4. To delete a non-administrator account and its watch history, ask the administrator to remove it under **Account → Users**.

**A server reset removes accounts and watch history for every user.** Only the administrator can perform it.
Stop the server, delete its configured state file (usually `state.json`), restart, and set up the administrator account again.
The reset leaves media files, library indexes, logs and backups in place. Delete those separately if you need to.

## Contact

Ask general privacy questions in [GitHub Issues](https://github.com/isolson/corrosion/issues).
Issues are public and anyone can read them, so leave out personal data and credentials.
Report security or privacy vulnerabilities through [Private Vulnerability Reporting](https://github.com/isolson/corrosion/security/advisories/new).
