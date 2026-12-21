// Category B: Contract Precision & Code Ground Truth (B1–B5).
function corpus(repo, paths = null) {
  const list = paths ? paths.filter((p) => repo.docs.has(p)) : repo.docPaths;
  return list.map((p) => repo.docs.get(p).content).join("\n\n");
}

function hasToken(text, token) {
  const esc = token.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  return new RegExp(`(?<![A-Za-z0-9_])${esc}(?![A-Za-z0-9_])`).test(text);
}

function checkB1(repo) {
  const gt = repo.groundTruth;
  const configDoc = corpus(repo, ["docs/HOW-TO-USE.md", "FEATURES.md", "README.md", "ARCHITECTURE.md"]);
  const allFields = [
    ...gt.configFields.map((f) => ({ scope: "root", ...f })),
    ...gt.tunerFields.map((f) => ({ scope: "tuner", ...f })),
    ...gt.oidcFields.map((f) => ({ scope: "oidc", ...f })),
  ];

  const missingFields = allFields.filter((f) => !hasToken(configDoc, f.name)).map((f) => `${f.scope}.${f.name}`);

  // Check explicit defaults & strict validation rules present in src/main.rs and src/live.rs.
  const defaultChecks = [
    ["listen default (127.0.0.1:8096)", /127\.0\.0\.1:8096/.test(configDoc)],
    ["state default (corrosion.db)", /corrosion\.db/.test(configDoc)],
    ["origin default (https://tv.example.com)", /https:\/\/tv\.example\.com/.test(configDoc)],
    ["tuner.deadline_ms default (5000)", /\b5000\b/.test(configDoc)],
    ["tuner.idle_ms default (18000)", /\b18000\b/.test(configDoc)],
    ["tuner.slots default (1)", /slots[^.\n]{0,80}(default[^.\n]{0,15}\b1\b|\b1\.\.=16\b|"slots"\s*:\s*\d+)/i.test(configDoc)],
    ["tuner.allow_http_stream_redirects default (false)", /allow_http_stream_redirects[^.\n]{0,80}false/i.test(configDoc)],
    ["unknown config keys rejected (deny_unknown_fields)", /deny_unknown_fields|unknown\s+(config|json)?\s*(key|field)s?\s+(are\s+)?rejected/i.test(configDoc)],
    ["api_key runtime minimum (24 chars)", /\b24\b[^.\n]{0,40}(char|byte|api_key)|api_key[^.\n]{0,40}\b24\b/i.test(configDoc)],
  ];
  const missingDefaults = defaultChecks.filter(([, ok]) => !ok).map(([label]) => label);

  const fieldScore = allFields.length ? (allFields.length - missingFields.length) / allFields.length : 1;
  const defaultScore = (defaultChecks.length - missingDefaults.length) / defaultChecks.length;

  const gaps = [];
  if (missingFields.length) gaps.push(`Undocumented Config fields from src/: ${missingFields.join(", ")}`);
  if (missingDefaults.length) gaps.push(`Undocumented code defaults / schema constraints: ${missingDefaults.join("; ")}`);

  return {
    fraction: 0.55 * fieldScore + 0.45 * defaultScore,
    measured: {
      configFields: `${allFields.length - missingFields.length}/${allFields.length}`,
      defaultsDocumented: `${defaultChecks.length - missingDefaults.length}/${defaultChecks.length}`,
    },
    gaps,
  };
}

function checkB2(repo) {
  const { commands } = repo.groundTruth.cli;
  const text = corpus(repo, ["docs/HOW-TO-USE.md", "FEATURES.md", "README.md", "OUTCOMES.md"]);

  const missingCmds = commands.filter((c) => !hasToken(text, c));
  const detailChecks = [
    ["positional CONFIG argument", /corrosion\s+[^\n]*CONFIG|corrosion\s+"?\$HOME[^\n]*\.json/i.test(text)],
    ["setup-code refuses when listening", /setup-code[^\n]{0,140}(refus|offline|stopped|listen)/i.test(text)],
    ["import-metadata optional METADATA_DIR", /import-metadata[^\n]{0,120}METADATA_DIR/i.test(text)],
    ["WAL non-empty -wal refusal", /(?:-wal[^\n]{0,80}(?:refus|empty|checkpoint)|(?:refus|empty|checkpoint)[^\n]{0,80}-wal)/i.test(text)],
    ["disabled island CLI rejection", /(compiled without|without an island|absent island)[^\n]{0,100}(reject|fail)/i.test(text)],
  ];
  const missingDetails = detailChecks.filter(([, ok]) => !ok).map(([l]) => l);

  const cmdScore = commands.length ? (commands.length - missingCmds.length) / commands.length : 1;
  const detailScore = (detailChecks.length - missingDetails.length) / detailChecks.length;

  const gaps = [];
  if (missingCmds.length) gaps.push(`Undocumented CLI subcommands: ${missingCmds.join(", ")}`);
  if (missingDetails.length) gaps.push(`Missing CLI contract details: ${missingDetails.join("; ")}`);

  return {
    fraction: 0.5 * cmdScore + 0.5 * detailScore,
    measured: {
      subcommands: `${commands.length - missingCmds.length}/${commands.length}`,
      details: `${detailChecks.length - missingDetails.length}/${detailChecks.length}`,
    },
    gaps,
  };
}

function checkB3(repo) {
  const islands = repo.groundTruth.features.filter((f) => f !== "default");
  const requiredDocs = ["README.md", "FEATURES.md", "docs/HOW-TO-USE.md"];
  const missing = [];
  let totalChecks = 0;
  let passed = 0;

  for (const docPath of requiredDocs) {
    const doc = repo.docs.get(docPath);
    const txt = doc ? doc.content : "";
    for (const feat of islands) {
      totalChecks++;
      if (hasToken(txt, feat)) passed++;
      else missing.push(`${docPath} omits feature '${feat}'`);
    }
  }

  // Check compile-out / runtime-disable contract in FEATURES.md or docs/HOW-TO-USE.md.
  const combined = corpus(repo, ["FEATURES.md", "docs/HOW-TO-USE.md"]);
  totalChecks += 2;
  if (/--no-default-features/.test(combined)) passed++;
  else missing.push("Missing --no-default-features build guidance");
  if (/404/.test(combined) && /(reject|compiled without|disabled)/i.test(combined)) passed++;
  else missing.push("Missing inactive-feature 404 / compile-out rejection semantics");

  return {
    fraction: totalChecks ? passed / totalChecks : 1,
    measured: { islands: islands.join(", "), checksPassed: `${passed}/${totalChecks}` },
    gaps: missing,
  };
}

function checkB4(repo) {
  const src = repo.groundTruth.allSourceText;
  const allDocs = corpus(repo);

  // Extract explicit HTTP API route citations like `GET /health` or `POST /account/tuner` from docs.
  // Skip routes explicitly marked rejected, provisional, or JSON path notation (e.g. /Sessions[].UserName).
  const citedRoutes = new Set();
  for (const doc of repo.docs.values()) {
    for (const line of doc.lines) {
      if (/\bprovisional\b|until endpoint exists/i.test(line)) continue;
      for (const m of line.matchAll(/`(?:(?:GET|POST|PUT|DELETE|HEAD)(?:\/(?:GET|POST|HEAD|DELETE))?\s+)?(\/(?:health|auth|account|LiveTv|LiveStreams|QuickConnect|Users|Items|Shows|Movies|Videos|Sessions|System|Library|Search|Genres|DisplayPreferences|UserViews|UserItems|SyncPlay|MediaSegments|SpecialFeatures|LocalTrailers|ThemeSongs|ThemeMedia|AdditionalParts)[^`\s?]*)`/g)) {
        const route = m[1];
        if (route.includes("[") || route.includes("]")) continue;
        // Skip routes explicitly documented as rejected/non-existent (e.g., reject POST /auth/password, reject VOD HLS routes).
        const idx = m.index || 0;
        const ctx = line.slice(Math.max(0, idx - 40), Math.min(line.length, idx + m[0].length + 40));
        if (/\b(reject|404\/405|never expose|removed)\b/i.test(ctx)) continue;
        citedRoutes.add(route);
      }
    }
  }

  // Verify each cited route's literal path segments appear in src/.
  const phantom = [];
  for (const route of citedRoutes) {
    // Strip placeholders like {id}, {code}, *, {Primary,Backdrop,...}.
    const segments = route
      .split("/")
      .filter(Boolean)
      .filter((s) => !s.includes("{") && !s.includes("*") && !s.startsWith("..."));
    // Every literal segment should appear as a Rust string literal in src/.
    const missingSeg = segments.find((seg) => !src.includes(`"${seg}"`) && !src.includes(`/${seg}`));
    if (missingSeg) phantom.push(`${route} (segment "${missingSeg}" not found in src/)`);
  }

  // Verify core status & error contracts are documented.
  const contracts = [
    ["NoCompatibleStream", /NoCompatibleStream/.test(allDocs)],
    ["206 byte ranges", /\b206\b/.test(allDocs)],
    ["304 ETag revalidation", /\b304\b/.test(allDocs)],
    ["401 anonymous image tag mismatch", /\b401\b/.test(allDocs)],
    ["403 Live TV cap/denial", /\b403\b/.test(allDocs)],
    ["404 disabled feature / hidden title", /\b404\b/.test(allDocs)],
  ];
  const missingContracts = contracts.filter(([, ok]) => !ok).map(([l]) => l);

  const routeScore = citedRoutes.size ? Math.max(0, 1 - phantom.length / citedRoutes.size) : 0.5;
  const contractScore = (contracts.length - missingContracts.length) / contracts.length;

  const gaps = [];
  if (phantom.length) gaps.push(`Cited routes not matched in src/: ${phantom.slice(0, 8).join("; ")}`);
  if (missingContracts.length) gaps.push(`Undocumented HTTP status/error contracts: ${missingContracts.join(", ")}`);

  return {
    fraction: 0.6 * routeScore + 0.4 * contractScore,
    measured: {
      citedRoutes: citedRoutes.size,
      unmatchedRoutes: phantom.length,
      contracts: `${contracts.length - missingContracts.length}/${contracts.length}`,
    },
    gaps,
  };
}

function checkB5(repo) {
  const readme = repo.docs.get("README.md")?.content || "";
  const features = repo.docs.get("FEATURES.md")?.content || "";
  const howto = repo.docs.get("docs/HOW-TO-USE.md")?.content || "";
  const combined = `${readme}\n${features}\n${howto}`;

  const gaps = [];

  // 1. Check README headline claims have text-backed concrete numbers (not image-only).
  const readmeChecks = [
    ["binary size in text (MB/MiB/bytes)", /\b\d+(?:\.\d+)?\s*(?:MB|MiB|bytes)\b/i.test(readme)],
    ["startup latency or idle memory in text (ms/MiB)", /\b\d+(?:\.\d+)?\s*(?:ms|MiB)\b/.test(readme)],
    ["LOC / code reduction backed by concrete LOC count in README", /\b\d{1,3},\d{3}\b/.test(readme) || !/over\s+95%|95\.\d+%/i.test(readme)],
  ];
  const missingReadmeMetrics = readmeChecks.filter(([, ok]) => !ok).map(([l]) => l);
  if (missingReadmeMetrics.length) {
    gaps.push(`README.md lacks text-backed quantitative proof: ${missingReadmeMetrics.join("; ")}`);
  }

  // 2. Check quantitative limits/TTLs carry explicit units across core reference docs.
  const quantChecks = [
    ["memory/cache bounds (MiB/GiB)", /\b\d+\s*(?:MiB|GiB)\b/.test(combined)],
    ["time bounds/TTLs (ms/s/m/h/d)", /\b\d+\s*(?:ms|s|m|h|d|days?|hours?|minutes?)\b/i.test(combined)],
    ["rate/slot/attempt bounds", /\b(?:1\.\.=16|5 attempts|10 previews|128 active)\b/i.test(combined)],
  ];
  const missingQuant = quantChecks.filter(([, ok]) => !ok).map(([l]) => l);
  if (missingQuant.length) gaps.push(`Missing quantified operational limits: ${missingQuant.join("; ")}`);

  const rScore = (readmeChecks.length - missingReadmeMetrics.length) / readmeChecks.length;
  const qScore = (quantChecks.length - missingQuant.length) / quantChecks.length;

  return {
    fraction: 0.6 * rScore + 0.4 * qScore,
    measured: {
      readmeMetrics: `${readmeChecks.length - missingReadmeMetrics.length}/${readmeChecks.length}`,
      quantLimits: `${quantChecks.length - missingQuant.length}/${quantChecks.length}`,
    },
    gaps,
  };
}

function truth(repo, results) {
  results.run("B1", () => checkB1(repo));
  results.run("B2", () => checkB2(repo));
  results.run("B3", () => checkB3(repo));
  results.run("B4", () => checkB4(repo));
  results.run("B5", () => checkB5(repo));
}

module.exports = { truth };
