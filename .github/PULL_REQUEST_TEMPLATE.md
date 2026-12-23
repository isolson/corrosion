<!-- Title: <Area>: <imperative change>. Example: Web: Keep tabs responsive while the library loads. -->

## Prompt

<!-- Safe summary of the request. No raw private text. -->

## Goal

<!-- Success condition. One sentence. -->

## Impact

<!-- User-visible difference, or "Internal" and the reason. -->

## Gap

<!-- Affected client and observed problem. Link the FEATURES.md row. -->

## Fix

## Non-goals

<!-- What this PR does not change. -->

## Tests

## QA and evidence

<!-- Commands run, with output. Before and after measurements for performance changes. Screenshots for `web/` changes, with private data removed. -->

## Affected builds, migration risk, rollback

## Checklist

- [ ] `cargo fmt --all -- --check`
- [ ] `cargo clippy --workspace --all-targets --all-features -- -D warnings`
- [ ] `cargo clippy --workspace --all-targets --no-default-features -- -D warnings`
- [ ] `cargo test --workspace` for the feature matrix in `CONTRIBUTING.md`
- [ ] Tests use only synthetic data, temporary directories and loopback mocks
- [ ] No secrets, tokens, provider URLs, personal hostnames or media titles in code, logs or screenshots
- [ ] `gitleaks git --redact` is clean
