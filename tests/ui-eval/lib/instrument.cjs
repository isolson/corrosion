// In-page instrumentation: frame sampler, layout-shift observer and pixel analysis.
const SEL = require("./selectors.cjs");

const INIT = `(() => {
  const shifts = [];
  try {
    new PerformanceObserver((list) => {
      for (const e of list.getEntries()) shifts.push({ t: e.startTime, value: e.value, input: e.hadRecentInput });
    }).observe({ type: "layout-shift", buffered: true });
  } catch {}
  const matrix = (cs) => {
    const m = cs.transform;
    if (!m || m === "none") return { sx: 1, sy: 1, tx: 0, ty: 0, d3: false };
    const n = m.match(/-?[\\d.e+-]+/g).map(Number);
    if (m.startsWith("matrix3d")) return { sx: Math.hypot(n[0], n[1], n[2]), sy: Math.hypot(n[4], n[5], n[6]), tx: n[12], ty: n[13], d3: n[2] !== 0 || n[6] !== 0 || n[8] !== 0 || n[9] !== 0 || n[14] !== 0 };
    return { sx: Math.hypot(n[0], n[1]), sy: Math.hypot(n[2], n[3]), tx: n[4], ty: n[5], d3: false };
  };
  const style = (el) => {
    const cs = getComputedStyle(el);
    const after = getComputedStyle(el, "::after");
    const before = getComputedStyle(el, "::before");
    const r = el.getBoundingClientRect();
    return {
      transform: cs.transform, ...matrix(cs),
      w: r.width, h: r.height, x: r.x, y: r.y,
      boxShadow: cs.boxShadow, filter: cs.filter, opacity: +cs.opacity,
      outline: cs.outlineStyle === "none" ? "" : cs.outlineWidth + " " + cs.outlineStyle + " " + cs.outlineColor,
      outlineOffset: cs.outlineOffset, border: cs.borderTopWidth + " " + cs.borderTopColor,
      bg: cs.backgroundColor, color: cs.color,
      after: after.opacity + "|" + after.backgroundColor + "|" + after.boxShadow + "|" + after.backgroundImage,
      before: before.opacity + "|" + before.backgroundColor + "|" + before.boxShadow + "|" + before.backgroundImage,
    };
  };
  // Largest visual scale of the element or a direct child (the redesign may transform a child layer).
  const scaleOf = (el, rest) => {
    const nodes = [el, ...el.children];
    let best = 1;
    nodes.forEach((n, i) => {
      const base = rest && rest[i];
      if (!base || !base.w) return;
      const s = n.getBoundingClientRect().width / base.w;
      if (Math.abs(s - 1) > Math.abs(best - 1)) best = s;
    });
    return best;
  };
  window.__ui = {
    shifts,
    style,
    rest(el) { return [el, ...el.children].map((n) => { const r = n.getBoundingClientRect(); return { w: r.width, h: r.height }; }); },
    sample(el, ms, rest) {
      return new Promise((done) => {
        const frames = [];
        const t0 = performance.now();
        const tick = (t) => {
          const s = style(el);
          s.t = t - t0;
          s.scale = rest ? scaleOf(el, rest) : s.sx;
          s.animations = document.getAnimations().filter((a) => a.playState === "running").length;
          frames.push(s);
          if (t - t0 < ms) requestAnimationFrame(tick); else done(frames);
        };
        requestAnimationFrame(tick);
      });
    },
    watch(ms) {
      return new Promise((done) => {
        const frames = [];
        const t0 = performance.now();
        const start = shifts.length;
        const tick = (t) => {
          // Button hover/press transitions are not view transitions: ignore animations on buttons and cards.
          const anims = document.getAnimations().filter((a) => a.playState === "running").filter((a) => {
            if (String(a.effect?.pseudoElement || "").startsWith("::view-transition")) return true;
            const target = a.effect?.target;
            return !(target && target.closest && target.closest("button, [data-ui=card], [role=button], a"));
          });
          frames.push({ t: t - t0, running: anims.length,
            maxDuration: Math.max(0, ...anims.map((a) => +(a.effect?.getTiming?.().duration) || 0)),
            vt: anims.some((a) => String(a.effect?.pseudoElement || "").startsWith("::view-transition")) });
          if (t - t0 < ms) requestAnimationFrame(tick);
          else done({ frames, shifts: shifts.slice(start) });
        };
        requestAnimationFrame(tick);
      });
    },
  };
})();`;

// Resolve the first selector in the contract list that matches a visible element.
async function find(page, key, { visible = true, nth = 0 } = {}) {
  for (const sel of SEL[key]) {
    const loc = page.locator(sel);
    const n = await loc.count().catch(() => 0);
    for (let i = nth; i < n; i++) {
      const el = loc.nth(i);
      if (!visible || (await el.isVisible().catch(() => false))) return el;
    }
  }
  return null;
}
async function findAll(page, key) {
  for (const sel of SEL[key]) {
    const loc = page.locator(sel);
    if ((await loc.count().catch(() => 0)) > 0) return loc;
  }
  return null;
}
async function waitFor(page, key, ms = 4000) {
  const end = Date.now() + ms;
  while (Date.now() < end) {
    const el = await find(page, key);
    if (el) return el;
    await page.waitForTimeout(60);
  }
  return null;
}

// Pixel statistics of an image region (PNG screenshot or any image Chromium decodes), computed in a
// CSP-free scratch page. `mime` selects the data URL type for non-PNG sources (e.g. image/webp).
async function pixels(scratch, png, clip, mime = "image/png") {
  return scratch.evaluate(
    async ({ b64, clip, mime }) => {
      const img = new Image();
      img.src = "data:" + mime + ";base64," + b64;
      await img.decode();
      const c = document.createElement("canvas");
      c.width = img.width;
      c.height = img.height;
      const ctx = c.getContext("2d", { willReadFrequently: true });
      ctx.drawImage(img, 0, 0);
      const r = clip || { x: 0, y: 0, w: img.width, h: img.height };
      const x = Math.max(0, Math.floor(r.x)), y = Math.max(0, Math.floor(r.y));
      const w = Math.max(1, Math.min(img.width - x, Math.floor(r.w))), h = Math.max(1, Math.min(img.height - y, Math.floor(r.h)));
      const d = ctx.getImageData(x, y, w, h).data;
      const lin = (v) => { v /= 255; return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; };
      const lums = [];
      let rs = 0, gs = 0, bs = 0;
      for (let i = 0; i < d.length; i += 4) {
        lums.push(0.2126 * lin(d[i]) + 0.7152 * lin(d[i + 1]) + 0.0722 * lin(d[i + 2]));
        rs += d[i]; gs += d[i + 1]; bs += d[i + 2];
      }
      lums.sort((a, b) => a - b);
      const n = lums.length;
      const mean = lums.reduce((a, b) => a + b, 0) / n;
      const rows = [];
      for (let yy = 0; yy < h; yy += Math.max(1, Math.floor(h / 8))) {
        let s = 0;
        for (let xx = 0; xx < w; xx++) { const i = (yy * w + xx) * 4; s += 0.2126 * lin(d[i]) + 0.7152 * lin(d[i + 1]) + 0.0722 * lin(d[i + 2]); }
        rows.push(s / w);
      }
      return { mean, p10: lums[Math.floor(n * 0.1)], p50: lums[Math.floor(n * 0.5)], p90: lums[Math.floor(n * 0.9)], max: lums[n - 1],
        rgb: [rs / n, gs / n, bs / n].map(Math.round), rows, w, h };
    },
    { b64: png.toString("base64"), clip, mime },
  );
}

function parseColor(s) {
  const m = String(s).match(/rgba?\(([^)]+)\)/);
  if (!m) return null;
  const [r, g, b, a = 1] = m[1].split(/[\s,/]+/).filter(Boolean).map(Number);
  return { r, g, b, a: isNaN(a) ? 1 : a };
}
function luminance(c) {
  if (!c) return null;
  const lin = (v) => { v /= 255; return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; };
  return 0.2126 * lin(c.r) + 0.7152 * lin(c.g) + 0.0722 * lin(c.b);
}
// Largest blur radius and y-offset among non-inset shadows; whether an inset (rim) shadow exists.
function shadow(s) {
  const out = { blur: 0, y: 0, inset: false, any: false };
  if (!s || s === "none") return out;
  for (const part of s.split(/\),\s*/)) {
    const inset = /inset/.test(part);
    const nums = part.replace(/rgba?\([^)]*\)?/, "").match(/-?[\d.]+px/g)?.map(parseFloat) || [];
    if (inset) out.inset = true;
    else { out.any = true; out.blur = Math.max(out.blur, nums[2] || 0); out.y = Math.max(out.y, Math.abs(nums[1] || 0)); }
  }
  return out;
}
module.exports = { INIT, find, findAll, waitFor, pixels, parseColor, luminance, shadow, SEL };
