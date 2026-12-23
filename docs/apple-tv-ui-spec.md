# Corrosion Web UI: Apple TV app fidelity spec

Bottom line: `web/` matches the Apple TV app (tvOS 26 / macOS / iOS 26 Liquid Glass era) in layout, type, material, button feel and motion, and adds a high-usability **Connect a TV** hub (§ 4.9–4.12). Score ≥ 90 / 100 on the `tests/ui-eval` core rubric with no category below 80 %, ≥ 16 / 20 on the Connect-hub rubric (§ 11 G), keep `tests/browser.cjs` green, and keep the required cargo checks green.

Status (2026-12-19): v1 UI merged in [#2](https://github.com/isolson/corrosion/pull/2). Harness v2 (text-free fixtures, settled captures, 1024×768 tablet viewport, tightened A3 / C1 / C5 / E2 / F5, gated Connect-hub checks) scores the merged UI **96.5 / 100** (§ 13). v1 baseline before #2: 72 / 100 (§ 12). Prioritized gaps: `target/ui-eval/scorecard.md` after `node tests/ui-eval/run.cjs --headed`.

## 1. Scope and constraints

- Presentation only. Every screen maps to existing endpoints (§ 9). No `src/` changes for visual work.
- `web/` is embedded at compile time (`include_dir`). Any file added to `web/` is served at `/<path>` with a guessed MIME type. Rebuild after asset changes.
- CSP is `default-src 'self'; worker-src 'self' blob:; media-src 'self' blob:`. No inline `<style>`/`<script>`, no `data:` images, no web fonts from a CDN. Use the system font stack. Keep hls.js.
- Vanilla HTML/CSS/ES modules, no build step, no framework. The whole UI stays small; `app.css` may grow to a few hundred lines of real design, not more.
- Keep the DOM ids and copy strings that `tests/browser.cjs` uses, or update that test in the same PR (§ 8).
- Secrets never reach the DOM except the generated app password, which is shown once (current behavior).

## 2. Reference grammar (what the Apple TV app does)

Sources: Apple HIG typography (tvOS text styles), layout (tvOS safe zone 60 pt top/bottom, 80 pt sides; grid gutter 40 pt; minimum row spacing 100 pt), focus and selection (five focus states; focus elevates, illuminates and animates; parallax), materials (ultraThin/thin/regular/thick; Liquid Glass on focused buttons). Numeric motion values below are design decisions calibrated against the app; they are not published by Apple.

| Element | Apple TV app behavior | Corrosion target |
|---|---|---|
| Canvas | Obsidian, near-black, no panels | `#050506` page, `#0a0a0c` surfaces |
| Top navigation | Floating frosted pill, centered, text tabs, selected tab filled white | Pill nav is the only top chrome; brand mark left inside or beside the pill; account/sign-out as a glyph pill on the right |
| Hero | Full-bleed 16:9 artwork, editorial title lockup bottom-left, multi-stop scrim, white Play pill + translucent secondary pill, pager dots | Same; auto-advance crossfade every 8 s, manual prev/next |
| Up Next | 16:9 cards, thin white progress bar flush to the bottom edge of the art, title + context line | Same, fed by `/UserItems/Resume` and `/Shows/NextUp` |
| Shelves | 2:3 posters, 12–16 px radius at 1080p, uniform gaps, title row above | Movies, Shows, Genres, Latest |
| Detail | Backdrop hero with logo or title, metadata line, Play / Resume cluster, overview, season segmented control, 16:9 episode rows | Same; series and movie variants |
| Live TV | Channel rows with number, logo/name, now-playing title and a program time bar; player overlay with channel pill | Same |
| Player | Full-screen cinema overlay, chrome fades out after 3 s idle | Custom chrome over `<video>` |
| Buttons | Focus/hover: scale up, lift with soft shadow, specular rim; press: compress; release: damped spring | § 5 values |
| Sign-in / Quick Connect | Native sheet, large centered code field, one primary action | § 4.6–4.8 |
| Connect a TV | tvOS pairing: big code on the TV, phone shows what it is approving, one confirm, clear "done" | § 4.9–4.12 |
| Loading / empty / error | Skeleton boxes in the final layout; one-line empty states; retry on failure, never a spinner forever | § 4.13 |

## 3. Tokens

Define these as CSS custom properties on `:root`.

### 3.1 Color and material

| Token | Value | Use |
|---|---|---|
| `--canvas` | `#050506` | `html`, `body` (must cover the full viewport; no second tone at the bottom) |
| `--surface` | `#0f1013` | cards without art, inputs |
| `--text` | `#f5f5f7` | primary text |
| `--text-2` | `rgba(245,245,247,.68)` | metadata, overview |
| `--text-3` | `rgba(245,245,247,.45)` | captions |
| `--glass` | `rgba(255,255,255,.10)` | nav pill, secondary buttons, player chrome |
| `--glass-strong` | `rgba(255,255,255,.16)` | hover state of glass |
| `--glass-blur` | `blur(28px) saturate(180%)` | `backdrop-filter` on every glass surface |
| `--rim` | `inset 0 0 0 1px rgba(255,255,255,.14)` | resting rim on glass |
| `--rim-focus` | `inset 0 0 0 1.5px rgba(255,255,255,.55), 0 0 0 4px rgba(255,255,255,.12)` | specular rim + halo on hover/focus |
| `--shadow-rest` | `0 8px 20px rgba(0,0,0,.35)` | cards at rest |
| `--shadow-lift` | `0 24px 48px rgba(0,0,0,.55), 0 8px 16px rgba(0,0,0,.35)` | cards on hover/focus |
| `--accent` | `#e8803a` | copper from Icon 1; progress bars, focus halo tint on Live TV, brand mark only. Never for text |
| `--verdigris` | `#2fbf9a` | teal from Icon 1; optional glow on the brand mark only |

Pure white pill (`#ffffff`, label `#0a0a0c`) for the primary Play action. Glass for every secondary action.

### 3.2 Typography

System stack: `-apple-system, BlinkMacSystemFont, "SF Pro Display", "SF Pro Text", "Helvetica Neue", system-ui, sans-serif`. Weight 700–800 for display, 600 for labels, 400 for body. Negative tracking on display sizes (`-0.03em` at ≥ 48 px, `-0.02em` at 24–47 px).

Scale per viewport (px). tvOS styles are the reference; web sizes are tuned so 1920×1080 reads like a TV at 3 m.

| Role | tvOS ref | 1920 | 1440 | 1024 | 390 |
|---|---|---|---|---|---|
| Hero title | Title 1 76/96 | 72 / 1.02 | 56 / 1.04 | 44 / 1.06 | 32 / 1.08 |
| Detail title | Title 1 | 64 | 48 | 40 | 30 |
| Shelf title | Headline 38/46 | 28 / 600 | 24 | 22 | 20 |
| Hero metadata | Caption 1 25/32 | 18 / 600, uppercase tracking .06em | 16 | 15 | 13 |
| Overview | Body 29/36 | 20 / 1.4, max 60ch, 3-line clamp | 18 | 16 | 15 |
| Card caption | Caption 1 | 17 / 600 | 15 | 14 | 13 |
| Button label | Callout 31/38 | 20 / 600 | 18 | 17 | 17 |
| Nav tab | Headline | 19 / 600 | 17 | 16 | 15 |
| Quick Connect code | Title 2 57/66 | 48 mono-spaced digits, tracking .18em | 44 | 40 | 36 |

### 3.3 Spacing, radii, safe zone

| Token | 1920 | 1440 | 1024 | 390 |
|---|---|---|---|---|
| Safe inset (sides) | 80 px (4.17 vw) | 64 px | 48 px | 20 px |
| Rail gap | 24 px | 20 px | 16 px | 12 px |
| Section gap (shelf to shelf) | 56 px | 48 px | 40 px | 32 px |
| Poster width | 256 px | 208 px | 168 px | 132 px |
| Up Next card width | 456 px | 368 px | 304 px | 288 px |
| Card radius | 14 px | 12 px | 12 px | 10 px |
| Button height | 56 px | 50 px | 48 px | 48 px (never < 44 px) |
| Nav pill height | 52 px | 48 px | 46 px | 44 px |

The hero lockup, shelf titles and the first card of every rail align on the same left edge (± 2 px).

## 4. Screens

### 4.1 Shell

- `body` is the canvas. No `<header>` band. The nav pill is `position: fixed; top: 24px` (16 px on mobile), centered, `[data-ui=nav]`, with `[data-ui=tab]` buttons for Movies, Shows, Live TV, Account (keep `data-tab` values `Movie`, `Series`, `Live`, `Account`). The selected tab is a white pill with dark text and animates between tabs (shared pill, 220 ms spring).
- Brand lockup `[data-ui=brand]`: 28 px Icon 1 mark + "Corrosion" in 600 weight, fixed top-left inside the safe inset; fades to 0 when the player is open.
- Sign-out `[data-ui=sign-out]` (keep id `logout`): glass circle button with a person glyph, top-right.
- Toast `[data-ui=toast]` (keep id `message`, `role=status`): glass pill at bottom center, slides up 16 px + fades in 220 ms, auto-hides after 4 s; errors stay until dismissed. Never a bare paragraph at the top of the page.
- Reduced motion: honor `prefers-reduced-motion: reduce` globally (§ 6.4).

### 4.2 Home (Movies, Shows)

Order: hero, Up Next (only when it has items), shelves.

Hero `[data-ui=hero]`
- Full-bleed: width 100 vw, height 72 vh at 1920 (min 560 px), 66 vh at 1440, 60 vh at 1024, 56 vh at 390. The nav floats over it.
- Backdrop `[data-ui=hero-backdrop]`: `<img>` `object-fit: cover`, `/Items/{id}/Images/Backdrop?maxWidth=1920&format=webp`; preload the next slide. Two stacked images crossfade (§ 6.3).
- Scrim `[data-ui=hero-scrim]`: two layers. Bottom: `linear-gradient(to top, var(--canvas) 0%, rgba(5,5,6,.92) 18%, rgba(5,5,6,.55) 42%, rgba(5,5,6,.12) 68%, transparent 100%)`. Side: `linear-gradient(to right, rgba(5,5,6,.72) 0%, rgba(5,5,6,.35) 38%, transparent 70%)`. The hero's bottom row equals the canvas color; the upper-right 40 % of the image stays vivid.
- Lockup, bottom-left at the safe inset, max width 46 vw: logo image when `ImageTags.Logo` exists (max height 120 px) else title `[data-ui=hero-title]` (keep id `feature`); metadata line `[data-ui=hero-meta]` "2023 · PG-13 · 1 h 58 min · Drama, Romance" built from `ProductionYear`, `OfficialRating`, `RunTimeTicks`, `Genres`; overview `[data-ui=hero-overview]` (keep id `overview`); action row: Play `[data-ui=hero-play]` (keep id `watch`) white pill with a filled play glyph (SVG) + "Play" or "Resume"; secondary glass pill `[data-ui=hero-secondary]` "More Info" opening the detail screen; pager dots `[data-ui=hero-dots]`; prev/next `[data-ui=hero-prev]`/`[data-ui=hero-next]` (keep ids `prev`, `next`) as glass circles at the right edge, visible on hover/focus and always on touch.
- Auto-advance every 8 s; pause on hover/focus inside the hero and when the player is open.

Up Next `[data-ui=up-next]` (keep id `continue`, section id `resume`)
- Items: `/UserItems/Resume` first, then `/Shows/NextUp`, de-duplicated by `Id`.
- Card `[data-ui=card]`: 16:9 art `[data-ui=card-art]` (`Backdrop`, else `Thumb`, else `Primary`), radius per token, `--shadow-rest`. Progress bar `[data-ui=card-progress]` 4 px tall, flush inside the bottom edge of the art, track `rgba(255,255,255,.25)`, fill `[data-ui=card-progress-fill]` white, width `PlaybackPositionTicks / RunTimeTicks`. Caption: title (600) and context line (`SeriesName · S1 E2` or `Resume · 42 min left`).
- Selecting a card plays immediately (resume position).

Shelves `[data-ui=shelf]` (keep id `grid` for the primary shelf, id `title` for its title)
- Movies tab: "Movies" (A–Z), "Recently Added" (`/Items/Latest?IncludeItemTypes=Movie&Limit=20`), one shelf per genre with ≥ 3 titles (`/Genres`, then `/Items?GenreIds=`). Shows tab: "Shows", "Recently Added", genres.
- Poster card: 2:3 art (`Primary?maxWidth=480&format=webp`), fallback a surface tile with the first letter; caption title; optional caption year.
- Rails: `overflow-x: auto`, `scroll-snap-type: x mandatory`, `scroll-padding-inline` = safe inset, hidden scrollbar, rail padding equal to the safe inset so edge cards align with the lockup.
- Selecting a poster opens the detail screen (movie or series).

### 4.3 Detail `[data-ui=detail]`

- Backdrop hero `[data-ui=detail-backdrop]` ≥ 56 vh with the same scrims; back button `[data-ui=back]` glass circle top-left (also `Escape` and browser back via `history.pushState`; URL `#/item/{id}`).
- Lockup: logo or title `[data-ui=detail-title]`, metadata `[data-ui=detail-meta]` (year, rating, runtime or season/episode count, genres), overview (full, max 70ch).
- Action cluster: Play / Resume `[data-ui=detail-play]` white pill; for a movie or episode in progress, Start Over `[data-ui=detail-start-over]` plays from 0; "Mark as Watched" and "Favorite" (`POST/DELETE /Users/{uid}/PlayedItems/{id}`, `/Users/{uid}/FavoriteItems/{id}`); "Add to Up Next" not needed. As on Apple TV, Start Over, Watched and Favorite are round glass glyphs (`.act`, label in `aria-label`) that open into labeled pills on hover or focus, and from the keyboard only the focused button is white: Play gives up its fill while another action has focus.
- Movie: direct play. Subtitle tracks from `MediaStreams[].IsExternal` become `<track>` elements.
- Series: season segmented control `[data-ui=season-select]` (glass pill group; `/Shows/{id}/Seasons`; focusing a season selects it, as on Apple TV), episode rows `[data-ui=episode]` (`/Shows/{id}/Episodes?SeasonId=`): 16:9 thumb (`Primary` of the episode, else series `Thumb`) with a progress bar when started, "E3 · Undertow", runtime, 2-line overview, played check glyph. Selecting a row plays it.
- Similar shelf (`/Items/{id}/Similar`) under the episodes/overview.
- Transition from Home (§ 6.1).

### 4.4 Live TV

- Guide `[data-ui=guide]`: list of channel rows `[data-ui=channel]` sorted by `Number`. Row grid at ≥ 1024: `[logo 64 px] [number + name] [now + next, 1fr] [time + play affordance]`; at 390: `[logo 44 px] [name over now-playing, 1fr] [play glyph]`.
  - Logo `[data-ui=channel-logo]`: `/Items/{channelId}/Images/Primary?maxHeight=64` when `ImageTags.Primary` exists, else a glass badge with the channel number (mono 600). The number also appears as text beside the name at ≥ 1024.
  - Now `[data-ui=channel-program]` (600) from `/LiveTv/Programs?IsAiring=true`, with the time bar `[data-ui=program-progress]` (4 px, elapsed of `StartDate..EndDate`, refreshed every 60 s) under it. Next `[data-ui=channel-next]` in `--text-3`: "Next · 8:30 PM · Late Edition" from the programme whose `StartDate` equals the current `EndDate` (request `/LiveTv/Programs?ChannelIds=&MinStartDate=&Limit=` once per guide load). "No guide data" when nothing airs.
  - Play affordance: a glass circle with the play glyph at the row's right edge (`aria-hidden`; the whole row is the button). Rows are full-width glass cards with the § 5 row physics; a 16:9 tile grid is not required.
  - Guide refresh failure (`/LiveTv/Programs` 5xx or network): keep the last rows, show the inline error state (§ 4.13) above the list with Retry; never blank the guide.
- Selecting a row tunes immediately (`POST /Items/{channelId}/PlaybackInfo` with the browser DeviceProfile) and opens the player with a channel pill (number + name + program) in the chrome.
- Failures (HTTP 502/504 or hls.js fatal) show the toast "Channel unavailable right now." and close the lease.

### 4.5 Player `[data-ui=player]` (keep id `player`, `video` element, close id `stop`)

- Full-viewport cinema overlay (`position: fixed; inset: 0; background: #000`), nav and brand hidden (opacity 0, `inert`).
- Custom chrome `[data-ui=player-chrome]`: top gradient with back/close `[data-ui=player-close]` and title + context; bottom gradient with play/pause, −10 s / +10 s, scrubber (buffer + progress, white thumb), time remaining, mute, subtitles menu when tracks exist, fullscreen. Glass buttons. Keyboard: Space, ←/→ 10 s, F, M, Escape (close). Live, as on Apple TV: the first ↑/↓ (or Page Up/Down) reveals the surf picker `[data-ui=surf-picker]` (the picked channel `[data-ui=surf-channel][aria-current]` between its neighbours, programme and a lit arrow for the direction); later presses step it, and it tunes 1.2 s after the last one or at once on Enter. Escape or 3 s without a step closes it untouched. ←/→ open the Guide drawer, G toggles it, L recalls the last channel. Touch swipes and the HUD's channel buttons zap at once.
- Auto-hide chrome after 3 s without pointer/keyboard activity while playing (opacity 0, 320 ms); any pointer move, key or touch shows it (160 ms). Cursor hidden while chrome is hidden.
- Live: no scrubber, "LIVE" pill, channel pill.
- Errors: `NoCompatibleStream` or `<video>` error → centered glass card "Can't play this title on this browser. It needs HEVC/DTS support. Try the Apple TV app." with a Close button. The player must not hang with a spinner. A `<video>` error after playback starts reopens the stream at the same position once per 10 s; only a repeat shows the card. A network error before the first frame says "The stream stopped loading."
- Progress reporting unchanged (`/Sessions/Playing`, `/Progress` every 15 s, `/Stopped`, `pagehide` beacon). Playback starts from `UserData.PlaybackPositionTicks`.
- Open/close transitions (§ 6.4).

### 4.6 Sign-in `[data-ui=sign-in]` (keep id `login`)

- Centered sheet, max width 420 px, Icon 1 mark 64 px above "Corrosion" title (600) and "Sign in to your home cinema" subtitle.
- Account name input `[data-ui=sign-in-name]` (keep id `name`, `autocomplete="username webauthn"`), 48 px tall, glass.
- Primary: "Continue with Passkey" `[data-ui=passkey]` (keep id `signin`), white pill, full width of the sheet (≥ 80 %), passkey glyph.
- Secondary: "Single Sign-On" `[data-ui=sso]` glass pill full width → `/auth/oidc` (keep an `<a href="/auth/oidc">`). Render it only when `GET /auth/providers` (provisional, § 9) lists `oidc`; until that endpoint exists, keep it visible.
- **Passkey-only web sign-in.** No local password form on the web: remove the "Use an app password" disclosure and the `appPassword` / `passwordLogin` controls. App passwords exist for TV apps only (§ 4.11); `POST /auth/password` stays for them. The harness fails G1 while any `input[type=password]` other than the bootstrap key is in the sheet.
- "Administrator setup" stays as a glass disclosure row (keep `details`/`summary` with that exact summary string and ids `bootstrap`, `setup`). Bootstrap toggle `[data-ui=bootstrap-toggle]`, key field `[data-ui=bootstrap-key]`, submit `[data-ui=bootstrap-submit]`.
- Below the sheet, in `--text-3`: "No passkey on this device? Ask a family member for an invite link." (§ 4.12).
- iPhone: everything within the safe area (`viewport-fit=cover`, `env(safe-area-inset-*)`); inputs 17 px to avoid zoom.

### 4.7 Quick Connect `[data-ui=quick-connect]` (keep form id `pair`, input id `code`)

- v1 (current): on Account, first card "Approve a TV" with a six-digit field `[data-ui=quick-connect-code]` (`inputmode="numeric"`, `pattern="[0-9]{6}"`, `maxlength="6"`, `autocomplete="one-time-code"`, 48 px digits, `.18em` tracking, glass, 64 px tall) and submit `[data-ui=quick-connect-submit]` "Approve TV" (≥ 44 px). Success toast "TV approved."; failure "That code has expired."
- v2: the card becomes the Connect entry point (§ 4.9) and the keypad flow of § 4.10 replaces the single field. Keep `form#pair` and `input#code` as a visually hidden mirror of the six cells (the browser test fills `#code` and submits) so `tests/browser.cjs` and E6/F3 keep passing. Copy strings "TV approved." and "That code has expired." stay.

### 4.8 Account `[data-ui=account]` (keep id `account`)

- Header: avatar circle with initial, user name (keep id `username`), "Add passkey" glass pill `[data-ui=add-passkey]` (keep id `register`).
- Cards (glass, 16 px radius, 20 px padding): Quick Connect (§ 4.7); Devices & app passwords (keep ids `password`, `owner`, `label`, `generated`, `devices`; rows keep class `row` with a "Remove" button); Operator (admin only, keep id `operator`): Users (ids `user`, `newname`, `cap`, `users`), Server (ids `scan`, `refresh`, `check`, `status`, `sessions`). Server status `[data-ui=server-status]` renders tuner slots as a small meter, guide health as green/red dots and sessions as rows.

### 4.9 Connect a TV `[data-ui=connect]` (`#/connect`)

Purpose: a family member with a phone connects any TV in under a minute, without reading UUIDs, typing URLs on a remote, or learning what Quick Connect is. The screen shows **one task at a time**, Apple Settings style: a focused top bar, a two-segment control, one pane, and two tidy rows at the bottom. No wall of pills, no stacked cards.

- Route `#/connect` (history entry; Back returns to where it was opened from). Entry point `[data-ui=connect-entry]`: a round glass glyph, a TV with a plus inside (`aria-label="Connect a TV"`), in the top bar between Search and Account at every width; on Account it is also the first card's primary action. Both open `#/connect`. An app's sign-in sheet opens `#/connect?code=<6 digits>&return=corrosion` (or `#connect?…`). The code fills the keypad without focus and loads the preview, but approval still takes the explicit tap. The address bar keeps only `#/connect`. A signed-out visitor keeps the fragment through passkey sign-in. After a successful approval, `return=corrosion` shows `[data-ui=qc-return]` and navigates to the fixed `corrosion://connected`.
- **Top bar**: `[data-ui=connect-back]` glass glyph button (`‹`, `aria-label="Back"`) and the title `[data-ui=connect-title]` "Connect a TV" (detail-title size). No subtitle. **At < 1024 the section nav pill `[data-ui=nav]`, the nav `connect-entry` glyph and the `sign-out` avatar glyph are hidden while `#/connect` is active**; the top bar is the only chrome. Harness: G2 (`nav` and `sign-out` not visible, `connect-back` visible). At ≥ 1024 the nav stays and the hub is a single 520 px column, centered; never a 2-column card grid.
- **Segmented control** `[data-ui=connect-mode]` (`role=tablist`, glass track, 44 px tall, full width, 12 px below the top bar): exactly two `[data-ui=connect-mode-option]` tabs (`role=tab`, `aria-selected="true"|"false"`, `data-mode="code"|"password"`): **"TV Code"** (default, selected on every open) and **"App Password"**. The selected thumb is `--surface-2` with the specular rim and slides 220 ms (`--ease-out`); labels 15 px / 600. One pane is visible at a time, switched by `hidden`; the pane change is a 180 ms crossfade with zero layout shift above the control. ArrowLeft/Right move between tabs.
- **Panes**: `[data-ui=quick-connect]` (the TV Code pane, § 4.10) and `[data-ui=app-connect]` (the App Password pane, § 4.11). Each pane's primary button is above the fold at 390×844 with the page at scroll 0, in the pane's first state. Nothing else sits between the control and the bottom rows.
- **Bottom rows** `[data-ui=connect-rows]`: one grouped glass list (16 px radius, hairline separators, 52 px rows, label 17 px / 500 left, `›` chevron `--text-3` right, press darkens the row). Rows, in order: `[data-ui=invite-open]` "Invite someone with a Passkey" (admins only; opens the sheet of § 4.12) and `[data-ui=devices-open]` "Connected devices" with a count badge `[data-ui=devices-count]` (the number of device cards; "0" shows the empty state). Tapping Connected devices toggles the `[data-ui=devices]` list in place below the row (`aria-expanded`, 220 ms height + fade; § 4.11). No row has a second line.
- **Forbidden copy** anywhere in `[data-ui=connect]`: "Open Corrosion on the TV" (TVs run Jellyfin or Moonfin, not Corrosion), and "Then enter the three details below" or any sentence that points at details before they exist (§ 4.11). Harness: G3 and G6 scan the pane text.
- Keyboard/D-pad: the segmented control, the pane and the rows are `data-group="v"`; tabs, keypad cells and preset chips are `data-group="h"`.

### 4.10 TV Code pane (Quick Connect)

States: **enter → preview → connected**, in place, no page change. The `[data-ui=quick-connect]` form (`form#pair`, § 4.7) wraps all three.

1. **Enter.** Fits above the fold at 390×844 from the top bar to the Continue button inclusive (harness: G3 measures `quick-connect-submit` bottom ≤ 844 at scroll 0).
   - Helper `[data-ui=qc-help]`, one line, `--text-2` 15 px: "In **Jellyfin** or **Moonfin** on the TV, choose Quick Connect and enter the code here." The helper names Jellyfin and Moonfin; it never names Corrosion as the TV app.
   - Server chip `[data-ui=connect-host]`: a 36 px glass chip "Server · `tv.example.com`" rendered from `location.host`, with a copy glyph; tap copies `location.origin` and the chip reads "Copied" for 1.5 s. One chip, centered, 8 px under the helper.
   - Six cells `[data-ui=qc-digit]` inside `[data-ui=qc-keypad]`: `<input inputmode="numeric" pattern="[0-9]" maxlength="1" autocomplete="one-time-code">`, 48 px digits (`--t-code`), glass, 64 px tall, ≥ 44 px wide, 8 px gap, centered. Typing fills the cell and moves focus to the next; Backspace in an empty cell moves back and clears the previous; pasting six digits into any cell fills all six; ArrowLeft/Right move between cells. The sixth digit auto-submits. Keep `input#code` as the hidden mirror (§ 4.7).
   - Primary `[data-ui=quick-connect-submit]` white pill "Continue" (≥ 48 px, full width, 700), disabled until six digits are present. Unknown or expired code: the cells shake 8 px (reduced motion: no shake), turn to the error rim, the hint `#qcHint` (`aria-live=polite`, under the keypad, empty at rest) reads "That code has expired. Ask the TV for a new one." and the first cell takes focus.
2. **Preview** `[data-ui=qc-device]`, shown before anything is authorized, replacing the keypad in place: a glass card with a device glyph, "Roku Express 4K" (device name, 600) over "Jellyfin Roku · 2.1" (client and version, `--text-2`), from `GET /account/quickconnect/{code}` (§ 9). Below it, admins see **Approve as** `[data-ui=qc-profile]`: a segmented glass control of profile chips `[data-ui=qc-profile-option]` (avatar initial + name: "house", "Junior", "guest"), the signed-in user preselected; non-admins see their own name as text. Primary `[data-ui=qc-confirm]` white pill "Connect this TV" (≥ 48 px, full width); secondary glass "Not my TV" returns to Enter and clears the cells.
3. **Connected** `[data-ui=qc-done]`: replaces the preview in place (220 ms crossfade). Large check glyph in a verdigris-tinted glass circle (the one place `--verdigris` is allowed besides the brand mark), title "Connected", body "You can put your phone away. The TV is signing in as Junior." Exactly one action: glass pill "Connect another TV" (returns to Enter). Fits within 390×844 without scrolling. The TV exchange (`POST /Users/AuthenticateWithQuickConnect`) lands on the picked profile.

### 4.11 App Password pane and Connected devices

For apps without Quick Connect (Channels, Neptune, TellyFlip, Peloton, Infuse, Kodi). Pane `[data-ui=app-connect]`, shown by the "App Password" segment. States: **name → details**, in place.

1. **Name.** One step, one input, one button; everything above the fold at 390×844 (harness: G6 measures `app-password-create` bottom ≤ 844 at scroll 0).
   - Helper, one line, `--text-2` 15 px: "For Channels, Neptune, TellyFlip, Peloton, Infuse and other apps that ask for a server, username and password."
   - Input `[data-ui=app-label]` (keep id `label`): 52 px glass text field, placeholder "Device or app name", `maxlength=60`, `required`; empty on open. The value becomes the device label shown on device cards.
   - **Quick-fill chips** `[data-ui=device-preset]`: **one row, at most four, no duplicates**: "Channels", "Neptune", "TellyFlip", "Peloton". Compact (32 px tall, 13 px label, no icon). Tapping one sets the input to the chip name and focuses the input so the user can append the room ("Channels Living Room"); it toggles nothing and opens nothing. There is no second chip row (no device or place pills), no "Other" chip, and no label appears twice. Harness: G6 fails the pane on a duplicate label, a fifth chip or a second row.
   - Admins only: a compact row "Signs in as" with the native `<select id="owner">` styled as a 44 px glass row, below the chips; non-admins never see it.
   - Primary `[data-ui=app-password-create]` white pill "Create app password" (≥ 48 px, full width, 700; keep `form#password`). No other text in this state. In particular nothing says "Then enter the three details below on the TV": the details do not exist yet.
2. **Details.** The Name state is replaced in place (180 ms crossfade) by:
   - Instruction, one line: "In your app, add a Jellyfin server using these three details."
   - Three rows `[data-ui=copy-field]`: **Server URL** (`location.origin`), **Username**, **App Password** (the one-time password, 28 px mono, digit groups separated by spaces, never behind dots; keep id `generated`). Each row has a `[data-ui=copy-value]` and a ≥ 44 px glass copy button `[data-ui=copy]` ("Copy" → "Copied" with a check for 1.5 s; `navigator.clipboard.writeText`, fallback to a selected text range).
   - Status badge `[data-ui=connect-status]` under the rows: amber pulse + "Waiting for device…" while polling `GET /account` every 3 s; flips to green dot + "Connected · Channels Living Room" when the device's `LastActive` becomes non-null; "Still waiting? Check the Server URL on the TV." after 60 s.
   - One glass pill "Done" returns to Name and clears the password from the DOM. The password also clears when the status flips to Connected or after 5 minutes.
3. **Connected devices** `[data-ui=devices]` (keep id `devices`): collapsed under the "Connected devices" row of § 4.9, expanded by `[data-ui=devices-open]`. One glass card `[data-ui=device-card]` per device, never a raw id. Line 1: app or device name (from `Label`, else `Client · DeviceName` of the session) in 600; line 2: user name (avatar initial + name) and " · Last active 2 h ago" or " · Playing now · Harbor Lights" (from `/Sessions` `NowPlayingItem`). One-tap `[data-ui=revoke]` glass pill "Revoke" (no confirm dialog; toast "Revoked. Living Room TV will ask to sign in again."). Sort: playing now, then most recent. Empty state: "Nothing is connected yet." The count badge `[data-ui=devices-count]` on the row always equals the number of cards.

### 4.12 Passkey invites

- Trigger `[data-ui=invite-open]`: the "Invite someone with a Passkey" row of § 4.9 and the Account header. Opens a bottom sheet (`[data-ui=invite]`, `role=dialog`, glass, 24 px radius, slides up 220 ms, Escape and the scrim close it). Admins pick the profile the invite is for (same chips as § 4.10); the backend gates invites to admins, so non-admins do not see the row.
- Content: title "Invite Junior", a **QR code** `[data-ui=invite-qr]` rendered locally as inline `<svg>` (or `<canvas>`) at 200–240 px on a white 12 px-padded tile (module count per QR version 4–6, error correction M); never an `<img>` from a QR service, never a request outside the server origin. Under it the link `[data-ui=invite-link]` (`https://host/#invite=<token>`, middle-ellipsized) with `[data-ui=invite-copy]` "Copy link" (white pill) and `[data-ui=invite-share]` "Share…" (`navigator.share` when available, else hidden). Footer in `--text-3`: "Single use · expires in 15 minutes". Token from `POST /account/invites`; "Cancel invite" glass pill revokes an unused token.
- Redemption `/#invite=<token>` `[data-ui=invite-redeem]`: the sign-in sheet replaced by "You're invited" with the profile name and avatar, one white pill "Continue with Face ID" (`[data-ui=passkey]` reused; registers a passkey via `POST /auth/invites/{token}/passkey` then signs in), nothing else. Expired or used: "This invite has expired or was already used." with one glass pill "Back to sign in". No password fallback.

### 4.13 Loading, empty and error states

- **Skeletons** `[data-ui=skeleton]`: before data arrives, Home reserves the hero box (`--hero-h`), one Up Next rail of three 16:9 tiles and one shelf of six 2:3 tiles, as `--surface` blocks with a slow 1.6 s shimmer (`linear-gradient` sweep; off under reduced motion). Detail reserves the backdrop box and a 3-line lockup. Live TV reserves six channel rows. Account reserves its cards. Skeletons never shift layout when content lands (D1/D2 CLS ≤ 0.02 depends on this); minimum display 0 ms (replace as soon as data is ready, no artificial delay).
- **Empty states** `[data-ui=empty]`: one line in `--text-2` plus, when there is an action, one glass pill. Copy: Home shelves "No titles yet. Add a library on the server." (admin) / "No titles yet." (user); Up Next hidden entirely; Search "Nothing matches." ; Live TV "No channels. Check the tuner on the server." (admin) / "No channels available."; Detail without episodes "No episodes in this season."; Devices "Nothing is connected yet."
- **Error states** `[data-ui=error-state]`: an inline glass row (never a modal) with an exclamation glyph, one sentence and a "Retry" glass pill, placed where the content would be. Library load failure: "Couldn't load your library." Guide failure: "Couldn't refresh the guide." (keeps stale rows, § 4.4). Library/guide refresh buttons on Account: busy state (spinner inside the pill, pill `aria-busy`), then toast "Library refreshed." / "Guide refreshed." or the error row under the button with Retry. Network loss: a persistent glass toast "You're offline." that clears itself.
- **Player**: the loading spinner shows only after 400 ms of `waiting`; a stall longer than 15 s shows the error card (§ 4.5) with Retry and Close.

### 4.14 Fixes from the #2 visual and UX review

| Item | Required behavior |
|---|---|
| Stationary hover caption | Only the art tile `[data-ui=card-art]` scales and lifts on hover/focus; the caption `[data-ui=card-caption]` under it does not move or scale (Δ ≤ 1.5 px, scale ≤ 1.01). Implement by transforming `.art` (and its shadow/rim pseudo-element) instead of the whole `.card`, with the caption laid out in normal flow below the art box. The press compression also applies to the art tile only. Harness: C1. |
| Error dialog initial focus | When the player error card opens, focus its Close button (`[data-ui=player-error] button`), set `aria-labelledby` to the card title, trap Tab inside the card and return focus to the opener on close. Harness: F5. |
| Deep-link Back | Opening `/#/item/{id}` directly must leave a Home entry under the detail entry: `history.replaceState(home)` then `pushState({item})`, so Back (button or `[data-ui=back]`) shows Home, not the previous site. Escape behaves the same. |
| `popstate` with the player open | A history pop while the player is open closes the player first (same as `stop()`), then applies the navigation. The player pushes its own history entry when opened from a touch device (`#/play/{id}`), so the hardware Back closes the player and not the detail screen. |
| `aria-pressed="false"` | Toggle buttons (Watched, Favorite, season segments) always carry the attribute as a string: `"true"` or `"false"`; the `h()` helper must not drop `false`. |
| Settled nav indicator | The selected-tab pill `[data-ui=nav-indicator]` lands on the Account tab after the switch (left ± 1.5 px, width ± 2 px) and must not be positioned from a stale `offsetLeft` captured mid view-transition; re-measure after the transition's `finished`. Harness: E2. |
| Hero captures | The hero shows a decoded backdrop and lockup before Home is considered ready; eager-load the first slide and the first three Up Next tiles (`loading="eager"`, `fetchpriority="high"` on the first slide). |

## 5. Button feel and interaction physics

All values are for pointer, keyboard and D-pad. Apply the same curve set to cards, pills, tabs, rows and player buttons. Use `transform` and `opacity` only (compositor-friendly); never animate `width`, `top` or `box-shadow` blur on the hot path; shadows change via opacity of a pseudo-element.

| State | Cards (poster, Up Next, episode, channel) | Pills and tabs |
|---|---|---|
| Rest | `scale(1)`, `--shadow-rest`, rim `--rim` on glass | `scale(1)` |
| Hover / focus-visible | `scale(1.06)` (TV 1.08), `translateY(-4px)`, `--shadow-lift`, rim `--rim-focus`, art brightness 1.06 | `scale(1.04)`, glass → `--glass-strong`, rim `--rim-focus` |
| Enter curve | 220 ms `cubic-bezier(.2,.8,.2,1)` | 180 ms same |
| Pointerdown / `:active` (held) | `scale(0.95)` | `scale(0.94)` |
| Attack | 80 ms `cubic-bezier(.3,0,.6,1)` (reaches 90 % of the way in ≤ 100 ms) | 70 ms |
| Release (pointerup, still hovered) | spring to the hover scale: 420 ms, overshoot 1–2 %, settle without a visible snap (no frame moves more than 40 % of the remaining travel) | same |
| Release curve | CSS: `transition: transform 420ms cubic-bezier(.22,1.35,.36,1)`; or WAAPI keyframes `0.95 → 1.075 (40 %) → 1.052 (65 %) → 1.06` with `ease-out` segments | `0.94 → 1.055 → 1.035 → 1.04` |
| Leave (pointer out) | 260 ms `cubic-bezier(.2,.8,.2,1)` back to rest | 200 ms |
| Keyboard focus | identical to hover plus a 2 px white ring at 55 % opacity offset 3 px; the browser default outline is removed (`outline: none` only when `:focus-visible` styling is present) | same |
| Parallax tilt (optional, pointer only) | `perspective(1200px) rotateX(±6°) rotateY(±6°)` following the pointer within the card; `transform-style: preserve-3d`; art translates 2 % opposite to the tilt | none |
| Press feedback on touch | same compression; release spring; no hover state left behind after `touchend` | same |

Implementation notes
- Transform the art tile (`[data-ui=card-art]`) and keep the caption static (§ 4.14); the harness measures the largest-moving child for scale and the caption's own box for displacement.
- Focus management: all cards and rows are `<button>` (or `role=button` + `tabindex=0`); rails are focus groups where ←/→ move within the rail and ↑/↓ move between rails; `Enter`/`Space` activate; `Escape` goes back or closes the player. Scroll the focused card into view with `scroll-margin-inline` = safe inset.
- `:active` on the body-level pointerdown also applies when the pointer leaves the element while held (keep compressed until pointerup).
- Pressed Play pill darkens its label to `rgba(10,10,12,.7)` while held.

## 6. Transitions and motion

| Transition | Spec |
|---|---|
| 6.1 Home → Detail | `document.startViewTransition`; selected poster is the shared element (`view-transition-name`) morphing into the detail backdrop/lockup; 320 ms `cubic-bezier(.2,.8,.2,1)`; home content fades 180 ms; no layout shift (CLS ≤ 0.02). Back: reverse in 260 ms. |
| 6.2 Tab switch | Content crossfade 220 ms with an 8 px vertical slide; pill indicator slides between tabs with a 220 ms spring; scroll resets to top without a shift (reserve hero height before data arrives: skeleton with the same box). CLS ≤ 0.02. |
| 6.3 Hero slide | Two stacked backdrop layers crossfade 600 ms `ease-in-out`; the lockup fades out 160 ms, swaps text, fades in 220 ms with a 12 px rise; dots animate width. No layout shift; images preloaded. |
| 6.4 Player open / close | Open: overlay fades in 220 ms while scaling from 0.96 to 1; chrome slides in; nav/brand fade out. Close: reverse 200 ms; focus returns to the element that opened it. |
| 6.5 Toast | 220 ms slide + fade. |
| 6.6 Reduced motion | `@media (prefers-reduced-motion: reduce)`: no transforms animate (instant state changes, still show hover/focus styling via rim and shadow), view transitions and crossfades become instant or ≤ 1 frame, hero auto-advance off, parallax off. Content and focus order unchanged. |

Budgets: every transition ≥ 3 intermediate frames at 60 frames/s; durations within the envelopes above; CLS ≤ 0.02 per transition; no transition blocks input for longer than its duration.

## 7. Responsive breakpoints

| Viewport | Layout |
|---|---|
| 1920×1080 (TV, D-pad) | Full spec; 7 posters visible per rail; nav pill 52 px; focus ring prominent; cursor hidden after 3 s idle. |
| 1440×900 (desktop) | 6 posters per rail; hover physics; hero 66 vh. |
| 1024×768 (tablet) | 5 posters; touch press physics; nav pill 46 px. |
| 890×626 (iPhone Duo unfolded), 601–890 | Top nav pill 54 px with 44 px tabs; Search and Connect a TV are round glyph buttons beside Account; at ≤ 820 px the wordmark hides and the pill sits beside the logo, and at ≤ 720 px the tabs drop their glyphs. Play and a round More Info glyph (ⓘ) share one row. Hero dots keep an 8 px look inside 44 px tap areas. |
| 466×678 (iPhone Duo folded), 320×568 (compact) | Same as iPhone. At ≤ 360 px the tabs are 44 px glyphs with their names kept for screen readers. Every control at ≤ 890 px is at least 44 px. The hero grows past 56 vh when its lockup needs the room, so the title never slides under the nav. At ≤ 360 px the Connect a TV segment labels drop their glyphs to stay on one line and the film dock packs its zones so full screen stays in view. Hub rows and device cards wrap their text instead of clipping. |
| 390×844 (iPhone) | Nav pill fits (≤ 358 px) with 44 px targets; hero at least 56 vh with the lockup at the bottom, a top scrim and text shadow so the title reads over bright art, and one row of a wide Play pill and a round More Info glyph; posters 132 px; Up Next cards 288 px; sign-in and Quick Connect sheets full width; `viewport-fit=cover`, `theme-color #050506`; no horizontal overflow on any screen. |

## 8. Selector and compatibility contract

The evaluation harness resolves elements through `[data-ui]` hooks first and falls back to the baseline ids. The redesign must provide every hook below. `tests/ui-eval/lib/selectors.cjs` is the executable copy of this table.

| Hook | Element | Keep baseline id / attribute |
|---|---|---|
| `brand`, `nav`, `tab` | lockup, nav pill, tab buttons | `data-tab="Movie|Series|Live|Account"` |
| `hero`, `hero-backdrop`, `hero-scrim`, `hero-title`, `hero-meta`, `hero-overview`, `hero-play`, `hero-secondary`, `hero-prev`, `hero-next`, `hero-dots` | hero parts | `hero`, `backdrop`, `feature`, `overview`, `watch`, `prev`, `next` |
| `up-next`, `card`, `card-art`, `card-progress`, `card-progress-fill` | Up Next rail and cards | `resume`, `continue` |
| `shelf`, `shelf-title`, `card`, `card-art` | primary shelf | `grid`, `title` |
| `detail`, `detail-backdrop`, `detail-title`, `detail-meta`, `detail-play`, `season-select`, `episode`, `back` | detail screen | — |
| `guide`, `channel`, `channel-program`, `program-progress` | Live TV | — |
| `player`, `player-chrome`, `player-close`, `video` | player | `player`, `stop`, `<video>` |
| `toast` | status/toast | `message` |
| `sign-in`, `sign-in-name`, `passkey`, `sso`, `bootstrap-toggle`, `bootstrap-key`, `bootstrap-submit` | sign-in | `login`, `name`, `signin`, `a[href="/auth/oidc"]`, `bootstrap`, `setup`, summary text "Administrator setup" |
| `quick-connect`, `quick-connect-code`, `quick-connect-submit` | Quick Connect | `pair`, `code` |
| `account`, `add-passkey`, `sign-out`, `server-status`, `check-status` | account | `account`, `register`, `logout`, `status`, `check` |
| `nav-indicator`, `card-caption`, `player-error`, `channel-logo`, `channel-next` | v2 additions to existing screens | fallbacks `.nav-ind`, `.caption`, `.player-error` |
| `connect-entry`, `connect`, `connect-back`, `connect-title`, `connect-mode`, `connect-mode-option` (×2, `data-mode="code|password"`), `connect-rows`, `devices-open`, `devices-count` | hub chrome, segmented control, bottom rows (§ 4.9) | — |
| `qc-help`, `connect-host`, `qc-keypad`, `qc-digit` (×6), `quick-connect-submit`, `qc-device`, `qc-profile`, `qc-profile-option`, `qc-confirm`, `qc-done` | TV Code pane (§ 4.10); keep `pair`, `code` as the hidden mirror | `pair`, `code` |
| `app-connect`, `app-label`, `device-preset` (≤ 4, one row), `app-password-create`, `copy-field`, `copy-value`, `copy`, `connect-status`, `devices`, `device-card`, `revoke` | App Password pane and Connected devices (§ 4.11) | `password`, `owner`, `label`, `generated`, `devices` |
| `invite-open`, `invite`, `invite-qr`, `invite-link`, `invite-copy`, `invite-share`, `invite-redeem` | invites (§ 4.12) | — |
| `skeleton`, `empty`, `error-state` | states (§ 4.13) | — |

Copy strings `tests/browser.cjs` waits for: "Passkey saved.", "TV approved.", "Library refreshed.", "Guides healthy", "1 viewers", "cannot direct-play" (in the codec error), "News · Today" (channel name and program on one row; keep both strings in the row text). Update `tests/browser.cjs` in the same PR if any of these change. Removing the web password form (§ 4.6) does not affect it: the test signs in through "Administrator setup".

Copy strings the Connect-hub checks wait for: "Connect a TV" (hub title), "TV Code" and "App Password" (§ 4.9 segments), "Jellyfin" or "Moonfin" and `location.host` (§ 4.10 helper and chip), "Connected" and "put your phone away" (§ 4.10 done state), "Jellyfin server" (§ 4.11 instruction), "Waiting for device" then "Connected" (§ 4.11 status), "#invite=" and "15 min" (§ 4.12 sheet), "expired" (§ 4.12 redemption error). Strings the checks reject anywhere in `[data-ui=connect]`: "Open Corrosion on the TV", "three details below" before the details exist. The harness's TV client identifies as `Client="Jellyfin Roku", Device="Roku Express 4K"`; the preview must show both strings.

## 9. Backend mapping

| UI | Endpoint |
|---|---|
| Session check | `GET /Users/Me` (401 → sign-in) |
| Passkey sign-in | `POST /auth/passkey/login {Username}` → `{flow, options}`; `navigator.credentials.get`; `POST /auth/passkey/finish {flow, credential}` |
| Passkey register | `POST /auth/passkey/register` (signed in) → finish as above |
| OIDC | `GET /auth/oidc` (redirects; `/auth/oidc/callback` sets the cookie) |
| App password / bootstrap / sign-out | `POST /auth/password {Username, Pw}`; `POST /auth/bootstrap` with `X-Emby-Token`; `POST /account/logout` |
| Movies / Shows | `GET /Items?Recursive=true&IncludeItemTypes=Movie|Series&SortBy=SortName`; `GET /Items/Latest?IncludeItemTypes=…&Limit=20`; `GET /Genres`; `GET /Items?GenreIds=…` |
| Up Next | `GET /UserItems/Resume`; `GET /Shows/NextUp` |
| Detail | `GET /Items/{id}`; `GET /Shows/{id}/Seasons`; `GET /Shows/{id}/Episodes?SeasonId=`; `GET /Items/{id}/Similar` |
| Artwork | `GET /Items/{id}/Images/{Primary|Backdrop|Logo|Thumb}?maxWidth=&format=webp` |
| Played / favorite | `POST|DELETE /Users/{uid}/PlayedItems/{id}`, `/Users/{uid}/FavoriteItems/{id}` |
| Playback | `POST /Items/{id}/PlaybackInfo` with `{"DeviceProfile":{"DirectPlayProfiles":[{"Type":"Video","Container":"<containers>","VideoCodec":"<codecs>","AudioCodec":"<codecs>"}]}}` built from `video.canPlayType` (containers `mp4,m4v,webm,mkv`; video `h264,vp9,av1` plus `hevc` only when `canPlayType('video/mp4; codecs="hvc1"')` is non-empty; `dvh1` and `dvhe` only when Dolby Vision profile 5 is supported; audio `aac,mp3,opus,vorbis,flac,ac3,eac3` only when supported). Response `MediaSources[0].DirectStreamUrl`, or `ErrorCode:"NoCompatibleStream"` → error card. |
| Progress | `POST /Sessions/Playing`, `/Sessions/Playing/Progress` (15 s), `/Sessions/Playing/Stopped` with `{ItemId, PositionTicks}` |
| Live TV | `GET /LiveTv/Channels`; `GET /LiveTv/Programs?IsAiring=true`; `POST /Items/{channelId}/PlaybackInfo` → `LiveStreamId`, `Path` (HLS) / `DirectStreamUrl`; `POST /LiveStreams/Close?LiveStreamId=`; `GET /LiveTv/Status` (admin) |
| Quick Connect | `POST /QuickConnect/Authorize?Code=`; v2 *provisional*: `GET /QuickConnect/Pending?Code=` → `{Code, Client, DeviceName, Version, DateAdded}` (admin or any user, no secret); `POST /QuickConnect/Authorize?Code=&UserId=` approves as that profile (admin only) |
| Auth providers | *provisional* `GET /auth/providers` → `{passkey: true, oidc: bool}` (unauthenticated) to decide whether the SSO button renders |
| Invites | *provisional* `POST /auth/invites {UserId}` → `{Token, ExpiresAt}` (15 min, single use; admin for any profile, user for self); `GET /auth/invites/{token}` → `{User:{Name}}` or 410; `POST /auth/invites/{token}/passkey` → passkey registration options, finished with `POST /auth/passkey/finish`, which consumes the token and signs the browser in; `DELETE /auth/invites/{token}` |
| Account | `GET /account` → `{User, Users, Devices}`; `POST /account/users`; `DELETE /account/users/{id}`; `POST /account/passwords`; `DELETE /account/devices/{id}`; `GET /Sessions`; `POST /Library/Refresh`; `POST /LiveTv/Refresh`. v2 *provisional* fields on each `Devices[]` entry: `Client`, `DeviceName`, `LastActive` (RFC 3339 or null), `Current` (this browser's session); `/Sessions[].UserName`, `NowPlayingItem` already exist |

## 10. Brand assets (Corrosion Icon 1)

Source: `assets/icons/corrosion-icon-1.svg` (1254×1254, copper-rimmed frosted-glass play triangle on obsidian) and `assets/icons/corrosion-icon-1.png`. Produce into `web/`:

| File | Spec |
|---|---|
| `web/icon.svg` | the SVG, square, used for `<link rel="icon" type="image/svg+xml">` and the brand mark |
| `web/favicon.ico` or `web/favicon.png` | 32×32 and 48×48 PNG raster (`sips -z 48 48` from the PNG) |
| `web/apple-touch-icon.png` | 180×180 PNG, opaque obsidian background (no transparency), 10 % padding |
| `web/icon-192.png`, `web/icon-512.png` | manifest icons, `purpose: "any maskable"` with 12 % safe padding |
| `web/manifest.webmanifest` | `{"name":"Corrosion","short_name":"Corrosion","start_url":"/","display":"standalone","background_color":"#050506","theme_color":"#050506","icons":[…]}` |
| `index.html` | `<link rel="icon">`, `<link rel="apple-touch-icon">`, `<link rel="manifest">`, `<meta name="theme-color" content="#050506">`, `<meta name="apple-mobile-web-app-capable" content="yes">`, `<meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover">` |

Lockup: 28 px mark + wordmark in the nav area; 64 px mark on the sign-in sheet; a 20 px mark in the player chrome title row. The copper and verdigris appear nowhere else except progress bars (copper).

## 11. Evaluation rubric (100 core points + 20 Connect-hub points)

Executable copy: `tests/ui-eval/lib/rubric.cjs`. Run `node tests/ui-eval/run.cjs --headed`; read `target/ui-eval/scorecard.md`. Harness v2 captures are settled (no mid-transition frames, no undecoded art), fixtures are text-free backdrops, and the tablet viewport 1024×768 is measured for A, B and E1. Changes from v1 are marked **v2**.

| Category | Pts | Checks |
|---|---|---|
| Visual Fidelity | 20 | A1 canvas luminance ≤ 0.012 (2); A2 frosted pill nav: blur ≥ 12 px, alpha .2–.7, pill, floating, no header band (4); A3 scrim: ≥ 3-stop bottom + side gradient, behind-title luminance ≤ 0.10, bottom blends into canvas, **v2** upper-right keeps ≥ 75 % of the source backdrop's luminance with p90 ≥ 0.25 and the mid hero keeps ≥ 40 % (measured against the fetched source image through `object-fit`, so a dark fixture cannot mask a heavy scrim) (4); A4 white pill Play with glyph (3); A5 translucent secondary buttons (3); A6 card radius 8–20 px + Up Next progress bar 2–6 px flush bottom (2); A7 Icon 1 delivery: favicon, apple-touch-icon, manifest, brand lockup (2) |
| Layout & Typography | 15 | B1 hero ≥ 70 % (1080p) / ≥ 62 % (1440) / **v2** ≥ 56 % (1024) height, full-bleed (2); B2 Up Next 16:9 ± 2 % (1.5); B3 posters 2:3 ± 2 % (1.5); B4 rail rhythm σ ≤ 1 px, gap 12–40 px (1); B5 hierarchy: title ≥ 56 px TV / 40 px desktop and tablet, ≥ 700, tracking ≤ −0.01em, system font, metadata line, shelf title 20–34 px (3); B6 lockup inset 4–8 vw and shelf alignment ± 6 px (1); B7 detail composition, **v2** toggle buttons carry `aria-pressed="true"/"false"` (3); B8 Live TV guide composition (2). B1–B6 run at 1920, 1440 and 1024; the lowest viewport counts |
| Button Feel & Micro-interactions | 20 | C1 **v2** art-tile hover scale 1.04–1.12 with the caption stationary (Δ ≤ 1.5 px, scale ≤ 1.01), shadow lift, animated 120–400 ms (4); C2 specular rim on hover/focus (2); C3 keyboard focus elevates + custom ring, Tab-reachable (3); C4 press scale 0.90–0.97, attack ≤ 120 ms, on Play and cards (5); C5 **v2** damped spring only: overshoot 0.3–3 % reached over ≥ 2 moving frames, ≥ 2 frames returning, still tail (last 3 frames within 0.15 %), ≥ 4 frames, non-linear, no snap; a plain ease-out bezier scores ≤ 40 % (5); C6 parallax tilt (1) |
| Transitions & Motion | 15 | D1 Home ↔ Detail ≥ 4 frames, 200–600 ms, CLS ≤ 0.02, animated return, **v2** a fresh tab opened on `#/item/{id}` returns to Home with Back (4); D2 tab switch ≥ 3 frames, 150–500 ms, CLS ≤ 0.02 (3); D3 hero crossfade ≥ 4 frames, 300–900 ms, no shift (3); D4 player: cinema overlay, animated open/close, chrome auto-hide ≤ 4 s and return, **v2** a history pop while playing closes the player (3); D5 reduced motion honored (2) |
| Responsive & Mobile | 15 | E1 zero horizontal overflow at 1920/1440/**v2** 1024/390 on home, detail, live, account, sign-in and connect (3); E2 mobile nav fits, 44 px targets, **v2** settled indicator aligned with the Account tab (2); E3 mobile hero ≥ 45 %, title ≥ 28 px (2); E4 mobile posters 100–170 px, rails scroll (2); E5 sign-in: passkey ≥ 80 % width, 44 px controls, `webauthn` autocomplete (3); E6 Quick Connect: numeric, 6 digits, ≥ 24 px, 44 px submit (2); E7 `viewport-fit=cover` + `theme-color` (1) |
| Functional Parity | 15 | F1 OIDC sign-in (3); F2 passkey register + sign-in (3); F3 Quick Connect approve + TV exchange (2); F4 VOD direct play (2); F5 unsupported codec: error card, **v2** Close button focused, DeviceProfile negotiation returning `NoCompatibleStream` (2); F6 Live TV plays, advances, shows now-playing (2); F7 server status (1) |
| **Connect a TV hub (G, 20, reported separately)** | 20 | G1 passkey-only sign-in: no password field, passkey primary, SSO when configured, `/#invite=` redemption screen (3); G2 entry point above the fold on mobile Home and on Account, `#/connect` titled "Connect a TV", focused top bar at 390 (Back visible, nav pill and sign-out glyph hidden), segmented control with exactly "TV Code" (selected) and "App Password", only the TV Code pane visible on open (2); G3 six `qc-digit` cells, numeric, ≥ 44 px / ≥ 32 px digits, auto-advance, Backspace back, paste fills, helper names Jellyfin or Moonfin and never "Open Corrosion", `connect-host` shows `location.host`, Continue above the fold at 390×844 (3); G4 device preview naming `Roku Express 4K · Jellyfin Roku` before confirm, admin profile picker ≥ 2, TV exchange lands on the picked profile (3); G5 "Connected — you can put your phone away", keypad hidden, exactly one action, fits 390×844 (2); G6 App Password segment shows the pane: ≥ 3 known presets, ≤ 4 total, zero duplicate labels, one row; `app-label` input; no copy rows and no "three details" copy before Create; Create above the fold; after Create: Server URL / Username / Password copy rows with ≥ 44 px copy buttons, instruction says "Jellyfin server", "Waiting for device" → "Connected" within 10 s of the app signing in (3); G7 inline QR ≥ 160 px with 30–70 % dark modules, `#invite=` link, Copy + Share, 15-minute expiry, zero requests leaving the origin (2); G8 "Connected devices" row with a count equal to the number of device cards; cards name app and user, show last active / Playing now, have Revoke, no UUIDs, rows distinct (2). G2–G8 are `pending` until `[data-ui=connect]` exists; G1 is scored on every build |

Acceptance: core total ≥ 90 with every core category ≥ 80 % of its maximum; Connect hub ≥ 16 / 20 once the backend endpoints of § 9 exist (until then G2–G8 stay pending and G1 must be 3 / 3); `tests/browser.cjs` passes; `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass. Review the screenshot pack (`target/ui-eval/*.png`) against §§ 4–7 before marking the work done; the rubric measures proxies, the screenshots show the truth. Every capture in the scorecard must read "settled"; a "NOT settled" capture means the page kept animating for 10 s and is a bug in itself.

## 12. Baseline findings (7687553)

Measured on the current `web/` with `--headed` (48 frames/s): 72 / 100. Visual 12 / 20, Layout 10.22 / 15, Feel 14.25 / 20, Motion 9 / 15, Mobile 12.5 / 15, Parity 14 / 15.

Largest gaps, in order: no translucent secondary hero button (A5 −3); player is an inline `<video>` with native controls under a sticky nav, no overlay or auto-hide (D4 −3); no detail screen, season selector or episode rows (B7 −2.55); hero slide change is an instant `src` swap (D3 −2.5); no favicon, touch icon, manifest or icon lockup (A7 −2); no specular rim, browser default focus ring (C2/C3 −3.25); hover scale 1.035 just under the 1.04 floor (C1 −1.5); no Up Next progress bar (A6 −1); no program time bar on channel rows (B8 −0.5); passkey button 35 % of the sheet width (E5 −1); no `viewport-fit=cover` / `theme-color` (E7 −1); PlaybackInfo sent without a DeviceProfile so the server never answers `NoCompatibleStream` (F5 −1); an opaque header band above the nav (A2 −0.75); Play is a 11 px-radius rectangle, not a pill (A4 −0.75); hero 60 % of 1080p (B1 −0.67); no metadata line (B5 −0.56); 2-stop scrim (A3 −0.5); tab switch layout shift 0.46 (D2 −0.5); Quick Connect digits 16 px (E6 −0.5).

Already right in the baseline and worth keeping: obsidian canvas, 24 px frosted pill nav, 2:3 and 16:9 card ratios, uniform rail rhythm, spring-like press (0.94 in 74 ms) and release (1.06 % overshoot, 14 frames), view transitions on tab and series changes, reduced-motion handling, zero horizontal overflow, and every auth and playback flow.

## 13. Harness v2 baseline on the merged v1 UI (1fbae88)

Measured with harness v2 on `web/` at 1fbae88 (headed Chromium, 53 frames/s, every capture settled): **core 96.5 / 100** (v1 harness on the same build: 100 / 100). Visual 20 / 20, Layout 14.75 / 15, Feel 19 / 20, Motion 13.25 / 15, Mobile 15 / 15, Parity 14.5 / 15. **Connect hub 1 / 20** (G1 1 / 3; G2–G8 pending, the hub does not exist).

What the tightening changed and did not change:

- Held up under v2: scrim retention (upper-right keeps 100 % of the source luminance, mid 52 %), spring release (Play overshoot 1.18 %, peak at 179 ms, 8 frames back, settled; card 1.53 %), settled nav indicator on the Account tab (left Δ 0.4 px, width Δ −0.4 px), hero 68 % and title 44 px at 1024×768, zero overflow at every viewport.
- D2 tab switch measured 515 ms in the recorded run and 267 ms in the run before it (envelope 150–500 ms): the debug server's data latency lands inside the measured window, so treat D2 as edge-flaky rather than a regression; make the data fetch happen before the indicator starts moving (§ 6.2 skeleton reserve) to stay inside the envelope every run.

Prioritized gaps for the next UI PR, in order (core points first, then the hub):

1. **C1 −1**: the whole card scales on hover, so the caption shifts 12.5 px and scales 1.08. Scale the art tile only (§ 4.14).
2. **D4 −0.5**: a history pop while the player is open leaves the player playing and closes the detail screen underneath. Close the player on `popstate` (§ 4.14).
3. **F5 −0.5**: the codec error card opens with focus still on the player section; focus its Close button (§ 4.14).
4. **B7 −0.25**: the Favorite toggle drops `aria-pressed` when false (`h()` skips `false`); render `"false"` (§ 4.14).
5. **D1 −0.25**: a fresh tab on `#/item/{id}` has no Home entry, so Back leaves the app (`about:blank`); replace the entry with Home, then push the item (§ 4.14).
6. **G1 −2**: the sign-in sheet still has the "Use an app password" field; remove it and add the `/#invite=` redemption screen (§ 4.6, § 4.12).
7. **G2–G8 (18 pending)**: build the Connect hub (§ 4.9–4.12) once the provisional endpoints in § 9 exist; the harness runs every check as soon as `[data-ui=connect]` appears at `#/connect`.

Also from the review, not scored: Live TV rows lack the logo badge, next programme and play affordance (§ 4.4); no skeleton, empty or error states (§ 4.13); device rows read "Session · Browser · admin" twice (G8 once the hub exists).
