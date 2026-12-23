#!/usr/bin/env node
// Corrosion Web UI evaluation harness. See tests/ui-eval/README.md.
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { execSync } = require("node:child_process");
const playwright = require("playwright-core");
const { chromium } = playwright;
const server = require("./lib/server.cjs");
const I = require("./lib/instrument.cjs");
const { Results, write, connectLine } = require("./lib/report.cjs");
const { visual, composition } = require("./lib/checks/visual.cjs");
const { feel } = require("./lib/checks/feel.cjs");
const { motion, reducedMotion } = require("./lib/checks/motion.cjs");
const { mobile, signInView } = require("./lib/checks/mobile.cjs");
const { auth, playback } = require("./lib/checks/parity.cjs");
const { connectSignIn, connectHub } = require("./lib/checks/connect.cjs");

const ROOT = path.resolve(__dirname, "../..");
const args = process.argv.slice(2);
const flag = (k, d) => { const i = args.indexOf(k); return i >= 0 ? args[i + 1] : d; };
const OUT = path.resolve(ROOT, flag("--out", "target/ui-eval"));
// Headless Chromium paints at ~15 frames/s on this class of machine; headed Chromium reaches ~50–60.
// Frame-level telemetry (hover, press, release, transitions) is far more precise with --headed.
// CDP HeadlessExperimental.beginFrame was tried for deterministic frames: the headless shell exits
// with --enable-begin-frame-control and new headless lacks the domain, so captures are made
// deterministic by settle gates (lib/checks/util.cjs settle) and frame thresholds scale to the
// measured frame rate instead.
const HEADED = args.includes("--headed");
const VIEWPORTS = { tv: { width: 1920, height: 1080 }, desktop: { width: 1440, height: 900 }, tablet: { width: 1024, height: 768 }, mobile: { width: 390, height: 844 } };

async function main() {
  fs.mkdirSync(OUT, { recursive: true });
  for (const f of fs.readdirSync(OUT)) if (f.endsWith(".png")) fs.unlinkSync(path.join(OUT, f));
  const folder = fs.mkdtempSync(path.join(os.tmpdir(), "corrosion-ui-eval-"));
  const launch = { args: ["--disable-background-networking", "--autoplay-policy=no-user-gesture-required", "--mute-audio"] };
  if (HEADED) Object.assign(launch, { channel: "chromium", headless: false, args: [...launch.args, "--window-position=-4000,-4000", "--window-size=1920,1080"] });
  const browser = await chromium.launch(launch);
  const results = new Results();
  let srv, fps = 60;
  try {
    srv = await server.start(browser, folder, path.join(OUT, "art-cache"));
    const allow = [srv.origin + "/", srv.issuer + "/"];
    // Seed watch state so Up Next has content: 40% into two movies and one episode.
    const admin = await playwright.request.newContext({ baseURL: srv.origin });
    // Bootstrap once, before F2 registers an admin passkey and closes bootstrap. Later contexts reuse this session.
    await admin.post("/auth/bootstrap", { headers: { "X-Emby-Token": srv.api_key } });
    const adminState = await admin.storageState();
    // Household profiles for the Connect hub's "Approve as" picker and the devices list.
    for (const [Username, MaxParentalRatingScore] of [["Junior", 13], ["guest", null]]) await admin.post("/account/users", { data: { Username, MaxParentalRatingScore } });
    const items = (await admin.get("/Items?Recursive=true&IncludeItemTypes=Movie,Episode").then((r) => r.json())).Items;
    for (const name of ["Glass Meridian", "Southbound Zero", "Spring Tide"]) {
      const it = items.find((i) => i.Name === name);
      if (!it) continue;
      const ticks = Math.max(1, Math.floor((it.RunTimeTicks || 60e8) * 0.4));
      await admin.post("/Sessions/Playing/Progress", { data: { ItemId: it.Id, PositionTicks: ticks } });
    }
    await admin.dispose();

    const scratch = await browser.newPage();
    const session = async (name, extra = {}, { login = true } = {}) => {
      const vp = { name, ...VIEWPORTS[name] };
      const context = await browser.newContext({ viewport: VIEWPORTS[name], ...extra, ...(login ? { storageState: adminState } : {}) });
      await context.addInitScript(I.INIT);
      // Everything off the server and the mock identity provider is blocked and counted (G7 proves the QR is local).
      let external = 0;
      await context.route("**/*", (route) => (allow.some((a) => route.request().url().startsWith(a)) ? route.continue() : (external++, route.abort())));
      const page = await context.newPage();
      page.setDefaultTimeout(8000);
      return { page, context, scratch, vp, results, origin: srv.origin, server: srv, out: OUT, root: ROOT, playwright, external: () => external };
    };

    // Mobile: sign-in flows (OIDC, passkey, Quick Connect), responsive checks and the Connect hub.
    const m = await session("mobile", { deviceScaleFactor: 2, isMobile: true, hasTouch: true }, { login: false });
    const cdp = await m.context.newCDPSession(m.page);
    await cdp.send("WebAuthn.enable");
    await cdp.send("WebAuthn.addVirtualAuthenticator", { options: { protocol: "ctap2", transport: "internal", hasResidentKey: true, hasUserVerification: true, isUserVerified: true, automaticPresenceSimulation: true } });
    await m.page.goto(srv.origin, { waitUntil: "load" });
    await signInView(m);
    await connectSignIn(m);
    await auth(m);
    await mobile(m);
    await connectHub(m);
    await m.context.close();

    // TV: visual, layout, button feel, transitions and playback parity.
    const tv = await session("tv");
    await tv.page.goto(srv.origin, { waitUntil: "load" });
    await tv.page.waitForTimeout(600);
    fps = await tv.page.evaluate(() => new Promise((r) => { let n = 0; const t0 = performance.now(); const f = (t) => { n++; t - t0 < 1000 ? requestAnimationFrame(f) : r(n); }; requestAnimationFrame(f); }));
    tv.fps = fps;
    await visual(tv);
    await composition(tv);
    await feel(tv);
    await motion(tv);
    await playback(tv);
    await tv.context.close();

    // Desktop and tablet: visual and layout only.
    for (const name of ["desktop", "tablet"]) {
      const d = await session(name, name === "tablet" ? { hasTouch: true } : {});
      await visual(d);
      await composition(d);
      await d.context.close();
    }

    // Reduced motion at TV size.
    const rm = await session("tv", { reducedMotion: "reduce" });
    rm.vp = { ...rm.vp, name: "tv-reduced-motion" };
    rm.fps = fps;
    await reducedMotion(rm);
    await rm.context.close();
  } finally {
    await browser.close();
    srv?.close();
    fs.rmSync(folder, { recursive: true, force: true });
  }
  let commit = "unknown";
  try { commit = execSync("git rev-parse --short HEAD", { cwd: ROOT }).toString().trim(); } catch {}
  const report = results.build({ date: new Date().toISOString(), commit, headed: HEADED, framesPerSecond: fps, viewports: VIEWPORTS, out: path.relative(ROOT, OUT) });
  write(OUT, report);
  console.log(`UI eval core score: ${report.score} / 100  (${HEADED ? "headed" : "headless"}, ${fps} frames/s)`);
  for (const c of report.categories.filter((c) => !c.separate)) console.log(`  ${c.name.padEnd(34)} ${String(c.points).padStart(6)} / ${c.max}`);
  console.log(`  ${connectLine(report)}`);
  console.log(`Report: ${path.relative(ROOT, path.join(OUT, "scorecard.md"))} (+ report.json, screenshots)`);
}
main().catch((e) => { console.error("UI eval failed:", e); process.exitCode = 1; });
