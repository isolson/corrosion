// Category C: Invariants, Boundaries & Failure Modes (C1–C4).
function corpus(repo, paths = null) {
  const list = paths ? paths.filter((p) => repo.docs.has(p)) : repo.docPaths;
  return list.map((p) => repo.docs.get(p).content).join("\n\n");
}

function scoreChecklist(checks) {
  const missing = checks.filter(([, ok]) => !ok).map(([label]) => label);
  return {
    fraction: checks.length ? (checks.length - missing.length) / checks.length : 1,
    passed: checks.length - missing.length,
    total: checks.length,
    missing,
  };
}

function checkC1(repo) {
  const readme = repo.docs.get("README.md")?.content || "";
  const features = repo.docs.get("FEATURES.md")?.content || "";
  const outcomes = repo.docs.get("OUTCOMES.md")?.content || "";

  const r = scoreChecklist([
    ["README explicitly states left-out / non-transcoding boundary", /(left out|never transcodes|zero.*transcod)/i.test(readme)],
    ["README states fallback (remux off-peak or side-by-side Jellyfin)", /(remux|beside|side by side)/i.test(readme)],
    ["FEATURES has dedicated Out of scope / What stays out section", /^##\s+.*(out of scope|what stays out|non-goals)/im.test(features)],
    ["OUTCOMES has explicit Non-goals section", /^###?\s+.*non-goals/im.test(outcomes)],
    ["Concrete client/codec boundary (browser vs native TV decode limits)", /(?:AC-3|HEVC|MKV)[\s\S]{0,260}(?:browser|TV|native)|(?:browser|TV|native)[\s\S]{0,260}(?:AC-3|HEVC|MKV)/i.test(`${readme}\n${features}`)],
  ]);

  return {
    fraction: r.fraction,
    measured: { criteria: `${r.passed}/${r.total}` },
    gaps: r.missing.map((m) => `Missing non-goal/boundary signal: ${m}`),
  };
}

function checkC2(repo) {
  const text = corpus(repo, ["SECURITY.md", "FEATURES.md", "OUTCOMES.md", "PRIVACY.md", "docs/HOW-TO-USE.md"]);
  const r = scoreChecklist([
    ["Passkey-only browser auth (no web password login)", /passkeys?[^\n]{0,80}only|never expose web password|web UI has no password login|no web password/i.test(text)],
    ["Parental rating cap hides missing/unrated + strictest hierarchy", /(unrated|missing)[\s\S]{0,180}(strictest|maximum score)/i.test(text)],
    ["Filesystem safety (O_NOFOLLOW + read-only media + no symlinks)", /O_NOFOLLOW/i.test(text)],
    ["Image decode resource bounds (64 MiB / 8192 px / 4 permits)", /64\s*MiB/.test(text) && /8192/.test(text)],
    ["SSRF DNS-per-hop & public-unicast logo fetch guard", /SSRF/i.test(text) && /public unicast/i.test(text)],
    ["Live TV bounded in-memory ring buffer (zero temp files)", /(ring buffer|bounded)[^\n]{0,120}(zero temp|no temp|in memory)/i.test(text)],
    ["Self-hosted / zero third-party telemetry invariant", /(zero|no|never|do not add)[^\n]{0,100}(analytics|tracking|central server)/i.test(text)],
  ]);

  return {
    fraction: r.fraction,
    measured: { invariants: `${r.passed}/${r.total}` },
    gaps: r.missing.map((m) => `Missing documented invariant: ${m}`),
  };
}

function checkC3(repo) {
  const text = corpus(repo);
  const support = repo.docs.get("SUPPORT.md")?.content || "";
  const r = scoreChecklist([
    ["Incompatible playback error shape (NoCompatibleStream + empty MediaSources)", /NoCompatibleStream/.test(text) && /MediaSources/.test(text)],
    ["Invalid XMLTV preserves last valid guide", /XMLTV[^\n]{0,140}(preserv|never wipe|intact)/i.test(text)],
    ["Live TV fault/recovery modes (reconnect, lease eviction, slot limits)", /(reconnect|evict)[\s\S]{0,200}(lease|slot|upstream)/i.test(text)],
    ["Tailscale serve footgun (omits X-Corrosion-Public / X-Real-IP)", /tailscale serve/i.test(text) && /X-Corrosion-Public/.test(text)],
    ["WAL snapshot refusal for non-empty -wal", /-wal/i.test(text) && /(refus|empty)/i.test(text)],
    ["Rollback / side-by-side recovery procedure", /(rollback|point.*back)/i.test(text) && /Jellyfin/i.test(text)],
    ["Actionable operator diagnostic triage in SUPPORT.md (logs/ffprobe/proxy headers)", /(requests\.jsonl|ffprobe|X-Corrosion-Public|state\.json)/i.test(support)],
  ]);

  return {
    fraction: r.fraction,
    measured: { failureModes: `${r.passed}/${r.total}` },
    gaps: r.missing.map((m) => `Missing failure mode / recovery coverage: ${m}`),
  };
}

function checkC4(repo) {
  const text = corpus(repo);
  const r = scoreChecklist([
    ["Automated Rust test layer documented (synthetic/offline/fault-injection)", /fault/i.test(text) && /synthetic/i.test(text)],
    ["Automated browser/UI test layer documented (tests/browser.cjs, tests/ui-eval)", /tests\/browser\.cjs/.test(text) && /tests\/ui-eval/.test(text)],
    ["Explicit gap: physical hardware / native TV apps not covered by automated tests", /(physical hardware|not covered by automated|none of these tests certify hardware)/i.test(text)],
    ["Exact offline reproduction commands (cargo test, clippy, fmt, feature matrix)", /cargo test/.test(text) && /cargo clippy/.test(text) && /--no-default-features/.test(text)],
    ["Measurement reproduction procedure linked (scripts/measure.py)", /scripts\/measure\.py/.test(text)],
  ]);

  return {
    fraction: r.fraction,
    measured: { verificationSignals: `${r.passed}/${r.total}` },
    gaps: r.missing.map((m) => `Missing verification transparency: ${m}`),
  };
}

function boundaries(repo, results) {
  results.run("C1", () => checkC1(repo));
  results.run("C2", () => checkC2(repo));
  results.run("C3", () => checkC3(repo));
  results.run("C4", () => checkC4(repo));
}

module.exports = { boundaries };
