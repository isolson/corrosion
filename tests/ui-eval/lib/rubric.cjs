// Rubric v2. Mirrors docs/apple-tv-ui-spec.md § 11.
// Core: 100 points across A–F. Connect hub (G, 20 points) is the v2 milestone and is reported
// separately from the core score; its checks are marked pending while the hub does not exist.
// Each check: id, max points, title, target (human readable).
const RUBRIC = [
  { key: "visual", name: "Visual Fidelity", checks: [
    ["A1", 2, "Obsidian canvas", "page background luminance ≤ 0.012 (≈ #0a0a0c or darker)"],
    ["A2", 4, "Frosted glass pill navigation", "backdrop-filter blur ≥ 12px, background alpha 0.2–0.7, radius ≥ h/2, floating inset ≥ 8px and width < 90vw, no opaque header band above it"],
    ["A3", 4, "Hero scrim and legibility", "≥ 3-stop bottom gradient + side gradient; title-region background luminance ≤ 0.10 (≥ 7:1 vs white); bottom edge blends into canvas (Δ ≤ 0.03); upper-right hero keeps ≥ 75 % of the source image luminance and p90 ≥ 0.25; mid hero keeps ≥ 40 % (the scrim must not flatten the image)"],
    ["A4", 3, "White pill Play call to action", "background luminance ≥ 0.85, dark label, radius ≥ h/2, play glyph + 'Play' label"],
    ["A5", 3, "Translucent secondary hero buttons", "present; background alpha 0.1–0.6 with backdrop blur"],
    ["A6", 2, "Card surfaces and Up Next progress", "poster radius 8–20px; progress bar 2–6px tall inside bottom 12% of the Up Next art"],
    ["A7", 2, "Corrosion Icon 1 delivery", "favicon, apple-touch-icon (square PNG ≥ 180px), manifest (icon ≥ 192px), brand lockup in nav"],
  ]},
  { key: "layout", name: "Layout & Typography", checks: [
    ["B1", 2, "Full-bleed hero coverage", "hero height ≥ 70% of 1080p viewport, ≥ 62% at 1440×900, ≥ 56% at 1024×768; width ≥ 98vw"],
    ["B2", 1.5, "Up Next cards are 16:9", "art aspect 1.778 ± 2% at every viewport"],
    ["B3", 1.5, "Poster cards are 2:3", "art aspect 0.667 ± 2% at every viewport"],
    ["B4", 1, "Rail rhythm", "uniform card widths and gaps (σ ≤ 1px); gap 12–40px"],
    ["B5", 3, "Typographic hierarchy", "hero title ≥ 56px (TV) / ≥ 40px (desktop, tablet), weight ≥ 700, letter-spacing ≤ -0.01em, system font; metadata line; shelf title 20–34px weight ≥ 600"],
    ["B6", 1, "Safe margins and alignment", "hero lockup inset 4–8vw; shelf left edge aligned with hero lockup (± 6px)"],
    ["B7", 3, "Detail screen composition", "detail view with backdrop hero ≥ 50vh, title + metadata, Play action cluster, season selector, ≥ 2 episode rows with 16:9 thumbs and numbered titles; toggle buttons carry aria-pressed=\"true\"/\"false\""],
    ["B8", 2, "Live TV guide composition", "≥ 3 channel rows showing number, name, now-playing title and a program time-progress bar"],
  ]},
  { key: "feel", name: "Button Feel & Micro-interactions", checks: [
    ["C1", 4, "Hover elevation", "art tile scale 1.04–1.12 with the caption stationary (Δ ≤ 1.5px, scale ≤ 1.01), shadow lift, animated over ≥ 3 frames within 120–400ms"],
    ["C2", 2, "Specular rim highlight", "inset highlight / border / pseudo-element rim appears on hover or focus"],
    ["C3", 3, "Keyboard focus", "focus-visible elevates (scale ≥ 1.04) and shows a ring; reachable by Tab"],
    ["C4", 5, "Press compression", "pointerdown scale 0.90–0.97 on Play and on cards; attack ≤ 120ms"],
    ["C5", 5, "Release spring", "damped spring: overshoot 0.3–3% reached after ≥ 2 moving frames, then ≥ 2 frames returning to rest and settled (last 3 frames within 0.15%); ≥ 4 release frames; non-linear; no single-frame snap. A plain ease-out bezier (no overshoot) scores ≤ 40%"],
    ["C6", 1, "Parallax tilt", "matrix3d rotation on hover with off-center pointer"],
  ]},
  { key: "motion", name: "Transitions & Motion", checks: [
    ["D1", 4, "Home ↔ Detail", "≥ 4 intermediate frames, 200–600ms, CLS ≤ 0.02, animated return; a fresh tab opened on #/item/{id} returns to Home with Back"],
    ["D2", 3, "Tab switch", "≥ 3 intermediate frames, 150–500ms, CLS ≤ 0.02"],
    ["D3", 3, "Hero slide crossfade", "≥ 4 intermediate frames, 300–900ms, no layout shift"],
    ["D4", 3, "Player overlay", "full-viewport cinema overlay (nav hidden); animated open and close; chrome auto-hides ≤ 4s idle and returns on pointer move; a history pop while playing closes the player"],
    ["D5", 2, "Reduced motion", "prefers-reduced-motion: no scale animation on hover/press, transitions ≤ 1 frame, content still reachable"],
  ]},
  { key: "mobile", name: "Responsive & Mobile", checks: [
    ["E1", 3, "Zero horizontal overflow", "scrollWidth ≤ innerWidth on home, detail, live, account and sign-in at 1920, 1440, 1024 and 390"],
    ["E2", 2, "Mobile navigation", "nav fits 390px; tab targets ≥ 44px tall; after a tab switch settles, the selected-tab indicator aligns with the Shows tab, and the top-right Account entry is ≥ 44×44 and aria-current when open (left ± 1.5px, width ± 2px)"],
    ["E3", 2, "Mobile hero", "hero ≥ 45% of viewport height; title ≥ 28px"],
    ["E4", 2, "Mobile rails", "poster width 100–170px; rail scrolls horizontally"],
    ["E5", 3, "Mobile sign-in", "passkey primary ≥ 80% of form width and ≥ 44px tall; inputs ≥ 44px; username autocomplete includes webauthn"],
    ["E6", 2, "Mobile Quick Connect", "numeric inputmode, 6-digit constraint, code font ≥ 24px, submit ≥ 44px"],
    ["E7", 1, "Viewport and theme meta", "viewport-fit=cover and theme-color present"],
  ]},
  { key: "parity", name: "Functional Parity", checks: [
    ["F1", 3, "OIDC sign-in", "Single sign-on completes against the mock provider and lands on Home"],
    ["F2", 3, "Passkey register and sign-in", "register from Account, sign out, sign in with the passkey"],
    ["F3", 2, "Quick Connect approval", "6-digit code approved; TV client exchange succeeds"],
    ["F4", 2, "VOD direct play", "video currentTime advances for a playable title"],
    ["F5", 2, "Unsupported codec error", "HEVC title shows a clear error card whose Close button receives focus; PlaybackInfo sent a DeviceProfile and received NoCompatibleStream"],
    ["F6", 2, "Live TV", "channel tunes; currentTime advances; now-playing program shown"],
    ["F7", 1, "Server status", "tuner slots, guide health and sessions visible"],
  ]},
  { key: "connect", name: "Connect a TV hub (v2 milestone, reported separately)", separate: true, checks: [
    ["G1", 3, "Passkey-only web sign-in", "no password field on the sign-in sheet (bootstrap API key excluded); passkey primary; SSO button present when OIDC is configured; `/#invite=<token>` opens the invite redemption screen with one primary action or a clear expired/invalid state"],
    ["G2", 2, "Connect entry, focused top bar and segmented control", "[data-ui=connect-entry] visible above the fold on mobile Home and on Account; `#/connect` opens [data-ui=connect] titled 'Connect a TV' with [data-ui=connect-back]; at 390 the nav pill and sign-out glyph are hidden while the hub is open; [data-ui=connect-mode] has exactly two options, 'TV Code' selected by default and 'App Password'; only the TV Code pane is visible on open"],
    ["G3", 3, "TV Code pane: keypad, wording, above the fold", "6 [data-ui=qc-digit] cells, inputmode=numeric, ≥ 44px tall, digits ≥ 32px; typing auto-advances, Backspace moves back, pasting 6 digits fills all cells; the pane names Jellyfin or Moonfin and never says 'Open Corrosion on the TV'; [data-ui=connect-host] shows location.host; the Continue button is fully above the fold at 390×844 with the page at scroll 0"],
    ["G4", 3, "Device preview and profile picker", "after the 6th digit, [data-ui=qc-device] shows the TV's device and app name before confirm; admin sees [data-ui=qc-profile] with ≥ 2 profiles; confirm authorizes the picked profile and the TV exchange lands on that user"],
    ["G5", 2, "Connected confirmation", "[data-ui=qc-done] says 'Connected' and 'put your phone away', hides the keypad, offers exactly one next action, fits above the fold at 390"],
    ["G6", 3, "App Password pane: one clean step, then three details", "tapping the 'App Password' segment shows [data-ui=app-connect]; ≥ 3 known [data-ui=device-preset] chips (Channels, Neptune, TellyFlip, Peloton…), ≤ 4 in total, zero duplicate labels, all on one row; an [data-ui=app-label] text input; no [data-ui=copy-field] and no 'three details below' copy before Create; [data-ui=app-password-create] fully above the fold at 390×844; after Create: three copy rows (Server URL, Username, Password) each with a ≥ 44px copy button, an instruction naming a 'Jellyfin server', [data-ui=connect-status] 'Waiting for device' flipping to 'Connected' within 10 s of the app signing in"],
    ["G7", 2, "Passkey invite sheet", "[data-ui=invite] shows a locally rendered QR (inline svg/canvas ≥ 160px, 30–70 % dark modules), a link containing #invite=, copy + share actions and a 15-minute expiry; zero requests leave the server origin"],
    ["G8", 2, "Connected devices row and human-readable cards", "a [data-ui=devices-open] row whose [data-ui=devices-count] equals the number of [data-ui=device-card]; every card names the app or device and the user, shows last active or 'Playing now', has a [data-ui=revoke] button; no raw UUIDs; rows are not identical"],
  ]},
];
module.exports = { RUBRIC };
