// D: Transitions and motion. Frame counts, duration envelopes and layout shift per transition.
const I = require("../instrument.cjs");
const U = require("./util.cjs");
const F = require("./feel.cjs");

async function watch(page, ms, action) {
  const p = page.evaluate((ms) => window.__ui.watch(ms), ms);
  await page.waitForTimeout(30);
  await action();
  const w = await p;
  const running = w.frames.filter((f) => f.running > 0);
  const first = running[0]?.t ?? 0, last = running[running.length - 1]?.t ?? 0;
  return { frames: running.length, durationMs: Math.round(last - first), cls: +w.shifts.reduce((a, s) => a + s.value, 0).toFixed(4), viewTransition: w.frames.some((f) => f.vt) };
}
function score(m, minFrames, minMs, maxMs, weights) {
  const [wf, wd, wc] = weights;
  const f = (m.frames >= minFrames ? wf : m.frames >= 2 ? wf / 2 : 0) + (m.frames >= 2 && m.durationMs >= minMs && m.durationMs <= maxMs ? wd : 0) + (m.cls <= 0.02 ? wc : 0);
  return f;
}
async function motion(ctx) {
  const { page, results } = ctx;
  const need = (n) => Math.max(2, Math.round(n * Math.min(ctx.fps || 60, 60) / 60));
  await U.gotoHome(ctx);
  await results.run("D1", async () => {
    const shows = await I.find(page, "tabShows");
    await shows.click();
    await page.waitForTimeout(900);
    const card = await I.find(page, "card");
    if (!card) return { fraction: 0, gaps: ["D1: no series card on the Shows tab"] };
    const open = await watch(page, 1400, () => card.click());
    await page.waitForFunction(() => document.getAnimations().length === 0, null, { timeout: 2000 }).catch(() => {});
    await page.waitForTimeout(250);
    await U.screenshot(ctx, "detail");
    const hash = await page.evaluate(() => location.hash);
    const back = (await I.find(page, "back")) || shows;
    const ret = await watch(page, 1400, () => back.click());
    // Deep link: a fresh tab opened straight on #/item/{id} must still land on Home when Back is used.
    let deep = { ok: false, why: hash ? "" : "detail has no #/item/{id} URL" };
    if (hash) {
      const fresh = await ctx.context.newPage();
      try {
        await fresh.goto(ctx.origin + "/" + hash, { waitUntil: "load" });
        const d = await I.waitFor(fresh, "detail", 6000);
        if (!d) deep.why = "deep link did not open the detail screen";
        else {
          await U.settle(fresh);
          const b = await I.find(fresh, "back");
          if (b) await U.click(b); else await fresh.goBack().catch(() => {});
          const home = await I.waitFor(fresh, "card", 3000);
          const detailGone = !(await I.find(fresh, "detail"));
          const stayed = fresh.url().startsWith(ctx.origin);
          deep.ok = !!home && detailGone && stayed;
          if (!deep.ok) deep.why = `after Back: home ${home ? "shown" : "missing"}, detail ${detailGone ? "closed" : "still open"}, url ${fresh.url().replace(ctx.origin, "") || "/"}`;
        }
      } finally { await fresh.close(); }
    }
    const f = score(open, need(4), 200, 600, [1.5, 1, 1]) + (ret.frames >= 2 ? 0.25 : 0) + (deep.ok ? 0.25 : 0);
    return { fraction: f / 4, measured: { detailOpenFrames: open.frames, detailOpenMs: open.durationMs, detailOpenCLS: open.cls, detailViewTransition: open.viewTransition, detailReturnFrames: ret.frames, deepLinkBackToHome: deep.ok },
      gaps: [open.frames < need(4) && `D1: Home→Detail shows ${open.frames} animated frames (need ≥ ${need(4)})`, !(open.durationMs >= 200 && open.durationMs <= 600) && `D1: Home→Detail duration ${open.durationMs}ms (need 200–600ms)`, open.cls > 0.02 && `D1: layout shift ${open.cls} during Home→Detail (need ≤ 0.02)`, ret.frames < 2 && "D1: Detail→Home return is not animated", !deep.ok && `D1: deep-link Back does not land on Home (${deep.why}); replace the entry with Home and push the item entry`] };
  });
  await results.run("D2", async () => {
    const movies = await I.find(page, "tabMovies");
    const m = await watch(page, 1200, () => movies.click());
    await page.waitForTimeout(500);
    return { fraction: score(m, need(3), 150, 500, [1.5, 1, 0.5]) / 3, measured: { tabFrames: m.frames, tabMs: m.durationMs, tabCLS: m.cls },
      gaps: [m.frames < need(3) && `D2: tab switch shows ${m.frames} animated frames (need ≥ ${need(3)})`, !(m.durationMs >= 150 && m.durationMs <= 500) && `D2: tab switch duration ${m.durationMs}ms (need 150–500ms)`, m.cls > 0.02 && `D2: layout shift ${m.cls} on tab switch`] };
  });
  await results.run("D3", async () => {
    const next = await I.find(page, "heroNext");
    if (!next) return { fraction: 0, gaps: ["D3: hero has no next control"] };
    const m = await watch(page, 1400, () => next.click());
    return { fraction: score(m, need(4), 300, 900, [1.5, 1, 0.5]) / 3, measured: { heroSlideFrames: m.frames, heroSlideMs: m.durationMs, heroSlideCLS: m.cls },
      gaps: [m.frames < need(4) && `D3: hero slide change shows ${m.frames} animated frames (need ≥ ${need(4)} crossfade frames)`, !(m.durationMs >= 300 && m.durationMs <= 900) && `D3: hero crossfade duration ${m.durationMs}ms (need 300–900ms)`, m.cls > 0.02 && `D3: layout shift ${m.cls} on hero slide`] };
  });
  await results.run("D4", async () => {
    await U.gotoHome(ctx);
    const title = ctx.server.lib.names.movies[0];
    const open = await watch(page, 1200, () => U.openTitle(ctx, title));
    const player = await I.waitFor(page, "player", 4000);
    if (!player) return { fraction: 0, gaps: ["D4: player did not open"] };
    await page.waitForFunction(() => { const v = document.querySelector("video"); return v && v.currentTime > 0; }, null, { timeout: 6000 }).catch(() => {});
    const vb = await U.box(player);
    // Cinema overlay: the player covers the viewport and the navigation is out of the way.
    const nav = await I.find(page, "nav");
    const navVisible = nav ? await nav.isVisible() && (await nav.evaluate((e) => +getComputedStyle(e).opacity > 0.05)) : false;
    const cinema = (vb.width * vb.height) / (ctx.vp.width * ctx.vp.height) >= 0.95 && !navVisible;
    await page.mouse.move(vb.x + vb.width / 2, vb.y + vb.height / 2);
    await page.waitForTimeout(200);
    const chrome = await I.find(page, "playerChrome");
    let hidden = false, returns = false;
    if (chrome) {
      await page.waitForTimeout(4200);
      const s = await U.css(chrome, ["opacity", "visibility"]);
      hidden = +s.opacity < 0.1 || s.visibility === "hidden" || !(await chrome.isVisible());
      await page.mouse.move(vb.x + vb.width / 2 + 40, vb.y + vb.height / 2 + 20);
      await page.waitForTimeout(400);
      const s2 = await U.css(chrome, ["opacity", "visibility"]);
      returns = +s2.opacity > 0.9 && s2.visibility !== "hidden";
    }
    const closeBtn = await I.find(page, "playerClose");
    const close = closeBtn ? await watch(page, 1200, () => U.click(closeBtn)) : { frames: 0, durationMs: 0, cls: 0 };
    // History pop with the player open (phone hardware Back, browser Back): the player must close
    // instead of the detail screen closing underneath it.
    let popClosed = false, popWhy = "";
    await U.gotoHome(ctx);
    await U.openTitle(ctx, title, { play: false });
    const detailOpen = await I.waitFor(page, "detail", 4000);
    if (detailOpen) {
      await U.settle(page);
      const pb = await I.find(page, "detailPlay");
      if (pb) await U.click(pb);
      const p2 = await I.waitFor(page, "player", 4000);
      if (p2) {
        await page.waitForTimeout(600);
        await page.goBack().catch(() => {});
        await page.waitForTimeout(900);
        const stillOpen = !!(await I.find(page, "player"));
        const playing = await page.evaluate(() => { const v = document.querySelector("video"); return !!v && !v.paused && !!v.currentSrc; });
        popClosed = !stillOpen && !playing;
        if (!popClosed) popWhy = `player ${stillOpen ? "still open" : "closed"}, video ${playing ? "still playing" : "stopped"}, detail ${(await I.find(page, "detail")) ? "open" : "closed"}`;
        if (stillOpen) await U.closePlayer(ctx);
      } else popWhy = "player did not open from the detail screen";
    } else popWhy = "detail screen did not open";
    const f = (open.frames >= need(3) ? 0.5 : open.frames >= 2 ? 0.25 : 0) + (close.frames >= need(3) ? 0.5 : close.frames >= 2 ? 0.25 : 0) + (hidden && returns ? 0.75 : 0) + (cinema ? 0.75 : 0) + (popClosed ? 0.5 : 0);
    return { fraction: f / 3, measured: { playerOpenFrames: open.frames, playerOpenMs: open.durationMs, playerCloseFrames: close.frames, playerCloseMs: close.durationMs, chromeAutoHide: hidden, chromeReturns: returns, cinemaOverlay: cinema, playerViewportShare: +((vb.width * vb.height) / (ctx.vp.width * ctx.vp.height)).toFixed(2), historyBackClosesPlayer: popClosed },
      gaps: [!cinema && "D4: player is not a full-viewport cinema overlay with the navigation hidden", open.frames < need(3) && `D4: player open shows ${open.frames} animated frames (need ≥ ${need(3)})`, close.frames < need(3) && `D4: player close shows ${close.frames} animated frames (need ≥ ${need(3)})`, !chrome && "D4: no custom player chrome ([data-ui=player-chrome]) that auto-hides", chrome && !(hidden && returns) && "D4: player chrome does not auto-hide after 4s idle and return on pointer move", !popClosed && `D4: a history pop while the player is open does not close the player (${popWhy}); close the player on popstate (push a #/play entry on touch)`] };
  });
}

// D5 runs in a context with prefers-reduced-motion: reduce.
async function reducedMotion(ctx) {
  const { page, results } = ctx;
  await results.run("D5", async () => {
    await U.gotoHome(ctx);
    const card = await I.find(page, "card");
    const shows = await I.find(page, "tabShows");
    if (!card || !shows) return { fraction: 0, gaps: ["D5: content not reachable under reduced motion"] };
    const handle = await card.elementHandle();
    const rest = await page.evaluate((el) => window.__ui.rest(el), handle);
    const b = await U.box(card);
    await page.mouse.move(b.x + b.width / 2, b.y + b.height / 2);
    const hover = F.changes(await F.sample(page, card, 400, rest));
    await page.evaluate(F.GUARD);
    await page.mouse.down();
    const press = F.changes(await F.sample(page, card, 300, rest));
    await page.mouse.up();
    await page.evaluate(F.UNGUARD);
    await page.mouse.move(2, 2);
    const tab = await watch(page, 800, () => shows.click());
    const still = hover.frames <= 1 && press.frames <= 1;
    const quick = tab.frames <= 1;
    return { fraction: ((still ? 1 : 0) + (quick ? 0.5 : 0) + 0.5) / 2, measured: { reducedHoverFrames: hover.frames, reducedPressFrames: press.frames, reducedTabFrames: tab.frames },
      gaps: [!still && `D5: reduced motion still animates scale (hover ${hover.frames} frames, press ${press.frames} frames)`, !quick && `D5: reduced motion tab switch animates ${tab.frames} frames (need ≤ 1)`] };
  });
}
module.exports = { motion, reducedMotion, watch };
