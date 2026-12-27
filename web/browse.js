import { $, api, message, on, session } from "./api.js";
import {
  art,
  blurFor,
  h,
  heroWidth,
  icon,
  imageUrl,
  metaLine,
  motionOK,
  paintBlur,
  percent,
  posterWidth,
  wideWidth,
} from "./ui.js";
import { play, playSeries } from "./player.js";
import { dayKey, genreShelves, pickFeatured, titles } from "./compose.js";

const open = (item, el) =>
  document.dispatchEvent(
    new CustomEvent("open-item", { detail: { id: item.Id, el } }),
  );
const playItem = (item) =>
  item.Type === "Series" ? playSeries(item) : play(item);

// ---- cards ----
function sub(item, wide) {
  if (!wide) return item.ProductionYear || "";
  const left = Math.max(
    1,
    Math.round(
      ((item.RunTimeTicks || 0) - (item.UserData?.PlaybackPositionTicks || 0)) /
        6e8,
    ),
  );
  const context =
    item.Type === "Episode"
      ? [
          item.SeriesName,
          "S" + (item.ParentIndexNumber || 1) + " E" + (item.IndexNumber || 1),
        ].join(" · ")
      : "";
  return percent(item)
    ? (context ? context + " · " : "Resume · ") + left + " min left"
    : context || "Up next";
}
export function card(item, { wide = false, onclick } = {}) {
  const a = art(
    item,
    wide ? ["Backdrop", "Thumb", "Primary"] : ["Primary"],
    wide ? wideWidth() : posterWidth(),
    "art",
    wide,
  );
  const p = wide && percent(item);
  if (p) {
    const fillBar = h("i", { data: { ui: "card-progress-fill" } });
    fillBar.style.width = p.toFixed(1) + "%";
    a.append(
      h("span", { class: "progress", data: { ui: "card-progress" } }, fillBar),
    );
  }
  const el = h(
    "button",
    {
      class: "card fx" + (wide ? " wide" : ""),
      data: { ui: "card", id: item.Id },
    },
    a,
    h(
      "span",
      { class: "caption", data: { ui: "card-caption" } },
      h("strong", { text: item.Name }),
      h("small", { text: sub(item, wide) }),
    ),
  );
  on(el, () => (onclick ? onclick(item, el) : open(item, el)));
  return el;
}

// ---- hero ----
let featured = [],
  index = 0,
  timer,
  hovering = false,
  shown = 0;
const hero = () => $("hero");
const layers = () => [...hero().querySelectorAll(".hero-art img")];
function fill(item) {
  const logo = item.ImageTags?.Logo;
  const title = $("feature");
  title.replaceChildren(
    logo
      ? h("img", { src: imageUrl(item.Id, "Logo", 640, logo), alt: item.Name })
      : item.Name,
  );
  title.classList.toggle("logo", !!logo);
  hero().querySelector("[data-ui=hero-meta]").textContent = metaLine(
    item,
    item.Type === "Series" ? ["Series"] : [],
  );
  $("overview").textContent = item.Overview || "";
  const label = item.UserData?.PlaybackPositionTicks ? "Resume" : "Play";
  $("watch").replaceChildren(icon("play"), label);
  hero()
    .querySelectorAll(".dot")
    .forEach((d, i) => d.setAttribute("aria-selected", i === index));
}
export async function showcase(n, animate = true) {
  if (!featured.length) return;
  index = (n + featured.length) % featured.length;
  const item = featured[index],
    id = ++shown;
  const [a, b] = layers();
  const [front, back] = a.hasAttribute("data-on") ? [a, b] : [b, a];
  const tag = item.ImageTags.Backdrop;
  const url = imageUrl(item.Id, "Backdrop", heroWidth(), tag);
  const next = featured[(index + 1) % featured.length];
  // The slide about to show is the one that matters: it loads eagerly at high priority, the
  // hidden layer drops back to normal.
  back.loading = "eager";
  back.fetchPriority = "high";
  front.fetchPriority = "auto";
  paintBlur(hero().querySelector(".hero-art"), blurFor(item, "Backdrop", tag), true);
  back.src = url;
  await back.decode().catch(() => {});
  if (id !== shown) return;
  // Warm the next slide only once this one is on screen, so it never competes with visible artwork.
  if (next)
    setTimeout(() => {
      if (id === shown)
        new Image().src = imageUrl(
          next.Id,
          "Backdrop",
          heroWidth(),
          next.ImageTags.Backdrop,
        );
    }, 2500);
  const lockup = hero().querySelector(".hero-lockup");
  const fx = animate && motionOK() && front.src;
  if (fx)
    await lockup
      .animate([{ opacity: 1 }, { opacity: 0 }], {
        duration: 160,
        easing: "ease-in",
        fill: "forwards",
      })
      .finished.catch(() => {});
  if (id !== shown) return;
  front.removeAttribute("data-on");
  back.dataset.on = "";
  fill(item);
  lockup.getAnimations().forEach((x) => x.cancel());
  if (fx)
    lockup.animate(
      [
        { opacity: 0, transform: "translateY(12px)" },
        { opacity: 1, transform: "none" },
      ],
      { duration: 220, easing: "cubic-bezier(.2,.8,.2,1)" },
    );
}
function auto() {
  clearInterval(timer);
  if (featured.length > 1 && motionOK())
    timer = setInterval(() => {
      if (
        !hovering &&
        !document.hidden &&
        !document.body.dataset.player &&
        !hero().hidden &&
        hero().offsetParent
      )
        showcase(index + 1);
    }, 8000);
}
const heroItem = () => featured[index];
on($("watch"), () => playItem(heroItem()));
on(hero().querySelector("[data-ui=hero-secondary]"), () =>
  open(heroItem(), $("watch")),
);
on($("prev"), () => showcase(index - 1));
on($("next"), () => showcase(index + 1));
let heroSwipe;
hero().addEventListener("pointerdown", (e) => {
  heroSwipe = null;
  if (featured.length < 2 || e.pointerType !== "touch" || !e.isPrimary) return;
  if (e.clientX < 32 || e.clientX > innerWidth - 32) return;
  heroSwipe = { id: e.pointerId, x: e.clientX, y: e.clientY };
});
hero().addEventListener("pointercancel", () => (heroSwipe = null));
hero().addEventListener("pointerup", (e) => {
  const start = heroSwipe;
  heroSwipe = null;
  if (start?.id !== e.pointerId) return;
  const dx = e.clientX - start.x, dy = e.clientY - start.y;
  if (Math.abs(dx) < 56 || Math.abs(dx) <= Math.abs(dy) * 1.4) return;
  showcase(index + (dx < 0 ? 1 : -1));
  auto();
});
hero().addEventListener("pointerenter", () => (hovering = true));
hero().addEventListener("pointerleave", () => (hovering = false));
hero().addEventListener("focusin", () => (hovering = true));
hero().addEventListener("focusout", () => (hovering = false));

// ---- data ----
const paged = (r) => r.Items || r || [];
export const PAGE = 60;
// `/Items` is the authenticated user's listing (same as `/Users/{id}/Items`); the route label in the server log stays `/Items`.
const libraryUrl = () => "/Items?Recursive=true&EnableChapters=false";

// Library listing state per tab: the sort, the jump letter and what has been shown so far.
const views = new Map();
const first = (name) => (name || "").trim().normalize("NFD").charAt(0).toUpperCase();
// `#` is everything that sorts before "A" (digits, punctuation); a letter is its own initial.
export const matches = (name, letter) =>
  !letter || (letter === "#" ? (name || "").trim().toUpperCase() < "A" : first(name) === letter);
const fullLists = new Map();
// Page `start` of a tab's listing. The server filters and sorts when it can (`NameStartsWith`,
// `NameLessThan`, `SortBy`); a server that ignores the name filter returns the whole library, which
// is detected from the count and answered from one cached, client-filtered copy instead.
async function listing(type, v, start, signal) {
  const q = [
    "IncludeItemTypes=" + type,
    v.sort === "az" || v.letter ? "SortBy=SortName" : "SortBy=DateCreated&SortOrder=Descending",
    "Limit=" + PAGE,
    "StartIndex=" + start,
  ];
  if (v.letter === "#") q.push("NameLessThan=A");
  else if (v.letter) q.push("NameStartsWith=" + encodeURIComponent(v.letter));
  const r = await api(libraryUrl() + "&" + q.join("&"), "GET", undefined, {}, signal);
  const items = paged(r).filter((i) => !i.IsFolder || i.Type === "Series");
  const total = r.TotalRecordCount ?? items.length;
  const ignored = v.letter && total >= v.total;
  if (!ignored) return { items: items.filter((i) => matches(i.Name, v.letter)), total };
  if (v.total <= PAGE) {
    const some = items.filter((i) => matches(i.Name, v.letter));
    return { items: some, total: some.length };
  }
  if (!fullLists.has(type))
    fullLists.set(
      type,
      api(libraryUrl() + "&SortBy=SortName&IncludeItemTypes=" + type).then((x) =>
        paged(x).filter((i) => !i.IsFolder || i.Type === "Series"),
      ),
    );
  const all = (await fullLists.get(type)).filter((i) => matches(i.Name, v.letter));
  return { items: all.slice(start, start + PAGE), total: all.length };
}
// A random sample of the tab's library feeds the genre shelves. It is fetched once per local day and seeded
// with the day, so every client gets the same 300 titles all day; servers without `Seed` ignore it. A failed
// fetch keeps the last sample.
const HOME_TTL = 60_000;
const samples = new Map();
const homeCache = new Map();
const shelvesCache = new Map();
let heroPool = null;
let latestCache = null;
let renderedData = null;
let renderedHeroKey = null;
let renderedUpNextKey = null;

const soft = (p) =>
  p.catch((e) => {
    if (e?.name === "AbortError" || e?.status === 401) throw e;
    return null;
  });

document.addEventListener("home-stale", (e) => {
  if (e.detail?.library) {
    homeCache.clear();
    shelvesCache.clear();
    samples.clear();
    shownFirst.clear();
    fullLists.clear();
    heroPool = null;
    latestCache = null;
    return;
  }
  for (const entry of homeCache.values()) entry.dirty = true;
  latestCache = null;
});

async function sample(type, day, signal) {
  const kept = samples.get(type);
  if (kept?.day === day) return kept.items;
  const r = await soft(
    api(libraryUrl() + "&IncludeItemTypes=" + type + "&SortBy=Random&Seed=" + day + "&Limit=300", "GET", undefined, {}, signal),
  );
  if (!r) return kept?.items || [];
  const items = titles(paged(r));
  samples.set(type, { day, items });
  return items;
}
async function fetchHeroPool(day, signal) {
  if (heroPool?.day === day) return heroPool.items;
  const r = await soft(
    api(libraryUrl() + "&SortBy=Random&Seed=" + day + "&IncludeItemTypes=Movie,Series&Limit=100", "GET", undefined, {}, signal),
  );
  if (!r) return heroPool?.items || [];
  const items = paged(r);
  heroPool = { day, items };
  return items;
}
async function fetchLatest(day, signal) {
  if (latestCache && latestCache.day === day && Date.now() - latestCache.at < HOME_TTL)
    return latestCache.items;
  const r = await soft(
    api("/Items/Latest?Limit=20&IncludeItemTypes=Movie,Series&GroupItems=true&EnableChapters=false", "GET", undefined, {}, signal),
  );
  if (!r) return latestCache?.items || [];
  const items = paged(r);
  latestCache = { day, at: Date.now(), items };
  return items;
}
// What sat above the genre shelves when they were first built today, per tab. Kept for the day, as the Apple
// clients do, so watching a title (which puts it in Up Next) does not move it within its genre row on return.
const shownFirst = new Map();
export function cachedHome(tab) {
  const type = tab === "Series" ? "Series" : "Movie";
  const entry = homeCache.get(type);
  const sort = views.get(type)?.sort || "recent";
  if (!entry || entry.day !== dayKey() || entry.sort !== sort) return null;
  const v = views.get(type);
  if (v) v.letter = "";
  return entry.data;
}
export function homeNeedsRefresh(tab) {
  const type = tab === "Series" ? "Series" : "Movie";
  const entry = homeCache.get(type);
  const sort = views.get(type)?.sort || "recent";
  return (
    !entry ||
    entry.dirty ||
    entry.day !== dayKey() ||
    entry.sort !== sort ||
    Date.now() - entry.at > HOME_TTL
  );
}
export function resetHomeView() {
  renderedData = null;
  renderedHeroKey = null;
  renderedUpNextKey = null;
}
export async function homeData(tab, signal, { resetLetter = true } = {}) {
  const type = tab === "Series" ? "Series" : "Movie";
  fullLists.clear();
  // The sort survives a tab visit; a jump letter does not (tapping the tab starts from the top).
  const v = views.get(type) || { sort: "recent", total: 0, letter: "" };
  if (resetLetter) v.letter = "";
  views.set(type, v);
  const queryView = { sort: v.sort, total: v.total, letter: "" };
  const day = dayKey();
  const [page, pool, latest, resume, next, random] = await Promise.all([
    listing(type, queryView, 0, signal),
    fetchHeroPool(day, signal),
    fetchLatest(day, signal),
    soft(api("/UserItems/Resume?EnableChapters=false", "GET", undefined, {}, signal)),
    type === "Series"
      ? soft(api("/Shows/NextUp?EnableChapters=false&Limit=50", "GET", undefined, {}, signal))
      : null,
    sample(type, day, signal),
  ]);
  v.total = page.total;
  const wanted = type === "Series" ? "Episode" : "Movie";
  // Up Next: items in progress first, then the next unwatched episode of a show already started
  // (an episode-one suggestion would be a show nobody has watched).
  const started = next
    ? paged(next).filter(
        (e) => (e.ParentIndexNumber || 1) > 1 || (e.IndexNumber || 1) > 1,
      )
    : [];
  const resumeItems = resume ? paged(resume) : [];
  const resumeIds = new Set(resumeItems.map((i) => i.Id));
  const seen = new Set();
  const upNext = [
    ...resumeItems,
    ...(type === "Series" ? started : []),
  ].filter((i) => i.Type === wanted && !seen.has(i.Id) && seen.add(i.Id));
  const backdropSeen = new Set();
  const backdrops = [...pool, ...latest].filter(
    (i) =>
      (!i.IsFolder || i.Type === "Series") &&
      i.ImageTags?.Backdrop &&
      !percent(i) &&
      !resumeIds.has(i.Id) &&
      !backdropSeen.has(i.Id) &&
      backdropSeen.add(i.Id),
  );
  const featured = pickFeatured(backdrops, latest, day);
  // Genre shelves draw on the daily sample plus the first page, and open on titles not shown above them.
  const ids = new Set();
  const source = [...random, ...page.items].filter((i) => !ids.has(i.Id) && ids.add(i.Id));
  if (shownFirst.get(type)?.day !== day) shownFirst.set(type, { day, items: [...featured, ...upNext, ...page.items.slice(0, 6)] });
  const data = {
    tab,
    type,
    view: v,
    sort: queryView.sort,
    items: page.items,
    total: page.total,
    upNext,
    featured,
    genres: genreShelves(source, day, shownFirst.get(type).items),
  };
  homeCache.set(type, { data, day, sort: queryView.sort, at: Date.now(), dirty: false });
  return data;
}

// ---- render ----
function shelf(title, items, primary) {
  const rail = h(
    "div",
    {
      class: "rail",
      data: { ui: "shelf", group: "h" },
      id: primary ? "grid" : null,
    },
    items.map((i) => card(i)),
  );
  return h(
    "section",
    { class: "shelf-section" },
    h("h2", {
      class: "shelf-title",
      data: { ui: "shelf-title" },
      id: primary ? "title" : null,
      text: title,
    }),
    rail,
  );
}
const LETTERS = ["All", "#", ..."ABCDEFGHIJKLMNOPQRSTUVWXYZ"];
const emptyText = (v) =>
  v.letter ? "No titles start with " + (v.letter === "#" ? "a number or symbol" : v.letter) + "." : session.admin ? "No titles yet. Add a library on the server." : "No titles yet.";
const label = (type) => (type === "Series" ? "Shows" : "Movies");
const fail = (e) => message(e.message, true);

// Sort buttons and the A–Z index in one D-pad row. Sort choices are buttons with glyphs; the letters
// are the options of one listbox (arrow keys move, Enter picks) so no letter needs its own glyph.
function toolbar(v, choose) {
  const sorts = [
    ["recent", "clock", "Recently Added"],
    ["az", "sortaz", "A–Z"],
  ].map(([key, glyph, text]) =>
    h("button", { class: "seg fx", type: "button", data: { ui: "sort", sort: key }, "aria-pressed": v.sort === key, onclick: () => choose({ sort: key, letter: "" }) }, icon(glyph), text),
  );
  const options = LETTERS.map((l) => {
    const key = l === "All" ? "" : l;
    const o = h(
      "div",
      { class: "az-option fx", role: "option", tabindex: key === v.letter ? "0" : "-1", "aria-selected": key === v.letter, data: { ui: "az", letter: key }, "aria-label": l === "All" ? "All titles" : l === "#" ? "Numbers and symbols" : l },
      l === "All" ? [icon("grid"), "All"] : l === "#" ? [icon("hash")] : l,
    );
    const pick = () => choose({ sort: "az", letter: key });
    o.addEventListener("click", pick);
    o.addEventListener("keydown", (e) => {
      if (e.key === "Enter" || e.key === " ") {
        e.preventDefault();
        pick();
      }
    });
    return o;
  });
  return h(
    "div",
    { class: "browse-bar", data: { ui: "browse-bar", group: "h" }, role: "toolbar", "aria-label": "Sort and jump" },
    ...sorts,
    h("span", { class: "bar-sep", "aria-hidden": "true" }),
    h("div", { class: "az", role: "listbox", "aria-orientation": "horizontal", "aria-label": "Jump to letter", data: { ui: "az-strip" } }, options),
  );
}

// The primary shelf: the first PAGE titles, then a Load more button that appends the next PAGE.
function library(type, v, d) {
  let items = d.items,
    total = d.total;
  const title = v.letter ? label(type) + " · " + v.letter : v.sort === "az" ? label(type) + " · A–Z" : "Recently Added";
  const section = shelf(title, items, true);
  const rail = section.querySelector(".rail");
  if (!items.length)
    rail.replaceChildren(h("p", { class: "empty", data: { ui: "empty" }, text: emptyText(v) }));
  const more = h("div", { class: "load-more", data: { group: "h" } });
  const button = h("button", { class: "btn glass small fx", type: "button", data: { ui: "load-more" } }, icon("chevrons"), "Load more");
  const sync = () => more.replaceChildren(...(items.length < total ? [button] : []));
  on(button, async () => {
    button.setAttribute("aria-busy", "true");
    button.disabled = true;
    try {
      const next = await listing(type, v, items.length);
      // An empty page ends the list even if the server's count says otherwise.
      total = next.items.length ? next.total : items.length;
      items = [...items, ...next.items];
      shelvesCache.delete(type);
      const cards = next.items.map((i) => card(i));
      rail.append(...cards);
      cards[0]?.focus({ preventScroll: true });
      cards[0]?.scrollIntoView({ block: "nearest", inline: "nearest", behavior: "auto" });
    } finally {
      button.removeAttribute("aria-busy");
      button.disabled = false;
      sync();
    }
  });
  sync();
  section.append(more);
  return section;
}
function renderShelves(d) {
  const cached = shelvesCache.get(d.type);
  const host = $("shelves");
  if (cached && cached.data === d && !d.view.letter) {
    if (host.firstChild !== cached.nodes[0] || host.childElementCount !== cached.nodes.length)
      host.replaceChildren(...cached.nodes);
    return;
  }
  const v = d.view;
  let current = library(d.type, v, d),
    seq = 0;
  const bar = toolbar(v, (change) => {
    Object.assign(v, change);
    shelvesCache.delete(d.type);
    // Repaint in place: the buttons and the focused letter stay, only the shelf changes.
    for (const b of bar.querySelectorAll("[data-ui=sort]")) b.setAttribute("aria-pressed", b.dataset.sort === v.sort);
    for (const o of bar.querySelectorAll("[data-ui=az]")) {
      const on = o.dataset.letter === v.letter;
      o.setAttribute("aria-selected", on);
      o.tabIndex = on ? 0 : -1;
    }
    const mine = ++seq;
    listing(d.type, v, 0).then((r) => {
      if (mine !== seq || !bar.isConnected) return;
      const next = library(d.type, v, r);
      current.replaceWith(next);
      current = next;
      if (!v.letter) {
        v.total = r.total;
        const updated = { ...d, sort: v.sort, items: r.items, total: r.total };
        const entry = homeCache.get(d.type);
        if (entry) {
          const data = { ...entry.data, sort: v.sort, items: r.items, total: r.total };
          homeCache.set(d.type, { ...entry, data, sort: v.sort });
        }
        renderedData = updated;
      }
    }, (e) => bar.isConnected && mine === seq && fail(e));
  });
  const nodes = [bar, current, ...d.genres.map((g) => shelf(g.title, g.items))];
  shelvesCache.set(d.type, { data: d, nodes });
  host.replaceChildren(...nodes);
}
const heroKey = (list) =>
  list.map((f) => f.Id + ":" + (f.ImageTags?.Backdrop || "") + ":" + (f.UserData?.PlaybackPositionTicks ? 1 : 0)).join(",");
const upNextKey = (list) =>
  list.map((i) => i.Id + ":" + (i.UserData?.PlaybackPositionTicks || 0)).join(",");
const homeSignature = (d) =>
  JSON.stringify([
    d.type,
    d.sort,
    d.total,
    heroKey(d.featured),
    upNextKey(d.upNext),
    d.items.map((i) => i.Id),
    d.genres.map((g) => [g.title, g.items.map((i) => i.Id)]),
  ]);
export function renderHome(d, { animate = false } = {}) {
  const nextHeroKey = heroKey(d.featured);
  const keepHero = renderedHeroKey === nextHeroKey && hero().hidden === !d.featured.length;
  featured = d.featured;
  $("browse").toggleAttribute("data-bare", !featured.length);
  if (!keepHero) {
    renderedHeroKey = nextHeroKey;
    hero().hidden = !featured.length;
    const dots = hero().querySelector(".dots");
    dots.replaceChildren(
      ...featured.map((f, i) =>
        h("button", {
          class: "dot",
          "aria-label": "Show " + f.Name,
          role: "tab",
          onclick: () => showcase(i),
        }),
      ),
    );
    $("prev").hidden = $("next").hidden = dots.hidden = featured.length < 2;
    const stack = hero().querySelector(".hero-art");
    stack.classList.add("instant");
    for (const img of layers()) {
      img.removeAttribute("data-on");
      img.removeAttribute("src");
    }
    shown++;
    // The first slide appears without a crossfade; re-enable transitions once it has painted.
    Promise.resolve(featured.length && showcase(0, false)).then(() =>
      requestAnimationFrame(() =>
        requestAnimationFrame(() => stack.classList.remove("instant")),
      ),
    );
    auto();
  }
  const nextUpKey = upNextKey(d.upNext);
  const rail = $("continue");
  if (renderedUpNextKey !== nextUpKey || $("resume").hidden !== !d.upNext.length) {
    renderedUpNextKey = nextUpKey;
    rail.replaceChildren(
      ...d.upNext.map((i) =>
        card(i, { wide: true, onclick: (item) => play(item) }),
      ),
    );
    rail.dataset.group = "h";
    $("resume").hidden = !d.upNext.length;
  }
  renderShelves(d);
  if (animate && motionOK()) {
    const target = $("shelves");
    target.getAnimations().forEach((a) => a.cancel());
    target.animate(
      [
        { opacity: 0.25, transform: "translateY(6px)" },
        { opacity: 1, transform: "none" },
      ],
      { duration: 150, easing: "cubic-bezier(.2,.8,.2,1)" },
    );
  }
  renderedData = d;
  document.querySelector("[data-ui=skeleton]")?.remove();
}
export function updateHome(fresh) {
  const v = views.get(fresh.type);
  if (v && (v.letter || v.sort !== fresh.sort)) return;
  if (renderedData && homeSignature(renderedData) === homeSignature(fresh)) {
    const dom = shelvesCache.get(fresh.type);
    if (dom && dom.data === renderedData) dom.data = fresh;
    renderedData = fresh;
    return;
  }
  renderHome(fresh);
}
