# App Store Connect material

Copy each block into App Store Connect. One version covers iOS and tvOS. The Mac app comes in a later release.
The operator confirms every answer before submission. Measure the limits again after each edit:

```sh
python3 -c 'import re,sys;[print(len(b)) for b in re.findall(r"```text\n(.*?)\n```",open(sys.argv[1]).read(),re.S)]' clients/apple/app-store.md
```

The command prints the character count of each `text` block in order. The last count is the review notes.

## Listing

| Field | Limit | Count |
|---|---:|---:|
| Name | 30 | 20 |
| Subtitle | 30 | 26 |
| Promotional text | 170 | 139 |
| Keywords | 100 | 93 |
| Description | 4000 | 2437 |
| What's New | 4000 | 616 |
| Review notes | 4000 | 2703 |

Name:

```text
Corrosion Television
```

The name under the app icon stays `Corrosion` (`CFBundleDisplayName` in `project.yml`).

Subtitle:

```text
Player for your own server
```

Promotional text:

```text
Watch the movies, shows and live TV on your own media server. You need a server to use this app. The app contains no media and no channels.
```

Keywords:

```text
media server,self-hosted,home server,movies,shows,live tv,tv guide,player,library,passkey,nas
```

Description:

```text
Corrosion is a player for a media server that you or someone you know runs. You need the address of a server and an account on it. The app contains no media, no channels and no playlists. It does not find content for you.

WHAT YOU NEED
• A Corrosion server. Corrosion is free, open-source server software that you install on your own hardware.
• An account on that server. The server administrator makes the account. You cannot make an account in the app.
The app also signs in to servers that use the Jellyfin API. Corrosion is an independent project with no affiliation to Jellyfin.

SIGN IN
• Enter the server address, then connect with a six-digit code that you approve on the server's web page.
• On iPhone and iPad, sign in with a passkey.
• Or use an app password from the server.
• Your session stays in the device keychain. iCloud Keychain can share it with your other devices.

BROWSE
• Movies and Shows with Up Next and Recently Added rows.
• Seasons and episodes on each show page.
• Search across movies, shows and live channels.
• Resume, Start Over, Watched and Favorite on each title.

PLAY
• The system player plays each file as the server stores it.
• Subtitles, with a preferred subtitle language in Settings.
• The next episode can start automatically.
• Picture in Picture and AirPlay on iPhone and iPad.
• Playback controls on the Lock Screen and in Control Center.
• An Up Next widget for the iPhone and iPad Home Screen.

LIVE TV
• If your server has Live TV, watch its channels and see what is on now and next.
• Apple TV shows a guide as a time grid and a channel picker on the remote.
• iPhone and iPad change channels with a swipe.

PRIVACY
• You choose your media server. Its administrator manages your account and playback history.
• No advertising, no tracking and no purchases.

A title plays only if your device supports the file's format. Ask your server administrator for help with your account or the server address.

SCREENSHOT CREDITS
Screenshots show cropped images from these open films:
Big Buck Bunny © 2008 Blender Foundation / www.bigbuckbunny.org
Sintel © Blender Foundation / www.sintel.org
Tears of Steel © Blender Foundation / mango.blender.org
These three films use CC BY 3.0 (https://creativecommons.org/licenses/by/3.0/).
Elephants Dream © 2006 Blender Foundation / Netherlands Media Art Institute / www.elephantsdream.org uses CC BY 2.5 (https://creativecommons.org/licenses/by/2.5/).
```

What's New (1.0.1):

```text
• Live TV on Apple TV switches to a sharper picture when your server offers one, without interrupting the channel.
• Live TV reconnects after a dropped stream. If it can't, Apple TV highlights Retry.
• Apple TV shows Recently Added in the top row when Corrosion is highlighted. iPhone and iPad can add a Recently Added widget.
• On narrow iPhone screens, title buttons fit on one row.
• Resume starts where you left off more reliably.
• Up Next shows one episode per show, and Back after an episode returns to its season.
• Apple TV focuses Play first on the Home screen highlight.
• A new layered Liquid Glass icon.
```

| Field | Value |
|---|---|
| Primary category | Entertainment |
| Copyright | `2026 Isaac Olson` |
| Support URL | https://github.com/isolson/corrosion/blob/main/SUPPORT.md |
| Privacy Policy URL | https://github.com/isolson/corrosion/blob/main/PRIVACY.md |

tvOS: App Store Connect needs the privacy policy as pasted text for the Apple TV app. Use [privacy-tvos.txt](privacy-tvos.txt) for the Apple TV text and the public policy URL above for the full policy.

## App Privacy

Answer (accepted with 1.0.0): **Data Not Collected**.

Before each release, recheck that neither the developer nor partners collect data from public users. The separate demo server is for App Review. The app sends data only to the server that the user chooses. The app has no analytics, advertising or tracking SDK. `Apps/Shared/PrivacyInfo.xcprivacy` declares no tracking and no collected data types.

## Other declarations (accepted with 1.0.0; recheck each release)

- Encryption: No non-exempt encryption. The app uses Apple's system networking and Keychain.
- Content rights: The app accesses third-party content on servers selected by users. It provides no public catalog. The private review library uses licensed films. Recheck the rights below before each submission.
- Digital goods and services: Free playback of media from the user's server. No purchases, subscriptions, checkout or offers in the app.
- EU trader status: The owner selected non-trader for Corrosion. Verify the filing in [App Store Connect](https://developer.apple.com/help/app-store-connect/manage-compliance-information/manage-european-union-digital-services-act-trader-requirements/) under General → App Compliance. The account-wide choice under Business → Agreements affects other apps.

## Age rating (accepted with 1.0.0; recheck each release)

Review the content accessible through the app, including the demo library, before accepting Apple's calculated rating. No Kids category.

- The app displays media from the selected server. The developer supplies a separate demo library for review.
- Unrestricted web access: **No**. The app opens only the chosen server's sign-in page, and the Privacy Policy and Support links in the system browser.
- User-generated content, messaging, gambling, contests, purchases: **No**. The app has none.
- Parental controls: the server administrator sets a rating cap for each account. The app has no control of its own.

## Review notes

Replace `<REVIEW_HOST>` in App Store Connect only. Use the private sign-in fields for credentials. Never write the password in this repository, an issue or a pull request.

```text
Corrosion is a client for a self-hosted media server. The app ships no media, no channels and no playlists. It sells nothing and has no in-app purchase.

ACCOUNTS
The app has no in-app account creation. The server administrator makes each account on the server, and deletes it there when the user asks. The app holds only a sign-in session, which Settings > Sign out removes.

REVIEW SERVER
We run a review server with a review account.
Server: <REVIEW_HOST>
Use the App Review sign-in credentials.

SIGN IN (iPhone, iPad and Apple TV)
1. Open the app. In the field "Server, like tv.example.com", enter <REVIEW_HOST>.
2. Select "Continue".
3. Select "Use an app password".
4. In "User name", enter the supplied user name.
5. In the "App password" field, enter the supplied password. Include the hyphens. All letters are lowercase.
6. Select "Sign in".

WHAT TO TEST
1. Movies: open a title, then select Play. Pause, seek, then close the player. Open the title again and select Resume.
2. On a title: Start Over, Watched and Favorite.
3. Search: enter part of a title.
4. Live TV: select a channel. On Apple TV, press up or down for the channel picker and left or right for the Guide. On iPhone and iPad, swipe up or down to change the channel and swipe left for the Guide.
5. iPhone and iPad: start Picture in Picture or AirPlay from the player.
6. Settings: check Privacy Policy and Support (addresses on Apple TV), then Sign out.

REVIEW CONTENT
The demo library uses Blender open films. Episodes are excerpts and Live TV loops the films. There are no third-party broadcast channels.
Elephants Dream (2006) © Blender Foundation / Netherlands Media Art Institute, www.elephantsdream.org (CC BY 2.5).
Big Buck Bunny (2008) © Blender Foundation, www.bigbuckbunny.org (CC BY 3.0).
Sintel © Blender Foundation, www.sintel.org (CC BY 3.0).
Tears of Steel © Blender Foundation, mango.blender.org (CC BY 3.0).
Licenses: https://creativecommons.org/licenses/by/2.5/ and https://creativecommons.org/licenses/by/3.0/

LOCAL NETWORK ACCESS
Most users run their server on the home network. The app connects to the address that the user enters, which can be a local address. The app does not scan the network. The review server is on the internet, so the local network prompt may not appear.

BACKGROUND AUDIO (iPhone and iPad)
The audio background mode keeps Picture in Picture and AirPlay playback running when the app is not in front, with playback controls on the Lock Screen and in Control Center. The Apple TV app does not use a background mode.

OTHER SERVERS
The app also signs in to a server that uses the Jellyfin API, with that server's user name and password. Corrosion has no affiliation with Jellyfin.
```

Before attesting to rights, verify end credits in full films and loops, attribution for excerpts, and artwork provenance. See [Elephants Dream](https://orange.blender.org/press/), [Big Buck Bunny](https://peach.blender.org/about/), [Sintel](https://durian.blender.org/sharing/) and [Tears of Steel](https://mango.blender.org/about/).

## Screenshots

Use only the review server's content: Blender open films and the looped channels. Show no other title, channel logo or server address.
Focus playback shots on player controls (subtitles menu, scrubber, AirPlay or the Live TV channel picker) rather than bare video frames, and keep iPhone screenshots in portrait for a uniform carousel.
Confirm the required sizes and counts in App Store Connect before capture. They change.

| # | iPhone | iPad | iPhone Duo (Outer / Inner) | Apple TV |
|---|---|---|---|---|
| 1 | Movies tab with Up Next and Recently Added | Movies with the sidebar open | Outer: Movies tab; Inner: Movies grid unfolded | Movies with the top tab bar |
| 2 | Title page: Play, Start Over, Watched, Favorite | Title page in landscape | Outer: Title page; Inner: Show page with episodes | Title page with Play in focus |
| 3 | Player with the Subtitles and AirPlay controls shown | Player with the Subtitles menu open | Inner (clamshell): video on top half, control deck below | Live TV guide time grid |
| 4 | Live TV channel cards | Live TV channel cards | Inner (clamshell): Live TV on top half, channel list below | Live player with the channel picker |
| 5 | Search results for a film title | Search results for a film title | Outer: Search results; Inner: Live TV channel cards | Search results for a film title |

iPhone Duo screenshot sets are flattened PNG/JPEG with no alpha channel:

- **Outer Display (folded):** `1398 × 2034` (portrait) or `2034 × 1398` (landscape)
- **Inner Display (unfolded):** `2007 × 2853` (portrait) or `2853 × 2007` (landscape)

Submitting iPhone Duo screenshots adds the optimized-for-iPhone-Duo badge on the product page and becomes required starting April 2027 for apps built with the iOS 27.1+ SDK.
