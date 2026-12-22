// Pure Home and guide rules, no DOM. They match the Apple clients' HomeComposer and GuideGrid, so every
// client composes the same rows from the same data on the same day.

// ---- Home ----
// The local date, "2026-12-21". It seeds every daily order.
export const dayKey = (d = new Date()) =>
  d.getFullYear() + "-" + String(d.getMonth() + 1).padStart(2, "0") + "-" + String(d.getDate()).padStart(2, "0");

// Fisher-Yates driven by SplitMix64, seeded with the FNV-1a hash of the seed's UTF-8 bytes. BigInt keeps the
// 64-bit arithmetic exact, so the order matches HomeComposer.seededShuffle item for item.
const M64 = (1n << 64n) - 1n;
export function shuffle(list, seed) {
  let s = 0xcbf29ce484222325n;
  for (const b of new TextEncoder().encode(seed)) s = ((s ^ BigInt(b)) * 0x100000001b3n) & M64;
  const out = [...list];
  for (let i = out.length - 1; i > 0; i--) {
    s = (s + 0x9e3779b97f4a7c15n) & M64;
    let z = s;
    z = ((z ^ (z >> 30n)) * 0xbf58476d1ce4e5b9n) & M64;
    z = ((z ^ (z >> 27n)) * 0x94d049bb133111ebn) & M64;
    const j = Number((z ^ (z >> 31n)) % BigInt(i + 1));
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

// One shelf per genre with at least `minimum` titles, sorted by name. The source is sorted by Id first
// (plain code-unit order), because a random sample arrives in a new order on every fetch. Each shelf is
// then shuffled with the seed "<day>|<genre>". A title already in `featured` or in the first `lead` cards
// of an earlier shelf moves behind the titles not yet shown, so stacked shelves never open on the same
// cards. Every title stays in each of its genres.
export function genreShelves(items, day, featured = [], lead = 6, minimum = 3) {
  const buckets = new Map();
  const byId = [...items].sort((a, b) => (a.Id < b.Id ? -1 : a.Id > b.Id ? 1 : 0));
  for (const item of byId)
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
      const mixed = shuffle(list, day + "|" + title);
      const ordered = [...mixed.filter((i) => !shown.has(i.Id)), ...mixed.filter((i) => shown.has(i.Id))];
      for (const i of ordered.slice(0, lead)) shown.add(i.Id);
      return { title, items: ordered };
    });
}

// ---- Live TV guide grid ----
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
