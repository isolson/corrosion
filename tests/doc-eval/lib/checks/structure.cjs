// Category A: Structural Integrity & Navigation (A1–A4).
const path = require("node:path");

function resolveLink(repo, fromPath, rawTarget) {
  const clean = rawTarget.replace(/^<|>$/g, "").trim();
  if (!clean || /^(https?:|mailto:|tel:|data:|#?$)/i.test(clean)) return { external: true };
  const hashIdx = clean.indexOf("#");
  const filePart = hashIdx >= 0 ? clean.slice(0, hashIdx) : clean;
  const anchor = hashIdx >= 0 ? decodeURIComponent(clean.slice(hashIdx + 1)) : "";

  let resolved;
  if (!filePart) {
    resolved = fromPath;
  } else {
    const baseDir = path.posix.dirname(fromPath);
    resolved = path.posix.normalize(baseDir === "." ? filePart : path.posix.join(baseDir, filePart));
  }
  const cleanPath = resolved.replace(/\/$/, "");
  const fileExists = repo.exists(cleanPath) || repo.allFiles.some((f) => f.startsWith(`${cleanPath}/`));
  if (!fileExists) {
    return { external: false, ok: false, reason: `missing target '${cleanPath}'`, resolved: cleanPath, anchor };
  }
  if (anchor && repo.docs.has(cleanPath)) {
    const targetDoc = repo.docs.get(cleanPath);
    if (!targetDoc.slugSet.has(anchor)) {
      return {
        external: false,
        ok: false,
        reason: `missing heading anchor '#${anchor}' in ${cleanPath}`,
        resolved: cleanPath,
        anchor,
      };
    }
  }
  return { external: false, ok: true, resolved: cleanPath, anchor };
}

function checkA1(repo) {
  let total = 0;
  const broken = [];
  for (const doc of repo.docs.values()) {
    for (const link of doc.links) {
      const r = resolveLink(repo, doc.path, link.target);
      if (r.external) continue;
      total++;
      if (!r.ok) broken.push(`${doc.path}:${link.line} -> ${link.target} (${r.reason})`);
    }
  }
  const fraction = total === 0 ? 1 : Math.max(0, 1 - broken.length / Math.max(1, Math.min(total, 10)));
  return {
    fraction: broken.length === 0 ? 1 : fraction,
    measured: { internalLinks: total, broken: broken.length },
    gaps: broken.slice(0, 12),
  };
}

function checkA2(repo) {
  // Build directed graph among docs starting from README.md.
  const adj = new Map();
  for (const p of repo.docPaths) adj.set(p, new Set());
  for (const doc of repo.docs.values()) {
    for (const link of doc.links) {
      const r = resolveLink(repo, doc.path, link.target);
      if (!r.external && r.ok && repo.docs.has(r.resolved)) {
        adj.get(doc.path).add(r.resolved);
      }
    }
  }

  // BFS from README.md (and include AGENTS.md as a parallel coding-agent entrypoint, but check reachability from README.md for human experts).
  const dist = new Map();
  if (repo.docs.has("README.md")) {
    dist.set("README.md", 0);
    const q = ["README.md"];
    while (q.length) {
      const cur = q.shift();
      const d = dist.get(cur);
      for (const nxt of adj.get(cur) || []) {
        if (!dist.has(nxt)) {
          dist.set(nxt, d + 1);
          q.push(nxt);
        }
      }
    }
  }

  // Core human/expert docs that should be reachable from README.md (<= 2 hops).
  const tracked = repo.docPaths.filter((p) => p !== "AGENTS.md");
  const unreachable = tracked.filter((p) => !dist.has(p));
  const deep = tracked.filter((p) => dist.has(p) && dist.get(p) > 2);

  const gaps = [];
  if (unreachable.length) gaps.push(`Unreachable from README.md: ${unreachable.join(", ")}`);
  if (deep.length) gaps.push(`More than 2 hops from README.md: ${deep.map((p) => `${p} (${dist.get(p)} hops)`).join(", ")}`);

  const okCount = tracked.length - unreachable.length - deep.length * 0.5;
  const fraction = tracked.length ? Math.max(0, okCount / tracked.length) : 1;
  return {
    fraction,
    measured: { trackedDocs: tracked.length, unreachable: unreachable.length, over2Hops: deep.length },
    gaps,
  };
}

function checkA3(repo) {
  const walls = [];
  let totalStructured = 0;
  let totalContent = 0;

  for (const doc of repo.docs.values()) {
    totalStructured += doc.structuredLines;
    totalContent += doc.structuredLines + doc.proseLines;
    for (const p of doc.paragraphs) {
      if (p.words > 120) {
        walls.push(`${doc.path}:${p.line} has ${p.words}-word uninterrupted prose paragraph (> 120 words)`);
      }
    }
  }

  const structuredPct = totalContent ? Math.round((totalStructured / totalContent) * 100) : 100;
  const gaps = [...walls.slice(0, 8)];
  if (structuredPct < 60) {
    gaps.push(`Structured content ratio is ${structuredPct}% (target >= 60% via headings, tables, lists, code)`);
  }

  const wallScore = walls.length === 0 ? 1 : Math.max(0, 1 - walls.length * 0.25);
  const ratioScore = structuredPct >= 60 ? 1 : structuredPct / 60;
  return {
    fraction: 0.6 * wallScore + 0.4 * ratioScore,
    measured: { proseWalls: walls.length, structuredPct: `${structuredPct}%` },
    gaps,
  };
}

function checkA4(repo) {
  const missingLead = [];
  for (const doc of repo.docs.values()) {
    const firstNonEmpty = doc.lines.filter((l) => l.trim()).slice(0, 4).join(" ");
    const hasHeading = doc.headings.length > 0 || /<p\b|<h1\b/i.test(firstNonEmpty);
    const hasScope = firstNonEmpty.length >= 30;
    if (!hasHeading || !hasScope) missingLead.push(doc.path);
  }

  // Detect exact duplicate long sentences (>= 12 words) across distinct docs.
  const sentenceMap = new Map();
  let totalSentences = 0;
  for (const doc of repo.docs.values()) {
    const clean = doc.proseOnly
      .replace(/^\|.*$/gm, " ") // ignore table rows
      .replace(/\[([^\]]+)\]\([^)]*\)/g, "$1")
      .replace(/[`*_#>]/g, " ");
    const sentences = clean.split(/(?<=[.!?])\s+|\n+/);
    const seenInDoc = new Set();
    for (const raw of sentences) {
      const norm = raw.toLowerCase().replace(/\s+/g, " ").trim();
      const words = norm.split(" ").filter(Boolean);
      if (words.length < 12) continue;
      if (seenInDoc.has(norm)) continue;
      seenInDoc.add(norm);
      totalSentences++;
      if (!sentenceMap.has(norm)) sentenceMap.set(norm, []);
      sentenceMap.get(norm).push(doc.path);
    }
  }

  const duplicates = [];
  for (const [sent, files] of sentenceMap.entries()) {
    if (files.length > 1) {
      duplicates.push(`"${sent.slice(0, 80)}..." repeated in ${files.join(", ")}`);
    }
  }
  const dupPct = totalSentences ? +((duplicates.length / totalSentences) * 100).toFixed(1) : 0;

  const gaps = [];
  if (missingLead.length) gaps.push(`Docs missing clear opening scope: ${missingLead.join(", ")}`);
  if (dupPct > 5) gaps.push(`Cross-doc exact sentence duplication ${dupPct}% (> 5%): ${duplicates.slice(0, 3).join(" | ")}`);

  const leadScore = repo.docPaths.length ? 1 - missingLead.length / repo.docPaths.length : 1;
  const dupScore = dupPct <= 5 ? 1 : Math.max(0, 1 - (dupPct - 5) / 15);
  return {
    fraction: 0.4 * leadScore + 0.6 * dupScore,
    measured: { missingLead: missingLead.length, duplicateSentences: duplicates.length, dupPct: `${dupPct}%` },
    gaps,
  };
}

function structure(repo, results) {
  results.run("A1", () => checkA1(repo));
  results.run("A2", () => checkA2(repo));
  results.run("A3", () => checkA3(repo));
  results.run("A4", () => checkA4(repo));
}

module.exports = { structure };
