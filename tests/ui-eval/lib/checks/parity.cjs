// F: Functional parity against the real backend.
const I = require("../instrument.cjs");
const U = require("./util.cjs");

const ERROR = /cannot|unsupported|not supported|direct-play|incompatible|can't play/i;

// F1–F3 run signed out at the mobile viewport (the key passkey / Quick Connect device).
async function auth(ctx) {
  const { page, results, origin, server } = ctx;
  await page.goto(origin, { waitUntil: "load" });
  await results.run("F1", async () => {
    const sso = await I.waitFor(page, "sso", 5000);
    if (!sso) return { fraction: 0, gaps: ["F1: no single sign-on control on the sign-in view"] };
    await sso.click();
    const home = await I.waitFor(page, "card", 10000);
    const me = await page.request.get(origin + "/Users/Me");
    const ok = !!home && me.ok();
    if (ok) {
      // Sign out lives on Account; the top-right circle opens it.
      await (await I.find(page, "tabAccount"))?.click();
      const out = await I.waitFor(page, "signOut", 3000);
      if (out) await out.click();
      await I.waitFor(page, "signIn", 5000);
    }
    return { fraction: ok ? 1 : 0, measured: { oidcLanding: page.url().replace(origin, "") || "/", oidcSession: me.status() }, gaps: [!ok && `F1: OIDC flow ended at ${page.url()} with /Users/Me ${me.status()}`] };
  });
  await results.run("F2", async () => {
    // Bootstrap as administrator through the UI, add a passkey, sign out, sign in with it.
    const toggle = await I.find(page, "bootstrapToggle");
    if (toggle) await toggle.click();
    const key = await I.waitFor(page, "bootstrapKey", 3000);
    if (!key) return { fraction: 0, gaps: ["F2: administrator bootstrap control missing"] };
    await key.fill(server.api_key);
    await (await I.find(page, "bootstrapSubmit")).click();
    if (!(await I.waitFor(page, "card", 8000))) return { fraction: 0, gaps: ["F2: bootstrap sign-in did not reach Home"] };
    await (await I.find(page, "tabAccount")).click();
    const add = await I.waitFor(page, "addPasskey", 4000);
    if (!add) return { fraction: 0, gaps: ["F2: 'Add passkey' control missing on Account"] };
    await add.click();
    const saved = await page.locator("body").getByText(/passkey (saved|added)/i).first().waitFor({ timeout: 6000 }).then(() => true).catch(() => false);
    await (await I.find(page, "signOut")).click();
    const name = await I.waitFor(page, "signInName", 5000);
    await name.fill("admin");
    await (await I.find(page, "passkey")).click();
    const back = !!(await I.waitFor(page, "card", 10000));
    return { fraction: ((saved ? 1.5 : 0) + (back ? 1.5 : 0)) / 3, measured: { passkeyRegistered: saved, passkeySignIn: back }, gaps: [!saved && "F2: passkey registration feedback not shown", !back && "F2: passkey sign-in did not reach Home"] };
  });
  await results.run("F3", async () => {
    const qc = await page.request.post(origin + "/QuickConnect/Initiate").then((r) => r.json());
    await (await I.find(page, "tabAccount")).click();
    const code = await I.waitFor(page, "quickConnectCode", 4000);
    if (!code) return { fraction: 0, gaps: ["F3: Quick Connect code field missing"] };
    await code.fill(qc.Code);
    await (await I.find(page, "quickConnectSubmit")).click();
    const approved = await page.locator("body").getByText(/approved|authori[sz]ed/i).first().waitFor({ timeout: 5000 }).then(() => true).catch(() => false);
    const client = await ctx.playwright.request.newContext();
    const token = await client.post(origin + "/Users/AuthenticateWithQuickConnect", { data: { Secret: qc.Secret }, headers: { "X-Emby-Authorization": 'MediaBrowser Client="TV", Device="Eval", DeviceId="eval", Version="1"' } });
    const exchanged = token.ok() && !!(await token.json().catch(() => ({}))).AccessToken;
    await client.dispose();
    return { fraction: ((approved ? 1 : 0) + (exchanged ? 1 : 0)) / 2, measured: { quickConnectApproved: approved, tvTokenExchanged: exchanged }, gaps: [!approved && "F3: approval feedback not shown", !exchanged && "F3: TV client could not exchange the approved secret"] };
  });
}

// F4–F7 run signed in at the TV viewport.
async function playback(ctx) {
  const { page, results, server, vp } = ctx;
  const names = server.lib.names;
  await U.gotoHome(ctx);
  await results.run("F4", async () => {
    await U.openTitle(ctx, names.movies[0]);
    const playing = await page.waitForFunction(() => { const v = document.querySelector("video"); return v && v.currentTime > 0; }, null, { timeout: 8000 }).then(() => true).catch(() => false);
    await page.waitForTimeout(300);
    await U.screenshot(ctx, "player");
    const t = await page.evaluate(() => document.querySelector("video")?.currentTime || 0);
    await U.closePlayer(ctx);
    return { fraction: playing ? 1 : 0, measured: { vodCurrentTime: +t.toFixed(2) }, gaps: [!playing && `F4: '${names.movies[0]}' did not start playing`] };
  });
  await results.run("F5", async () => {
    await U.gotoHome(ctx);
    let profile = false, rejected = false;
    page.on("response", async (r) => {
      if (!r.url().includes("/PlaybackInfo")) return;
      try { const body = r.request().postDataJSON(); profile = profile || !!(body && (body.DeviceProfile || body.deviceProfile)); } catch {}
      try { const j = await r.json(); rejected = rejected || j.ErrorCode === "NoCompatibleStream"; } catch {}
    });
    await U.openTitle(ctx, names.hevc);
    const shown = await page.locator("body").getByText(ERROR).first().waitFor({ timeout: 8000 }).then(() => true).catch(() => false);
    await page.waitForTimeout(200);
    // The error card is a dialog: its Close button must hold focus so Enter/Escape/VoiceOver land on it.
    const focus = await page.evaluate(() => {
      const err = document.querySelector('[data-ui="player-error"], .player-error');
      const a = document.activeElement;
      return { onClose: !!(err && a && err.contains(a) && a.matches("button, a")), active: a ? a.tagName.toLowerCase() + (a.id ? "#" + a.id : "") + (a.textContent ? ":" + a.textContent.trim().slice(0, 12) : "") : "none" };
    });
    await U.screenshot(ctx, "codec-error");
    const t = await page.evaluate(() => document.querySelector("video")?.currentTime || 0);
    await U.closePlayer(ctx);
    const f = (shown && t === 0 ? 0.75 : 0) + (profile && rejected ? 0.75 : 0) + (shown && focus.onClose ? 0.5 : 0);
    return { fraction: f / 2, measured: { codecErrorShown: shown, deviceProfileSent: profile, serverNoCompatibleStream: rejected, errorCloseFocused: focus.onClose, activeElement: focus.active }, gaps: [!shown && `F5: no clear error shown for the HEVC title '${names.hevc}'`, !(profile && rejected) && "F5: PlaybackInfo was not negotiated with a browser DeviceProfile (server should answer NoCompatibleStream before the video element fails)", shown && !focus.onClose && `F5: the error card's Close button does not receive focus (active element: ${focus.active}); focus it when the card opens`] };
  });
  await results.run("F6", async () => {
    await (await I.find(page, "tabLive")).click();
    const ch = await I.waitFor(page, "channel", 6000);
    if (!ch) return { fraction: 0, gaps: ["F6: no channels on the Live TV tab"] };
    await page.waitForTimeout(400);
    const guideText = await page.locator("body").getByText("Evening Report").count();
    await U.screenshot(ctx, "live");
    const o = await U.overflow(page);
    results.set("E1", o.scrollWidth <= o.inner ? 1 : 0, { [`overflow@${vp.width}/live`]: o.scrollWidth - o.inner }, [o.scrollWidth > o.inner && `E1: live overflows by ${o.scrollWidth - o.inner}px`]);
    const cards = await I.findAll(page, "channel");
    await cards.filter({ hasText: "Local News" }).first().click();
    const started = await page.waitForFunction(() => { const v = document.querySelector("video"); return v && !v.paused && v.readyState >= 2; }, null, { timeout: 15000 }).then(() => true).catch(() => false);
    let advanced = false;
    if (started) {
      const t0 = await page.evaluate(() => document.querySelector("video").currentTime);
      advanced = await page.waitForFunction((t) => document.querySelector("video").currentTime > t + 0.25, t0, { timeout: 8000 }).then(() => true).catch(() => false);
    }
    await U.screenshot(ctx, "player-live");
    await U.closePlayer(ctx);
    return { fraction: ((started && advanced ? 1.5 : started ? 0.75 : 0) + (guideText ? 0.5 : 0)) / 2, measured: { liveStarted: started, liveAdvanced: advanced, nowPlayingShown: guideText > 0 }, gaps: [!(started && advanced) && "F6: live channel did not play / advance", !guideText && "F6: current program title not shown on the channel"] };
  });
  await results.run("F7", async () => {
    await (await I.find(page, "tabAccount")).click();
    const status = await I.waitFor(page, "serverStatus", 5000);
    let text = status ? (await status.textContent()) : "";
    if (!/healthy|guide/i.test(text)) { const btn = await I.find(page, "checkStatus"); if (btn) { await btn.click(); await page.waitForTimeout(800); text = status ? await status.textContent() : ""; } }
    await page.waitForTimeout(300);
    await U.screenshot(ctx, "account");
    const o = await U.overflow(page);
    results.set("E1", o.scrollWidth <= o.inner ? 1 : 0, { [`overflow@${vp.width}/account`]: o.scrollWidth - o.inner }, [o.scrollWidth > o.inner && `E1: account overflows by ${o.scrollWidth - o.inner}px`]);
    const ok = /tuner|slot/i.test(text) && /healthy|guide/i.test(text);
    return { fraction: ok ? 1 : 0, measured: { serverStatus: text.trim().slice(0, 60) || "missing" }, gaps: [!ok && "F7: server status (tuner slots + guide health) not visible on Account"] };
  });
}
module.exports = { auth, playback };
