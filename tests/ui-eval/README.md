# Web UI evaluation harness (v2)

Scores `web/` against [docs/apple-tv-ui-spec.md](../../docs/apple-tv-ui-spec.md) § 11 with a real Corrosion binary, synthetic media, artwork, a mock IPTV provider and a mock OpenID Connect provider. No network, no live hosts.

Two numbers come out:

- **Core score / 100** (categories A–F): the Apple TV fidelity rubric. Acceptance ≥ 90 with no category below 80 %.
- **Connect a TV hub / 20** (category G): the v2 milestone (§ 4.9–4.12). Reported separately, never added to the core score. While `[data-ui=connect]` does not exist, G2–G8 are `pending` and the scorecard says so; G1 (passkey-only sign-in) is measured on any build.

## Run

```sh
PATH="/opt/homebrew/opt/rustup/bin:$PATH" cargo build --locked
TOOLS=/private/tmp/corrosion-ui          # or any folder with playwright-core 1.66 + Chromium
NODE_PATH="$TOOLS/node_modules" node tests/ui-eval/run.cjs --headed
```

Install once if needed: `npm install --prefix "$TOOLS" --ignore-scripts playwright-core@1.66.0 && "$TOOLS/node_modules/.bin/playwright-core" install chromium`.

Flags: `--headed` launches full Chromium off-screen (≈ 50–60 frames/s; headless paints at ≈ 15 frames/s on this class of machine, which blurs press/release and transition telemetry). `--out <dir>` changes the output folder (default `target/ui-eval`, git-ignored).

Runtime ≈ 3 minutes. Exit code is non-zero only when the harness itself fails; a low score is a result, not an error.

## Output

- `target/ui-eval/scorecard.md`: core and Connect-hub scores, every check with measured numbers and targets, prioritized gap list (pending checks last), screenshot index with settle status.
- `target/ui-eval/report.json`: the same, machine-readable (`score`, `connect{points,max,status}`, `categories[].checks[]{id,points,max,measured,gaps,pending}`, `gaps[]`, `screenshots[]{label,file,settled,waitedMs}`, `framesPerSecond`).
- `target/ui-eval/*.png`: labeled screenshots per viewport. `tv-*`: `home-hero`, `card-hover`, `card-pressed`, `play-pressed`, `card-focus`, `detail`, `player`, `codec-error`, `live`, `player-live`, `account`. `desktop-*` and `tablet-*`: `home-hero`, `detail`, `live`. `mobile-*`: `sign-in`, `home`, `quick-connect`, plus `connect-hub` (TV Code pane), `connect-preview`, `connect-done`, `connect-password` (App Password pane before Create), `connect-app` (the three details), `connect-invite`, `connect-devices` once the hub exists.
- `target/ui-eval/art-cache/v2/`: rendered posters and backdrops, reused across runs. Backdrops and episode thumbs are text-free (a baked-in title would bleed through the hero scrim and read as a ghost caption); posters carry their title like a real one-sheet. Bump `ART_VERSION` in `lib/fixtures.cjs` when the renderer changes.

## Deterministic captures

Every screenshot and every layout measurement after a navigation goes through a settle gate (`lib/checks/util.cjs` `settle`): it waits until the page has been still for three consecutive frames (no running finite animation or transition, view transitions and the nav indicator included; every in-viewport image loaded and decoded; the hero shows a loaded slide with a title), bounded at 10 s. Deliberate mid-state captures (a held press) opt out with `{ settle: false }` and are listed as "held" in the scorecard. The report records whether each capture settled and how long it waited.

CDP `HeadlessExperimental.beginFrame` was evaluated for deterministic frame stepping: the headless shell on this host exits when launched with `--enable-begin-frame-control`, and new headless mode does not expose the domain. Frame-level physics therefore run `--headed` with thresholds scaled to the measured frame rate.

## What it measures

| Area | Method |
|---|---|
| Visual and layout | Computed styles, bounding boxes, gradient parsing, and pixel luminance from screenshots. A3 also fetches the hero's source backdrop and maps viewport regions back through `object-fit`/`object-position`, so the scrim is scored on how much of the source luminance it keeps (upper-right ≥ 75 %, mid ≥ 40 %), not on absolute brightness that a dark fixture could fake. |
| Button feel | `requestAnimationFrame` sampler reads the rendered scale (bounding box of the element or its largest-moving child), `box-shadow`, outline, border and pseudo-elements per frame across hover, keyboard focus, `pointerdown` hold and `pointerup` release; derives hover scale/settle time, caption displacement under hover (the caption must stay put while the art lifts), press scale/attack time, release frames, overshoot, frames to the peak and back, settled tail, easing linearity and single-frame snaps. C5 credits a damped spring only: overshoot 0.3–3 % reached over ≥ 2 frames, ≥ 2 frames returning, still tail; a plain ease-out bezier scores ≤ 40 %. |
| Transitions | Per-frame count of running animations (view transitions and non-button targets) plus `layout-shift` entries during Home → Detail → Home, tab switch, hero slide and player open/close; chrome auto-hide timing; reduced-motion context |
| Mobile | Overflow, nav fit and 44 px targets, settled nav-indicator alignment on the Shows tab, top-right Account entry, hero and rail sizing, sign-in and Quick Connect ergonomics |
| Functional parity | OIDC against the mock provider, passkey register/sign-in via a virtual authenticator, Quick Connect approve + `AuthenticateWithQuickConnect`, VOD direct play, unsupported-codec error path (`DeviceProfile` → `NoCompatibleStream`) with focus on the error card's Close button, Live TV tune and `currentTime` advance, server status |
| Connect hub (G) | Passkey-only sign-in and invite redemption; entry point and `#/connect`; focused top bar at 390 (Back + title, nav pill and Account glyph hidden) and a two-segment control (`TV Code` default, `App Password`) with one pane visible at a time; TV Code pane: 6-cell keypad ergonomics (auto-advance, Backspace, paste), helper naming Jellyfin or Moonfin (never "Open Corrosion"), `location.host` chip, Continue above the fold; device preview before confirm with a TV client that identifies as `Roku Express 4K · Jellyfin Roku`; admin profile picker (`Junior`, `guest` are seeded) and TV exchange landing on the picked profile; "Connected — you can put your phone away" state; App Password pane: ≤ 4 non-duplicate preset chips on one row, a name input, Create above the fold, no copy rows or "three details" promise before Create, then three copy fields and `Waiting for device → Connected` after the harness signs in with the app password as `Channels`; invite sheet with a locally rendered QR (inline svg/canvas, 30–70 % dark modules, zero requests leaving the server origin); Connected devices row with a count badge and human-readable device cards |

Viewports: 1920×1080 (visual, feel, motion, playback), 1440×900 and 1024×768 (visual, layout, detail, live), 390×844 at 2× (sign-in flows, Quick Connect, responsive checks, Connect hub).

## Selector contract

`lib/selectors.cjs` lists the `[data-ui]` hooks the UI must expose, each with the baseline fallback that lets the harness score older builds. Keep it in sync with the spec § 8. Connect-hub hooks (`connect`, `connect-back`, `connect-mode`, `connect-mode-option`, `qc-help`, `connect-host`, `qc-digit`, `qc-device`, `qc-profile`, `qc-confirm`, `qc-done`, `app-connect`, `app-label`, `device-preset`, `copy-field`, `connect-status`, `invite`, `invite-qr`, `invite-redeem`, `devices-open`, `devices-count`, `device-card`, `revoke`, …) have no fallback: they do not exist in v1.

## Files

- `run.cjs`: orchestration, sessions per viewport, user seeding, report writing.
- `lib/fixtures.cjs`: library (8 movies incl. one unplayable HEVC/DTS title, 2 series, 7 episodes, `.nfo` metadata, subtitles), artwork renderer, mock M3U/XMLTV/MPEG-TS provider, mock OIDC provider.
- `lib/server.cjs`: starts `target/debug/corrosion` on a free port with the fixture config.
- `lib/instrument.cjs`: in-page sampler, layout-shift observer, pixel analysis, selector resolution.
- `lib/rubric.cjs`, `lib/report.cjs`: rubric definition, scoring (core vs separate), Markdown/JSON writers.
- `lib/checks/*.cjs`: `visual` (A, B), `feel` (C), `motion` (D), `mobile` (E), `parity` (F), `connect` (G); `util` holds the settle gate and screenshot helper.
