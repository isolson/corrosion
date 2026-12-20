# Corrosion agent rules

Use this file for Claude, Codex and other coding agent sessions. `CLAUDE.md` links here.
Human contributors: read [CONTRIBUTING.md](CONTRIBUTING.md) first.

## Safety and secrets

- Never connect to or modify a live host without current operator approval.
- Never commit, print or log a secret: `.env` files, API keys, access tokens, passkey secrets, OIDC client secrets, passwords, or IPTV M3U, EPG and stream URLs.
- Work on a branch from `origin/main`. Keep the change small and in scope.
- All tests run locally against synthetic fixtures and local mock servers. A test has zero live host or external network dependencies.

## Required checks

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo clippy --workspace --all-targets --no-default-features -- -D warnings
cargo test --workspace --all-features
cargo test --workspace --no-default-features
```

Run `node tests/browser.cjs` when a change touches `web/`.
Target static `x86_64-unknown-linux-musl` builds for Linux releases.

## Documentation

Keep `README.md`, `FEATURES.md`, `OUTCOMES.md` and `docs/**` accurate to the code in the same change.
Write short active sentences with the result first.

## Outcomes first

[OUTCOMES.md](OUTCOMES.md) defines the product outcomes, constraints and acceptance criteria.
Design choices stay with the implementing engineer. Every outcome has automated tests that prove the behavior.
Report a vulnerability through [SECURITY.md](SECURITY.md), never in a public issue.
