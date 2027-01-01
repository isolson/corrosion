# Register users and operate Corrosion

After Corrosion is built, configured, and reachable over HTTPS ([setup guide](HOW-TO-USE.md)), use this guide for first-time passkey setup, user invites, TV pairing, repeatable metadata imports, service limits, and device verification.

Set `BIN` to the Corrosion executable and `CFG` to the private configuration file. The examples use the setup guide’s loopback port 8097.

## Register the first administrator and test playback

- `/auth/bootstrap` and `POST /auth/setup-code` work on loopback only. Both close permanently after the administrator registers a passkey.
- An HTTPS origin sets the `__Host-session` cookie. Browser sessions end after 30 idle days.

1. If you use nginx, get approval and run `nginx -t` before reload. Check `GET /health` through your HTTPS origin.
2. Register the first administrator passkey with a one-time setup code (`XXXXX-XXXXX`, stored only as a digest). Before the first start, mint it offline on the server:

   ```sh
   "$BIN" "$CFG" setup-code
   ```

   The command refuses to run while the server listens. For a running server, use the [loopback setup endpoint](HOW-TO-USE.md#auth-bootstrap-devices-and-pilot-verification). The response has `code`, `expires_in` and `url` as `/#setup`. A new code replaces the old one. Open `https://tv.example.com/#setup`, enter the code and select **Create passkey**. Hyphens, spaces and case do not matter. Success signs in as `admin`. Sign out and test **Use passkey** with account name `admin`.

   A [passkey invite](#invite-a-user-or-recover-access) sent over loopback with the API key is the alternative. The administrator `Id` is `fe33aa1c45244eff8b212fe6dbd319cb` on every installation.
3. Create or select a user in the **Admin portal** (`#/admin`). Set the rating cap and send a passkey invite as described below. The browser accepts passkeys or optional OIDC through **Single Sign-On**. After an upgrade, sign in again on devices with older sessions that lack a sign-in method or app-password link; existing app passwords still work.
4. Point one TV at the new origin, select **Quick Connect**, and enter its six digits under **Account → Connect a TV → TV Code** (or `#/connect`) within five minutes. Select **Preview TV**, verify the app and device, pick the profile (admin only), and select **Approve TV**. For clients without Quick Connect, generate an app password below.
5. Test browse, seek, subtitles, resume and disconnect. Try **Search** with a misspelled title and the **A–Z** row with the D-pad. With Live TV enabled, test channel changes and logos, then check **Admin → Server** for sessions, tuner use and guide health.

## Invite a user or recover access

1. As administrator, send `POST /account/invites` with the existing account ID in `user_id` (or use **Invite someone with a Passkey** in `#/connect` or `#/admin`). Only the creation response includes the token and relative `url`.
2. Add the public origin to `url` and send the link privately. The recipient opens it, checks the account name and selects **Create passkey**. The browser clears the link fragment and sends the token only in JSON request bodies. Success signs in that user; existing passkeys stay valid.
3. Use `GET /account/invites` to list active invites and `DELETE /account/invites/{id}` to revoke one. Each link works once, lasts 24 hours across server restarts, and is revoked only when explicitly cancelled. The server accepts up to 128 active invites.

## Connect a TV

- Preview the device, app, version and expiry with `GET /account/quickconnect/{code}`. Previews and failed approvals are rate limited per user per minute. Check the device before approval.
- Send `POST /QuickConnect/Authorize?Code={code}`. The TV uses your profile by default; only an administrator can send another user's ID in the JSON field `user_id`.
- For a client without Quick Connect, use **Admin → Users** (or `#/connect` → **App Password**). Select the user and enter the device label. Copy the three lowercase groups and hyphens exactly (`xxx-xxx-xxx`). The alphabet omits `0`, `1`, `i`, `l` and `o`. It works only for native Jellyfin sign-in.
- Check `GET /account/devices` for `device_label`, `created_at` and `last_used_at`. A password record has `App` set to true; `connected` is true while at least one session uses it, and `ever_connected` records past use. Remove a session to disconnect one client, or remove the password to revoke all its sessions and stop their Live TV streams immediately.
- Administrators can check `GET /Sessions` for active playback. Both endpoints include the app, device, username, sign-in method, last activity and current title.

## Verify each device

```sh
LOG="$HOME/.config/corrosion/requests.jsonl"
jq -Rr 'fromjson? | select(.status == 404 or .reason != null) |
  [.client,.version,.method,.route,.status,.reason] | @tsv' "$LOG" | sort | uniq -c
```

Review every unexpected `404` and rejection. Unknown labels appear as `other` or `{id}`. Reproduce gaps with synthetic inputs. Move the next device only after all expected flows pass. For rollback during a trial, point the device back to Jellyfin; watch state does not synchronize after import.

## Repeat metadata and artwork imports

The `import-metadata` command is repeatable and requires the `jellyfin-import` Cargo feature. It copies artwork and imports titles, official ratings, overviews, production years, genres, episode and season numbers and Jellyfin `BlurHash` values into `<state>.meta` (for example `state.json.meta`). It never touches `state.json`, users, devices or watch state, so it is safe beside a running server. The server applies the result on its next scan.

```sh
"$BIN" "$CFG" import-metadata /audit/jellyfin.db /audit/metadata
```

- Omit `METADATA_DIR` when `jellyfin.db` still sits in the Jellyfin `data` folder beside `metadata`.
- Only items under a configured `movies` or `shows` root import. Artwork copies into `<state_dir>/artwork` with mode `0700`. A referenced file that is missing, a symlink, larger than 25 MiB or outside the metadata folder and library roots counts in `artwork_missing`.
- A snapshot in a read-only folder opens as immutable; a writable folder is needed for the `-shm` file. A snapshot with a non-empty `-wal` file is refused.
- A database that matches nothing leaves the earlier `.meta` file in place.

## Service supervision and memory limits

Supervise `"$BIN" "$CFG"` with your service manager (for example systemd) and redirect stderr to your private `requests.jsonl` log.

Leave the systemd memory limit unset by default. Image decodes are capped and the disk thumbnail cache holds at most 256 MiB, but a large library and many Live TV viewers raise the working set. On a shared host, set `MemoryHigh=` and `MemoryMax=` scaled to the library size, then check `systemctl status` for OOM kills during a full scan.
