# Corrosion Web UI specification (Apple TV fidelity + Connect hub)

Target: `web/` matches Apple TV app (tvOS 26 / macOS / iOS 26 Liquid Glass) in layout, typography, material, button physics, and motion, plus the **Connect a TV** hub (§ 4.9–4.12).
Acceptance gates: `tests/ui-eval` core ≥ 90/100 (every category ≥ 80%), Connect hub ≥ 16/20 (§ 11 G), `tests/browser.cjs` green, required `cargo` checks green.

Status (2026-12-19): v1 UI merged in [#2](https://github.com/isolson/corrosion/pull/2). Harness v2 scores merged UI **96.5/100** (§ 13); pre-#2 baseline **72/100** (§ 12). Run `node tests/ui-eval/run.cjs --headed` and read `target/ui-eval/scorecard.md` for current gaps.

## 1. Scope and constraints

- Presentation only; map all screens to existing endpoints (§ 9). Zero `src/` changes for visual work.
- `web/` embeds at compile time (`include_dir`, served at `/<path>` with guessed MIME). Rebuild binary after any `web/` edit.
- CSP: `default-src 'self'; worker-src 'self' blob:; media-src 'self' blob:`. No inline `<style>`/`<script>`, no `data:` images, no CDN fonts. Use system font stack; retain `hls.js`.
- Vanilla HTML/CSS/ES modules; no bundler, no framework; keep `app.css` concise.
- Preserve DOM IDs and copy strings expected by `tests/browser.cjs`, or update `tests/browser.cjs` in the same PR (§ 8).
- Never render secrets in DOM except the one-time generated app password.

## 2. Reference grammar

Derived from Apple HIG (tvOS safe zone 60 pt top/bottom, 80 pt sides; gutter 40 pt; row spacing ≥ 100 pt; 5 focus states; Liquid Glass). Numeric motion curves are calibrated design specs.

| Element | Target behavior |
|---|---|
| Canvas | `#050506` page, `#0a0a0c` surfaces; no panel chrome |
| Top navigation | Floating frosted pill centered, selected tab filled white; brand mark left; account/sign-out glyph pill right |
| Hero | Full-bleed 16:9 artwork, bottom-left lockup, multi-stop scrim, white Play pill + glass secondary pill, pager dots, 8 s auto-advance crossfade, prev/next |
| Up Next | 16:9 cards, thin white progress bar flush bottom inside art, title + context line (`/UserItems/Resume` + `/Shows/NextUp`) |
| Shelves | 2:3 posters, 12–16 px radius at 1080p, uniform gaps, shelf title above (Movies, Shows, Genres, Latest) |
| Detail | Backdrop hero with logo/title, metadata line, Play/Resume cluster, overview, season segmented control, 16:9 episode rows |
| Live TV | Channel rows: logo/badge, number + name, now + next, program time bar, play affordance; channel pill in player chrome |
| Player | Full-screen cinema overlay; custom chrome over `<video>`, auto-hides after 3 s idle |
| Buttons | Hover/focus: scale up, lift, soft shadow, specular rim; press: compress; release: damped spring (§ 5) |
| Sign-in / Quick Connect | Centered sheet, large code field, single primary action (§ 4.6–4.8) |
| Connect a TV | Single-task pairing flow: code preview, confirm, done state (§ 4.9–4.12) |
| Loading / empty / error | Final-layout skeletons, one-line empty states, inline retry on error (§ 4.13) |

## 3. Tokens

Define on `:root`.

### 3.1 Color and material

| Token | Value | Use |
|---|---|---|
| `--canvas` | `#050506` | `html`, `body` (full viewport, uniform tone) |
| `--surface` | `#0f1013` | artless cards, inputs |
| `--text` | `#f5f5f7` | primary text |
| `--text-2` | `rgba(245,245,247,.68)` | metadata, overview |
| `--text-3` | `rgba(245,245,247,.45)` | captions |
| `--glass` | `rgba(255,255,255,.10)` | nav pill, secondary buttons, player chrome |
| `--glass-strong` | `rgba(255,255,255,.16)` | hovered glass |
| `--glass-blur` | `blur(28px) saturate(180%)` | `backdrop-filter` on all glass surfaces |
| `--rim` | `inset 0 0 0 1px rgba(255,255,255,.14)` | resting glass rim |
| `--rim-focus` | `inset 0 0 0 1.5px rgba(255,255,255,.55), 0 0 0 4px rgba(255,255,255,.12)` | hover/focus specular rim + halo |
| `--shadow-rest` | `0 8px 20px rgba(0,0,0,.35)` | resting cards |
| `--shadow-lift` | `0 24px 48px rgba(0,0,0,.55), 0 8px 16px rgba(0,0,0,.35)` | lifted cards |
| `--accent` | `#e8803a` | progress bars, Live TV focus halo tint, brand mark only; never text |
| `--verdigris` | `#2fbf9a` | brand mark glow and Connected check circle only |

Primary Play pill: `#ffffff` fill, `#0a0a0c` text. Secondary actions: glass.

### 3.2 Typography

Stack: `-apple-system, BlinkMacSystemFont, "SF Pro Display", "SF Pro Text", "Helvetica Neue", system-ui, sans-serif`.
Weights: 700–800 display, 600 labels, 400 body. Tracking: `-0.03em` (≥ 48 px), `-0.02em` (24–47 px).

| Role | tvOS ref | 1920 | 1440 | 1024 | 390 |
|---|---|---|---|---|---|
| Hero title | Title 1 76/96 | 72 / 1.02 | 56 / 1.04 | 44 / 1.06 | 32 / 1.08 |
| Detail title | Title 1 | 64 | 48 | 40 | 30 |
| Shelf title | Headline 38/46 | 28 / 600 | 24 | 22 | 20 |
| Hero metadata | Caption 1 25/32 | 18 / 600, uppercase `.06em` | 16 | 15 | 13 |
| Overview | Body 29/36 | 20 / 1.4, max 60ch, 3-line clamp | 18 | 16 | 15 |
| Card caption | Caption 1 | 17 / 600 | 15 | 14 | 13 |
| Button label | Callout 31/38 | 20 / 600 | 18 | 17 | 17 |
| Nav tab | Headline | 19 / 600 | 17 | 16 | 15 |
| Quick Connect code | Title 2 57/66 | 48 mono, `.18em` tracking | 44 | 40 | 36 |

### 3.3 Spacing, radii, safe zone

| Token | 1920 | 1440 | 1024 | 390 |
|---|---|---|---|---|
| Safe inset (sides) | 80 px (4.17 vw) | 64 px | 48 px | 20 px |
| Rail gap | 24 px | 20 px | 16 px | 12 px |
| Section gap | 56 px | 48 px | 40 px | 32 px |
| Poster width | 256 px | 208 px | 168 px | 132 px |
| Up Next card width | 456 px | 368 px | 304 px | 288 px |
| Card radius | 14 px | 12 px | 12 px | 10 px |
| Button height | 56 px | 50 px | 48 px | 48 px (≥ 44 px) |
| Nav pill height | 52 px | 48 px | 46 px | 44 px |

Align hero lockup, shelf titles, and first rail card on the same left edge (± 2 px).

## 4. Screens

### 4.1 Shell

- No `<header>` band. Fixed centered `[data-ui=nav]` at `top: 24px` (16 px mobile) containing `[data-ui=tab]` (`data-tab`: `Movie`, `Series`, `Live`, `Account`). Shared white pill indicator animates between tabs (220 ms spring).
- `[data-ui=brand]`: 28 px Icon 1 + "Corrosion" (600) top-left inside safe inset; fades to opacity 0 while player is open.
- `[data-ui=sign-out]` (`id=logout`): top-right glass circle with person glyph.
- `[data-ui=toast]` (`id=message`, `role=status`): bottom-center glass pill, 16 px slide + fade (220 ms), 4 s auto-hide (errors persist until dismissed).
- Honor `prefers-reduced-motion: reduce` globally (§ 6.6).

### 4.2 Home (Movies, Shows)

Order: Hero → Up Next (omit if empty) → Shelves.

- **Hero `[data-ui=hero]`:** 100 vw; height 72 vh (min 560 px) at 1920, 66 vh at 1440, 60 vh at 1024, 56 vh at 390.
  - `[data-ui=hero-backdrop]`: two stacked `<img>` (`object-fit: cover`, `/Items/{id}/Images/Backdrop?maxWidth=1920&format=webp`) crossfading (§ 6.3); preload next slide; eager-load + `fetchpriority="high"` on slide 1.
  - `[data-ui=hero-scrim]`: bottom `linear-gradient(to top, var(--canvas) 0%, rgba(5,5,6,.92) 18%, rgba(5,5,6,.55) 42%, rgba(5,5,6,.12) 68%, transparent 100%)` + side `linear-gradient(to right, rgba(5,5,6,.72) 0%, rgba(5,5,6,.35) 38%, transparent 70%)`. Bottom row matches canvas; upper-right 40% stays vivid.
  - Lockup (bottom-left at safe inset, max 46 vw): `ImageTags.Logo` (max-height 120 px) else `[data-ui=hero-title]` (`id=feature`); `[data-ui=hero-meta]` (`ProductionYear · OfficialRating · RunTimeTicks · Genres`); `[data-ui=hero-overview]` (`id=overview`); `[data-ui=hero-play]` (`id=watch`, white pill + filled SVG play glyph + "Play"/"Resume"); `[data-ui=hero-secondary]` (glass pill "More Info" → detail); `[data-ui=hero-dots]`; `[data-ui=hero-prev]`/`[data-ui=hero-next]` (`id=prev`/`next`, glass circles right edge, visible on hover/focus and always on touch).
  - On touchscreens, swipe left for the next slide or right for the previous one. Wrap at both ends and leave vertical scrolling to the page.
  - Auto-advance every 8 s; pause on hover/focus inside hero and while player is open.
- **Up Next `[data-ui=up-next]` (`id=continue`, section `id=resume`):** `/UserItems/Resume` then `/Shows/NextUp`, deduped by `Id`. Eager-load first 3 tiles.
  - `[data-ui=card]` with 16:9 `[data-ui=card-art]` (`Backdrop` → `Thumb` → `Primary`), `--shadow-rest`, 4 px `[data-ui=card-progress]` flush bottom (`rgba(255,255,255,.25)` track, white `[data-ui=card-progress-fill]` = `PlaybackPositionTicks / RunTimeTicks`), caption (title 600 + `SeriesName · S1 E2` or `Resume · X min left`). Click plays immediately from resume position.
- **Shelves `[data-ui=shelf]` (primary `id=grid`, title `id=title`):**
  - Movies: "Movies" (A–Z), "Recently Added" (`/Items/Latest?IncludeItemTypes=Movie&Limit=20`), genres with ≥ 3 titles. Shows: "Shows", "Recently Added", genres.
  - 2:3 poster (`Primary?maxWidth=480&format=webp`, first-letter surface fallback), title + optional year.
  - Rails: `overflow-x: auto`, `scroll-snap-type: x mandatory`, `scroll-padding-inline` and inline padding = safe inset, hidden scrollbar. Click opens detail.

### 4.3 Detail `[data-ui=detail]`

- Backdrop `[data-ui=detail-backdrop]` ≥ 56 vh with hero scrims; `[data-ui=back]` glass circle top-left (`Escape` + browser Back via `history.pushState`, URL `#/item/{id}`).
- Lockup: logo or `[data-ui=detail-title]`, `[data-ui=detail-meta]`, full overview (max 70ch).
- Action cluster: Play / Resume `[data-ui=detail-play]` white pill; for a movie or episode in progress, Start Over `[data-ui=detail-start-over]` plays from 0; "Mark as Watched" and "Favorite" (`POST/DELETE /Users/{uid}/PlayedItems/{id}`, `/Users/{uid}/FavoriteItems/{id}`); "Add to Up Next" not needed. As on Apple TV, Start Over, Watched and Favorite are round glass glyphs (`.act`, label in `aria-label`) that open into labeled pills on hover or focus, and from the keyboard only the focused button is white: Play gives up its fill while another action has focus.
- Movie: direct play; external subtitles (`MediaStreams[].IsExternal`) as `<track>`.
- Series: season segmented control `[data-ui=season-select]` (glass pill group; `/Shows/{id}/Seasons`; focusing a season selects it, as on Apple TV), episode rows `[data-ui=episode]` (`/Shows/{id}/Episodes?SeasonId=`): 16:9 thumb (`Primary` of the episode, else series `Thumb`) with a progress bar when started, "E3 · Undertow", runtime, 2-line overview, played check glyph. Selecting a row plays it.
- Similar shelf (`/Items/{id}/Similar`) below.

### 4.4 Live TV

- `[data-ui=guide]`: `[data-ui=channel]` rows sorted by `Number`. Grid ≥ 1024: `[logo 64px] [number + name] [now + next, 1fr] [time + play]`; 390: `[logo 44px] [name/now, 1fr] [play]`.
  - `[data-ui=channel-logo]`: `/Items/{channelId}/Images/Primary?maxHeight=64` if `ImageTags.Primary`, else glass number badge (mono 600). Show number beside name at ≥ 1024.
  - `[data-ui=channel-program]` from `/LiveTv/Programs?IsAiring=true` + 4 px `[data-ui=program-progress]` (refreshed every 60 s). `[data-ui=channel-next]` (`--text-3`): "Next · 8:30 PM · Title" from next program (`StartDate == current EndDate`, fetched once per guide load); fallback "No guide data".
  - Play glyph (`aria-hidden`) right edge; whole row is button with § 5 physics.
  - On `/LiveTv/Programs` failure: retain existing rows, show inline error (§ 4.13) with Retry.
- Click tunes immediately (`POST /Items/{channelId}/PlaybackInfo` with browser `DeviceProfile`), opens player with channel pill.
- On HTTP 502/504 or fatal `hls.js` error: toast "Channel unavailable right now." and close lease.

### 4.5 Player `[data-ui=player]` (`id=player`, `<video>`, close `id=stop`)

- Full-viewport overlay (`position: fixed; inset: 0; background: #000`); hide nav/brand (`opacity: 0`, `inert`).
- Custom chrome `[data-ui=player-chrome]`: top gradient with back/close `[data-ui=player-close]` and title + context; bottom gradient with play/pause, −10 s / +10 s, scrubber (buffer + progress, white thumb), time remaining, mute, subtitles menu when tracks exist, fullscreen. Glass buttons. Keyboard: Space, ←/→ 10 s, F, M, Escape (close). Live, as on Apple TV: the first ↑/↓ (or Page Up/Down) reveals the surf picker `[data-ui=surf-picker]` (the picked channel `[data-ui=surf-channel][aria-current]` between its neighbours, programme and a lit arrow for the direction); later presses step it, and it tunes 1.2 s after the last one or at once on Enter. Escape or 3 s without a step closes it untouched. ←/→ open the Guide drawer, G toggles it, L recalls the last channel. Touch swipes and the HUD's channel buttons zap at once.
- Auto-hide chrome + cursor after 3 s idle while playing (320 ms fade); reveal on pointer/key/touch (160 ms).
- Live mode: hide scrubber; show "LIVE" pill + channel pill.
- Errors: `NoCompatibleStream` or a format error → centered glass card `[data-ui=player-error]` "Can't play this title" / "This browser cannot direct-play this format. It may need HEVC or DTS support. Try the Apple TV app." with a Close button. The player must not hang with a spinner. A VOD `<video>` network error, a stream URL that answers `502`/`503`/`504` or nothing, or 8 s of stall with no new data reopens the stream at the same position after 1, 3 and 8 s. Pause holds the reopen until Play; close cancels it; 60 s of steady playback restores the tries. When they run out: "Playback stopped" / "The stream stopped loading. Check the connection and try again." with a focused **Retry** `[data-ui=player-retry]` and Close. Any other `<video>` error while the server still sends the file shows the format card at once before the first frame; after it, the stream reopens at most once per 10 s and a repeat shows the card.
- Report `/Sessions/Playing`, `/Progress` (15 s), `/Stopped`, `pagehide` beacon; resume from `UserData.PlaybackPositionTicks`.
- Episode autoplay `[data-ui=up-next-card]`: when an episode ends with autoplay on, show an "Up next in 5" card (`[data-ui=up-next-title]`) naming the next episode in series order (season, then episode number) with **Play now** (`[data-ui=up-next-play]`) and **Cancel** (`[data-ui=up-next-stop]`, closes the player); the next episode starts from the beginning. With autoplay off, the player stays on the ended episode. When "Ask if I'm still watching" is on and 3 episodes have ended or 90 minutes have passed without viewer interaction (starting a title themselves, pausing, resuming, seeking, pressing a key or clicking), the card instead asks "Are you still watching?" with **Continue watching** (plays it and resets the count and clock) and **Stop** (closes the player), and never times out.

### 4.6 Sign-in `[data-ui=sign-in]` (`id=login`)

- Centered sheet (max 420 px): 64 px Icon 1, "Corrosion" (600), "Sign in to your home cinema".
- `[data-ui=sign-in-name]` (`id=name`, `autocomplete="username webauthn"`, 48 px glass).
- Primary `[data-ui=passkey]` (`id=signin`): "Continue with Passkey", white pill, ≥ 80% sheet width, passkey glyph.
- Secondary `[data-ui=sso]`: "Single Sign-On" glass pill (`<a href="/auth/oidc">`); show when `GET /auth/providers` lists `oidc` (visible until endpoint exists).
- **Passkey-only web auth:** Omit password form (`appPassword`/`passwordLogin`). Any `input[type=password]` except bootstrap key fails G1.
- Glass disclosure "Administrator setup" (`details`/`summary`, ids `bootstrap`, `setup`; `[data-ui=bootstrap-toggle]`, `[data-ui=bootstrap-key]`, `[data-ui=bootstrap-submit]`).
- Footer (`--text-3`): "No passkey on this device? Ask a family member for an invite link."
- iPhone: respect `viewport-fit=cover` + `env(safe-area-inset-*)`; 17 px inputs to prevent zoom.

### 4.7 Quick Connect `[data-ui=quick-connect]` (`form#pair`, `input#code`)

- v1: Account first card "Approve a TV" with `[data-ui=quick-connect-code]` (`inputmode="numeric"`, `pattern="[0-9]{6}"`, `maxlength="6"`, `autocomplete="one-time-code"`, 48 px digits, `.18em` tracking, 64 px tall) + `[data-ui=quick-connect-submit]` "Approve TV" (≥ 44 px). Toasts: "TV approved." / "That code has expired."
- v2: Card enters `#/connect` (§ 4.9); keep `form#pair` and `input#code` as visually hidden mirror of the 6 keypad cells (§ 4.10) for `tests/browser.cjs` + E6/F3 compatibility.

### 4.8 Account `[data-ui=account]` (`id=account`)

- Header: initial avatar, username (`id=username`), `[data-ui=add-passkey]` (`id=register`) "Add passkey".
- Glass cards (16 px radius, 20 px padding): Quick Connect (§ 4.7); Playback (`[data-ui=playback-settings]`: per-browser `localStorage` switches **Play next episode automatically** `[data-ui=pref-autoplay]`, default on, and **Ask if I'm still watching** `[data-ui=pref-still-watching]`, default off and disabled while autoplay is off); Devices & app passwords (ids `password`, `owner`, `label`, `generated`, `devices`, `.row` + "Remove"); Admin portal (`#/admin`, admin-only `id=operator`): Users (ids `user`, `newname`, `cap`, `users`), Server (ids `scan`, `refresh`, `check`, `status`, `sessions`). `[data-ui=server-status]` renders slot meter, guide health dots, session rows.

### 4.9 Connect a TV `[data-ui=connect]` (`#/connect`)

Single-task flow; one pane visible at a time; no multi-column card grids.

- Route `#/connect` (history entry; Back returns to where it was opened from). Entry point `[data-ui=connect-entry]`: a round glass glyph, a TV with a plus inside (`aria-label="Connect a TV"`), in the top bar between Search and Account at every width; on Account it is also the first card's primary action. Both open `#/connect`. An app's sign-in sheet opens `#/connect?code=<6 digits>&return=corrosion` (or `#connect?…`). The code fills the keypad without focus and loads the preview, but approval still takes the explicit tap. The address bar keeps only `#/connect`. A signed-out visitor keeps the fragment through passkey sign-in. After a successful approval, `return=corrosion` shows `[data-ui=qc-return]` and navigates to the fixed `corrosion://connected`.
- Top bar: `[data-ui=connect-back]` (`‹`, `aria-label="Back"`) + `[data-ui=connect-title]` "Connect a TV" (no subtitle). **At < 1024, hide `[data-ui=nav]`, nav `connect-entry`, and `[data-ui=sign-out]` while `#/connect` is active** (G2). At ≥ 1024, keep nav and center a single 520 px column.
- Segmented control `[data-ui=connect-mode]` (`role=tablist`, 44 px, 12 px below top bar): two `[data-ui=connect-mode-option]` tabs (`data-mode="code|password"`): **"TV Code"** (default on every open) and **"App Password"**. Thumb `--surface-2` + specular rim slides 220 ms; 15 px/600 labels; ArrowLeft/Right switch; 180 ms pane crossfade, zero layout shift.
- Panes: `[data-ui=quick-connect]` (§ 4.10) and `[data-ui=app-connect]` (§ 4.11). Primary button of each pane's initial state must sit above the fold at 390×844 (`scrollY == 0`).
- Bottom list `[data-ui=connect-rows]` (grouped glass list, 16 px radius, 52 px single-line rows, 17 px/500 + `›`):
  1. `[data-ui=invite-open]` "Invite someone with a Passkey" (admins only → § 4.12 sheet).
  2. `[data-ui=devices-open]` "Connected devices" + `[data-ui=devices-count]` badge; toggles `[data-ui=devices]` inline below (`aria-expanded`, 220 ms).
- **Forbidden strings in `[data-ui=connect]`:** "Open Corrosion on the TV", and "three details below" (or any premature reference) before details exist (G3, G6).
- Keyboard/D-pad: vertical `data-group="v"` for segments/pane/rows; horizontal `data-group="h"` for tabs/keypad/presets.

### 4.10 TV Code pane (Quick Connect)

In-place states inside `[data-ui=quick-connect]` (`form#pair`): **enter → preview → connected**.

1. **Enter** (`quick-connect-submit` bottom ≤ 844 at 390×844 scroll 0; G3):
   - `[data-ui=qc-help]` (1 line, 15 px `--text-2`): "In **Jellyfin** or **Moonfin** on the TV, choose Quick Connect and enter the code here."
   - `[data-ui=connect-host]`: centered 36 px glass chip "Server · `<location.host>`" + copy glyph (copies `location.origin`, displays "Copied" 1.5 s).
   - `[data-ui=qc-keypad]`: 6 `[data-ui=qc-digit]` inputs (`inputmode="numeric"`, `pattern="[0-9]"`, `maxlength="1"`, `autocomplete="one-time-code"`, 48 px digits, ≥ 44×64 px, 8 px gap). Auto-advance on digit, Backspace clears/moves back, 6-digit paste fills all, ArrowLeft/Right navigate, 6th digit auto-submits; mirror to hidden `input#code`.
   - `[data-ui=quick-connect-submit]` white pill "Continue" (≥ 48 px, full width, disabled until 6 digits). On invalid/expired: 8 px shake (off in reduced motion), error rim, `#qcHint` (`aria-live=polite`) "That code has expired. Ask the TV for a new one.", focus cell 1.
2. **Preview `[data-ui=qc-device]`:** Replaces keypad in place. Shows device glyph + `DeviceName` (600) + `Client · Version` (`--text-2`) from `GET /account/quickconnect/{code}`. Admins get `[data-ui=qc-profile]` segmented `[data-ui=qc-profile-option]` chips (signed-in user preselected); non-admins see own name. Primary `[data-ui=qc-confirm]` "Connect this TV"; secondary "Not my TV" resets to Enter.
3. **Connected `[data-ui=qc-done]`:** 220 ms crossfade, fits 390×844 without scroll. Verdigris-tinted glass check circle, title "Connected", body "You can put your phone away. The TV is signing in as `<name>`.", single glass pill "Connect another TV". TV exchange lands on chosen profile.

### 4.11 App Password pane and Connected devices

In-place states in `[data-ui=app-connect]`: **name → details**.

1. **Name** (`app-password-create` bottom ≤ 844 at 390×844 scroll 0; G6):
   - 1-line helper (15 px `--text-2`): "For Channels, Neptune, TellyFlip, Peloton, Infuse and other apps that ask for a server, username and password."
   - `[data-ui=app-label]` (`id=label`, 52 px glass, placeholder "Device or app name", `maxlength=60`, `required`, empty on open).
   - `[data-ui=device-preset]`: **one row, ≤ 4 unique chips** ("Channels", "Neptune", "TellyFlip", "Peloton"; 32 px tall, 13 px, no icon). Tap fills and focuses input only; no second row, no "Other", no duplicates (G6).
   - Admins only: "Signs in as" with `<select id="owner">` (44 px glass).
   - `[data-ui=app-password-create]` (`form#password`) white pill "Create app password" (≥ 48 px, full width). Zero copy rows or "three details" copy in this state.
2. **Details** (180 ms crossfade):
   - 1-line instruction: "In your app, add a Jellyfin server using these three details."
   - 3 `[data-ui=copy-field]` rows: **Server URL** (`location.origin`), **Username**, **App Password** (`id=generated`, 28 px mono, three lowercase groups with hyphens, unmasked). Each has `[data-ui=copy-value]` + ≥ 44 px `[data-ui=copy]` ("Copy" → "Copied" 1.5 s; `navigator.clipboard.writeText` + selection fallback).
   - `[data-ui=connect-status]`: polls `GET /account` every 3 s; amber pulse "Waiting for device…" → green dot "Connected · `<label>`" when `LastActive` becomes non-null; after 60 s "Still waiting? Check the Server URL on the TV."
   - Single "Done" glass pill returns to Name and clears password from DOM (also auto-clear on Connected or after 5 min).
3. **Connected devices `[data-ui=devices]` (`id=devices`):** Collapsible under `[data-ui=devices-open]`. One `[data-ui=device-card]` per device (never raw UUID): line 1 `Label` or `Client · DeviceName` (600); line 2 avatar + username + " · Last active X" or " · Playing now · Title"; one-tap `[data-ui=revoke]` "Revoke" (no modal, toast "Revoked. `<name>` will ask to sign in again."). Sort: playing now, then most recent. Empty: "Nothing is connected yet." Badge `[data-ui=devices-count]` == card count.

### 4.12 Passkey invites

- Trigger `[data-ui=invite-open]` (admins only) opens bottom sheet `[data-ui=invite]` (`role=dialog`, 24 px radius, 220 ms slide up, Escape/scrim close) with admin profile chips.
- Sheet body: "Invite `<name>`", local inline `<svg>`/`<canvas>` QR `[data-ui=invite-qr]` (200–240 px on white 12 px-padded tile, QR v4–6 EC M, zero external requests), middle-ellipsized `[data-ui=invite-link]` (`https://host/#invite=<token>`), `[data-ui=invite-copy]` "Copy link", `[data-ui=invite-share]` "Share…" (if `navigator.share`), footer "Single use · expires in 24 hours", "Cancel invite" button.
- Redemption `/#invite=<token>` `[data-ui=invite-redeem]`: replaces sign-in sheet with "You're invited" + profile name/avatar + white pill `[data-ui=passkey]` "Continue with Face ID" (`POST /auth/invites/{token}/passkey` → finish). Expired/used: "This invite has expired or was already used." + "Back to sign in". No password fallback.

### 4.13 Loading, empty, and error states

- **Skeletons `[data-ui=skeleton]`:** Reserve final geometry before data arrives (Home: hero `--hero-h` + 3-tile 16:9 rail + 6-tile 2:3 shelf; Detail: backdrop + 3-line lockup; Live TV: 6 rows; Account: cards). `--surface` + 1.6 s gradient shimmer (off in reduced motion). Replace immediately on data (0 ms minimum delay; keeps CLS ≤ 0.02).
- **Empty `[data-ui=empty]`:** 1 line (`--text-2`) + optional glass pill. Copy: Home "No titles yet. Add a library on the server." (admin) / "No titles yet." (user); hide Up Next; Search "Nothing matches."; Live TV "No channels. Check the tuner on the server." (admin) / "No channels available."; Detail "No episodes in this season."; Devices "Nothing is connected yet."
- **Error `[data-ui=error-state]`:** Inline glass row (never modal) with exclamation glyph, 1 sentence, "Retry" pill. Copy: "Couldn't load your library.", "Couldn't refresh the guide." (retains stale rows). Account refresh buttons show `aria-busy` spinner then toast "Library refreshed." / "Guide refreshed." or inline retry. Offline: persistent self-clearing toast "You're offline."
- **Player stall:** Spinner only after 400 ms `waiting`; stall > 15 s shows error card (§ 4.5) with Retry + Close.

### 4.14 Review fixes (post-#2)

| Fix | Requirement |
|---|---|
| Stationary hover caption | Transform `[data-ui=card-art]` (and its shadow/rim pseudo-element) only; keep `[data-ui=card-caption]` static (Δ ≤ 1.5 px, scale ≤ 1.01) on hover and press (C1). |
| Error dialog focus | Focus `[data-ui=player-error] button`, set `aria-labelledby`, trap `Tab`, restore focus to opener on close (F5). |
| Deep-link Back | Direct open of `/#/item/{id}` runs `history.replaceState(home)` then `pushState({item})` so Back/`Escape` returns to Home (D1). |
| `popstate` while playing | Close player first (`stop()`), then apply navigation. On touch devices, push `#/play/{id}` when opening player (D4). |
| `aria-pressed="false"` | Emit `"true"`/`"false"` strings on all toggles (Watched, Favorite, seasons); `h()` must not drop `false` (B7). |
| Settled nav indicator | Re-measure `[data-ui=nav-indicator]` after view-transition `finished` (left ± 1.5 px, width ± 2 px; E2). |
| Eager hero captures | `loading="eager"` on slide 1 (`fetchpriority="high"`) and first 3 Up Next tiles. |

## 5. Button feel and interaction physics

Animate `transform` and `opacity` only (shadows via pseudo-element opacity; never animate `width`, `top`, or `box-shadow` blur).

| State | Cards (poster, Up Next, episode, channel) | Pills and tabs |
|---|---|---|
| Rest | `scale(1)`, `--shadow-rest`, `--rim` | `scale(1)` |
| Hover / focus-visible | `scale(1.06)` (TV `1.08`), `translateY(-4px)`, `--shadow-lift`, `--rim-focus`, art brightness `1.06` | `scale(1.04)`, `--glass-strong`, `--rim-focus` |
| Enter curve | 220 ms `cubic-bezier(.2,.8,.2,1)` | 180 ms same |
| Pointerdown / `:active` | `scale(0.95)` | `scale(0.94)` |
| Attack | 80 ms `cubic-bezier(.3,0,.6,1)` (≥ 90% in ≤ 100 ms) | 70 ms |
| Release (hovered) | 420 ms damped spring, 1–2% overshoot, no single-frame snap (> 40% remaining travel) | same |
| Release curve | `cubic-bezier(.22,1.35,.36,1)` or WAAPI `0.95 → 1.075 (40%) → 1.052 (65%) → 1.06` | `0.94 → 1.055 → 1.035 → 1.04` |
| Leave | 260 ms `cubic-bezier(.2,.8,.2,1)` | 200 ms |
| Keyboard focus | Hover style + 2 px `rgba(255,255,255,.55)` ring offset 3 px (`outline: none` only with `:focus-visible`) | same |
| Parallax (optional pointer) | `perspective(1200px) rotateX(±6°) rotateY(±6°)`, `preserve-3d`, art translates −2% | none |
| Touch press | Same compress/spring; clear hover after `touchend` | same |

- Transform `[data-ui=card-art]` only; keep caption stationary (§ 4.14).
- All cards/rows are `<button>` (or `role=button tabindex=0`); rails support `←`/`→` intra-rail, `↑`/`↓` inter-rail, `Enter`/`Space` activate, `Escape` back/close; `scroll-margin-inline` = safe inset.
- Maintain pressed state if pointer drags off while held; darken Play pill label to `rgba(10,10,12,.7)` while held.

## 6. Transitions and motion

| ID | Requirement |
|---|---|
| 6.1 Home → Detail | `document.startViewTransition`, shared `view-transition-name` on selected poster, 320 ms `cubic-bezier(.2,.8,.2,1)`, home fade 180 ms, CLS ≤ 0.02; reverse 260 ms. |
| 6.2 Tab switch | 220 ms crossfade + 8 px vertical slide; 220 ms spring nav indicator; scroll reset with reserved hero skeleton; CLS ≤ 0.02. |
| 6.3 Hero slide | 600 ms `ease-in-out` stacked backdrop crossfade; lockup 160 ms out → swap → 220 ms in (+12 px rise); animated dot widths; preloaded, zero shift. |
| 6.4 Player open/close | Open: 220 ms fade + scale `0.96 → 1`, chrome slide-in, nav/brand fade-out. Close: 200 ms reverse, return focus to opener. |
| 6.5 Toast | 220 ms slide + fade. |
| 6.6 Reduced motion | `@media (prefers-reduced-motion: reduce)`: disable transform animations, view transitions, crossfades (≤ 1 frame), hero auto-advance, shimmer, parallax; retain hover/focus rim/shadow and focus order. |

Budgets: ≥ 3 intermediate frames at 60 fps, within duration envelopes, CLS ≤ 0.02, never block input past transition duration.

## 7. Responsive breakpoints

| Viewport | Rules |
|---|---|
| 1920×1080 | 7 posters/rail, 52 px nav pill, prominent focus ring, hide cursor after 3 s idle. |
| 1440×900 | 6 posters/rail, hover physics, 66 vh hero. |
| 1024×768 | 5 posters/rail, touch press physics, 46 px nav pill. |
| 890×626 (iPhone Duo unfolded), 601–890 | Top nav pill 54 px with 44 px tabs; Search and Connect a TV are round glyph buttons beside Account; at ≤ 820 px the wordmark hides and the pill sits beside the logo, and at ≤ 720 px the tabs drop their glyphs. Play and a round More Info glyph (ⓘ) share one row. Hero dots keep an 8 px look inside 44 px tap areas. |
| 466×678 (iPhone Duo folded), 320×568 (compact) | Same as iPhone. At ≤ 360 px the tabs are 44 px glyphs with their names kept for screen readers. Every control at ≤ 890 px is at least 44 px. The hero grows past 56 vh when its lockup needs the room, so the title never slides under the nav. At ≤ 360 px the Connect a TV segment labels drop their glyphs to stay on one line and the film dock packs its zones so full screen stays in view. Hub rows and device cards wrap their text instead of clipping. |
| 390×844 (iPhone) | Nav pill fits (≤ 358 px) with 44 px targets; hero at least 56 vh with the lockup at the bottom, a top scrim and text shadow so the title reads over bright art, and one row of a wide Play pill and a round More Info glyph; posters 132 px; Up Next cards 288 px; sign-in and Quick Connect sheets full width; `viewport-fit=cover`, `theme-color #050506`; no horizontal overflow on any screen. |

## 8. Selector and compatibility contract

Mirror table in `tests/ui-eval/lib/selectors.cjs`. Harness resolves `[data-ui]` first, then baseline fallback.

| `[data-ui]` hooks | Scope | Baseline ID / attr |
|---|---|---|
| `brand`, `nav`, `tab` | Shell nav | `data-tab="Movie\|Series\|Live\|Account"` |
| `hero`, `hero-backdrop`, `hero-scrim`, `hero-title`, `hero-meta`, `hero-overview`, `hero-play`, `hero-secondary`, `hero-prev`, `hero-next`, `hero-dots` | Hero | `hero`, `backdrop`, `feature`, `overview`, `watch`, `prev`, `next` |
| `up-next`, `card`, `card-art`, `card-progress`, `card-progress-fill` | Up Next | `resume`, `continue` |
| `shelf`, `shelf-title`, `card`, `card-art` | Primary shelf | `grid`, `title` |
| `detail`, `detail-backdrop`, `detail-title`, `detail-meta`, `detail-play`, `season-select`, `episode`, `back` | Detail | — |
| `guide`, `channel`, `channel-program`, `program-progress` | Live TV | — |
| `player`, `player-chrome`, `player-close`, `video`, `up-next-card`, `up-next-title`, `up-next-play`, `up-next-stop` | Player (§ 4.5) | `player`, `stop`, `<video>`, `upNextTitle` |
| `toast` | Toast | `message` |
| `sign-in`, `sign-in-name`, `passkey`, `sso`, `bootstrap-toggle`, `bootstrap-key`, `bootstrap-submit` | Sign-in | `login`, `name`, `signin`, `a[href="/auth/oidc"]`, `bootstrap`, `setup`, summary `"Administrator setup"` |
| `quick-connect`, `quick-connect-code`, `quick-connect-submit` | Quick Connect | `pair`, `code` |
| `account`, `add-passkey`, `sign-out`, `server-status`, `check-status`, `playback-settings`, `pref-autoplay`, `pref-still-watching` | Account (§ 4.8) | `account`, `register`, `logout`, `status`, `check`, `prefAutoplay`, `prefStillWatching` |
| `nav-indicator`, `card-caption`, `player-error`, `channel-logo`, `channel-next` | v2 additions | `.nav-ind`, `.caption`, `.player-error` |
| `connect-entry`, `connect`, `connect-back`, `connect-title`, `connect-mode`, `connect-mode-option` (×2, `data-mode="code\|password"`), `connect-rows`, `devices-open`, `devices-count` | Connect hub (§ 4.9) | — |
| `qc-help`, `connect-host`, `qc-keypad`, `qc-digit` (×6), `quick-connect-submit`, `qc-device`, `qc-profile`, `qc-profile-option`, `qc-confirm`, `qc-done` | TV Code pane (§ 4.10) | `pair`, `code` (hidden mirror) |
| `app-connect`, `app-label`, `device-preset` (≤ 4, 1 row), `app-password-create`, `copy-field`, `copy-value`, `copy`, `connect-status`, `devices`, `device-card`, `revoke` | App Password + Devices (§ 4.11) | `password`, `owner`, `label`, `generated`, `devices` |
| `invite-open`, `invite`, `invite-qr`, `invite-link`, `invite-copy`, `invite-share`, `invite-redeem` | Invites (§ 4.12) | — |
| `skeleton`, `empty`, `error-state` | States (§ 4.13) | — |

- Required strings for `tests/browser.cjs`: `"Passkey saved."`, `"TV approved."`, `"Library refreshed."`, `"Guides healthy"`, `"1 viewers"`, `"cannot direct-play"`, `"News · Today"` (both strings on one channel row).
- Required strings for Connect hub (G): `"Connect a TV"`, `"TV Code"`, `"App Password"`, `"Jellyfin"` or `"Moonfin"`, `location.host`, `"Connected"`, `"put your phone away"`, `"Jellyfin server"`, `"Waiting for device"`, `"#invite="`, `"24 hours"`, `"expired"`, plus preview displaying `Jellyfin Roku` and `Roku Express 4K`.
- Forbidden strings in `[data-ui=connect]`: `"Open Corrosion on the TV"`, `"three details below"` prior to Create.

## 9. Backend mapping

| Feature | Endpoints |
|---|---|
| Session | `GET /Users/Me` (401 → sign-in) |
| Passkey | `POST /auth/passkey/login {Username}` → `navigator.credentials.get` → `POST /auth/passkey/finish {flow, credential}`; register via `POST /auth/passkey/register` |
| OIDC | `GET /auth/oidc` → `/auth/oidc/callback` |
| Bootstrap / sign-out | `POST /auth/bootstrap` (`X-Emby-Token`); `POST /account/logout` |
| Catalog | `GET /Items?Recursive=true&IncludeItemTypes=Movie\|Series&SortBy=SortName`; `/Items/Latest?IncludeItemTypes=…&Limit=20`; `/Genres`; `/Items?GenreIds=…` |
| Up Next | `GET /UserItems/Resume`; `GET /Shows/NextUp` |
| Detail | `GET /Items/{id}`; `/Shows/{id}/Seasons`; `/Shows/{id}/Episodes?SeasonId=`; `/Items/{id}/Similar` |
| Artwork | `GET /Items/{id}/Images/{Primary\|Backdrop\|Logo\|Thumb}?maxWidth=&format=webp` |
| User flags | `POST\|DELETE /Users/{uid}/PlayedItems/{id}`, `/Users/{uid}/FavoriteItems/{id}` |
| Playback | `POST /Items/{id}/PlaybackInfo` with `{"DeviceProfile":{"DirectPlayProfiles":[{"Type":"Video","Container":"<containers>","VideoCodec":"<codecs>","AudioCodec":"<codecs>"}]}}` built from `video.canPlayType` (containers `mp4,m4v,webm,mkv`; video `h264,vp9,av1` plus `hevc` only when `canPlayType('video/mp4; codecs="hvc1"')` is non-empty; `dvh1` and `dvhe` only when Dolby Vision profile 5 is supported; audio `aac,mp3,opus,vorbis,flac,ac3,eac3` only when supported). Response `MediaSources[0].DirectStreamUrl`, or `ErrorCode:"NoCompatibleStream"` → error card. |
| Progress | `POST /Sessions/Playing`, `/Sessions/Playing/Progress` (15 s), `/Sessions/Playing/Stopped` `{ItemId, PositionTicks}` |
| Live TV | `GET /LiveTv/Channels`; `/LiveTv/Programs?IsAiring=true`; `POST /Items/{channelId}/PlaybackInfo`; `POST /LiveStreams/Close?LiveStreamId=`; `GET /LiveTv/Status` |
| Quick Connect | `GET /account/quickconnect/{code}` (preview); `POST /QuickConnect/Authorize?Code=` (optional `{"user_id"}` admin) |
| Auth providers | *provisional* `GET /auth/providers` → `{passkey: true, oidc: bool}` |
| Invites | `POST /account/invites`; `GET /account/invites`; `DELETE /account/invites/{id}`; redemption via `/#invite=<token>` |
| Account | `GET /account`; `GET /account/users?q=&limit=&offset=`; `POST /account/users`; `DELETE /account/users/{id}`; `POST /account/passwords`; `GET /account/devices`; `DELETE /account/devices/{id}`; `GET /Sessions`; `POST /Library/Refresh`; `POST /LiveTv/Refresh`; `POST /account/tuner` |

## 10. Brand assets (Corrosion Icon 1)

App icons and favicons in `web/` are rendered from the layered app-icon art (torch-cut rusted steel play mark riveted to a dark brushed-steel back plate), not `assets/icons/corrosion-icon-1.svg`. `web/mark.svg` stays the vector in-app nav and sign-in mark. Outputs in `web/`:

| File | Spec |
|---|---|
| `web/icon.svg` | 512×512 SVG embedding a JPEG render for `<link rel="icon" type="image/svg+xml">` and manifest |
| `web/mark.svg` | Vector in-app brand mark (nav, sign-in) |
| `web/favicon-32.png` / `favicon.png` | 32×32 (served at `/favicon.ico`) and 48×48 PNG raster |
| `web/apple-touch-icon.png` | 180×180 opaque PNG, full-bleed steel plate, mark ~62% of height |
| `web/icon-192.png`, `web/icon-512.png` | Manifest icons, `purpose: "any maskable"`, mark within the 80% safe circle |
| `web/manifest.webmanifest` | `name`/`short_name`: `"Corrosion"`, `start_url`: `"/"`, `display`: `"standalone"`, `background_color`/`theme_color`: `"#050506"` |
| `web/index.html` | `<link>` for icon, apple-touch-icon, manifest; `<meta>` for `theme-color #050506`, `apple-mobile-web-app-capable yes`, `viewport-fit=cover` |

Sizes: 28 px nav mark, 64 px sign-in mark, 20 px player chrome mark. Restrict copper (`--accent`) to brand mark + progress bars; restrict verdigris to brand mark + Connected check.

## 11. Evaluation rubric (100 core + 20 Connect hub)

Executable copy: `tests/ui-eval/lib/rubric.cjs`. Run `node tests/ui-eval/run.cjs --headed`; inspect `target/ui-eval/scorecard.md` and `target/ui-eval/*.png`. Every capture must read `settled` (`NOT settled` = animation bug).

| Category | Pts | Checks |
|---|---|---|
| A. Visual Fidelity | 20 | A1 canvas lum ≤ 0.012 (2); A2 frosted pill nav blur ≥ 12 px, alpha .2–.7, floating, no header band (4); A3 ≥ 3-stop bottom+side scrim, behind-title lum ≤ 0.10, bottom blends canvas, **v2** upper-right retains ≥ 75% source lum (p90 ≥ 0.25) & mid ≥ 40% (4); A4 white pill Play + glyph (3); A5 translucent secondary buttons (3); A6 card radius 8–20 px + 2–6 px flush bottom Up Next bar (2); A7 Icon 1 delivery (2) |
| B. Layout & Typography | 15 | B1 hero ≥ 70% (1080p) / ≥ 62% (1440) / **v2** ≥ 56% (1024), full-bleed (2); B2 Up Next 16:9 ± 2% (1.5); B3 posters 2:3 ± 2% (1.5); B4 rail rhythm σ ≤ 1 px, gap 12–40 px (1); B5 title ≥ 56 px TV / 40 px desktop+tablet, ≥ 700, tracking ≤ −0.01em, system font, meta line, shelf 20–34 px (3); B6 lockup inset 4–8 vw, alignment ± 6 px (1); B7 detail + **v2** `aria-pressed="true"/"false"` (3); B8 Live TV guide (2). Lowest of 1920/1440/1024 counts for B1–B6 |
| C. Button Feel | 20 | C1 **v2** art-tile hover scale 1.04–1.12, caption Δ ≤ 1.5 px & scale ≤ 1.01, lift shadow, 120–400 ms (4); C2 specular rim (2); C3 keyboard focus elevate + custom ring + Tab-reachable (3); C4 press scale 0.90–0.97, attack ≤ 120 ms on Play & cards (5); C5 **v2** damped spring: 0.3–3% overshoot over ≥ 2 moving frames, ≥ 2 frames back, still tail (last 3 frames ≤ 0.15%), ≥ 4 frames, non-linear, no snap (plain ease-out ≤ 40%) (5); C6 parallax tilt (1) |
| D. Transitions & Motion | 15 | D1 Home ↔ Detail ≥ 4 frames, 200–600 ms, CLS ≤ 0.02, animated return, **v2** fresh `#/item/{id}` Back → Home (4); D2 tab switch ≥ 3 frames, 150–500 ms, CLS ≤ 0.02 (3); D3 hero crossfade ≥ 4 frames, 300–900 ms, no shift (3); D4 player overlay, animated open/close, chrome auto-hide ≤ 4 s, **v2** `popstate` closes player (3); D5 reduced motion honored (2) |
| E. Responsive & Mobile | 15 | E1 zero horizontal overflow at 1920/1440/**v2** 1024/390 on all screens (3); E2 mobile nav fits, 44 px targets, **v2** settled indicator on Account tab (2); E3 mobile hero ≥ 45%, title ≥ 28 px (2); E4 mobile posters 100–170 px, rails scroll (2); E5 sign-in passkey ≥ 80% width, 44 px controls, `webauthn` autocomplete (3); E6 Quick Connect numeric, 6 digits, ≥ 24 px, 44 px submit (2); E7 `viewport-fit=cover` + `theme-color` (1) |
| F. Functional Parity | 15 | F1 OIDC (3); F2 passkey register+login (3); F3 Quick Connect approve+exchange (2); F4 VOD direct play (2); F5 unsupported codec error card, **v2** Close focused, `NoCompatibleStream` (2); F6 Live TV plays/advances/now-playing (2); F7 server status (1) |
| G. Connect hub (separate) | 20 | G1 passkey-only sign-in, no password input, SSO if configured, `/#invite=` redeem (3); G2 entry above fold on mobile Home & Account, `#/connect` focused top bar at 390 (nav/sign-out hidden), 2-tab segment (TV Code default) (2); G3 6 numeric `qc-digit` cells ≥ 44 px / ≥ 32 px digits, auto-advance/Backspace/paste, helper names Jellyfin/Moonfin (never "Open Corrosion"), `connect-host`, Continue above fold (3); G4 preview `Roku Express 4K · Jellyfin Roku`, admin profile picker ≥ 2, exchange lands on picked profile (3); G5 Connected state fits 390×844, keypad hidden, 1 action (2); G6 App Password pane: 3–4 unique presets in 1 row, `app-label`, Create above fold, zero copy rows/"three details" before Create, then 3 copy rows (≥ 44 px) + "Jellyfin server" + `Waiting for device → Connected` ≤ 10 s (3); G7 inline QR ≥ 160 px (30–70% dark), `#invite=`, Copy/Share, 24 hours, zero external requests (2); G8 Connected devices count == cards, app+user+status+Revoke, no UUIDs (2) |

Pass criteria: core ≥ 90 (no core category < 80%), Connect hub ≥ 16/20 once backend endpoints exist (G1 always 3/3), `tests/browser.cjs` green, cargo checks green.

## 12. Historical baseline (7687553, pre-#2)

`--headed` (48 fps): **72/100** (A 12/20, B 10.22/15, C 14.25/20, D 9/15, E 12.5/15, F 14/15). Primary deficits: missing secondary hero button, inline native player, no detail screen, instant hero swap, missing icons/manifest, missing specular rim/focus ring, 1.035 hover scale, missing Up Next/program progress bars, narrow passkey button, no `DeviceProfile` negotiation.

## 13. Harness v2 baseline on merged v1 UI (1fbae88)

`--headed` (53 fps, all captures settled): **core 96.5/100** (A 20/20, B 14.75/15, C 19/20, D 13.25/15, E 15/15, F 14.5/15), **Connect hub 1/20** (G1 1/3, G2–G8 pending).
D2 tab switch is latency-sensitive (267–515 ms vs 150–500 ms envelope); fetch data or reserve skeleton before indicator transition.

Remaining prioritized gaps at `1fbae88`:
1. `C1 −1`: transform `[data-ui=card-art]` only so caption stays static (§ 4.14).
2. `D4 −0.5`: close player on `popstate` (§ 4.14).
3. `F5 −0.5`: focus Close button when codec error card opens (§ 4.14).
4. `B7 −0.25`: emit `aria-pressed="false"` on false toggles (§ 4.14).
5. `D1 −0.25`: seed Home history entry on direct `#/item/{id}` load (§ 4.14).
6. `G1 −2`: remove web app-password input; add `/#invite=` redemption (§ 4.6, § 4.12).
7. `G2–G8 (18 pending)`: implement Connect hub (§ 4.9–4.12).
8. Unscored polish: Live TV logo badge/next program/play glyph (§ 4.4), skeleton/empty/error states (§ 4.13), deduplicate device row labels (G8).
