// Run after cargo build. Requires playwright-core and its local Chromium build.
const { chromium } = require("playwright-core");
const fs = require("node:fs");
const { spawn } = require("node:child_process");
const { randomUUID } = require("node:crypto");
const { tmpdir } = require("node:os");
const assert = require("node:assert/strict");
const net = require("node:net");

const swipe = async (page, cdp, [x0, y0], [x1, y1]) => {
  const at = (type, x, y) => cdp.send("Input.dispatchTouchEvent", { type, touchPoints: type === "touchEnd" ? [] : [{ x, y }] });
  await at("touchStart", x0, y0);
  for (let i = 1; i <= 8; i++) await at("touchMove", x0 + ((x1 - x0) * i) / 8, y0 + ((y1 - y0) * i) / 8);
  await at("touchEnd");
};

// ---- Wave 2 UI regressions: Search, A–Z, Load more, BlurHash, hero mix, image widths ----
const PNG = Buffer.from(
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==",
  "base64",
);
// A wide 200x50 RGBA PNG: a 4:1 channel logo must fit inside its tile.
const WIDE = (() => {
  const zlib = require("node:zlib");
  const crc = (b) => {
    let c = ~0;
    for (const x of b) {
      c ^= x;
      for (let k = 0; k < 8; k++) c = (c >>> 1) ^ (0xedb88320 & -(c & 1));
    }
    return ~c >>> 0;
  };
  const chunk = (t, d) => {
    const body = Buffer.concat([Buffer.from(t), d]);
    const n = Buffer.alloc(4), c = Buffer.alloc(4);
    n.writeUInt32BE(d.length);
    c.writeUInt32BE(crc(body));
    return Buffer.concat([n, body, c]);
  };
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(200, 0);
  ihdr.writeUInt32BE(50, 4);
  ihdr.set([8, 6, 0, 0, 0], 8);
  const row = Buffer.concat([Buffer.from([0]), Buffer.alloc(200 * 4, 255)]);
  const raw = Buffer.concat(Array.from({ length: 50 }, () => row));
  return Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), chunk("IHDR", ihdr), chunk("IDAT", zlib.deflateSync(raw)), chunk("IEND", Buffer.alloc(0))]);
})();
// Malformed values the UI must shrug off, then one valid hash (28 chars) that must paint.
const HASHES = ["LEHV6n", "!!!!!!!!!!!!!!!!!!!!!!!!!!!!", 12345, null, "LEHV6nWB2yk8pyo0adR*.7kCMdnj"];
const art = (i) => ({ Backdrop: ["b" + i], Primary: "p" + i });
const L = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";
// Genres: the first twelve titles are blockbusters in all four main genres (they lead the first page);
// the rest have one or two. "Western" has two titles, under the three a shelf needs.
const MAIN = ["Action", "Comedy", "Drama", "Science Fiction"];
const library = Array.from({ length: 130 }, (_, i) => ({
  Id: "mock" + String(i).padStart(3, "0"),
  Name: i < 10 ? i + " Things" : L[(i - 10) % 26] + " Film " + i,
  Type: "Movie",
  Genres: i < 12 ? MAIN : i < 14 ? ["Western"] : [...new Set([MAIN[i % 4], MAIN[i % 3]])],
  ImageTags: { Primary: "p" + i },
  ImageBlurHashes: { Primary: { ["p" + i]: HASHES[i % HASHES.length] } },
})).sort((a, b) => a.Name.localeCompare(b.Name));
const pool = [
  ...["Movie A", "Movie B"].map((Name, i) => ({ Id: "mockm" + i, Name, Type: "Movie" })),
  ...["Show A", "Show B"].map((Name, i) => ({ Id: "mocks" + i, Name, Type: "Series", IsFolder: true })),
].map((x, i) => ({
  ...x,
  ImageTags: { Backdrop: "b" + i, Primary: "p" + i },
  // Backdrop hashes: one wrong length, one bad character, one non-string, one object.
  ImageBlurHashes: { Backdrop: { ["b" + i]: HASHES[i] }, Primary: "not-a-map" },
}));

// ---- Live TV picker mock: 16 channels in four M3U groups, wide and square logos, 5 h of overlapping guide ----
// The first three channels reuse real tuner ids (they tune the fixture stream); the rest never tune.
const GROUPS = {
  Sports: [["ESPN", "wide", "#e11d2e"], ["FS1", "wide", "#1f6feb"], ["NFL Network", "wide", "#0b3d91"], ["Golf Channel", "square", "#16a34a"]],
  News: [["CNN", "wide", "#cc0000"], ["BBC News", "square", "#bb1919"], ["Fox News", "wide", "#003366"], ["UK: Bloomberg", "wide", "#111111"]],
  Entertainment: [["HBO", "wide", "#111111"], ["AMC", "square", "#ffffff"], ["Comedy Central", "wide", "#f5c518"], ["National Geographic Wild Extra Long Channel Name HD", "wide", "#ffcc00"]],
  Kids: [["Cartoon Network", "wide", "#ffffff"], ["Nick Jr.", "square", "#ff7a00"], ["Disney Channel", "wide", "#1c3fff"], ["PBS Kids", "square", "#2ec4b6"]],
};
const SHOWS = {
  Sports: ["SportsCenter", "College Football Live", "NFL Total Access", "The Masters Replay", "NBA Today", "UFC Prelims", "Premier League Review"],
  News: ["The Situation Room", "World News Tonight", "Morning Briefing", "Markets Close", "Anderson Cooper 360", "Newsroom Live", "Global Outlook"],
  Entertainment: ["Succession", "The Last of Us", "Better Call Saul", "Planet Earth III", "Stand-Up Spotlight", "Mad Men", "Westworld"],
  Kids: ["Bluey", "Adventure Time", "Paw Patrol", "Wild Kratts", "Gumball", "Arthur", "Daniel Tiger"],
};
// A logo as an SVG: "wide" is 3:1, "square" 1:1. `light` draws white lettering with no plate, like a network bug.
function logoSvg(name, shape, fill, light) {
  const short = (shape === "wide" && name.length <= 11 ? name : name.replace(/[^A-Za-z]/g, "").slice(0, 3)).toUpperCase();
  const ink = (hex) => (parseInt(hex.slice(1, 3), 16) * 0.3 + parseInt(hex.slice(3, 5), 16) * 0.6 + parseInt(hex.slice(5, 7), 16) * 0.1 > 150 ? "#111" : "#fff");
  const [w, h] = shape === "wide" ? [240, 80] : [160, 160];
  const size = shape === "wide" ? Math.min(58, 220 / (short.length * 0.62)) : 62;
  return (
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${w} ${h}" width="${w}" height="${h}">` +
    (light ? "" : `<rect width="${w}" height="${h}" rx="${shape === "wide" ? 12 : 80}" fill="${fill}"/>`) +
    `<text x="${w / 2}" y="${h / 2 + size * 0.35}" text-anchor="middle" font-family="Helvetica, Arial" font-weight="800" font-size="${size}" fill="${light ? "#fff" : ink(fill)}">${short}</text></svg>`
  );
}
function guideMock(real, { hostile = false } = {}) {
  const T = Date.now(),
    half = 18e5,
    base = Math.floor(T / half) * half;
  const lineup = [],
    logos = {},
    guide = [];
  const order = ["Sports", "News", "Entertainment", "Kids"];
  // Interleave the groups so a filter has to reach across the list.
  const flat = [0, 1, 2, 3].flatMap((n) => order.map((g) => [g, GROUPS[g][n]]));
  flat.forEach(([group, [name, shape, fill]], i) => {
    const id = i < real.length ? real[i].Id : "fake" + String(i).padStart(2, "0") + "0".repeat(22);
    const tag = "logo" + i;
    logos[tag] = logoSvg(name, shape, fill, i % 6 === 5);
    lineup.push({
      ...(i < real.length ? real[i] : { Type: "TvChannel", MediaType: "Video", ChannelType: "TV", IsFolder: false }),
      Id: id,
      Name: hostile && i === 15 ? "Kids <b>XSS</b> & Co" : name,
      Number: String(101 + i),
      Tags: [group],
      ImageTags: i === 13 ? {} : { Primary: tag },
    });
    // Shows of 30-120 min; the airing one started up to 90 min ago, so every channel is mid-show.
    let t = base - (i % 4) * half;
    let d = (i % 4 + 2) * half;
    for (let j = 0; t < T + 6 * 36e5; j++) {
      const names = SHOWS[group];
      guide.push({
        Id: "p" + i + "-" + j,
        ChannelId: id,
        Name: names[(i + j) % names.length] + (j % 5 === 4 ? ": The Long Episode Title That Never Quite Ends" : ""),
        StartDate: new Date(t).toISOString(),
        EndDate: new Date(t + d).toISOString(),
      });
      t += d;
      d = [2, 1, 3, 4, 2, 1][(i + j) % 6] * half;
    }
  });
  // Channel 14 has no guide at all.
  const items = guide.filter((p) => p.ChannelId !== lineup[14].Id);
  const airing = items.filter((p) => Date.parse(p.StartDate) <= T && Date.parse(p.EndDate) > T);
  return { lineup, airing, guide: items, logos };
}
async function routeGuide(page, m) {
  await page.route("**/LiveTv/Channels*", (route) => route.fulfill({ json: { Items: m.lineup, TotalRecordCount: m.lineup.length } }));
  await page.route("**/LiveTv/Programs?*", (route) => {
    const q = new URL(route.request().url()).searchParams;
    if (q.get("IsAiring") === "true") return route.fulfill({ json: { Items: m.airing, TotalRecordCount: m.airing.length } });
    // Pages of at most 50, like a server that caps Limit: the guide is complete only if the client follows StartIndex.
    const start = +(q.get("StartIndex") || 0),
      limit = Math.min(50, +(q.get("Limit") || 50));
    return route.fulfill({ json: { Items: m.guide.slice(start, start + limit), TotalRecordCount: m.guide.length, StartIndex: start } });
  });
  await page.route("**/Items/*/Images/Primary*", (route) => {
    const svg = m.logos[new URL(route.request().url()).searchParams.get("tag")];
    return route.fulfill(svg ? { body: svg, contentType: "image/svg+xml" } : { status: 404 });
  });
}

async function regressions({ browser, origin, state, vodOnly }) {
  const open = async (width, setup, waitUntil = "load") => {
    const context = await browser.newContext({
      viewport: { width, height: 900 },
      hasTouch: width === 390,
      storageState: state,
    });
    const page = await context.newPage();
    page.setDefaultTimeout(6000);
    const seen = { errors: [], channels: 0, images: [], hints: [], random: [] };
    page.on("pageerror", (e) => seen.errors.push(e.message));
    page.on("console", (m) => m.type() === "error" && seen.errors.push(m.text()));
    page.on("request", (r) => {
      const u = new URL(r.url());
      if (u.pathname === "/LiveTv/Channels") seen.channels++;
      if (u.pathname === "/Search/Hints") seen.hints.push(u.search);
    });
    await page.route("**/*", (route) =>
      route.request().url().startsWith(origin + "/") ? route.fallback() : route.abort(),
    );
    await setup?.(page, seen);
    await page.goto(origin, { waitUntil });
    await page.locator("#grid").waitFor();
    return { page, seen, close: () => context.close() };
  };
  const focused = (page) => page.evaluate(() => document.activeElement?.dataset?.ui);
  const hideLive = (page) =>
    page.route("**/Users/Me", async (route) => {
      const response = await route.fetch();
      const me = await response.json();
      me.Policy = { ...me.Policy, EnableLiveTvAccess: false };
      await route.fulfill({ response, json: me });
    });
  const top = (page) => page.locator('[data-ui="search-top"] strong');

  // An uncached tab tap answers at once while the library loads: the pill moves and the old screen dims.
  // Once both Movies and Shows are cached, tapping between them switches immediately without blocking.
  {
    const { page, close } = await open(1000);
    await page.click('[data-tab="Account"]');
    await page.locator('[data-ui="account"]').waitFor();
    let release;
    const gate = new Promise((resolve) => (release = resolve));
    await page.route(/\/Items\?.*IncludeItemTypes=Series/, async (route) => {
      await gate;
      await route.continue();
    });
    await page.click('[data-tab="Series"]');
    assert.equal(await page.getAttribute('[data-tab="Series"]', "aria-current"), "page");
    assert.equal(await page.getAttribute("#stage", "aria-busy"), "true");
    release();
    await page.locator("#browse").waitFor();
    await page.waitForFunction(() => !document.getElementById("stage").hasAttribute("aria-busy"));
    // Both Movie and Series are now cached: switching back and forth must not wait on the network or dim.
    let blocked = 0;
    const blockApi = (u) =>
      u.pathname === "/Items" ||
      u.pathname === "/Items/Latest" ||
      u.pathname === "/UserItems/Resume" ||
      u.pathname === "/Shows/NextUp";
    await page.route(blockApi, (route) => {
      blocked++;
      return route.abort();
    });
    await page.click('[data-tab="Movie"]');
    assert.equal(await page.getAttribute('[data-tab="Movie"]', "aria-current"), "page");
    assert.equal(await page.getAttribute("#stage", "aria-busy"), null);
    await page.locator('#grid [data-ui="card"]').first().waitFor();
    await page.click('[data-tab="Series"]');
    assert.equal(await page.getAttribute('[data-tab="Series"]', "aria-current"), "page");
    assert.equal(await page.getAttribute("#stage", "aria-busy"), null);
    assert.equal(blocked, 0, "cached Movies <-> Shows tap issued blocking library requests");
    await page.unroute(blockApi);
    // A watch-state change marks the home cache dirty: tapping Movies still switches immediately,
    // while refreshing in the background.
    const refresh = Promise.all([
      page.waitForResponse((r) => new URL(r.url()).pathname === "/UserItems/Resume"),
      page.waitForResponse((r) => new URL(r.url()).pathname === "/Items/Latest"),
      page.waitForResponse((r) => new URL(r.url()).pathname === "/Items" && r.url().includes("IncludeItemTypes=Movie")),
    ]);
    await page.evaluate(() => document.dispatchEvent(new CustomEvent("home-stale")));
    await page.click('[data-tab="Movie"]');
    assert.equal(await page.getAttribute('[data-tab="Movie"]', "aria-current"), "page");
    assert.equal(await page.getAttribute("#stage", "aria-busy"), null);
    await refresh;
    await page.waitForTimeout(50);
    // Toggling sort after home-stale only refetches /Items and must keep the cached tab dirty.
    await page.evaluate(() => document.dispatchEvent(new CustomEvent("home-stale")));
    await Promise.all([
      page.waitForResponse((r) => new URL(r.url()).pathname === "/Items" && r.url().includes("SortBy=SortName")),
      page.click('[data-ui="sort"][data-sort="az"]'),
    ]);
    await page.waitForFunction(() => document.querySelector("#title")?.textContent === "Movies · A–Z");
    await Promise.all([
      page.waitForResponse((r) => new URL(r.url()).pathname === "/UserItems/Resume"),
      page.waitForResponse((r) => new URL(r.url()).pathname === "/Shows/NextUp"),
      page.waitForResponse((r) => new URL(r.url()).pathname === "/Items" && r.url().includes("IncludeItemTypes=Series")),
      page.click('[data-tab="Series"]'),
    ]);
    await page.waitForTimeout(50);
    const staleAfterSort = Promise.all([
      page.waitForResponse((r) => new URL(r.url()).pathname === "/UserItems/Resume"),
      page.waitForResponse((r) => new URL(r.url()).pathname === "/Items" && r.url().includes("IncludeItemTypes=Movie")),
    ]);
    await page.click('[data-tab="Movie"]');
    assert.equal(await page.getAttribute("#stage", "aria-busy"), null);
    await staleAfterSort;
    await page.waitForTimeout(50);
    // Toggling sort after a library refresh must not stamp a cleared cache entry as fresh.
    await page.evaluate(() => document.dispatchEvent(new CustomEvent("home-stale", { detail: { library: true } })));
    await Promise.all([
      page.waitForResponse((r) => new URL(r.url()).pathname === "/Items" && r.url().includes("SortBy=DateCreated")),
      page.click('[data-ui="sort"][data-sort="recent"]'),
    ]);
    await page.waitForFunction(() => document.querySelector("#title")?.textContent === "Recently Added");
    await Promise.all([
      page.waitForResponse((r) => new URL(r.url()).pathname === "/Items" && r.url().includes("IncludeItemTypes=Series")),
      page.click('[data-tab="Series"]'),
    ]);
    await page.waitForFunction(() => !document.getElementById("stage").hasAttribute("aria-busy"));
    await Promise.all([
      page.waitForResponse((r) => new URL(r.url()).pathname === "/UserItems/Resume"),
      page.click('[data-tab="Movie"]'),
    ]);
    await page.waitForFunction(() => !document.getElementById("stage").hasAttribute("aria-busy"));
    // A late sort response arriving after a tab switch must not overwrite the active tab or cache.
    let releaseSort;
    const sortGate = new Promise((resolve) => (releaseSort = resolve));
    const holdSort = (u) =>
      u.pathname === "/Items" && u.searchParams.get("IncludeItemTypes") === "Movie" && u.searchParams.get("SortBy") === "SortName";
    await page.route(holdSort, async (route) => {
      await sortGate;
      await route.continue();
    });
    const heldSort = page.waitForRequest((r) => holdSort(new URL(r.url())));
    await page.click('[data-ui="sort"][data-sort="az"]');
    await heldSort;
    await page.click('[data-tab="Series"]');
    assert.equal(await page.getAttribute('[data-tab="Series"]', "aria-current"), "page");
    const lateSortDone = page.waitForResponse((r) => holdSort(new URL(r.url())));
    releaseSort();
    await lateSortDone;
    await page.unroute(holdSort);
    await page.waitForTimeout(100);
    assert.equal(await page.getAttribute('[data-tab="Series"]', "aria-current"), "page");
    assert.equal(await page.locator("#title").textContent(), "Recently Added");
    const refetchAz = page.waitForResponse((r) => new URL(r.url()).pathname === "/UserItems/Resume");
    await page.click('[data-tab="Movie"]');
    await refetchAz;
    await close();
  }

  // Initial render with no featured backdrops must mark #browse as data-bare so shelves clear the fixed nav.
  {
    const { page, seen, close } = await open(1000, async (page) => {
      await page.route("**/Items/Latest?*", (route) => route.fulfill({ json: [] }));
      await page.route(
        (u) => u.pathname === "/Items" && u.searchParams.get("IncludeItemTypes") === "Movie,Series",
        (route) => route.fulfill({ json: { Items: [], TotalRecordCount: 0 } }),
      );
    });
    assert.equal(await page.getAttribute("#hero", "hidden"), "");
    assert.equal(await page.getAttribute("#browse", "data-bare"), "");
    assert.deepEqual(seen.errors, []);
    await close();
  }

  // Search without Live TV: no guide request, a stale response never wins, keys work.
  const quiet = await open(1280, hideLive);
  {
    const { page, seen } = quiet;
    await page.keyboard.press("/");
    await page.waitForFunction(() => document.activeElement?.dataset.ui === "search-input");
    assert.equal(new URL(page.url()).hash, "#/search");
    const input = page.locator('[data-ui="search-input"]');
    let release;
    const gate = new Promise((resolve) => (release = resolve));
    await page.route(/\/Search\/Hints\?SearchTerm=sam(&|$)/, async (route) => {
      await gate;
      await route.continue();
    });
    const held = page.waitForRequest((r) => r.url().includes("SearchTerm=sam"));
    await input.fill("sam");
    await held;
    await input.fill("blue");
    await top(page).filter({ hasText: "Blue" }).waitFor();
    release();
    await page.waitForResponse((r) => r.url().includes("SearchTerm=sam"));
    await page.waitForTimeout(300);
    assert.equal(await top(page).textContent(), "Blue", "stale hints overwrote newer results");
    assert.ok(seen.hints.every((q) => /Limit=36/.test(q)));
    // Arrow/Enter/Escape: field → result → field, Escape clears, then closes.
    await page.keyboard.press("ArrowDown");
    assert.equal(await focused(page), "search-top");
    await page.keyboard.press("ArrowUp");
    assert.equal(await focused(page), "search-input");
    await page.keyboard.press("Escape");
    assert.equal(await input.inputValue(), "");
    await page.keyboard.press("Escape");
    await page.waitForFunction(() => document.querySelector("#search").hidden);
    // Enter on a result opens it; Back returns to Search with the results.
    await page.click('[data-ui="search-entry"]');
    await input.fill("blue");
    await top(page).waitFor();
    await page.keyboard.press("ArrowDown");
    await page.keyboard.press("Enter");
    await page.locator('[data-ui="detail-title"]').waitFor();
    await page.goBack();
    await top(page).waitFor();
    assert.equal(seen.channels, 0, "Live TV off: search must not fetch /LiveTv/Channels");
    assert.deepEqual(seen.errors, []);
  }
  await quiet.close();

  // Live TV on: a failed guide fetch is retried, not cached.
  if (!vodOnly) {
    let calls = 0;
    const live = await open(1280, (page) =>
      page.route("**/LiveTv/Channels", (route) => (calls++ ? route.fallback() : route.abort())),
    );
    const { page } = live;
    await page.keyboard.press("/");
    const input = page.locator('[data-ui="search-input"]');
    await input.fill("new");
    await page.waitForResponse((r) => r.url().includes("SearchTerm=new"));
    await input.fill("news");
    await page.locator('[data-ui="search-top"]').filter({ hasText: "News" }).waitFor();
    assert.equal(calls, 2);
    assert.equal(live.seen.errors.filter((e) => !/ERR_FAILED/.test(e)).length, 0);
    await live.close();
  }

  // Mocked library: mixed hero, hostile BlurHashes, viewport widths, A–Z and Load more.
  for (const [width, hero, poster] of [[1920, 1920, 480], [390, 780, 280]]) {
    let releaseImage;
    const imageGate = new Promise((resolve) => (releaseImage = resolve));
    const mock = await open(width, async (page, seen) => {
      await page.route("**/Items/Latest?**", (route) => {
        const q = new URL(route.request().url()).searchParams;
        const grouped = q.get("IncludeItemTypes") === "Movie,Series" && q.get("GroupItems") === "true";
        const show = { ...pool[2], Id: "new-series", Name: "New Series" };
        return route.fulfill({ json: grouped ? [show, pool[0]] : [pool[0]] });
      });
      await page.route("**/Items/*/Images/**", async (route) => {
        const url = route.request().url();
        seen.images.push(url);
        if (new URL(url).pathname.includes("/mock004/Images/Primary")) await imageGate;
        return route.fulfill({ body: PNG, contentType: "image/png" });
      });
      await page.route(
        (u) => u.pathname === "/Items",
        (route) => {
          const q = new URL(route.request().url()).searchParams;
          const types = q.get("IncludeItemTypes");
          if (types === "Movie,Series")
            return route.fulfill({ json: { Items: pool, TotalRecordCount: pool.length } });
          if (types !== "Movie") return route.fallback();
          if (q.get("SortBy") === "Random") {
            seen.random.push(q.get("Limit") + "|" + q.get("Seed"));
            return route.fulfill({ json: { Items: [...library].reverse().slice(0, +q.get("Limit")), TotalRecordCount: library.length } });
          }
          const start = +(q.get("StartIndex") || 0);
          const limit = q.get("Limit") ? +q.get("Limit") : library.length;
          // Ignores NameStartsWith / NameLessThan, like a server that predates them.
          return route.fulfill({
            json: { Items: library.slice(start, start + limit), TotalRecordCount: library.length, StartIndex: start },
          });
        },
      );
    }, "domcontentloaded");
    const { page, seen } = mock;
    await page.locator("#grid [data-ui=card]").first().waitFor();
    // A slow, valid image paints its placeholder on intersection. Fast loads can skip it entirely.
    const slow = page.locator('#grid [data-id="mock004"] .art');
    try {
      await slow.scrollIntoViewIfNeeded();
      await slow.locator("canvas.blur").waitFor({ state: "attached" });
      const painted = await page.locator("#grid .art canvas.blur").count();
      assert.ok(painted > 0 && painted < 60, "blurhash painted " + painted);
    } finally {
      releaseImage();
    }
    await page.evaluate(() => scrollTo(0, 0));
    const dots = await page.locator(".dot").evaluateAll((d) => d.map((x) => x.ariaLabel));
    assert.equal(dots[0], "Show New Series");
    assert.ok(dots.some((d) => /Movie/.test(d)) && dots.some((d) => /Show/.test(d)), "hero is not mixed: " + dots);
    await page.waitForTimeout(300);
    const widths = (kind) => seen.images.filter((u) => u.includes("/Images/" + kind)).map((u) => u.match(/maxWidth=(\d+)/)[1]);
    assert.ok(widths("Backdrop").includes(String(hero)), "hero width " + widths("Backdrop"));
    assert.ok(widths("Primary").every((w) => w === String(poster)) && widths("Primary").length, "poster width " + widths("Primary"));
    assert.ok(seen.images.every((u) => /format=jpg/.test(u) && /tag=/.test(u)));
    if (width === 390) {
      const cdp = await page.context().newCDPSession(page);
      const selected = (i) =>
        page.waitForFunction((label) => "Show " + document.querySelector("#feature").textContent === label, dots[i]);
      await selected(0);
      await swipe(page, cdp, [290, 210], [90, 220]);
      await selected(1);
      await swipe(page, cdp, [90, 210], [290, 210]);
      await selected(0);
      await swipe(page, cdp, [90, 210], [290, 210]);
      await selected(dots.length - 1);
      await swipe(page, cdp, [200, 320], [210, 130]);
      await page.waitForFunction(() => scrollY > 0);
      await selected(dots.length - 1);
    }
    if (width === 1920) {
      // Genre shelves: A to Z, three titles at least, every title in each of its genres, and no shelf opens
      // on a card already shown in the first six of Recently Added, Up Next or an earlier shelf.
      const shelves = () =>
        page.evaluate(() =>
          [...document.querySelectorAll("#shelves .shelf-section")].slice(1).map((s) => ({
            title: s.querySelector("h2").textContent,
            ids: [...s.querySelectorAll("[data-ui=card]")].map((c) => c.dataset.id),
          })),
        );
      const rows = await shelves();
      assert.deepEqual(rows.map((r) => r.title), MAIN, "Western has two titles and no shelf");
      const today = await page.evaluate(() => import("/compose.js").then((m) => m.dayKey()));
      assert.deepEqual(seen.random, ["300|" + today], "one random sample of 300, seeded with the day");
      const above = new Set(
        await page.evaluate(() => [
          ...[...document.querySelectorAll("#grid [data-ui=card]")].slice(0, 6).map((c) => c.dataset.id),
          ...[...document.querySelectorAll("#continue [data-ui=card]")].map((c) => c.dataset.id),
        ]),
      );
      assert.equal(above.size >= 6, true);
      for (const r of rows) {
        const lead = r.ids.slice(0, 6);
        assert.deepEqual(lead.filter((id) => above.has(id)), [], r.title + " opens on a card shown above it");
        lead.forEach((id) => above.add(id));
        assert.deepEqual([...r.ids].sort(), library.filter((m) => m.Genres.includes(r.title)).map((m) => m.Id).sort(), r.title + " lost or repeated a title");
      }
      // The order holds for the day: back to Movies, same shelves, no second sample.
      const genreTitles = (t) =>
        page.waitForFunction((t) => [...document.querySelectorAll("#shelves .shelf-title")].slice(1).map((x) => x.textContent).join("|") === t, t);
      await page.click('[data-tab="Series"]');
      await genreTitles("");
      await page.click('[data-tab="Movie"]');
      await genreTitles(MAIN.join("|"));
      assert.deepEqual(await shelves(), rows, "genre shelves reshuffled within the day");
      assert.deepEqual(seen.random, ["300|" + today], "the daily sample was fetched again");
      assert.equal(await page.locator("#grid [data-ui=card]").count(), 60);
      await Promise.all([
        page.waitForRequest((r) => /StartIndex=60/.test(r.url()) && /Limit=60/.test(r.url())),
        page.click('[data-ui="load-more"]'),
      ]);
      await page.waitForFunction(() => document.querySelectorAll("#grid [data-ui=card]").length === 120);
      await page.click('[data-ui="load-more"]');
      await page.waitForFunction(() => document.querySelectorAll("#grid [data-ui=card]").length === 130);
      assert.equal(await page.locator('[data-ui="load-more"]').count(), 0);
      const names = async () => page.locator("#grid [data-ui=card] strong").allTextContents();
      await page.locator('[data-ui="az"][data-letter="S"]').click();
      await page.waitForFunction(() => document.querySelector("#title").textContent.endsWith("· S"));
      const s = await names();
      assert.deepEqual(s, library.filter((m) => m.Name.startsWith("S")).map((m) => m.Name));
      await page.locator('[data-ui="az"][data-letter="#"]').click();
      await page.waitForFunction(() => document.querySelector("#title").textContent.endsWith("· #"));
      assert.equal((await names()).length, 10);
      await page.locator('[data-ui="az"][data-letter=""]').click();
      await page.waitForFunction(() => document.querySelectorAll("#grid [data-ui=card]").length === 60);
      // Arrow keys move along the strip; Enter picks.
      await page.locator('[data-ui="az"][data-letter="G"]').focus();
      await page.keyboard.press("ArrowRight");
      assert.equal(await page.evaluate(() => document.activeElement.dataset.letter), "H");
      await page.keyboard.press("Enter");
      await page.waitForFunction(() => document.querySelector("#title").textContent.endsWith("· H"));
    }
    assert.deepEqual(seen.errors, []);
    await mock.close();
  }
}

// ---- Shared composition rules (web/compose.js) against vectors from the Apple HomeComposer and GuideGrid ----
async function composeRules({ browser, origin, state }) {
  const context = await browser.newContext({ storageState: state });
  const page = await context.newPage();
  await page.route("**/*", (route) => (route.request().url().startsWith(origin + "/") ? route.fallback() : route.abort()));
  await page.goto(origin);
  const r = await page.evaluate(async () => {
    const m = await import("/compose.js");
    const ids = Array.from({ length: 12 }, (_, i) => "t" + i);
    const item = (id, genres) => ({ Id: id, Genres: genres });
    const shared = Array.from({ length: 10 }, (_, i) => item("b" + (i + 1), ["Action", "Adventure", "Science Fiction"]));
    const solo = ["Action", "Adventure", "Science Fiction"].flatMap((g) => Array.from({ length: 10 }, (_, i) => item(g.slice(0, 3) + (i + 1), [g])));
    const shelves = (day, list = [...shared, ...solo]) => m.genreShelves(list, day, shared.slice(0, 3)).map((s) => [s.title, s.items.map((i) => i.Id).join(",")]);
    // GuideGridTests fixture: a 2 h window from 21:00Z.
    const at = (hm) => "2026-12-21T" + hm + ":00Z";
    const p = (id, ch, a, b) => ({ Id: id, Name: "Show " + id, ChannelId: ch, StartDate: at(a), EndDate: at(b) });
    const start = Date.parse(at("21:00")), end = start + 2 * 3600e3;
    const rows = m.gridRows(
      [{ Id: "c1" }, { Id: "c2" }, { Id: "c3" }],
      [p("a", "c1", "19:15", "22:15"), p("b", "c1", "22:15", "22:30"), p("c", "c1", "22:45", "23:45"), p("old", "c1", "18:00", "19:00"), p("x", "c2", "21:00", "21:30"), p("y", "c2", "21:20", "22:00")],
      start,
      end,
    );
    const airingById = m.airingByChannel([{ ChannelId: "c1", Id: "first" }, { ChannelId: "c1", Id: "later" }]);
    const cells = (row) => row.cells.map((c) => [c.program?.Id ?? "gap", (c.end - c.start) / 60e3, c.continued]);
    const a = rows[0].cells[0];
    return {
      indexed: [airingById.get("c1").Id, airingById.has("c2")],
      shuffles: ["2026-12-20|Action", "2026-12-21|Action", "2026-12-20|Science Fiction", "2026-12-20|Comédie"].map((seed) => m.shuffle(ids, seed).join(",")),
      shelves: shelves("2026-12-20"),
      again: JSON.stringify(shelves("2026-12-20")) === JSON.stringify(shelves("2026-12-20")),
      // The shelves must not follow the order the titles arrive in.
      reversed: JSON.stringify(shelves("2026-12-20", [...solo, ...shared].reverse())) === JSON.stringify(shelves("2026-12-20")),
      tomorrow: JSON.stringify(shelves("2026-12-21")) !== JSON.stringify(shelves("2026-12-20")),
      ranks: ["2026-12-21|Drama|m1", "2026-12-21|Drama|m2", "2026-12-21|m1", ""].map((k) => String(m.rank(k))),
      drama: [8, 9].map((n) => m.genreShelves(Array.from({ length: n }, (_, i) => item("m" + (i + 1), ["Drama"])), "2026-12-21")[0].items.map((i) => i.Id)),
      small: m.genreShelves([item("1", ["Drama"]), item("2", ["Drama"]), item("3", [""]), item("4", [""]), item("5", [""])], "d").map((s) => s.title),
      day: m.dayKey(new Date(2026, 0, 5)),
      slot: [m.slotStart(Date.parse("2026-12-21T21:17:42Z")), m.slotStart(Date.parse("2026-12-21T21:45:00Z"))].map((t) => new Date(t).toISOString()),
      rows: rows.map(cells),
      covered: rows.every((row) => row.cells[0].start === start && row.cells.at(-1).end === end && new Set(row.cells.map((c) => c.id)).size === row.cells.length),
      cellAt: [m.cellAt(rows[0], start + 600e3).program?.Id, m.cellAt(rows[1], end + 600e3).program],
      airing: [m.isAiring(a, Date.parse(at("22:00"))), m.isAiring(a, Date.parse(at("22:20"))), m.isAiring(rows[0].cells.at(-2), start)],
      names: ["US: ESPN", "USA | Nick Jr", "UK:BBC One", "USA NICK JR", "Peacock 1:", "US: "].map(m.displayName),
    };
  });
  assert.deepEqual(r.indexed, ["first", false]);
  // Shared rank vectors (HomeComposer.rank, Android TV, server Seed): a new title takes its own spot.
  assert.deepEqual(r.ranks, ["13204314138053317407", "14845257111727424823", "9941058526492039250", "14087677454934409008"]);
  assert.deepEqual(r.drama, [
    ["m6", "m8", "m5", "m4", "m7", "m3", "m1", "m2"],
    ["m6", "m8", "m5", "m9", "m4", "m7", "m3", "m1", "m2"],
  ]);
  // Generated by HomeComposer.seededShuffle and genreShelves (Swift) for the same inputs.
  assert.deepEqual(r.shuffles, [
    "t6,t5,t1,t0,t4,t7,t11,t8,t10,t3,t9,t2",
    "t1,t4,t11,t10,t5,t7,t6,t8,t0,t9,t2,t3",
    "t6,t4,t5,t3,t1,t0,t7,t9,t11,t2,t8,t10",
    "t11,t6,t5,t7,t4,t9,t8,t1,t2,t10,t3,t0",
  ]);
  assert.deepEqual(r.shelves, [
    ["Action", "Act1,Act6,Act4,b4,b9,Act8,b7,Act3,Act10,Act9,Act7,b5,b10,Act5,Act2,b6,b8,b3,b1,b2"],
    ["Adventure", "b7,Adv7,b10,b5,Adv10,Adv9,Adv5,Adv2,Adv6,Adv4,Adv8,b8,Adv3,Adv1,b6,b1,b4,b9,b2,b3"],
    ["Science Fiction", "Sci10,Sci6,Sci1,Sci7,Sci2,Sci9,Sci4,Sci3,b6,Sci5,b8,Sci8,b5,b9,b4,b7,b10,b2,b3,b1"],
  ]);
  assert.ok(r.again && r.tomorrow, "genre shelves are stable for the day and change the next");
  assert.ok(r.reversed, "the same titles in reversed order give identical shelves");
  assert.deepEqual(r.small, [], "a shelf needs three titles; an empty genre never counts");
  assert.equal(r.day, "2026-01-05");
  assert.deepEqual(r.slot, ["2026-12-21T21:00:00.000Z", "2026-12-21T21:30:00.000Z"]);
  assert.deepEqual(r.rows, [
    [["a", 75, true], ["b", 15, false], ["gap", 15, false], ["c", 15, false]],
    [["x", 30, false], ["y", 30, true], ["gap", 60, false]],
    [["gap", 120, false]],
  ]);
  assert.ok(r.covered, "every row covers the window with unique cell ids");
  assert.deepEqual(r.cellAt, ["a", null]);
  assert.deepEqual(r.airing, [true, false, false]);
  assert.deepEqual(r.names, ["ESPN", "Nick Jr", "BBC One", "USA NICK JR", "Peacock 1:", "US:"]);
  await context.close();
}

// ---- brief outages: a title reopens in place after a 503, and a GET repeats ----
async function outages({ browser, origin, state }) {
  const context = await browser.newContext({ viewport: { width: 1280, height: 800 }, storageState: state });
  // Each scenario plays the same title on its own page, so their waits overlap.
  const open = async (stream, { start = true } = {}) => {
    const page = await context.newPage();
    page.setDefaultTimeout(20_000);
    const at = { mode: stream, asked: 0 };
    await page.route("**/*", (route) => (route.request().url().startsWith(origin + "/") ? route.fallback() : route.abort()));
    await page.route(/\/Videos\/[^/]+\/stream/, (route) => {
      at.asked++;
      if (at.mode === "down") return route.fulfill({ status: 503 });
      if (at.mode === "garbage") return route.fulfill({ status: 200, contentType: "video/mp4", body: "not a video" });
      return route.fallback();
    });
    await page.goto(origin);
    await page.locator("#grid").getByText("Blue", { exact: true }).click();
    await page.click('[data-ui="detail-play"]');
    const card = page.locator('[data-ui="player-error"]');
    const moving = (past = 0) => page.waitForFunction((t) => { const v = document.querySelector("video"); return !v.paused && v.currentTime > t; }, past);
    // Drops the playing stream and answers where it was.
    const drop = () => {
      at.mode = "down";
      return page.evaluate(() => {
        // What Chromium does when the connection drops: a network error, then a pause of its own.
        const v = document.querySelector("video");
        Object.defineProperty(v, "error", { configurable: true, get: () => ({ code: 2 }) });
        v.addEventListener("emptied", () => delete v.error, { once: true });
        v.pause();
        v.dispatchEvent(new Event("error"));
        return v.currentTime;
      });
    };
    const press = () => page.evaluate(() => document.querySelector("#player [data-act=toggle]").click());
    const until = async (n) => { for (let i = 0; i < 400 && at.asked < n; i++) await page.waitForTimeout(25); assert.ok(at.asked >= n, "stream requests: " + at.asked); };
    if (start) await moving();
    return { page, at, card, moving, drop, press, until };
  };
  const quiet = async ({ page, at }) => {
    const asked = at.asked;
    await page.waitForTimeout(1500);
    assert.equal(at.asked, asked, "the stream reopened by itself");
  };
  await Promise.all([
    // Down before the first frame, then back.
    (async () => {
      const s = await open("down", { start: false });
      await s.until(3);
      assert.ok(await s.card.isHidden());
      s.at.mode = "up";
      await s.moving();
      assert.ok(await s.card.isHidden());
      await s.page.close();
    })(),
    // Down mid-play: same spot, no card.
    (async () => {
      const s = await open("up");
      const before = await s.drop();
      await s.page.waitForTimeout(300);
      s.at.mode = "up";
      await s.moving(before);
      assert.ok(await s.card.isHidden());
      // A pause holds the reconnect until Play.
      await s.drop();
      await s.press();
      await quiet(s);
      s.at.mode = "up";
      await s.press();
      await s.moving(before);
      // Closing cancels it.
      await s.drop();
      await s.page.waitForTimeout(300);
      await s.page.evaluate(() => document.querySelector("#stop").click());
      await quiet(s);
      await s.page.close();
    })(),
    // Down for good: a connection message with Retry, which plays once the server is back.
    (async () => {
      const s = await open("down", { start: false });
      await s.card.getByText("Playback stopped").waitFor();
      assert.match(await s.card.textContent(), /Check the connection/);
      assert.doesNotMatch(await s.card.textContent(), /cannot direct-play/);
      const retry = s.card.locator('[data-ui="player-retry"]');
      assert.ok(await retry.evaluate((b) => b === document.activeElement));
      s.at.mode = "up";
      await retry.click();
      await s.moving();
      assert.ok(await s.card.isHidden());
      await s.page.close();
    })(),
    // A stall with no error event, as Safari does.
    (async () => {
      const s = await open("up");
      const asked = s.at.asked;
      await s.page.evaluate(() => {
        const v = document.querySelector("video");
        v.loop = true;
        const stuck = { readyState: 2, paused: false, ended: false, currentTime: 0.1 };
        const set = () => { for (const k in stuck) delete v[k]; };
        for (const k in stuck) Object.defineProperty(v, k, { configurable: true, get: () => stuck[k], set });
      });
      await s.until(asked + 1);
      await s.moving();
      await s.page.close();
    })(),
    // A file the browser cannot decode fails at once, with no retries.
    (async () => {
      const s = await open("garbage", { start: false });
      await s.card.getByText(/cannot direct-play/).waitFor({ timeout: 4000 });
      assert.equal(await s.card.locator('[data-ui="player-retry"]').count(), 0);
      await quiet(s);
      await s.page.close();
    })(),
    // api(): GETs repeat, POSTs do not unless asked, and the tries are bounded.
    (async () => {
      const page = await context.newPage();
      const asked = {};
      await page.goto(origin);
      await page.route("**/outage/*", (route) => {
        const name = route.request().url().split("/").pop();
        asked[name] = (asked[name] || 0) + 1;
        if (name === "blip" && asked[name] === 2) return route.abort("connectionreset");
        return name === "blip" && asked[name] > 2 ? route.fulfill({ json: { ok: true } }) : route.fulfill({ status: name === "missing" ? 404 : 503 });
      });
      const result = await page.evaluate(async () => {
        const { api } = await import("/api.js");
        const status = (p) => p.then(() => 200, (e) => e.status);
        return Promise.all([status(api("/outage/blip")), status(api("/outage/gone")), status(api("/outage/missing")), status(api("/outage/post", "POST", {}))]);
      });
      assert.deepEqual(result, [200, 503, 404, 503]);
      assert.deepEqual(asked, { blip: 3, gone: 4, missing: 1, post: 1 });
      await page.close();
    })(),
  ]);
  await context.close();
}

// ---- Subtitles: every Subtitle stream with a DeliveryUrl becomes a track, embedded or sidecar ----
async function subtitleTracks({ browser, origin, state }) {
  const context = await browser.newContext({ viewport: { width: 1280, height: 800 }, storageState: state });
  const page = await context.newPage();
  page.setDefaultTimeout(6000);
  await page.route("**/*", (route) => (route.request().url().startsWith(origin + "/") ? route.fallback() : route.abort()));
  await page.route("**/Items/*/PlaybackInfo*", async (route) => {
    const response = await route.fetch();
    const info = await response.json();
    const source = info.MediaSources[0];
    const at = (i) => "/Videos/" + source.Id + "/" + source.Id + "/Subtitles/" + i + "/Stream.vtt";
    source.MediaStreams = [
      ...source.MediaStreams,
      { Type: "Subtitle", IsExternal: false, Codec: "subrip", Language: "eng", DisplayTitle: "English - SUBRIP", DeliveryMethod: "External", DeliveryUrl: at(7) },
      { Type: "Subtitle", IsExternal: true, Codec: "vtt", Language: "spa", DeliveryMethod: "External", DeliveryUrl: at(8) },
      { Type: "Subtitle", IsExternal: false, Codec: "PGSSUB", Language: "fra" },
      { Type: "Audio", IsExternal: false, Codec: "aac", Language: "deu", DeliveryUrl: at(9) },
    ];
    await route.fulfill({ response, json: info });
  });
  await page.route("**/Subtitles/*/Stream.vtt*", (route) => route.fulfill({ body: "WEBVTT\n\n00:00.000 --> 00:01.000\nHi\n", contentType: "text/vtt" }));
  // A title in progress: Resume, plus Start Over beside it as on the Apple clients.
  await page.route(/\/Items\/[^/?]+$/, async (route) => {
    if (route.request().method() !== "GET") return route.fallback();
    const response = await route.fetch();
    const item = await response.json();
    item.UserData = { ...item.UserData, PlaybackPositionTicks: 600_000_000 };
    await route.fulfill({ response, json: item });
  });
  await page.goto(origin);
  await page.locator("#grid").getByText("Blue", { exact: true }).click();
  await page.locator('[data-ui="detail-start-over"]').waitFor();
  assert.match(await page.locator('[data-ui="detail-play"]').textContent(), /Resume/);
  // Start Over, Watched and Favorite are round glyphs that open into labeled pills on focus, and only the
  // focused button is white, as on Apple TV.
  const acts = page.locator("#detail .actions .act");
  assert.deepEqual(await acts.evaluateAll((b) => b.map((x) => x.getAttribute("aria-label"))), ["Start Over", "Mark as Watched", "Favorite"]);
  const fav = acts.nth(2);
  const box = await fav.boundingBox();
  assert.ok(Math.abs(box.width - box.height) < 2, "round until focused: " + box.width + "x" + box.height);
  assert.ok(await fav.locator(".act-label").isHidden());
  await page.locator('[data-ui="detail-play"]').focus();
  await page.keyboard.press("Tab");
  await page.keyboard.press("Tab");
  await page.keyboard.press("Tab");
  assert.equal(await page.evaluate(() => document.activeElement.getAttribute("aria-label")), "Favorite");
  assert.ok(await fav.locator(".act-label").isVisible(), "focus opens the label");
  await page.waitForTimeout(400);
  const fill = (sel) => page.locator(sel).evaluate((e) => getComputedStyle(e).backgroundColor);
  assert.equal(await fill('#detail .actions .act[aria-label="Favorite"]'), "rgb(255, 255, 255)");
  assert.notEqual(await fill('[data-ui="detail-play"]'), "rgb(255, 255, 255)", "Play gives up its white fill");
  await page.click('[data-ui="detail-start-over"]');
  await page.waitForFunction(() => document.querySelectorAll("video track").length > 0);
  assert.ok((await page.evaluate(() => document.querySelector("video").currentTime)) < 5, "Start Over plays from the start");
  const tracks = await page.locator("video track").evaluateAll((t) => t.map((x) => [x.label, new URL(x.src).pathname.split("/").at(-2)]));
  // Labels prefer DisplayTitle, then Language.
  assert.deepEqual(tracks, [["English - SUBRIP", "7"], ["spa", "8"]], "embedded text and sidecar subtitles, no image or audio streams");
  await page.click("#stop");
  await context.close();
}

// ---- Autoplay: an ended episode rolls into the next one; "Ask if I'm still watching" asks first ----
async function autoplay({ browser, origin, state }) {
  const context = await browser.newContext({ viewport: { width: 1280, height: 800 }, storageState: state });
  const page = await context.newPage();
  page.setDefaultTimeout(8000);
  await page.route("**/*", (route) => (route.request().url().startsWith(origin + "/") ? route.fallback() : route.abort()));
  await page.goto(origin);
  const blue = await page.evaluate(() =>
    import("/api.js").then(({ api }) => api("/Items/Latest?Limit=20&IncludeItemTypes=Movie")).then((r) => r.find((i) => i.Name === "Blue").Id),
  );
  // Three episodes of one show out of order: each plays the 3 s fixture.
  const ep = (n) => ({ Id: "ep" + n, Name: "Part " + n, Type: "Episode", SeriesId: "show1", SeriesName: "Show", ParentIndexNumber: 1, IndexNumber: n, UserData: { PlaybackPositionTicks: 0 } });
  const episodes = [ep(3), ep(1), ep(2)];
  let listed = 0;
  await page.route("**/Shows/show1/Episodes*", (route) => (listed++, route.fulfill({ json: { Items: episodes, TotalRecordCount: 3 } })));
  await page.route(/\/Items\/ep\d\/PlaybackInfo/, (route) => route.continue({ url: route.request().url().replace(/ep\d/, blue) }));
  await page.route("**/Sessions/Playing*", (route) => route.fulfill({ status: 204 }));
  const card = page.locator('[data-ui="up-next-card"]');
  const title = () => page.locator("#player .now-title").textContent();
  const toEnd = () => page.evaluate(() => {
    const v = document.querySelector("#player video");
    v.currentTime = Math.max(0, v.duration - 0.2);
    return v.play().catch(() => {});
  });

  // Settings: autoplay on and still-watching off by default; the second switch follows the first.
  await page.click('[data-tab="Account"]');
  const auto = page.locator('[data-ui="pref-autoplay"]'),
    ask = page.locator('[data-ui="pref-still-watching"]');
  await auto.waitFor();
  assert.equal(await auto.getAttribute("aria-checked"), "true");
  assert.equal(await ask.getAttribute("aria-checked"), "false");
  await auto.click();
  assert.equal(await auto.getAttribute("aria-checked"), "false");
  assert.ok(await ask.isDisabled(), "still watching needs autoplay");
  await auto.click();
  assert.ok(await ask.isEnabled());

  // Autoplay off: the episode ends and the player stays put with no card.
  await page.evaluate(() => localStorage.setItem("corrosion.autoplay", "0"));
  await page.evaluate((e) => import("/player.js").then((m) => m.play(e)), ep(1));
  await page.waitForFunction(() => document.querySelector("#player video").readyState >= 2);
  await toEnd();
  await page.waitForFunction(() => document.querySelector("#player video").ended);
  await page.waitForTimeout(300);
  assert.ok(await card.isHidden(), "no up-next card with autoplay off");
  assert.equal(listed, 0);
  await page.click("#stop");
  await page.evaluate(() => localStorage.removeItem("corrosion.autoplay"));

  // Autoplay on: the countdown names the next episode in series order and starts it on its own.
  await page.evaluate((e) => import("/player.js").then((m) => m.play(e)), ep(1));
  await page.waitForFunction(() => document.querySelector("#player video").readyState >= 2);
  await toEnd();
  await card.waitFor();
  assert.match(await card.locator('[data-ui="up-next-title"]').textContent(), /^Up next in [1-5]$/);
  assert.match(await card.textContent(), /S1 E2 · Part 2/);
  assert.equal(await page.evaluate(() => document.activeElement.dataset.ui), "up-next-play");
  await page.waitForFunction(() => document.querySelector("#player .now-title").textContent === "Part 2", null, { timeout: 8000 });
  assert.ok(await card.isHidden());
  assert.match(page.url(), /#\/play\/ep2$/);
  // Cancel closes the player.
  await page.waitForFunction(() => document.querySelector("#player video").readyState >= 2);
  await toEnd();
  await card.waitFor();
  await card.locator('[data-ui="up-next-stop"]').click();
  await page.waitForFunction(() => !document.body.dataset.player);

  // Still watching on: after 3 episodes without input the card asks and waits; Continue plays on.
  await page.evaluate(() => localStorage.setItem("corrosion.stillWatching", "1"));
  episodes.push(ep(4), ep(5));
  await page.evaluate((e) => import("/player.js").then((m) => m.play(e)), ep(1));
  for (const next of ["Part 2", "Part 3"]) {
    await page.waitForFunction(() => document.querySelector("#player video").readyState >= 2);
    await toEnd();
    await card.waitFor();
    assert.match(await card.textContent(), /Up next in/);
    await page.waitForFunction((n) => document.querySelector("#player .now-title").textContent === n, next, { timeout: 8000 });
  }
  await page.waitForFunction(() => document.querySelector("#player video").readyState >= 2);
  await toEnd();
  await card.waitFor();
  assert.equal(await card.locator('[data-ui="up-next-title"]').textContent(), "Are you still watching?");
  assert.match(await card.textContent(), /S1 E4 · Part 4/);
  await page.waitForTimeout(6000);
  assert.equal(await title(), "Part 3", "the question never times out into the next episode");
  await page.keyboard.press("Enter");
  await page.waitForFunction(() => document.querySelector("#player .now-title").textContent === "Part 4");
  // Answering resets the count: the next episode counts down again.
  await page.waitForFunction(() => document.querySelector("#player video").readyState >= 2);
  await toEnd();
  await card.waitFor();
  assert.match(await card.textContent(), /Up next in/);
  await card.locator('[data-ui="up-next-stop"]').click();
  await page.waitForFunction(() => !document.body.dataset.player);
  // The rule itself, shared with the apps: 3 episodes or 90 minutes without input, only when enabled.
  assert.deepEqual(
    await page.evaluate(() =>
      import("/compose.js").then(({ askStillWatching: a }) => [a(false, 9, 1e9), a(true, 2, 89 * 60e3), a(true, 3, 0), a(true, 0, 90 * 60e3)]),
    ),
    [false, false, true, true],
  );
  await context.close();
}

// ---- Phones: every screen fits iPhone and iPhone Duo viewports ----
// Same sizes as the media-server cross-viewport gate. `keyboard` is the soft keyboard height.
const PHONES = [
  { name: "duo-folded", width: 466, height: 678, keyboard: 380 },
  { name: "duo-unfolded", width: 890, height: 626 },
  { name: "iphone", width: 390, height: 844, keyboard: 430 },
  { name: "compact", width: 320, height: 568 },
];
// Runs in the page: horizontal overflow, targets under 44 px, text under 12 px, inputs under 16 px (iOS zooms them),
// clipped text and controls, and floating chrome over content.
function phoneAudit() {
  const shown = (e) => e.checkVisibility({ visibilityProperty: true, opacityProperty: true }) && !e.closest("[inert], [aria-hidden=true]");
  const name = (e) => (e.dataset.ui || e.id || e.tagName.toLowerCase()) + (e.textContent.trim() ? " '" + e.textContent.trim().replace(/\s+/g, " ").slice(0, 24) + "'" : "");
  const out = { overflow: document.documentElement.scrollWidth - innerWidth, small: [], tiny: [], zoom: [], wide: [], covered: [] };
  // Floating chrome (nav, search, account) never sits on top of the page at rest.
  const floats = scrollY > 0 ? [] : [...document.querySelectorAll("body *")].filter((e) => {
    // A faded-out float (pointer-events: none) is on its way off screen.
    if (getComputedStyle(e).position !== "fixed" || getComputedStyle(e).pointerEvents === "none" || !shown(e)) return false;
    const r = e.getBoundingClientRect();
    return r.width * r.height > 0 && r.width * r.height < innerWidth * innerHeight * 0.25;
  });
  const under = (e) => {
    const r = e.getBoundingClientRect();
    return floats.find((f) => {
      if (f.contains(e) || e.contains(f)) return false;
      const o = f.getBoundingClientRect();
      return Math.min(r.right, o.right) - Math.max(r.left, o.left) > 4 && Math.min(r.bottom, o.bottom) - Math.max(r.top, o.top) > 4;
    });
  };
  // Text or a control past the screen edge or outside a box that clips it. A scroller's content is reachable.
  const cut = (e) => {
    const r = e.getBoundingClientRect();
    for (let a = e.parentElement; a && a !== document.body; a = a.parentElement) {
      const s = getComputedStyle(a);
      if (s.overflowX === "visible" && s.overflowY === "visible") continue;
      if (/auto|scroll/.test(s.overflowX + s.overflowY)) return false;
      const o = a.getBoundingClientRect();
      if (r.left < o.left - 1 || r.right > o.right + 1 || r.top < o.top - 1 || r.bottom > o.bottom + 1) return true;
    }
    return r.left < -1 || r.right > innerWidth + 1;
  };
  // The six TV code cells take one tap (focus starts at the first empty cell), so the row is the target.
  for (const e of document.querySelectorAll("button, a[href], input:not([type=hidden]):not([data-ui=qc-digit]), select, textarea, summary, [role=button], [role=tab], [role=option], [data-ui=qc-keypad]")) {
    if (!shown(e) || e.disabled) continue;
    // A box or radio counts with its label, which takes the tap.
    const r = (/^(checkbox|radio)$/.test(e.type) && e.closest("label")) ? e.closest("label").getBoundingClientRect() : e.getBoundingClientRect();
    const over = under(e);
    if (over) out.covered.push(name(e) + " under " + name(over));
    if (cut(e)) out.wide.push(name(e));
    // A 1 px visually hidden mirror (e.g. the TV code for password managers) takes no taps.
    if (r.width * r.height > 4 && (r.width < 43.5 || r.height < 43.5)) out.small.push(name(e) + " " + Math.round(r.width) + "x" + Math.round(r.height));
    for (const c of e.dataset.ui === "qc-keypad" ? e.querySelectorAll("input") : [])
      if (parseFloat(getComputedStyle(c).fontSize) < 16) out.zoom.push("qc-digit " + getComputedStyle(c).fontSize);
    if (/^(INPUT|SELECT|TEXTAREA)$/.test(e.tagName) && !/^(checkbox|radio|range)$/.test(e.type) && parseFloat(getComputedStyle(e).fontSize) < 16)
      out.zoom.push(name(e) + " " + getComputedStyle(e).fontSize);
  }
  const walk = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  const seen = new Set();
  for (let t; (t = walk.nextNode()); ) {
    const e = t.parentElement;
    if (!t.textContent.trim() || seen.has(e) || !shown(e)) continue;
    seen.add(e);
    const size = parseFloat(getComputedStyle(e).fontSize);
    if (size < 12) out.tiny.push(name(e) + " " + size + "px");
    const over = under(e);
    if (over && !out.covered.some((c) => c.startsWith(name(e)))) out.covered.push(name(e) + " under " + name(over));
    const r = e.getBoundingClientRect();
    if (cut(e)) out.wide.push(name(e));
  }
  return out;
}
async function phones({ browser, origin, state, vodOnly, shots }) {
  const axe = fs.readFileSync(require.resolve("axe-core/axe.min.js"), "utf8");
  const failures = [];
  const open = async (vp, { signedOut = false, setup } = {}) => {
    const context = await browser.newContext({
      viewport: { width: vp.width, height: vp.height },
      storageState: signedOut ? undefined : state,
      hasTouch: true,
      isMobile: true,
      deviceScaleFactor: 2,
      // axe is injected as an inline script.
      bypassCSP: true,
    });
    const page = await context.newPage();
    page.setDefaultTimeout(6000);
    const errors = [];
    page.on("pageerror", (e) => errors.push(e.message));
    await page.route("**/*", (route) => (route.request().url().startsWith(origin + "/") ? route.fallback() : route.abort()));
    await page.route("**/Items/*/Images/**", (route) => route.fulfill({ body: PNG, contentType: "image/png" }));
    await setup?.(page);
    return { page, errors, close: () => context.close() };
  };
  const check = async (page, vp, label) => {
    await page.waitForTimeout(350);
    const where = vp.name + " " + label;
    const a = await page.evaluate(phoneAudit);
    if (a.overflow > 0) failures.push(where + ": overflows by " + a.overflow + " px");
    if (a.small.length) failures.push(where + ": targets under 44 px: " + a.small.join(", "));
    if (a.tiny.length) failures.push(where + ": text under 12 px: " + a.tiny.join(", "));
    if (a.zoom.length) failures.push(where + ": inputs under 16 px: " + a.zoom.join(", "));
    if (a.covered.length) failures.push(where + ": covered by floating chrome: " + a.covered.join(", "));
    if (a.wide.length) failures.push(where + ": cut off: " + a.wide.join(", "));
    await page.addScriptTag({ content: axe });
    const violations = await page.evaluate(async () => {
      const r = await window.axe.run(document, { runOnly: { type: "tag", values: ["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa"] } });
      return r.violations
        .filter((v) => v.impact === "serious" || v.impact === "critical")
        .map((v) => v.id + " " + v.nodes.slice(0, 3).map((n) => n.target.join(" ") + (v.id === "color-contrast" ? " (" + n.any[0]?.data?.contrastRatio + " " + n.any[0]?.data?.fgColor + " on " + n.any[0]?.data?.bgColor + ")" : "")).join(" | "));
    });
    if (violations.length) failures.push(where + ": axe " + violations.join("; "));
    if (shots) {
      fs.mkdirSync(shots, { recursive: true });
      await page.screenshot({ path: shots + "/" + vp.name + "-" + label + ".png" });
    }
  };
  // The soft keyboard shrinks the viewport; the focused field stays on screen and uncovered.
  const typing = async (page, vp, selector, label) => {
    if (!vp.keyboard) return;
    const full = page.viewportSize();
    await page.setViewportSize({ width: vp.width, height: vp.height - vp.keyboard });
    const input = page.locator(selector).first();
    await input.tap();
    await page.waitForTimeout(400);
    const box = await input.evaluate((e) => {
      const r = e.getBoundingClientRect();
      const hit = document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2);
      return { top: r.top, bottom: r.bottom, h: innerHeight, focused: document.activeElement === e, covered: !(hit && (hit === e || e.contains(hit) || hit.contains(e) || hit.closest("label")?.contains(e))) };
    });
    const where = vp.name + "-keyboard " + label;
    if (!box.focused) failures.push(where + ": " + selector + " lost focus");
    if (box.top < 0 || box.bottom > box.h + 1) failures.push(where + ": " + selector + " off screen " + JSON.stringify(box));
    else if (box.covered) failures.push(where + ": " + selector + " covered by another element");
    if (shots) await page.screenshot({ path: shots + "/" + vp.name + "-keyboard-" + label + ".png" });
    await page.locator(selector).first().blur();
    await page.setViewportSize(full);
  };
  const withLibrary = async (page) => {
    await page.route(
      (u) => u.pathname === "/Items",
      (route) => {
        const q = new URL(route.request().url()).searchParams;
        const types = q.get("IncludeItemTypes");
        if (types === "Movie,Series") return route.fulfill({ json: { Items: pool, TotalRecordCount: pool.length } });
        if (types !== "Movie" && types !== "Series") return route.fallback();
        const items = library.map((m) => ({ ...m, Type: types, Name: m.Name + (m.Id.endsWith("7") ? ": The Extended Director's Cut Special Edition" : "") }));
        const start = +(q.get("StartIndex") || 0);
        const limit = q.get("Limit") ? +q.get("Limit") : items.length;
        return route.fulfill({ json: { Items: items.slice(start, start + limit), TotalRecordCount: items.length, StartIndex: start } });
      },
    );
  };

  for (const vp of process.env.PHONE_ONLY ? PHONES.filter((p) => p.name === process.env.PHONE_ONLY) : PHONES) {
    // Signed out: sign-in, administrator setup and first-time setup.
    {
      const { page, close } = await open(vp, { signedOut: true });
      await page.goto(origin);
      await page.locator('[data-ui="sign-in-name"]').waitFor();
      await check(page, vp, "sign-in");
      await typing(page, vp, '[data-ui="sign-in-name"]', "sign-in");
      await page.locator('[data-ui="bootstrap-toggle"]').tap();
      await check(page, vp, "sign-in-admin");
      await typing(page, vp, '[data-ui="bootstrap-key"]', "sign-in-admin");
      await page.goto(origin + "/#setup");
      await page.reload();
      await page.locator('[data-ui="setup-code"]').waitFor();
      await check(page, vp, "first-setup");
      await typing(page, vp, '[data-ui="setup-code"]', "first-setup");
      await close();
    }
    // Home, A–Z grid, Shows, Search, detail and the player.
    {
      const { page, errors, close } = await open(vp, { setup: withLibrary });
      await page.goto(origin);
      await page.locator("#grid [data-ui=card]").first().waitFor();
      await check(page, vp, "home");
      // Widths between the phone sizes (small tablets, split view): the floating chrome never collides.
      if (vp.width > 600) {
        for (const width of [601, 680, 720, 721, 768, 820]) {
          await page.setViewportSize({ width, height: vp.height });
          await page.waitForTimeout(350);
          const a = await page.evaluate(phoneAudit);
          if (a.overflow > 0) failures.push(width + " home: overflows by " + a.overflow + " px");
          if (a.covered.length) failures.push(width + " home: covered by floating chrome: " + a.covered.join(", "));
          if (shots) await page.screenshot({ path: shots + "/" + width + "-home.png" });
        }
        await page.setViewportSize({ width: vp.width, height: vp.height });
      }
      await page.locator('[data-ui="az"]').first().scrollIntoViewIfNeeded();
      await check(page, vp, "movies-az");
      await page.locator('[data-tab="Series"]:visible').first().tap();
      await page.waitForFunction(() => document.querySelector("#grid [data-ui=card]"));
      await check(page, vp, "shows");
      await page.locator('[data-ui="search-entry"]:visible').first().tap();
      await page.locator('[data-ui="search-input"]').waitFor();
      await page.locator('[data-ui="search-input"]').fill("Blue");
      await page.locator('[data-ui="search-top"]').waitFor();
      await check(page, vp, "search");
      await page.locator('[data-ui="search-input"]').fill("");
      await typing(page, vp, '[data-ui="search-input"]', "search");
      const blue = await page.request.get(origin + "/Items?Recursive=true&SearchTerm=Blue").then((r) => r.json());
      await page.goto(origin + "/#/item/" + blue.Items.find((i) => i.Name === "Blue").Id);
      await page.locator('[data-ui="detail-play"]').waitFor();
      await check(page, vp, "detail");
      await page.locator('[data-ui="detail-play"]').tap();
      await page.waitForFunction(() => document.querySelector("video").currentTime > 0);
      await page.locator('[data-ui="player"]').tap({ position: { x: 20, y: 120 } });
      await check(page, vp, "player");
      await page.click("#stop");
      if (errors.length) failures.push(vp.name + " browse: " + errors.join("; "));
      await close();
    }
    // Live TV channel cards on a mocked guide.
    if (!vodOnly) {
      const { page, close } = await open(vp, {
        setup: async (p) => {
          const real = await p.request.get(origin + "/LiveTv/Channels").then((r) => r.json());
          await routeGuide(p, guideMock(real.Items));
        },
      });
      await page.goto(origin + "/#/live");
      await page.locator('[data-ui="channel"]').first().waitFor();
      await check(page, vp, "live");
      await typing(page, vp, '[data-ui="live-filter"]', "live");
      await close();
    }
    // Settings and admin pages with a crowded household, then the Connect a TV hub.
    {
      const future = () => new Date(Date.now() + 300000).toISOString();
      const { page, close } = await open(vp, {
        setup: async (p) => {
          await p.route(
            (u) => u.pathname === "/account",
            async (route) => {
              const response = await route.fetch();
              const real = await response.json();
              const people = Array.from({ length: 24 }, (_, i) => ({ Id: "u" + i, Name: "household-member-with-a-long-name-" + i, Policy: { IsAdministrator: false, MaxParentalRatingScore: i % 2 ? 13 : null } }));
              await route.fulfill({ response, json: { ...real, Users: [real.User, ...people], UsersTotal: 60 } });
            },
          );
          await p.route("**/account/quickconnect/*", (route) =>
            route.fulfill({ json: { Code: "123456", DeviceName: "Living Room Television With A Long Name", AppName: "Neptune", AppVersion: "3.1", ExpiresAt: future() } }),
          );
        },
      });
      await page.goto(origin);
      await page.locator("#grid").waitFor();
      await page.locator('[data-tab="Account"]:visible').first().tap();
      await page.locator('[data-ui="admin-entry"]').waitFor();
      await check(page, vp, "settings");
      await page.locator('[data-ui="admin-entry"]').tap();
      await page.locator("#users .row, #users > *").first().waitFor();
      await check(page, vp, "admin");
      await typing(page, vp, "#newname", "admin-new-user");
      await page.goto(origin + "/#/connect");
      await page.locator('[data-ui="connect"]').waitFor();
      await check(page, vp, "connect");
      await typing(page, vp, '[data-ui="qc-digit"]', "connect");
      // A tap on the last cell of an empty code starts at the first.
      await page.locator('[data-ui="qc-digit"]').last().tap();
      assert.equal(await page.evaluate(() => [...document.querySelectorAll('[data-ui="qc-digit"]')].indexOf(document.activeElement)), 0, vp.name + ": code tap skipped cells");
      await page.fill("#code", "123456");
      await page.locator('[data-ui="qc-device"]').waitFor();
      await check(page, vp, "connect-approve");
      await page.getByRole("tab", { name: "App Password" }).tap();
      await check(page, vp, "connect-app-password");
      await typing(page, vp, '[data-ui="app-label"]', "connect-app-password");
      await page.locator('[data-ui="devices-open"]').tap();
      await check(page, vp, "connect-devices");
      await close();
    }
  }
  if (process.env.PHONE_REPORT) fs.writeFileSync(process.env.PHONE_REPORT, failures.join("\n") + "\n");
  assert.deepEqual(failures, [], failures.length + " phone layout failures");
}

// ---- App sign-in sheet: `#/connect?code=…&return=corrosion` prefills the code; approval still takes a tap ----
async function appLink({ browser, origin, state }) {
  const future = () => new Date(Date.now() + 300000).toISOString();
  const open = async (hash, { authorize = 200 } = {}) => {
    const context = await browser.newContext({ viewport: { width: 390, height: 844 }, storageState: state, hasTouch: true, isMobile: true });
    const page = await context.newPage();
    page.setDefaultTimeout(6000);
    const seen = { lookups: [], approvals: [], away: [], errors: [] };
    page.on("pageerror", (e) => seen.errors.push(e.message));
    await page.route("**/*", (route) => (route.request().url().startsWith(origin + "/") ? route.fallback() : route.abort()));
    await page.route("**/account/quickconnect/*", (route) => {
      seen.lookups.push(new URL(route.request().url()).pathname);
      return route.fulfill({ json: { Code: "123456", DeviceName: "Isaac's iPhone", AppName: "Corrosion", AppVersion: "1.0", ExpiresAt: future() } });
    });
    await page.route("**/QuickConnect/Authorize", (route) => {
      seen.approvals.push(route.request().postDataJSON());
      return authorize === 200 ? route.fulfill({ json: true }) : route.fulfill({ status: authorize, json: { error: "no" } });
    });
    // A navigation to the app's URL scheme never reaches the network; the renderer still requests it.
    const cdp = await context.newCDPSession(page);
    await cdp.send("Page.enable");
    cdp.on("Page.frameRequestedNavigation", (e) => !e.url.startsWith(origin) && seen.away.push(e.url));
    await page.goto(origin + "/" + hash);
    await page.locator('[data-ui="connect"]').waitFor();
    return { page, seen, close: () => context.close() };
  };
  const digits = (page) => page.locator('[data-ui="qc-digit"]').evaluateAll((c) => c.map((x) => x.value).join(""));

  // Prefill and preview, no approval without a tap, then the one fixed return URL after it.
  for (const hash of ["#/connect?code=123456&return=corrosion", "#connect?return=corrosion&code=123456"]) {
    const { page, seen, close } = await open(hash);
    const device = page.locator('[data-ui="qc-device"]');
    await device.getByText("Isaac's iPhone").waitFor();
    await device.getByText("Corrosion · 1.0").waitFor();
    assert.equal(await digits(page), "123456");
    assert.deepEqual(seen.lookups, ["/account/quickconnect/123456"]);
    assert.equal(new URL(page.url()).hash, "#/connect", "the code stays out of the address bar");
    await page.waitForTimeout(500);
    assert.deepEqual(seen.approvals, [], hash + ": approved without a tap");
    assert.deepEqual(seen.away, []);
    await page.locator('[data-ui="qc-confirm"]').tap();
    await page.locator('[data-ui="qc-done"]').getByText("Connected").waitFor();
    assert.equal(seen.approvals.length, 1);
    await page.waitForFunction(() => document.querySelector('[data-ui="qc-return"]'));
    await page.waitForTimeout(300);
    assert.deepEqual(seen.away, ["corrosion://connected"]);
    assert.equal(await page.locator('[data-ui="qc-return"]').getAttribute("href"), "corrosion://connected");
    assert.deepEqual(seen.errors, []);
    await close();
  }
  // A failed approval stays put; no `return` or a foreign one never leaves the page.
  for (const [hash, authorize] of [
    ["#/connect?code=123456&return=corrosion", 404],
    ["#/connect?code=123456", 200],
    ["#/connect?code=123456&return=https://evil.example/", 200],
    ["#/connect?code=123456&return=corrosion://evil", 200],
    ["#/connect?code=123456&return=Corrosion", 200],
  ]) {
    const { page, seen, close } = await open(hash, { authorize });
    await page.locator('[data-ui="qc-device"]').getByText("Isaac's iPhone").waitFor();
    await page.locator('[data-ui="qc-confirm"]').tap();
    if (authorize === 200) await page.locator('[data-ui="qc-done"]').getByText("Connected").waitFor();
    else await page.locator("#qcHint").getByText("That code has expired").waitFor();
    await page.waitForTimeout(300);
    assert.deepEqual(seen.away, [], hash + " left the page");
    assert.equal(await page.locator('[data-ui="qc-return"]').count(), 0, hash);
    await close();
  }
  // Anything but exactly six digits is ignored: empty keypad, no lookup.
  for (const code of ["12345", "1234567", "12a456", "", "%EF%BC%91%EF%BC%92%EF%BC%93%EF%BC%94%EF%BC%95%EF%BC%96", "123456%0A"]) {
    const { page, seen, close } = await open("#/connect?code=" + code + "&return=corrosion");
    await page.waitForTimeout(400);
    assert.equal(await digits(page), "", "prefilled " + code);
    assert.deepEqual(seen.lookups, [], "looked up " + code);
    assert.ok(await page.locator('[data-ui="qc-device"]').isHidden());
    await close();
  }
  // A link that arrives while the hub is open fills the keypad too.
  {
    const { page, seen, close } = await open("#/connect");
    await page.evaluate(() => (location.hash = "#/connect?code=123456"));
    await page.locator('[data-ui="qc-device"]').getByText("Isaac's iPhone").waitFor();
    assert.deepEqual(seen.approvals, []);
    await close();
  }
}

// ---- 1,000 users: admin-only pickers search /account/users instead of drawing 1,000 chips ----
async function crowdedPickers({ browser, origin, state }) {
  const people = Array.from({ length: 999 }, (_, i) => {
    const n = String(i).padStart(3, "0");
    return { Id: "u" + n, Name: "alice-" + n, Policy: { IsAdministrator: false, MaxParentalRatingScore: i % 2 ? 13 : null } };
  });
  const future = () => new Date(Date.now() + 300000).toISOString();
  for (const width of [1920, 390]) {
    const context = await browser.newContext({ viewport: { width, height: 900 }, storageState: state });
    const page = await context.newPage();
    page.setDefaultTimeout(6000);
    const errors = [];
    const seen = { lookups: [], approve: [], passwords: [], invites: [], revoked: [] };
    page.on("pageerror", (e) => errors.push(e.message));
    page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
    await page.route("**/*", (route) => (route.request().url().startsWith(origin + "/") ? route.fallback() : route.abort()));
    let me;
    const everyone = () => [me, ...people];
    await page.route(
      (u) => u.pathname === "/account",
      async (route) => {
        const response = await route.fetch();
        const real = await response.json();
        me = real.User;
        await route.fulfill({ response, json: { ...real, Users: everyone().slice(0, 25), UsersTotal: 1000 } });
      },
    );
    let gate = null;
    await page.route(
      (u) => u.pathname === "/account/users",
      async (route) => {
        const q = new URL(route.request().url()).searchParams;
        seen.lookups.push(q.toString());
        const term = (q.get("q") || "").toLowerCase();
        if (gate?.term === term) await gate.wait;
        const hits = everyone()
          .filter((u) => u.Name.toLowerCase().includes(term))
          .sort((a, b) => (a.Name.toLowerCase() !== term) - (b.Name.toLowerCase() !== term) || !a.Name.toLowerCase().startsWith(term) - !b.Name.toLowerCase().startsWith(term) || a.Name.localeCompare(b.Name));
        const offset = +(q.get("offset") || 0);
        await route.fulfill({ json: { Total: hits.length, Items: hits.slice(offset, offset + +(q.get("limit") || 20)) } });
      },
    );
    await page.route("**/account/quickconnect/*", (route) =>
      route.fulfill({ json: { Code: "123456", DeviceName: "Den TV", AppName: "Neptune", AppVersion: "3.1", ExpiresAt: future() } }),
    );
    await page.route("**/QuickConnect/Authorize", (route) => (seen.approve.push(route.request().postDataJSON()), route.fulfill({ json: true })));
    await page.route("**/account/passwords", (route) => {
      seen.passwords.push(route.request().postDataJSON());
      return route.fulfill({ json: { id: "p1", Password: "abc-def-ghj", username: "alice-005" } });
    });
    let inviteGate = null;
    await page.route("**/account/invites**", async (route) => {
      const r = route.request();
      if (r.method() === "DELETE") return seen.revoked.push(r.url()), route.fulfill({ status: 204 });
      seen.invites.push(r.postDataJSON());
      await inviteGate;
      return route.fulfill({ json: { id: "inv" + seen.invites.length, token: "t".repeat(43), expires_at: future() } });
    });
    const tidy = async (label) => {
      const bad = await page.evaluate(() =>
        [...document.querySelectorAll("button")]
          .filter((b) => b.checkVisibility({ visibilityProperty: true }) && b.textContent.trim() && !b.querySelector("svg"))
          .map((b) => b.textContent.trim()),
      );
      assert.deepEqual(bad, [], width + " " + label + ": text buttons without an icon");
      assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), width + " " + label + ": horizontal overflow");
    };

    // Quick Connect: a search box, never 1,000 chips; the admin defaults to themself.
    await page.goto(origin + "/#/connect");
    await page.locator('[data-ui="connect"]').waitFor();
    await page.fill("#code", "123456");
    const profile = page.locator('[data-ui="qc-profile"]');
    await profile.locator('[data-ui="admin-only"]').getByText("Admin").waitFor();
    await profile.getByText("Choose which account this TV signs in to.").waitFor();
    assert.equal(await profile.locator('[data-ui="qc-profile-option"]').count(), 0);
    assert.equal(await profile.locator('[data-ui="user-pill"]').textContent(), "You · " + me.Name + "Admin");
    const search = profile.locator('[data-ui="user-search"]');
    assert.equal(await search.getAttribute("role"), "combobox");
    assert.equal(await search.getAttribute("aria-autocomplete"), "list");
    await search.focus();
    await profile.getByText("Showing 20 of 1,000 users — type to search").waitFor();
    assert.equal(await search.getAttribute("aria-expanded"), "true");
    assert.equal(await profile.locator('[role="option"]').count(), 20);
    await tidy("quick connect list");
    // Enter before the first lookup answers neither submits the form nor approves as the admin.
    let release;
    await search.blur();
    gate = { term: "alice-9", wait: new Promise((resolve) => (release = resolve)) };
    await search.fill("alice-9");
    assert.equal(await search.getAttribute("aria-expanded"), "false");
    await search.press("Enter");
    await page.waitForTimeout(300);
    assert.deepEqual(seen.approve, [], "Enter during a lookup approved the TV");
    assert.ok(await page.locator('[data-ui="qc-done"]').isHidden());
    assert.match(await profile.locator('[data-ui="user-pill"]').textContent(), /^You · /);
    release();
    // A slow, older response never replaces a newer one.
    gate = { term: "alice-7", wait: new Promise((resolve) => (release = resolve)) };
    await search.fill("alice-7");
    await page.waitForTimeout(250);
    await search.fill("alice-742");
    await profile.locator('[role="option"]').filter({ hasText: "alice-742" }).waitFor();
    release();
    gate = null;
    await page.waitForTimeout(300);
    assert.deepEqual(await profile.locator('[role="option"] strong').allTextContents(), ["alice-742"]);
    assert.ok(seen.lookups.some((q) => q === "q=alice-742&limit=20"), seen.lookups.join(" "));
    await search.press("ArrowDown");
    await search.press("Enter");
    assert.equal(await search.getAttribute("aria-expanded"), "false");
    assert.match(await profile.locator('[data-ui="user-pill"]').textContent(), /^alice-742/);
    await page.locator('[data-ui="qc-confirm"]').click();
    await page.locator('[data-ui="qc-done"]').getByText("signing in as alice-742").waitFor();
    assert.deepEqual(seen.approve, [{ code: "123456", user_id: "u742" }]);

    // App Password: the same search picker drives the account select.
    await page.getByRole("tab", { name: "App Password" }).click();
    const owner = page.locator('[data-ui="owner"]');
    await owner.locator('[data-ui="admin-only"]').waitFor();
    await owner.getByText("Choose which account this app password belongs to.").waitFor();
    assert.ok(await page.locator("#owner").isHidden());
    const ownerSearch = owner.locator('[data-ui="user-search"]');
    // With a label filled the form is valid, so only the combobox stops Enter from minting for the old owner.
    await page.fill("#label", "Den TV");
    await ownerSearch.fill("alice-9");
    await ownerSearch.press("Enter");
    await page.waitForTimeout(300);
    assert.deepEqual(seen.passwords, [], "Enter during a lookup minted a password");
    await ownerSearch.fill("alice-005");
    await owner.locator('[role="option"]').filter({ hasText: "alice-005" }).click();
    assert.equal(await page.locator("#owner").inputValue(), "u005");
    await page.click('[data-ui="app-password-create"]');
    await page.locator("#generated").waitFor();
    assert.equal(seen.passwords[0].UserId, "u005");
    await tidy("app password");
    await page.locator("#creds").getByRole("button", { name: "Done" }).click();

    // Admin portal: invites and the 1,000-user list live separately from the viewer.
    await page.goto(origin + "/#/admin");
    await page.locator('[data-ui="admin"]').waitFor();
    assert.ok(await page.locator('[data-ui="nav"]').isHidden());
    await page.locator('[data-ui="invite-open"]').click();
    const sheet = page.locator('[data-ui="invite"]');
    await sheet.locator('[data-ui="admin-only"]').waitFor();
    assert.deepEqual(seen.invites, []);
    assert.ok(await sheet.locator('[data-ui="invite-copy"]').isDisabled());
    await tidy("invite sheet");
    const inviteSearch = sheet.locator('[data-ui="user-search"]');
    await inviteSearch.fill("alice-9");
    await sheet.locator('[role="option"]').filter({ hasText: "alice-900" }).click();
    await sheet.getByRole("heading", { name: "Invite alice-900" }).waitFor();
    await sheet.locator('[data-ui="invite-qr"] svg').waitFor();
    await inviteSearch.fill("alice-901");
    await inviteSearch.press("Enter");
    assert.equal(seen.invites.length, 1, "Enter picked a stale option");
    await sheet.locator('[role="option"]').filter({ hasText: "alice-901" }).waitFor();
    await inviteSearch.press("Enter");
    await sheet.getByRole("heading", { name: "Invite alice-901" }).waitFor();
    await sheet.locator('[data-ui="invite-copy"]:not([disabled])').waitFor();
    assert.deepEqual(seen.invites, [{ user_id: "u900" }, { user_id: "u901" }]);
    // Switching users leaves the earlier invite active; only explicit "Cancel invite" revokes.
    assert.deepEqual(seen.revoked, []);
    await sheet.getByRole("button", { name: "Cancel invite" }).click();
    await page.getByText("Invite cancelled.").waitFor();
    assert.deepEqual(seen.revoked.map((u) => u.split("/").pop()), ["inv2"]);
    // Cancel while the invite is still being created: it is revoked as soon as it exists.
    let finish;
    inviteGate = new Promise((resolve) => (finish = resolve));
    await page.locator('[data-ui="invite-open"]').click();
    await sheet.locator('[data-ui="user-search"]').fill("alice-902");
    await sheet.locator('[role="option"]').filter({ hasText: "alice-902" }).click();
    await page.waitForFunction(() => document.querySelector('[data-ui="invite-qr"]')?.classList.contains("loading"));
    await sheet.getByRole("button", { name: "Cancel invite" }).click();
    await sheet.waitFor({ state: "detached" });
    finish();
    inviteGate = null;
    for (let i = 0; i < 20 && seen.revoked.length < 2; i++) await page.waitForTimeout(50);
    assert.deepEqual(seen.revoked.map((u) => u.split("/").pop()), ["inv2", "inv3"]);
    // Closing with Done leaves the invite active.
    await page.locator('[data-ui="invite-open"]').click();
    await sheet.locator('[data-ui="user-search"]').fill("alice-903");
    await sheet.locator('[role="option"]').filter({ hasText: "alice-903" }).click();
    await sheet.locator('[data-ui="invite-copy"]:not([disabled])').waitFor();
    await sheet.getByRole("button", { name: "Done" }).click();
    await sheet.waitFor({ state: "detached" });
    assert.deepEqual(seen.revoked.map((u) => u.split("/").pop()), ["inv2", "inv3"]);

    // Admin → Users: a count, a search box and pages of 25.
    await page.locator("#usersTitle").getByText("Users · 1,000").waitFor();
    const rows = page.locator("#users .row");
    await page.waitForFunction(() => document.querySelectorAll("#users .row").length === 25);
    await page.locator('[data-ui="users-more"]').click();
    await page.waitForFunction(() => document.querySelectorAll("#users .row").length === 50);
    await tidy("users list");
    assert.equal(await page.locator('[data-ui="users-search"]').getAttribute("placeholder"), "Search 1,000 users…");
    await page.fill('[data-ui="users-search"]', "alice-74");
    await page.waitForFunction(() => document.querySelectorAll("#users .row").length === 10);
    assert.match(await rows.first().textContent(), /^alice-740Standard/);
    assert.ok(await page.locator('[data-ui="users-more"]').isHidden());
    assert.ok(seen.lookups.some((q) => q === "q=alice-74&limit=25&offset=0"));
    assert.deepEqual(errors, []);
    await context.close();
  }
}

// ---- Live TV player: HUD, channel zapping, touch gestures and the in-player Guide drawer ----
// The tuner serves one real channel (News); two mock channels share its stream so zapping tunes for real.
async function liveHud({ browser, origin, state, shots }) {
  const iso = (ms) => new Date(Date.now() + ms).toISOString();
  const open = async (viewport, touch) => {
    const context = await browser.newContext({ viewport, storageState: state, hasTouch: touch });
    const page = await context.newPage();
    page.setDefaultTimeout(8000);
    const seen = { errors: [], tunes: [], images: [], closed: {}, active: {}, closeDelay: 0 };
    // A leaked hls instance keeps asking for a lease after the player closed it.
    page.on("request", (r) => {
      const id = r.url().match(/LiveStreamId=(\w+)/)?.[1];
      if (!id) return;
      if (r.url().includes("/LiveStreams/Close")) seen.closed[id] = Date.now();
      else (seen.active[id] ??= []).push(Date.now());
    });
    page.on("pageerror", (e) => seen.errors.push(e.message));
    page.on("console", (m) => m.type() === "error" && seen.errors.push(m.text()));
    const all = (await context.request.get(origin + "/LiveTv/Channels").then((r) => r.json())).Items;
    const real = all.find((c) => c.Name === "News");
    const lineup = ["News", "Sports Net", "Movie Channel"].map((n, i) => ({
      ...all.find((c) => c.Name === n),
      Number: String(i + 1),
      ImageTags: [{ Primary: "t-news" }, { Primary: "t-bad" }, {}][i],
    }));
    const airing = lineup.map((c, i) => ({
      Id: "prog" + i,
      ChannelId: c.Id,
      Name: ["Evening News", "Match Day", "Late Film"][i],
      StartDate: iso(-600000),
      EndDate: iso(600000),
    }));
    await page.route("**/*", (route) => (route.request().url().startsWith(origin + "/") ? route.fallback() : route.abort()));
    await page.route("**/LiveTv/Channels*", (route) => route.fulfill({ json: { Items: lineup, TotalRecordCount: 3 } }));
    await page.route("**/LiveTv/Programs?*", (route) => route.fulfill({ json: { Items: airing, TotalRecordCount: 3 } }));
    await page.route("**/Items/*/Images/Primary*", (route) => {
      const u = new URL(route.request().url());
      seen.images.push(u.pathname + u.search);
      // A body that does not decode fires the image's error event without a console error.
      return route.fulfill(u.searchParams.get("tag") === "t-bad" ? { body: "x", contentType: "image/png" } : { body: WIDE, contentType: "image/png" });
    });
    // Slow lease closes widen the rapid-zap race window (seen.closeDelay, ms).
    await page.route("**/LiveStreams/Close*", async (route) => {
      if (seen.closeDelay > 0) await new Promise((r) => setTimeout(r, seen.closeDelay));
      return route.fallback();
    });
    page.on("request", (r) => r.url().includes("/PlaybackInfo") && seen.tunes.push(r.url()));
    await page.goto(origin);
    await page.click('[data-tab="Live"]');
    await page.locator('[data-ui="channel"]').first().click();
    await page.waitForFunction(() => {
      const v = document.querySelector("video");
      return !v.paused && v.readyState >= 2;
    });
    return { page, seen, context, ids: lineup.map((c) => c.Id), cdp: touch ? await context.newCDPSession(page) : null, close: () => context.close() };
  };
  // Segment 404s are the mock provider's ring churn (server side); a leak is requests after Close.
  const clean = (seen) => {
    const leaked = Object.keys(seen.closed).filter((id) => (seen.active[id] || []).some((t) => t > seen.closed[id] + 400));
    assert.deepEqual(leaked, [], "requests for a lease after it was closed (leaked hls instance)");
    assert.deepEqual(seen.errors.filter((e) => !/status of 404/.test(e)), []);
  };
  const title = (page) => page.locator("#player .now-title");
  const playing = (page) =>
    page.waitForFunction(() => {
      const v = document.querySelector("video");
      window.__t = window.__t ?? [];
      return !v.paused && v.readyState >= 2;
    });
  // The picture keeps moving while an overlay is up.
  const advancing = async (page) => {
    const t = await page.locator("video").evaluate((v) => v.currentTime);
    await page.waitForFunction((t) => { const v = document.querySelector("video"); return !v.paused && v.currentTime > t + 0.3; }, t);
  };
  const hud = async (page, label) => {
    await page.mouse.move(100, 100);
    // Every visible text button has an icon (Guide grid blocks are programme cells); nothing overflows sideways.
    const bad = await page.evaluate(() =>
      [...document.querySelectorAll("button")]
        .filter((b) => b.checkVisibility({ visibilityProperty: true }) && b.textContent.trim() && !b.querySelector("svg") && b.dataset.ui !== "guide-block")
        .map((b) => b.textContent.trim()),
    );
    assert.deepEqual(bad, [], label + ": text buttons without an icon");
    assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), label + ": horizontal overflow");
    const rects = await page.locator("#player .controls button:visible").evaluateAll((bs) =>
      bs.map((b) => ({ act: b.dataset.act, h: b.offsetHeight, r: b.getBoundingClientRect().right, l: b.getBoundingClientRect().left })),
    );
    for (const b of rects) {
      assert.equal(b.h, 44, label + ": " + b.act + " is " + b.h + " px tall");
      assert.ok(b.l >= 0 && b.r <= (await page.evaluate(() => innerWidth)), label + ": " + b.act + " off screen");
    }
    return rects;
  };
  // The logo image lies completely inside its dark-glass tile, however wide it is.
  const logoFits = async (page, label) => {
    await page.waitForFunction(() => document.querySelector("#player .hud-logo img")?.complete);
    const r = await page.evaluate(() => {
      const box = document.querySelector("#player .hud-logo").getBoundingClientRect();
      const img = document.querySelector("#player .hud-logo img").getBoundingClientRect();
      return { box, img };
    });
    const { box, img } = r;
    assert.ok(img.left >= box.left && img.right <= box.right && img.top >= box.top && img.bottom <= box.bottom, label + ": logo outside tile " + JSON.stringify(r));
    assert.ok(img.width > 20 && img.height > 5, label + ": logo too small " + JSON.stringify(r));
  };

  // -- desktop 1920x1080: HUD, drawer, keyboard --
  {
    const { page, seen, context, ids, close } = await open({ width: 1920, height: 1080 }, false);
    assert.equal(await title(page).textContent(), "News");
    await page.mouse.move(300, 300);
    assert.ok(await page.locator('[data-act="guide"]').isVisible());
    assert.ok(await page.locator('[data-act="guide"] svg').count());
    assert.equal(await page.locator('[data-act="guide"]').textContent().then((t) => t.trim()), "Guide");
    assert.ok(await page.locator('[data-act="ch-prev"]').isVisible());
    assert.ok(await page.locator('[data-act="ch-next"]').isVisible());
    assert.ok(await page.locator('[data-act="ch-last"]').isHidden(), "Last Channel waits for a first switch");
    const pill = page.locator("button.live-pill");
    assert.ok(await pill.isVisible());
    assert.match(await pill.textContent(), /LIVE/);
    assert.match(await page.locator("#player .now-logo img").getAttribute("src"), /format=png&tag=t-news/);
    await hud(page, "desktop live");
    await logoFits(page, "desktop");
    if (shots) await page.waitForTimeout(500).then(() => page.screenshot({ path: shots + "/live-hud-1920.png" }));

    // The Guide button and `g` both open the drawer while the picture keeps playing.
    await page.mouse.move(300, 300);
    await page.click('[data-act="guide"]');
    const drawer = page.locator('[data-ui="live-drawer"]');
    await drawer.locator('[data-ui="drawer-channel"]').first().waitFor();
    assert.equal(await drawer.getAttribute("aria-label"), "Channel guide");
    assert.equal(await drawer.locator('[data-ui="drawer-channel"]').count(), 3);
    assert.equal(await drawer.locator('[data-ui="drawer-close"] svg').count(), 1);
    await page.waitForFunction((id) => document.querySelector('[data-ui=live-drawer] [data-id="' + id + '"] .badge'), ids[1]);
    const rows = drawer.locator('[data-ui="drawer-channel"]');
    assert.match(await rows.nth(0).locator("img").getAttribute("src"), /\?maxHeight=80&format=png&tag=t-news$/);
    assert.equal((await rows.nth(1).locator('[data-ui="drawer-logo"]').textContent()).trim(), "2", "broken logo falls back to the number");
    assert.equal(await rows.nth(1).locator("img").count(), 0);
    assert.equal((await rows.nth(2).locator('[data-ui="drawer-logo"]').textContent()).trim(), "3");
    assert.equal(await rows.nth(0).getAttribute("aria-current"), "true");
    assert.equal(await rows.nth(0).locator(".dr-prog").textContent(), "Evening News");
    assert.ok((await rows.nth(0).locator(".dr-bar i").evaluate((i) => parseFloat(i.style.width))) > 30);
    await advancing(page);
    assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
    if (shots) await page.waitForTimeout(500).then(() => page.screenshot({ path: shots + "/live-drawer-1920.png" }));
    // Clicking the playing channel only closes the drawer.
    const before = seen.tunes.length;
    await rows.nth(0).click();
    await page.waitForFunction(() => !("guide" in document.querySelector("#player").dataset));
    await page.waitForTimeout(300);
    assert.equal(seen.tunes.length, before, "no re-tune for the playing channel");
    // `g` opens it, the arrows walk the rows, Enter tunes in place and closes it.
    await page.keyboard.press("g");
    await drawer.locator('[data-ui="drawer-channel"]').first().waitFor();
    await page.keyboard.press("ArrowDown");
    assert.equal(await page.evaluate(() => document.activeElement.dataset.id), ids[1]);
    await page.keyboard.press("Enter");
    await page.waitForFunction(() => document.querySelector("#player .now-title").textContent === "Sports Net");
    assert.ok(await page.locator("#player").evaluate((p) => "open" in p.dataset), "player stays open");
    assert.match(await page.locator('[data-ui="zap-banner"]').textContent(), /Ch 2 · Sports Net/);
    assert.ok(await page.locator('[data-ui="zap-banner"] [data-ui="zap-logo"]').count());
    await playing(page);
    assert.ok(await page.locator('[data-act="ch-last"]').isVisible());
    await hud(page, "desktop live after switch");
    // Last Channel toggles back and forth.
    await page.keyboard.press("l");
    await page.waitForFunction(() => document.querySelector("#player .now-title").textContent === "News");
    await page.mouse.move(300, 300);
    await page.click('[data-act="ch-last"]');
    await page.waitForFunction(() => document.querySelector("#player .now-title").textContent === "Sports Net");
    // Arrow keys work like the Apple TV surf picker: the first press reveals it on the playing channel and
    // tunes nothing, later presses step it (Down the next row, Up the previous, both wrap), Enter tunes at once.
    const nowTitle = () => page.evaluate(() => document.querySelector("#player .now-title").textContent);
    const picker = page.locator('[data-ui="surf-picker"]');
    const picked = () => picker.locator('[data-ui="surf-channel"][aria-current]').getAttribute("data-id");
    await playing(page);
    const tunes = seen.tunes.length;
    await page.keyboard.press("ArrowDown");
    await picker.waitFor();
    assert.equal(await picked(), ids[1], "the first press only reveals the picker");
    assert.equal(await picker.locator('[data-ui="surf-channel"]').count(), 3, "the picked channel sits between its neighbours");
    await page.keyboard.press("ArrowDown");
    assert.equal(await picked(), ids[2]);
    await page.waitForTimeout(300);
    assert.equal(seen.tunes.length, tunes, "nothing tunes while the picker steps");
    assert.equal(await nowTitle(), "Sports Net");
    await page.keyboard.press("Enter");
    await page.waitForFunction(() => document.querySelector("#player .now-title").textContent === "Movie Channel");
    assert.ok(await picker.isHidden());
    // PageDown steps too, and the picker tunes by itself 1.2 s after the last step.
    await page.keyboard.press("PageDown");
    await page.keyboard.press("PageDown");
    assert.equal(await picked(), ids[0], "Down wraps");
    await page.waitForFunction(() => document.querySelector("#player .now-title").textContent === "News");
    assert.ok(await picker.isHidden());
    // Escape closes the picker untouched; the player stays open.
    await page.keyboard.press("ArrowUp");
    await page.keyboard.press("ArrowUp");
    assert.equal(await picked(), ids[2], "Up wraps");
    await page.keyboard.press("Escape");
    assert.ok(await picker.isHidden());
    await page.waitForTimeout(1500);
    assert.equal(await nowTitle(), "News");
    assert.ok(await page.locator("#player").evaluate((p) => "open" in p.dataset), "Escape closed only the picker");
    await page.keyboard.press("ArrowUp");
    await page.keyboard.press("ArrowUp");
    await page.keyboard.press("Enter");
    await page.waitForFunction(() => document.querySelector("#player .now-title").textContent === "Movie Channel");
    // Left or Right on the picture opens the Guide drawer, as a sideways swipe does on Apple TV.
    await page.keyboard.press("ArrowRight");
    await page.waitForFunction(() => "guide" in document.querySelector("#player").dataset);
    await page.keyboard.press("Escape");
    await page.waitForFunction(() => !("guide" in document.querySelector("#player").dataset));
    await page.mouse.move(300, 300);
    await page.click('[data-act="ch-next"]');
    await page.waitForFunction(() => document.querySelector("#player .now-title").textContent === "News");
    await playing(page);
    // Rapid zaps while the old lease is still closing: each builds on the last, one stream survives.
    seen.closeDelay = 300;
    await page.locator('[data-act="ch-next"]').evaluate((b) => {
      for (let i = 0; i < 4; i++) b.click();
    });
    await page.waitForFunction(() => document.querySelector("#player .now-title").textContent === "Sports Net");
    seen.closeDelay = 0;
    await playing(page);
    const viewers = () => context.request.get(origin + "/LiveTv/Status").then((r) => r.json()).then((j) => j.Viewers.length);
    for (let i = 0; i < 40 && (await viewers()) !== 1; i++) await page.waitForTimeout(100);
    assert.equal(await viewers(), 1, "one lease after rapid zaps");
    await page.waitForTimeout(600);
    assert.equal(await viewers(), 1);
    clean(seen);
    await page.mouse.move(300, 300);
    await page.click('[data-act="ch-prev"]');
    await page.waitForFunction(() => document.querySelector("#player .now-title").textContent === "News");
    await playing(page);
    // Escape closes only the drawer; the second one closes the player.
    await page.keyboard.press("g");
    await drawer.locator('[data-ui="drawer-channel"]').first().waitFor();
    await page.keyboard.press("Escape");
    await page.waitForFunction(() => !("guide" in document.querySelector("#player").dataset));
    assert.ok(await page.locator("#player").evaluate((p) => "open" in p.dataset));
    await advancing(page);
    // The LIVE button returns to the live edge after a pause.
    await page.keyboard.press(" ");
    await page.waitForFunction(() => document.querySelector("video").paused);
    await page.waitForFunction(() => document.querySelector(".live-pill").hasAttribute("data-behind"));
    await page.mouse.move(300, 300);
    await pill.click();
    await page.waitForFunction(() => !document.querySelector("video").paused);
    await page.keyboard.press("Escape");
    await page.waitForFunction(() => !document.body.dataset.player);
    clean(seen);
    // Let the tuner finish releasing the channel before the next viewer joins it.
    for (let i = 0; i < 50 && (await viewers()) !== 0; i++) await page.waitForTimeout(100);
    await page.waitForTimeout(500);
    await close();
  }

  // -- phone 390x844: HUD, touch gestures --
  {
    const { page, seen, cdp, close } = await open({ width: 390, height: 844 }, true);
    await page.mouse.move(100, 100);
    await hud(page, "phone live");
    await logoFits(page, "phone");
    assert.ok(await page.locator('[data-act="guide"]').isVisible());
    // Brand-new player: the dock sits above the iOS URL pill, so the bottom edge keeps breathing room.
    const gap = await page.evaluate(() => innerHeight - document.querySelector('[data-act="toggle"]').getBoundingClientRect().bottom);
    assert.ok(gap >= 20, "bottom breathing room " + gap);
    if (shots) await page.waitForTimeout(500).then(() => page.screenshot({ path: shots + "/live-hud-390.png" }));
    const same = async (name) => {
      await page.waitForTimeout(500);
      assert.equal(await title(page).textContent(), name);
    };
    // Edge starts are left to the browser: left, right and bottom edges do nothing.
    await swipe(page, cdp, [8, 600], [8, 400]);
    await swipe(page, cdp, [383, 400], [150, 400]);
    await swipe(page, cdp, [195, 840], [195, 640]);
    await same("News");
    assert.equal(await page.locator('[data-ui="live-drawer"]').evaluate((d) => d.inert), true);
    // Swipe up: next channel, with the zap banner.
    await swipe(page, cdp, [195, 600], [195, 420]);
    await page.waitForFunction(() => document.querySelector("#player .now-title").textContent === "Sports Net");
    assert.match(await page.locator('[data-ui="zap-banner"]').textContent(), /Ch 2 · Sports Net/);
    await playing(page);
    // Swipe down: previous channel.
    await swipe(page, cdp, [195, 420], [195, 600]);
    await page.waitForFunction(() => document.querySelector("#player .now-title").textContent === "News");
    await playing(page);
    // Right-to-left opens the guide; the picture goes on playing.
    await swipe(page, cdp, [300, 400], [100, 410]);
    await page.waitForFunction(() => "guide" in document.querySelector("#player").dataset);
    await page.locator('[data-ui="drawer-channel"]').first().waitFor();
    await advancing(page);
    assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
    await page.waitForFunction(() => Math.abs(document.querySelector('[data-ui="live-drawer"]').getBoundingClientRect().right - innerWidth) < 1);
    // A long channel name ends in an ellipsis; the drawer never scrolls sideways.
    await page.locator('[data-ui="drawer-channel"] strong').first().evaluate((e) => (e.lastChild.textContent = "US: Cartoon Network (Italian Feed HD Backup)"));
    const clip = await page.locator('[data-ui="drawer-channel"] strong').first().evaluate((e) => ({ o: getComputedStyle(e).textOverflow, sw: e.scrollWidth, cw: e.clientWidth }));
    assert.equal(clip.o, "ellipsis");
    assert.ok(clip.sw > clip.cw, "long name is clipped by the ellipsis");
    assert.ok(await page.locator('[data-ui="live-drawer"]').evaluate((d) => d.scrollWidth <= d.clientWidth), "drawer overflows sideways");
    const box = await page.locator('[data-ui="live-drawer"]').boundingBox();
    assert.ok(Math.abs(box.width - 335.4) < 1 && Math.abs(box.x + box.width - 390) < 1, "drawer is min(380px, 86vw)");
    if (shots) await page.waitForTimeout(500).then(() => page.screenshot({ path: shots + "/live-drawer-390.png" }));
    // Swiping up inside the open drawer does not zap; left-to-right closes it.
    await swipe(page, cdp, [200, 600], [200, 400]);
    await same("News");
    await swipe(page, cdp, [150, 300], [330, 310]);
    await page.waitForFunction(() => !("guide" in document.querySelector("#player").dataset));
    // A tap on the dimmed backdrop closes it too.
    await swipe(page, cdp, [300, 400], [100, 410]);
    await page.waitForFunction(() => "guide" in document.querySelector("#player").dataset);
    await page.mouse.click(20, 300);
    await page.waitForFunction(() => !("guide" in document.querySelector("#player").dataset));
    await page.locator("#player").focus();
    // Landscape keeps the dock on one row.
    await page.setViewportSize({ width: 844, height: 390 });
    await hud(page, "phone landscape");
    await page.setViewportSize({ width: 390, height: 844 });
    assert.ok(seen.tunes.length >= 3);
    clean(seen);
    // Close the player so the tuner lease goes back before the context is dropped.
    await page.mouse.move(100, 100);
    await page.click("#stop");
    await page.waitForFunction(() => !document.body.dataset.player);
    await close();
  }
}

// ---- Live TV picker, in-player Guide drawer and foldable postures (16 mock channels, 4 M3U groups) ----
async function liveGuide({ browser, origin, state }) {
  const seed = await browser.newContext({ storageState: state });
  const livePage = await seed.newPage();
  await livePage.route("**/Users/Me", async (route) => {
    const me = await (await route.fetch()).json();
    me.Policy.LiveOnly = true;
    await route.fulfill({ json: me });
  });
  await livePage.goto(origin + "/");
  await livePage.locator('[data-ui="channel"]').first().waitFor();
  assert.equal(await livePage.locator('[data-tab="Movie"]:visible, [data-tab="Series"]:visible').count(), 0);
  await livePage.close();
  const real = (await seed.request.get(origin + "/LiveTv/Channels").then((r) => r.json())).Items;
  await seed.close();
  const mock = guideMock(["Sports Net", "News", "Movie Channel"].map((n) => real.find((c) => c.Name === n)), { hostile: true });
  const open = async (viewport, { query = "", touch = false, init, tab = true, clock = false, oldPlayer = false } = {}) => {
    const context = await browser.newContext({ viewport, storageState: state, hasTouch: touch });
    const page = await context.newPage();
    page.setDefaultTimeout(8000);
    const errors = [],
      guides = [];
    page.on("pageerror", (e) => errors.push(e.message));
    page.on("console", (m) => m.type() === "error" && !/status of 404|ERR_FAILED/.test(m.text()) && errors.push(m.text()));
    page.on("request", (r) => /\/LiveTv\/Programs\?/.test(r.url()) && !r.url().includes("IsAiring") && guides.push(new URL(r.url()).searchParams));
    await page.route("**/*", (route) => (route.request().url().startsWith(origin + "/") ? route.fallback() : route.abort()));
    await routeGuide(page, mock);
    if (oldPlayer) {
      await page.route("**/player.js", (route) =>
        route.fulfill({
          contentType: "text/javascript",
          body: 'export { play, playSeries, setLineup, stop } from "./player.js?previous";',
        }),
      );
    }
    if (init) await page.addInitScript(init);
    if (clock) await page.clock.install();
    await page.goto(origin + "/" + query);
    if (tab) {
      await page.click('[data-tab="Live"]');
      await page.locator('[data-ui="channel"]').first().waitFor();
    }
    return { page, context, errors, guides };
  };
  const shown = (page) => page.evaluate(() => [...document.querySelectorAll('[data-ui="channel"]')].filter((b) => !b.closest("[hidden]")).length);
  const overflow = (page) => page.evaluate(() => document.documentElement.scrollWidth - innerWidth);
  const playing = (page) =>
    page.waitForFunction(() => {
      const v = document.querySelector("video");
      return !v.paused && v.readyState >= 2;
    });
  const textButtonsHaveIcons = (page, label) =>
    page.evaluate(() =>
      [...document.querySelectorAll("button")]
        // Guide grid blocks are programme cells, like cards: their text is the glyph.
        .filter((b) => b.checkVisibility({ visibilityProperty: true }) && b.textContent.trim() && !b.querySelector("svg") && b.dataset.ui !== "guide-block")
        .map((b) => b.textContent.trim()),
    ).then((bad) => assert.deepEqual(bad, [], label + ": text buttons without an icon"));
  // The image lies inside its tile's padding box.
  const fits = async (page, tile, pad, label) => {
    await page.waitForFunction((t) => document.querySelector(t + " img")?.complete, tile);
    const r = await page.evaluate((t) => {
      const box = document.querySelector(t);
      const img = box.querySelector("img").getBoundingClientRect();
      const b = box.getBoundingClientRect();
      return { w: box.offsetWidth, h: box.offsetHeight, pad: parseFloat(getComputedStyle(box).paddingLeft), dl: img.left - b.left, dt: img.top - b.top, dr: b.right - img.right, db: b.bottom - img.bottom };
    }, tile);
    assert.equal(r.pad, pad, label + ": tile padding");
    for (const d of [r.dl, r.dt, r.dr, r.db]) assert.ok(d >= pad - 0.6, label + ": logo touches the tile edge " + JSON.stringify(r));
    return r;
  };
  const stop = async (page) => {
    await page.click("#stop").catch(() => {});
    await page.waitForFunction(() => !document.body.dataset.player);
  };
  // Rows scrolled past the Guide head vanish at it, never in the band above it or behind the nav, and take no
  // clicks there: scroll the rows (their own region, or the page in a short window) to the end and hit-test
  // everything above the first row. Hit tests wait out the tab transition.
  const rowsStayUnderHead = async (page, label) => {
    await page.waitForFunction(() => !document.documentElement.dataset.vt);
    const r = await page.evaluate(() => {
      const list = document.querySelector(".guide-list");
      list.scrollTop = list.scrollHeight;
      scrollTo(0, document.documentElement.scrollHeight);
      const head = document.querySelector(".guide-head").getBoundingClientRect();
      const first = document.querySelector('[data-ui="guide-row"]').getBoundingClientRect().top;
      const hits = [];
      for (let y = 2; y < head.bottom; y += 8)
        for (let x = head.left + 4; x < head.right; x += 40)
          if (document.elementFromPoint(x, y)?.closest(".guide-list")) hits.push([x, y]);
      const out = { head: head.bottom, first, region: list.scrollTop > 0, page: scrollY, hits: hits.slice(0, 5) };
      list.scrollTop = 0;
      scrollTo(0, 0);
      return out;
    });
    assert.ok(r.first < r.head - 64 && r.hits.length === 0, label + ": rows show above the Guide head " + JSON.stringify(r));
    return r;
  };
  // Tuner leases held by every browser on the server.
  const viewers = (context) => context.request.get(origin + "/LiveTv/Status").then((r) => r.json()).then((j) => j.Viewers.length);
  const leasesSettle = async (context, n) => {
    for (let i = 0; i < 50 && (await viewers(context)) !== n; i++) await new Promise((r) => setTimeout(r, 100));
    assert.equal(await viewers(context), n, "tuner leases");
  };

  // The guide loads on demand and may be newer than the player in an open tab.
  {
    const { page, context, errors } = await open({ width: 1920, height: 1080 }, { oldPlayer: true });
    const channel = page.locator('[data-ui="guide-row"]').first().locator(".blk.on");
    await channel.hover();
    await page.waitForTimeout(2200);
    assert.equal(await viewers(context), 0);
    assert.equal(await page.locator('[data-ui="guide-preview"]').getAttribute("data-state"), "idle");
    await channel.click();
    await playing(page);
    await stop(page);
    await leasesSettle(context, 0);
    assert.deepEqual(errors, []);
    await context.close();
  }
  // ---- 1920 x 1080: Guide grid, search, groups, paging ----
  {
    const { page, context, errors, guides } = await open({ width: 1920, height: 1080 });
    const rows = page.locator('[data-ui="channel"]');
    assert.equal(await rows.count(), 16);
    assert.ok(await page.locator('[data-ui="live-axis"]').isVisible(), "wide screens show the Guide grid");
    // Decluttered: the tab names the screen, so no title or count; no view switcher, axis buttons or Refresh.
    assert.ok(await page.locator("#live .live-head").isHidden(), "the title and count show on the Guide grid");
    assert.equal(await page.locator('[data-ui="live-view"], [data-ui="refresh-channels"], .ax-btn').count(), 0);
    // The search field hides until Search opens it; the group pills sit beside the preview, under the programme.
    const input = page.locator('[data-ui="live-filter"]');
    assert.ok(await input.isHidden(), "the search field shows with no search");
    const side = await page.evaluate(() => {
      const r = (s) => document.querySelector(s).getBoundingClientRect();
      const p = r('[data-ui="guide-preview"]'),
        g = r(".pills"),
        i = r('[data-ui="guide-info"]');
      return { beside: g.left >= p.right && g.top < p.bottom && g.bottom <= p.bottom + 1, under: g.top >= i.bottom - 1 };
    });
    assert.ok(side.beside && side.under, "pills beside the preview " + JSON.stringify(side));
    assert.equal(await page.locator(".ticks span").count(), 6, "six half-hour columns");
    // The guide is one window, 6 h ahead from the current half hour, fetched page by page.
    const slot0 = Math.floor(Date.now() / 18e5) * 18e5;
    assert.deepEqual(guides.map((q) => q.get("StartIndex")), Array.from({ length: Math.ceil(mock.guide.length / 50) }, (_, i) => String(i * 50)));
    assert.equal(guides[0].get("MinEndDate"), new Date(slot0).toISOString());
    assert.equal(guides[0].get("MaxStartDate"), new Date(slot0 + 6 * 36e5).toISOString());
    // The preview, the programme and the axis stay put; the rows fill the rest of the screen and scroll alone.
    const geo = await page.evaluate(() => {
      const list = document.querySelector(".guide-list").getBoundingClientRect();
      const r = [...document.querySelectorAll('[data-ui="guide-row"]')].map((b) => b.getBoundingClientRect());
      return { h: r[0].height, fit: r.filter((x) => x.bottom <= list.bottom + 0.5).length, bottom: list.bottom, page: document.documentElement.scrollHeight - innerHeight };
    });
    assert.ok(geo.h >= 62 && geo.h <= 66, "row is " + geo.h + " px tall");
    assert.ok(geo.fit >= 8, "only " + geo.fit + " channels fit at 1080p");
    assert.ok(geo.page <= 0 && geo.bottom > 1080 - 40, "the rows fill the screen and the page never scrolls " + JSON.stringify(geo));
    assert.ok((await overflow(page)) <= 0, "1920: horizontal overflow");
    const under = await rowsStayUnderHead(page, "1920");
    assert.ok(under.region && under.page === 0, "1920: the rows scroll in their own region " + JSON.stringify(under));
    // Every row covers the window edge to edge: programmes clipped, holes filled with "No information".
    const tracks = await page.evaluate(() =>
      [...document.querySelectorAll('[data-ui="guide-row"] .track')].map((t) => {
        const box = t.getBoundingClientRect();
        const b = [...t.children].map((x) => x.getBoundingClientRect());
        return { left: b[0].left - box.left, right: box.right - b.at(-1).right, joined: b.every((x, i) => !i || Math.abs(x.left - b[i - 1].right) < 1) };
      }),
    );
    assert.ok(tracks.every((t) => Math.abs(t.left) < 1 && Math.abs(t.right) < 1 && t.joined), JSON.stringify(tracks));
    assert.equal(await page.locator('[data-ui="guide-row"] .blk.on [data-ui="channel-program"]').count(), 15);
    assert.equal(await page.locator('[data-ui="guide-row"] .blk.on [data-ui="program-progress"] i').count(), 15);
    assert.deepEqual(await page.locator('[data-ui="guide-row"]').nth(14).locator('[data-ui="guide-block"]').allTextContents(), ["No information"]);
    // The now line sits inside the first slot; the country tag leaves the name, not the tooltip.
    const now = await page.locator(".tl").evaluate((t) => [parseFloat(t.style.getPropertyValue("--now")), t.hasAttribute("data-past")]);
    assert.ok(now[0] >= 0 && now[0] <= 100 / 6 && !now[1], "now line at " + now);
    assert.equal(await rows.nth(13).locator(".name").textContent(), "Bloomberg");
    assert.equal(await rows.nth(13).getAttribute("title"), "UK: Bloomberg");
    assert.equal(await page.locator('[data-ui="channel"] b').count(), 0, "channel names are text, never markup");
    assert.ok((await rows.nth(15).textContent()).includes("<b>XSS</b>"));
    const tile = await fits(page, '[data-ui="channel"] .logo', 6, "timeline");
    assert.equal([tile.w, tile.h].join("x"), "44x44");
    await textButtonsHaveIcons(page, "live picker");
    // The programme on top follows focus and hover.
    const infoTitle = () => page.locator('[data-ui="guide-info-title"]').textContent();
    const focus = () =>
      page.evaluate(() => {
        const a = document.activeElement;
        return { ui: a.dataset.ui, row: a.closest("[data-ui=guide-row]")?.dataset.id, on: a.classList.contains("on") };
      });
    const ids = await page.locator('[data-ui="guide-row"]').evaluateAll((r) => r.map((x) => x.dataset.id));
    assert.equal(await infoTitle(), await page.locator('[data-ui="guide-row"]').first().locator(".blk.on .t").textContent(), "opens on the first channel's programme on now");
    assert.equal(await page.locator('[data-ui="guide-info"] [data-ui="live-badge"]').count(), 1);
    const upcoming = page.locator('[data-ui="guide-row"]').nth(2).locator('[data-ui="guide-block"]').nth(1);
    const upcomingName = await upcoming.locator(".t").textContent();
    await upcoming.hover();
    assert.equal(await infoTitle(), upcomingName);
    assert.equal(await page.locator('[data-ui="guide-info"] [data-ui="live-badge"]').count(), 0, "a later programme is not live");
    // A future block says when it starts instead of tuning.
    await upcoming.click();
    await page.locator("#message").filter({ hasText: upcomingName + " starts at " }).waitFor();
    assert.equal(await page.evaluate(() => !!document.body.dataset.player), false, "a future programme tuned");
    // Keyboard: Down from the search field lands on the programme on now; arrows walk blocks and rows.
    await page.keyboard.press("/");
    assert.ok(await input.isVisible());
    await page.keyboard.press("ArrowDown");
    assert.deepEqual(await focus(), { ui: "guide-block", row: ids[0], on: true });
    assert.equal(await infoTitle(), await page.evaluate(() => document.activeElement.querySelector(".t").textContent));
    await page.keyboard.press("ArrowDown");
    assert.deepEqual(await focus(), { ui: "guide-block", row: ids[1], on: true }, "Down keeps the time");
    await page.keyboard.press("ArrowLeft");
    assert.equal((await focus()).ui, "channel", "Left from the first block at now reaches the channel");
    await page.keyboard.press("ArrowRight");
    assert.deepEqual(await focus(), { ui: "guide-block", row: ids[1], on: true });
    // Right past the last block pages 30 min forward and lands on the block at the old edge.
    const first6 = await page.locator(".ticks span").allTextContents();
    for (let i = 0; i < 12 && (await page.locator(".now-tag").textContent()) === "NOW"; i++) await page.keyboard.press("ArrowRight");
    assert.equal(await page.locator(".now-tag").textContent(), "+30m");
    assert.equal((await page.locator(".ticks span").allTextContents())[0], first6[1], "paged 30 minutes");
    assert.equal((await focus()).row, ids[1], "paging keeps the row");
    const atEdge = await page.evaluate(() => {
      const r = document.activeElement.getBoundingClientRect(),
        t = document.querySelector(".ticks span:last-child").getBoundingClientRect();
      return r.left <= t.left + 1 && r.right >= t.left - 1;
    });
    assert.ok(atEdge, "focus lands on the block at the old right edge");
    // Left past the first block pages back, never before now.
    for (let i = 0; i < 30 && (await page.locator(".now-tag").textContent()) !== "NOW"; i++) await page.keyboard.press("ArrowLeft");
    assert.deepEqual(await page.locator(".ticks span").allTextContents(), first6);
    for (let i = 0; i < 8; i++) await page.keyboard.press("ArrowLeft");
    assert.deepEqual(await page.locator(".ticks span").allTextContents(), first6, "the grid never pages before now");
    assert.equal((await focus()).ui, "channel");
    await page.keyboard.press("ArrowRight");
    assert.ok(await input.isHidden(), "the empty field closes once focus leaves it");
    // Up from the first row reaches the selected group pill (the field is closed); Down returns to the grid.
    await page.keyboard.press("ArrowUp");
    await page.keyboard.press("ArrowUp");
    assert.deepEqual(await page.evaluate(() => [document.activeElement.dataset.ui, document.activeElement.getAttribute("aria-pressed")]), ["live-group", "true"]);
    await page.keyboard.press("ArrowRight");
    assert.equal(await page.evaluate(() => document.activeElement.textContent), "Sports", "Right walks the pills");
    await page.keyboard.press("ArrowDown");
    assert.deepEqual(await focus(), { ui: "guide-block", row: ids[0], on: true }, "Down from a pill enters the grid");
    // A sideways swipe or Shift+wheel pages the window half an hour; Now returns.
    const ticks = () => page.locator(".ticks span").allTextContents();
    const first = await ticks();
    assert.ok(await page.locator('[data-ui="live-now"]').isHidden());
    const mid = await page.locator('[data-ui="guide-row"]').nth(3).boundingBox();
    await page.mouse.move(mid.x + mid.width / 2, mid.y + mid.height / 2);
    await page.mouse.wheel(120, 0);
    await page.waitForFunction((t) => document.querySelector(".ticks span").textContent === t, first[1]);
    assert.equal(await page.locator(".now-tag").textContent(), "+30m");
    await page.mouse.wheel(40, 0);
    await page.waitForTimeout(100);
    assert.equal((await ticks())[0], first[1], "a small swipe waits for more");
    await page.keyboard.down("Shift");
    await page.mouse.wheel(0, 50);
    await page.keyboard.up("Shift");
    await page.waitForFunction((t) => document.querySelector(".ticks span").textContent === t, first[2]);
    await page.mouse.wheel(-200, 0);
    await page.waitForFunction((t) => document.querySelector(".ticks span").textContent === t, first[1]);
    const scrolled = await page.locator(".guide-list").evaluate((l) => l.scrollTop);
    await page.mouse.wheel(0, 200);
    await page.waitForFunction((y) => document.querySelector(".guide-list").scrollTop > y, scrolled);
    assert.equal((await ticks())[0], first[1], "a vertical wheel scrolls the rows, not the time");
    await page.locator(".guide-list").evaluate((l) => (l.scrollTop = 0));
    assert.ok(await page.locator('[data-ui="live-now"]').isVisible());
    // The Now chip vanishes back at now and hands focus to the programme on now.
    await page.locator('[data-ui="live-now"]').focus();
    await page.keyboard.press("Enter");
    assert.deepEqual(await ticks(), first);
    assert.ok(await page.locator('[data-ui="live-now"]').isHidden());
    assert.deepEqual(await focus(), { ui: "guide-block", row: ids[0], on: true }, "focus fell off with the Now chip");
    // Search on Live TV searches the guide in place: the nav button opens the field, never #/search.
    const find = page.locator('[data-ui="search-entry"]');
    assert.equal(await find.locator(".lbl").textContent(), "Search Live TV");
    await find.click();
    assert.equal(await page.evaluate(() => document.activeElement.dataset.ui), "live-filter");
    assert.ok(await input.isVisible());
    assert.equal(await page.locator("#search:visible").count(), 0);
    assert.ok(!page.url().includes("#/search"), page.url());
    // Filter: name, number, programme; clear button; empty state.
    assert.ok(await page.locator('[data-ui="live-filter-clear"]').isHidden());
    await input.fill("espn");
    assert.equal(await shown(page), 1);
    assert.equal(await page.locator('[data-ui="live-count"]').textContent(), "1 of 16 channels");
    assert.ok(await page.locator('[data-ui="live-filter-clear"]').isVisible());
    await page.click('[data-ui="live-filter-clear"]');
    assert.equal(await shown(page), 16);
    assert.equal(await input.inputValue(), "");
    await input.fill("103");
    assert.equal(await shown(page), 1, "channel numbers match");
    await input.fill("World News");
    assert.ok((await shown(page)) >= 1, "the airing programme matches");
    await input.fill("zzzz");
    assert.equal(await shown(page), 0);
    assert.ok(await page.locator('[data-ui="live-no-match"]').isVisible());
    await page.click('[data-ui="live-filter-clear"]');
    assert.ok(await page.locator('[data-ui="live-no-match"]').isHidden());
    // Categories: All plus four groups; each narrows the list.
    const pills = page.locator('[data-ui="live-group"]');
    assert.deepEqual(await pills.allTextContents(), ["All", "Sports", "News", "Entertainment", "Kids"]);
    await pills.filter({ hasText: "Kids" }).click();
    assert.equal(await shown(page), 4);
    assert.equal(await pills.filter({ hasText: "Kids" }).getAttribute("aria-pressed"), "true");
    assert.equal(await pills.first().getAttribute("aria-pressed"), "false");
    await pills.filter({ hasText: "News" }).click();
    assert.equal(await shown(page), 4);
    await pills.first().click();
    assert.equal(await shown(page), 16);
    assert.ok(await input.isHidden(), "a pill click closes the empty field");
    // Keyboard: `/` opens the field, Down walks into the list, Escape clears, Page keys jump.
    await page.evaluate(() => document.activeElement.blur());
    await page.keyboard.press("/");
    assert.equal(await page.evaluate(() => document.activeElement.dataset.ui), "live-filter");
    await page.keyboard.type("cnn");
    assert.equal(await shown(page), 1);
    await page.keyboard.press("ArrowDown");
    assert.equal(await page.evaluate(() => document.activeElement.dataset.ui), "guide-block");
    assert.ok(await input.isVisible(), "a search term keeps the field open");
    await page.keyboard.press("Escape");
    assert.equal(await shown(page), 16, "Escape clears the filter from the list");
    assert.ok(await input.isHidden());
    assert.equal(await page.locator("#search:visible").count(), 0, "/ must not open Search on this screen");
    // In the field, Escape clears the term, then a second Escape closes the field and returns to the grid.
    await page.keyboard.press("/");
    await page.keyboard.type("hbo");
    await page.keyboard.press("Escape");
    assert.equal(await input.inputValue(), "");
    assert.equal(await page.evaluate(() => document.activeElement.dataset.ui), "live-filter");
    await page.keyboard.press("Escape");
    assert.deepEqual(await focus(), { ui: "guide-block", row: ids[0], on: true });
    assert.ok(await input.isHidden());
    // `/` typed into another field stays text.
    await page.evaluate(() => document.body.append(Object.assign(document.createElement("input"), { id: "probe" })));
    await page.locator("#probe").focus();
    await page.keyboard.press("/");
    assert.equal(await page.locator("#probe").inputValue(), "/");
    assert.ok(await input.isHidden());
    await page.locator("#probe").evaluate((e) => e.remove());
    await rows.first().focus();
    await page.keyboard.press("ArrowDown");
    assert.equal(await page.evaluate(() => document.activeElement.dataset.id), await rows.nth(1).getAttribute("data-id"));
    await page.keyboard.press("PageDown");
    assert.equal(await page.evaluate(() => document.activeElement.dataset.id), await rows.nth(9).getAttribute("data-id"));
    await page.keyboard.press("PageUp");
    assert.equal(await page.evaluate(() => document.activeElement.dataset.id), await rows.nth(1).getAttribute("data-id"));
    await page.keyboard.press("ArrowUp");
    await page.keyboard.press("ArrowUp");
    assert.equal(await page.evaluate(() => document.activeElement.dataset.ui), "live-group", "Up from the first row reaches the pills");
    // Up from the first row reaches the open search field instead.
    await page.keyboard.press("/");
    await page.keyboard.type("n");
    await rows.first().focus();
    await page.keyboard.press("ArrowUp");
    assert.equal(await page.evaluate(() => document.activeElement.dataset.ui), "live-filter");
    await page.keyboard.press("Escape");
    await page.keyboard.press("Escape");
    // On another tab, Search still opens the Search page.
    await page.click('[data-tab="Movie"]');
    await page.locator("#browse").waitFor();
    assert.equal(await find.locator(".lbl").textContent(), "Search");
    await find.click();
    await page.locator("#search").waitFor();
    assert.ok(page.url().includes("#/search"), page.url());
    await page.goBack();
    await page.locator("#search").waitFor({ state: "hidden" });
    // Re-entering the tab with one group left hides the pills and shows every channel.
    let channelsNow = mock.lineup.map((c) => ({ ...c, Tags: ["Sports"] }));
    await page.route("**/LiveTv/Channels*", (route) => route.fulfill({ json: { Items: channelsNow, TotalRecordCount: channelsNow.length } }));
    await page.click('[data-tab="Live"]');
    await page.locator("#live").waitFor();
    assert.equal(await shown(page), 16, "one group left: every channel shows");
    assert.ok(await page.locator(".pills").isHidden());
    await rows.first().focus();
    await page.keyboard.press("ArrowUp");
    assert.equal(await page.evaluate(() => document.activeElement.dataset.ui), "live-filter", "with no pills, Up opens the search field");
    await page.keyboard.press("Escape");
    channelsNow = mock.lineup;
    await page.click('[data-tab="Movie"]');
    await page.click('[data-tab="Live"]');
    await page.locator("#live").waitFor();
    assert.deepEqual(await pills.allTextContents(), ["All", "Sports", "News", "Entertainment", "Kids"]);
    assert.equal(await shown(page), 16);
    assert.deepEqual(errors, []);

    // ---- in-player Guide drawer ----
    await rows.first().click();
    await playing(page);
    await page.mouse.move(100, 100);
    await page.click('[data-act="guide"]');
    const drawer = page.locator('[data-ui="live-drawer"]');
    const dRows = drawer.locator('[data-ui="drawer-channel"]');
    await dRows.first().waitFor();
    assert.equal(await dRows.count(), 16);
    const filter = drawer.locator('[data-ui="drawer-filter"]');
    assert.ok(await filter.isVisible());
    const row = await dRows.first().boundingBox();
    assert.ok(row.height >= 56 && row.height <= 68, "drawer row is " + row.height + " px");
    // The tuned row is a raised glass card with a LIVE badge: no edge bar, no play arrow.
    const active = drawer.locator("[aria-current]");
    assert.equal(await active.count(), 1);
    const shadow = await active.evaluate((e) => getComputedStyle(e).boxShadow);
    assert.ok(!/(^|\s)3px 0px 0px/.test(shadow), "crescent shadow: " + shadow);
    assert.ok(/inset/.test(shadow), "inner ring: " + shadow);
    assert.ok(await active.locator('[data-ui="live-badge"]').isVisible());
    assert.equal(await drawer.locator('[data-ui="live-badge"]').count(), 1);
    assert.equal(await active.locator(".dr-go").count(), 0, "no play arrow on the playing channel");
    assert.ok((await dRows.nth(1).locator(".dr-go").count()) === 1);
    const dTile = await fits(page, '[data-ui="drawer-channel"] .dr-logo', 5, "drawer");
    assert.equal([dTile.w, dTile.h].join("x"), "42x42");
    await textButtonsHaveIcons(page, "drawer");
    assert.ok(await drawer.evaluate((d) => d.scrollWidth <= d.clientWidth), "drawer overflows sideways");
    // Typing never reaches a player hotkey; the list filters; Escape clears, then closes.
    const state0 = await page.evaluate(() => ({ muted: document.querySelector("video").muted, paused: document.querySelector("video").paused }));
    await filter.click();
    await page.keyboard.type("gmfls ");
    assert.equal(await filter.inputValue(), "gmfls ");
    assert.deepEqual(await page.evaluate(() => ({ muted: document.querySelector("video").muted, paused: document.querySelector("video").paused })), state0, "hotkeys fired while typing");
    assert.equal(await dRows.count(), 0);
    assert.equal(await drawer.locator('[data-ui="no-match"]').textContent(), "No matching channels");
    await filter.fill("news");
    const names = await dRows.evaluateAll((r) => r.map((x) => x.textContent.toLowerCase()));
    assert.ok(names.length >= 3 && names.every((t) => t.includes("news")), names.join("|"));
    await page.keyboard.press("ArrowDown");
    assert.equal(await page.evaluate(() => document.activeElement.dataset.ui), "drawer-channel");
    await page.keyboard.press("ArrowUp");
    assert.equal(await page.evaluate(() => document.activeElement.dataset.ui), "drawer-filter");
    await page.keyboard.press("Escape");
    assert.equal(await filter.inputValue(), "");
    assert.equal(await dRows.count(), 16);
    assert.ok(await page.evaluate(() => "guide" in document.querySelector("#player").dataset), "first Escape only clears the filter");
    await filter.fill("x");
    await page.keyboard.press("Escape");
    await page.keyboard.press("Escape");
    assert.ok(await page.evaluate(() => !("guide" in document.querySelector("#player").dataset) && "open" in document.querySelector("#player").dataset), "Escape closes the drawer, not the player");
    await page.click('[data-act="guide"]');
    assert.equal(await filter.inputValue(), "", "closing the drawer clears the filter");
    // Enter tunes the first match.
    await filter.fill("hbo");
    await page.keyboard.press("Enter");
    await page.waitForFunction(() => document.querySelector("#player .now-title").textContent === "HBO");
    assert.ok(await page.evaluate(() => !("guide" in document.querySelector("#player").dataset)));
    await playing(page);
    // Regression: timeupdate/progress during a press must not replace button icons and drop Safari clicks.
    const kept = await page.evaluate(() => {
      const v = document.querySelector("video");
      const muteSvg = document.querySelector('[data-act="mute"] svg');
      const toggleSvg = document.querySelector('[data-act="toggle"] svg');
      v.dispatchEvent(new Event("timeupdate"));
      v.dispatchEvent(new Event("progress"));
      return (
        document.querySelector('[data-act="mute"] svg') === muteSvg &&
        document.querySelector('[data-act="toggle"] svg') === toggleSvg
      );
    });
    assert.ok(kept, "timeupdate/progress replaced transport button SVG nodes");
    const muteBox = await page.locator('[data-act="mute"]').boundingBox();
    await page.mouse.move(muteBox.x + muteBox.width / 2, muteBox.y + muteBox.height / 2);
    await page.mouse.down();
    await page.evaluate(() => {
      const v = document.querySelector("video");
      v.dispatchEvent(new Event("timeupdate"));
      v.dispatchEvent(new Event("progress"));
    });
    await page.mouse.up();
    assert.equal(await page.evaluate(() => document.querySelector("video").muted), true, "mute did not toggle on first press");
    assert.equal(await page.locator('[data-act="mute"]').getAttribute("aria-label"), "Unmute");
    await page.click('[data-act="mute"]');
    assert.equal(await page.evaluate(() => document.querySelector("video").muted), false, "unmute did not toggle on first press");
    assert.equal(await page.locator('[data-act="mute"]').getAttribute("aria-label"), "Mute");
    // Back from full screen leaves full screen too, or the hidden player blanks the screen.
    await page.click('[data-act="full"]');
    await page.waitForFunction(() => document.fullscreenElement?.id === "player");
    await stop(page);
    await page.waitForFunction(() => !document.fullscreenElement);
    assert.ok(await page.locator("#live").isVisible(), "the guide shows after Back from full screen");
    assert.deepEqual(errors, []);
    // Leaving the tab hands back any preview lease before the context goes.
    await page.click('[data-tab="Movie"]');
    await leasesSettle(context, 0);
    await context.close();
  }

  // ---- 1920 x 1080: the muted live preview follows focus and hover, and holds at most one lease ----
  {
    const { page, context, errors } = await open({ width: 1920, height: 1080 });
    const tunes = [],
      closes = [];
    page.on("request", (r) => {
      if (r.url().includes("/PlaybackInfo")) tunes.push({ id: r.url().match(/Items\/(\w+)\//)[1], at: Date.now() });
      if (r.url().includes("/LiveStreams/Close")) closes.push({ lease: new URL(r.url()).searchParams.get("LiveStreamId"), at: Date.now() });
    });
    const box = page.locator('[data-ui="guide-preview"]');
    const pv = () => box.evaluate((b) => ({ state: b.dataset.state, id: b.dataset.id }));
    const showing = (id) =>
      page.waitForFunction(
        (id) => {
          const b = document.querySelector('[data-ui="guide-preview"]'),
            v = b.querySelector("video");
          return b.dataset.state === "playing" && b.dataset.id === id && v.muted && !v.paused && v.readyState >= 2;
        },
        id,
        { timeout: 10000 },
      );
    const [espn, cnn, hbo, cartoon] = mock.lineup.map((c) => c.Id);
    const onNow = (i) => page.locator('[data-ui="guide-row"]').nth(i).locator(".blk.on");
    // The same top as Apple TV: a 16:9 preview beside the programme, the axis below, rows filling the rest.
    const top = await page.evaluate(() => {
      const r = (s) => document.querySelector(s).getBoundingClientRect();
      const p = r('[data-ui="guide-preview"]'),
        i = r('[data-ui="guide-info"]'),
        a = r(".axis");
      return { ratio: p.width / p.height, h: p.height, beside: i.left >= p.right && i.top < p.bottom, below: a.top >= p.bottom };
    });
    assert.ok(Math.abs(top.ratio - 16 / 9) < 0.02 && top.h >= 180 && top.beside && top.below, "preview layout " + JSON.stringify(top));
    // Nothing tunes before focus or the pointer asks for a channel; the box shows the first channel's logo.
    assert.equal((await pv()).state, "idle");
    assert.equal(await box.locator('[data-ui="preview-logo"]').count(), 1);
    await page.waitForTimeout(2300);
    assert.equal(tunes.length, 0, "the preview tuned without focus or hover");
    await onNow(1).hover();
    await page.mouse.move(5, 5);
    await page.waitForTimeout(2200);
    assert.equal(tunes.length, 0, "leaving the grid did not cancel the hover dwell");
    // Hover: one tune after the 2 s dwell, muted, beside that channel's programme.
    const hovered = Date.now();
    await onNow(1).hover();
    await page.waitForTimeout(1200);
    assert.equal(tunes.length, 0, "tuned before the dwell");
    await showing(cnn);
    assert.equal(tunes.length, 1);
    assert.equal(tunes[0].id, cnn);
    assert.ok(tunes[0].at - hovered >= 1900, "dwell " + (tunes[0].at - hovered) + " ms");
    assert.equal(await page.locator('[data-ui="guide-info"] .gi-channel').textContent(), "CNN");
    await leasesSettle(context, 1);
    // Moving on before the dwell ends tunes nothing; resting on a channel follows focus.
    for (const i of [4, 5, 6]) {
      await onNow(i).hover();
      await page.waitForTimeout(250);
    }
    assert.equal(tunes.length, 1, "a passing pointer tuned");
    await page.mouse.move(5, 1075);
    await onNow(0).focus();
    await showing(espn);
    assert.equal(tunes.length, 2);
    const closedBefore = closes.length;
    assert.ok(closes.length >= 1 && closes.at(-1).at <= tunes[1].at, "the old lease closes before the next tune");
    await leasesSettle(context, 1);
    // A channel that cannot tune says so, and still holds no lease.
    await page.keyboard.press("ArrowDown");
    await page.keyboard.press("ArrowDown");
    await page.keyboard.press("ArrowDown");
    assert.equal(await page.evaluate(() => document.activeElement.closest("[data-ui=guide-row]").dataset.id), cartoon);
    await page.waitForFunction(() => document.querySelector('[data-ui="guide-preview"]').dataset.state === "failed", null, { timeout: 10000 });
    assert.equal(await box.locator('[data-ui="preview-unavailable"]').textContent(), "Channel unavailable");
    assert.ok(closes.length > closedBefore, "ESPN's lease closed");
    await leasesSettle(context, 0);
    // Opening the previewed channel hands its lease to the player: no second tune, one lease.
    await page.keyboard.press("ArrowUp");
    assert.equal(await page.evaluate(() => document.activeElement.closest("[data-ui=guide-row]").dataset.id), hbo);
    await showing(hbo);
    const before = tunes.length,
      closed = closes.length;
    await page.keyboard.press("Enter");
    await playing(page);
    assert.equal(await page.locator("#player .now-title").textContent(), "HBO");
    assert.equal(tunes.length, before, "the player tuned a second time");
    assert.equal(closes.length, closed, "the handed-over lease was closed");
    assert.equal((await pv()).state, "idle");
    await leasesSettle(context, 1);
    // Back on the guide, the preview picks the channel up again after the dwell.
    await stop(page);
    await showing(hbo);
    await leasesSettle(context, 1);
    // Opening another channel stops the preview first: its lease closes before the player tunes.
    const n = tunes.length;
    await page.locator('[data-ui="guide-row"]').nth(1).locator('[data-ui="channel"]').click();
    await playing(page);
    assert.equal(await page.locator("#player .now-title").textContent(), "CNN");
    assert.equal(tunes.length, n + 1);
    assert.ok(closes.at(-1).at <= tunes.at(-1).at, "the preview lease closes before the player tunes");
    await leasesSettle(context, 1);
    await stop(page);
    await page.mouse.move(5, 1075);
    await onNow(1).focus();
    await showing(cnn);
    // A hidden page stops the preview; showing it again resumes it.
    const hide = (hidden) =>
      page.evaluate((hidden) => {
        Object.defineProperty(document, "hidden", { configurable: true, get: () => hidden });
        document.dispatchEvent(new Event("visibilitychange"));
      }, hidden);
    await hide(true);
    assert.equal((await pv()).state, "idle");
    await leasesSettle(context, 0);
    await hide(false);
    await showing(cnn);
    // Narrowing the window to the list drops the preview; so does leaving the tab.
    await page.setViewportSize({ width: 890, height: 1080 });
    await page.locator('.tl[data-view="list"]').waitFor();
    assert.equal(await page.locator("#live > .live-bar").count(), 1, "the search bar moves back above the list");
    await leasesSettle(context, 0);
    await page.setViewportSize({ width: 1920, height: 1080 });
    await page.locator('.tl[data-view="timeline"]').waitFor();
    await onNow(1).hover();
    await showing(cnn);
    await page.click('[data-tab="Movie"]');
    await leasesSettle(context, 0);
    assert.equal(await page.locator('[data-ui="guide-preview"] video').count(), 0, "the preview video still holds the stream");
    // The focused row stays visible as the keys walk the grid; the top never moves.
    await page.click('[data-tab="Live"]');
    await page.locator("#live").waitFor();
    await page.waitForFunction(() => !document.documentElement.dataset.vt);
    await onNow(0).focus();
    const headTop = await page.locator(".guide-head").evaluate((e) => e.getBoundingClientRect().top);
    const inView = () =>
      page.evaluate(() => {
        const a = document.activeElement.getBoundingClientRect(),
          l = document.querySelector(".guide-list").getBoundingClientRect();
        return a.top >= l.top - 0.5 && a.bottom <= l.bottom + 0.5;
      });
    for (let i = 0; i < 15; i++) {
      await page.keyboard.press("ArrowDown");
      assert.ok(await inView(), "focus left the rows' region after " + (i + 1) + " Down");
    }
    assert.equal(await page.evaluate(() => document.activeElement.closest("[data-ui=guide-row]").dataset.id), mock.lineup[15].Id);
    assert.ok((await page.locator(".guide-list").evaluate((l) => l.scrollTop)) > 0);
    await page.keyboard.press("PageUp");
    assert.ok(await inView());
    await page.keyboard.press("PageUp");
    assert.ok(await inView());
    assert.equal(await page.evaluate(() => scrollY), 0, "the page scrolled");
    assert.equal(await page.locator(".guide-head").evaluate((e) => e.getBoundingClientRect().top), headTop, "the head moved");
    await page.locator(".guide-list").evaluate((l) => (l.scrollTop = l.scrollHeight));
    await page.keyboard.press("/");
    await page.keyboard.press("Escape");
    assert.equal(await page.evaluate(() => document.activeElement.dataset.ui), "guide-block");
    assert.ok(await inView(), "closing search left focus outside the visible rows");

    // Hold the preview response while Enter opens a different channel through search.
    let release;
    const pending = new Promise((resolve) => (release = resolve));
    await page.route("**/Items/" + cnn + "/PlaybackInfo*", async (route) => {
      await pending;
      await route.fallback();
    }, { times: 1 });
    const tuning = page.waitForRequest("**/Items/" + cnn + "/PlaybackInfo*");
    await onNow(1).focus();
    await tuning;
    const beforeClose = closes.length;
    await page.keyboard.press("/");
    await page.keyboard.press("Enter");
    release();
    await playing(page);
    assert.equal(tunes.at(-1).id, espn);
    assert.equal(closes.length, beforeClose + 1);
    assert.ok(closes.at(-1).at <= tunes.at(-1).at, "the player tuned before the pending preview closed");
    await leasesSettle(context, 1);
    await stop(page);
    await page.click('[data-tab="Movie"]');
    await leasesSettle(context, 0);
    assert.deepEqual(errors, []);
    await context.close();
  }

  // ---- 1100 x 560: a short window scrolls the page under the sticky head, with no preview ----
  {
    const { page, context, errors } = await open({ width: 1100, height: 560 });
    assert.ok(await page.locator('[data-ui="guide-preview"]').isHidden());
    const under = await rowsStayUnderHead(page, "1100x560");
    assert.ok(!under.region && under.page > 0, "1100x560: the page scrolls " + JSON.stringify(under));
    assert.deepEqual(errors, []);
    await context.close();
  }

  // ---- 890 / 891 px: cards below, the Guide grid from 891 px; the guide reloads every 5 minutes ----
  {
    const { page, context, errors, guides } = await open({ width: 890, height: 800 }, { clock: true });
    assert.equal(await page.locator(".tl").getAttribute("data-view"), "list", "890 px keeps the channel cards");
    assert.equal(await page.locator("#live > .live-bar").count(), 1, "890: the search bar sits above the cards");
    await page.setViewportSize({ width: 891, height: 800 });
    await page.locator('.tl[data-view="timeline"]').waitFor();
    assert.equal(await page.locator(".guide-side > .live-bar").count(), 1, "891: the search bar moves under the programme");
    assert.ok(await page.locator("#live .live-head").isHidden());
    assert.equal(await page.locator(".ticks span").count(), 4, "four half-hour slots below 1280 px");
    assert.ok((await overflow(page)) <= 0, "891: horizontal overflow");
    const pages = Math.ceil(mock.guide.length / 50),
      before = guides.length;
    assert.equal(before, pages);
    const settle = async (n) => {
      for (let i = 0; i < 40 && guides.length < n; i++) await page.waitForTimeout(50);
      await page.waitForTimeout(150);
    };
    await page.clock.fastForward("01:00");
    await settle(before + 1);
    assert.equal(guides.length, before, "the minute tick only refreshes what is airing");
    await page.clock.fastForward("04:00");
    await settle(before + pages);
    assert.equal(guides.length, before + pages, "the guide reloads after 5 minutes, page by page");
    // No room for the live preview: the programme shows without video, and resting on a channel tunes nothing.
    let tunes = 0;
    page.on("request", (r) => r.url().includes("/PlaybackInfo") && tunes++);
    assert.ok(await page.locator('[data-ui="guide-info-title"]').isVisible());
    assert.ok(await page.locator('[data-ui="guide-preview"]').isHidden(), "891: the preview shows");
    await page.locator('[data-ui="guide-row"]').nth(1).locator(".blk.on").hover();
    await page.locator('[data-ui="guide-row"]').nth(1).locator(".blk.on").focus();
    await page.clock.fastForward("00:05");
    await page.waitForTimeout(200);
    assert.equal(tunes, 0, "891: the preview tuned");
    assert.deepEqual(errors, []);
    await context.close();
  }

  // ---- 390 x 844: compact list, no sideways scroll ----
  {
    const { page, context, errors } = await open({ width: 390, height: 844 }, { touch: true });
    assert.equal(await page.locator(".tl").getAttribute("data-view"), "list");
    // The narrow list keeps its title, search field and pills above the cards.
    for (const sel of ["h1.page-title", '[data-ui="live-filter"]', ".pills"])
      assert.ok(await page.locator("#live " + sel).isVisible(), "390: " + sel + " hidden");
    const order = await page.evaluate(() => ['.live-head', '.live-bar', '.guide-list'].map((s) => document.querySelector("#live " + s).getBoundingClientRect().top));
    assert.ok(order[0] < order[1] && order[1] < order[2], "390: title, then search, then cards " + order);
    assert.ok(await page.locator('[data-ui="live-axis"]').count() === 0);
    const m = await page.evaluate(() => {
      const r = [...document.querySelectorAll('[data-ui="channel"]')].map((b) => b.getBoundingClientRect());
      return { h: r[0].height, fit: r.filter((x) => x.bottom <= innerHeight).length };
    });
    assert.ok(m.fit >= 8 && m.h <= 76, JSON.stringify(m));
    assert.ok((await overflow(page)) <= 0, "390: horizontal overflow");
    assert.equal(await page.locator('[data-ui="live-group"]').count(), 5);
    const t = await fits(page, '[data-ui="channel"] .logo', 6, "phone");
    assert.equal(t.w, 46);
    // No play circle takes room from the row.
    assert.equal(await page.locator('[data-ui="channel"] .tune').first().evaluate((e) => getComputedStyle(e).position), "absolute");
    await page.locator('[data-ui="live-filter"]').fill("kids");
    assert.ok((await shown(page)) >= 0);
    await page.locator('[data-ui="live-filter"]').fill("");
    await page.locator('[data-ui="live-group"]').filter({ hasText: "Sports" }).click();
    assert.equal(await shown(page), 4);
    assert.ok((await overflow(page)) <= 0);
    await textButtonsHaveIcons(page, "phone list");
    assert.deepEqual(errors, []);
    await context.close();
  }

  // ---- foldables ----
  const hinge = (page) =>
    page.evaluate(() => {
      const p = document.querySelector("#player");
      const px = (n) => parseFloat(getComputedStyle(p).getPropertyValue(n));
      const r = (s) => document.querySelector(s).getBoundingClientRect();
      return { posture: p.dataset.posture, topBottom: px("--seg-top-h"), botTop: px("--seg-bot-top"), botH: px("--seg-bot-h"), video: r("#player video"), deck: r('[data-ui="duo-deck"]'), vh: innerHeight, vw: innerWidth };
    });
  const clearOfHinge = (page, from, to) =>
    page.evaluate(([from, to]) => {
      const rect = (e) => e.getBoundingClientRect();
      return [...document.querySelectorAll("#player *")]
        .filter((e) => e.checkVisibility({ visibilityProperty: true, opacityProperty: false }) && rect(e).width > 0 && rect(e).height > 0)
        .filter((e) => rect(e).top < to - 0.5 && rect(e).bottom > from + 0.5 && !e.closest("svg"))
        .map((e) => e.tagName + "." + e.className);
    }, [from, to]);
  // Tuned straight from Search, before the Live screen ever loaded: the deck fills once the lineup arrives.
  {
    const { page, context, errors } = await open({ width: 720, height: 1114 }, { query: "?posture=clamshell", touch: true, tab: false });
    await page.click('[data-ui="search-entry"]');
    await page.locator('[data-ui="search-input"]').fill("espn");
    // An exact channel name is the Top Result.
    await page.locator('[data-ui="search-group"][data-kind="top"] button').click();
    await playing(page);
    await page.waitForFunction(() => document.querySelectorAll('[data-ui="deck-channel"]').length === 16);
    assert.equal(await page.locator('[data-ui="deck-channel"][aria-current]').getAttribute("data-id"), mock.lineup[0].Id);
    await page.tap('[data-deck="close"]');
    await page.waitForFunction(() => !document.body.dataset.player);
    assert.deepEqual(errors, []);
    await context.close();
  }
  // Surface Duo, clamshell: the picture stays above the hinge, the deck below it.
  {
    const { page, context, errors } = await open({ width: 720, height: 1114 }, { query: "?posture=clamshell", touch: true });
    await page.locator('[data-ui="channel"]').first().tap();
    await playing(page);
    const g = await hinge(page);
    assert.equal(g.posture, "clamshell");
    assert.equal([g.topBottom, g.botTop, g.botH].join(","), "540,574,540", "Duo geometry: 540 + 34 px hinge + 540");
    assert.ok(g.video.bottom <= g.topBottom + 0.5 && g.video.top >= 0, "video crosses the hinge " + JSON.stringify(g.video));
    assert.ok(g.deck.top >= g.botTop - 0.5 && g.deck.bottom <= g.vh + 0.5, "deck crosses the hinge " + JSON.stringify(g.deck));
    assert.deepEqual(await clearOfHinge(page, g.topBottom, g.botTop), [], "nothing sits on the hinge");
    assert.ok(await page.locator('[data-act="guide"]').isHidden(), "no drawer button beside a deck");
    assert.ok(await page.locator("#player .chrome").isHidden(), "the picture screen carries no overlay bar");
    assert.ok((await overflow(page)) <= 0);
    await textButtonsHaveIcons(page, "clamshell");
    // The deck never auto-hides; the chrome does.
    await page.waitForFunction(() => !document.querySelector("#player").hasAttribute("data-chrome"), null, { timeout: 7000 });
    assert.ok(await page.locator('[data-ui="duo-deck"]').isVisible(), "deck hid with the chrome");
    assert.equal(await page.locator('[data-ui="deck-channel"]').count(), 16);
    assert.equal(await page.locator('[data-ui="deck-title"]').textContent(), "ESPN");
    assert.equal(await page.locator('[data-ui="deck-live"]').isVisible(), true);
    const deckRow = await page.locator('[data-ui="deck-channel"]').first().boundingBox();
    assert.ok(deckRow.height >= 56 && deckRow.height <= 70);
    await fits(page, '[data-ui="deck-channel"] .dr-logo', 5, "deck");
    // Filter on the lower screen; typing never mutes or pauses.
    const deckFilter = page.locator('[data-ui="deck-filter"]');
    await deckFilter.tap();
    await page.keyboard.type("mad ");
    assert.equal(await page.evaluate(() => document.querySelector("video").muted), false);
    assert.equal(await page.evaluate(() => document.querySelector("video").paused), false);
    await deckFilter.fill("");
    await deckFilter.fill("hbo");
    assert.equal(await page.locator('[data-ui="deck-channel"]').count(), 1);
    await page.keyboard.press("Escape");
    assert.equal(await page.locator('[data-ui="deck-channel"]').count(), 16);
    // Tapping a channel on the lower screen zaps the top screen.
    await page.locator('[data-ui="deck-channel"]').filter({ hasText: "HBO" }).tap();
    await page.waitForFunction(() => document.querySelector("#player .now-title").textContent === "HBO");
    await playing(page);
    assert.equal(await page.locator('[data-ui="deck-title"]').textContent(), "HBO");
    assert.equal(await page.locator('[data-ui="deck-channel"][aria-current]').getAttribute("data-id"), mock.lineup[2].Id);
    assert.equal(await page.locator('[data-ui="deck-channel"] [data-ui="live-badge"]').count(), 1);
    assert.ok((await page.locator('[data-deck="ch-last"]').isVisible()), "Last channel appears after a zap");
    const g2 = await hinge(page);
    assert.ok(g2.video.bottom <= g2.topBottom + 0.5 && g2.deck.top >= g2.botTop - 0.5);
    // Transport lives on the deck, too.
    await page.locator('[data-deck="mute"]').tap();
    assert.equal(await page.evaluate(() => document.querySelector("video").muted), true);
    await page.locator('[data-deck="mute"]').tap();
    await page.locator('[data-deck="toggle"]').tap();
    assert.equal(await page.evaluate(() => document.querySelector("video").paused), true);
    await page.locator('[data-deck="toggle"]').tap();
    await playing(page);
    const sizes = await page.locator('[data-ui="duo-deck"] .deck-controls button:visible').evaluateAll((b) => b.map((x) => x.offsetHeight));
    assert.ok(sizes.length >= 6 && sizes.every((h) => h >= 48), "deck targets: " + sizes);
    await page.tap('[data-deck="close"]');
    await page.waitForFunction(() => !document.body.dataset.player);
    assert.deepEqual(errors, []);
    await context.close();
  }
  // Foldables that report segments to JS: a Fold's 0 px crease, and a folded tabletop with no segments yet.
  {
    const segs = () => {
      Object.defineProperty(window.visualViewport, "segments", { configurable: true, get: () => [new DOMRect(0, 0, 700, 380), new DOMRect(0, 420, 700, 380)] });
    };
    const { page, context } = await open({ width: 700, height: 800 }, { touch: true, init: segs });
    await page.locator('[data-ui="channel"]').first().tap();
    await playing(page);
    const g = await hinge(page);
    assert.equal([g.posture, g.topBottom, g.botTop, g.botH].join(","), "clamshell,380,420,380", "exact segment boxes win");
    assert.ok(g.video.bottom <= 380.5 && g.deck.top >= 419.5);
    await page.tap('[data-deck="close"]');
    await context.close();
  }
  {
    const fold = () => {
      Object.defineProperty(navigator, "devicePosture", { configurable: true, value: { type: "folded", addEventListener() {} } });
    };
    const { page, context } = await open({ width: 700, height: 800 }, { touch: true, init: fold });
    await page.locator('[data-ui="channel"]').first().tap();
    await playing(page);
    const g = await hinge(page);
    assert.equal([g.posture, g.topBottom, g.botTop, g.botH].join(","), "clamshell,400,400,400", "folded tabletop splits 50/50");
    assert.ok(g.video.bottom <= 400.5 && g.deck.top >= 399.5);
    await page.tap('[data-deck="close"]');
    await context.close();
  }
  // Book: side by side. The picture is left of the fold, the deck right of it.
  {
    const { page, context } = await open({ width: 1114, height: 720 }, { query: "?posture=book", touch: true });
    await page.locator('[data-ui="channel"]').first().tap();
    await playing(page);
    const b = await page.evaluate(() => {
      const p = document.querySelector("#player");
      const px = (n) => parseFloat(getComputedStyle(p).getPropertyValue(n));
      const r = (s) => document.querySelector(s).getBoundingClientRect();
      return { posture: p.dataset.posture, left: px("--seg-left-w"), right: px("--seg-right-left"), video: r("#player video"), deck: r('[data-ui="duo-deck"]') };
    });
    assert.equal(b.posture, "book");
    assert.equal([b.left, b.right].join(","), "540,574");
    assert.ok(b.video.right <= b.left + 0.5, "picture crosses the fold");
    assert.ok(await page.locator("#player .chrome").isHidden(), "the picture screen carries no overlay bar");
    assert.ok(b.deck.left >= b.right - 0.5, "deck crosses the fold");
    assert.ok(await page.locator('[data-ui="deck-channel"]').first().isVisible());
    await page.tap('[data-deck="close"]');
    await context.close();
  }
  // Tent: one compact landscape screen. Edge-to-edge picture, 48 px targets clear of the bottom edge.
  {
    const { page, context, errors } = await open({ width: 720, height: 540 }, { touch: true });
    await page.locator('[data-ui="channel"]').first().tap();
    await playing(page);
    await page.mouse.move(100, 100);
    assert.equal(await page.evaluate(() => document.querySelector("#player").dataset.posture), "tent");
    assert.ok(await page.locator('[data-ui="duo-deck"]').isHidden());
    await page.waitForFunction(() => getComputedStyle(document.querySelector("#player")).transform === "none");
    const v = await page.locator("#player video").boundingBox();
    assert.ok([v.x, v.y].every((n) => Math.abs(n) < 1) && Math.abs(v.width - 720) < 1 && Math.abs(v.height - 540) < 1, "full-bleed picture " + JSON.stringify(v));
    const t = await page.locator("#player .controls button:visible").evaluateAll((bs) => bs.map((b) => ({ h: b.offsetHeight, w: b.offsetWidth, b: b.getBoundingClientRect().bottom, r: b.getBoundingClientRect().right, l: b.getBoundingClientRect().left })));
    assert.ok(t.length >= 5);
    for (const b of t) assert.ok(b.h >= 48 && b.w >= 48 && b.b <= 540 - 12 && b.l >= 0 && b.r <= 720, "tent control " + JSON.stringify(b));
    assert.ok((await page.locator("#player .live-pill").boundingBox()).height >= 48, "Jump to live is a 48 px target");
    assert.ok((await overflow(page)) <= 0);
    await textButtonsHaveIcons(page, "tent");
    // A short swipe up still zaps: the gesture layer is the same as everywhere else.
    await page.tap('[data-act="guide"]');
    await page.locator('[data-ui="drawer-channel"]').first().waitFor();
    const dr = await page.locator('[data-ui="live-drawer"]').boundingBox();
    assert.ok(dr.y >= 0 && dr.y + dr.height <= 540 + 0.5, "drawer fits the tent screen");
    await page.keyboard.press("Escape");
    await stop(page);
    assert.deepEqual(errors, []);
    await context.close();
  }
}

async function test() {
  const listener = net.createServer();
  await new Promise((resolve) => listener.listen(0, "127.0.0.1", resolve));
  const port = listener.address().port;
  await new Promise((resolve) => listener.close(resolve));
  const folder = fs.mkdtempSync(tmpdir() + "/corrosion-");
  const origin = "http://localhost:" + port;
  const api_key = randomUUID();
  const hostile = randomUUID();
  const provider = require("node:http").createServer((req, res) => {
    if (req.url === "/list")
      res.end(
        '#EXTM3U\n#EXTINF:-1 tvg-id="news",News\n' +
          base +
          '/channel\n#EXTINF:-1 tvg-id="bad",Failure\n' +
          base +
          "/failure?token=" +
          hostile +
          '\n#EXTINF:-1 tvg-id="sports",Sports Net\n' +
          base +
          '/sports\n#EXTINF:-1 tvg-id="movies",Movie Channel\n' +
          base +
          "/movies\n",
      );
    else if (req.url === "/guide")
      res.end(
        "<tv><programme channel='news' start='20200101000000 +0000' stop='20990101000000 +0000'><title>Today</title></programme></tv>",
      );
    else if (req.url.startsWith("/failure")) {
      res.writeHead(403);
      res.end(base + "/private?token=" + hostile);
    } else res.end(fs.readFileSync("tests/fixtures/live.ts"));
  });
  await new Promise((resolve) => provider.listen(0, "127.0.0.1", resolve));
  const base = "http://127.0.0.1:" + provider.address().port;
  const tuner = { playlists: [base + "/list"], guides: [base + "/guide"] };
  fs.copyFileSync("tests/fixtures/blue.webm", folder + "/Blue.webm");
  fs.writeFileSync(
    folder + "/config",
    JSON.stringify({
      tuner: process.env.VOD_ONLY ? { playlists: [] } : tuner,
      oidc: null,
      api_key,
      origin,
      listen: "127.0.0.1:" + port,
      state: folder + "/state",
      movies: [folder],
    }),
    { mode: 0o600 },
  );
  fs.writeFileSync(folder + "/Sample.mkv", "synthetic");
  const app = spawn("target/debug/corrosion", [folder + "/config"]);
  let logs = "";
  app.stderr.on("data", (b) => (logs += b));
  let browser;
  try {
    browser = await chromium.launch({
      args: ["--disable-background-networking", "--mute-audio"],
    });
    const page = await browser.newPage({
      viewport: { width: 390, height: 844 },
    });
    page.setDefaultTimeout(4000);
    await page.route("**/*", (route) =>
      route
        .request()
        .url()
        .startsWith(origin + "/")
        ? route.continue()
        : route.abort(),
    );
    const cdp = await page.context().newCDPSession(page);
    await cdp.send("WebAuthn.enable");
    await cdp.send("WebAuthn.addVirtualAuthenticator", {
      options: {
        protocol: "ctap2",
        transport: "internal",
        hasResidentKey: true,
        hasUserVerification: true,
        isUserVerified: true,
        automaticPresenceSimulation: true,
      },
    });
    // Wait for the listener and for the background library scan.
    for (let i = 0; i < 100; i++) {
      if (app.exitCode !== null) throw Error("server startup failed");
      if (
        await fetch("http://127.0.0.1:" + port + "/health")
          .then((r) => r.json())
          .then((h) => h.healthy && !h.scanning)
          .catch(() => false)
      )
        break;
      await new Promise((resolve) => setTimeout(resolve, 50));
    }
    const consoleErrors = [];
    page.on("console", (m) => m.type() === "error" && consoleErrors.push(m.text()));
    const liveRequests = [];
    page.on("request", (req) => {
      if (/^\/(LiveTv\/|hls\.js|live\.js)/.test(new URL(req.url()).pathname))
        liveRequests.push(new URL(req.url()).pathname);
    });
    await page.goto(origin);
    assert.ok(await page.locator('[data-ui="sso"]').isHidden());
    assert.equal(await page.locator("#passwordLogin, #appPassword").count(), 0);
    await page.getByText("Administrator setup").click();
    await page.fill("#bootstrap", api_key);
    await page.click("#setup");
    // Posters open the detail screen; its Play button starts the title.
    await page.locator("#grid").getByText("Blue", { exact: true }).click();
    await page.click('[data-ui="detail-play"]');
    await page.waitForFunction(
      () => document.querySelector("video").currentTime > 0,
    );
    // Advancing playback clears a spinner left from a stall that never fired "playing".
    await page.evaluate(() => (document.getElementById("player").dataset.loading = ""));
    await page.waitForFunction(() => !("loading" in document.getElementById("player").dataset));
    assert.ok(await page.locator("#player .now-logo").isHidden(), "VOD player hides .now-logo");
    // A media error after playback starts reopens the stream at the same spot instead of failing.
    const before = await page.evaluate(() => {
      const v = document.querySelector("video");
      v.addEventListener("emptied", () => (window.streamReopened = true), { once: true });
      v.dispatchEvent(new Event("error"));
      return v.currentTime;
    });
    await page.waitForFunction(() => window.streamReopened);
    await page.waitForFunction(
      (t) => document.querySelector("video").currentTime > t,
      before,
    );
    assert.ok(await page.locator('[data-ui="player-error"]').isHidden());
    // A second error within 10 s is real: the card shows.
    await page.evaluate(() => document.querySelector("video").dispatchEvent(new Event("error")));
    await page.locator('[data-ui="player-error"]').waitFor();
    await page.click("#stop");
    await page.click('[data-ui="back"]');
    await page.locator("#grid").getByText("Sample", { exact: true }).click();
    await page.click('[data-ui="detail-play"]');
    await page
      .locator('[data-ui="player-error"]')
      .getByText(/cannot direct-play/)
      .waitFor();
    await page.click("#stop");
    // The open movie sits in its set's place in You Might Also Like; selecting it stays on the page.
    const similar = /\/Items\/([^/]+)\/Similar/;
    await page.route(similar, (route) => {
      const id = similar.exec(route.request().url())[1];
      route.fulfill({ json: { Items: [{ Id: id, Name: "Blue", Type: "Movie" }], TotalRecordCount: 1 } });
    });
    await page.click('[data-ui="back"]');
    await page.locator("#grid").getByText("Blue", { exact: true }).click();
    const self = page.locator('#detail .rail [data-ui="card"]');
    await self.waitFor();
    const depth = await page.evaluate(() => history.length);
    await self.click();
    await page.waitForTimeout(300);
    assert.equal(await page.evaluate(() => history.length), depth, "selecting the open movie navigated");
    await page.unroute(similar);
    await regressions({
      browser,
      origin,
      state: await page.context().storageState(),
      vodOnly: !!process.env.VOD_ONLY,
    });
    await composeRules({ browser, origin, state: await page.context().storageState() });
    await subtitleTracks({ browser, origin, state: await page.context().storageState() });
    await outages({ browser, origin, state: await page.context().storageState() });
    await autoplay({ browser, origin, state: await page.context().storageState() });
    await crowdedPickers({ browser, origin, state: await page.context().storageState() });
    await appLink({ browser, origin, state: await page.context().storageState() });
    await phones({
      browser,
      origin,
      state: await page.context().storageState(),
      vodOnly: !!process.env.VOD_ONLY,
      shots: process.env.PHONE_SHOTS,
    });
    if (!process.env.VOD_ONLY)
      await liveHud({
        browser,
        origin,
        state: await page.context().storageState(),
        shots: process.env.HUD_SHOTS,
      });
    if (!process.env.VOD_ONLY)
      await liveGuide({ browser, origin, state: await page.context().storageState() });
    await page.click('[data-tab="Account"]');
    await page.click('[data-ui="admin-entry"]');
    await page.locator('[data-ui="admin"]').waitFor();
    assert.ok(await page.locator('[data-ui="nav"]').isHidden());
    if (process.env.VOD_ONLY) {
      await page.locator("#scan").waitFor();
      for (const selector of ['[data-tab="Live"]', "#refresh", "#check", "#status"])
        assert.ok(await page.locator(selector).isHidden());
      assert.deepEqual(liveRequests, []);
      // Admin sessions render without Live TV: report a VOD session, then reopen Admin.
      const blue = await page.request
        .get(origin + "/Items?Recursive=true&SearchTerm=Blue")
        .then((r) => r.json());
      const progress = await page.request.post(origin + "/Sessions/Playing/Progress", {
        data: { ItemId: blue.Items.find((i) => i.Name === "Blue").Id, PositionTicks: 0 },
      });
      assert.equal(progress.status(), 204);
      await page.click('[data-ui="admin-back"]');
      await page.click('[data-ui="admin-entry"]');
      await page.locator("#sessions").getByText(/Playing Blue/).waitFor();
      assert.ok(await page.locator("#status").isHidden());
      assert.deepEqual(liveRequests, []);
      return;
    }
    await page.getByText(/Guides healthy/).waitFor();
    await page.click("#scan");
    await page.getByText("Library refreshed.").waitFor();
    await Promise.all([
      page.waitForResponse(
        (r) => r.url().endsWith("/LiveTv/Refresh") && r.status() === 204,
      ),
      page.click("#refresh"),
    ]);
    // Unlimited and large limits have no meter or placeholder text.
    for (const limit of ["0", "200"]) {
      await page.selectOption('[data-ui="tuner-slots"]', limit);
      await page.locator("#status").getByText("0 / " + (limit === "0" ? "unlimited" : limit) + " tuners").waitFor();
      assert.doesNotMatch(await page.locator("#status").innerText(), /null/);
      assert.equal(await page.locator("#status .meter").count(), 0);
    }
    // The admin changes the provider's stream limit without a restart.
    await Promise.all([
      page.waitForResponse(
        (r) => r.url().endsWith("/account/tuner") && r.status() === 200,
      ),
      page.selectOption('[data-ui="tuner-slots"]', "3"),
    ]);
    await page.locator("#status").getByText("0 / 3 tuners").waitFor();
    await page.fill("#newname", "Viewer");
    await page.fill("#cap", "13");
    await page.click("#user button");
    const viewerRow = page.locator("#users .user-row").filter({ hasText: "Viewer" });
    await viewerRow.waitFor();
    await viewerRow.getByRole("button", { name: "Make manager" }).click();
    await viewerRow.getByRole("button", { name: "Remove manager" }).click();
    await viewerRow.getByRole("button", { name: "Make manager" }).waitFor();
    // Grant and revoke admin right from the Admin portal.
    await viewerRow.getByRole("button", { name: "Make admin" }).click();
    await page.getByText("Viewer is now an admin.").waitFor();
    await viewerRow.getByRole("button", { name: "Remove admin" }).click();
    await page.getByText("Removed admin access from Viewer.").waitFor();
    // Return to Account before opening the Connect a TV hub.
    await page.click('[data-ui="admin-back"]');
    // App passwords and devices live in the Connect a TV hub.
    await page.locator('[data-ui="connect-entry"]:visible').first().click();
    await page.locator('[data-ui="connect"]').waitFor();
    await page.getByRole("tab", { name: "App Password" }).click();
    await page.locator('[data-ui="owner"] [data-ui="admin-only"]').waitFor();
    await page.selectOption("#owner", { label: "Viewer" });
    await page.fill("#label", "Test screen");
    await page.click('[data-ui="app-password-create"]');
    await page.waitForFunction(() =>
      /^[a-hjkmnp-z2-9]{3}(-[a-hjkmnp-z2-9]{3}){2}$/.test(
        document.querySelector("#generated")?.textContent ?? "",
      ),
    );
    await page.locator('[data-ui="devices-open"]').click();
    await page
      .locator("#devices .row")
      .filter({ hasText: "Test screen" })
      .getByText("Revoke")
      .click();
    await page
      .locator("#devices")
      .getByText(/Test screen/)
      .waitFor({ state: "detached" });
    // On a phone the hub's top bar replaces the nav: Back returns to Account.
    assert.ok(await page.locator('[data-ui="nav"]').isHidden());
    await page.click('[data-ui="connect-back"]');
    await page.click('[data-tab="Live"]');
    // Refreshing channels lives in the Admin portal (#refresh below), not on the guide.
    assert.equal(await page.locator('[data-ui="refresh-channels"]').count(), 0);
    await Promise.all([
      page.waitForResponse(
        (r) => r.url().includes("/PlaybackInfo") && r.status() === 200,
      ),
      page.locator('[data-ui="channel"]').filter({ hasText: "Today" }).click(),
    ]);
    await page.waitForFunction(
      () => {
        const v = document.querySelector("video");
        return !v.paused && v.readyState >= 2;
      },
      null,
      { timeout: 12000 },
    );
    const start = await page.locator("video").evaluate((v) => v.currentTime);
    await page.waitForFunction(
      (t) => document.querySelector("video").currentTime > t + 0.25,
      start,
    );
    // The player is a full-screen overlay, so read the lease from the API while it plays.
    const status = await page.request
      .get(origin + "/LiveTv/Status")
      .then((r) => r.json());
    assert.equal(status.Viewers.length, 1);
    const sessions = await page.request
      .get(origin + "/Sessions")
      .then((r) => r.text());
    assert.ok(sessions.includes("News"));
    await page.click("#stop");
    // hls.js must not add its data:,WEBVTT placeholder track, which `media-src` blocks.
    assert.deepEqual(
      consoleErrors.filter((e) => /Content Security Policy|WEBVTT|media-src/i.test(e)),
      [],
    );
    await page.click('[data-tab="Account"]');
    await page.click('[data-ui="admin-entry"]');
    await page.getByText(/0 viewers/).waitFor();
    await page.click('[data-ui="admin-back"]');
    const channels = await page.request
      .get(origin + "/LiveTv/Channels")
      .then((r) => r.json());
    const failed = channels.Items.find((c) => c.Name === "Failure");
    const denied = await page.request.post(
      origin + "/Items/" + failed.Id + "/PlaybackInfo",
    );
    assert.equal(denied.status(), 502);
    assert.ok(!(await denied.text()).includes(hostile));
    await page.request.post(
      origin + "/Items/" + hostile + "/PlaybackInfo?api_key=" + hostile,
      {
        headers: {
          Authorization:
            'MediaBrowser Client="' +
            base +
            '", Device="' +
            hostile +
            '", Token="' +
            hostile +
            '"',
        },
        data: { Password: hostile },
      },
    );
    await page.click("#register");
    await page.getByText("Passkey saved.").waitFor();
    const qc = await page.request
      .post(origin + "/QuickConnect/Initiate", {
        headers: {
          Authorization:
            'MediaBrowser Client="Neptune", Device="Living Room TV", Version="3.1"',
        },
      })
      .then((r) => r.json());
    // Quick Connect lives on Account and in the hub; the sixth digit previews the TV before anything is approved.
    await page.fill("#code", qc.Code);
    const preview = page.locator('[data-ui="qc-device"]');
    await preview.getByText("Living Room TV").waitFor();
    await preview.getByText("Neptune · 3.1").waitFor();
    const exchange = () =>
      page.request.post(origin + "/Users/AuthenticateWithQuickConnect", {
        data: { Secret: qc.Secret },
      });
    assert.equal((await exchange()).status(), 401);
    await page.fill("#code", qc.Code.slice(1));
    assert.ok(await preview.isHidden());
    await page.fill("#code", qc.Code);
    await preview.waitFor();
    // A small household keeps one-tap chips under an explicit Admin label.
    await page.locator('[data-ui="qc-profile"] [data-ui="admin-only"]').getByText("Admin").waitFor();
    assert.equal(await page.locator('[data-ui="qc-profile-option"]').count(), 2);
    assert.equal(await page.locator('[data-ui="qc-profile"] [data-ui="user-search"]').count(), 0);
    await page
      .locator('[data-ui="qc-profile-option"]')
      .filter({ hasText: "Viewer" })
      .click();
    await page.locator('[data-ui="qc-confirm"]').click();
    await page.getByText("TV approved.").waitFor();
    await page.locator('[data-ui="qc-done"]').getByText("put your phone away").waitFor();
    assert.equal((await (await exchange()).json()).User.Name, "Viewer");
    await page.click("#logout");
    // Signed out, an app's link survives passkey sign-in and lands on the preview, still unapproved.
    const fromApp = await page.request
      .post(origin + "/QuickConnect/Initiate", {
        headers: { Authorization: 'MediaBrowser Client="Corrosion", Device="Test iPhone", Version="1.0"' },
      })
      .then((r) => r.json());
    const approvals = [];
    page.on("request", (r) => r.url().endsWith("/QuickConnect/Authorize") && approvals.push(r.url()));
    await page.goto("about:blank");
    await page.goto(origin + "/#/connect?code=" + fromApp.Code + "&return=corrosion");
    await page.locator('[data-ui="sign-in"]').waitFor();
    await page.fill("#name", "admin");
    await page.click("#signin");
    await page.locator('[data-ui="qc-device"]').getByText("Test iPhone").waitFor();
    assert.equal(await page.locator('[data-ui="qc-digit"]').evaluateAll((c) => c.map((x) => x.value).join("")), fromApp.Code);
    await page.waitForTimeout(300);
    assert.deepEqual(approvals, []);
    assert.equal(
      (await page.request.post(origin + "/Users/AuthenticateWithQuickConnect", { data: { Secret: fromApp.Secret } })).status(),
      401,
    );
    await page.goto(origin);
    await page.locator("#grid button").first().waitFor();
    assert.ok(
      await page.evaluate(
        () => document.documentElement.scrollWidth <= innerWidth,
      ),
    );
    const account = await page.request
      .get(origin + "/account")
      .then((r) => r.json());
    const viewer = account.Users.find((u) => u.Name === "Viewer").Id;
    const invite = await page.request
      .post(origin + "/account/invites", {
        data: { user_id: viewer },
      })
      .then((r) => r.json());
    const requests = [];
    let leaked = false;
    page.on("request", (req) => {
      if (req.url().includes(invite.token)) leaked = true;
      if (req.url().startsWith(origin + "/auth/invite/"))
        requests.push([
          req.method(),
          req.url().slice(origin.length),
          req.postDataJSON()?.token === invite.token,
        ]);
    });
    page.on("console", (msg) => {
      if (
        msg.text().includes(invite.token) ||
        msg.location().url.includes(invite.token)
      )
        leaked = true;
    });
    await page.goto("about:blank");
    await page.goto(origin + invite.url);
    const redeem = page.locator('[data-ui="invite-redeem"]');
    await redeem.getByText(/Viewer/).waitFor();
    assert.ok(page.url() === origin + "/");
    // Exercise the browser's network error reporting while the link is still valid.
    await page.route(
      origin + "/auth/invite/start",
      (route) => route.fulfill({ status: 503 }),
      { times: 1 },
    );
    await redeem.getByRole("button", { name: "Continue with passkey" }).click();
    await page.getByText("Request failed (503).").waitFor();
    assert.ok(!leaked);
    await redeem.getByRole("button", { name: "Continue with passkey" }).click();
    await page.locator("#home").first().waitFor();
    const me = await page.request
      .get(origin + "/Users/Me")
      .then((r) => r.json());
    assert.equal(me.Name, "Viewer");
    assert.ok(!leaked && !logs.includes(invite.token));
    assert.deepEqual(
      requests,
      ["inspect", "start", "start", "finish"].map((action) => [
        "POST",
        "/auth/invite/" + action,
        true,
      ]),
    );
    await page.click('[data-tab="Account"]');
    await page.locator("#pair").waitFor();
    // A non-admin previews a TV but never sees the profile picker.
    const own = await page.request.post(origin + "/QuickConnect/Initiate").then((r) => r.json());
    await page.fill("#code", own.Code);
    await page.locator('[data-ui="qc-device"]').waitFor();
    assert.ok(await page.locator('[data-ui="qc-profile"]').isHidden());
    assert.equal(await page.locator('[data-ui="admin-only"]:visible').count(), 0);
    assert.ok(
      !logs.includes(base) &&
        !logs.includes(hostile) &&
        logs
          .trim()
          .split("\n")
          .map(JSON.parse)
          .some((e) => e.status === 502) &&
        !logs.includes(api_key) &&
        !logs.includes(qc.Secret),
    );
    assert.ok(
      logs
        .trim()
        .split("\n")
        .map(JSON.parse)
        .some((e) => e.route === "/Items" && e.bytes > 0),
    );
  } finally {
    await browser?.close();
    app.kill();
    provider.close();
    fs.rmSync(folder, { recursive: true, force: true });
  }
}
// Required by a screenshot script: share the mock, do not run the flow.
if (require.main !== module) module.exports = { guideMock, routeGuide };
else
test()
  .then(() => console.log("Browser flow passed"))
  .catch((e) => {
    if (process.env.DEBUG_FLOW) console.error(e);
    console.error(
      e.name,
      "Browser flow failed",
      e.stack.match(/browser.cjs:\d+/)?.[0],
    );
    process.exitCode = 1;
  });
