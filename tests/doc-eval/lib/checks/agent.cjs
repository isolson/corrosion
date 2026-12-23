// Category G: AI Agent Readiness (G1–G5, 20 points, reported separately like ui-eval's Connect hub).
function checkG1(repo) {
  const agents = repo.docs.get("AGENTS.md");
  const claudeText = repo.readText("CLAUDE.md");
  const lines = agents ? agents.lines.length : 0;
  const linksScoped = agents
    ? agents.links.filter((l) => !/^https?:/i.test(l.target)).length
    : 0;

  const checks = [
    ["AGENTS.md exists", Boolean(agents)],
    ["AGENTS.md is concise (<= 150 lines)", Boolean(agents) && lines <= 150],
    ["CLAUDE.md present (symlink or import to AGENTS.md)", claudeText !== null],
    ["AGENTS.md routes to scoped docs (>= 3 internal links)", linksScoped >= 3],
  ];
  const missing = checks.filter(([, ok]) => !ok).map(([l]) => l);
  return {
    fraction: (checks.length - missing.length) / checks.length,
    measured: { agentsLines: lines, claudePresent: claudeText !== null ? "yes" : "no", routedDocs: linksScoped },
    gaps: missing,
  };
}

function checkG2(repo) {
  // Operational/agent docs should stay concise and free of bloated boilerplate scripts (> 25 lines per block).
  const opsDocs = [
    "AGENTS.md",
    "EVALUATION.md",
    "docs/HOW-TO-USE.md",
    "CONTRIBUTING.md",
    "SECURITY.md",
    "PRIVACY.md",
    "SUPPORT.md",
  ].filter((p) => repo.docs.has(p));

  const bloatedDocs = [];
  const bloatedBlocks = [];
  let totalOpsLines = 0;

  for (const p of opsDocs) {
    const doc = repo.docs.get(p);
    totalOpsLines += doc.lines.length;
    if (doc.lines.length > 120) {
      bloatedDocs.push(`${p} (${doc.lines.length} lines > 120)`);
    }
    for (const b of doc.codeBlocks) {
      const len = b.content.split(/\r?\n/).length;
      if (len > 25) {
        bloatedBlocks.push(`${p}:${b.startLine} (${len}-line code block > 25)`);
      }
    }
  }

  // Also check README.md isn't bloated with huge inline copy/paste prompts or tutorials (> 120 lines).
  const readme = repo.docs.get("README.md");
  if (readme && readme.lines.length > 120) {
    bloatedDocs.push(`README.md (${readme.lines.length} lines > 120)`);
  }

  const gaps = [...bloatedDocs, ...bloatedBlocks.slice(0, 6)];
  const docPenalty = bloatedDocs.length * 0.25;
  const blockPenalty = bloatedBlocks.length * 0.2;
  const fraction = Math.max(0, 1 - docPenalty - blockPenalty);

  return {
    fraction,
    measured: { opsLines: totalOpsLines, bloatedDocs: bloatedDocs.length, blocksOver25Lines: bloatedBlocks.length },
    gaps,
  };
}

function checkG3(repo) {
  const text = ["AGENTS.md", "EVALUATION.md", "docs/HOW-TO-USE.md", "CONTRIBUTING.md"]
    .filter((p) => repo.docs.has(p))
    .map((p) => repo.docs.get(p).content)
    .join("\n\n");

  const checks = [
    ["Explicit operator approval gate before mutating live host/services", /(approval|approve)[^\n]{0,80}(before|modifying|mutat|live)/i.test(text) || /mutation gate/i.test(text)],
    ["Explicit secret/credential non-logging rule", /never\s+(?:commit|print|log)[^\n]{0,100}secret/i.test(text)],
    ["Explicit offline-only automated test rule", /offline[^\n]{0,80}(synthetic|loopback|test)|zero live host/i.test(text)],
    ["Explicit anti-fabrication / 'unknown' honesty rule", /(never fabricate|mark unproven[^\n]{0,40}unknown|do not guess)/i.test(text)],
    ["Explicit read-only audit boundary before mutations", /read-only[^\n]{0,80}(inspect|audit|snapshot)/i.test(text)],
  ];
  const missing = checks.filter(([, ok]) => !ok).map(([l]) => l);
  return {
    fraction: (checks.length - missing.length) / checks.length,
    measured: { guardrails: `${checks.length - missing.length}/${checks.length}` },
    gaps: missing,
  };
}

function checkG4(repo) {
  const text = ["AGENTS.md", "CONTRIBUTING.md"]
    .filter((p) => repo.docs.has(p))
    .map((p) => repo.docs.get(p).content)
    .join("\n\n");

  const checks = [
    ["cargo fmt check command", /cargo fmt --all -- --check/.test(text)],
    ["cargo clippy with -D warnings", /cargo clippy[^\n]*-D warnings/.test(text)],
    ["cargo test across --all-features and --no-default-features", /cargo test/.test(text) && /--all-features/.test(text) && /--no-default-features/.test(text)],
    ["browser test command (node tests/browser.cjs)", /node tests\/browser\.cjs/.test(text)],
    ["secret scanner command (gitleaks)", /gitleaks/.test(text)],
  ];
  const missing = checks.filter(([, ok]) => !ok).map(([l]) => l);
  return {
    fraction: (checks.length - missing.length) / checks.length,
    measured: { verificationCmds: `${checks.length - missing.length}/${checks.length}` },
    gaps: missing,
  };
}

function checkG5(repo) {
  const readme = repo.docs.get("README.md")?.content || "";
  const howto = repo.docs.get("docs/HOW-TO-USE.md")?.content || "";
  const all = [...repo.docs.values()].map((d) => d.content).join("\n");

  const checks = [
    ["README metrics available as plain text (not raster-image-only)", /\b\d+(?:\.\d+)?\s*(?:MB|MiB)\b/.test(readme) && /\b\d+(?:\.\d+)?\s*ms\b/.test(readme)],
    ["JSON config schema/example present in plain text (prevents key hallucination)", repo.docs.get("docs/HOW-TO-USE.md")?.codeBlocks.some((b) => b.lang === "json" && /"movies"/.test(b.content)) || false],
    ["deny_unknown_fields strictness explicitly stated", /deny_unknown_fields|unknown\s+(?:config|json)?\s*(?:key|field)s?\s+(?:are\s+)?rejected/i.test(howto)],
    ["Exact telemetry field latency_ms stated verbatim", /\blatency_ms\b/.test(all)],
    ["All core defaults stated (127.0.0.1:8096, corrosion.db, 5000, 18000)", /127\.0\.0\.1:8096/.test(howto) && /corrosion\.db/.test(howto) && /\b5000\b/.test(howto) && /\b18000\b/.test(howto)],
  ];
  const missing = checks.filter(([, ok]) => !ok).map(([l]) => l);
  return {
    fraction: (checks.length - missing.length) / checks.length,
    measured: { unambiguousContracts: `${checks.length - missing.length}/${checks.length}` },
    gaps: missing,
  };
}

function agent(repo, results) {
  results.run("G1", () => checkG1(repo));
  results.run("G2", () => checkG2(repo));
  results.run("G3", () => checkG3(repo));
  results.run("G4", () => checkG4(repo));
  results.run("G5", () => checkG5(repo));
}

module.exports = { agent };
