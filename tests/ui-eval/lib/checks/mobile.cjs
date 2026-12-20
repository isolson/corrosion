// E: Responsive and mobile checks at 390×844 (after sign-in).
const I = require("../instrument.cjs");
const U = require("./util.cjs");

async function mobile(ctx) {
  const { page, results, vp } = ctx;
  await U.gotoHome(ctx);
  await U.screenshot(ctx, "home");
  await results.run("E1", async () => {
    const o = await U.overflow(page);
    return { fraction: o.scrollWidth <= o.inner ? 1 : 0, measured: { [`overflow@${vp.width}/home`]: o.scrollWidth - o.inner }, gaps: [o.scrollWidth > o.inner && `E1: home overflows by ${o.scrollWidth - o.inner}px at ${vp.width}`] };
  });
  await results.run("E3", async () => {
    const hero = await I.find(page, "hero");
    const title = await I.find(page, "heroTitle");
    if (!hero || !title) return { fraction: 0, gaps: ["E3: mobile hero missing"] };
    const cover = (await U.box(hero)).height / vp.height;
    const size = parseFloat((await U.css(title, ["fontSize"])).fontSize);
    return { fraction: ((cover >= 0.45 ? 1 : cover >= 0.35 ? 0.5 : 0) + (size >= 28 ? 1 : size >= 24 ? 0.5 : 0)) / 2, measured: { mobileHeroCoverage: +cover.toFixed(3), mobileHeroTitlePx: size }, gaps: [cover < 0.45 && `E3: mobile hero covers ${(cover * 100).toFixed(0)}% (need ≥ 45%)`, size < 28 && `E3: mobile hero title ${size}px < 28px`] };
  });
  await results.run("E4", async () => {
    const card = await I.find(page, "card");
    const shelf = await I.find(page, "shelf");
    if (!card || !shelf) return { fraction: 0, gaps: ["E4: cards/shelf missing on mobile"] };
    const w = (await U.box(card)).width;
    const scroll = await shelf.evaluate((e) => ({ sw: e.scrollWidth, cw: e.clientWidth, ox: getComputedStyle(e).overflowX }));
    const scrolls = scroll.sw > scroll.cw + 4 && /auto|scroll/.test(scroll.ox);
    return { fraction: ((w >= 100 && w <= 170 ? 1 : 0) + (scrolls ? 1 : 0)) / 2, measured: { mobileCardWidth: Math.round(w), railScrolls: scrolls }, gaps: [!(w >= 100 && w <= 170) && `E4: mobile poster width ${Math.round(w)}px (need 100–170px)`, !scrolls && "E4: rail does not scroll horizontally on mobile"] };
  });
  await results.run("E7", async () => {
    const meta = await page.evaluate(() => ({ viewport: document.querySelector('meta[name="viewport"]')?.content || "", theme: document.querySelector('meta[name="theme-color"]')?.content || "" }));
    const fit = /viewport-fit=cover/.test(meta.viewport);
    return { fraction: ((fit ? 0.5 : 0) + (meta.theme ? 0.5 : 0)) / 1, measured: { viewportMeta: meta.viewport, themeColor: meta.theme || "missing" }, gaps: [!fit && "E7: viewport meta lacks viewport-fit=cover", !meta.theme && "E7: no theme-color meta"] };
  });
  // Quick Connect form (Account tab). Also measures the settled nav indicator for E2.
  let navAlign = null;
  await results.run("E6", async () => {
    const acct = await I.find(page, "tabAccount");
    await acct.click();
    const code = await I.waitFor(page, "quickConnectCode", 4000);
    const submit = await I.find(page, "quickConnectSubmit");
    if (!code || !submit) return { fraction: 0, gaps: ["E6: Quick Connect form missing"] };
    // Settle first: the view transition and the nav indicator slide must be over before measuring or capturing.
    await U.settle(page);
    // The Account entry is the top-right circle: it must be a 44 px target marked current.
    const ab0 = await U.box(acct);
    const acctCurrent = (await acct.getAttribute("aria-current")) === "page";
    const acctSize = { w: ab0.width, h: ab0.height };
    await code.scrollIntoViewIfNeeded();
    await U.screenshot(ctx, "quick-connect");
    const a = await code.evaluate((e) => ({ inputmode: e.inputMode, pattern: e.pattern, maxlength: e.maxLength, type: e.type, size: parseFloat(getComputedStyle(e).fontSize), h: e.getBoundingClientRect().height }));
    const sb = await U.box(submit);
    const numeric = a.inputmode === "numeric" || a.type === "tel";
    const six = /6/.test(a.pattern) || a.maxlength === 6;
    const f = (numeric ? 0.5 : 0) + (six ? 0.5 : 0) + (a.size >= 24 ? 0.5 : 0) + (sb.height >= 44 ? 0.5 : 0);
    const o = await U.overflow(page);
    results.set("E1", o.scrollWidth <= o.inner ? 1 : 0, { [`overflow@${vp.width}/account`]: o.scrollWidth - o.inner }, [o.scrollWidth > o.inner && `E1: account overflows by ${o.scrollWidth - o.inner}px at ${vp.width}`]);
    // The sliding indicator belongs to the nav tabs: measure it on Shows once the switch settles.
    const shows = page.locator('[data-ui="nav"] [data-tab="Series"]').first();
    await shows.click();
    await U.settle(page);
    const ind = await I.find(page, "navIndicator");
    const ab = await U.box(shows);
    const ib = ind ? await U.box(ind) : null;
    const selectedFill = I.luminance(I.parseColor((await U.css(shows, ["backgroundColor"])).backgroundColor)) ?? 0;
    const current = (await shows.getAttribute("aria-current")) === "page";
    navAlign = { current, indicator: !!ind, leftDelta: ib ? +(ib.x - ab.x).toFixed(1) : null, widthDelta: ib ? +(ib.width - ab.width).toFixed(1) : null, selectedFill: +selectedFill.toFixed(2), acctCurrent, acctSize };
    return { fraction: f / 2, measured: { qcInputMode: a.inputmode || "none", qcPattern: a.pattern || "none", qcFontPx: a.size, qcSubmitHeight: Math.round(sb.height) }, gaps: [!numeric && "E6: Quick Connect input is not inputmode=numeric", !six && "E6: Quick Connect input has no 6-digit constraint", a.size < 24 && `E6: Quick Connect code font ${a.size}px < 24px`, sb.height < 44 && `E6: Quick Connect submit ${Math.round(sb.height)}px < 44px`] };
  });
  await results.run("E2", async () => {
    await U.gotoHome(ctx);
    const nav = await I.find(page, "nav");
    const tabs = await I.findAll(page, "tab");
    if (!nav || !tabs) return { fraction: 0, gaps: ["E2: nav/tabs missing on mobile"] };
    const nb = await U.box(nav);
    let minH = 99;
    for (let i = 0; i < (await tabs.count()); i++) minH = Math.min(minH, (await U.box(tabs.nth(i))).height);
    const fits = nb.x >= 0 && nb.x + nb.width <= vp.width + 0.5;
    // Selected-tab indicator after the Shows switch settled (measured in E6): a sliding pill must
    // land on the tab; a self-filled tab (no separate indicator) counts when it is white.
    const a = navAlign;
    const acctOk = !!a && a.acctCurrent && a.acctSize.w >= 44 && a.acctSize.h >= 44;
    const aligned = !!a && a.current && (a.indicator ? Math.abs(a.leftDelta) <= 1.5 && Math.abs(a.widthDelta) <= 2 : a.selectedFill >= 0.85);
    return { fraction: ((fits ? 0.75 : 0) + (minH >= 44 ? 0.75 : minH >= 36 ? 0.4 : 0) + (aligned ? 0.35 : 0) + (acctOk ? 0.15 : 0)) / 2, measured: { mobileNavWidth: Math.round(nb.width), tabMinHeight: Math.round(minH), accountIndicatorLeftDelta: a?.leftDelta ?? "n/a", accountIndicatorWidthDelta: a?.widthDelta ?? "n/a", accountTabCurrent: a?.acctCurrent ?? false, accountEntryPx: a ? Math.round(a.acctSize.w) + "x" + Math.round(a.acctSize.h) : "n/a" },
      gaps: [!acctOk && "E2: top-right [data-tab=Account] is missing, under 44x44 px, or not aria-current=page on Account", !fits && "E2: nav does not fit 390px", minH < 44 && `E2: tab target ${Math.round(minH)}px < 44px`, !aligned && (!a ? "E2: Shows tab switch could not be measured" : !a.current ? "E2: Shows tab is not marked aria-current=page after the switch" : a.indicator ? `E2: settled nav indicator is off the Shows tab (left Δ ${a.leftDelta}px, width Δ ${a.widthDelta}px)` : "E2: selected tab has no white pill (no indicator element and tab background is not white)")] };
  });
}

// E5 runs on the signed-out sign-in view.
async function signInView(ctx) {
  const { page, results, vp } = ctx;
  await results.run("E5", async () => {
    const form = await I.waitFor(page, "signIn", 5000);
    const pk = await I.find(page, "passkey");
    const name = await I.find(page, "signInName");
    if (!form || !pk || !name) return { fraction: 0, gaps: ["E5: sign-in view, passkey button or account field missing"] };
    await U.screenshot(ctx, "sign-in");
    const png = await page.screenshot();
    const corner = await I.pixels(ctx.scratch, png, { x: vp.width * 2 - 40, y: vp.height * 2 - 40, w: 30, h: 30 });
    results.set("A1", corner.mean <= 0.012 ? 1 : corner.mean <= 0.03 ? 0.5 : 0, { signInCornerLuminance: +corner.mean.toFixed(4) }, [corner.mean > 0.012 && `A1: sign-in canvas corner luminance ${corner.mean.toFixed(3)} (body background must cover the full viewport uniformly)`]);
    const fb = await U.box(form), pb = await U.box(pk), nb = await U.box(name);
    const auto = await name.getAttribute("autocomplete");
    const wide = pb.width >= fb.width * 0.8;
    const f = (wide ? 1 : 0) + (pb.height >= 44 ? 0.5 : 0) + (nb.height >= 44 ? 0.5 : 0) + (/webauthn/.test(auto || "") ? 1 : 0);
    const o = await U.overflow(page);
    results.set("E1", o.scrollWidth <= o.inner ? 1 : 0, { [`overflow@${vp.width}/sign-in`]: o.scrollWidth - o.inner }, [o.scrollWidth > o.inner && `E1: sign-in overflows by ${o.scrollWidth - o.inner}px at ${vp.width}`]);
    return { fraction: f / 3, measured: { passkeyWidthPct: +((pb.width / fb.width) * 100).toFixed(0), passkeyHeight: Math.round(pb.height), nameFieldHeight: Math.round(nb.height), autocomplete: auto || "none" }, gaps: [!wide && `E5: passkey button is ${((pb.width / fb.width) * 100).toFixed(0)}% of the form width (need ≥ 80%)`, pb.height < 44 && "E5: passkey button < 44px tall", nb.height < 44 && "E5: account field < 44px tall", !/webauthn/.test(auto || "") && "E5: account field autocomplete lacks 'webauthn'"] };
  });
}
module.exports = { mobile, signInView };
