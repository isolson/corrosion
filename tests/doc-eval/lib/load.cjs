// Offline loader for repo docs and Rust source ground truth (working tree or any git ref).
const fs = require("node:fs");
const path = require("node:path");
const { execFileSync } = require("node:child_process");

const ROOT = path.resolve(__dirname, "../../..");

function git(args, cwd = ROOT) {
  return execFileSync("git", args, { cwd, encoding: "utf8", maxBuffer: 20 * 1024 * 1024 });
}

// GitHub-compatible heading slugifier (handles duplicate headings with -1, -2).
function slugify(heading, seen) {
  const plain = heading
    .replace(/`([^`]*)`/g, "$1")
    .replace(/\[([^\]]+)\]\([^)]*\)/g, "$1")
    .replace(/<[^>]+>/g, "")
    .replace(/[*_~]/g, "")
    .trim()
    .toLowerCase()
    // Keep ASCII word chars, spaces, hyphens, and basic Latin letters/digits.
    .replace(/[^\p{L}\p{N}\s-]/gu, "")
    .replace(/\s+/g, "-");
  const count = seen.get(plain) || 0;
  seen.set(plain, count + 1);
  return count === 0 ? plain : `${plain}-${count}`;
}

function parseMarkdown(relPath, content) {
  const lines = content.split(/\r?\n/);
  const headings = [];
  const slugSet = new Set();
  const slugCounts = new Map();
  const codeBlocks = [];
  const links = [];
  const paragraphs = [];

  let inFence = false;
  let fenceChar = "";
  let fenceLen = 0;
  let fenceLang = "";
  let fenceStart = 0;
  let fenceBuf = [];
  let unclosedFence = false;

  let paraLines = [];
  let paraStart = 0;
  let structuredLines = 0;
  let proseLines = 0;

  const flushPara = () => {
    if (paraLines.length > 0) {
      const text = paraLines.join(" ").trim();
      const words = text ? text.split(/\s+/).length : 0;
      paragraphs.push({ line: paraStart, text, words });
      paraLines = [];
    }
  };

  for (let i = 0; i < lines.length; i++) {
    const line = lines[i];
    const lineNo = i + 1;

    const fenceMatch = line.match(/^ {0,3}(`{3,}|~{3,})(.*)$/);
    if (!inFence && fenceMatch) {
      flushPara();
      inFence = true;
      fenceChar = fenceMatch[1][0];
      fenceLen = fenceMatch[1].length;
      fenceLang = fenceMatch[2].trim().split(/\s+/)[0].toLowerCase();
      fenceStart = lineNo;
      fenceBuf = [];
      structuredLines++;
      continue;
    }
    if (inFence) {
      structuredLines++;
      const closeRe = new RegExp(`^ {0,3}${fenceChar}{${fenceLen},}\\s*$`);
      if (closeRe.test(line)) {
        codeBlocks.push({
          lang: fenceLang,
          startLine: fenceStart,
          endLine: lineNo,
          content: fenceBuf.join("\n"),
        });
        inFence = false;
      } else {
        fenceBuf.push(line);
      }
      continue;
    }

    const trimmed = line.trim();
    if (!trimmed) {
      flushPara();
      continue;
    }

    // Heading
    const hMatch = line.match(/^(#{1,6})\s+(.+?)\s*#*\s*$/);
    if (hMatch) {
      flushPara();
      const slug = slugify(hMatch[2], slugCounts);
      headings.push({ level: hMatch[1].length, text: hMatch[2], slug, line: lineNo });
      slugSet.add(slug);
      structuredLines++;
    } else if (/^[-*_]{3,}\s*$/.test(trimmed)) {
      flushPara();
      structuredLines++;
    } else if (/^\|/.test(trimmed) || /^>/.test(trimmed) || /^\s*([-*+]|\d+\.)\s+/.test(line)) {
      flushPara();
      structuredLines++;
    } else if (/^<(p|h[1-6]|div|details|summary|img|table|tr|td|th)\b/i.test(trimmed)) {
      flushPara();
      structuredLines++;
    } else {
      if (paraLines.length === 0) paraStart = lineNo;
      paraLines.push(trimmed);
      proseLines++;
    }

    // Extract Markdown links (outside inline code spans).
    const noInlineCode = line.replace(/`[^`]*`/g, "");
    const mdLinkRe = /(!?)\[([^\]]*)\]\(([^)\s]+)(?:\s+"[^"]*")?\)/g;
    let m;
    while ((m = mdLinkRe.exec(noInlineCode)) !== null) {
      links.push({ kind: m[1] ? "image" : "md", text: m[2], target: m[3], line: lineNo });
    }
    // Extract HTML href/src attributes.
    const htmlLinkRe = /<(?:a|img)\b[^>]*?\b(href|src)="([^"]+)"/gi;
    while ((m = htmlLinkRe.exec(noInlineCode)) !== null) {
      links.push({ kind: m[1].toLowerCase() === "src" ? "image" : "html", text: "", target: m[2], line: lineNo });
    }
  }
  flushPara();
  if (inFence) unclosedFence = true;

  // Non-code text for prose analysis.
  const proseText = [];
  let skip = false;
  let sc = "";
  let sl = 0;
  for (const line of lines) {
    const fm = line.match(/^ {0,3}(`{3,}|~{3,})/);
    if (!skip && fm) { skip = true; sc = fm[1][0]; sl = fm[1].length; continue; }
    if (skip) {
      if (new RegExp(`^ {0,3}${sc}{${sl},}\\s*$`).test(line)) skip = false;
      continue;
    }
    proseText.push(line);
  }

  return {
    path: relPath,
    content,
    lines,
    proseOnly: proseText.join("\n"),
    headings,
    slugSet,
    codeBlocks,
    links,
    paragraphs,
    structuredLines,
    proseLines,
    unclosedFence,
  };
}

// Parse Rust struct fields from a named struct definition.
function extractRustStructFields(src, structName) {
  const re = new RegExp(`(?:pub\\s+)?struct\\s+${structName}\\s*\\{([\\s\\S]*?)\\n\\}`, "m");
  const m = src.match(re);
  if (!m) return [];
  const fields = [];
  const seen = new Set();
  for (const line of m[1].split(/\r?\n/)) {
    const t = line.trim();
    if (!t || t.startsWith("//") || t.startsWith("#[")) continue;
    const fm = t.match(/^(?:pub(?:\([^)]*\))?\s+)?([a-zA-Z_][a-zA-Z0-9_]*)\s*:\s*([^,]+),?/);
    if (fm && !fm[1].startsWith("_") && !seen.has(fm[1])) {
      seen.add(fm[1]);
      fields.push({ name: fm[1], type: fm[2].trim() });
    }
  }
  return fields;
}

function extractRustDefaults(src) {
  const defaults = {};
  const m = src.match(/impl\s+Default\s+for\s+Config\s*\{[\s\S]*?Self\s*\{([\s\S]*?)\n\s*\}/m);
  if (!m) return defaults;
  for (const line of m[1].split(/\r?\n/)) {
    const fm = line.trim().match(/^([a-z_]+)\s*:\s*(.+?),?$/);
    if (fm) defaults[fm[1]] = fm[2].trim();
  }
  return defaults;
}

function extractCargoFeatures(cargoToml) {
  const m = cargoToml.match(/\[features\]([\s\S]*?)(?:\n\[|$)/);
  if (!m) return [];
  const features = [];
  for (const line of m[1].split(/\r?\n/)) {
    const fm = line.trim().match(/^([a-zA-Z0-9_-]+)\s*=/);
    if (fm) features.push(fm[1]);
  }
  return features;
}

function extractCliSubcommands(mainRs) {
  const usageMatch = mainRs.match(/usage:\s*corrosion\s+([^\n"]+)/);
  const usage = usageMatch ? usageMatch[1] : "";
  const cmds = new Set();
  for (const m of mainRs.matchAll(/Some\("([a-z][a-z0-9-]+)"\)/g)) {
    if (["setup-code", "import", "import-metadata"].includes(m[1])) cmds.add(m[1]);
  }
  for (const token of ["setup-code", "import", "import-metadata"]) {
    if (usage.includes(token)) cmds.add(token);
  }
  return { usage, commands: [...cmds].sort() };
}

function extractTelemetryFields(mainRs) {
  const fields = new Set();
  const block = mainRs.match(/fn\s+telemetry\b[\s\S]*?struct\s+Event[\s\S]*?\n\}/m)
    || mainRs.match(/"time"\s*:\s*chrono[\s\S]{0,600}/m);
  if (block) {
    for (const m of block[0].matchAll(/"([a-z_]+)"\s*:/g)) fields.add(m[1]);
  }
  for (const m of mainRs.matchAll(/\.0\["([a-z_]+)"\]\s*=/g)) fields.add(m[1]);
  // Check status and reason assignments in main.rs.
  if (mainRs.includes('["status"]')) fields.add("status");
  if (mainRs.includes('["reason"]')) fields.add("reason");
  return [...fields].sort();
}

function loadRepo(ref = null) {
  let allFiles = [];
  const cache = new Map();

  if (ref) {
    const out = git(["ls-tree", "-r", "--name-only", ref]);
    allFiles = out.split(/\r?\n/).filter(Boolean);
  } else {
    const out = git(["ls-files", "--cached", "--others", "--exclude-standard"]);
    allFiles = out.split(/\r?\n/).filter((f) => f && fs.existsSync(path.join(ROOT, f)));
  }

  const fileSet = new Set(allFiles);

  const readText = (relPath) => {
    if (cache.has(relPath)) return cache.get(relPath);
    if (!fileSet.has(relPath)) return null;
    const text = ref
      ? git(["show", `${ref}:${relPath}`])
      : fs.readFileSync(path.join(ROOT, relPath), "utf8");
    cache.set(relPath, text);
    return text;
  };

  const exists = (relPath) => fileSet.has(relPath);

  // Scope: project documentation (root *.md, docs/**/*.md, tests/**/README.md), excluding .github templates and target/.
  const docPaths = allFiles
    .filter((f) => f.endsWith(".md"))
    .filter((f) => !f.startsWith(".github/") && !f.startsWith("target/") && !f.startsWith("tests/doc-eval/"))
    .filter((f) => f !== "CLAUDE.md") // symlink to AGENTS.md
    .sort();

  const docs = new Map();
  for (const p of docPaths) {
    const content = readText(p);
    if (content !== null) docs.set(p, parseMarkdown(p, content));
  }

  // Extract Rust source ground truth.
  const mainRs = readText("src/main.rs") || "";
  const liveRs = readText("src/live.rs") || "";
  const authRs = readText("src/auth.rs") || "";
  const libraryRs = readText("src/library.rs") || "";
  const cargoToml = readText("Cargo.toml") || "";

  const srcModules = allFiles
    .filter((f) => f.startsWith("src/") && f.endsWith(".rs"))
    .filter((f) => f !== "src/tests.rs" && !f.startsWith("src/tests/"))
    .sort();

  // Top-level production modules (e.g. src/main.rs, src/auth.rs, src/container.rs, ...).
  const topModules = srcModules.filter((f) => f.split("/").length === 2);

  const apiKeyMinMatch = mainRs.match(/api_key\.len\(\)\s*>=\s*(\d+)/);
  const listenDefaultMatch = mainRs.match(/fn\s+listen_addr[\s\S]*?"([^"]+:\d+)"/);
  const originDefaultMatch = mainRs.match(/cfg\.origin\s*=\s*"([^"]+)"/);
  const stateDefaultMatch = mainRs.match(/cfg\.state\s*=\s*"([^"]+)"/);

  const groundTruth = {
    configFields: extractRustStructFields(mainRs, "Config"),
    tunerFields: extractRustStructFields(liveRs, "Config"),
    oidcFields: extractRustStructFields(authRs, "Oidc"),
    denyUnknownFields: mainRs.includes("deny_unknown_fields") && liveRs.includes("deny_unknown_fields"),
    defaults: {
      listen: listenDefaultMatch ? listenDefaultMatch[1] : null,
      origin: originDefaultMatch ? originDefaultMatch[1] : null,
      state: stateDefaultMatch ? stateDefaultMatch[1] : null,
      api_key_min: apiKeyMinMatch ? Number(apiKeyMinMatch[1]) : null,
      tuner: extractRustDefaults(liveRs),
    },
    cli: extractCliSubcommands(mainRs),
    features: extractCargoFeatures(cargoToml),
    telemetryFields: extractTelemetryFields(mainRs),
    srcModules,
    topModules,
    allSourceText: [mainRs, authRs, libraryRs, liveRs, readText("src/import.rs") || "", readText("src/search.rs") || "", readText("src/container.rs") || ""].join("\n"),
  };

  let commit = "working-tree";
  try {
    commit = git(["rev-parse", "--short", ref || "HEAD"]).trim();
    if (!ref) {
      const dirty = git(["status", "--porcelain"]).trim();
      if (dirty) commit += "-dirty";
    }
  } catch {}

  return { ref: ref || "working-tree", commit, allFiles, fileSet, exists, readText, docs, docPaths, groundTruth };
}

module.exports = { ROOT, loadRepo, slugify, parseMarkdown };
