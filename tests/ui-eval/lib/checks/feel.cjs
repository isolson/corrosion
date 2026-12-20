// C: Button feel. Frame-level telemetry for hover, keyboard focus, press and release.
const I = require("../instrument.cjs");
const U = require("./util.cjs");

const GUARD = `window.__guard = (e) => { e.stopImmediatePropagation(); e.preventDefault(); }; document.addEventListener("click", window.__guard, true);`;
const UNGUARD = `document.removeEventListener("click", window.__guard, true);`;

async function sample(page, el, ms, rest) {
  return page.evaluate(({ el, ms, rest }) => window.__ui.sample(el, ms, rest), { el: await el.elementHandle(), ms, rest });
}
function changes(frames, key = "scale", eps = 0.001) {
  let n = 0, last = null, settle = 0;
  for (const f of frames) {
    if (last !== null && Math.abs(f[key] - last) > eps) { n++; settle = f.t; }
    last = f[key];
  }
  return { frames: n, settleMs: Math.round(settle) };
}
function analyzeRelease(frames, finalScale) {
  const scales = frames.map((f) => f.scale);
  const start = scales[0];
  const end = scales[scales.length - 1];
  const total = end - start;
  const moving = changes(frames);
  const max = Math.max(...scales);
  const overshoot = max - Math.max(start, end);
  // Damped-spring signature: the scale travels past the rest value over several frames, then comes
  // back over several frames and is still at the end of the window. A plain ease-out never passes
  // the rest value; a keyframe that jumps to the peak has no moving frames before it.
  const peak = scales.indexOf(max);
  const movingBeforePeak = scales.slice(0, peak + 1).filter((v, i) => i > 0 && Math.abs(v - scales[i - 1]) > 0.0005).length;
  const framesAfterPeak = scales.slice(peak).filter((v, i, a) => i > 0 && Math.abs(v - a[i - 1]) > 0.0005).length;
  const tail = scales.slice(-3);
  const settled = Math.max(...tail) - Math.min(...tail) <= 0.0015;
  const springy = overshoot >= 0.003 && overshoot <= 0.03 && movingBeforePeak >= 2 && framesAfterPeak >= 2 && settled;
  // Largest single-frame jump relative to the total travel.
  let jump = 0;
  for (let i = 1; i < scales.length; i++) jump = Math.max(jump, Math.abs(scales[i] - scales[i - 1]));
  const snap = Math.abs(total) > 0.005 && jump > Math.abs(total) * 0.6;
  // Linearity: compare the progress curve with a straight line between the first and last change.
  const idx = [];
  for (let i = 1; i < scales.length; i++) if (Math.abs(scales[i] - scales[i - 1]) > 0.0005) idx.push(i);
  let residual = 0;
  if (idx.length >= 3 && Math.abs(total) > 0.005) {
    const a = idx[0] - 1, b = idx[idx.length - 1];
    for (let i = a; i <= b; i++) {
      const lin = (frames[i].t - frames[a].t) / Math.max(1, frames[b].t - frames[a].t);
      const p = (scales[i] - scales[a]) / (scales[b] - scales[a] || 1);
      residual = Math.max(residual, Math.abs(p - lin));
    }
  }
  return { releaseFrames: moving.frames, releaseMs: moving.settleMs, overshootPct: +(overshoot * 100).toFixed(2), maxJumpPct: +(jump * 100).toFixed(2), snap, nonLinearResidual: +residual.toFixed(3), finalScale: +end.toFixed(4), peakMs: Math.round(frames[peak]?.t ?? 0), movingBeforePeak, framesAfterPeak, settled, springy };
}

async function probe(ctx, el, caption = null) {
  const { page } = ctx;
  await page.mouse.move(2, 2);
  await page.waitForTimeout(500);
  await el.scrollIntoViewIfNeeded();
  await page.waitForTimeout(300);
  const handle = await el.elementHandle();
  const rest = await page.evaluate((el) => window.__ui.rest(el), handle);
  const restStyle = await page.evaluate((el) => window.__ui.style(el), handle);
  const capRest = caption ? await U.box(caption) : null;
  const b = await U.box(el);
  const cx = b.x + b.width / 2, cy = b.y + b.height / 2;
  // Hover
  await page.mouse.move(cx, cy);
  const hover = await sample(page, el, 700, rest);
  const hoverLast = hover[hover.length - 1];
  const hoverMotion = changes(hover);
  // Apple TV lifts the art tile only: the caption under it stays where it is.
  const capHover = caption ? await U.box(caption) : null;
  const captionShiftPx = capRest && capHover ? +Math.max(Math.abs(capHover.x - capRest.x), Math.abs(capHover.y - capRest.y)).toFixed(1) : null;
  const captionScale = capRest && capHover && capRest.width ? +(capHover.width / capRest.width).toFixed(3) : null;
  // Parallax: pointer off-centre
  await page.mouse.move(b.x + b.width * 0.85, b.y + b.height * 0.2);
  await page.waitForTimeout(250);
  const tilt = await page.evaluate((el) => [el, ...el.children].some((n) => window.__ui.style(n).d3), handle);
  await page.mouse.move(cx, cy);
  await page.waitForTimeout(250);
  // Press
  await page.evaluate(GUARD);
  await page.mouse.down();
  const press = await sample(page, el, 420, rest);
  const pressScale = Math.min(...press.map((f) => f.scale));
  const hoverScale = hoverLast.scale;
  const attack = press.find((f) => f.scale <= pressScale + 0.1 * Math.max(0.001, hoverScale - pressScale));
  // Release
  await page.mouse.up();
  const release = await sample(page, el, 900, rest);
  await page.evaluate(UNGUARD);
  await page.mouse.move(2, 2);
  const rel = analyzeRelease(release, hoverScale);
  const restShadow = I.shadow(restStyle.boxShadow), hoverShadow = I.shadow(hoverLast.boxShadow);
  const lift = hoverShadow.blur > restShadow.blur + 2 || hoverShadow.y > restShadow.y + 1 || (/drop-shadow/.test(hoverLast.filter) && !/drop-shadow/.test(restStyle.filter));
  const rim = (hoverShadow.inset && !restShadow.inset) || hoverLast.border !== restStyle.border || hoverLast.after !== restStyle.after || hoverLast.before !== restStyle.before || (hoverLast.outline && !restStyle.outline);
  return {
    hoverScale: +hoverScale.toFixed(4), hoverFrames: hoverMotion.frames, hoverSettleMs: hoverMotion.settleMs, lift, rim, tilt, captionShiftPx, captionScale,
    pressScale: +pressScale.toFixed(4), attackMs: attack ? Math.round(attack.t) : null, ...rel,
    restShadow: restStyle.boxShadow, hoverShadow: hoverLast.boxShadow,
  };
}

async function keyboard(ctx, el) {
  const { page } = ctx;
  await page.mouse.move(2, 2);
  await page.evaluate(() => document.activeElement?.blur?.());
  const handle = await el.elementHandle();
  const rest = await page.evaluate((el) => window.__ui.rest(el), handle);
  const restStyle = await page.evaluate((el) => window.__ui.style(el), handle);
  // Reachability: Tab through the document until the element has focus.
  let presses = 0, reached = false;
  for (; presses < 80; presses++) {
    await page.keyboard.press("Tab");
    if (await page.evaluate((el) => document.activeElement === el, handle)) { reached = true; break; }
  }
  if (!reached) { await page.keyboard.press("Tab"); await handle.focus(); }
  const frames = await sample(page, el, 500, rest);
  const last = frames[frames.length - 1];
  const visible = await page.evaluate((el) => el.matches(":focus-visible"), handle);
  const restShadow = I.shadow(restStyle.boxShadow), focusShadow = I.shadow(last.boxShadow);
  const ua = /\bauto\b/.test(last.outline);
  const custom = (!!last.outline && !ua) || (focusShadow.inset && !restShadow.inset) || last.after !== restStyle.after || last.before !== restStyle.before || last.border !== restStyle.border;
  const ring = custom || !!last.outline;
  await page.evaluate(() => document.activeElement?.blur?.());
  return { focusScale: +last.scale.toFixed(4), focusVisible: visible, ring, custom, reached, tabPresses: presses + 1, outline: last.outline || "none" };
}

async function feel(ctx) {
  const { page, results } = ctx;
  // Frame-count thresholds assume 60 frames/s; scale to the measured rate.
  const need = (n) => Math.max(2, Math.round(n * Math.min(ctx.fps || 60, 60) / 60));
  await U.gotoHome(ctx);
  const card = await I.find(page, "card");
  const play = await I.find(page, "heroPlay");
  if (!card || !play) { for (const id of ["C1", "C2", "C3", "C4", "C5", "C6"]) results.set(id, 0, {}, [`${id}: card or Play button missing`]); return; }
  const caption = await I.find(page, "cardCaption");
  const c = await probe(ctx, card, caption);
  // Screenshot the hover and pressed states.
  const cb = await U.box(card);
  await page.mouse.move(cb.x + cb.width / 2, cb.y + cb.height / 2);
  await page.waitForTimeout(450);
  await U.screenshot(ctx, "card-hover");
  await page.evaluate(GUARD);
  await page.mouse.down();
  await page.waitForTimeout(160);
  await U.screenshot(ctx, "card-pressed", { settle: false });
  await page.mouse.up();
  await page.evaluate(UNGUARD);
  await page.mouse.move(2, 2);
  await page.waitForTimeout(400);
  const p = await probe(ctx, play);
  const pb = await U.box(play);
  await page.mouse.move(pb.x + pb.width / 2, pb.y + pb.height / 2);
  await page.evaluate(GUARD);
  await page.mouse.down();
  await page.waitForTimeout(160);
  await U.screenshot(ctx, "play-pressed", { settle: false });
  await page.mouse.up();
  await page.evaluate(UNGUARD);
  await page.mouse.move(2, 2);
  const k = await keyboard(ctx, card);
  await card.focus();
  await page.keyboard.press("Tab");
  await page.keyboard.press("Shift+Tab");
  await page.waitForTimeout(350);
  await U.screenshot(ctx, "card-focus");
  await page.evaluate(() => document.activeElement?.blur?.());

  await results.run("C1", async () => {
    const scaleOk = c.hoverScale >= 1.04 && c.hoverScale <= 1.12;
    const animOk = c.hoverFrames >= need(3) && c.hoverSettleMs >= 120 && c.hoverSettleMs <= 400;
    const stationary = c.captionShiftPx !== null && c.captionShiftPx <= 1.5 && c.captionScale <= 1.01;
    const f = (scaleOk ? 1.5 : c.hoverScale > 1.01 ? 0.75 : 0) + (stationary ? 1 : 0) + (c.lift ? 0.75 : 0) + (animOk ? 0.75 : c.hoverFrames >= need(3) ? 0.4 : 0);
    return { fraction: f / 4, measured: { cardHoverScale: c.hoverScale, hoverFrames: c.hoverFrames, hoverSettleMs: c.hoverSettleMs, shadowLift: c.lift, captionShiftPx: c.captionShiftPx ?? "no caption", captionScale: c.captionScale ?? "no caption" },
      gaps: [!scaleOk && `C1: card hover scale ${c.hoverScale} (need 1.04–1.12)`, !stationary && (c.captionShiftPx === null ? "C1: no card caption found ([data-ui=card-caption])" : `C1: caption moves with the card on hover (shift ${c.captionShiftPx}px, scale ${c.captionScale}); only the art tile lifts on Apple TV, the title underneath stays put`), !c.lift && "C1: no ambient shadow lift on hover", !animOk && `C1: hover animates over ${c.hoverFrames} frames / ${c.hoverSettleMs}ms (need ≥ ${need(3)} frames, 120–400ms)`] };
  });
  await results.run("C2", async () => ({ fraction: c.rim || k.custom ? 1 : 0, measured: { rimOnHover: c.rim, customRimOnFocus: k.custom }, gaps: [!(c.rim || k.custom) && "C2: no specular rim highlight (inset 1px white-alpha shadow / border / pseudo-element) on hover or focus (the browser's default outline does not count)"] }));
  await results.run("C3", async () => {
    const elev = k.focusScale >= 1.04;
    const f = (elev ? 1.5 : k.focusScale > 1.01 ? 0.75 : 0) + (k.custom ? 1 : k.ring ? 0.5 : 0) + (k.reached ? 0.5 : 0);
    return { fraction: f / 3, measured: { focusScale: k.focusScale, focusVisible: k.focusVisible, focusRing: k.ring, tabReachable: k.reached, tabPresses: k.tabPresses, outline: k.outline },
      gaps: [!elev && `C3: keyboard focus scale ${k.focusScale} (need ≥ 1.04)`, !k.custom && (k.ring ? "C3: focus ring is the browser default outline; design a focus treatment (glow ring / elevation)" : "C3: no visible focus ring on :focus-visible"), !k.reached && "C3: card not reachable with Tab within 80 presses"] };
  });
  await results.run("C4", async () => {
    const ok = (s) => s >= 0.9 && s <= 0.97;
    const f = (ok(p.pressScale) ? 1.25 : p.pressScale < 0.99 ? 0.6 : 0) + (ok(c.pressScale) ? 1.25 : c.pressScale < 0.99 ? 0.6 : 0) + (p.attackMs !== null && p.attackMs <= 120 ? 1.25 : 0) + (c.attackMs !== null && c.attackMs <= 120 ? 1.25 : 0);
    return { fraction: f / 5, measured: { playPressScale: p.pressScale, playAttackMs: p.attackMs, cardPressScale: c.pressScale, cardAttackMs: c.attackMs },
      gaps: [!ok(p.pressScale) && `C4: Play press scale ${p.pressScale} (need 0.90–0.97)`, !ok(c.pressScale) && `C4: card press scale ${c.pressScale} (need 0.90–0.97)`, !(p.attackMs !== null && p.attackMs <= 120) && `C4: Play press attack ${p.attackMs}ms (need ≤ 120ms)`, !(c.attackMs !== null && c.attackMs <= 120) && `C4: card press attack ${c.attackMs}ms (need ≤ 120ms)`] };
  });
  await results.run("C5", async () => {
    // Overshoot is the gate: without it the easing and frame points are mostly withheld, so a plain
    // ease-out bezier cannot score above 40 %. The settle points need a real return to rest.
    const over = (r) => r.overshootPct >= 0.3 && r.overshootPct <= 3;
    const score = (r) => (over(r) ? 1.5 : 0) + (r.springy ? 1 : 0) + (r.releaseFrames >= need(4) ? 1 : r.releaseFrames >= 2 ? 0.5 : 0) + (r.nonLinearResidual >= 0.08 ? (over(r) ? 0.75 : 0.25) : 0) + (!r.snap ? 0.75 : 0);
    const f = (score(p) + score(c)) / 2;
    const why = (r, what) => !r.springy && over(r) && `C5: ${what} release overshoots but does not settle like a spring (${r.movingBeforePeak} frames to the peak at ${r.peakMs}ms, ${r.framesAfterPeak} frames back, ${r.settled ? "settled" : "still moving at 900ms"}); need ≥ 2 frames each way and a still tail`;
    return { fraction: f / 5, measured: { playReleaseFrames: p.releaseFrames, playReleaseMs: p.releaseMs, playOvershootPct: p.overshootPct, playPeakMs: p.peakMs, playFramesAfterPeak: p.framesAfterPeak, playSettled: p.settled, playMaxJumpPct: p.maxJumpPct, playEasingResidual: p.nonLinearResidual, cardReleaseFrames: c.releaseFrames, cardOvershootPct: c.overshootPct, cardPeakMs: c.peakMs, cardFramesAfterPeak: c.framesAfterPeak, cardSettled: c.settled, cardMaxJumpPct: c.maxJumpPct },
      gaps: [p.releaseFrames < need(4) && `C5: Play release animates over ${p.releaseFrames} frames (need ≥ ${need(4)})`, !over(p) && `C5: Play release overshoot ${p.overshootPct}% (need 0.3–3%: a damped spring, not a plain ease-out)`, why(p, "Play"), p.nonLinearResidual < 0.08 && `C5: Play release easing is linear-ish (residual ${p.nonLinearResidual})`, p.snap && `C5: Play release snaps (max single-frame jump ${p.maxJumpPct}%)`, c.releaseFrames < need(4) && `C5: card release animates over ${c.releaseFrames} frames (need ≥ ${need(4)})`, !over(c) && `C5: card release overshoot ${c.overshootPct}% (need 0.3–3%)`, why(c, "card"), c.snap && `C5: card release snaps (max single-frame jump ${c.maxJumpPct}%)`] };
  });
  await results.run("C6", async () => ({ fraction: c.tilt ? 1 : 0, measured: { parallaxTilt: c.tilt }, gaps: [!c.tilt && "C6: no 3D parallax tilt on hover (optional)"] }));
}
module.exports = { feel, probe, sample, changes, GUARD, UNGUARD };
