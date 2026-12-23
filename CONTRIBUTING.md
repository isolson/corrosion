# Agent contribution guidance

Follow [AGENTS.md](AGENTS.md). Scope each PR to one observed gap in [FEATURES.md](FEATURES.md) (record affected client, request, expected result).

## Outside contributions

Outside PRs are closed by default. The operator can reopen, narrow or reimplement one, and always credits the author.
No detailed review is promised. Automated review and merge run only on the operator's PRs.

- **Feature ideas:** start a [Discussion](https://github.com/isolson/corrosion/discussions), not an issue or a PR.
- **Bugs:** open an issue with a reproduction.
- **Bug fixes:** include a regression test that fails before the fix.
- **Performance claims:** include before and after [measurements](#cross-build-and-measurements).
- **Size:** send one focused change. A PR with more than about 3,000 lines of production code is unlikely to be taken.
- **Agent-written code:** permitted. Run it yourself and show the evidence in the PR.

## Workflow

- Reproduce the gap with a failing offline test using synthetic fixtures; update [OUTCOMES.md](OUTCOMES.md) if acceptance criteria change.
- Implement the minimal patch without unrelated refactors.
- Verify success and failure paths across the Rust feature matrix (and browser/UI checks if touching `web/`).
- Update [FEATURES.md](FEATURES.md) and [docs/HOW-TO-USE.md](docs/HOW-TO-USE.md) when behavior or config changes.
- Use `<Area>: <imperative change>` for the PR title. Open a PR against `main` documenting gap, fix, tests, affected feature builds, migration risk, and rollback. Leave merging to the operator.

## Write the PR

| Section | Content |
|---|---|
| Prompt | A safe summary of the request. Never paste raw private text, chat logs or names. |
| Goal | The success condition. One sentence. |
| Impact | What a user sees differently. If nothing, write `Internal` and the reason. |
| Gap | Affected client and observed problem. Link the [FEATURES.md](FEATURES.md) row. |
| Fix | What changed and why. |
| Tests | New and changed tests, and the matrix runs. |
| Affected builds, migration risk, rollback | Features and targets touched. Data or config migration. How to revert. |

## Module boundaries

| Area | Constraint |
|---|---|
| Core | Keep dispatch, config, and sanitized telemetry in `src/main.rs`; catalog and direct play in `src/library.rs`; container/codec probing in `src/container.rs`; typo-tolerant ranked search in `src/search.rs`. Enforce access checks on both discovery and delivery. |
| Identity | Keep accounts, passkeys, invites, and device sessions in `src/auth.rs` and `src/auth/`. Feature-gate OIDC discovery/callbacks. Preserve state compatibility across feature builds. |
| Optional islands | Keep tuner logic in `src/live.rs` and `src/live/`. Keep SQLite import in `src/import.rs`. Feature-gate imports, tests, routes, and dependencies using `dep:` in `Cargo.toml`. |
| Web | Keep UI assets in `web/`. Use HTTP/JSON only. Rebuild binary after `web/` edits. Exclude optional assets from Core via `build.rs`. |
| Rust | Propagate request failures as explicit errors. Bound all queues and buffers. Set upstream deadlines. Release locks before network I/O. Keep blocking scans off async workers. |

## Test and data hygiene

- Use temporary directories, synthetic media, and loopback mocks only; keep tests strictly offline.
- Never use a real household DB, live tuner, external IdP, or production host in tests.
- Keep tokens, cookies, API keys, provider URLs, and invite fragments out of CLI args, commits, logs, snapshots, and PRs.
- Generate dummy secrets in tests and assert they never appear in telemetry. Scrub screenshots for names, codes, and QR links before sharing.

## Rust verification matrix

- Run offline (`CARGO_NET_OFFLINE=true`; on Homebrew prepend `/opt/homebrew/opt/rustup/bin` to `PATH`) after configuring the [musl toolchain](#cross-build-and-measurements).
- Check formatting (`cargo fmt --all -- --check`), secrets (`gitleaks git --redact`), and whitespace (`git diff --check`).
- For every feature combination — default, `--all-features`, `--no-default-features`, and all 6 non-empty subsets of `live-tv`, `oidc`, `jellyfin-import` — run `cargo clippy --workspace --all-targets ... -- -D warnings`, `cargo test --workspace ...`, and `cargo build --locked --release --target x86_64-unknown-linux-musl ...`, confirming static ELF output via `file`.
- Audit Core production deps with `cargo tree -e normal --no-default-features`; re-run [measurements](#cross-build-and-measurements) and note toolchain on footprint changes.

## Cross-build and measurements

- Build static Linux `x86_64-unknown-linux-musl` releases with `rust-lld` linker (on Linux install a C compiler + `musl-tools`; on macOS wrap `zig cc -target x86_64-linux-musl` and `zig ar` via `CC_x86_64_unknown_linux_musl` / `AR_x86_64_unknown_linux_musl`).
- Measure native startup latency, idle RSS, and LOC counts by passing built full and `--no-default-features` binaries to [scripts/measure.py](scripts/measure.py).

## Browser and UI verification

- Install `playwright-core@1.66.0` + `axe-core@4.11.0` + Chromium in a temp dir once before offline runs and expose via `NODE_PATH`.
- Run against `target/debug/corrosion`: build `--no-default-features` and run `VOD_ONLY=1 node tests/browser.cjs`; rebuild default features and run `VOD_ONLY=1 node tests/browser.cjs`, `node tests/browser.cjs`, and `node tests/ui-eval/run.cjs --headed`.
- For `web/` changes, include [ui-eval scores](tests/ui-eval/README.md) and sanitized captures; verify keyboard focus, pointer input, reduced motion, and small viewports; distinguish protocol/browser checks from physical hardware results.

`phones()` in `tests/browser.cjs` checks every screen at the iPhone and iPhone Duo sizes. Set `PHONE_SHOTS=<dir>` to save a capture per screen and viewport, `PHONE_REPORT=<file>` to write the failure list to a file, and `PHONE_ONLY=<name>` (for example `duo-folded`) to check one viewport.
