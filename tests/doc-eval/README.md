# Documentation evaluation harness

Scores project documentation (`*.md`, `docs/**/*.md`, `tests/ui-eval/README.md`) against domain-expert technical documentation practices and Rust source ground truth (`src/`, `Cargo.toml`). Strictly offline; zero external dependencies.

Outputs two independent scores:
- **Expert score / 100 (A–F):** Domain-expert human usability and code ground-truth parity. Pass: **≥ 85 / 100**, every category **≥ 75%**, and **A1 = 100%** (zero broken internal links/anchors).
- **Agent readiness / 20 (G):** Token efficiency, router/progressive disclosure, safety gates, executable verification commands, and zero image-trapped contracts. Pass: **≥ 16 / 20**.

## Execution

- Scorecard (working tree): `node tests/doc-eval/run.cjs`
- Compare working tree or a branch against `origin/main`: `node tests/doc-eval/run.cjs --compare origin/main`
- Evaluate a specific git ref: `node tests/doc-eval/run.cjs --ref origin/main`
- Fail with non-zero exit if gate fails: `node tests/doc-eval/run.cjs --strict`
- Pass/fail test suite: `node --test tests/doc-eval/doc.test.cjs` (set `DOC_EVAL_REF=origin/main` to test another ref)
- `--out <dir>`: override output directory (default `target/doc-eval`, git-ignored).

## Outputs

- `target/doc-eval/scorecard.md`: category scores, optional base-ref diff, per-check measurements, and prioritized gaps.
- `target/doc-eval/report.json`: machine-readable report (and `compare` snapshot when `--compare` is used).

## Coverage

| Category | Max | Checks |
|---|---:|---|
| A. Structural Integrity & Navigation | 15 | Broken links/anchors (`A1`), reachability from `README.md` (`A2`), scannability/prose walls (`A3`), role clarity & cross-doc duplication (`A4`). |
| B. Contract Precision & Code Ground Truth | 25 | `Config`/`live::Config`/`auth::Oidc` fields + defaults (`B1`), CLI subcommands (`B2`), `Cargo.toml` feature islands (`B3`), route & status parity (`B4`), quantitative precision (`B5`). |
| C. Invariants, Boundaries & Failure Modes | 20 | Non-goals (`C1`), system/security invariants (`C2`), failure modes & recovery (`C3`), verification & fault-model transparency (`C4`). |
| D. Codebase Orientation & Architecture Map | 15 | `src/` module map completeness (`D1`), persisted state/permissions/proxy contract (`D2`), telemetry JSONL & `/health` schema (`D3`). |
| E. Tone, Density & Hygiene | 10 | Zero hype/buzzwords (`E1`), peer-to-peer register (`E2`), fence/whitespace/secret hygiene (`E3`). |
| F. Expert Self-Sufficiency & Concrete Artifacts | 15 | Human-first quickstart without AI intermediary (`F1`), concrete JSON/CLI/proxy artifacts (`F2`), valid JSON schema blocks & repo paths (`F3`). |
| G. AI Agent Readiness *(separate)* | 20 | Compact `AGENTS.md`/`CLAUDE.md` router (`G1`), token-budget discipline & zero >25-line boilerplate blocks (`G2`), safety/approval/refusal gates (`G3`), exact verification commands (`G4`), zero image-trapped/ambiguous contracts (`G5`). |
