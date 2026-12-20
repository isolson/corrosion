const fs = require("node:fs");
const path = require("node:path");
const { RUBRIC } = require("./rubric.cjs");

class Results {
  constructor() {
    this.map = new Map();
    this.shots = [];
  }
  // fraction in [0,1]; measured: object of numbers/strings; gaps: string[] diagnostics;
  // pending: the check could not run because the feature it measures does not exist yet.
  set(id, fraction, measured = {}, gaps = [], pending = false) {
    const prev = this.map.get(id);
    const entry = { fraction: Math.max(0, Math.min(1, +fraction || 0)), measured, gaps: gaps.filter(Boolean), pending: !!pending };
    // Merge across viewports: keep the lowest score, union measurements.
    if (prev) {
      entry.fraction = Math.min(prev.fraction, entry.fraction);
      entry.measured = { ...prev.measured, ...measured };
      entry.gaps = [...new Set([...prev.gaps, ...entry.gaps])];
      entry.pending = prev.pending && entry.pending;
    }
    this.map.set(id, entry);
  }
  shot(label, file, settle = {}) {
    this.shots.push({ label, file, ...settle });
  }
  // Run a check, recording an exception as a zero with a diagnostic.
  async run(id, fn) {
    try {
      const r = await fn();
      if (r) this.set(id, r.fraction, r.measured, r.gaps, r.pending);
    } catch (e) {
      const msg = String(e.message || e).replace(/\s+/g, " ").slice(0, 300);
      this.set(id, 0, { error: msg }, [`${id}: check could not run (${msg})`]);
    }
  }
  build(meta) {
    const categories = RUBRIC.map((c) => {
      const checks = c.checks.map(([id, max, title, target]) => {
        const r = this.map.get(id) || { fraction: 0, measured: {}, gaps: [`${id}: not measured`], pending: false };
        return { id, title, target, max, points: +(r.fraction * max).toFixed(2), measured: r.measured, gaps: r.gaps, pending: r.pending };
      });
      const max = checks.reduce((a, b) => a + b.max, 0);
      const points = +checks.reduce((a, b) => a + b.points, 0).toFixed(2);
      const pending = checks.filter((k) => k.pending).length;
      return { key: c.key, name: c.name, max, points, separate: !!c.separate, pending, checks };
    });
    const core = categories.filter((c) => !c.separate);
    const total = +core.reduce((a, b) => a + b.points, 0).toFixed(1);
    const gaps = categories
      .flatMap((c) => c.checks.map((k) => ({ ...k, category: c.name, separate: c.separate, lost: +(k.max - k.points).toFixed(2) })))
      .filter((k) => k.lost > 0.01)
      .sort((a, b) => (a.separate !== b.separate ? (a.separate ? 1 : -1) : b.lost - a.lost));
    const connect = categories.find((c) => c.separate);
    return {
      ...meta,
      score: total,
      max: 100,
      connect: connect && { points: connect.points, max: connect.max, pending: connect.pending, of: connect.checks.length, status: connect.pending === connect.checks.length ? "pending" : connect.pending ? "partial" : "measured" },
      categories,
      gaps,
      screenshots: this.shots,
    };
  }
}

function fmt(v) {
  if (typeof v === "number") return Number.isInteger(v) ? String(v) : v.toFixed(3).replace(/\.?0+$/, "");
  if (Array.isArray(v)) return v.map(fmt).join(", ");
  return String(v);
}
function connectLine(r) {
  if (!r.connect) return "";
  const c = r.connect;
  const note = c.status === "pending" ? "pending: the hub is not implemented; not counted in the core score" : c.status === "partial" ? `${c.pending} of ${c.of} checks pending; not counted in the core score` : "measured; not counted in the core score";
  return `Connect a TV hub: ${c.points} / ${c.max} (${note})`;
}
function markdown(r) {
  const lines = [];
  lines.push(`# Corrosion Web UI scorecard`, ``, `**Core score: ${r.score} / 100**  ·  ${connectLine(r)}  ·  ${r.commit} · ${r.date} · ${r.headed ? "headed" : "headless"} Chromium at ${r.framesPerSecond} frames/s`, ``);
  if (r.framesPerSecond < 40) lines.push(`> Frame telemetry ran below 40 frames/s. Frame-count thresholds were scaled to the measured rate; run with \`--headed\` for frame-accurate physics numbers.`, ``);
  lines.push(`| Category | Points | Max |`, `|---|---:|---:|`);
  for (const c of r.categories) lines.push(`| ${c.name} | ${c.points}${c.pending ? ` (${c.pending} pending)` : ""} | ${c.max} |`);
  lines.push(``, `## Checks`, ``, `| Id | Check | Points | Measured | Target |`, `|---|---|---:|---|---|`);
  for (const c of r.categories)
    for (const k of c.checks) {
      const m = Object.entries(k.measured).map(([a, b]) => `${a}=${fmt(b)}`).join("; ");
      lines.push(`| ${k.id} | ${k.title} | ${k.pending ? "pending" : `${k.points}/${k.max}`} | ${m.replace(/\|/g, "\\|")} | ${k.target.replace(/\|/g, "\\|")} |`);
    }
  lines.push(``, `## Prioritized gaps`, ``);
  for (const g of r.gaps) {
    lines.push(`- **${g.id} ${g.title}** (−${g.lost}${g.pending ? ", pending" : ""}) — ${g.category}`);
    for (const d of g.gaps) lines.push(`  - ${d}`);
  }
  lines.push(``, `## Screenshots`, ``, `Settled captures waited for running animations, view transitions and in-viewport image decodes to finish; "held" captures are deliberate mid-state shots (a pressed button).`, ``);
  for (const s of r.screenshots) lines.push(`- ${s.label}: \`${s.file}\` (${s.held ? "held" : s.settled ? `settled in ${s.waitedMs}ms` : `NOT settled after ${s.waitedMs}ms`})`);
  return lines.join("\n") + "\n";
}
function write(dir, r) {
  fs.mkdirSync(dir, { recursive: true });
  fs.writeFileSync(path.join(dir, "report.json"), JSON.stringify(r, null, 2));
  fs.writeFileSync(path.join(dir, "scorecard.md"), markdown(r));
}
module.exports = { Results, write, markdown, connectLine };
