// G: Connect a TV hub (v2 milestone, docs/apple-tv-ui-spec.md § 4.9–4.12). Runs at 390×844.
// G1 runs signed out on the sign-in sheet; G2–G8 run signed in as the administrator.
// While `[data-ui=connect]` does not exist, G2–G8 resolve as `pending` so the harness runs cleanly
// on the v1 UI and the scorecard says exactly why. Nothing here touches the core 100-point score.
const I = require("../instrument.cjs");
const U = require("./util.cjs");

const UUID = /\b[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}\b|\b[0-9a-f]{32}\b/i;
const PRESETS = /channels|neptune|tellyflip|peloton|infuse|kodi|plex|swiftfin/i;
// Copy the hub must never show (spec § 4.9): TVs run Jellyfin or Moonfin, not Corrosion; and no
// sentence may point at the "three details" before they exist.
const BAD_TV_APP = /open corrosion on the tv/i;
const BAD_PROMISE = /three details below/i;
const TV_APPS = /jellyfin|moonfin/i;
const DEVICE = "Roku Express 4K", APP = "Jellyfin Roku", PROFILE = "Junior";
const pending = (id, what) => ({ fraction: 0, pending: true, measured: { pending: what }, gaps: [`${id}: pending — ${what}`] });
const visible = async (loc) => !!loc && (await loc.isVisible().catch(() => false));
const text = async (loc) => ((await loc.evaluate((e) => e.innerText || e.textContent).catch(() => "")) || "").replace(/\s+/g, " ").trim();

// G1 on the signed-out sign-in sheet.
async function connectSignIn(ctx) {
  const { page, results, origin } = ctx;
  await results.run("G1", async () => {
    const form = await I.waitFor(page, "signIn", 5000);
    if (!form) return { fraction: 0, gaps: ["G1: sign-in sheet missing"] };
    const passwords = await page.locator(I.SEL.signInPassword[0]).count();
    const passkey = !!(await I.find(page, "passkey"));
    const sso = !!(await I.find(page, "sso"));
    // Invite redemption: a bogus token must still land on the redemption screen with one clear outcome.
    await page.goto(origin + "/#invite=ui-eval-bogus-token", { waitUntil: "load" });
    const redeem = await I.waitFor(page, "inviteRedeem", 4000);
    let redeemOk = false, redeemText = "missing";
    if (redeem) {
      await U.settle(page);
      redeemText = (await text(redeem)).slice(0, 80);
      const actions = await page.locator(I.SEL.inviteRedeemAction[0]).count();
      redeemOk = actions === 1 || /expired|invalid|already used|no longer valid/i.test(redeemText);
    }
    await page.goto(origin, { waitUntil: "load" });
    await I.waitFor(page, "signIn", 5000);
    const f = (passwords === 0 ? 1.25 : 0) + (passkey ? 0.5 : 0) + (sso ? 0.5 : 0) + (redeemOk ? 0.75 : 0);
    return { fraction: f / 3, measured: { passwordFields: passwords, passkeyPrimary: passkey, ssoButton: sso, inviteRedeem: redeemText },
      gaps: [passwords > 0 && `G1: the sign-in sheet still has ${passwords} password field(s) ('Use an app password'); web sign-in is passkey-only, app passwords are for TV apps`, !passkey && "G1: passkey primary missing", !sso && "G1: SSO button missing although OIDC is configured", !redeemOk && (redeem ? `G1: invite redemption screen has no single primary action or clear expired state (${redeemText})` : "G1: /#invite=<token> does not open [data-ui=invite-redeem]")] };
  });
}

// G2–G8 signed in as the administrator at 390×844.
// The hub is one task at a time (spec § 4.9): a focused top bar, a two-segment control
// (TV Code | App Password), one pane, and two Settings-style rows. G2 scores the chrome and the
// control, G3 the TV Code pane, G6 the App Password pane, G8 the Connected devices row.
async function connectHub(ctx) {
  const { page, results, origin, vp, server, playwright } = ctx;
  const gate = (id) => pending(id, "Connect hub not implemented ([data-ui=connect] missing at #/connect)");
  const top = () => page.evaluate(() => window.scrollTo(0, 0));
  const aboveFold = async (el) => { if (!el) return false; const b = await U.box(el); return b.height > 0 && b.y >= 0 && b.y + b.height <= vp.height; };
  const openHub = async () => { await page.goto(origin + "/#/connect", { waitUntil: "load" }); const h = await I.waitFor(page, "connect", 5000); if (h) { await U.settle(page); await top(); } return h; };
  const segment = (re) => page.locator(I.SEL.connectModeOption.join(", ")).filter({ hasText: re }).first();
  let hub = null;
  await results.run("G2", async () => {
    await U.gotoHome(ctx);
    const entry = await I.find(page, "connectEntry");
    const entryHome = await aboveFold(entry);
    await (await I.find(page, "tabAccount")).click();
    await U.settle(page);
    const entryAccount = !!(await I.find(page, "connectEntry"));
    hub = await openHub();
    if (!hub) return gate("G2");
    const title = (await I.find(page, "connectTitle")) || hub.locator("h1").first();
    const titleOk = /connect a tv/i.test(await text(title));
    // Focused top bar: Back + title only. The section nav pill and the sign-out avatar glyph must
    // not compete with it on a phone (spec § 4.9).
    const backOk = await visible(await I.find(page, "connectBack"));
    const navShown = await visible(await I.find(page, "nav"));
    const signOutShown = await visible(await I.find(page, "tabAccount"));
    const chrome = backOk && !navShown && !signOutShown;
    // Segmented control: exactly two options, TV Code selected by default, App Password the other.
    const mode = await I.find(page, "connectMode");
    const opts = page.locator(I.SEL.connectModeOption.join(", "));
    const labels = mode ? await opts.evaluateAll((els) => els.map((e) => ({ t: (e.innerText || e.textContent).replace(/\s+/g, " ").trim(), sel: e.getAttribute("aria-selected") === "true" || e.getAttribute("aria-pressed") === "true" || e.classList.contains("selected") }))) : [];
    const codeSel = labels.find((l) => /tv code/i.test(l.t));
    const pwSel = labels.find((l) => /app password/i.test(l.t));
    const segmented = labels.length === 2 && !!codeSel && codeSel.sel && !!pwSel && !pwSel.sel;
    // One task at a time: only the TV Code pane is on screen on open.
    const keypadShown = await visible(await I.find(page, "qcKeypad"));
    const appShown = await visible(await I.find(page, "appConnect"));
    const oneTask = keypadShown && !appShown;
    await U.screenshot(ctx, "connect-hub");
    const o = await U.overflow(page);
    results.set("E1", o.scrollWidth <= o.inner ? 1 : 0, { [`overflow@${vp.width}/connect`]: o.scrollWidth - o.inner }, [o.scrollWidth > o.inner && `E1: connect hub overflows by ${o.scrollWidth - o.inner}px at ${vp.width}`]);
    const f = (entryHome ? 0.25 : 0) + (entryAccount ? 0.25 : 0) + (titleOk ? 0.25 : 0) + (chrome ? 0.5 : backOk ? 0.15 : 0) + (segmented ? 0.5 : labels.length ? 0.2 : 0) + (oneTask ? 0.25 : 0);
    return { fraction: f / 2, measured: { entryOnHomeAboveFold: entryHome, entryOnAccount: entryAccount, hubTitle: (await text(title)).slice(0, 30), backVisible: backOk, navHiddenInHub: !navShown, signOutHiddenInHub: !signOutShown, segments: labels.map((l) => l.t + (l.sel ? "*" : "")).join(" | ") || "none", onlyTvCodePaneOnOpen: oneTask },
      gaps: [!entryHome && "G2: no [data-ui=connect-entry] above the fold on mobile Home", !entryAccount && "G2: no [data-ui=connect-entry] on Account", !titleOk && "G2: hub title is not 'Connect a TV'", !backOk && "G2: no visible [data-ui=connect-back] in the hub top bar", navShown && "G2: the section nav pill is still visible inside the hub at 390 (duplicate header chrome)", signOutShown && "G2: the sign-out avatar glyph is still visible inside the hub at 390 (duplicate header chrome)", !segmented && `G2: [data-ui=connect-mode] must have exactly 'TV Code' (selected) and 'App Password' (saw: ${labels.map((l) => l.t + (l.sel ? "*" : "")).join(" | ") || "nothing"})`, !oneTask && (appShown ? "G2: the App Password pane is visible together with the keypad; show one pane at a time" : "G2: the TV Code keypad is not visible on open")] };
  });
  if (!hub) { for (const id of ["G3", "G4", "G5", "G6", "G7", "G8"]) results.set(id, 0, gate(id).measured, gate(id).gaps, true); return; }

  const cells = () => page.locator(I.SEL.qcDigit[0]);
  const typeCode = async (code) => {
    const n = await cells().count();
    if (n !== 6) { const one = await I.find(page, "quickConnectCode"); if (one) await one.fill(code); return; }
    await cells().first().click();
    for (const ch of code) await page.keyboard.type(ch, { delay: 30 });
  };
  await results.run("G3", async () => {
    const n = await cells().count();
    if (!n) return { fraction: 0, gaps: ["G3: no [data-ui=qc-digit] keypad cells in the hub"] };
    // Wording and fit are measured before any typing, with the page at scroll 0.
    await top();
    // innerText of the hub excludes the hidden App Password pane, so this is the TV Code pane's copy.
    const paneText = await text(hub);
    const wording = TV_APPS.test(paneText) && !BAD_TV_APP.test(paneText);
    const hostEl = await I.find(page, "connectHost");
    const host = new URL(origin).host;
    const hostOk = !!hostEl && (await text(hostEl)).includes(host);
    const submit = await I.find(page, "quickConnectSubmit");
    const fold = await aboveFold(submit);
    const attrs = await cells().evaluateAll((els) => els.map((e) => ({ mode: e.inputMode || e.getAttribute("inputmode") || "", h: e.getBoundingClientRect().height, size: parseFloat(getComputedStyle(e).fontSize), max: e.maxLength })));
    const numeric = attrs.every((a) => a.mode === "numeric" || a.mode === "tel");
    const big = attrs.every((a) => a.h >= 44) && attrs.every((a) => a.size >= 32);
    await cells().first().click();
    await cells().first().fill("");
    await page.keyboard.type("7", { delay: 30 });
    const advanced = await page.evaluate((sel) => { const c = [...document.querySelectorAll(sel)]; return document.activeElement === c[1]; }, I.SEL.qcDigit[0]);
    await page.keyboard.press("Backspace");
    const back = await page.evaluate((sel) => { const c = [...document.querySelectorAll(sel)]; return document.activeElement === c[0] || (c[0].value === "" && document.activeElement === c[0]); }, I.SEL.qcDigit[0]);
    for (let i = 0; i < n; i++) await cells().nth(i).fill("").catch(() => {});
    await cells().first().click();
    await page.evaluate((sel) => {
      const el = document.querySelector(sel);
      const dt = new DataTransfer();
      dt.setData("text/plain", "135790");
      el.dispatchEvent(new ClipboardEvent("paste", { clipboardData: dt, bubbles: true, cancelable: true }));
    }, I.SEL.qcDigit[0]);
    await page.waitForTimeout(150);
    const pasted = (await cells().evaluateAll((els) => els.map((e) => e.value).join(""))) === "135790";
    for (let i = 0; i < n; i++) await cells().nth(i).fill("").catch(() => {});
    const f = (n === 6 ? 0.4 : 0) + (numeric ? 0.3 : 0) + (big ? 0.4 : 0) + (advanced ? 0.5 : 0) + (back ? 0.2 : 0) + (pasted ? 0.4 : 0) + (wording ? 0.3 : 0) + (hostOk ? 0.2 : 0) + (fold ? 0.3 : 0);
    return { fraction: f / 3, measured: { keypadCells: n, numericInputMode: numeric, cellHeightPx: Math.round(attrs[0].h), digitFontPx: attrs[0].size, autoAdvance: advanced, backspaceMovesBack: back, pasteFillsAll: pasted, namesJellyfinOrMoonfin: TV_APPS.test(paneText), saysOpenCorrosion: BAD_TV_APP.test(paneText), hostChip: hostEl ? (await text(hostEl)).slice(0, 40) : "missing", continueAboveFold: fold },
      gaps: [n !== 6 && `G3: ${n} keypad cells (need 6)`, !numeric && "G3: keypad cells are not inputmode=numeric", !big && "G3: keypad cells < 44px tall or digits < 32px", !advanced && "G3: typing a digit does not move focus to the next cell", !back && "G3: Backspace in an empty cell does not move back", !pasted && "G3: pasting a 6-digit code does not fill all cells", BAD_TV_APP.test(paneText) && "G3: the pane says 'Open Corrosion on the TV'; TVs run Jellyfin or Moonfin", !TV_APPS.test(paneText) && "G3: the TV Code helper does not name Jellyfin or Moonfin", !hostOk && `G3: no [data-ui=connect-host] chip showing the server address '${host}'`, !fold && "G3: the Continue button is not fully above the fold at 390×844 (page at scroll 0)"] };
  });

  let qc = null, picked = false;
  await results.run("G4", async () => {
    const tv = await playwright.request.newContext({ extraHTTPHeaders: { "X-Emby-Authorization": `MediaBrowser Client="${APP}", Device="${DEVICE}", DeviceId="eval-roku", Version="2.1"` } });
    qc = await tv.post(origin + "/QuickConnect/Initiate").then((r) => r.json());
    await typeCode(qc.Code);
    const preview = await I.waitFor(page, "qcDevice", 6000);
    const previewText = preview ? await text(preview) : "";
    const previewOk = new RegExp(DEVICE, "i").test(previewText) && new RegExp(APP, "i").test(previewText);
    const confirmBefore = !!(await I.find(page, "qcConfirm"));
    const picker = await I.find(page, "qcProfile");
    let options = 0;
    if (picker) {
      const opts = page.locator(I.SEL.qcProfileOption.join(", "));
      options = await opts.count();
      const tag = await picker.evaluate((e) => e.tagName.toLowerCase());
      if (tag === "select") picked = !!(await picker.selectOption({ label: PROFILE }).catch(() => null));
      else { const o = opts.filter({ hasText: PROFILE }).first(); if (await o.count()) { await o.click(); picked = true; } }
    }
    await U.screenshot(ctx, "connect-preview");
    const confirm = await I.find(page, "qcConfirm");
    if (confirm) await U.click(confirm);
    await page.waitForTimeout(600);
    const token = await tv.post(origin + "/Users/AuthenticateWithQuickConnect", { data: { Secret: qc.Secret } });
    const body = await token.json().catch(() => ({}));
    const me = body.AccessToken ? await tv.get(origin + "/Users/Me", { headers: { "X-Emby-Token": body.AccessToken } }).then((r) => r.json()).catch(() => ({})) : {};
    await tv.dispose();
    const landed = me.Name || "none";
    const asPicked = picked && landed === PROFILE;
    const f = (previewOk ? 1 : previewText ? 0.4 : 0) + (confirmBefore ? 0.25 : 0) + (picker && options >= 2 ? 0.5 : 0) + (asPicked ? 1.25 : landed !== "none" ? 0.5 : 0);
    return { fraction: f / 3, measured: { devicePreview: previewText.slice(0, 60) || "missing", profileOptions: options, pickedProfile: picked ? PROFILE : "none", tvLandedAs: landed },
      gaps: [!previewOk && `G4: no device preview naming '${DEVICE} · ${APP}' before confirm (saw: ${previewText.slice(0, 40) || "nothing"})`, !confirmBefore && "G4: no explicit [data-ui=qc-confirm] step after the preview", !(picker && options >= 2) && "G4: administrator sees no profile picker with ≥ 2 profiles", !asPicked && `G4: TV exchange landed as '${landed}' (expected the picked profile '${PROFILE}')`] };
  });
  await results.run("G5", async () => {
    const done = await I.waitFor(page, "qcDone", 6000);
    if (!done) return { fraction: 0, gaps: ["G5: no [data-ui=qc-done] confirmation state after approving"] };
    await U.settle(page);
    const t = await text(done);
    const said = /connected/i.test(t) && /put your phone away/i.test(t);
    const keypadHidden = !(await I.find(page, "qcDigit"));
    const actions = await page.locator(I.SEL.qcDoneAction[0]).count();
    const db = await U.box(done);
    const aboveFold = db.y >= 0 && db.y + db.height <= vp.height;
    await U.screenshot(ctx, "connect-done");
    const f = (said ? 1 : /connected/i.test(t) ? 0.5 : 0) + (keypadHidden ? 0.25 : 0) + (actions === 1 ? 0.5 : 0) + (aboveFold ? 0.25 : 0);
    return { fraction: f / 2, measured: { doneText: t.slice(0, 60), keypadHidden, doneActions: actions, doneAboveFold: aboveFold },
      gaps: [!said && "G5: confirmation must read 'Connected — you can put your phone away'", !keypadHidden && "G5: keypad still visible in the connected state", actions !== 1 && `G5: ${actions} actions in the connected state (need exactly one)`, !aboveFold && "G5: connected state is not fully visible at 390×844"] };
  });

  let creds = null;
  await results.run("G6", async () => {
    await openHub();
    // Switch to the App Password segment; the pane must appear and the keypad must leave.
    const seg = segment(/app password/i);
    if (!(await seg.count())) return { fraction: 0, gaps: ["G6: no 'App Password' option in [data-ui=connect-mode]"] };
    await U.click(seg);
    const panel = await I.waitFor(page, "appConnect", 4000);
    if (!panel) return { fraction: 0, gaps: ["G6: tapping 'App Password' does not show [data-ui=app-connect]"] };
    await U.settle(page);
    await top();
    const keypadGone = !(await visible(await I.find(page, "qcKeypad")));
    // Name state: one row of ≤ 4 non-duplicate chips, a name input, a Create button above the fold,
    // no copy rows and no promise about details that do not exist yet.
    const presets = page.locator(I.SEL.devicePreset[0]);
    const chips = await presets.evaluateAll((els) => els.map((e) => { const b = e.getBoundingClientRect(); return { t: (e.innerText || e.textContent).replace(/\s+/g, " ").trim(), top: Math.round(b.top), h: Math.round(b.height) }; }));
    const names = chips.map((c) => c.t);
    const lower = names.map((n) => n.toLowerCase());
    const dups = lower.filter((n, i) => lower.indexOf(n) !== i);
    const known = new Set(lower.filter((n) => PRESETS.test(n)));
    const rows = new Set(chips.map((c) => Math.round(c.top / 4))).size;
    const oneRow = chips.length > 0 && rows === 1;
    const presetsOk = known.size >= 3 && names.length <= 4 && dups.length === 0 && oneRow;
    const labelEl = await I.find(page, "appLabel");
    const labelOk = !!labelEl && /name/i.test((await labelEl.getAttribute("placeholder")) || (await labelEl.getAttribute("aria-label")) || "");
    const fieldsBefore = await page.locator(I.SEL.copyField[0]).filter({ visible: true }).count();
    const panelText = await text(panel);
    const noPromise = !BAD_PROMISE.test(panelText) && !BAD_TV_APP.test(panelText);
    const create = await I.find(page, "appPasswordCreate");
    const createFold = await aboveFold(create);
    const cleanStep = fieldsBefore === 0 && noPromise && createFold;
    await U.screenshot(ctx, "connect-password");
    const choose = presets.filter({ hasText: /channels/i }).first();
    if (await choose.count()) await U.click(choose);
    const filled = labelEl ? /channels/i.test(await labelEl.inputValue().catch(() => "")) : false;
    if (labelEl && !(await labelEl.inputValue().catch(() => ""))) await labelEl.fill("Channels Living Room").catch(() => {});
    if (create) await U.click(create);
    const end = Date.now() + 8000;
    let fields = page.locator(I.SEL.copyField[0]);
    while (Date.now() < end && (await fields.count()) < 3) await page.waitForTimeout(150);
    const n = await fields.count();
    const labels = n ? await fields.evaluateAll((els) => els.map((e) => (e.innerText || e.textContent).replace(/\s+/g, " ").trim())) : [];
    const joined = labels.join(" | ");
    const labelsOk = /server|url/i.test(joined) && /user/i.test(joined) && /password/i.test(joined);
    const buttons = page.locator(I.SEL.copyButton.join(", "));
    let copyOk = (await buttons.count()) >= 3;
    for (let i = 0; i < (await buttons.count()) && copyOk; i++) copyOk = (await U.box(buttons.nth(i))).height >= 44;
    const values = n ? await fields.evaluateAll((els) => els.map((e) => (e.querySelector('[data-ui="copy-value"], output, code, input') || e).value ?? (e.querySelector('[data-ui="copy-value"], output, code') || e).textContent.trim())) : [];
    const pick = (re) => values[labels.findIndex((l) => re.test(l))];
    creds = { user: pick(/user/i), pw: pick(/password/i) };
    const detailsText = await text(panel);
    const instruction = /jellyfin server/i.test(detailsText) && !BAD_TV_APP.test(detailsText);
    await U.screenshot(ctx, "connect-app");
    const status = await I.find(page, "connectStatus");
    const waiting = status ? /waiting/i.test(await text(status)) : false;
    let connected = false;
    if (creds.user && creds.pw) {
      const app = await playwright.request.newContext({ extraHTTPHeaders: { "X-Emby-Authorization": 'MediaBrowser Client="Channels", Device="Apple TV", DeviceId="eval-channels", Version="6"' } });
      // The merged backend signs TV apps in at the Jellyfin route; the spec's provisional /auth/password does not exist.
      await app.post(origin + "/Users/AuthenticateByName", { data: { Username: creds.user, Pw: creds.pw } }).catch(() => {});
      await app.dispose();
      connected = await page.locator(I.SEL.connectStatus[0]).filter({ hasText: /connected/i }).first().waitFor({ timeout: 10000 }).then(() => true).catch(() => false);
    }
    const f = (keypadGone ? 0.15 : 0) + (presetsOk ? 0.5 : known.size >= 3 ? 0.15 : 0) + (labelOk ? 0.15 : 0) + (cleanStep ? 0.45 : createFold ? 0.15 : 0) + (filled ? 0.1 : 0) + (n >= 3 && labelsOk ? 0.5 : n ? 0.2 : 0) + (copyOk ? 0.3 : 0) + (instruction ? 0.15 : 0) + (waiting && connected ? 0.7 : waiting ? 0.3 : 0);
    return { fraction: f / 3, measured: { keypadHiddenInAppPane: keypadGone, devicePresets: names.join(", ") || "none", presetCount: names.length, duplicatePresets: dups.join(", ") || "none", presetRows: rows, nameInput: labelOk, copyFieldsBeforeCreate: fieldsBefore, promisesDetailsEarly: BAD_PROMISE.test(panelText), createAboveFold: createFold, chipFillsName: filled, copyFields: n, copyButtons44px: copyOk, instructionNamesJellyfinServer: instruction, statusWaiting: waiting, statusConnected: connected },
      gaps: [!keypadGone && "G6: the TV Code keypad stays visible in the App Password pane", known.size < 3 && "G6: fewer than 3 known preset chips (Channels, Neptune, TellyFlip, Peloton…)", names.length > 4 && `G6: ${names.length} preset chips (at most 4)`, dups.length > 0 && `G6: duplicate preset label(s): ${[...new Set(dups)].join(", ")}`, chips.length > 0 && !oneRow && `G6: preset chips wrap onto ${rows} rows (one compact row)`, !labelOk && "G6: no [data-ui=app-label] text input with a 'Device or app name' placeholder", fieldsBefore > 0 && "G6: copy rows are shown before an app password exists", BAD_PROMISE.test(panelText) && "G6: the pane says 'enter the three details below' before any details exist", BAD_TV_APP.test(panelText + detailsText) && "G6: the pane says 'Open Corrosion on the TV'", !createFold && "G6: 'Create app password' is not fully above the fold at 390×844", !filled && "G6: tapping the Channels chip does not fill the name input", !(n >= 3 && labelsOk) && "G6: Server URL / Username / Password copy fields missing after Create", !copyOk && "G6: copy buttons missing or < 44px", !instruction && "G6: no one-line instruction naming a 'Jellyfin server' with the details", !waiting && "G6: no 'Waiting for device…' status badge", waiting && !connected && "G6: status badge did not flip to 'Connected' within 10 s of the app signing in"] };
  });

  await results.run("G7", async () => {
    const open = await I.find(page, "inviteOpen");
    if (!open) return { fraction: 0, gaps: ["G7: no [data-ui=invite-open] action in the hub"] };
    const before = ctx.external();
    await U.click(open);
    const sheet = await I.waitFor(page, "invite", 6000);
    if (!sheet) return { fraction: 0, gaps: ["G7: invite sheet ([data-ui=invite]) did not open"] };
    await U.settle(page);
    const qr = await I.find(page, "inviteQr");
    let qrOk = false, dark = 0, qrSize = 0;
    if (qr) {
      const qb = await U.box(qr);
      qrSize = Math.min(qb.width, qb.height);
      const inline = (await qr.locator("svg, canvas").count()) > 0 && (await qr.locator("img").count()) === 0;
      const png = await qr.screenshot().catch(() => null);
      if (png) {
        // Dark-module share of a QR code is near 50 %.
        dark = await ctx.scratch.evaluate(async ({ b64 }) => { const img = new Image(); img.src = "data:image/png;base64," + b64; await img.decode(); const c = document.createElement("canvas"); c.width = img.width; c.height = img.height; const x = c.getContext("2d"); x.drawImage(img, 0, 0); const d = x.getImageData(0, 0, c.width, c.height).data; let n = 0, k = 0; for (let i = 0; i < d.length; i += 4) { n++; if (d[i] + d[i + 1] + d[i + 2] < 160) k++; } return +(k / n).toFixed(2); }, { b64: png.toString("base64") });
        qrOk = inline && qrSize >= 160 && dark >= 0.3 && dark <= 0.7;
      }
    }
    const linkEl = await I.find(page, "inviteLink");
    const link = linkEl ? await text(linkEl) : "";
    const linkOk = /#invite=/.test(link) || /#invite=/.test(await text(sheet));
    const copy = !!(await I.find(page, "inviteCopy")), share = !!(await I.find(page, "inviteShare"));
    const expiry = /24\s?hours?/i.test(await text(sheet));
    const external = ctx.external() - before;
    await U.screenshot(ctx, "connect-invite");
    const f = (qrOk ? 0.75 : qr ? 0.3 : 0) + (linkOk ? 0.5 : 0) + (copy && share ? 0.25 : copy ? 0.15 : 0) + (expiry ? 0.25 : 0) + (external === 0 ? 0.25 : 0);
    return { fraction: f / 2, measured: { qrInline: qrOk, qrSizePx: Math.round(qrSize), qrDarkShare: dark, inviteLink: link.slice(0, 40) || "missing", copyAndShare: copy && share, expiryShown: expiry, externalRequests: external },
      gaps: [!qrOk && `G7: QR is not an inline svg/canvas ≥ 160px with 30–70 % dark modules (size ${Math.round(qrSize)}px, dark ${dark})`, !linkOk && "G7: invite link with #invite= not shown", !(copy && share) && "G7: Copy and Share actions missing", !expiry && "G7: 24-hour expiry not stated", external > 0 && `G7: ${external} request(s) left the server origin while rendering the invite (QR must be generated locally)`] };
  });

  await results.run("G8", async () => {
    await openHub();
    // Settings-style row with a count badge; tapping it reveals the cards in place.
    const row = await I.find(page, "devicesOpen");
    const countEl = await I.find(page, "devicesCount");
    const badge = countEl ? parseInt((await text(countEl)).replace(/\D+/g, ""), 10) : NaN;
    let cards = page.locator(I.SEL.deviceCard[0]).filter({ visible: true });
    if (row && !(await cards.count())) { await U.click(row); await U.settle(page); cards = page.locator(I.SEL.deviceCard[0]).filter({ visible: true }); }
    if (!(await cards.count())) { await (await I.find(page, "tabAccount")).click(); await U.settle(page); cards = page.locator(I.SEL.deviceCard[0]).filter({ visible: true }); }
    const n = await cards.count();
    if (!n) return { fraction: 0, gaps: [!row && "G8: no [data-ui=devices-open] 'Connected devices' row in the hub", "G8: no [data-ui=device-card] rows on Connect or Account"] };
    const rowOk = !!row && badge === n;
    const rows = await cards.evaluateAll((els, revokeSel) => els.map((e) => ({ text: (e.innerText || e.textContent).replace(/\s+/g, " ").trim(), revoke: !!e.querySelector(revokeSel) })), '[data-ui="revoke"]');
    const users = /admin|Junior|guest|house/;
    const named = rows.every((r) => users.test(r.text) && /[A-Za-z]{3,}/.test(r.text.replace(users, "")));
    const noUuid = rows.every((r) => !UUID.test(r.text));
    const revoke = rows.every((r) => r.revoke);
    const active = rows.every((r) => /ago|just now|playing now|active|today|yesterday|\d{1,2}:\d\d|\b(mon|tue|wed|thu|fri|sat|sun)/i.test(r.text));
    const distinct = new Set(rows.map((r) => r.text)).size === rows.length;
    await U.screenshot(ctx, "connect-devices");
    const f = (rowOk ? 0.4 : row ? 0.15 : 0) + (named ? 0.4 : 0) + (noUuid ? 0.4 : 0) + (revoke ? 0.4 : 0) + (active ? 0.2 : 0) + (distinct ? 0.2 : 0);
    return { fraction: f / 2, measured: { devicesRow: !!row, devicesCountBadge: Number.isNaN(badge) ? "missing" : badge, deviceCards: n, namedAppAndUser: named, noRawUuids: noUuid, revokeButtons: revoke, lastActiveShown: active, rowsDistinct: distinct, sample: rows[0].text.slice(0, 60) },
      gaps: [!row && "G8: no [data-ui=devices-open] 'Connected devices' row in the hub", row && !rowOk && `G8: [data-ui=devices-count] reads '${Number.isNaN(badge) ? "nothing" : badge}' but ${n} device card(s) are shown`, !named && "G8: device cards do not name both the app/device and the user", !noUuid && "G8: raw UUIDs shown on device cards", !revoke && "G8: cards lack a [data-ui=revoke] button", !active && "G8: no last-active / 'Playing now' line", !distinct && `G8: identical rows (e.g. '${rows[0].text.slice(0, 40)}') cannot be told apart`] };
  });
}
module.exports = { connectSignIn, connectHub };
