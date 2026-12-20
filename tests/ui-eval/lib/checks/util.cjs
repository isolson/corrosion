const path = require("node:path");
const I = require("../instrument.cjs");

async function css(el, props) {
  return el.evaluate((e, props) => {
    const cs = getComputedStyle(e);
    const out = {};
    for (const p of props) out[p] = cs[p];
    return out;
  }, props);
}
async function box(el) {
  return (await el.boundingBox()) || { x: 0, y: 0, width: 0, height: 0 };
}
function near(a, b, tol) {
  return Math.abs(a - b) <= tol;
}
function clamp01(v) {
  return Math.max(0, Math.min(1, v));
}
// Count gradients and colour stops in a background-image value.
function gradients(bg) {
  const out = [];
  const re = /(linear|radial)-gradient\(/g;
  let m;
  while ((m = re.exec(bg))) {
    let depth = 1, i = m.index + m[0].length;
    for (; i < bg.length && depth; i++) depth += bg[i] === "(" ? 1 : bg[i] === ")" ? -1 : 0;
    const body = bg.slice(m.index + m[0].length, i - 1);
    const stops = (body.match(/(rgba?\(|#[0-9a-f]{3,8}\b|transparent|\bblack\b|\bwhite\b)/gi) || []).length;
    const dir = body.split(",")[0].trim();
    const vertical = m[1] === "linear" && (/^(0|180)deg|to (top|bottom)$/.test(dir) || !/deg|to /.test(dir));
    const horizontal = m[1] === "linear" && /^(90|270)deg|to (left|right)/.test(dir);
    out.push({ kind: m[1], stops, dir, vertical, horizontal });
  }
  return out;
}

// Settle gate. Resolves once the page has been visually still for 3 consecutive frames:
// no running finite animation or transition (view transitions and the nav indicator included),
// every image inside the viewport has loaded (or failed and been replaced), and the hero's
// visible backdrop, when present, is decoded. Infinite animations (spinners) are ignored.
// Returns what was waited on so the report can show that a capture was settled.
async function settle(page, { ms = 10000, images = true } = {}) {
  const t0 = Date.now();
  const out = await page.evaluate(async ({ ms, images }) => {
    const until = performance.now() + ms;
    const inView = (el) => {
      const r = el.getBoundingClientRect();
      return r.width > 0 && r.height > 0 && r.bottom > 0 && r.right > 0 && r.top < innerHeight && r.left < innerWidth;
    };
    const visible = (el) => inView(el) && +getComputedStyle(el).opacity > 0.02 && getComputedStyle(el).visibility !== "hidden";
    const pending = () => {
      const anims = document.getAnimations().filter((a) => {
        if (a.playState !== "running") return false;
        const t = a.effect?.getTiming?.();
        return !(t && t.iterations === Infinity);
      });
      const imgs = images ? [...document.images].filter((i) => visible(i) && i.currentSrc && !i.complete) : [];
      return { anims: anims.length, imgs: imgs.length };
    };
    let p = pending(), still = 0, frames = 0, maxAnims = 0, maxImgs = 0;
    while (performance.now() < until) {
      await new Promise(requestAnimationFrame);
      frames++;
      p = pending();
      maxAnims = Math.max(maxAnims, p.anims);
      maxImgs = Math.max(maxImgs, p.imgs);
      if (!p.anims && !p.imgs) { if (++still >= 3) break; } else still = 0;
    }
    if (images) await Promise.all([...document.images].filter((i) => visible(i) && i.complete && i.naturalWidth).map((i) => i.decode().catch(() => {})));
    await new Promise(requestAnimationFrame);
    await new Promise(requestAnimationFrame);
    return { settled: !p.anims && !p.imgs, frames, animationsSeen: maxAnims, imagesSeen: maxImgs };
  }, { ms, images });
  return { ...out, waitedMs: Date.now() - t0 };
}

// Labeled screenshot. Settled by default; pass { settle: false } for deliberately mid-state captures
// (a held press) so the capture does not wait for the state to end.
async function screenshot(ctx, label, options = {}) {
  const { settle: doSettle = true, ...shot } = options;
  const file = path.join(ctx.out, `${ctx.vp.name}-${label}.png`);
  const s = doSettle ? await settle(ctx.page).catch(() => ({ settled: false, waitedMs: 0 })) : { settled: false, held: true, waitedMs: 0 };
  await ctx.page.screenshot({ path: file, ...shot }).catch(() => {});
  ctx.results.shot(`${ctx.vp.name} · ${label}`, path.relative(ctx.root, file), s);
  return file;
}
async function overflow(page) {
  return page.evaluate(() => ({ scrollWidth: document.documentElement.scrollWidth, inner: innerWidth, body: document.body.scrollWidth }));
}
// Wait until the hero shows a slide: a visible backdrop image that has loaded and a non-empty title.
async function heroReady(page, ms = 8000) {
  await page.waitForFunction(() => {
    const hero = document.querySelector('[data-ui="hero"], #hero');
    if (!hero || hero.hidden) return true;
    const title = hero.querySelector('[data-ui="hero-title"], #feature');
    const imgs = [...hero.querySelectorAll("img")].filter((i) => i.currentSrc && +getComputedStyle(i).opacity > 0.5);
    return !!(title && title.textContent.trim() || title?.querySelector("img")) && imgs.length > 0 && imgs.every((i) => i.complete && i.naturalWidth > 0);
  }, null, { timeout: ms }).catch(() => {});
}
async function gotoHome(ctx) {
  const { page } = ctx;
  await page.goto(ctx.origin, { waitUntil: "load" });
  await I.waitFor(page, "card", 6000);
  await page.mouse.move(1, 1);
  await heroReady(page);
  await settle(page);
}
// Click a shelf card by title; the redesign may open a detail view first.
async function openTitle(ctx, title, { play = true } = {}) {
  const { page } = ctx;
  const cards = await I.findAll(page, "card");
  const card = cards.filter({ hasText: title }).first();
  await card.scrollIntoViewIfNeeded();
  // A running view transition intercepts pointer events; fall back to a DOM click.
  await click(card);
  if (!play) return;
  // Baseline plays immediately; a detail screen exposes a Play button.
  const end = Date.now() + 2500;
  while (Date.now() < end) {
    const player = await I.find(page, "player");
    if (player) return;
    const playBtn = (await I.find(page, "detailPlay")) || (await page.locator('[data-ui="detail"] button', { hasText: /play/i }).first().isVisible().catch(() => false) ? page.locator('[data-ui="detail"] button', { hasText: /play/i }).first() : null);
    if (playBtn) {
      await click(playBtn);
      return;
    }
    await page.waitForTimeout(100);
  }
}
// Real click first; a sticky nav or a running view transition can intercept, then fall back to a DOM click.
async function click(el, timeout = 3000) {
  await el.click({ timeout }).catch(() => el.evaluate((e) => e.click()));
}
async function closePlayer(ctx) {
  const btn = await I.find(ctx.page, "playerClose");
  if (btn) await click(btn).catch(() => {});
  await ctx.page.waitForTimeout(300);
}
module.exports = { css, box, near, clamp01, gradients, settle, screenshot, overflow, heroReady, gotoHome, openTitle, closePlayer, click };
