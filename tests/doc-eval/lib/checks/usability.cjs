// Category F: Expert Self-Sufficiency & Concrete Artifacts (F1–F3).
function checkF1(repo) {
  const readme = repo.docs.get("README.md");
  const howto = repo.docs.get("docs/HOW-TO-USE.md");
  const readmeText = readme?.content || "";
  const howtoText = howto?.content || "";
  const combined = `${readmeText}\n${howtoText}`;

  // Can a highly technical human install/build, configure, start, verify /health, and bootstrap auth
  // directly from README.md + docs/HOW-TO-USE.md without an AI agent or opening src/?
  const checks = [
    [
      "README provides direct human entry (not AI-agent-only action section)",
      readme ? (readme.headings.some((h) => !/ai agent/i.test(h.text)) || /##\s*(quick|install|build|run|usage|start)/i.test(readmeText)) : false,
    ],
    [
      "Direct build or install command block in README or HOW-TO-USE",
      [...(readme?.codeBlocks || []), ...(howto?.codeBlocks || [])].some((b) =>
        /(cargo build|corrosion\s+|curl\s+.*\/health|sha256sum)/i.test(b.content)
      ),
    ],
    [
      "Concrete JSON config structure shown (nested keys/types visible without reading src/)",
      [...(readme?.codeBlocks || []), ...(howto?.codeBlocks || [])].some((b) =>
        b.lang === "json" && /"listen"|"movies"|"state"/.test(b.content)
      ),
    ],
    [
      "Explicit start + /health verification sequence",
      /corrosion\s+[^\n]*(\.json|CONFIG)/.test(combined) && /\/health/.test(combined),
    ],
    [
      "Explicit first-admin passkey bootstrap path (setup-code -> /#setup)",
      /setup-code/.test(combined) && /\/#setup/.test(combined),
    ],
  ];

  const missing = checks.filter(([, ok]) => !ok).map(([l]) => l);
  return {
    fraction: (checks.length - missing.length) / checks.length,
    measured: { selfSufficiencySteps: `${checks.length - missing.length}/${checks.length}` },
    gaps: missing,
  };
}

function checkF2(repo) {
  const allBlocks = [];
  for (const doc of repo.docs.values()) {
    for (const b of doc.codeBlocks) allBlocks.push({ doc: doc.path, ...b });
  }

  const hasJsonConfig = allBlocks.some((b) =>
    (b.lang === "json" || b.lang === "jsonc") && /"movies"/.test(b.content) && /"state"/.test(b.content)
  );
  const hasCliBlock = allBlocks.some((b) =>
    /^(sh|bash|zsh|shell|console|)$/.test(b.lang) && /(?:^|\n)\s*(?:\$\s*)?(?:corrosion|cargo\s+(?:build|test|clippy)|curl\s+)/m.test(b.content)
  );
  const hasProxySnippet = allBlocks.some((b) =>
    /X-Corrosion-Public/.test(b.content) && /X-Real-IP/.test(b.content)
  );
  const toyBlocks = allBlocks.filter((b) =>
    /\b(foo|bar|baz)\b/i.test(b.content) && !/foobar/i.test(b.content) && b.lang !== "text"
  );

  const checks = [
    ["Minimal copy-pasteable JSON config artifact (showing exact nesting & types)", hasJsonConfig],
    ["Concrete CLI/build command block (corrosion / cargo)", hasCliBlock],
    ["Concrete reverse-proxy header snippet (X-Corrosion-Public + X-Real-IP)", hasProxySnippet],
    ["Zero toy foo/bar code examples", toyBlocks.length === 0],
  ];
  const missing = checks.filter(([, ok]) => !ok).map(([l]) => l);

  return {
    fraction: (checks.length - missing.length) / checks.length,
    measured: {
      totalCodeBlocks: allBlocks.length,
      artifacts: `${checks.length - missing.length}/${checks.length}`,
    },
    gaps: missing,
  };
}

function checkF3(repo) {
  const gt = repo.groundTruth;
  const validRootKeys = new Set(gt.configFields.map((f) => f.name));
  const validTunerKeys = new Set(gt.tunerFields.map((f) => f.name));
  const validOidcKeys = new Set(gt.oidcFields.map((f) => f.name));

  const jsonBlocks = [];
  const invalidJson = [];
  const schemaErrors = [];

  for (const doc of repo.docs.values()) {
    for (const b of doc.codeBlocks) {
      if (b.lang !== "json") continue;
      jsonBlocks.push({ doc: doc.path, startLine: b.startLine, content: b.content });
      let parsed;
      try {
        parsed = JSON.parse(b.content);
      } catch (e) {
        invalidJson.push(`${doc.path}:${b.startLine} invalid JSON (${e.message})`);
        continue;
      }
      // If it looks like a Corrosion Config file, validate every key against src/ Config structs (deny_unknown_fields).
      if (parsed && typeof parsed === "object" && !Array.isArray(parsed) && ("movies" in parsed || "api_key" in parsed || "tuner" in parsed)) {
        for (const k of Object.keys(parsed)) {
          if (!validRootKeys.has(k)) schemaErrors.push(`${doc.path}:${b.startLine} unknown root key '${k}'`);
        }
        if (parsed.tuner && typeof parsed.tuner === "object") {
          for (const k of Object.keys(parsed.tuner)) {
            if (!validTunerKeys.has(k)) schemaErrors.push(`${doc.path}:${b.startLine} unknown tuner key '${k}'`);
          }
        }
        if (parsed.oidc && typeof parsed.oidc === "object") {
          for (const k of Object.keys(parsed.oidc)) {
            if (!validOidcKeys.has(k)) schemaErrors.push(`${doc.path}:${b.startLine} unknown oidc key '${k}'`);
          }
        }
      }
    }
  }

  // Validate inline references to repo paths like `src/...`, `tests/...`, `scripts/...`, `web/...`, `docs/...`.
  const badPaths = [];
  const checkedPaths = new Set();
  for (const doc of repo.docs.values()) {
    for (const m of doc.proseOnly.matchAll(/`((?:src|tests|scripts|web|docs)\/[A-Za-z0-9._/-]+)`/g)) {
      const p = m[1].replace(/\/$/, "");
      if (p.includes("*") || p.includes("<") || p.includes("{")) continue;
      const key = `${doc.path}:${p}`;
      if (checkedPaths.has(key)) continue;
      checkedPaths.add(key);
      const ok = repo.exists(p) || repo.allFiles.some((f) => f.startsWith(`${p}/`));
      if (!ok) badPaths.push(`${doc.path} references missing repo path \`${p}\``);
    }
  }

  const gaps = [...invalidJson, ...schemaErrors, ...badPaths];
  if (jsonBlocks.length === 0) {
    gaps.push("Zero verifiable JSON config/payload blocks exist to validate against Rust Config schema");
  }

  const jsonScore = jsonBlocks.length === 0
    ? 0.3
    : Math.max(0, 1 - (invalidJson.length + schemaErrors.length) / jsonBlocks.length);
  const pathScore = checkedPaths.size === 0 ? 1 : Math.max(0, 1 - badPaths.length / checkedPaths.size);

  return {
    fraction: 0.55 * jsonScore + 0.45 * pathScore,
    measured: {
      jsonBlocks: jsonBlocks.length,
      invalidJson: invalidJson.length + schemaErrors.length,
      repoPathsChecked: checkedPaths.size,
      missingPaths: badPaths.length,
    },
    gaps: gaps.slice(0, 12),
  };
}

function usability(repo, results) {
  results.run("F1", () => checkF1(repo));
  results.run("F2", () => checkF2(repo));
  results.run("F3", () => checkF3(repo));
}

module.exports = { usability };
