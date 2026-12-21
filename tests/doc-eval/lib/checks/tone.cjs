// Category E: Tone, Density & Hygiene (E1–E3).
const BUZZWORDS = [
  /\bcutting[- ]edge\b/i,
  /\bstate[- ]of[- ]the[- ]art\b/i,
  /\brevolutionary\b/i,
  /\bgame[- ]?changer\b/i,
  /\bparadigm[- ]shifting\b/i,
  /\bnext[- ]generation\b/i,
  /\bworld[- ]class\b/i,
  /\bseamlessly\b/i,
  /\beffortlessly\b/i,
  /\bblazing(?:ly)?\s+fast\b/i,
  /\bin today'?s\s+(?:fast[- ]paced|modern|digital)\b/i,
  /\bunlock(?:s|ing)?\s+the\s+power\b/i,
];

const PATRONIZING = [
  /\bsimply\s+(?:run|copy|paste|edit|install|open|add|set|click)\b/i,
  /\bjust\s+(?:run|copy|paste|edit|install|open|click)\b/i,
  /\beasy\s+to\s+use\b/i,
  /\bin\s+this\s+tutorial\b/i,
  /\bwelcome\s+to\s+the\b/i,
  /\bwhat\s+is\s+(?:http|rest|json|tls|https|ssh|sql|sqlite)\b/i,
];

const SECRET_PATTERNS = [
  { name: "GitHub PAT", re: /\bgh[pousr]_[A-Za-z0-9]{20,}\b/ },
  { name: "AWS access key", re: /\bAKIA[0-9A-Z]{16}\b/ },
  { name: "Private key block", re: /-----BEGIN (?:RSA |EC |OPENSSH )?PRIVATE KEY-----/ },
  { name: "Non-example bearer/token secret", re: /X-Emby-Token:\s*(?!<|\$|YOUR|EXAMPLE|REPLACE|dummy|test)[A-Za-z0-9_-]{24,}/i },
];

function checkE1(repo) {
  const hits = [];
  for (const doc of repo.docs.values()) {
    const lines = doc.proseOnly.split(/\r?\n/);
    for (let i = 0; i < lines.length; i++) {
      for (const re of BUZZWORDS) {
        const m = lines[i].match(re);
        if (m) hits.push(`${doc.path}:${i + 1} hype/fluff term "${m[0]}"`);
      }
    }
  }
  const fraction = hits.length === 0 ? 1 : Math.max(0, 1 - hits.length * 0.25);
  return {
    fraction,
    measured: { buzzwordHits: hits.length },
    gaps: hits.slice(0, 10),
  };
}

function checkE2(repo) {
  const hits = [];
  for (const doc of repo.docs.values()) {
    const lines = doc.proseOnly.split(/\r?\n/);
    for (let i = 0; i < lines.length; i++) {
      for (const re of PATRONIZING) {
        const m = lines[i].match(re);
        if (m) hits.push(`${doc.path}:${i + 1} novice/patronizing phrasing "${m[0]}"`);
      }
    }
  }
  const fraction = hits.length === 0 ? 1 : Math.max(0, 1 - hits.length * 0.25);
  return {
    fraction,
    measured: { patronizingHits: hits.length },
    gaps: hits.slice(0, 10),
  };
}

function checkE3(repo) {
  const gaps = [];
  let unclosed = 0;
  let trailingWs = 0;
  let secretHits = 0;

  for (const doc of repo.docs.values()) {
    if (doc.unclosedFence) {
      unclosed++;
      gaps.push(`${doc.path}: unclosed fenced code block`);
    }
    doc.lines.forEach((line, idx) => {
      // Allow two trailing spaces only if intentional line break? Prefer zero trailing whitespace (matches git diff --check).
      if (/[ \t]+$/.test(line)) {
        trailingWs++;
        if (trailingWs <= 5) gaps.push(`${doc.path}:${idx + 1}: trailing whitespace`);
      }
      for (const sp of SECRET_PATTERNS) {
        if (sp.re.test(line)) {
          secretHits++;
          gaps.push(`${doc.path}:${idx + 1}: potential secret pattern (${sp.name})`);
        }
      }
    });
  }

  const allText = [...repo.docs.values()].map((d) => d.content).join("\n");
  const hasRedactionPolicy = /never\s+(?:print|commit|log)[^\n]{0,80}secret/i.test(allText)
    && /redaction/i.test(allText);
  if (!hasRedactionPolicy) gaps.push("Missing explicit secret redaction policy");

  let score = 1;
  if (secretHits > 0) score = 0;
  else {
    if (unclosed > 0) score -= 0.4;
    if (trailingWs > 0) score -= Math.min(0.3, trailingWs * 0.1);
    if (!hasRedactionPolicy) score -= 0.3;
  }

  return {
    fraction: Math.max(0, score),
    measured: { unclosedFences: unclosed, trailingWsLines: trailingWs, secretHits, redactionPolicy: hasRedactionPolicy ? "yes" : "no" },
    gaps,
  };
}

function tone(repo, results) {
  results.run("E1", () => checkE1(repo));
  results.run("E2", () => checkE2(repo));
  results.run("E3", () => checkE3(repo));
}

module.exports = { tone };
