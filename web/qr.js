// Local QR Code encoder (ISO/IEC 18004): byte mode, error correction M, versions 1-14, best of 8 masks.
// Renders an inline SVG; nothing leaves the page, so an invite link never reaches a QR service.
const ECC = [10, 16, 26, 18, 24, 16, 18, 22, 22, 26, 30, 22, 22, 24]; // ECC codewords per block, version 1..14
const BLOCKS = [1, 1, 1, 2, 2, 4, 4, 4, 5, 5, 5, 8, 9, 9]; // error-correction blocks, version 1..14

function mul(x, y) {
  let z = 0;
  for (let i = 7; i >= 0; i--) z = (z << 1) ^ ((z >>> 7) * 0x11d) ^ (((y >>> i) & 1) * x);
  return z;
}
function remainder(data, n) {
  const div = Array(n - 1).fill(0).concat(1);
  for (let i = 0, root = 1; i < n; i++, root = mul(root, 2))
    for (let j = 0; j < n; j++) div[j] = mul(div[j], root) ^ (div[j + 1] || 0);
  const out = Array(n).fill(0);
  for (const b of data) {
    const f = b ^ out.shift();
    out.push(0);
    div.forEach((c, i) => (out[i] ^= mul(c, f)));
  }
  return out;
}
const rawModules = (v) => {
  let n = (16 * v + 128) * v + 64;
  if (v >= 2) {
    const a = Math.floor(v / 7) + 2;
    n -= (25 * a - 10) * a - 55 + (v >= 7 ? 36 : 0);
  }
  return n;
};
function alignment(v, size) {
  if (v === 1) return [];
  const n = Math.floor(v / 7) + 2;
  const step = Math.ceil((v * 4 + 4) / (n * 2 - 2)) * 2;
  const pos = [6];
  for (let p = size - 7; pos.length < n; p -= step) pos.splice(1, 0, p);
  return pos;
}

function codewords(bytes) {
  let v = 1;
  const capacity = (n) => Math.floor(rawModules(n) / 8) - ECC[n - 1] * BLOCKS[n - 1];
  while (v <= ECC.length && 4 + (v < 10 ? 8 : 16) + bytes.length * 8 > capacity(v) * 8) v++;
  if (v > ECC.length) throw Error("QR payload too long");
  const bits = [];
  const put = (value, len) => {
    for (let i = len - 1; i >= 0; i--) bits.push((value >>> i) & 1);
  };
  put(4, 4);
  put(bytes.length, v < 10 ? 8 : 16);
  bytes.forEach((b) => put(b, 8));
  const total = capacity(v) * 8;
  put(0, Math.min(4, total - bits.length));
  while (bits.length % 8) bits.push(0);
  for (let pad = 0xec; bits.length < total; pad ^= 0xec ^ 0x11) put(pad, 8);
  const data = [];
  for (let i = 0; i < bits.length; i += 8) data.push(parseInt(bits.slice(i, i + 8).join(""), 2));
  // Split into blocks, append Reed-Solomon codewords and interleave.
  const n = BLOCKS[v - 1],
    ecc = ECC[v - 1],
    raw = Math.floor(rawModules(v) / 8);
  const short = n - (raw % n),
    shortLen = Math.floor(raw / n);
  const blocks = [];
  for (let i = 0, k = 0; i < n; i++) {
    const len = shortLen - ecc + (i < short ? 0 : 1);
    const dat = data.slice(k, k + len);
    k += len;
    const e = remainder(dat, ecc);
    if (i < short) dat.push(0);
    blocks.push(dat.concat(e));
  }
  const out = [];
  for (let i = 0; i < blocks[0].length; i++)
    blocks.forEach((b, j) => {
      if (i !== shortLen - ecc || j >= short) out.push(b[i]);
    });
  return { version: v, words: out };
}

function penalty(m) {
  const size = m.length;
  let score = 0,
    dark = 0;
  const lines = [];
  for (let y = 0; y < size; y++) {
    lines.push(m[y].map(Number).join(""));
    lines.push(m.map((r) => +r[y]).join(""));
    for (let x = 0; x < size; x++) {
      dark += m[y][x];
      if (x && y && m[y][x] === m[y][x - 1] && m[y][x] === m[y - 1][x] && m[y][x] === m[y - 1][x - 1]) score += 3;
    }
  }
  for (const line of lines) {
    score += (line.match(/0{5,}|1{5,}/g) || []).reduce((a, r) => a + r.length - 2, 0);
    for (const p of ["00001011101", "10111010000"])
      for (let i = line.indexOf(p); i >= 0; i = line.indexOf(p, i + 1)) score += 40;
  }
  return score + (Math.ceil(Math.abs(dark * 20 - size * size * 10) / (size * size)) - 1) * 10;
}

export function qrModules(text) {
  const { version: v, words } = codewords([...new TextEncoder().encode(text)]);
  const size = v * 4 + 17;
  const m = Array.from({ length: size }, () => Array(size).fill(false));
  const fn = Array.from({ length: size }, () => Array(size).fill(false));
  const set = (x, y, dark) => {
    if (x >= 0 && y >= 0 && x < size && y < size) {
      m[y][x] = dark;
      fn[y][x] = true;
    }
  };
  for (let i = 0; i < size; i++) {
    set(6, i, i % 2 === 0);
    set(i, 6, i % 2 === 0);
  }
  for (const [cx, cy] of [[3, 3], [size - 4, 3], [3, size - 4]])
    for (let dy = -4; dy <= 4; dy++)
      for (let dx = -4; dx <= 4; dx++) {
        const d = Math.max(Math.abs(dx), Math.abs(dy));
        set(cx + dx, cy + dy, d !== 2 && d !== 4);
      }
  const a = alignment(v, size);
  a.forEach((cx, i) =>
    a.forEach((cy, j) => {
      if ((i === 0 && j === 0) || (i === 0 && j === a.length - 1) || (i === a.length - 1 && j === 0)) return;
      for (let dy = -2; dy <= 2; dy++) for (let dx = -2; dx <= 2; dx++) set(cx + dx, cy + dy, Math.max(Math.abs(dx), Math.abs(dy)) !== 1);
    }),
  );
  const format = (mask) => {
    const data = mask; // level M is 0b00
    let rem = data;
    for (let i = 0; i < 10; i++) rem = (rem << 1) ^ ((rem >>> 9) * 0x537);
    const bits = ((data << 10) | rem) ^ 0x5412;
    const bit = (i) => ((bits >>> i) & 1) === 1;
    for (let i = 0; i <= 5; i++) set(8, i, bit(i));
    set(8, 7, bit(6));
    set(8, 8, bit(7));
    set(7, 8, bit(8));
    for (let i = 9; i < 15; i++) set(14 - i, 8, bit(i));
    for (let i = 0; i < 8; i++) set(size - 1 - i, 8, bit(i));
    for (let i = 8; i < 15; i++) set(8, size - 15 + i, bit(i));
    set(8, size - 8, true);
  };
  format(0);
  if (v >= 7) {
    let rem = v;
    for (let i = 0; i < 12; i++) rem = (rem << 1) ^ ((rem >>> 11) * 0x1f25);
    const bits = (v << 12) | rem;
    for (let i = 0; i < 18; i++) {
      const dark = ((bits >>> i) & 1) === 1,
        p = size - 11 + (i % 3),
        q = Math.floor(i / 3);
      set(p, q, dark);
      set(q, p, dark);
    }
  }
  for (let i = 0, right = size - 1; right >= 1; right -= 2) {
    if (right === 6) right = 5;
    for (let vert = 0; vert < size; vert++)
      for (let j = 0; j < 2; j++) {
        const x = right - j,
          y = ((right + 1) & 2) === 0 ? size - 1 - vert : vert;
        if (!fn[y][x] && i < words.length * 8) {
          m[y][x] = ((words[i >>> 3] >>> (7 - (i & 7))) & 1) === 1;
          i++;
        }
      }
  }
  const masks = [
    (x, y) => (x + y) % 2 === 0,
    (x, y) => y % 2 === 0,
    (x) => x % 3 === 0,
    (x, y) => (x + y) % 3 === 0,
    (x, y) => (Math.floor(x / 3) + Math.floor(y / 2)) % 2 === 0,
    (x, y) => ((x * y) % 2) + ((x * y) % 3) === 0,
    (x, y) => ((((x * y) % 2) + ((x * y) % 3)) % 2) === 0,
    (x, y) => (((x + y) % 2) + ((x * y) % 3)) % 2 === 0,
  ];
  let best = null;
  masks.forEach((test, mask) => {
    const out = m.map((row, y) => row.map((d, x) => (fn[y][x] ? d : d !== test(x, y))));
    const score = penalty(out);
    if (!best || score < best.score) best = { score, mask, out };
  });
  m.splice(0, size, ...best.out);
  format(best.mask);
  return m;
}

// Inline <svg>: one path of dark modules with a 1-module quiet zone; the caller's tile adds the rest.
export function qrSvg(text) {
  const m = qrModules(text);
  const ns = "http://www.w3.org/2000/svg";
  const svg = document.createElementNS(ns, "svg");
  svg.setAttribute("viewBox", `-1 -1 ${m.length + 2} ${m.length + 2}`);
  svg.setAttribute("shape-rendering", "crispEdges");
  svg.setAttribute("role", "img");
  svg.setAttribute("aria-label", "QR code for the invite link");
  const path = document.createElementNS(ns, "path");
  let d = "";
  m.forEach((row, y) =>
    row.forEach((dark, x) => {
      if (dark) d += `M${x} ${y}h1v1h-1z`;
    }),
  );
  path.setAttribute("d", d);
  path.setAttribute("fill", "#000");
  path.setAttribute("stroke", "none");
  svg.append(path);
  return svg;
}
