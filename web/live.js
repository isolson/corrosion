import { $, api, message, on, session } from "./api.js";
import { channelLogo, channelText, elapsed, errorState, h, icon, timeLeft } from "./ui.js";
import { attachLive, closeLease, openLease, play, setLineup } from "./player.js";
import { SLOT, cellAt, displayName, gridRows, isAiring, slotStart } from "./compose.js";

// The Guide grid shows four or six half-hour slots and pages up to 6 h ahead of now. The guide behind it
// is fetched in pages and refreshed every 5 minutes; the airing programmes every minute.
const HOUR = 3600e3,
  AHEAD = 6 * HOUR,
  PAGE_SIZE = 2000,
  GUIDE_EVERY = 5 * 60e3,
  VIEW_KEY = "corrosion.live.view";
const wide = matchMedia("(min-width: 891px)");
const roomy = matchMedia("(min-width: 1280px)");
// The muted live preview needs room beside the programme details; app.css uses the same query.
const big = matchMedia("(min-width: 1280px) and (min-height: 760px)");
let programs = [],
  sched = new Map(),
  channels = [],
  items = [],
  timer,
  guideAt = 0,
  offset = 0,
  info = null,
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
// Phones and narrow windows always get the compact list; the switcher only exists from 891 px.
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
// The window opens at the current half hour plus `offset` slots: never before now's half hour, never past
// the end of the fetched 6 h.
const slots = () => (roomy.matches ? 6 : 4);
const maxOffset = () => AHEAD / SLOT - slots();
const winStart = () => slotStart(Date.now()) + offset * SLOT;
const winEnd = () => winStart() + slots() * SLOT;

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
const iso = (t) => encodeURIComponent(new Date(t).toISOString());
// Every programme on any channel that overlaps the next 6 h, fetched page by page.
async function guideWindow() {
  const from = slotStart(Date.now());
  const url = "/LiveTv/Programs?MinEndDate=" + iso(from) + "&MaxStartDate=" + iso(from + AHEAD) + "&Limit=" + PAGE_SIZE + "&StartIndex=";
  const out = [];
  for (;;) {
    const r = await api(url + out.length);
    const page = r.Items || [];
    out.push(...page);
    if (!page.length || out.length >= (r.TotalRecordCount ?? 0)) break;
  }
  guideAt = Date.now();
  return out;
}
export async function liveData() {
  const [chan, airing] = await Promise.all([api("/LiveTv/Channels"), api("/LiveTv/Programs?IsAiring=true")]);
  const guide = await guideWindow().catch(() => []);
  return { channels: chan.Items, programs: airing.Items, guide };
}
// The player zaps through, and its Guide drawer lists, the same channels and programmes.
const share = () => setLineup(channels, nowOn, nextOn);

// ---- rows ----
const tag = (c) => c.Tags?.[0] || "";
function nameLine(c, name = c.Name) {
  return h("strong", {}, h("span", { class: "name", text: name }), h("span", { class: "num", text: c.Number }));
}
// Absolute placement and fill widths go through the style object, never a style attribute.
const place = (el, left, width) => Object.assign(el.style, { left: left.toFixed(3) + "%", width: width.toFixed(3) + "%" });
// One channel is one button: a click or Enter tunes it, whatever the view. A preview of the same channel
// hands its open stream to the player; any other preview stops first.
function open(c) {
  return async () => play({ ...c, __program: nowOn(c.Id)?.Name }, await takePreview(c));
}
// A faint play glyph that shows on hover or focus only: it takes no room and the row stays one target.
const tune = () => h("span", { class: "tune", "aria-hidden": "true" }, icon("play"));
// A Guide grid row: the channel cell tunes, and each programme block is its own focus stop. Arrow keys
// move between blocks, so the blocks stay out of the Tab order.
function gridRow(c) {
  const cell = h(
    "button",
    { class: "channel fx", type: "button", title: c.Name, data: { ui: "channel", id: c.Id } },
    channelLogo(c, "logo", { lazy: true }),
    h("span", { class: "who" }, nameLine(c, displayName(c.Name))),
    tune(),
  );
  on(cell, open(c));
  return h("div", { class: "grow", data: { ui: "guide-row", id: c.Id } }, cell, h("div", { class: "track" }));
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
// What each block shows: its row item and its clipped cell.
const cellOf = new WeakMap();
// A future programme says when it starts; anything on now, past or without guide data tunes the channel.
function choose(c, cell) {
  const p = cell.program;
  if (p && ms(p.StartDate) > Date.now()) message(p.Name + " starts at " + clock(p.StartDate) + ".");
  else open(c)();
}
function blocks(it) {
  const t0 = winStart(),
    t1 = winEnd(),
    span = t1 - t0,
    t = Date.now();
  it.cells = gridRows([it.c], sched.get(it.c.Id) || [], t0, t1)[0].cells;
  return it.cells.map((cell) => {
    const p = cell.program,
      airing = isAiring(cell, t);
    const kids = !p
      ? [h("span", { class: "t", text: "No information" })]
      : airing
        ? [
            h("span", { class: "t", data: { ui: "channel-program" }, text: p.Name }),
            h("span", { class: "s", text: [timeLeft(p), range(p)].filter(Boolean).join(" · ") }),
            h("span", { class: "bar", data: { ui: "program-progress" } }, h("i", {})),
          ]
        : [h("span", { class: "t", text: p.Name }), h("span", { class: "s", text: clock(p.StartDate) })];
    const blk = h(
      "button",
      {
        type: "button",
        tabindex: "-1",
        class: "blk" + (p ? "" : " empty") + (airing ? " on" : "") + (cell.continued ? " cut" : ""),
        title: p ? p.Name + " · " + range(p) : null,
        data: { ui: "guide-block" },
      },
      ...kids,
    );
    place(blk, ((cell.start - t0) / span) * 100, ((cell.end - cell.start) / span) * 100);
    if (airing) blk.querySelector("i").style.width = elapsed(p).toFixed(1) + "%";
    cellOf.set(blk, { it, cell });
    on(blk, () => choose(it.c, cell));
    return blk;
  });
}
function fill(it) {
  const { c, row } = it,
    p = nowOn(c.Id),
    n = nextOn(c.Id);
  it.text = channelText(c, p, n);
  if (row.querySelector(".track")) row.querySelector(".track").replaceChildren(...blocks(it));
  else {
    row.querySelector("[data-ui=channel-program]").textContent = p ? p.Name : "No guide data";
    row.querySelector("[data-ui=program-progress] i").style.width = (p ? elapsed(p) : 0).toFixed(1) + "%";
    row.querySelector("[data-ui=channel-next]").textContent = n ? "Next · " + clock(n.StartDate) + " · " + n.Name : "";
    row.querySelector(".when").textContent = p ? range(p) : "";
    row.querySelector(".left").textContent = p ? timeLeft(p) : "";
  }
}

// ---- programme details above the grid ----
// The block that has focus or the pointer; the channel cell stands for what is on in the window.
const nowIn = () => Math.max(Date.now(), winStart());
function showInfo(el) {
  const hit = cellOf.get(el);
  const id = hit ? hit.it.c.Id : el.dataset.id,
    t = hit ? hit.cell.start : nowIn();
  const c = hit ? hit.it.c : channels.find((x) => x.Id === id);
  if (c) focusPreview(c);
  if (info?.id === id && info.t === t) return;
  info = { id, t };
  paintInfo();
}
function paintInfo() {
  const box = els.body?.querySelector("[data-ui=guide-info]");
  if (!box) return;
  const it = (info && items.find((x) => x.c.Id === info.id && !x.row.hidden)) || items.find((x) => !x.row.hidden);
  const cell = it?.cells && cellAt({ cells: it.cells }, it.c.Id === info?.id ? info.t : nowIn());
  paintPreview(it?.c);
  if (!cell) return box.replaceChildren();
  const p = cell.program,
    airing = isAiring(cell, Date.now());
  box.replaceChildren(
    h(
      "div",
      { class: "gi-line" },
      h("span", { class: "num", text: it.c.Number }),
      h("span", { class: "gi-channel", text: displayName(it.c.Name) }),
      airing ? h("span", { class: "dr-live", data: { ui: "live-badge" } }, icon("live"), "LIVE") : null,
    ),
    h("strong", { class: "gi-title", data: { ui: "guide-info-title" }, text: p ? p.Name : "No information" }),
    h("span", { class: "gi-when", text: p ? [range(p), airing ? timeLeft(p) : ""].filter(Boolean).join(" · ") : "" }),
    h("p", { class: "gi-desc", text: p?.Overview || "" }),
  );
}

// ---- live preview ----
// Like the Apple TV and Android TV guides: once focus or the pointer rests on a channel for PREVIEW_DWELL, the
// preview tunes it muted. It holds at most one lease: every tune closes the previous lease first, and a
// superseded tune closes the lease it receives. Leaving the tab, hiding the page or opening the player stops it.
const PREVIEW_DWELL = 2000;
const pv = {
  video: Object.assign(document.createElement("video"), { muted: true, defaultMuted: true, playsInline: true }),
  // The channel the preview shows or is about to show; the last one asked for, to resume after a stop.
  target: null,
  last: null,
  // The open stream: channel, lease, HLS path and the hls.js instance playing it.
  id: null,
  lease: null,
  path: null,
  hls: null,
  state: "idle",
  shown: null,
  gen: 0,
  timer: 0,
  chain: Promise.resolve(),
};
pv.video.disablePictureInPicture = true;
const previewOn = () =>
  big.matches && mode() === "timeline" && !!els.body?.isConnected && !$("live").hidden && !document.hidden && !document.body.dataset.player;
function focusPreview(c) {
  if (!previewOn()) return;
  pv.last = c;
  if (c.Id === pv.target) return;
  pv.target = c.Id;
  clearTimeout(pv.timer);
  // Back on the channel that is already playing: keep its stream.
  if (c.Id !== pv.id) pv.timer = setTimeout(() => tunePreview(c), PREVIEW_DWELL);
  if (pv.state === "failed") pv.state = "idle";
  paintPreview();
}
function setPreview(state) {
  pv.state = state;
  paintPreview();
}
function tunePreview(c) {
  const mine = ++pv.gen,
    prior = pv.chain;
  setPreview("tuning");
  pv.chain = (async () => {
    await prior;
    if (mine !== pv.gen) return;
    // Focus moved on while an earlier tune finished: skip this one and keep what plays.
    if (pv.target !== c.Id) return setPreview(pv.id ? "playing" : "idle");
    await releasePreview();
    if (mine !== pv.gen) return;
    let s;
    try {
      s = await openLease(c);
    } catch {
      if (mine === pv.gen) setPreview("failed");
      return;
    }
    if (mine !== pv.gen) return closeLease(s.lease);
    Object.assign(pv, { id: c.Id, lease: s.lease, path: s.path });
    // The video joins the page only while it carries a stream.
    els.body?.querySelector("[data-ui=guide-preview]")?.prepend(pv.video);
    const v = pv.video,
      failed = () => {
        if (mine !== pv.gen) return;
        releasePreview();
        setPreview("failed");
      };
    v.onplaying = () => mine === pv.gen && setPreview("playing");
    const x = attachLive(v, s.path, failed);
    if (x === false) return failed();
    pv.hls = x;
    v.play().catch(() => {});
  })();
  return pv.chain;
}
// Detaches the stream and closes the lease the preview still owns.
function releasePreview() {
  const v = pv.video,
    lease = pv.lease;
  pv.hls?.destroy();
  pv.hls = null;
  v.onplaying = v.onerror = null;
  v.pause();
  v.removeAttribute("src");
  v.load();
  v.remove();
  pv.lease = pv.path = pv.id = null;
  return lease ? closeLease(lease) : Promise.resolve();
}
function stopPreview() {
  clearTimeout(pv.timer);
  pv.gen++;
  pv.target = null;
  pv.state = "idle";
  const done = releasePreview();
  paintPreview();
  return done;
}
// Opening channel `c` full screen: the preview's open stream of `c` (a tune in flight finishes first), else
// null once the preview's own lease is back.
async function takePreview(c) {
  clearTimeout(pv.timer);
  if (pv.target === c.Id) await pv.chain;
  if (pv.id === c.Id && pv.lease) {
    const out = { lease: pv.lease, path: pv.path };
    pv.lease = null;
    stopPreview();
    return out;
  }
  await stopPreview();
  return null;
}
// Back on the guide (page shown again, player closed): preview the channel last asked for again.
function resumePreview() {
  if (pv.last && previewOn() && channels.some((c) => c.Id === pv.last.Id)) focusPreview(pv.last);
}
function previewBox() {
  return h("div", { class: "guide-preview", "aria-hidden": "true", data: { ui: "guide-preview" } }, pv.id ? pv.video : null, h("div", { class: "pv-face" }));
}
// The stream when it plays; else a spinner while tuning, "Channel unavailable", or the channel's logo.
function paintPreview(c = pv.shown) {
  pv.shown = c;
  const box = els.body?.querySelector("[data-ui=guide-preview]");
  if (!box) return;
  const id = pv.id || pv.target || c?.Id || "",
    key = pv.state + "|" + id + "|" + (c?.Id || "");
  box.dataset.state = pv.state;
  box.dataset.id = id;
  if (box.dataset.key === key) return;
  box.dataset.key = key;
  box.querySelector(".pv-face").replaceChildren(
    pv.state === "failed"
      ? h("span", { class: "pv-msg", data: { ui: "preview-unavailable" }, text: "Channel unavailable" })
      : pv.state === "tuning"
        ? h("span", { class: "pv-spin", data: { ui: "preview-spinner" } })
        : pv.state === "idle" && c
          ? channelLogo(c, "pv-logo", { ui: "preview-logo" })
          : "",
  );
}
new MutationObserver(() => $("live").hidden && stopPreview()).observe($("live"), { attributes: true, attributeFilter: ["hidden"] });
new MutationObserver(() => (document.body.dataset.player ? stopPreview() : resumePreview())).observe(document.body, {
  attributes: true,
  attributeFilter: ["data-player"],
});
document.addEventListener("visibilitychange", () => (document.hidden ? stopPreview() : resumePreview()));
big.addEventListener("change", () => (big.matches ? resumePreview() : stopPreview()));
window.addEventListener("pagehide", () => pv.lease && navigator.sendBeacon("/LiveStreams/Close?LiveStreamId=" + pv.lease));

// ---- grid keys ----
// The block in a row that covers `t`, else the row's last block.
function blockAt(row, t) {
  const list = [...row.querySelectorAll("[data-ui=guide-block]")];
  return list.find((b) => cellOf.get(b).cell.start <= t && t < cellOf.get(b).cell.end) || list.at(-1);
}
// Vertical moves aim at the part of the block that is on now, else its start.
const anchor = (b) => {
  const { cell } = cellOf.get(b);
  return Math.max(cell.start, Math.min(Date.now(), cell.end - 1));
};
const rowOf = (id) => els.body.querySelector('[data-ui="guide-row"][data-id="' + CSS.escape(id) + '"]');
// Moving past the right edge pages 30 min forward and lands on the block at the old edge; past the left
// edge it pages back, never before now's half hour.
function pageTo(dir, id, t) {
  offset = Math.min(maxOffset(), Math.max(0, offset + dir));
  paintTimeNow();
  return blockAt(rowOf(id), t);
}
function gridKeys(e) {
  const el = e.target,
    row = el.closest?.("[data-ui=guide-row]");
  if (!row || e.altKey || e.ctrlKey || e.metaKey) return;
  const block = el.dataset.ui === "guide-block",
    k = e.key;
  let to = null;
  if (k === "ArrowRight" || k === "ArrowLeft") {
    const right = k === "ArrowRight";
    if (!block) to = right ? blockAt(row, nowIn()) : null;
    else if (right ? el.nextElementSibling : el.previousElementSibling)
      to = right ? el.nextElementSibling : el.previousElementSibling;
    else if (right && offset < maxOffset()) to = pageTo(1, row.dataset.id, winEnd());
    else if (!right && offset > 0) to = pageTo(-1, row.dataset.id, winStart() - 1);
    else if (!right) to = row.querySelector("[data-ui=channel]");
  } else if (["ArrowUp", "ArrowDown", "PageUp", "PageDown"].includes(k)) {
    const rows = visible(),
      i = rows.indexOf(row),
      up = k === "ArrowUp" || k === "PageUp",
      j = i + (up ? -1 : 1) * (k.startsWith("Page") ? 8 : 1);
    if (up && i === 0) to = els.input;
    else {
      const next = rows[Math.min(rows.length - 1, Math.max(0, j))];
      if (next !== row) to = block ? blockAt(next, anchor(el)) : next.querySelector("[data-ui=channel]");
    }
  } else return;
  e.preventDefault();
  e.stopPropagation();
  if (!to) return;
  to.focus({ preventScroll: true });
  to.scrollIntoView({ block: "nearest" });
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
  paintInfo();
}
const visible = () => items.filter((it) => !it.row.hidden).map((it) => it.row);
// The row's channel button: the row itself in the card views, its first cell in the Guide grid.
const channelButton = (row) => (row.dataset.ui === "channel" ? row : row.querySelector("[data-ui=channel]"));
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
  if (a.dataset.ui === "guide-block") return { block: { id: a.closest("[data-ui=guide-row]").dataset.id, t: cellOf.get(a).cell.start } };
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
  if (key?.block) {
    // The same channel at the same time; a channel that left the grid hands focus to the filter.
    const row = rowOf(key.block.id);
    (row && !row.hidden ? blockAt(row, key.block.t) : els.input)?.focus({ preventScroll: true });
    return;
  }
  let el = key && $("live").querySelector(key.sel);
  // An axis button that just disabled or vanished (Later at the end, Now at 0) hands focus to a live neighbour.
  if (key?.axis && (!el || el.disabled || el.hidden))
    el = $("live").querySelector(".axis button:not([disabled]):not([hidden])");
  if (!el) return;
  el.focus({ preventScroll: true });
  if (key.from != null && el.setSelectionRange) el.setSelectionRange(key.from, key.to);
}

// ---- time axis ----
// "+1h 30m" ahead of now.
const ahead = (min) => "+" + [min >= 60 ? Math.floor(min / 60) + "h" : "", min % 60 ? (min % 60) + "m" : ""].filter(Boolean).join(" ");
function axis() {
  const t0 = winStart();
  const step = (dir) => {
    offset = Math.min(maxOffset(), Math.max(0, offset + dir));
    paintTime();
  };
  const btn = (label, glyph, dir, disabled) => {
    const b = h("button", { type: "button", class: "ax-btn glass fx", "aria-label": label, title: label, disabled }, icon(glyph));
    b.addEventListener("click", () => step(dir));
    return b;
  };
  // The buttons move an hour; the arrow keys page half an hour at the grid's edges.
  const back = btn("Earlier", "minus", -2, offset === 0);
  const fwd = btn("Later", "plus", 2, offset >= maxOffset());
  const nowBtn = h("button", { type: "button", class: "ax-now glass fx", hidden: offset === 0, title: "Now", "aria-label": "Now", data: { ui: "live-now" } }, icon("live"), h("span", { class: "ax-label", text: "Now" }));
  nowBtn.addEventListener("click", () => ((offset = 0), paintTime()));
  return h(
    "div",
    { class: "axis", data: { ui: "live-axis" } },
    h(
      "div",
      { class: "corner" },
      h("span", { class: "now-tag" + (offset ? " off" : "") }, h("i", {}), offset ? ahead(offset * 30) : "NOW"),
      h("span", { class: "shift" }, back, fwd, nowBtn),
    ),
    h("div", { class: "ticks" }, ...Array.from({ length: slots() }, (_, i) => h("span", { text: clock(t0 + i * SLOT) }))),
  );
}
function paintTime() {
  keepFocus(paintTimeNow);
}
function paintTimeNow() {
  const tl = els.body.querySelector(".tl");
  if (!tl) return;
  offset = Math.min(offset, Math.max(0, maxOffset()));
  const t0 = winStart(),
    pct = ((Date.now() - t0) / (winEnd() - t0)) * 100;
  tl.style.setProperty("--now", pct.toFixed(2));
  tl.style.setProperty("--slots", slots());
  tl.toggleAttribute("data-past", pct < 0 || pct > 100);
  tl.querySelector(".axis").replaceWith(axis());
  for (const it of items) fill(it);
  paintInfo();
}

// ---- body ----
function renderBody() {
  keepFocus(renderRows);
}
function renderRows() {
  const m = mode();
  items = channels.map((c) => {
    const row = m === "timeline" ? gridRow(c) : cardRow(c);
    if (m !== "timeline") on(row, open(c));
    const it = { c, row, text: "" };
    fill(it);
    return it;
  });
  // The Guide grid moves focus itself (gridKeys); the card views use the shared D-pad list.
  const list = h("div", { class: "guide-list", data: m === "timeline" ? {} : { group: "v" } }, items.map((it) => it.row));
  const top = h("div", { class: "guide-top" }, previewBox(), h("div", { class: "guide-info", data: { ui: "guide-info" } }));
  const head = h("div", { class: "guide-head" }, top, axis());
  // A playing preview's video moves into the new head in the same task, so a rebuild keeps it playing.
  els.body.replaceChildren(h("div", { class: "tl", data: { view: m } }, m === "timeline" ? head : null, list));
  els.body.dataset.view = $("live").dataset.view = m;
  if (m !== "timeline") stopPreview();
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
    // The minute tick repaints and refetches what is airing; the 6 h guide reloads every 5 minutes.
    const due = Date.now() - guideAt >= GUIDE_EVERY;
    const [airing, next] = await Promise.all([
      api("/LiveTv/Programs?IsAiring=true"),
      due ? guideWindow().catch(() => null) : null,
    ]);
    index(airing.Items, next || [...sched.values()].flat());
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
      // Enter tunes the first match; Down enters the list, on the Guide grid at the block on now.
      if (e.key === "Enter") channelButton(first).click();
      else (first.dataset.ui === "guide-row" ? blockAt(first, nowIn()) : first).focus();
    }
  });
  return h("div", { class: "live-filter" }, icon("search"), input, clear);
}
// Up from the first row returns to the filter; Page keys jump a screenful. Up and Down are `arrows` in ui.js.
function listKeys(e) {
  if (e.target.closest?.("[data-ui=guide-row]")) return gridKeys(e);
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
// Four or six slots: the window changes length, so the grid repaints.
roomy.addEventListener("change", () => els.body?.isConnected && mode() === "timeline" && paintTime());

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
  offset = 0;
  info = null;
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
  delete $("live").dataset.view;
  $("live").replaceChildren(
    head,
    ...(channels.length ? [bar, els.body, els.none] : [empty]),
  );
  if (!channels.length) stopPreview();
  if (channels.length) {
    els.body.addEventListener("keydown", listKeys);
    // Focus and hover both show their programme above the grid.
    for (const type of ["focusin", "pointerover"])
      els.body.addEventListener(type, (e) => {
        const el = e.target.closest?.("[data-ui=guide-block], [data-ui=guide-row] [data-ui=channel]");
        if (el) showInfo(el);
      });
    renderBody();
  }
  clearInterval(timer);
  timer = setInterval(() => !$("live").hidden && refresh(), 60000);
}
