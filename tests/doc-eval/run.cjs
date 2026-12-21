#!/usr/bin/env node
// Corrosion documentation evaluation harness. See tests/doc-eval/README.md.
const path = require("node:path");
const { ROOT, loadRepo } = require("./lib/load.cjs");
const { Results, write, signed } = require("./lib/report.cjs");
const { structure } = require("./lib/checks/structure.cjs");
const { truth } = require("./lib/checks/truth.cjs");
const { boundaries } = require("./lib/checks/boundaries.cjs");
const { orient } = require("./lib/checks/orient.cjs");
const { tone } = require("./lib/checks/tone.cjs");
const { usability } = require("./lib/checks/usability.cjs");
const { agent } = require("./lib/checks/agent.cjs");

function evaluate(ref = null) {
  const repo = loadRepo(ref);
  const results = new Results();
  structure(repo, results);
  truth(repo, results);
  boundaries(repo, results);
  orient(repo, results);
  tone(repo, results);
  usability(repo, results);
  agent(repo, results);
  return results.build({
    date: new Date().toISOString(),
    ref: repo.ref,
    commit: repo.commit,
    docCount: repo.docPaths.length,
    docs: repo.docPaths,
  });
}

if (require.main === module) {
  const args = process.argv.slice(2);
  const flag = (k, d = null) => {
    const i = args.indexOf(k);
    return i >= 0 ? args[i + 1] : d;
  };
  const ref = flag("--ref", null);
  const compareRef = flag("--compare", null);
  const out = path.resolve(ROOT, flag("--out", "target/doc-eval"));
  const strict = args.includes("--strict");

  const report = evaluate(ref);
  const base = compareRef ? evaluate(compareRef) : null;
  write(out, report, base);

  const delta = base ? ` (${signed(report.score - base.score)} vs ${base.ref} ${base.score}/100)` : "";
  const agentDelta = report.agent && base?.agent ? ` (${signed(report.agent.points - base.agent.points)} vs ${base.agent.points}/20)` : "";
  console.log(`Doc eval expert score: ${report.score} / 100${delta}  [${report.passed ? "PASS" : "FAIL"}]  (${report.ref} @ ${report.commit}, ${report.docCount} docs)`);
  if (report.agent) {
    console.log(`Doc eval agent score:  ${report.agent.points} / ${report.agent.max}${agentDelta}  [${report.agent.passed ? "PASS" : "FAIL"}]`);
  }
  for (let i = 0; i < report.categories.length; i++) {
    const c = report.categories[i];
    const cmp = base ? `  (${signed(c.points - base.categories[i].points)} vs ${base.categories[i].points})` : "";
    console.log(`  ${c.name.padEnd(44)} ${String(c.points).padStart(5)} / ${String(c.max).padStart(2)} (${String(c.pct).padStart(5)}%)${cmp}`);
  }
  console.log(`Report: ${path.relative(ROOT, path.join(out, "scorecard.md"))} (+ report.json)`);
  if (strict && (!report.passed || (report.agent && !report.agent.passed))) process.exitCode = 1;
}

module.exports = { evaluate };
