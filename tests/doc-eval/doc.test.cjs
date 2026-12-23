// Automated documentation test suite (run with: node --test tests/doc-eval/doc.test.cjs).
// Set DOC_EVAL_REF=<git-ref> to evaluate a specific branch/commit instead of the working tree.
const test = require("node:test");
const assert = require("node:assert/strict");
const { evaluate } = require("./run.cjs");

const ref = process.env.DOC_EVAL_REF || null;
const report = evaluate(ref);

// Minimum per-check pass thresholds (1.0 for hard invariants like broken links and secret hygiene).
const MIN_FRACTION = {
  A1: 1.0,
  E3: 1.0,
  DEFAULT: 0.75,
};

for (const cat of report.categories) {
  test.describe(`${cat.name} (${cat.points}/${cat.max}, ${cat.pct}%)`, () => {
    for (const check of cat.checks) {
      const min = MIN_FRACTION[check.id] ?? MIN_FRACTION.DEFAULT;
      test(`${check.id}: ${check.title}`, () => {
        assert.ok(
          check.fraction >= min,
          `${check.id} scored ${check.points}/${check.max} (${Math.round(check.fraction * 100)}%, min ${Math.round(min * 100)}%).\n` +
            `Measured: ${JSON.stringify(check.measured)}\n` +
            `Gaps:\n  - ${check.gaps.join("\n  - ")}`
        );
      });
    }
  });
}

test("Overall expert-documentation gate (>= 85/100, every category >= 75%, A1 = 100%)", () => {
  const failingCats = report.categories.filter((c) => !c.separate && c.pct < 75).map((c) => `${c.name} (${c.pct}%)`);
  assert.ok(
    report.passed,
    `Score ${report.score}/100 (target >= 85). Categories < 75%: ${failingCats.join(", ") || "none"}. Top gaps:\n` +
      report.gaps.filter((g) => !g.separate).slice(0, 6).map((g) => `  - ${g.id} ${g.title} (-${g.lost}): ${g.gaps[0] || ""}`).join("\n")
  );
});

test("Overall AI agent-readiness gate (>= 16/20)", () => {
  assert.ok(
    report.agent && report.agent.passed,
    `Agent score ${report.agent?.points}/${report.agent?.max} (target >= 16). Top gaps:\n` +
      report.gaps.filter((g) => g.separate).map((g) => `  - ${g.id} ${g.title} (-${g.lost}): ${g.gaps.join("; ")}`).join("\n")
  );
});
