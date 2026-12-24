// Shared UI helpers: DOM builder, glyphs, artwork, formatting, press physics, tilt and D-pad focus.
const reduced = matchMedia("(prefers-reduced-motion: reduce)");
export const motionOK = () => !reduced.matches;

export function h(tag, props = {}, ...kids) {
  const el = document.createElement(tag);
  for (const [k, v] of Object.entries(props || {})) {
    // aria-* states are strings: "false" is meaningful for aria-pressed / aria-checked / aria-selected.
    const aria = k.startsWith("aria-");
    if (v == null || (v === false && !aria)) continue;
    if (k === "class") el.className = v;
    else if (k === "text") el.textContent = v;
    else if (k === "data") Object.assign(el.dataset, v);
    else if (k.startsWith("on")) el.addEventListener(k.slice(2), v);
    else el.setAttribute(k, v === true && !aria ? "" : String(v));
  }
  el.append(...kids.flat().filter((x) => x != null && x !== false));
  return el;
}

const PATHS = {
  play: '<path class="fill" d="M8 5.2v13.6a1 1 0 0 0 1.5.86l11-6.8a1 1 0 0 0 0-1.72l-11-6.8A1 1 0 0 0 8 5.2z"/>',
  pause: '<path class="fill" d="M7 5h3.2v14H7zM13.8 5H17v14h-3.2z"/>',
  plus: '<path d="M12 5v14M5 12h14"/>',
  check: '<path d="m5 12.5 4.5 4.5L19 7.5"/>',
  heart:
    '<path d="M12 20s-7-4.4-7-10a4 4 0 0 1 7-2.5A4 4 0 0 1 19 10c0 5.6-7 10-7 10z"/>',
  volume:
    '<path class="fill" d="M4 9.5h3.5L12 5.5v13l-4.5-4H4z"/><path d="M15.5 9a4 4 0 0 1 0 6M18 6.5a7.5 7.5 0 0 1 0 11"/>',
  muted:
    '<path class="fill" d="M4 9.5h3.5L12 5.5v13l-4.5-4H4z"/><path d="m16 9.5 5 5m0-5-5 5"/>',
  tv: '<rect x="3" y="4.5" width="18" height="12.5" rx="2.6"/><path d="M8.5 21h7M12 17v4"/>',
  phone: '<rect x="7" y="2.8" width="10" height="18.4" rx="2.6"/><path d="M10.5 18h3"/>',
  globe:
    '<circle cx="12" cy="12" r="8.5"/><path d="M3.5 12h17M12 3.5c2.6 2.4 3.8 5.2 3.8 8.5s-1.2 6.1-3.8 8.5c-2.6-2.4-3.8-5.2-3.8-8.5s1.2-6.1 3.8-8.5z"/>',
  copy: '<rect x="9" y="9" width="11" height="11" rx="2.6"/><path d="M5 15.5V7a3 3 0 0 1 3-3h8.5"/>',
  share:
    '<path d="M12 15V3.8m0 0L8 7.8m4-4 4 4M5 11.5v6.2A2.3 2.3 0 0 0 7.3 20h9.4a2.3 2.3 0 0 0 2.3-2.3v-6.2"/>',
  alert: '<circle cx="12" cy="12" r="9"/><path d="M12 7.5v5.5M12 16.4v.1"/>',
  chevron: '<path d="m9 5 7 7-7 7"/>',
  back: '<path d="m15 5-7 7 7 7"/>',
  next: '<path d="M5 12h14m-6-6 6 6-6 6"/>',
  x: '<path d="m6 6 12 12M18 6 6 18"/>',
  info: '<circle cx="12" cy="12" r="9"/><path d="M12 11v5.5M12 7.6v.1"/>',
  passkey:
    '<circle cx="9" cy="8" r="4"/><path d="M2 21v-1.5A5.5 5.5 0 0 1 7.5 14h3M17 11v10m0-2h3m-3-3h2.5"/><circle cx="17" cy="9" r="2.5"/>',
  key: '<circle cx="8" cy="15.5" r="4"/><path d="m11 12.5 8.5-8.5M16 7l3 3M14 9l2 2"/>',
  logout: '<path d="M10 4.5H6.5a2 2 0 0 0-2 2v11a2 2 0 0 0 2 2H10M14.5 8l4 4-4 4M18.5 12H9.5"/>',
  user: '<circle cx="12" cy="8" r="4"/><path d="M4 21a8 8 0 0 1 16 0"/>',
  userplus:
    '<circle cx="10" cy="8" r="4"/><path d="M3 21a7 7 0 0 1 12.5-4.3M19 14v6m-3-3h6"/>',
  film: '<rect x="3.5" y="4.5" width="17" height="15" rx="2.6"/><path d="M8 4.5v15M16 4.5v15M3.5 9.5H8M3.5 14.5H8M16 9.5h4.5M16 14.5h4.5"/>',
  live: '<circle cx="12" cy="12" r="2"/><path d="M7.8 7.8a6 6 0 0 0 0 8.4M16.2 7.8a6 6 0 0 1 0 8.4M4.9 4.9a10 10 0 0 0 0 14.2M19.1 4.9a10 10 0 0 1 0 14.2"/>',
  refresh:
    '<path d="M19.5 12a7.5 7.5 0 1 1-2.2-5.3M19.5 4.5v4.2h-4.2"/>',
  pulse: '<path d="M3 12h4l2.5-6 4 12 2.5-6H21"/>',
  trash:
    '<path d="M4.5 7h15M9.5 7V4.8a1 1 0 0 1 1-1h3a1 1 0 0 1 1 1V7M6.5 7l.8 12a2 2 0 0 0 2 1.9h5.4a2 2 0 0 0 2-1.9l.8-12M10 11v6M14 11v6"/>',
  ban: '<circle cx="12" cy="12" r="8.5"/><path d="m6 6 12 12"/>',
  captions:
    '<rect x="3" y="5" width="18" height="14" rx="3"/><path d="M10 10.5a2 2 0 1 0 0 3M16 10.5a2 2 0 1 0 0 3"/>',
  captionsoff:
    '<rect x="3" y="5" width="18" height="14" rx="3"/><path d="M10 10.5a2 2 0 1 0 0 3M16 10.5a2 2 0 1 0 0 3M5.5 19 18.5 5"/>',
  layers:
    '<path d="m12 4 8.5 4.5L12 13 3.5 8.5z"/><path d="m3.5 12.5 8.5 4.5 8.5-4.5M3.5 16.5l8.5 4.5 8.5-4.5"/>',
  devices:
    '<rect x="3" y="5" width="13" height="10" rx="2"/><path d="M7 19h5M9.5 15v4"/><rect x="18" y="9" width="3.5" height="10" rx="1.2"/>',
  search: '<circle cx="11" cy="11" r="6.5"/><path d="m16 16 4.5 4.5"/>',
  clock: '<circle cx="12" cy="12" r="8.5"/><path d="M12 7.5V12l3 2"/>',
  sortaz:
    '<path d="M5 6.5h8M5 12h5.5M5 17.5h3M17.5 6v12m0 0-2.8-2.8M17.5 18l2.8-2.8"/>',
  hash: '<path d="M9.5 4 8 20M16 4l-1.5 16M4.5 9h15.5M4 15h15.5"/>',
  chevrons: '<path d="m6.5 6.5 5.5 5.5 5.5-5.5M6.5 12.5l5.5 5.5 5.5-5.5"/>',
  up: '<path d="m6 15 6-6 6 6"/>',
  down: '<path d="m6 9 6 6 6-6"/>',
  recall: '<path d="M7 8h10.5a3 3 0 0 1 0 6H6.5M9.5 4.5 6 8l3.5 3.5M14.5 12.5 18 16l-3.5 3.5"/>',
  guide: '<rect x="3.5" y="4.5" width="17" height="15" rx="2.6"/><path d="M8 9.5h8M8 14.5h5"/>',
  minus: '<path d="M5 12h14"/>',
  fold: '<rect x="4" y="3.5" width="16" height="7.5" rx="2.4"/><rect x="4" y="13" width="16" height="7.5" rx="2.4"/>',
  grid: '<rect x="4" y="4" width="7" height="7" rx="2"/><rect x="13" y="4" width="7" height="7" rx="2"/><rect x="4" y="13" width="7" height="7" rx="2"/><rect x="13" y="13" width="7" height="7" rx="2"/>',
};
// Constant, static paths only: `name` selects a literal above and never reaches innerHTML itself.
const ICONS = Object.create(null);
export function icon(name) {
  let node = ICONS[name];
  if (!node) {
    const t = document.createElement("template");
    t.innerHTML = `<svg viewBox="0 0 24 24" aria-hidden="true">${PATHS[name] ?? ""}</svg>`;
    node = ICONS[name] = t.content.firstChild;
  }
  return node.cloneNode(true);
}
// Percent of a programme that has aired (0-100).
export const elapsed = (p) => {
  const start = Date.parse(p.StartDate),
    end = Date.parse(p.EndDate);
  return end > start ? Math.min(100, Math.max(0, ((Date.now() - start) / (end - start)) * 100)) : 0;
};
// "38m left" / "1h 5m left" for an airing programme; empty once it is over.
export const timeLeft = (p) => {
  const m = Math.ceil((Date.parse(p.EndDate) - Date.now()) / 60000);
  return m > 0 ? (m >= 60 ? Math.floor(m / 60) + "h" + (m % 60 ? " " + (m % 60) + "m" : "") : m + "m") + " left" : "";
};
// Lower-case text a channel filter matches: name, number, then the airing and next programme.
export const channelText = (c, now, next) =>
  [c.Name, c.Number, now?.Name, next?.Name].filter(Boolean).join("\n").toLowerCase();
// A channel logo, or a channel-number badge when there is no logo or it fails to load. `?tag=` hits the
// server's immutable image cache; PNG keeps the transparent network bugs.
export function channelLogo(c, cls = "logo", { ui = "channel-logo", lazy = false } = {}) {
  const span = h("span", { class: cls, data: { ui } });
  const number = () => {
    span.classList.add("badge");
    span.replaceChildren(String(c.Number ?? ""));
  };
  const tag = c.ImageTags?.Primary;
  if (!tag) number();
  else
    span.append(
      h("img", {
        alt: "",
        loading: lazy ? "lazy" : null,
        src: "/Items/" + c.Id + "/Images/Primary?maxHeight=80&format=png&tag=" + encodeURIComponent(tag),
        onerror: number,
      }),
    );
  return span;
}
// Static markup names its glyph with data-icon="name"; the module runs after the document is parsed.
for (const el of document.querySelectorAll("[data-icon]"))
  el.prepend(icon(el.dataset.icon));

// ---- formatting ----
export function runtime(ticks) {
  const min = ticks > 0 ? Math.max(1, Math.round(ticks / 6e8)) : 0;
  if (!min) return "";
  return min >= 60
    ? Math.floor(min / 60) + " h" + (min % 60 ? " " + (min % 60) + " min" : "")
    : min + " min";
}
export function metaLine(item, extra = []) {
  const parts = [
    item.ProductionYear,
    item.OfficialRating,
    runtime(item.RunTimeTicks),
    ...extra,
  ];
  const genres = (item.Genres || []).slice(0, 3).join(", ");
  return [...parts, genres].filter(Boolean).join(" · ");
}
export const percent = (item) => {
  const d = item.RunTimeTicks,
    p = item.UserData?.PlaybackPositionTicks || 0;
  return d && p ? Math.min(100, (p / d) * 100) : 0;
};

// ---- artwork ----
// The server keeps transparent art as PNG. Logos show at most 120px tall, so 240 covers 2x screens.
export const imageUrl = (id, kind, w, tag) =>
  "/Items/" +
  id +
  "/Images/" +
  kind +
  "?maxWidth=" +
  w +
  (kind === "Logo" ? "&maxHeight=240" : "") +
  "&format=jpg" +
  (tag ? "&tag=" + tag : "");
// Widths follow the viewport: phones fetch small files, a TV-sized screen gets the full backdrop.
export const heroWidth = () => (innerWidth < 768 ? 780 : innerWidth < 1600 ? 1440 : 1920);
export const posterWidth = () => (innerWidth < 768 ? 280 : 480);
export const wideWidth = () => (innerWidth < 768 ? 480 : 640);
export const THUMB_WIDTH = 320;

// ---- BlurHash ----
// Pure-JS decoder (https://blurha.sh): a ~30-character hash becomes a small blurred placeholder that
// paints before the JPEG arrives. Bad or missing hashes decode to null and the tile stays as it was.
const B83 = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz#$%*+,-.:;=?@[]^_{|}~";
const b83 = (s, a, b) => {
  let n = 0;
  for (let i = a; i < b; i++) n = n * 83 + B83.indexOf(s[i]);
  return n;
};
const lin = (v) => ((v /= 255) <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4);
const srgb = (v) => {
  v = Math.max(0, Math.min(1, v));
  return Math.round((v <= 0.0031308 ? v * 12.92 : 1.055 * v ** (1 / 2.4) - 0.055) * 255);
};
const spow = (v, e) => Math.sign(v) * Math.abs(v) ** e;
export function blurPixels(hash, w, h) {
  if (typeof hash !== "string" || hash.length < 6 || [...hash].some((c) => !B83.includes(c))) return null;
  const size = b83(hash, 0, 1),
    nx = (size % 9) + 1,
    ny = Math.floor(size / 9) + 1;
  if (hash.length !== 4 + 2 * nx * ny) return null;
  const max = (b83(hash, 1, 2) + 1) / 166;
  const colors = Array.from({ length: nx * ny }, (_, i) => {
    if (!i) {
      const v = b83(hash, 2, 6);
      return [lin(v >> 16), lin((v >> 8) & 255), lin(v & 255)];
    }
    const v = b83(hash, 4 + i * 2, 6 + i * 2);
    return [Math.floor(v / 361), Math.floor(v / 19) % 19, v % 19].map((q) => spow((q - 9) / 9, 2) * max);
  });
  const cosX = new Float64Array(w * nx);
  for (let x = 0; x < w; x++)
    for (let i = 0; i < nx; i++) cosX[x * nx + i] = Math.cos((Math.PI * x * i) / w);
  const cosY = new Float64Array(h * ny);
  for (let y = 0; y < h; y++)
    for (let j = 0; j < ny; j++) cosY[y * ny + j] = Math.cos((Math.PI * y * j) / h);
  const px = new Uint8ClampedArray(w * h * 4);
  for (let y = 0; y < h; y++) {
    const yOff = y * ny;
    for (let x = 0; x < w; x++) {
      const xOff = x * nx;
      let r = 0, g = 0, b = 0;
      for (let j = 0; j < ny; j++) {
        const cy = cosY[yOff + j];
        const jOff = j * nx;
        for (let i = 0; i < nx; i++) {
          const k = cosX[xOff + i] * cy;
          const c = colors[i + jOff];
          r += c[0] * k;
          g += c[1] * k;
          b += c[2] * k;
        }
      }
      const o = (y * w + x) * 4;
      px[o] = srgb(r);
      px[o + 1] = srgb(g);
      px[o + 2] = srgb(b);
      px[o + 3] = 255;
    }
  }
  return px;
}
export const blurFor = (item, kind, tag) => item?.ImageBlurHashes?.[kind]?.[tag];
const blurCache = new Map();
function cachedBlurPixels(hash, w, h) {
  if (typeof hash !== "string") return null;
  const key = w + "x" + h + ":" + hash;
  if (blurCache.has(key)) return blurCache.get(key);
  const px = blurPixels(hash, w, h);
  if (blurCache.size >= 512) blurCache.delete(blurCache.keys().next().value);
  blurCache.set(key, px);
  return px;
}
// Draws the hash into a tiny <canvas> that the stylesheet scales up (`wide` picks 20×12 over 16×16).
// A canvas needs no URL, so the `default-src 'self'` CSP that blocks `data:` images does not apply.
// Returns false, and adds nothing, when the hash is missing or malformed.
export function paintBlur(el, hash, wide = false) {
  el.querySelector(":scope > canvas.blur")?.remove();
  const [w, h] = wide ? [20, 12] : [16, 16];
  try {
    const px = cachedBlurPixels(hash, w, h);
    if (!px) return false;
    const canvas = Object.assign(document.createElement("canvas"), { width: w, height: h, className: "blur" });
    canvas.setAttribute("aria-hidden", "true");
    canvas.getContext("2d").putImageData(new ImageData(px, w, h), 0, 0);
    el.prepend(canvas);
    return true;
  } catch {
    return false;
  }
}
const pendingBlur = new WeakMap();
const blurObserver =
  typeof IntersectionObserver === "function"
    ? new IntersectionObserver(
        (entries) => {
          for (const entry of entries) {
            if (!entry.isIntersecting) continue;
            const el = entry.target;
            blurObserver.unobserve(el);
            const job = pendingBlur.get(el);
            if (!job) continue;
            pendingBlur.delete(el);
            if (!el.isConnected || (job.img.complete && job.img.naturalWidth)) continue;
            if (paintBlur(el, job.hash, job.wide)) {
              el.classList.add("blurred");
              if (job.img.complete && job.img.naturalWidth) job.img.classList.add("loaded");
            }
          }
        },
        { rootMargin: "200px" },
      )
    : null;

// First available kind for the item. Episodes fall back to their series artwork.
export function pick(item, kinds) {
  for (const k of kinds)
    if (item.ImageTags?.[k])
      return { id: item.Id, kind: k, tag: item.ImageTags[k] };
  // Only ask for artwork the server advertises: a series without a backdrop would answer 404.
  if (kinds.includes("Backdrop") && item.BackdropImageTags?.length)
    return { id: item.Id, kind: "Backdrop", tag: item.BackdropImageTags[0] };
  const parent = item.ParentBackdropImageTags?.[0];
  const parentId = item.ParentBackdropItemId || item.SeriesId;
  if (item.Type === "Episode" && parent && parentId && kinds.some((k) => k !== "Primary"))
    return { id: parentId, kind: "Backdrop", tag: parent };
  return null;
}
// An <img> that swaps itself for a lettered tile when the artwork is missing or broken.
// `eager` is for artwork near the fold (Up Next); the rest loads lazily. With a BlurHash the tile
// shows the blurred picture at once and the JPEG fades in over it.
export function art(item, kinds, width, className = "art", eager = false) {
  const wrap = h("span", { class: className, data: { ui: "card-art" } });
  const src = pick(item, kinds);
  const tile = () => {
    pendingBlur.delete(wrap);
    blurObserver?.unobserve(wrap);
    wrap.classList.remove("blurred");
    wrap.replaceChildren(h("b", { text: (item.Name || "?").slice(0, 1) }));
  };
  if (!src) tile();
  else {
    const img = h("img", {
      alt: "",
      loading: eager ? "eager" : "lazy",
      decoding: "async",
      src: imageUrl(src.id, src.kind, width, src.tag),
    });
    img.addEventListener("error", tile, { once: true });
    const hash = blurFor(item, src.kind, src.tag);
    if (hash) {
      const ready = () => {
        pendingBlur.delete(wrap);
        blurObserver?.unobserve(wrap);
        img.classList.add("loaded");
      };
      img.addEventListener("load", ready, { once: true });
      if (eager || !blurObserver) {
        if (paintBlur(wrap, hash, src.kind !== "Primary")) {
          wrap.classList.add("blurred");
          if (img.complete && img.naturalWidth) ready();
        }
      } else if (!(img.complete && img.naturalWidth)) {
        pendingBlur.set(wrap, { hash, wide: src.kind !== "Primary", img });
        blurObserver.observe(wrap);
      }
    }
    wrap.append(img);
  }
  return wrap;
}

// ---- press physics ----
// Pointerdown compresses (data-down); pointerup releases through a damped spring (data-spring).
// The compressed state survives the pointer leaving the element until it is released.
let held = null;
function press(el) {
  if (held && held !== el) release();
  clearTimeout(el._spring);
  el.removeAttribute("data-spring");
  el.setAttribute("data-down", "");
  held = el;
}
function release() {
  const el = held;
  if (!el) return;
  held = null;
  el.removeAttribute("data-down");
  el.setAttribute("data-spring", "");
  el._spring = setTimeout(() => el.removeAttribute("data-spring"), 480);
}
let tiltCard = null,
  tiltRect = null,
  tiltFrame = 0,
  tiltX = 0,
  tiltY = 0;
function clearTiltRect() {
  tiltRect = null;
}
function clearCardTilt(card) {
  if (!card) return;
  delete card.dataset.tilting;
  for (const p of ["--rx", "--ry", "--px", "--py"])
    card.style.removeProperty(p);
}
function resetTilt() {
  if (tiltFrame) (cancelAnimationFrame(tiltFrame), (tiltFrame = 0));
  clearCardTilt(tiltCard);
  tiltCard = null;
  tiltRect = null;
}
function applyTilt() {
  tiltFrame = 0;
  if (!tiltCard || !tiltCard.isConnected) {
    tiltCard = null;
    tiltRect = null;
    return;
  }
  const r = (tiltRect ||= tiltCard.getBoundingClientRect());
  if (!r.width || !r.height) return;
  const x = (tiltX - r.left) / r.width - 0.5,
    y = (tiltY - r.top) / r.height - 0.5;
  tiltCard.dataset.tilting = "";
  tiltCard.style.setProperty("--ry", (x * 12).toFixed(2) + "deg");
  tiltCard.style.setProperty("--rx", (-y * 12).toFixed(2) + "deg");
  tiltCard.style.setProperty("--px", (-x * 2).toFixed(2) + "%");
  tiltCard.style.setProperty("--py", (-y * 2).toFixed(2) + "%");
}
function tilt(e) {
  if (e.pointerType !== "mouse" || !motionOK()) return;
  const card = e.target.closest?.(".card");
  if (!card) return;
  if (card !== tiltCard) {
    clearCardTilt(tiltCard);
    tiltCard = card;
    tiltRect = null;
  }
  tiltX = e.clientX;
  tiltY = e.clientY;
  if (!tiltFrame) tiltFrame = requestAnimationFrame(applyTilt);
}
function untilt(e) {
  const card = e.target.closest?.(".card");
  if (!card || card.contains(e.relatedTarget)) return;
  if (card === tiltCard) {
    if (tiltFrame) (cancelAnimationFrame(tiltFrame), (tiltFrame = 0));
    tiltCard = null;
    tiltRect = null;
  }
  clearCardTilt(card);
}

// ---- D-pad / arrow focus between rails and lists ----
function items(group) {
  return [...group.querySelectorAll("button, a[href], [role=option], [data-ui=search-input]")].filter(
    (b) => !b.disabled && b.offsetParent,
  );
}
function arrows(e) {
  if (
    document.body.dataset.player ||
    e.altKey ||
    e.metaKey ||
    e.ctrlKey ||
    !e.key.startsWith("Arrow")
  )
    return;
  const cur = document.activeElement;
  const group = cur?.closest?.("[data-group]");
  if (!group) return;
  const list = items(group),
    i = list.indexOf(cur);
  const vertical = group.dataset.group === "v";
  const key = e.key;
  let next = null;
  if (!vertical && (key === "ArrowLeft" || key === "ArrowRight"))
    next = list[i + (key === "ArrowRight" ? 1 : -1)];
  else if (vertical && (key === "ArrowUp" || key === "ArrowDown"))
    next = list[i + (key === "ArrowDown" ? 1 : -1)];
  if (!next && (key === "ArrowUp" || key === "ArrowDown")) {
    const groups = [...document.querySelectorAll("#stage [data-group]")].filter(
      (g) => g.offsetParent && items(g).length,
    );
    const target =
      groups[groups.indexOf(group) + (key === "ArrowDown" ? 1 : -1)];
    if (target) {
      const row = items(target);
      const x = cur.getBoundingClientRect().left;
      if (target.dataset.group === "v")
        next = key === "ArrowDown" ? row[0] : row.at(-1);
      else
        next = row.reduce((a, b) =>
          Math.abs(b.getBoundingClientRect().left - x) <
          Math.abs(a.getBoundingClientRect().left - x)
            ? b
            : a,
        );
    }
  }
  if (next) {
    e.preventDefault();
    next.focus({ preventScroll: true });
    next.scrollIntoView({
      block: "nearest",
      inline: "nearest",
      behavior: motionOK() ? "smooth" : "auto",
    });
  }
}

export function initFx() {
  document.addEventListener(
    "pointerdown",
    (e) => {
      const t = e.target.closest?.(".fx");
      if (t && e.button === 0) press(t);
    },
    true,
  );
  for (const type of ["pointerup", "pointercancel"])
    document.addEventListener(type, release, true);
  window.addEventListener("blur", release);
  document.addEventListener(
    "keydown",
    (e) => {
      const t = e.target.closest?.(".fx");
      if (
        t &&
        (e.key === "Enter" || e.key === " ") &&
        !e.repeat &&
        t.tagName === "BUTTON"
      )
        press(t);
    },
    true,
  );
  document.addEventListener(
    "keyup",
    (e) => {
      if (e.key === "Enter" || e.key === " ") release();
    },
    true,
  );
  document.addEventListener("pointermove", tilt, { passive: true });
  document.addEventListener("pointerout", untilt, { passive: true });
  document.addEventListener("pointercancel", resetTilt, { passive: true });
  window.addEventListener("blur", resetTilt);
  document.addEventListener("scroll", clearTiltRect, { passive: true, capture: true });
  window.addEventListener("resize", clearTiltRect, { passive: true });
  document.addEventListener("keydown", arrows);
  // Hide the cursor on a TV-sized screen after 3 s without pointer movement.
  let idle;
  document.addEventListener(
    "pointermove",
    () => {
      document.body.classList.remove("idle");
      clearTimeout(idle);
      idle = setTimeout(
        () => innerWidth >= 1800 && document.body.classList.add("idle"),
        3000,
      );
    },
    { passive: true },
  );
}

// View transition wrapper. `name` selects the CSS profile (html[data-vt=name]).
let activeVT = null,
  vtId = 0;
export function skipTransition() {
  activeVT?.skipTransition?.();
  activeVT = null;
}
export async function transition(update, name = "tab") {
  if (!document.startViewTransition || !motionOK()) {
    await update();
    return;
  }
  const id = ++vtId;
  document.documentElement.dataset.vt = name;
  const t = document.startViewTransition(update);
  activeVT = t;
  // A newer navigation skips this transition; its `ready` promise then rejects unhandled.
  t.ready.catch(() => {});
  try {
    await t.finished;
  } catch {
    /* a skipped transition still ran update */
  }
  if (id === vtId) {
    activeVT = null;
    delete document.documentElement.dataset.vt;
  }
}

// Inline error row (never a modal): glyph, one sentence and a Retry pill where the content would be.
export function errorState(text, retry) {
  return h(
    "div",
    { class: "error-state glass", data: { ui: "error-state" }, role: "alert" },
    icon("alert"),
    h("span", { text }),
    retry ? h("button", { class: "btn glass small fx", onclick: retry }, icon("refresh"), "Retry") : null,
  );
}
