# Web UI evaluation harness (v2)

Scores `web/` against [docs/apple-tv-ui-spec.md](../../docs/apple-tv-ui-spec.md) § 11 using a local `corrosion` binary, synthetic media/artwork, mock IPTV, and mock OIDC. Strictly offline; zero live hosts.

Outputs two independent scores:
- **Core / 100 (A–F):** Apple TV fidelity. Pass: ≥ 90 total, every category ≥ 80%.
- **Connect hub / 20 (G):** § 4.9–4.12 milestone. Reported separately. G1 always runs; G2–G8 report `pending` until `[data-ui=connect]` exists.

## Run

```sh
PATH="/opt/homebrew/opt/rustup/bin:$PATH" cargo build --locked
TOOLS=/private/tmp/corrosion-ui
NODE_PATH="$TOOLS/node_modules" node tests/ui-eval/run.cjs --headed
```

One-time Playwright install:

```sh
npm install --prefix "$TOOLS" --ignore-scripts playwright-core@1.66.0
"$TOOLS/node_modules/.bin/playwright-core" install chromium
```

- `--headed`: required for accurate physics/transition telemetry (launches off-screen Chromium at ~50–60 fps; headless caps at ~15 fps on this host and CDP `HeadlessExperimental.beginFrame` is unsupported).
- `--out <dir>`: override output directory (default `target/ui-eval`, git-ignored).
- Runtime ~3 min. Exit code is non-zero only on harness crash (low score exits 0).

## Outputs

- `target/ui-eval/scorecard.md`: Core + Connect scores, per-check measurements/targets, prioritized gaps (`pending` last), screenshot settle status.
- `target/ui-eval/report.json`: machine-readable scorecard (`score`, `connect`, `categories[].checks[]`, `gaps[]`, `screenshots[]`, `framesPerSecond`).
- `target/ui-eval/*.png`: viewport screenshots (`tv-*`, `desktop-*`, `tablet-*`, `mobile-*` including `connect-*` once hub exists).
- `target/ui-eval/art-cache/v2/`: cached generated art (text-free backdrops/thumbs; titled posters). Bump `ART_VERSION` in `lib/fixtures.cjs` when changing the renderer.

## Settle gate

All post-navigation screenshots and layout reads pass through `lib/checks/util.cjs` `settle()`: waits for 3 consecutive still frames (zero finite animations/transitions, decoded in-viewport images, loaded hero slide), capped at 10 s. Mid-action captures (held press) pass `{ settle: false }` and appear as `held`. Any `NOT settled` capture indicates a stuck animation bug.

## Measurement coverage

Viewports: `1920×1080` (visual/feel/motion/playback), `1440×900` & `1024×768` (visual/layout/detail/live), `390×844 @2x` (auth/Quick Connect/mobile/Connect hub).

| Area | Checks |
|---|---|
| Visual & layout (A, B) | Computed styles, bounding boxes, gradients, screenshot luminance. A3 compares hero regions against fetched source backdrop through `object-fit` (upper-right ≥ 75%, mid ≥ 40%). |
| Button feel (C) | `requestAnimationFrame` sampler tracks scale, shadow, outline, border, pseudo-elements across hover, keyboard focus, hold, release; checks stationary caption (C1) and damped spring overshoot/tail (C5). |
| Motion (D) | Running animation counts + `layout-shift` during Home ↔ Detail, tab switch, hero slide, player open/close, chrome auto-hide, reduced-motion mode. |
| Mobile (E) | Overflow, nav fit, 44 px targets, settled nav indicator, hero/rail sizing, sign-in & Quick Connect ergonomics. |
| Parity (F) | Mock OIDC, virtual passkey register/login, Quick Connect approve + exchange, VOD direct play, `NoCompatibleStream` error + Close focus, Live TV tune/advance, server status. |
| Connect hub (G) | Passkey-only sign-in, invite redeem, `#/connect` mobile top bar, 2-tab segment, 6-cell keypad, `Roku Express 4K · Jellyfin Roku` preview, admin profile picker, Connected state, App Password ≤ 4 presets & live `Waiting → Connected`, local SVG/canvas QR (zero external requests), Connected devices cards/count. |

## Selector contract and file map

Keep `lib/selectors.cjs` synchronized with [docs/apple-tv-ui-spec.md](../../docs/apple-tv-ui-spec.md) § 8. Connect-hub hooks have no v1 fallback.

- `run.cjs`: runner, viewport sessions, user seeding, report output.
- `lib/fixtures.cjs`: 8 synthetic movies (incl. unplayable HEVC/DTS), 2 series, 7 episodes, `.nfo`, subtitles, art renderer, mock M3U/XMLTV/MPEG-TS, mock OIDC.
- `lib/server.cjs`: launches `target/debug/corrosion` on ephemeral port with fixture config.
- `lib/instrument.cjs`: rAF sampler, layout-shift observer, pixel analyzer, selector resolver.
- `lib/rubric.cjs`, `lib/report.cjs`: rubric scoring and Markdown/JSON writers.
- `lib/checks/*.cjs`: `visual` (A, B), `feel` (C), `motion` (D), `mobile` (E), `parity` (F), `connect` (G), `util` (settle/screenshot).
