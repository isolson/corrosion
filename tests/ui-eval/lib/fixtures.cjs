// Synthetic media library, artwork, Live TV provider and OIDC identity provider.
// Everything is local: no network, no real media tools. Artwork is rendered by
// Chromium from HTML so posters and backdrops look like real editorial art.
const fs = require("node:fs");
const path = require("node:path");
const http = require("node:http");
const crypto = require("node:crypto");

const ROOT = path.resolve(__dirname, "../../..");
const FIX = path.join(ROOT, "tests/fixtures");

const MOVIES = [
  ["Harbor Lights", 2023, "PG-13", 118, ["Drama", "Romance"], 212, "A lighthouse keeper's daughter returns to the coast she swore she had left behind, only to find the tide has kept her secrets."],
  ["The Copper Signal", 2021, "R", 131, ["Thriller", "Sci-Fi"], 18, "A radio astronomer intercepts a repeating signal that counts down to something nobody can name."],
  ["Verdigris", 2024, "PG", 96, ["Adventure", "Family"], 158, "Two kids discover a sunken bell that rings only when the fog rolls in."],
  ["Night Shift at Orion", 2022, "TV-MA", 104, ["Comedy"], 268, "The overnight crew of a failing diner keeps the lights on through one impossible shift."],
  ["Glass Meridian", 2020, "PG-13", 142, ["Drama"], 196, "An architect races to finish the tower that will outlive her, while her family quietly falls apart."],
  ["Salt and Static", 2019, "R", 109, ["Horror"], 348, "A coastal radio station starts broadcasting voices of people who have not died yet."],
  ["Paper Tigers", 2018, "PG", 88, ["Animation", "Family"], 38, "A paper menagerie comes alive in a flooded print shop."],
  ["Southbound Zero", 2025, "PG-13", 123, ["Action", "Thriller"], 6, "A courier with nothing left to lose drives the last highway south before the storm closes it."],
];
// Index 1 ("The Copper Signal") is an unplayable file whose .nfo declares HEVC video + DTS audio.
// Chromium cannot decode it, and a browser DeviceProfile must reject it with NoCompatibleStream.
const HEVC = 1;
const SHOWS = [
  ["Tideline", 2024, "TV-14", ["Drama", "Mystery"], 190, "A small-town coroner inherits a case file that names her as the next victim.", [
    ["Low Water", "The body in the salt marsh has a face everyone recognizes."],
    ["Spring Tide", "The coroner's report is leaked, and the town turns."],
    ["Undertow", "An old boat, a new witness, and a lie that floats."],
    ["Slack", "Everything stops moving for exactly one night."],
  ]],
  ["Foundry", 2022, "TV-MA", ["Thriller"], 24, "Inside the last working steel mill in the valley, a union vote becomes a war.", [
    ["Heat", "The vote is called. The furnace is lit."],
    ["Quench", "A night shift goes wrong, and the company knows why."],
    ["Temper", "The organizer is offered everything she wanted."],
  ]],
];
const CHANNELS = [
  ["local-news", 2, "Local News", "Evening Report", "Late Edition"],
  ["cinema-one", 5, "Cinema One", "Harbor Lights", "The Copper Signal"],
  ["kids-tv", 7, "Kids TV", "Paper Tigers", "Verdigris"],
  ["arena", 11, "Arena Sports", "Valley Derby: Live", "Post-Match"],
  ["docs", 14, "Documentary", "The Last Foundry", "Tideline: Behind the Marsh"],
  ["music", 21, "Music", "Night Sessions", "Dawn Chorus"],
];

function esc(s) {
  return String(s).replace(/[&<>]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;" })[c]);
}
function slug(s) {
  return s.replace(/[^A-Za-z0-9]+/g, " ").trim();
}

// Editorial-looking artwork: layered gradients, glows and a horizon. Hue per title.
// Posters carry the title like a real one-sheet. Backdrops and thumbs are text-free so that no
// baked-in title can bleed through the hero scrim and read as a ghost caption in screenshots.
// Bump ART_VERSION whenever this renderer changes so cached art is re-rendered.
const ART_VERSION = "v2";
function artHtml(kind, title, hue, subtitle = "") {
  const [w, h] = kind === "poster" ? [600, 900] : [1920, 1080];
  const landscape = kind !== "poster";
  const size = 72;
  const text = landscape
    ? ""
    : `<div class="t">${esc(title)}</div><div class="s">${esc(subtitle)}</div>`;
  return `<!doctype html><html><head><meta charset="utf-8"><style>
  html,body{margin:0;width:${w}px;height:${h}px;overflow:hidden;background:#050607;font-family:-apple-system,"Helvetica Neue",Helvetica,Arial,sans-serif;color:#fff}
  .bg{position:absolute;inset:0;background:
    radial-gradient(ellipse at ${landscape ? "72% 36%" : "50% 28%"}, hsl(${hue} 72% 60% / .96), transparent 56%),
    radial-gradient(ellipse at ${landscape ? "24% 60%" : "70% 85%"}, hsl(${(hue + 150) % 360} 70% ${landscape ? 66 : 40}% / .9), transparent ${landscape ? 52 : 50}%),
    linear-gradient(160deg, hsl(${hue} 40% 16%), hsl(${(hue + 40) % 360} 35% 7%) 70%, #050607)}
  .grain{position:absolute;inset:0;background:repeating-linear-gradient(135deg,#fff1 0 2px,transparent 2px 9px);mix-blend-mode:overlay;opacity:.35}
  .orb{position:absolute;border-radius:50%;filter:blur(${landscape ? 60 : 30}px);background:hsl(${(hue + 300) % 360} 80% 62% / .55)}
  .horizon{position:absolute;left:0;right:0;top:${landscape ? 58 : 70}%;height:2px;background:linear-gradient(90deg,transparent,hsl(${hue} 80% 85% / .7) 35%,hsl(${(hue + 60) % 360} 80% 80% / .5) 70%,transparent);filter:blur(1px)}
  .ridge{position:absolute;left:-10%;right:-10%;bottom:-18%;height:46%;border-radius:50% 50% 0 0/80% 80% 0 0;background:linear-gradient(180deg,hsl(${(hue + 200) % 360} 30% 10%),#050607);opacity:.9}
  .t{position:absolute;left:6%;bottom:9%;font-size:${size}px;font-weight:800;letter-spacing:-.04em;line-height:.95;max-width:88%;text-shadow:0 8px 40px #000c}
  .s{position:absolute;left:6%;bottom:5%;font-size:${size * 0.32}px;font-weight:600;opacity:.8;letter-spacing:.08em;text-transform:uppercase}
  </style></head><body><div class="bg"></div><div class="grain"></div>
  <div class="orb" style="width:${w * 0.5}px;height:${w * 0.5}px;left:${landscape ? 55 : 20}%;top:${landscape ? 2 : 30}%"></div>
  ${landscape ? '<div class="horizon"></div><div class="ridge"></div>' : ""}
  ${text}</body></html>`;
}

async function renderArt(browser, jobs) {
  const page = await browser.newPage();
  for (const { file, kind, title, hue, subtitle } of jobs) {
    if (fs.existsSync(file)) continue;
    const [w, h] = kind === "poster" ? [600, 900] : [1920, 1080];
    await page.setViewportSize({ width: w, height: h });
    await page.setContent(artHtml(kind, title, hue, subtitle));
    await page.screenshot({ path: file, type: "jpeg", quality: 82 });
  }
  await page.close();
}

async function library(browser, folder, artCache) {
  artCache = path.join(artCache, ART_VERSION);
  fs.mkdirSync(artCache, { recursive: true });
  const movies = path.join(folder, "Movies");
  const shows = path.join(folder, "Shows");
  const jobs = [];
  const art = (name, kind, title, hue, subtitle) => {
    const cached = path.join(artCache, name + ".jpg");
    jobs.push({ file: cached, kind, title, hue, subtitle });
    return cached;
  };
  const link = (from, to) => fs.copyFileSync(from, to);
  const names = { movies: [], hevc: "" };
  MOVIES.forEach(([title, year, mpaa, runtime, genres, hue, plot], i) => {
    const dir = path.join(movies, `${slug(title)} (${year})`);
    fs.mkdirSync(dir, { recursive: true });
    const stem = path.join(dir, slug(title));
    const hevc = i === HEVC;
    if (hevc) fs.writeFileSync(stem + ".mkv", Buffer.alloc(65536, 0x4d));
    else fs.copyFileSync(path.join(FIX, "blue.webm"), stem + ".webm");
    fs.writeFileSync(
      stem + ".nfo",
      `<movie><title>${esc(title)}</title><year>${year}</year><mpaa>${mpaa}</mpaa><runtime>${runtime}</runtime>` +
        genres.map((g) => `<genre>${g}</genre>`).join("") +
        `<plot>${esc(plot)}</plot>` +
        (hevc ? "<fileinfo><streamdetails><video><codec>hevc</codec><width>3840</width><height>2160</height></video><audio><codec>dts</codec><channels>6</channels></audio></streamdetails></fileinfo>" : "") +
        `</movie>`,
    );
    if (i === 0) fs.writeFileSync(stem + ".en.srt", "1\n00:00:00,100 --> 00:00:00,900\nHarbor Lights\n");
    art(`m${i}-poster`, "poster", title, hue, String(year));
    art(`m${i}-fanart`, "fanart", title, hue, `${year} · ${genres.join(" / ")}`);
    names.movies.push(title);
    if (hevc) names.hevc = title;
  });
  SHOWS.forEach(([title, year, mpaa, genres, hue, plot, episodes], s) => {
    const dir = path.join(shows, slug(title));
    const season = path.join(dir, "Season 1");
    fs.mkdirSync(season, { recursive: true });
    fs.writeFileSync(
      path.join(dir, "tvshow.nfo"),
      `<tvshow><title>${esc(title)}</title><year>${year}</year><mpaa>${mpaa}</mpaa>` +
        genres.map((g) => `<genre>${g}</genre>`).join("") +
        `<plot>${esc(plot)}</plot></tvshow>`,
    );
    art(`s${s}-poster`, "poster", title, hue, `Season 1`);
    art(`s${s}-fanart`, "fanart", title, hue, `${year} · ${genres.join(" / ")}`);
    episodes.forEach(([name, plot], e) => {
      const stem = path.join(season, `${slug(title)} S01E${String(e + 1).padStart(2, "0")}`);
      fs.copyFileSync(path.join(FIX, "blue.webm"), stem + ".webm");
      fs.writeFileSync(
        stem + ".nfo",
        `<episodedetails><title>${esc(name)}</title><season>1</season><episode>${e + 1}</episode><mpaa>${mpaa}</mpaa><plot>${esc(plot)}</plot></episodedetails>`,
      );
      art(`s${s}e${e}-thumb`, "fanart", name, (hue + e * 23) % 360, `${title} · S1 E${e + 1}`);
    });
  });
  // Render missing artwork once (cached across runs), then copy into the library.
  await renderArt(browser, jobs);
  MOVIES.forEach(([title, year], i) => {
    const dir = path.join(movies, `${slug(title)} (${year})`);
    link(path.join(artCache, `m${i}-poster.jpg`), path.join(dir, "poster.jpg"));
    link(path.join(artCache, `m${i}-fanart.jpg`), path.join(dir, "fanart.jpg"));
  });
  SHOWS.forEach(([title, , , , , , episodes], s) => {
    const dir = path.join(shows, slug(title));
    link(path.join(artCache, `s${s}-poster.jpg`), path.join(dir, "poster.jpg"));
    link(path.join(artCache, `s${s}-fanart.jpg`), path.join(dir, "fanart.jpg"));
    link(path.join(artCache, `s${s}-poster.jpg`), path.join(dir, "Season 1/poster.jpg"));
    episodes.forEach((_, e) => {
      const stem = path.join(dir, "Season 1", `${slug(title)} S01E${String(e + 1).padStart(2, "0")}`);
      link(path.join(artCache, `s${s}e${e}-thumb.jpg`), stem + "-thumb.jpg");
    });
  });
  return { movies, shows, names, shows_names: SHOWS.map((s) => s[0]) };
}

function xmltvTime(d) {
  const p = (n) => String(n).padStart(2, "0");
  return `${d.getUTCFullYear()}${p(d.getUTCMonth() + 1)}${p(d.getUTCDate())}${p(d.getUTCHours())}${p(d.getUTCMinutes())}00 +0000`;
}

// Mock IPTV provider: M3U playlist, XMLTV guide and a looping MPEG-TS stream.
async function provider() {
  const ts = fs.readFileSync(path.join(FIX, "live.ts"));
  let base = "";
  const server = http.createServer((req, res) => {
    if (req.url === "/list") {
      res.end(
        "#EXTM3U\n" +
          CHANNELS.map(([id, no, name]) => `#EXTINF:-1 tvg-id="${id}" tvg-chno="${no}",${name}\n${base}/stream/${id}\n`).join(""),
      );
    } else if (req.url === "/guide") {
      const now = Date.now();
      const slot = (ms) => new Date(now + ms);
      res.end(
        "<tv>" +
          CHANNELS.map(
            ([id, , , current, next]) =>
              `<channel id="${id}"></channel>` +
              `<programme channel="${id}" start="${xmltvTime(slot(-25 * 6e4))}" stop="${xmltvTime(slot(35 * 6e4))}"><title>${esc(current)}</title></programme>` +
              `<programme channel="${id}" start="${xmltvTime(slot(35 * 6e4))}" stop="${xmltvTime(slot(95 * 6e4))}"><title>${esc(next)}</title></programme>`,
          ).join("") +
          "</tv>",
      );
    } else if (req.url.startsWith("/stream/")) {
      res.setHeader("content-type", "video/mp2t");
      res.end(ts);
    } else {
      res.writeHead(404);
      res.end();
    }
  });
  await new Promise((r) => server.listen(0, "127.0.0.1", r));
  base = "http://127.0.0.1:" + server.address().port;
  return { base, playlists: [base + "/list"], guides: [base + "/guide"], close: () => server.close() };
}

// Mock OpenID Connect provider: discovery, JWKS, authorize (auto-consent) and PKCE token exchange.
async function identityProvider() {
  const { privateKey, publicKey } = crypto.generateKeyPairSync("rsa", { modulusLength: 2048 });
  const jwk = { ...publicKey.export({ format: "jwk" }), kid: "ui-eval", alg: "RS256", use: "sig" };
  const b64 = (v) => Buffer.from(v).toString("base64url");
  const codes = new Map();
  let issuer = "";
  const server = http.createServer((req, res) => {
    const url = new URL(req.url, issuer);
    const json = (v) => {
      res.setHeader("content-type", "application/json");
      res.end(JSON.stringify(v));
    };
    if (url.pathname === "/.well-known/openid-configuration")
      return json({
        issuer,
        authorization_endpoint: issuer + "/authorize",
        token_endpoint: issuer + "/token",
        jwks_uri: issuer + "/keys",
        response_types_supported: ["code"],
        subject_types_supported: ["public"],
        id_token_signing_alg_values_supported: ["RS256"],
        code_challenge_methods_supported: ["S256"],
      });
    if (url.pathname === "/keys") return json({ keys: [jwk] });
    if (url.pathname === "/authorize") {
      const code = crypto.randomUUID();
      codes.set(code, { nonce: url.searchParams.get("nonce"), challenge: url.searchParams.get("code_challenge") });
      res.writeHead(302, { location: url.searchParams.get("redirect_uri") + "?code=" + code + "&state=" + url.searchParams.get("state") });
      return res.end();
    }
    if (url.pathname === "/token") {
      let body = "";
      req.on("data", (c) => (body += c));
      req.on("end", () => {
        const q = new URLSearchParams(body);
        const grant = codes.get(q.get("code"));
        codes.delete(q.get("code"));
        const digest = crypto.createHash("sha256").update(q.get("code_verifier") || "").digest("base64url");
        if (!grant || digest !== grant.challenge) {
          res.writeHead(400);
          return res.end();
        }
        const now = Math.floor(Date.now() / 1000);
        const header = b64(JSON.stringify({ alg: "RS256", kid: "ui-eval" }));
        const claims = b64(JSON.stringify({ iss: issuer, aud: "corrosion-web", sub: "member", nonce: grant.nonce, iat: now, exp: now + 300 }));
        const sig = crypto.sign("sha256", Buffer.from(header + "." + claims), privateKey).toString("base64url");
        json({ token_type: "Bearer", access_token: crypto.randomUUID(), id_token: `${header}.${claims}.${sig}` });
      });
      return;
    }
    res.writeHead(404);
    res.end();
  });
  await new Promise((r) => server.listen(0, "127.0.0.1", r));
  issuer = "http://127.0.0.1:" + server.address().port;
  return { issuer, client_id: "corrosion-web", close: () => server.close() };
}

module.exports = { library, provider, identityProvider, MOVIES, SHOWS, CHANNELS, HEVC, ART_VERSION };
