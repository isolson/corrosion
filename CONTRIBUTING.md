# Contribute a focused fix

Start with one observed gap in [FEATURES.md](FEATURES.md). Describe the affected client, request and expected result.
Follow [AGENTS.md](AGENTS.md). The same checks apply to human authors and coding agents.

## Outside contributions

Outside PRs are closed by default. The operator can reopen, narrow or reimplement one, and always credits the author.
No detailed review is promised. Automated review and merge run only on the operator's PRs.

- **Feature ideas:** start a [Discussion](https://github.com/isolson/corrosion/discussions), not an issue or a PR.
- **Bugs:** open an issue with a reproduction.
- **Bug fixes:** include a regression test that fails before the fix.
- **Performance claims:** include before and after [measurements](README.md#reproduce-the-measurements).
- **Size:** send one focused change. A PR with more than about 3,000 lines of production code is unlikely to be taken.
- **Agent-written code:** permitted. Run it yourself and show the evidence in the PR.

## Make the change

1. Reproduce the gap with a failing test and synthetic data. Update [OUTCOMES.md](OUTCOMES.md) if the acceptance criteria change.
2. Make the smallest change that covers the behavior. Keep unrelated refactors separate.
3. Run the matrix below. Include both success and failure cases.
4. Update the scope matrix and [setup guide](docs/HOW-TO-USE.md) if behavior or configuration changes.
5. Open a PR against `main`. Title it `<Area>: <imperative change>`, for example `Web: Keep tabs responsive while the library loads`. Fill every section of the PR template. Leave the merge to the operator.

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

## Keep the boundaries clear

| Area | Rule |
|---|---|
| Core | Keep dispatch, configuration and sanitized telemetry in `src/main.rs`. Keep catalog and direct play in `src/library.rs`. Check access on both discovery and delivery. |
| Identity | Keep account state, passkeys, invites and device sessions in `src/auth.rs` and `src/auth/`. Gate OIDC discovery and callbacks. Preserve state across feature changes. |
| Optional code | Keep tuner logic in `src/live.rs` and `src/live/`. Keep SQLite access in `src/import.rs`. Gate feature-specific imports, tests, routes and dependencies. Use `dep:` in Cargo features. |
| Web | Keep UI changes in `web/`. Use HTTP and JSON. Rebuild after asset changes. Keep optional assets out of Core through `build.rs`. |
| Rust | Propagate request failures as explicit errors. Bound queues and buffers. Set upstream deadlines. Release locks before network I/O. Keep blocking scans off async workers. |

## Protect private data

Use only temporary directories, synthetic media and loopback mocks. Keep tests offline.
Never use a household database, live tuner, external identity provider or production host in a test.
Keep secrets out of arguments, commits, logs, snapshots and PRs. This includes tokens, cookies, API keys, provider URLs and invite fragments.
Use generated values and assert that they never reach telemetry. Review screenshots for names, codes and QR links before sharing.

## Run the checks

Install dependencies before the offline run. On Homebrew, prepend `/opt/homebrew/opt/rustup/bin` to PATH.
Set up the [musl toolchain](README.md#reproduce-the-measurements) first. Run from the repository root.

```sh
set -eu
export CARGO_NET_OFFLINE=true
cargo fmt --all -- --check
check_build() {
  cargo clippy --workspace --all-targets "$@" -- -D warnings
  cargo test --workspace "$@"
  cargo build --locked --release --target x86_64-unknown-linux-musl "$@"
  file target/x86_64-unknown-linux-musl/release/corrosion
}
check_build
check_build --all-features
check_build --no-default-features
for features in live-tv oidc jellyfin-import live-tv,oidc live-tv,jellyfin-import oidc,jellyfin-import
do
  check_build --no-default-features --features "$features"
done
gitleaks git --redact
git diff --check
```

Check for a static ELF in every build. Use `cargo tree -e normal --no-default-features` to check production dependencies.
For footprint changes, include new [measurements](README.md#reproduce-the-measurements) and the toolchain.

## Verify the browser

Install Playwright Core and its Chromium build once before offline testing.

```sh
TOOLS=$(mktemp -d)
npm install --prefix "$TOOLS" --ignore-scripts playwright-core@1.66.0 axe-core@4.11.0
"$TOOLS/node_modules/.bin/playwright-core" install chromium
export NODE_PATH="$TOOLS/node_modules"
```

Run the browser checks after the Rust matrix. They share `target/debug/corrosion`.

```sh
cargo build --locked --no-default-features
VOD_ONLY=1 node tests/browser.cjs
cargo build --locked
VOD_ONLY=1 node tests/browser.cjs
node tests/browser.cjs
node tests/ui-eval/run.cjs --headed
```

`phones()` in `tests/browser.cjs` checks every screen at the iPhone and iPhone Duo sizes. Set `PHONE_SHOTS=<dir>` to save a capture per screen and viewport, `PHONE_REPORT=<file>` to write the failure list to a file, and `PHONE_ONLY=<name>` (for example `duo-folded`) to check one viewport.

For UI changes, include the [evaluation scores](tests/ui-eval/README.md) and sanitized captures.
Check keyboard focus, pointer input, reduced motion and small screens. Distinguish protocol tests from physical device results.
