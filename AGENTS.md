# Corrosion agent rules

Entrypoint for coding agent sessions (`CLAUDE.md` symlinks here).

## Safety, SSH, and secrets

- Assume the operator provides full SSH access to evaluate migrator hosts ([EVALUATION.md](EVALUATION.md)) and deploy/operate Corrosion ([docs/HOW-TO-USE.md](docs/HOW-TO-USE.md)).
- Run read-only host inspection over SSH when authorized. Obtain explicit operator approval before modifying live services, configs, proxy rules, or media files.
- Never commit, print, or log secrets: `.env` files, API keys, access tokens, cookies, passkey secrets, OIDC client secrets, passwords, or IPTV M3U, EPG, and stream URLs.
- Branch from `origin/main`. Keep diffs minimal and in scope.
- Keep all automated tests offline against synthetic fixtures and loopback mocks. Zero live host or external network dependencies in tests.

## Required checks

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo clippy --workspace --all-targets --no-default-features -- -D warnings
cargo test --workspace --all-features
cargo test --workspace --no-default-features
```

- Run `node tests/browser.cjs` for any change touching `web/`.
- Target static `x86_64-unknown-linux-musl` binaries for Linux releases.

## Documentation

- Update `README.md`, `EVALUATION.md`, `FEATURES.md`, `OUTCOMES.md`, and `docs/**` in the same change when code, config, or behavior changes.
- Keep `README.md` human-facing. Keep all other documentation terse, imperative, and written as agent instructions.

## Outcomes and security

- Implement against [OUTCOMES.md](OUTCOMES.md) (outcomes, hard constraints, acceptance criteria). Keep internal design flexible; prove every outcome with automated tests.
- Follow [SECURITY.md](SECURITY.md) for vulnerabilities; never open a public issue.
