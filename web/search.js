import { $, api, message, on, session } from "./api.js";
import { card } from "./browse.js";
import { THUMB_WIDTH, art, h, icon, posterWidth, runtime } from "./ui.js";
import { play } from "./player.js";

// Apple TV-style search: one dark-glass field, results grouped Top Result · Movies · TV Shows ·
// Episodes · Live TV. `GET /Search/Hints` does the library lookup; channels are matched in the page
// from the guide list (hints carry no channels on every server).
const WAIT = 180,
  LIMIT = 36;
let seq = 0,
  timer,
  input,
  results,
  channels = null;
const open = (item, el) =>
  document.dispatchEvent(new CustomEvent("open-item", { detail: { id: item.Id, el } }));
const lower = (s) => (s || "").toLowerCase();

// A SearchHint (Jellyfin) or a full item (this server) as the item shape the cards expect.
const normal = (x) => ({
  ...x,
  Id: x.ItemId || x.Id,
  ImageTags: x.ImageTags || (x.PrimaryImageTag ? { Primary: x.PrimaryImageTag } : {}),
  SeriesName: x.SeriesName || x.Series,
});
const liveAllowed = () => !!document.querySelector("[data-tab=Live]:not([hidden])");
// Never touches the network when Live TV is off. A failed fetch is not cached, so the next query retries.
async function guide() {
  if (channels) return channels;
  if (!liveAllowed()) return [];
  try {
    channels = (await api("/LiveTv/Channels")).Items || [];
  } catch {
    return [];
  }
  return channels;
}
const tune = (c) => play({ ...c });

// ---- rows ----
function episodeRow(e) {
  const thumb = art(e, ["Primary", "Thumb", "Backdrop"], THUMB_WIDTH, "thumb");
  thumb.append(h("span", { class: "ep-play", "aria-hidden": "true" }, icon("play")));
  const where = [e.SeriesName, "S" + (e.ParentIndexNumber || 1) + " E" + (e.IndexNumber || 1)].filter(Boolean).join(" · ");
  const row = h(
    "button",
    { class: "episode fx", data: { ui: "search-episode", id: e.Id } },
    thumb,
    h("span", { class: "ep-text" }, h("strong", { text: e.Name }), h("small", { text: [where, runtime(e.RunTimeTicks)].filter(Boolean).join(" · ") })),
  );
  on(row, () => open(e, row));
  return row;
}
function channelRow(c) {
  const row = h(
    "button",
    { class: "channel fx", data: { ui: "search-channel", id: c.Id } },
    h("span", { class: "logo badge", text: c.Number ?? "" }),
    h("span", { class: "who" }, h("strong", {}, c.Name)),
    h("span", { class: "when" }),
    h("span", { class: "play", "aria-hidden": "true" }, icon("play")),
  );
  on(row, () => tune(c));
  return row;
}
function topResult(entry) {
  const { kind, item } = entry;
  const live = kind === "live";
  const art_ = live
    ? h("span", { class: "logo badge", text: item.Number ?? "" })
    : art(item, ["Primary"], posterWidth(), "art");
  const kindLabel = live ? "Live TV" : item.Type === "Series" ? "TV Show" : item.Type === "Episode" ? "Episode" : "Movie";
  const row = h(
    "button",
    { class: "top-result glass fx", data: { ui: "search-top", id: item.Id } },
    h("span", { class: "top-art" }, art_),
    h(
      "span",
      { class: "top-text" },
      h("small", { text: kindLabel }),
      h("strong", { text: item.Name }),
      h("span", { text: [item.ProductionYear, live ? "" : runtime(item.RunTimeTicks)].filter(Boolean).join(" · ") }),
    ),
    icon(live ? "play" : "chevron"),
  );
  on(row, () => (live ? tune(item) : open(item, row)));
  return row;
}

// The best match leads: an exact title, then a title that starts with the query, then the first
// movie or show, then whatever came first.
function rank(entries, q) {
  const name = (e) => lower(e.item.Name);
  return (
    entries.find((e) => name(e) === q) ||
    entries.find((e) => name(e).startsWith(q)) ||
    entries.find((e) => e.kind === "video" && ["Movie", "Series"].includes(e.item.Type)) ||
    entries[0]
  );
}
function group(title, body, kind) {
  return h("section", { class: "shelf-section search-group", data: { ui: "search-group", kind } }, h("h2", { class: "shelf-title", text: title }), body);
}
const railOf = (items) => h("div", { class: "rail", data: { group: "h" }, role: "list" }, items.map((i) => card(i)));

function paint(q, hints, live) {
  const video = hints.map(normal).filter((i) => ["Movie", "Series", "Episode"].includes(i.Type));
  const entries = [...video.map((item) => ({ kind: "video", item })), ...live.map((item) => ({ kind: "live", item }))];
  if (!entries.length) {
    results.replaceChildren(h("p", { class: "empty search-empty", data: { ui: "empty" } }, icon("search"), "No results for “" + q + "”."));
    return;
  }
  const top = rank(entries, lower(q));
  const rest = entries.filter((e) => e !== top);
  const kind = (t) => rest.filter((e) => e.kind === "video" && e.item.Type === t).map((e) => e.item);
  const movies = kind("Movie"),
    shows = kind("Series"),
    episodes = kind("Episode"),
    channelsLeft = rest.filter((e) => e.kind === "live").map((e) => e.item);
  results.replaceChildren(
    group("Top Result", h("div", { class: "top-wrap", data: { group: "h" } }, topResult(top)), "top"),
    ...(movies.length ? [group("Movies", railOf(movies), "movies")] : []),
    ...(shows.length ? [group("TV Shows", railOf(shows), "shows")] : []),
    ...(episodes.length ? [group("Episodes", h("div", { class: "episodes", data: { group: "v" } }, episodes.map(episodeRow)), "episodes")] : []),
    ...(channelsLeft.length ? [group("Live TV", h("div", { class: "guide-list", data: { group: "v" } }, channelsLeft.map(channelRow)), "live")] : []),
  );
}
function hint() {
  results.replaceChildren(h("p", { class: "empty search-empty", data: { ui: "search-hint" } }, icon("search"), "Search movies, shows, episodes and live channels."));
}
async function query(q) {
  const mine = ++seq;
  if (!q.trim()) return hint();
  try {
    const [found, list] = await Promise.all([
      api("/Search/Hints?SearchTerm=" + encodeURIComponent(q.trim()) + "&Limit=" + LIMIT),
      guide(),
    ]);
    if (mine !== seq) return;
    const needle = lower(q.trim());
    const live = list.filter((c) => lower(c.Name).includes(needle) || String(c.Number ?? "") === needle);
    paint(q.trim(), found.SearchHints || [], live);
  } catch (e) {
    if (mine === seq) message(e.message, true);
  }
}

// ---- view ----
export function renderSearch() {
  if (!input) {
    input = h("input", {
      type: "search",
      class: "search-input",
      data: { ui: "search-input" },
      placeholder: "Movies, shows, genres, channels...",
      "aria-label": "Search",
      autocomplete: "off",
      autocapitalize: "none",
      spellcheck: "false",
      enterkeyhint: "search",
    });
    results = h("div", { class: "search-results", id: "search-results", "aria-live": "polite" });
    input.addEventListener("input", () => {
      clearTimeout(timer);
      timer = setTimeout(() => query(input.value), WAIT);
    });
    input.addEventListener("keydown", (e) => {
      if (e.key !== "Escape") return;
      // Escape clears the field first; a second press leaves search.
      clearTimeout(timer);
      if (input.value) {
        input.value = "";
        query("");
      } else document.dispatchEvent(new CustomEvent("close-search"));
    });
    $("search").replaceChildren(
      h("header", { class: "live-head" }, h("h1", { class: "page-title", text: "Search" })),
      h("div", { class: "search-bar glass", data: { group: "v" } }, icon("search"), input),
      results,
    );
    hint();
  }
}
export const focusSearch = () => input?.focus({ preventScroll: true });
// Leaving search drops pending lookups and the result nodes, so nothing stale is left in the DOM.
export function leaveSearch() {
  clearTimeout(timer);
  seq++;
  if (results) {
    if (input) input.value = "";
    hint();
  }
}
export { session };
