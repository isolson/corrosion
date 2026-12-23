// Category D: Codebase Orientation & Architecture Map (D1–D3).
function corpus(repo, paths = null) {
  const list = paths ? paths.filter((p) => repo.docs.has(p)) : repo.docPaths;
  return list.map((p) => repo.docs.get(p).content).join("\n\n");
}

function checkD1(repo) {
  // Check whether every top-level production Rust module + build.rs + web/ is mapped in architecture/contributing docs.
  const archDocs = corpus(repo, ["ARCHITECTURE.md", "CONTRIBUTING.md", "OUTCOMES.md", "AGENTS.md"]);
  const expected = [...repo.groundTruth.topModules, "build.rs", "web/"];
  const missing = expected.filter((m) => !archDocs.includes(m));

  const hasDedicatedArch = repo.docs.has("ARCHITECTURE.md") || /##\s+.*(module boundaries|boundaries clear|architecture)/i.test(archDocs);
  const hasConcurrencyOrDataFlow = /(release locks before|blocking scans off async|data flow|request flow)/i.test(archDocs);

  const gaps = [];
  if (missing.length) gaps.push(`Production modules omitted from codebase map: ${missing.join(", ")}`);
  if (!hasDedicatedArch) gaps.push("No dedicated ARCHITECTURE.md or Module boundaries section");
  if (!hasConcurrencyOrDataFlow) gaps.push("Missing concurrency / locking / async boundary rules");

  const modScore = expected.length ? (expected.length - missing.length) / expected.length : 1;
  const bonus = (hasDedicatedArch ? 0.5 : 0) + (hasConcurrencyOrDataFlow ? 0.5 : 0);

  return {
    fraction: 0.75 * modScore + 0.25 * bonus,
    measured: {
      modulesMapped: `${expected.length - missing.length}/${expected.length}`,
      dedicatedMap: hasDedicatedArch ? "yes" : "no",
    },
    gaps,
  };
}

function checkD2(repo) {
  const text = corpus(repo, ["docs/HOW-TO-USE.md", "SECURITY.md", "FEATURES.md", "PRIVACY.md"]);
  const items = [
    ["state.json", /state\.json(?![.\w])/.test(text)],
    ["state.json.library", /state\.json\.library/.test(text)],
    ["state.json.meta", /state\.json\.meta|<state>\.meta/.test(text)],
    ["thumb-cache directory", /thumb-cache/.test(text)],
    ["artwork directory", /\bartwork\/?/.test(text)],
    ["file permissions (0600 and 0700)", /0600/.test(text) && /0700/.test(text)],
    ["X-Corrosion-Public header contract", /X-Corrosion-Public/.test(text)],
    ["X-Real-IP loopback trust boundary", /X-Real-IP/.test(text)],
    ["__Host-session cookie flags & TTL", /__Host-session/.test(text) && /HttpOnly/.test(text) && /SameSite=Lax/.test(text)],
  ];
  const missing = items.filter(([, ok]) => !ok).map(([l]) => l);
  return {
    fraction: (items.length - missing.length) / items.length,
    measured: { boundaryItems: `${items.length - missing.length}/${items.length}` },
    gaps: missing.map((m) => `Missing state/proxy boundary specification: ${m}`),
  };
}

function checkD3(repo) {
  const text = corpus(repo, ["docs/HOW-TO-USE.md", "FEATURES.md", "OUTCOMES.md", "SUPPORT.md"]);
  const gtFields = repo.groundTruth.telemetryFields; // e.g., bytes, client, device, latency_ms, method, reason, route, status, time, version
  const missingFields = gtFields.filter((f) => !new RegExp(`\\b${f}\\b`).test(text));

  const extra = [
    ["exact /health JSON payload shape", /\{"healthy"\s*:\s*true\s*,\s*"scanning"\s*:\s*(true|false)\}/.test(text)],
    ["requests.jsonl stderr output path", /stderr/i.test(text) && /JSONL/i.test(text)],
    ["proxy access-log disable rationale (LiveStreamId)", /LiveStreamId/.test(text) && /access log/i.test(text)],
  ];
  const missingExtra = extra.filter(([, ok]) => !ok).map(([l]) => l);

  const fScore = gtFields.length ? (gtFields.length - missingFields.length) / gtFields.length : 1;
  const eScore = (extra.length - missingExtra.length) / extra.length;

  const gaps = [];
  if (missingFields.length) gaps.push(`Exact telemetry JSONL field names from src/main.rs not documented verbatim: ${missingFields.join(", ")}`);
  if (missingExtra.length) gaps.push(`Missing operational/observability contract: ${missingExtra.join("; ")}`);

  return {
    fraction: 0.6 * fScore + 0.4 * eScore,
    measured: {
      telemetryFields: `${gtFields.length - missingFields.length}/${gtFields.length}`,
      opsContracts: `${extra.length - missingExtra.length}/${extra.length}`,
    },
    gaps,
  };
}

function orient(repo, results) {
  results.run("D1", () => checkD1(repo));
  results.run("D2", () => checkD2(repo));
  results.run("D3", () => checkD3(repo));
}

module.exports = { orient };
