// Documentation evaluation rubric for highly technical, high-domain-knowledge audiences.
// 100 points across A–F (20 checks). Pass gate: >= 85 total, every category >= 75%, A1 (links) = 100%.
// Each check: [id, max, title, target].
const RUBRIC = [
  {
    key: "structure",
    name: "Structural Integrity & Navigation",
    checks: [
      ["A1", 5, "Zero broken internal links and anchors", "100% of relative Markdown/HTML links, image paths, and #heading anchors resolve cleanly"],
      ["A2", 3, "Doc graph reachability", "all root and docs/ Markdown files reachable within <= 2 hops from README.md; key references linked"],
      ["A3", 4, "Scannable high-density structure", "no prose walls (> 120 words uninterrupted outside tables/lists/code); structured blocks >= 60% of content"],
      ["A4", 3, "Role clarity and low duplication", "every doc declares purpose/scope in first 3 lines; cross-doc exact sentence duplication <= 5%"],
    ],
  },
  {
    key: "truth",
    name: "Contract Precision & Code Ground Truth",
    checks: [
      ["B1", 7, "Config schema, types and defaults parity", "100% of Config, live::Config and auth::Oidc fields documented with code defaults, deny_unknown_fields and api_key minimum"],
      ["B2", 5, "CLI subcommand and argument parity", "every subcommand and positional argument from src/main.rs documented with refusal/failure behavior"],
      ["B3", 5, "Cargo feature island parity", "all Cargo.toml features documented in README, FEATURES and HOW-TO-USE with compile-out rejection behavior"],
      ["B4", 4, "API route and status/error contract parity", "routes cited in docs exist in src/; key status/error contracts (206, 304, 401, 403, 404, NoCompatibleStream) documented"],
      ["B5", 4, "Quantitative precision and grounded claims", "limits/TTLs carry explicit units; README headline metrics (footprint, reduction %, latency, memory) have text-backed numbers"],
    ],
  },
  {
    key: "boundaries",
    name: "Invariants, Boundaries & Failure Modes",
    checks: [
      ["C1", 5, "Explicit non-goals and 'when not to use'", "README, FEATURES and OUTCOMES state concrete exclusions and side-by-side/fallback thresholds"],
      ["C2", 5, "System and security invariants", "explicit normative invariants for passkey-only auth, parental caps, O_NOFOLLOW/0600, SSRF guards, bounded memory"],
      ["C3", 5, "Failure modes, partial-failure state and recovery", "documents how failures behave (stale guide preservation, NoCompatibleStream, tailscale serve footgun, WAL refusal, rollback, triage)"],
      ["C4", 5, "Verification and fault-model transparency", "maps automated offline coverage vs unverified physical hardware and gives exact local reproduction commands"],
    ],
  },
  {
    key: "orient",
    name: "Codebase Orientation & Architecture Map",
    checks: [
      ["D1", 6, "Source module map completeness", "every production module in src/ (plus build.rs, web/) mapped with responsibility and boundary constraints"],
      ["D2", 5, "On-disk state, permissions and proxy contract", "documents state.json, .library, .meta, thumb-cache, artwork, 0600/0700 modes, X-Corrosion-Public, X-Real-IP, __Host-session"],
      ["D3", 4, "Operational and telemetry schema", "documents exact stderr requests.jsonl fields (time, method, route, client, device, version, status, bytes, latency_ms, reason) and /health payload"],
    ],
  },
  {
    key: "tone",
    name: "Tone, Density & Hygiene",
    checks: [
      ["E1", 4, "Zero marketing fluff and direct technical lead-in", "zero hype/buzzword filler; opening lines state concrete technical scope immediately"],
      ["E2", 3, "Peer-to-peer register", "zero novice hand-holding ('simply', 'just click', 'easy to use', 'what is HTTP/REST')"],
      ["E3", 3, "Hygiene and secret safety", "balanced code fences, clean trailing whitespace, zero leaked secret patterns, explicit redaction rules"],
    ],
  },
  {
    key: "usability",
    name: "Expert Self-Sufficiency & Concrete Artifacts",
    checks: [
      ["F1", 5, "Human-first self-sufficient quickstart", "a technical human can install/build, configure, launch, verify /health and bootstrap auth without an AI agent or reading src/"],
      ["F2", 5, "Production-grade concrete artifacts", "includes copy-pasteable minimal JSON config example, concrete CLI invocations and proxy directive snippet (zero foo/bar toys)"],
      ["F3", 5, "Verifiable examples and repo-path validity", "every JSON code block parses and uses only valid Config keys; referenced repo scripts/paths exist"],
    ],
  },
  {
    key: "agent",
    name: "AI Agent Readiness (reported separately)",
    separate: true,
    checks: [
      ["G1", 4, "Compact root agent router", "AGENTS.md <= 150 lines, CLAUDE.md present, routes to >= 3 scoped docs"],
      ["G2", 4, "Token-budget discipline & zero boilerplate bloat", "operational docs <= 120 lines each; zero generic code blocks > 25 lines"],
      ["G3", 4, "Explicit safety gates and refusal triggers", "operator approval gate, zero-secret logging, offline test rule, anti-fabrication 'unknown', read-only audit boundary"],
      ["G4", 4, "Exact machine-executable verification commands", "cargo fmt, cargo clippy -D warnings, cargo test feature matrix, node tests/browser.cjs, gitleaks"],
      ["G5", 4, "Zero image-trapped or prose-ambiguous contracts", "plain-text README metrics, valid JSON config shape, deny_unknown_fields, latency_ms, exact defaults"],
    ],
  },
];

module.exports = { RUBRIC };
