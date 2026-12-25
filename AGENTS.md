# Corrosion agent rules

Entrypoint for coding agent sessions (`CLAUDE.md` symlinks here).

## Safety, SSH, and secrets

- Use local redacted counts or authorized SSH access to evaluate migrator hosts ([EVALUATION.md](EVALUATION.md)) and obtain approval before deploying or operating Corrosion ([docs/HOW-TO-USE.md](docs/HOW-TO-USE.md)).
- Run read-only host inspection over SSH when authorized. Obtain explicit operator approval before modifying live services, configs, proxy rules, or media files.
- Never commit, print, or log secrets: `.env` files, API keys, access tokens, cookies, passkey secrets, OIDC client secrets, passwords, or IPTV M3U, EPG, and stream URLs.
- Branch from `origin/main`. Keep diffs minimal and in scope.
- Keep all automated tests offline against synthetic fixtures and loopback mocks. Zero live host or external network dependencies in tests.

## Required checks

- Run `cargo fmt --all -- --check`.
- Run `cargo clippy --workspace --all-targets -- -D warnings` with both `--all-features` and `--no-default-features`.
- Run `cargo test --workspace` with both `--all-features` and `--no-default-features`.
- Run `node tests/browser.cjs` for any change touching `web/`.
- Target static `x86_64-unknown-linux-musl` binaries for Linux releases.

## Documentation

- Update affected user instructions, accepted outcomes, and contracts when behavior changes.
- Keep `README.md` human-facing. Keep all other documentation terse without generic boilerplate code blocks (include only minimal project-specific config, CLI, and proxy contracts).
- Default to no new internal prose: read code, callers, and tests; encode rules in code, tests, or config; keep goals, plans, and progress in GitHub issues or discussions; preserve user-facing safety, recovery, and consumer contracts for readers without source access.

## Outcomes and security

- Implement against [OUTCOMES.md](OUTCOMES.md) (outcomes, hard constraints, acceptance criteria). Keep internal design flexible; prove every outcome with automated tests.
- Follow [SECURITY.md](SECURITY.md) for vulnerabilities; never open a public issue.
