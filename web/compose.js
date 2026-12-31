// Pure Home and guide rules, no DOM. They match the Apple clients' HomeComposer and GuideGrid, so every
// client composes the same rows from the same data on the same day.

// ---- Home ----
// The local date, "2026-12-21". It seeds every daily order.
export const dayKey = (d = new Date()) =>
  d.getFullYear() + "-" + String(d.getMonth() + 1).padStart(2, "0") + "-" + String(d.getDate()).padStart(2, "0");

// FNV-1a 64 over the key's UTF-8 bytes, and SplitMix64 steps from there. BigInt keeps the 64-bit arithmetic
// exact, so the numbers match HomeComposer (Swift), Android TV and the server's `SortBy=Random&Seed=`.
const M64 = (1n << 64n) - 1n;
const utf8 = new TextEncoder();
function fnv(key) {
  let s = 0xcbf29ce484222325n;
  for (const b of utf8.encode(key)) s = ((s ^ BigInt(b)) * 0x100000001b3n) & M64;
  return s;
}
// One SplitMix64 step: the next state and its output.
function step(s) {
  s = (s + 0x9e3779b97f4a7c15n) & M64;
  let z = ((s ^ (s >> 30n)) * 0xbf58476d1ce4e5b9n) & M64;
  z = ((z ^ (z >> 27n)) * 0x94d049bb133111ebn) & M64;
  return [s, z ^ (z >> 31n)];
}
// A stable 64-bit rank for `key`: one SplitMix64 step from its FNV-1a hash.
export const rank = (key) => step(fnv(key))[1];

// Fisher-Yates seeded the same way, item for item HomeComposer.seededShuffle. The hero uses it.
export function shuffle(list, seed) {
  let s = fnv(seed),
    z;
  const out = [...list];
  for (let i = out.length - 1; i > 0; i--) {
    [s, z] = step(s);
    const j = Number(z % BigInt(i + 1));
    [out[i], out[j]] = [out[j], out[i]];
  }
  return out;
}

// Movies and Series that have a backdrop, shuffled by the day. The newest addition opens the carousel
// and the second newest sits fourth, so a fresh title is never buried; the rest is the shuffle.
export function pickFeatured(pool, recent, seed, size = 6) {
  const shuffled = shuffle(pool, seed);
  const ids = new Set(pool.map((i) => i.Id));
  const fresh = recent.filter((i) => ids.has(i.Id));
  const order = [fresh[0], shuffled[0], shuffled[1], fresh[1], shuffled[2], ...shuffled.slice(3)];
  const seen = new Set();
  return order.filter((i) => i && !seen.has(i.Id) && seen.add(i.Id)).slice(0, size);
}

// Folders are never titles, except a series.
export const titles = (items) => items.filter((i) => !i.IsFolder || i.Type === "Series");

const cmp = (a, b) => (a < b ? -1 : a > b ? 1 : 0);
// One shelf per genre with at least `minimum` titles, sorted by name. A shelf orders its titles by
// rank("<day>|<genre>|<Id>"), ties by Id: the order holds all day whatever order the titles arrive in, and
// a new title takes its own spot without moving the others. A title already in `featured` or in the first
// `lead` cards of an earlier shelf moves behind the titles not yet shown, so stacked shelves never open on
// the same cards. Every title stays in each of its genres.
export function genreShelves(items, day, featured = [], lead = 6, minimum = 3) {
  const buckets = new Map();
  for (const item of items)
    for (const genre of item.Genres || []) {
      if (!genre) continue;
      if (!buckets.has(genre)) buckets.set(genre, []);
      buckets.get(genre).push(item);
    }
  const shown = new Set(featured.map((i) => i.Id));
  return [...buckets]
    .filter(([, list]) => list.length >= minimum)
    .sort(([a], [b]) => a.localeCompare(b, undefined, { sensitivity: "accent" }))
    .map(([title, list]) => {
      const mixed = list
        .map((i) => [rank(day + "|" + title + "|" + i.Id), i])
        .sort(([a, x], [b, y]) => cmp(a, b) || cmp(x.Id, y.Id))
        .map(([, i]) => i);
      const ordered = [...mixed.filter((i) => !shown.has(i.Id)), ...mixed.filter((i) => shown.has(i.Id))];
      for (const i of ordered.slice(0, lead)) shown.add(i.Id);
      return { title, items: ordered };
    });
}

// ---- Live TV guide grid ----
// Keep the first match when the provider lists overlapping programmes.
export function airingByChannel(programs) {
  const by = new Map();
  for (const p of programs) if (!by.has(p.ChannelId)) by.set(p.ChannelId, p);
  return by;
}

export const SLOT = 30 * 60e3;
// The half hour at or before `t` (ms).
export const slotStart = (t) => Math.floor(t / SLOT) * SLOT;

// One row per channel in the given order. Programmes are clipped to [start, end); an overlap is cut at the
// earlier programme's end; a hole becomes a gap cell (`program: null`). Every row covers the whole window.
export function gridRows(channels, programs, start, end) {
  const by = new Map();
  for (const p of programs) {
    const s = Date.parse(p.StartDate),
      e = Date.parse(p.EndDate);
    if (!p.ChannelId || !(e > start && s < end && e > s)) continue;
    if (!by.has(p.ChannelId)) by.set(p.ChannelId, []);
    by.get(p.ChannelId).push({ p, s, e });
  }
  return channels.map((channel) => {
    const timed = (by.get(channel.Id) || []).sort((a, b) => a.s - b.s || a.e - b.e);
    const cells = [];
    let cursor = start;
    const gap = (stop) => {
      if (stop <= cursor) return;
      cells.push({ id: channel.Id + "|gap|" + cursor, program: null, start: cursor, end: stop, continued: false });
      cursor = stop;
    };
    for (const { p, s: from, e: to } of timed) {
      const s = Math.max(from, cursor),
        e = Math.min(to, end);
      if (e <= s) continue;
      gap(s);
      cells.push({ id: channel.Id + "|" + p.Id + "|" + s, program: p, start: s, end: e, continued: from < s });
      cursor = e;
    }
    gap(end);
    return { channel, cells };
  });
}

// The cell that covers `t`, else the last cell.
export const cellAt = (row, t) => row.cells.find((c) => c.start <= t && t < c.end) || row.cells.at(-1);

// On now at `t`: a programme whose real start and end (not the clipped ones) span `t`.
export const isAiring = (cell, t) =>
  !!cell.program && Date.parse(cell.program.StartDate) <= t && t < Date.parse(cell.program.EndDate);

// "ESPN" for "US: ESPN". Drops a leading two- or three-letter country tag followed by ":" or "|".
export function displayName(name) {
  const trimmed = String(name ?? "").trim();
  const rest = trimmed.replace(/^[A-Z]{2,3}\s*[:|]\s*/, "");
  return rest || trimmed;
}

// ---- Playback ----
// The episode after `current` in series order (season, then episode), or undefined at the end. Matches
// Android TV's nextEpisode and the Apple clients' EpisodeOrder.
export function nextEpisode(episodes, current) {
  const order = episodes
    .filter((e) => e.Type === "Episode")
    .sort((a, b) => (a.ParentIndexNumber ?? 0) - (b.ParentIndexNumber ?? 0) || (a.IndexNumber ?? 0) - (b.IndexNumber ?? 0));
  const i = order.findIndex((e) => e.Id === current.Id);
  return i < 0 ? undefined : order[i + 1];
}
// "Are you still watching?" replaces the autoplay countdown once 3 episodes ended, or 90 minutes went by,
// with no input since the viewer last pressed a key, clicked or started a title. Same limits on every client.
export const STILL_WATCHING = { episodes: 3, idleMs: 90 * 60e3 };
export const askStillWatching = (enabled, episodes, idleMs) =>
  enabled && (episodes >= STILL_WATCHING.episodes || idleMs >= STILL_WATCHING.idleMs);
