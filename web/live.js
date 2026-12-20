import { $, api, message, on, session } from "./api.js";
import { channelLogo, channelText, elapsed, errorState, h, icon, timeLeft } from "./ui.js";
import { play, setLineup } from "./player.js";

// The Guide timeline shows a 3 h window; Later/Earlier peek up to 2 h ahead, so fetch 5 h of guide.
const HOUR = 3600e3,
  SPAN = 3 * HOUR,
  AHEAD = 5 * HOUR,
  MAX_SHIFT = 2,
  VIEW_KEY = "corrosion.live.view";
const wide = matchMedia("(min-width: 900px)");
let programs = [],
  sched = new Map(),
  channels = [],
  items = [],
  timer,
  shift = 0,
  term = "",
  group = "",
  view = readView();
const els = {};
function readView() {
  try {
    return localStorage.getItem(VIEW_KEY) === "grid" ? "grid" : "timeline";
  } catch {
    return "timeline";
  }
}
// Phones and narrow windows always get the compact list; the switcher only exists from 900 px.
const mode = () => (wide.matches ? view : "list");
const clock = (t) => new Date(t).toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
const range = (p) => {
  const a = clock(p.StartDate),
    b = clock(p.EndDate);
  // "2:00 – 4:00 AM" when both ends share the AM/PM.
  const [ah, ap] = [a.slice(0, a.lastIndexOf(" ")), a.slice(a.lastIndexOf(" ") + 1)];
  return ap === b.slice(b.lastIndexOf(" ") + 1) && a.includes(" ") ? ah + " – " + b : a + " – " + b;
};
const ms = (iso) => Date.parse(iso);
const winStart = () => Math.floor(Date.now() / (HOUR / 2)) * (HOUR / 2) + shift * HOUR;

// ---- schedule ----
function index(airing, guide) {
  programs = airing;
  const seen = new Set(),
    by = new Map();
  for (const p of [...guide, ...airing]) {
    if (seen.has(p.Id)) continue;
    seen.add(p.Id);
    if (!by.has(p.ChannelId)) by.set(p.ChannelId, []);
    by.get(p.ChannelId).push(p);
  }
  for (const list of by.values()) list.sort((a, b) => ms(a.StartDate) - ms(b.StartDate));
  sched = by;
}
const nowOn = (id) => {
  const t = Date.now();
  return (
    programs.find((x) => x.ChannelId === id) ||
    sched.get(id)?.find((p) => ms(p.StartDate) <= t && ms(p.EndDate) > t)
  );
};
// The programme that starts when the airing one ends (or the first one still to come).
const nextOn = (id) => {
  const after = nowOn(id)?.EndDate ? ms(nowOn(id).EndDate) : Date.now();
  return sched.get(id)?.find((p) => ms(p.StartDate) >= after);
};
const guideUrl = (n) => {
  const t = Date.now();
  return (
    "/LiveTv/Programs?MinEndDate=" +
    encodeURIComponent(new Date(t).toISOString()) +
    "&MaxStartDate=" +
    encodeURIComponent(new Date(t + AHEAD).toISOString()) +
    "&Limit=" +
    Math.min(20000, Math.max(200, n * 12))
  );
};
export async function liveData() {
  const [chan, airing] = await Promise.all([api("/LiveTv/Channels"), api("/LiveTv/Programs?IsAiring=true")]);
  const next = await api(guideUrl(chan.Items.length)).catch(() => ({ Items: [] }));
  return { channels: chan.Items, programs: airing.Items, guide: next.Items };
}
// The player zaps through, and its Guide drawer lists, the same channels and programmes.
const share = () => setLineup(channels, nowOn, nextOn);

// ---- rows ----
const tag = (c) => c.Tags?.[0] || "";
function nameLine(c) {
  return h("strong", {}, h("span", { class: "name", text: c.Name }), h("span", { class: "num", text: c.Number }));
}
// Absolute placement and fill widths go through the style object, never a style attribute.
const place = (el, left, width) => Object.assign(el.style, { left: left.toFixed(3) + "%", width: width.toFixed(3) + "%" });
// One channel is one button: a click or Enter tunes it, whatever the view.
function open(c) {
  return () => play({ ...c, __program: nowOn(c.Id)?.Name });
}
// A faint play glyph that shows on hover or focus only: it takes no room and the row stays one target.
const tune = () => h("span", { class: "tune", "aria-hidden": "true" }, icon("play"));
function timelineRow(c) {
  const row = h(
    "button",
    { class: "channel fx", type: "button", data: { ui: "channel", id: c.Id } },
    h("span", { class: "cell" }, channelLogo(c, "logo", { lazy: true }), h("span", { class: "who" }, nameLine(c))),
    h("span", { class: "track" }),
    tune(),
  );
  return row;
}
function cardRow(c) {
  return h(
    "button",
    { class: "channel fx", type: "button", data: { ui: "channel", id: c.Id } },
    channelLogo(c, "logo", { lazy: true }),
    h("span", { class: "who" }, nameLine(c), h("span", { class: "when" })),
    h("span", { class: "now" }, h("span", { class: "program", data: { ui: "channel-program" } }), h("span", { class: "left" })),
    h("span", { class: "bar", data: { ui: "program-progress" } }, h("i", {})),
    h("span", { class: "next", data: { ui: "channel-next" } }),
    tune(),
  );
}
function blocks(c) {
  const t0 = winStart(),
    t1 = t0 + SPAN,
    now = nowOn(c.Id),
    nx = nextOn(c.Id);
  const list = (sched.get(c.Id) || []).filter((p) => ms(p.EndDate) > t0 && ms(p.StartDate) < t1);
  if (!list.length) {
    const empty = h(
      "span",
      { class: "blk empty" },
      h("span", { class: "t", data: { ui: "channel-program" }, text: "No guide data" }),
      h("span", { class: "s", text: "Live broadcast" }),
    );
    place(empty, 0, 100);
    return [empty];
  }
  return list.map((p) => {
    const s = Math.max(ms(p.StartDate), t0),
      e = Math.min(ms(p.EndDate), t1),
      airing = p === now || (now && p.Id === now.Id);
    const kids = airing
      ? [
          h("span", { class: "t", data: { ui: "channel-program" }, text: p.Name }),
          h("span", { class: "s", text: [timeLeft(p), range(p)].filter(Boolean).join(" · ") }),
          h("span", { class: "bar", data: { ui: "program-progress" } }, h("i", {})),
        ]
      : [h("span", { class: "t", text: p.Name }), h("span", { class: "s", text: clock(p.StartDate) })];
    const blk = h(
      "span",
      {
        class: "blk" + (airing ? " on" : "") + (ms(p.StartDate) < t0 ? " cut" : ""),
        title: p.Name + " · " + range(p),
        data: p === nx ? { ui: "channel-next" } : {},
      },
      ...kids,
    );
    place(blk, ((s - t0) / SPAN) * 100, ((e - s) / SPAN) * 100);
    if (airing) blk.querySelector("i").style.width = elapsed(p).toFixed(1) + "%";
    return blk;
  });
}
function fill(it) {
  const { c, row } = it,
    p = nowOn(c.Id),
    n = nextOn(c.Id);
  it.text = channelText(c, p, n);
  if (row.querySelector(".track")) row.querySelector(".track").replaceChildren(...blocks(c));
  else {
    row.querySelector("[data-ui=channel-program]").textContent = p ? p.Name : "No guide data";
    row.querySelector("[data-ui=program-progress] i").style.width = (p ? elapsed(p) : 0).toFixed(1) + "%";
    row.querySelector("[data-ui=channel-next]").textContent = n ? "Next · " + clock(n.StartDate) + " · " + n.Name : "";
    row.querySelector(".when").textContent = p ? range(p) : "";
    row.querySelector(".left").textContent = p ? timeLeft(p) : "";
  }
}

// ---- filter ----
function applyFilter() {
  const t = term.trim().toLowerCase();
  let shown = 0;
  for (const it of items) {
    const ok = (!group || tag(it.c) === group) && (!t || it.text.includes(t));
    it.row.hidden = !ok;
    shown += ok;
  }
  els.clear.hidden = !term;
  els.count.textContent = shown === items.length ? items.length + " channels" : shown + " of " + items.length + " channels";
  els.none.hidden = shown > 0 || !items.length;
  for (const b of els.groups.children) b.setAttribute("aria-pressed", String((b.dataset.group || "") === group));
}
const visible = () => items.filter((it) => !it.row.hidden).map((it) => it.row);
function setTerm(v) {
  term = v;
  els.input.value = v;
  applyFilter();
}

// A rebuild must not drop the keyboard: remember what had focus inside the Live screen and refocus its twin.
function focusKey() {
  const a = document.activeElement;
  if (!a || a === document.body || !$("live").contains(a)) return null;
  const q = (v) => CSS.escape(v);
  let sel = null;
  if (a.dataset.ui === "channel") sel = '[data-ui="channel"][data-id="' + q(a.dataset.id) + '"]';
  else if (a.dataset.ui === "live-filter") sel = '[data-ui="live-filter"]';
  else if (a.dataset.ui === "live-now") sel = '[data-ui="live-now"]';
  else if (a.dataset.ui === "live-group") sel = '[data-ui="live-group"][data-group="' + q(a.dataset.group) + '"]';
  else if (a.closest(".axis") && a.getAttribute("aria-label")) sel = '.axis [aria-label="' + q(a.getAttribute("aria-label")) + '"]';
  return sel && { sel, axis: !!a.closest(".axis"), from: a.selectionStart, to: a.selectionEnd };
}
function keepFocus(rebuild) {
  const key = focusKey();
  rebuild();
  let el = key && $("live").querySelector(key.sel);
  // An axis button that just disabled or vanished (Later at +2h, Now at 0) hands focus to a live neighbour.
  if (key?.axis && (!el || el.disabled || el.hidden))
    el = $("live").querySelector(".axis button:not([disabled]):not([hidden])");
  if (!el) return;
  el.focus({ preventScroll: true });
  if (key.from != null && el.setSelectionRange) el.setSelectionRange(key.from, key.to);
}

// ---- time axis ----
function axis() {
  const t0 = winStart();
  const step = (dir) => {
    shift = Math.min(MAX_SHIFT, Math.max(0, shift + dir));
    paintTime();
  };
  const btn = (label, glyph, dir, disabled) => {
    const b = h("button", { type: "button", class: "ax-btn glass fx", "aria-label": label, title: label, disabled }, icon(glyph));
    b.addEventListener("click", () => step(dir));
    return b;
  };
  const back = btn("Earlier", "minus", -1, shift === 0);
  const fwd = btn("Later", "plus", 1, shift === MAX_SHIFT);
  const nowBtn = h("button", { type: "button", class: "ax-now glass fx", hidden: shift === 0, data: { ui: "live-now" } }, icon("live"), "Now");
  nowBtn.addEventListener("click", () => ((shift = 0), paintTime()));
  return h(
    "div",
    { class: "axis", data: { ui: "live-axis" } },
    h(
      "div",
      { class: "corner" },
      h("span", { class: "now-tag" + (shift ? " off" : "") }, h("i", {}), shift ? "+" + shift + "h" : "NOW"),
      h("span", { class: "shift" }, back, fwd, nowBtn),
    ),
    h("div", { class: "ticks" }, ...Array.from({ length: 6 }, (_, i) => h("span", { text: clock(t0 + (i * HOUR) / 2) }))),
  );
}
function paintTime() {
  keepFocus(paintTimeNow);
}
function paintTimeNow() {
  const t0 = winStart(),
    pct = ((Date.now() - t0) / SPAN) * 100;
  const tl = els.body.querySelector(".tl");
  if (!tl) return;
  tl.style.setProperty("--now", pct.toFixed(2));
  tl.toggleAttribute("data-past", pct < 0 || pct > 100);
  tl.querySelector(".axis").replaceWith(axis());
  for (const it of items) fill(it);
}

// ---- body ----
function renderBody() {
  keepFocus(renderRows);
}
function renderRows() {
  const m = mode();
  items = channels.map((c) => {
    const row = m === "timeline" ? timelineRow(c) : cardRow(c);
    on(row, open(c));
    const it = { c, row, text: "" };
    fill(it);
    return it;
  });
  const list = h("div", { class: "guide-list", data: { group: "v" } }, items.map((it) => it.row));
  els.body.replaceChildren(
    m === "timeline" ? h("div", { class: "tl", data: { view: m } }, axis(), list) : h("div", { class: "tl", data: { view: m } }, list),
  );
  els.body.dataset.view = m;
  if (m === "timeline") paintTime();
  applyFilter();
}
function paint() {
  if (mode() === "timeline") paintTime();
  else for (const it of items) fill(it);
  applyFilter();
}
async function refresh() {
  const list = $("live");
  try {
    const [airing, next] = await Promise.all([
      api("/LiveTv/Programs?IsAiring=true"),
      api(guideUrl(channels.length)).catch(() => null),
    ]);
    index(airing.Items, next ? next.Items : [...sched.values()].flat());
    share();
    list.querySelector("[data-ui=error-state]")?.remove();
    paint();
  } catch {
    // Keep the last rows; say what failed above them.
    if (!list.querySelector("[data-ui=error-state]"))
      list.querySelector(".live-head").after(errorState("Couldn't refresh the guide.", () => refresh()));
  }
}
// Admins reload the playlist and guides from the guide itself, e.g. after adding a channel.
function reloadButton() {
  const b = h("button", { class: "btn glass small fx", type: "button", data: { ui: "refresh-channels" } }, icon("refresh"), "Refresh channels");
  on(b, async () => {
    b.setAttribute("aria-busy", "true");
    b.disabled = true;
    try {
      // A failed guide still updates the channels, so reload either way.
      const failed = await api("/LiveTv/Refresh", "POST").then(() => false, () => true);
      const data = await liveData();
      // Decide at completion: focus the new button only if it still belongs there, never over a field the user moved to.
      const stay = document.activeElement === b || document.activeElement === document.body;
      renderLive(data, true);
      if (stay) $("live").querySelector("[data-ui=refresh-channels]").focus({ preventScroll: true });
      if (failed) throw Error("Couldn't refresh every channel source.");
      message("Channels refreshed.");
    } finally {
      b.removeAttribute("aria-busy");
      b.disabled = false;
    }
  });
  return b;
}
function switcher() {
  const pick = (v) => {
    view = v;
    try {
      localStorage.setItem(VIEW_KEY, v);
    } catch {
      // Private mode: the choice lasts for this page only.
    }
    for (const b of box.children) b.setAttribute("aria-pressed", String(b.dataset.view === v));
    renderBody();
  };
  const one = (v, text, glyph) => {
    const b = h("button", { type: "button", class: "seg-btn fx", "aria-pressed": String(view === v), data: { ui: "live-view", view: v } }, icon(glyph), text);
    b.addEventListener("click", () => pick(v));
    return b;
  };
  const box = h("div", { class: "seg glass", role: "group", "aria-label": "Channel view" }, one("timeline", "Guide", "guide"), one("grid", "Grid", "grid"));
  return box;
}
function pills() {
  const tags = [...new Set(channels.map(tag).filter(Boolean))];
  // The pills hide below two groups; a selection that no longer exists must not hide every channel.
  if (tags.length < 2 || !tags.includes(group)) group = "";
  if (tags.length < 2) return [];
  return [["", "All", "layers"], ...tags.map((t) => [t, t, "hash"])].map(([g, text, glyph]) => {
    const b = h("button", { type: "button", class: "pill fx", "aria-pressed": String(g === group), data: { ui: "live-group", group: g } }, icon(glyph), text);
    b.addEventListener("click", () => {
      group = g;
      applyFilter();
    });
    return b;
  });
}
function filterBar() {
  const input = h("input", {
    type: "search",
    class: "live-filter-input",
    placeholder: "Filter channels or shows…",
    "aria-label": "Filter channels or shows",
    autocomplete: "off",
    autocapitalize: "off",
    spellcheck: "false",
    enterkeyhint: "search",
    data: { ui: "live-filter" },
  });
  const clear = h("button", { type: "button", class: "live-filter-clear fx", "aria-label": "Clear filter", data: { ui: "live-filter-clear" }, hidden: true }, icon("x"));
  Object.assign(els, { input, clear });
  input.addEventListener("input", () => setTerm(input.value));
  clear.addEventListener("click", () => {
    setTerm("");
    input.focus({ preventScroll: true });
  });
  input.addEventListener("keydown", (e) => {
    if (e.key === "Escape" && term) {
      e.preventDefault();
      e.stopPropagation();
      setTerm("");
    } else if (e.key === "ArrowDown" || e.key === "Enter") {
      const first = visible()[0];
      if (!first) return;
      e.preventDefault();
      e.stopPropagation();
      if (e.key === "Enter") first.click();
      else first.focus();
    }
  });
  return h("div", { class: "live-filter" }, icon("search"), input, clear);
}
// Up from the first row returns to the filter; Page keys jump a screenful. Up and Down are `arrows` in ui.js.
function listKeys(e) {
  const row = e.target.closest?.("[data-ui=channel]");
  if (!row || e.altKey || e.ctrlKey || e.metaKey) return;
  const rows = visible(),
    i = rows.indexOf(row);
  let to = null;
  if (e.key === "ArrowUp" && i === 0) to = els.input;
  else if (e.key === "PageDown") to = rows[Math.min(rows.length - 1, i + 8)];
  else if (e.key === "PageUp") to = i <= 8 ? (i === 0 ? els.input : rows[0]) : rows[i - 8];
  if (!to) return;
  e.preventDefault();
  e.stopPropagation();
  to.focus({ preventScroll: true });
  to.scrollIntoView({ block: "nearest" });
}
// `/` focuses the filter (instead of opening Search) and Escape clears it, while this screen is up.
document.addEventListener(
  "keydown",
  (e) => {
    if (!els.input || $("live").hidden || document.body.dataset.player || e.altKey || e.ctrlKey || e.metaKey) return;
    const typing = e.target.closest?.("input, textarea, select, [contenteditable]");
    if (e.key === "/" && !typing) {
      e.preventDefault();
      e.stopPropagation();
      els.input.focus({ preventScroll: true });
      els.input.select();
    } else if (e.key === "Escape" && term && !typing) {
      e.stopPropagation();
      setTerm("");
    }
  },
  true,
);
wide.addEventListener("change", () => els.body?.isConnected && renderBody());

// `keep`: the admin reloaded the channels in place, so the filter they typed stays.
export function renderLive(d, keep = false) {
  keepFocus(() => paintLive(d, keep));
}
function paintLive(d, keep) {
  channels = d.channels;
  index(d.programs, d.guide || []);
  share();
  if (!keep) {
    term = "";
    group = "";
  }
  shift = 0;
  els.groups = h("div", { class: "pills", role: "group", "aria-label": "Channel groups" }, pills());
  els.count = h("span", { class: "count", data: { ui: "live-count" } });
  els.none = h("p", { class: "empty", data: { ui: "live-no-match" }, text: "No matching channels.", hidden: true });
  els.body = h("div", { class: "live-body", data: { ui: "live-body" } });
  const bar = h("div", { class: "live-bar" }, filterBar(), els.groups);
  els.input.value = term;
  const head = h(
    "header",
    { class: "live-head" },
    h("div", { class: "live-title" }, h("h1", { class: "page-title", text: "Live TV" }), els.count),
    h("div", { class: "live-tools" }, switcher(), session.admin ? reloadButton() : null),
  );
  const empty = h("p", {
    class: "empty",
    data: { ui: "empty" },
    text: session.admin ? "No channels. Check the tuner on the server." : "No channels available.",
  });
  els.groups.hidden = !els.groups.children.length;
  $("live").replaceChildren(
    head,
    ...(channels.length ? [bar, els.body, els.none] : [empty]),
  );
  if (channels.length) {
    els.body.addEventListener("keydown", listKeys);
    renderBody();
  }
  clearInterval(timer);
  timer = setInterval(() => !$("live").hidden && refresh(), 60000);
}
