# Agent contribution workflow

Follow [AGENTS.md](AGENTS.md). Scope each PR to one observed gap in [FEATURES.md](FEATURES.md) (record affected client, request, expected result).

## Execution steps

1. Reproduce the gap with a failing offline test using synthetic fixtures. Update [OUTCOMES.md](OUTCOMES.md) if acceptance criteria change.
2. Implement the smallest patch that satisfies the behavior. Exclude unrelated refactors.
3. Run the verification matrix below (success and failure paths).
4. Update [FEATURES.md](FEATURES.md) and [docs/HOW-TO-USE.md](docs/HOW-TO-USE.md) when behavior or config changes.
5. Open a PR against `main` stating: gap, fix, tests, affected feature builds, migration risk, and rollback. Leave merging to the operator.

## Module boundaries

| Area | Constraint |
|---|---|
| Core | Keep dispatch, config, and sanitized telemetry in `src/main.rs`; catalog and direct play in `src/library.rs`. Enforce access checks on both discovery and delivery. |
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

Install deps and configure the [musl toolchain](#cross-build-and-measurements) before offline runs. On Homebrew, prepend `/opt/homebrew/opt/rustup/bin` to `PATH`. Run from repo root:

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

- Confirm static ELF output on every build.
- Inspect Core production deps with `cargo tree -e normal --no-default-features`.
- Re-run [measurements](#cross-build-and-measurements) and report toolchain on footprint changes.

## Cross-build and measurements

Static Linux `x86_64-unknown-linux-musl` builds (on Linux, install C compiler + `musl-tools`; on macOS, wrap `zig cc`/`zig ar` first):

```sh
# macOS cross-toolchain setup (requires Zig on PATH)
tools=$(mktemp -d)
cat > "$tools/cc" <<'SH'
#!/bin/bash
exec zig cc -target x86_64-linux-musl "${@/--target=x86_64-unknown-linux-musl/--target=x86_64-linux-musl}"
SH
printf '%s\n' '#!/bin/sh' 'exec zig ar "$@"' > "$tools/ar"
chmod +x "$tools/cc" "$tools/ar"
export CC_x86_64_unknown_linux_musl="$tools/cc"
export AR_x86_64_unknown_linux_musl="$tools/ar"

rustup target add x86_64-unknown-linux-musl
export CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld
target=x86_64-unknown-linux-musl
bin="target/$target/release/corrosion"
cargo build --locked --release --target "$target" && file "$bin" && wc -c < "$bin"
cargo build --locked --release --target "$target" --no-default-features && file "$bin" && wc -c < "$bin"
```

Runtime startup, idle RSS, and LOC counts via [scripts/measure.py](scripts/measure.py):

```sh
cargo build --release --locked && cp target/release/corrosion target/full
cargo build --release --locked --no-default-features && cp target/release/corrosion target/core
python3 scripts/measure.py target/full target/core
```

## Browser and UI verification

Install Playwright Core + Chromium once before offline runs:

```sh
TOOLS=$(mktemp -d)
npm install --prefix "$TOOLS" --ignore-scripts playwright-core@1.66.0
"$TOOLS/node_modules/.bin/playwright-core" install chromium
export NODE_PATH="$TOOLS/node_modules"
```

Run after the Rust matrix (uses `target/debug/corrosion`):

```sh
cargo build --locked --no-default-features
VOD_ONLY=1 node tests/browser.cjs
cargo build --locked
VOD_ONLY=1 node tests/browser.cjs
node tests/browser.cjs
node tests/ui-eval/run.cjs --headed
```

- For `web/` changes: include [ui-eval scores](tests/ui-eval/README.md) and sanitized screenshots.
- Verify keyboard focus, pointer input, reduced motion, and small viewports.
- Report protocol/browser test results separately from physical device verification.
