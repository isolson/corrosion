// A: Visual fidelity, B: Layout & typography. Runs at 1920×1080 and 1440×900.
const I = require("../instrument.cjs");
const U = require("./util.cjs");

// The hero's visible backdrop image: bytes, MIME type and a mapper from viewport regions to source
// pixels that follows object-fit (cover/contain) and object-position.
async function backdropSource(ctx, hero) {
  const info = await hero.evaluate((h) => {
    const imgs = [...h.querySelectorAll("img")].filter((i) => i.currentSrc && i.naturalWidth > 0 && +getComputedStyle(i).opacity > 0.5);
    if (!imgs.length) return null;
    const img = imgs.sort((a, b) => b.getBoundingClientRect().width * b.getBoundingClientRect().height - a.getBoundingClientRect().width * a.getBoundingClientRect().height)[0];
    const r = img.getBoundingClientRect(), cs = getComputedStyle(img);
    return { src: img.currentSrc, nw: img.naturalWidth, nh: img.naturalHeight, x: r.x, y: r.y, w: r.width, h: r.height, fit: cs.objectFit, pos: cs.objectPosition };
  });
  if (!info) return null;
  const res = await ctx.page.request.get(info.src).catch(() => null);
  if (!res || !res.ok()) return null;
  const body = await res.body();
  const mime = (res.headers()["content-type"] || "image/png").split(";")[0];
  const s = info.fit === "contain" ? Math.min(info.w / info.nw, info.h / info.nh) : info.fit === "none" ? 1 : Math.max(info.w / info.nw, info.h / info.nh);
  const pct = (info.pos || "50% 50%").split(/\s+/).map((v) => (v.endsWith("%") ? parseFloat(v) / 100 : /left|top/.test(v) ? 0 : /right|bottom/.test(v) ? 1 : 0.5));
  const ox = info.x + (info.w - info.nw * s) * (pct[0] ?? 0.5), oy = info.y + (info.h - info.nh * s) * (pct[1] ?? 0.5);
  return { body, mime, map: (reg) => ({ x: (reg.x - ox) / s, y: (reg.y - oy) / s, w: reg.w / s, h: reg.h / s }) };
}

async function visual(ctx) {
  const { page, scratch, results, vp } = ctx;
  await U.gotoHome(ctx);
  await U.screenshot(ctx, "home-hero");

  await results.run("A1", async () => {
    const bodyBg = await page.evaluate(() => [getComputedStyle(document.body).backgroundColor, getComputedStyle(document.documentElement).backgroundColor]);
    const lums = bodyBg.map((c) => I.luminance(I.parseColor(c))).filter((v) => v !== null);
    const png = await page.screenshot();
    const corner = await I.pixels(scratch, png, { x: vp.width - 24, y: vp.height - 24, w: 20, h: 20 });
    const lum = Math.max(corner.mean, ...lums.filter((v, i) => i === 0 || (I.parseColor(bodyBg[i])?.a ?? 1) > 0));
    return { fraction: lum <= 0.012 ? 1 : lum <= 0.03 ? 0.5 : 0, measured: { canvasLuminance: +lum.toFixed(4), bodyBackground: bodyBg[0] }, gaps: lum > 0.012 ? [`A1: canvas luminance ${lum.toFixed(3)} > 0.012; use an obsidian canvas (#000–#0a0a0c)`] : [] };
  });

  await results.run("A2", async () => {
    const nav = await I.find(page, "nav");
    if (!nav) return { fraction: 0, gaps: ["A2: no navigation bar found"] };
    const s = await U.css(nav, ["backdropFilter", "webkitBackdropFilter", "backgroundColor", "borderTopLeftRadius", "position", "top"]);
    const b = await U.box(nav);
    const blur = parseFloat((s.backdropFilter || s.webkitBackdropFilter || "").match(/blur\(([\d.]+)px/)?.[1] || 0);
    const alpha = I.parseColor(s.backgroundColor)?.a ?? 1;
    const radius = parseFloat(s.borderTopLeftRadius) || 0;
    const pill = radius >= b.height / 2 - 1;
    const floating = b.y >= 8 && b.width < vp.width * 0.9 && /fixed|sticky/.test(s.position);
    // Apple TV has no opaque header strip: the floating pill is the only top chrome.
    const band = await page.evaluate((navTop) => {
      const canvas = getComputedStyle(document.body).backgroundColor;
      for (const el of document.body.querySelectorAll("*")) {
        const r = el.getBoundingClientRect();
        if (!(r.top < navTop && r.width >= innerWidth * 0.9 && r.height >= 24 && r.height < innerHeight * 0.3)) continue;
        const cs = getComputedStyle(el);
        const a = +(cs.backgroundColor.match(/[\d.]+\)$/)?.[0].slice(0, -1) ?? (cs.backgroundColor === "rgba(0, 0, 0, 0)" ? 0 : 1));
        if ((a > 0 && cs.backgroundColor !== canvas) || parseFloat(cs.borderBottomWidth) > 0) return el.tagName.toLowerCase() + (el.id ? "#" + el.id : "");
      }
      return "";
    }, b.y);
    const f = (blur >= 12 ? 1 : blur > 0 ? 0.5 : 0) + (alpha >= 0.2 && alpha <= 0.7 ? 1 : alpha < 1 ? 0.5 : 0) + (pill ? 0.5 : 0) + (floating ? 0.75 : 0) + (band ? 0 : 0.75);
    return { fraction: f / 4, measured: { blurPx: blur, bgAlpha: alpha, radiusPx: radius, navTop: Math.round(b.y), navWidth: Math.round(b.width), position: s.position, headerBand: band || "none" },
      gaps: [blur < 12 && `A2: nav backdrop blur ${blur}px < 12px`, !(alpha >= 0.2 && alpha <= 0.7) && `A2: nav background alpha ${alpha} outside 0.2–0.7`, !pill && `A2: nav radius ${radius}px is not a pill (≥ ${Math.round(b.height / 2)}px)`, !floating && `A2: nav is not floating (top ${Math.round(b.y)}px, width ${Math.round(b.width)}px, position ${s.position})`, band && `A2: an opaque header band (${band}) sits above the floating nav; the pill must be the only top chrome (brand lockup + sign-out live inside or beside it)`] };
  });

  await results.run("A3", async () => {
    const hero = await I.find(page, "hero");
    const scrim = await I.find(page, "heroScrim");
    const title = await I.find(page, "heroTitle");
    if (!hero || !title) return { fraction: 0, gaps: ["A3: hero or hero title missing"] };
    let stops = 0, vertical = false, horizontal = false;
    if (scrim) {
      const layers = U.gradients((await U.css(scrim, ["backgroundImage"])).backgroundImage);
      // Also inspect pseudo-elements of the hero for scrims.
      const pseudo = await hero.evaluate((e) => [getComputedStyle(e, "::before").backgroundImage, getComputedStyle(e, "::after").backgroundImage]);
      pseudo.forEach((p) => layers.push(...U.gradients(p)));
      for (const g of layers) { if (g.vertical) { vertical = true; stops = Math.max(stops, g.stops); } if (g.horizontal) horizontal = true; }
    }
    // Legibility: hide the lockup, sample the backdrop behind the title block.
    const lockup = [];
    for (const k of ["heroTitle", "heroMeta", "heroOverview", "heroPlay", "heroSecondary", "heroDots"]) { const el = await I.find(page, k); if (el) lockup.push(el); }
    const tb = await U.box(title);
    const ob = (await I.find(page, "heroOverview")) ? await U.box(await I.find(page, "heroOverview")) : tb;
    const clip = { x: Math.min(tb.x, ob.x), y: tb.y, w: Math.max(tb.width, ob.width), h: ob.y + ob.height - tb.y };
    await U.heroReady(page);
    for (const el of lockup) await el.evaluate((e) => (e.style.visibility = "hidden"));
    await page.waitForTimeout(50);
    const png = await page.screenshot();
    for (const el of lockup) await el.evaluate((e) => (e.style.visibility = ""));
    const behind = await I.pixels(scratch, png, clip);
    const hb = await U.box(hero);
    const edge = await I.pixels(scratch, png, { x: hb.x + hb.width * 0.3, y: hb.y + hb.height - 4, w: hb.width * 0.4, h: 3 });
    const canvasLum = I.luminance(I.parseColor(await page.evaluate(() => getComputedStyle(document.body).backgroundColor))) ?? 0;
    const contrast = 1.05 / (behind.mean + 0.05);
    const blend = Math.abs(edge.mean - canvasLum);
    // Cinematic: compare the on-screen hero with the source backdrop in the same regions. The scrim
    // must leave the upper-right vivid and must not flatten the middle of the image. Retention
    // (screen luminance / source luminance) means a dark fixture cannot hide an over-heavy scrim.
    const source = await backdropSource(ctx, hero);
    const region = (fx, fy, fw, fh) => ({ x: hb.x + hb.width * fx, y: hb.y + hb.height * fy, w: hb.width * fw, h: hb.height * fh });
    const upperR = region(0.55, 0.1, 0.4, 0.35), midR = region(0.3, 0.35, 0.4, 0.25);
    const upper = await I.pixels(scratch, png, upperR), mid = await I.pixels(scratch, png, midR);
    const srcUpper = source ? await I.pixels(scratch, source.body, source.map(upperR), source.mime) : null;
    const srcMid = source ? await I.pixels(scratch, source.body, source.map(midR), source.mime) : null;
    const keep = (a, b) => (b && b.mean > 0.01 ? +(a.mean / b.mean).toFixed(3) : null);
    const upperKeep = keep(upper, srcUpper), midKeep = keep(mid, srcMid);
    const vividOk = upper.p90 >= 0.25 && upperKeep !== null && upperKeep >= 0.75;
    const midOk = midKeep !== null && midKeep >= 0.4;
    const f = (vertical && stops >= 3 ? 0.75 : vertical ? 0.4 : 0) + (horizontal ? 0.5 : 0) + (behind.mean <= 0.1 ? 1 : behind.mean <= 0.18 ? 0.5 : 0) + (blend <= 0.03 ? 0.75 : blend <= 0.08 ? 0.4 : 0) + (vividOk ? 0.5 : upper.p90 >= 0.25 ? 0.2 : 0) + (midOk ? 0.5 : 0);
    return { fraction: f / 4, measured: { bottomStops: stops, sideGradient: horizontal, behindTitleLuminance: +behind.mean.toFixed(3), titleContrast: +contrast.toFixed(1), bottomBlendDelta: +blend.toFixed(3), heroUpperP90Luminance: +upper.p90.toFixed(3), heroUpperRetention: upperKeep ?? "no source", heroMidRetention: midKeep ?? "no source", backdropSource: source ? source.mime : "missing" },
      gaps: [!(vertical && stops >= 3) && `A3: bottom scrim has ${stops} stops (need ≥ 3-stop multi-stop gradient)`, !horizontal && "A3: no side (left) scrim gradient", behind.mean > 0.1 && `A3: backdrop behind title luminance ${behind.mean.toFixed(3)} > 0.10 (contrast ${contrast.toFixed(1)}:1 < 7:1)`, blend > 0.03 && `A3: hero bottom edge does not blend into canvas (Δ ${blend.toFixed(3)})`, !vividOk && `A3: upper-right hero is flattened (p90 ${upper.p90.toFixed(2)}, keeps ${upperKeep ?? "n/a"} of the source luminance; need p90 ≥ 0.25 and ≥ 0.75 retained)`, !midOk && `A3: mid hero keeps ${midKeep ?? "n/a"} of the source luminance (need ≥ 0.40); the bottom/side scrims reach too far up`] };
  });

  await results.run("A4", async () => {
    const play = await I.find(page, "heroPlay");
    if (!play) return { fraction: 0, gaps: ["A4: hero Play button missing"] };
    const s = await U.css(play, ["backgroundColor", "color", "borderTopLeftRadius", "fontWeight"]);
    const b = await U.box(play);
    const text = (await play.textContent()).trim();
    const hasIcon = (await play.locator("svg, img").count()) > 0 || /[▶⏵►]/.test(text);
    const bgL = I.luminance(I.parseColor(s.backgroundColor)) ?? 0;
    const fgL = I.luminance(I.parseColor(s.color)) ?? 1;
    const radius = parseFloat(s.borderTopLeftRadius) || 0;
    const pill = radius >= b.height / 2 - 1;
    const f = (bgL >= 0.85 ? 1 : 0) + (fgL <= 0.1 ? 0.5 : 0) + (pill ? 0.75 : 0) + (hasIcon && /play/i.test(text) ? 0.75 : /play/i.test(text) ? 0.4 : 0);
    return { fraction: f / 3, measured: { bgLuminance: +bgL.toFixed(3), labelLuminance: +fgL.toFixed(3), radiusPx: radius, heightPx: Math.round(b.height), label: text.slice(0, 20) },
      gaps: [bgL < 0.85 && `A4: Play background luminance ${bgL.toFixed(2)} < 0.85 (crisp white pill)`, !pill && `A4: Play radius ${radius}px is not a pill`, !hasIcon && "A4: Play lacks a play glyph/icon"] };
  });

  await results.run("A5", async () => {
    const btn = await I.find(page, "heroSecondary");
    if (!btn) return { fraction: 0, gaps: ["A5: no translucent secondary hero button (e.g. 'More Info' / 'Add to Up Next')"] };
    const s = await U.css(btn, ["backgroundColor", "backdropFilter", "borderTopLeftRadius"]);
    const alpha = I.parseColor(s.backgroundColor)?.a ?? 1;
    const blur = parseFloat((s.backdropFilter || "").match(/blur\(([\d.]+)px/)?.[1] || 0);
    const f = 0.5 + (alpha >= 0.1 && alpha <= 0.6 ? 1.25 : 0) + (blur >= 8 ? 1.25 : 0);
    return { fraction: f / 3, measured: { secondaryAlpha: alpha, secondaryBlurPx: blur }, gaps: [!(alpha >= 0.1 && alpha <= 0.6) && `A5: secondary button alpha ${alpha} outside 0.1–0.6`, blur < 8 && `A5: secondary button blur ${blur}px < 8px`] };
  });

  await results.run("A6", async () => {
    const art = await I.find(page, "cardArt");
    const r = art ? parseFloat((await U.css(art, ["borderTopLeftRadius"])).borderTopLeftRadius) || 0 : 0;
    const okRadius = r >= 8 && r <= 20;
    let progress = null;
    const bar = await I.find(page, "progress");
    const upArt = await I.find(page, "upNextArt");
    if (bar && upArt) {
      const bb = await U.box(bar), ab = await U.box(upArt);
      progress = { heightPx: +bb.height.toFixed(1), fromBottomPct: +(((ab.y + ab.height - (bb.y + bb.height)) / ab.height) * 100).toFixed(1), widthPct: +((bb.width / ab.width) * 100).toFixed(1) };
    }
    const okBar = progress && progress.heightPx >= 2 && progress.heightPx <= 6 && progress.fromBottomPct <= 12;
    return { fraction: ((okRadius ? 1 : 0) + (okBar ? 1 : progress ? 0.5 : 0)) / 2, measured: { posterRadiusPx: r, ...(progress || { progressBar: "missing" }) },
      gaps: [!okRadius && `A6: poster radius ${r}px outside 8–20px`, !bar && "A6: Up Next cards have no progress bar ([data-ui=card-progress])", bar && !okBar && `A6: progress bar geometry ${JSON.stringify(progress)} (need 2–6px tall inside bottom 12%)`] };
  });

  await results.run("A7", async () => {
    const links = await page.evaluate(() => [...document.querySelectorAll("link")].map((l) => ({ rel: l.rel, href: l.getAttribute("href"), type: l.type, sizes: l.sizes?.value })));
    const get = async (href) => {
      if (!href) return null;
      const r = await page.request.get(new URL(href, ctx.origin).href).catch(() => null);
      if (!r || !r.ok()) return null;
      const body = await r.body();
      const ct = r.headers()["content-type"] || "";
      let dims = null;
      if (body.length > 24 && body.readUInt32BE(0) === 0x89504e47) dims = [body.readUInt32BE(16), body.readUInt32BE(20)];
      return { ct, size: body.length, dims, text: ct.includes("svg") || ct.includes("json") ? body.toString("utf8", 0, 4000) : "" };
    };
    const icon = links.find((l) => /(^| )icon( |$)/.test(l.rel) && !/apple/.test(l.rel));
    const touch = links.find((l) => /apple-touch-icon/.test(l.rel));
    const manifest = links.find((l) => l.rel === "manifest");
    const favicon = (icon && (await get(icon.href))) || (await get("/favicon.ico")) || (await get("/favicon.svg")) || (await get("/favicon.png"));
    const touchRes = touch && (await get(touch.href));
    const manRes = manifest && (await get(manifest.href));
    let manIcon = false;
    try { const m = JSON.parse(manRes.text); manIcon = (m.icons || []).some((i) => parseInt(i.sizes) >= 192) && /corrosion/i.test(m.name || ""); } catch {}
    const brand = await I.find(page, "brand");
    const brandImg = brand && ((await brand.locator("img, svg").count()) > 0);
    let brandOk = false;
    if (brandImg) {
      const src = await brand.locator("img").first().getAttribute("src").catch(() => null);
      brandOk = src ? !!(await get(src)) : true;
    }
    const f = (favicon && /image/.test(favicon.ct) ? 0.5 : 0) + (touchRes && touchRes.dims && touchRes.dims[0] === touchRes.dims[1] && touchRes.dims[0] >= 180 ? 0.5 : 0) + (manIcon ? 0.5 : 0) + (brandOk ? 0.5 : 0);
    return { fraction: f / 2, measured: { favicon: favicon ? favicon.ct : "missing", appleTouchIcon: touchRes?.dims ? touchRes.dims.join("×") : "missing", manifestIcon192: manIcon, brandLockup: !!brandOk },
      gaps: [!favicon && "A7: no favicon served", !(touchRes && touchRes.dims) && "A7: no apple-touch-icon PNG", !manIcon && "A7: no web app manifest with a ≥192px icon named Corrosion", !brandOk && "A7: nav brand lockup does not use the Corrosion icon"] };
  });

  // ---- B: layout & typography ----
  await results.run("B1", async () => {
    const hero = await I.find(page, "hero");
    if (!hero) return { fraction: 0, gaps: ["B1: hero missing"] };
    const b = await U.box(hero);
    const cover = b.height / vp.height, wide = b.width / vp.width;
    const need = vp.width >= 1900 ? 0.7 : vp.width >= 1400 ? 0.62 : 0.56;
    const f = (cover >= need ? 2 : cover >= need - 0.12 ? 1 : 0) + (wide >= 0.98 ? 1 : 0);
    return { fraction: f / 3, measured: { [`heroCoverage@${vp.width}`]: +cover.toFixed(3), [`heroWidth@${vp.width}`]: +wide.toFixed(3) }, gaps: [cover < need && `B1: hero covers ${(cover * 100).toFixed(0)}% of the ${vp.width}×${vp.height} viewport (need ≥ ${need * 100}%)`, wide < 0.98 && `B1: hero is not full-bleed (${(wide * 100).toFixed(0)}% width)`] };
  });

  await results.run("B2", async () => {
    const loc = await I.findAll(page, "upNextArt");
    if (!loc) return { fraction: 0, gaps: ["B2: no Up Next rail/cards (seeded resume items exist)"] };
    const b = await U.box(loc.first());
    const ar = b.width / b.height;
    return { fraction: U.near(ar, 16 / 9, 16 / 9 * 0.02) ? 1 : U.near(ar, 16 / 9, 0.1) ? 0.5 : 0, measured: { upNextAspect: +ar.toFixed(3) }, gaps: [!U.near(ar, 16 / 9, 16 / 9 * 0.02) && `B2: Up Next art aspect ${ar.toFixed(3)} (need 1.778 ± 2%)`] };
  });

  await results.run("B3", async () => {
    const loc = await I.findAll(page, "cardArt");
    if (!loc) return { fraction: 0, gaps: ["B3: no poster cards"] };
    const b = await U.box(loc.first());
    const ar = b.width / b.height;
    return { fraction: U.near(ar, 2 / 3, 2 / 3 * 0.02) ? 1 : U.near(ar, 2 / 3, 0.06) ? 0.5 : 0, measured: { posterAspect: +ar.toFixed(3) }, gaps: [!U.near(ar, 2 / 3, 2 / 3 * 0.02) && `B3: poster aspect ${ar.toFixed(3)} (need 0.667 ± 2%)`] };
  });

  await results.run("B4", async () => {
    const loc = await I.findAll(page, "card");
    if (!loc) return { fraction: 0, gaps: ["B4: no cards"] };
    const boxes = [];
    for (let i = 0; i < Math.min(await loc.count(), 6); i++) boxes.push(await U.box(loc.nth(i)));
    const widths = boxes.map((b) => b.width), gaps = boxes.slice(1).map((b, i) => b.x - (boxes[i].x + boxes[i].width));
    const sd = (a) => { const m = a.reduce((x, y) => x + y, 0) / a.length; return Math.sqrt(a.reduce((x, y) => x + (y - m) ** 2, 0) / a.length); };
    const gap = gaps.length ? gaps.reduce((a, b) => a + b, 0) / gaps.length : 0;
    const ok = sd(widths) <= 1 && gaps.length && sd(gaps) <= 1 && gap >= 12 && gap <= 40;
    return { fraction: ok ? 1 : sd(widths) <= 1 && sd(gaps) <= 1 ? 0.5 : 0, measured: { cardWidthPx: Math.round(widths[0] || 0), cardGapPx: +gap.toFixed(1), widthSigma: +sd(widths).toFixed(2), gapSigma: +(gaps.length ? sd(gaps) : 0).toFixed(2) }, gaps: [!ok && `B4: rail rhythm gap ${gap.toFixed(1)}px (σ ${gaps.length ? sd(gaps).toFixed(1) : "n/a"}), width σ ${sd(widths).toFixed(1)} (need σ ≤ 1 and gap 12–40px)`] };
  });

  await results.run("B5", async () => {
    const title = await I.find(page, "heroTitle");
    if (!title) return { fraction: 0, gaps: ["B5: hero title missing"] };
    const s = await U.css(title, ["fontSize", "fontWeight", "letterSpacing", "fontFamily"]);
    const size = parseFloat(s.fontSize), weight = parseInt(s.fontWeight), ls = parseFloat(s.letterSpacing) || 0;
    const need = vp.width >= 1900 ? 56 : 40;
    const system = /-apple-system|system-ui|SF Pro|BlinkMacSystemFont|Inter/i.test(s.fontFamily);
    const meta = await I.find(page, "heroMeta");
    const metaText = meta ? (await meta.textContent()).trim() : "";
    const metaOk = /\d{4}/.test(metaText) && /(min|h\b|hr)/.test(metaText) && /(PG|R\b|TV-|G\b|NR|Unrated)/.test(metaText);
    const shelf = await I.find(page, "shelfTitle");
    const st = shelf ? await U.css(shelf, ["fontSize", "fontWeight"]) : null;
    const shelfOk = st && parseFloat(st.fontSize) >= 20 && parseFloat(st.fontSize) <= 34 && parseInt(st.fontWeight) >= 600;
    const f = (size >= need ? 1 : size >= need * 0.8 ? 0.5 : 0) + (weight >= 700 ? 0.5 : 0) + (ls <= -0.01 * size ? 0.5 : 0) + (system ? 0.5 : 0) + (metaOk ? 0.75 : metaText ? 0.35 : 0) + (shelfOk ? 0.75 : 0);
    return { fraction: f / 4, measured: { [`heroTitlePx@${vp.width}`]: size, heroWeight: weight, heroLetterSpacingEm: +(ls / size).toFixed(3), systemFont: system, heroMeta: metaText.slice(0, 40) || "missing", shelfTitlePx: st ? parseFloat(st.fontSize) : 0 },
      gaps: [size < need && `B5: hero title ${size}px < ${need}px at ${vp.width}`, weight < 700 && `B5: hero title weight ${weight} < 700`, ls > -0.01 * size && `B5: hero title letter-spacing ${(ls / size).toFixed(3)}em (need ≤ -0.01em)`, !metaOk && "B5: hero metadata line (year · rating · runtime · genre) missing", !shelfOk && `B5: shelf title ${st ? st.fontSize + " / " + st.fontWeight : "missing"} (need 20–34px, weight ≥ 600)`] };
  });

  await results.run("B6", async () => {
    const title = await I.find(page, "heroTitle");
    const shelf = await I.find(page, "card");
    if (!title || !shelf) return { fraction: 0, gaps: ["B6: hero title or cards missing"] };
    const tb = await U.box(title), cb = await U.box(shelf);
    const inset = tb.x / vp.width;
    const insetOk = inset >= 0.04 && inset <= 0.08;
    const aligned = Math.abs(tb.x - cb.x) <= 6;
    return { fraction: ((insetOk ? 1 : 0) + (aligned ? 1 : 0)) / 2, measured: { [`lockupInsetVw@${vp.width}`]: +(inset * 100).toFixed(1), [`shelfOffsetPx@${vp.width}`]: Math.round(cb.x - tb.x) },
      gaps: [!insetOk && `B6: hero lockup inset ${(inset * 100).toFixed(1)}vw (need 4–8vw)`, !aligned && `B6: first card x ${Math.round(cb.x)} vs lockup x ${Math.round(tb.x)} (align within 6px)`] };
  });

  await results.run("E1", async () => {
    const o = await U.overflow(page);
    const ok = o.scrollWidth <= o.inner;
    return { fraction: ok ? 1 : 0, measured: { [`overflow@${vp.width}/home`]: o.scrollWidth - o.inner }, gaps: [!ok && `E1: home overflows by ${o.scrollWidth - o.inner}px at ${vp.width}`] };
  });
}

// B7 detail screen and B8 Live TV guide composition.
async function composition(ctx) {
  const { page, results, vp } = ctx;
  await results.run("B7", async () => {
    await U.gotoHome(ctx);
    await (await I.find(page, "tabShows")).click();
    await page.waitForTimeout(800);
    const card = await I.find(page, "card");
    if (!card) return { fraction: 0, gaps: ["B7: no series cards"] };
    await card.click({ timeout: 3000 }).catch(() => card.evaluate((e) => e.click()));
    await U.settle(page);
    if (vp.name !== "tv") await U.screenshot(ctx, "detail");
    const detail = await I.find(page, "detail");
    const backdrop = await I.find(page, "detailBackdrop");
    const title = await I.find(page, "detailTitle");
    const meta = await I.find(page, "detailMeta");
    const play = await I.find(page, "detailPlay");
    const season = await I.find(page, "seasonSelect");
    const episodes = await I.findAll(page, "episode");
    const n = episodes ? await episodes.count() : 0;
    let thumb = 0, numbered = false;
    if (n >= 2) {
      const img = episodes.first().locator("img").first();
      if (await img.count()) { const b = await U.box(img); thumb = b.width / b.height; }
      numbered = /\b(E|Episode )?\d+\b/.test((await episodes.first().textContent()) || "");
    }
    const cover = backdrop ? (await U.box(backdrop)).height / vp.height : 0;
    // Toggle buttons (Watched, Favorite, season segments) must carry aria-pressed as "true" or "false";
    // a dropped attribute leaves screen readers with a plain button.
    const toggles = await page.evaluate(() => {
      const root = document.querySelector('[data-ui="detail"]');
      if (!root) return { total: 0, valid: 0 };
      const all = [...root.querySelectorAll("button")].filter((b) => b.hasAttribute("aria-pressed") || /watched|favou?rite/i.test(b.textContent || ""));
      return { total: all.length, valid: all.filter((b) => ["true", "false"].includes(b.getAttribute("aria-pressed"))).length };
    });
    const pressedOk = toggles.total >= 2 && toggles.valid === toggles.total;
    const f = (detail ? 0.25 : 0) + (cover >= 0.5 ? 0.5 : 0) + (title && meta ? 0.5 : title ? 0.25 : 0) + (play ? 0.5 : 0) + (season ? 0.5 : 0) + (n >= 2 && U.near(thumb, 16 / 9, 0.05) && numbered ? 0.5 : n >= 2 ? 0.2 : 0) + (pressedOk ? 0.25 : 0);
    const o = await U.overflow(page);
    results.set("E1", o.scrollWidth <= o.inner ? 1 : 0, { [`overflow@${vp.width}/detail`]: o.scrollWidth - o.inner }, [o.scrollWidth > o.inner && `E1: detail overflows by ${o.scrollWidth - o.inner}px at ${vp.width}`]);
    return { fraction: f / 3, measured: { detailView: !!detail, detailBackdropCoverage: +cover.toFixed(2), detailMeta: !!meta, detailPlay: !!play, seasonSelector: !!season, episodeRows: n, episodeThumbAspect: +thumb.toFixed(3), episodeNumbered: numbered, toggleButtons: toggles.total, toggleAriaPressedValid: toggles.valid },
      gaps: [!detail && "B7: no detail screen ([data-ui=detail]) when a title is selected", cover < 0.5 && `B7: detail backdrop covers ${(cover * 100).toFixed(0)}% of the viewport (need ≥ 50%)`, !(title && meta) && "B7: detail title/metadata lockup missing", !play && "B7: detail Play action cluster missing", !season && "B7: season selector missing", !(n >= 2 && U.near(thumb, 16 / 9, 0.05) && numbered) && `B7: episode rows (${n}) lack 16:9 thumbs (${thumb.toFixed(2)}) and numbered titles`, !pressedOk && `B7: ${toggles.total - toggles.valid} of ${toggles.total} toggle buttons lack aria-pressed="true"/"false" (the attribute must not be dropped when false)`] };
  });
  await results.run("B8", async () => {
    await (await I.find(page, "tabLive")).click();
    const ch = await I.waitFor(page, "channel", 6000);
    if (!ch) return { fraction: 0, gaps: ["B8: no channel rows"] };
    await U.settle(page);
    if (vp.name !== "tv") await U.screenshot(ctx, "live");
    const rows = await I.findAll(page, "channel");
    const n = await rows.count();
    const text = (await rows.first().evaluate((e) => e.innerText)) || "";
    const number = /\b(2|5|7|11|14|21)\b/.test(text);
    const program = /Evening Report|Harbor Lights|Paper Tigers|Valley Derby|The Last Foundry|Night Sessions/.test(text);
    const bar = (await page.locator('[data-ui="program-progress"]').count()) > 0;
    const f = (n >= 3 ? 0.5 : 0) + (number ? 0.5 : 0) + (program ? 0.5 : 0) + (bar ? 0.5 : 0);
    return { fraction: f / 2, measured: { channelRows: n, channelNumberShown: number, nowPlayingShown: program, programProgressBar: bar },
      gaps: [!number && "B8: channel number not shown", !program && "B8: now-playing program title not shown", !bar && "B8: no program time-progress bar ([data-ui=program-progress])"] };
  });
}
module.exports = { visual, composition };
