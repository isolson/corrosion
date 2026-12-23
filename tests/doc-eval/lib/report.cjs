// Scorecard accumulator and Markdown/JSON report writer (mirrors tests/ui-eval/lib/report.cjs).
const fs = require("node:fs");
const path = require("node:path");
const { RUBRIC } = require("./rubric.cjs");

class Results {
  constructor() {
    this.map = new Map();
  }
  set(id, fraction, measured = {}, gaps = []) {
    this.map.set(id, {
      fraction: Math.max(0, Math.min(1, +fraction || 0)),
      measured,
      gaps: gaps.filter(Boolean),
    });
  }
  run(id, fn) {
    try {
      const r = fn();
      if (r) this.set(id, r.fraction, r.measured, r.gaps);
    } catch (e) {
      const msg = String(e.message || e).replace(/\s+/g, " ").slice(0, 300);
      this.set(id, 0, { error: msg }, [`${id}: check crashed (${msg})`]);
    }
  }
  build(meta) {
    const categories = RUBRIC.map((c) => {
      const checks = c.checks.map(([id, max, title, target]) => {
        const r = this.map.get(id) || { fraction: 0, measured: {}, gaps: [`${id}: not evaluated`] };
        return {
          id,
          title,
          target,
          max,
          fraction: +r.fraction.toFixed(4),
          points: +(r.fraction * max).toFixed(2),
          measured: r.measured,
          gaps: r.gaps,
        };
      });
      const max = checks.reduce((a, b) => a + b.max, 0);
      const points = +checks.reduce((a, b) => a + b.points, 0).toFixed(2);
      const pct = +((points / max) * 100).toFixed(1);
      return { key: c.key, name: c.name, max, points, pct, separate: !!c.separate, checks };
    });
    const core = categories.filter((c) => !c.separate);
    const total = +core.reduce((a, b) => a + b.points, 0).toFixed(1);
    const agentCat = categories.find((c) => c.separate);
    const gaps = categories
      .flatMap((c) => c.checks.map((k) => ({ ...k, category: c.name, separate: c.separate, lost: +(k.max - k.points).toFixed(2) })))
      .filter((k) => k.lost > 0.01)
      .sort((a, b) => (a.separate !== b.separate ? (a.separate ? 1 : -1) : b.lost - a.lost));
    const a1 = core[0].checks.find((k) => k.id === "A1");
    const passed = total >= 85 && core.every((c) => c.pct >= 75) && a1 && a1.fraction === 1;
    const agentPassed = agentCat ? agentCat.points >= 16 : true;
    return {
      ...meta,
      score: total,
      max: 100,
      passed,
      agent: agentCat ? { points: agentCat.points, max: agentCat.max, pct: agentCat.pct, passed: agentPassed } : null,
      categories,
      gaps,
    };
  }
}

function fmt(v) {
  if (typeof v === "number") return Number.isInteger(v) ? String(v) : v.toFixed(2).replace(/\.?0+$/, "");
  if (Array.isArray(v)) return v.length ? v.map(fmt).join(", ") : "none";
  return String(v);
}

function signed(n) {
  const r = +n.toFixed(2);
  return r > 0 ? `+${r}` : String(r);
}

function markdown(r, base = null) {
  const lines = [];
  const head = `# Corrosion Documentation Scorecard`;
  const agentStr = r.agent
    ? ` · Agent readiness: **${r.agent.points} / ${r.agent.max}** (${r.agent.passed ? "PASS" : "FAIL"}${base?.agent ? `, ${signed(r.agent.points - base.agent.points)} vs \`${base.ref}\`` : ""})`
    : "";
  const sub = base
    ? `**Expert score: ${r.score} / 100** (${signed(r.score - base.score)} vs \`${base.ref}\` ${base.score}/100, **${r.passed ? "PASS" : "FAIL"}**)${agentStr} · \`${r.ref}\` (${r.commit}) · ${r.docCount} docs`
    : `**Expert score: ${r.score} / 100** (**${r.passed ? "PASS" : "FAIL"}**)${agentStr} · \`${r.ref}\` (${r.commit}) · ${r.docCount} docs`;
  lines.push(head, "", sub, "");

  if (base) {
    lines.push(`| Category | ${base.ref} | ${r.ref} | Delta | Max |`, `|---|---:|---:|---:|---:|`);
    for (let i = 0; i < r.categories.length; i++) {
      const c = r.categories[i];
      const b = base.categories[i];
      lines.push(`| ${c.name} | ${b.points} (${b.pct}%) | ${c.points} (${c.pct}%) | ${signed(c.points - b.points)} | ${c.max} |`);
    }
  } else {
    lines.push(`| Category | Points | % | Max |`, `|---|---:|---:|---:|`);
    for (const c of r.categories) lines.push(`| ${c.name} | ${c.points} | ${c.pct}% | ${c.max} |`);
  }

  lines.push("", "## Checks", "");
  if (base) {
    lines.push(`| Id | Check | ${base.ref} | ${r.ref} | Delta | Measured (${r.ref}) |`, `|---|---|---:|---:|---:|---|`);
    const baseChecks = new Map(base.categories.flatMap((c) => c.checks.map((k) => [k.id, k])));
    for (const c of r.categories) {
      for (const k of c.checks) {
        const bk = baseChecks.get(k.id);
        const m = Object.entries(k.measured).map(([a, b]) => `${a}=${fmt(b)}`).join("; ");
        lines.push(`| ${k.id} | ${k.title} | ${bk.points}/${k.max} | ${k.points}/${k.max} | ${signed(k.points - bk.points)} | ${m.replace(/\|/g, "\\|")} |`);
      }
    }
  } else {
    lines.push(`| Id | Check | Points | Measured | Target |`, `|---|---|---:|---|---|`);
    for (const c of r.categories) {
      for (const k of c.checks) {
        const m = Object.entries(k.measured).map(([a, b]) => `${a}=${fmt(b)}`).join("; ");
        lines.push(`| ${k.id} | ${k.title} | ${k.points}/${k.max} | ${m.replace(/\|/g, "\\|")} | ${k.target.replace(/\|/g, "\\|")} |`);
      }
    }
  }

  lines.push("", "## Prioritized gaps", "");
  if (r.gaps.length === 0) {
    lines.push("- None.");
  } else {
    for (const g of r.gaps) {
      lines.push(`- **${g.id} ${g.title}** (−${g.lost}) — ${g.category}`);
      for (const d of g.gaps) lines.push(`  - ${d}`);
    }
  }

  return lines.join("\n") + "\n";
}

function write(dir, report, base = null) {
  fs.mkdirSync(dir, { recursive: true });
  fs.writeFileSync(path.join(dir, "report.json"), JSON.stringify(base ? { report, compare: base } : report, null, 2));
  fs.writeFileSync(path.join(dir, "scorecard.md"), markdown(report, base));
}

module.exports = { Results, markdown, write, signed };
