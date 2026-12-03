// Shared engine for the Canvas 2D themes. A theme page defines THEME = { defaults, build(ctx, K), frame(ctx, K, t, dt) }
// and loads scene-clock.js, this file and share.js. build() paints the static layer (redrawn when icons, size or settings
// change, then cross-faded in); frame() paints moving things on top every frame. Units are CSS px; K.ox/K.oy place this
// monitor in the shared world when cross-screen sync is on, so world-space noise and hashes line up across the seam.
const QS = new URLSearchParams(location.search);
const WALL = QS.has('wallpaper'), PREVIEW = QS.has('preview');
const TASKBAR = 48, GRID_X0 = 0, GRID_Y0 = 0, CELL_W = 76, CELL_H = 100;   // read by share.js (web demo only)
const cv = document.createElement('canvas');
cv.style.cssText = 'position:fixed;inset:0;width:100%;height:100%;display:block';
document.documentElement.style.cssText = 'margin:0;height:100%;overflow:hidden;background:#000';
let W = innerWidth, H = innerHeight, icons = [], frameN = 0, targetFps = 30, displayLayout = null;
const P = Object.assign({ brightness: 100, adaptive: 1, sigma: 70, flow: 1, seed: 1 }, THEME.defaults);
const DEFAULTS = Object.assign({}, P);
const ctx = cv.getContext('2d');

const K = {
  P, get W() { return W; }, get H() { return H; }, get icons() { return icons; },
  ox: 0, oy: 0,
  rng(seed) {                                    // mulberry32
    let a = (seed >>> 0) || 1;
    return () => { a = (a + 0x6D2B79F5) | 0; let t = Math.imul(a ^ (a >>> 15), 1 | a); t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t; return ((t ^ (t >>> 14)) >>> 0) / 4294967296; };
  },
  hash(x, y, k = 0) {
    let h = Math.imul(Math.floor(x) | 0, 374761393) ^ Math.imul(Math.floor(y) | 0, 668265263) ^ Math.imul((k + (P.seed | 0)) | 0, 2246822519);
    h = Math.imul(h ^ (h >>> 13), 1274126177);
    return ((h ^ (h >>> 16)) >>> 0) / 4294967296;
  },
  noise(x, y, k = 0) {                           // smooth value noise in [0,1]
    const xi = Math.floor(x), yi = Math.floor(y), xf = x - xi, yf = y - yi;
    const u = xf * xf * (3 - 2 * xf), v = yf * yf * (3 - 2 * yf), h = K.hash;
    const a = h(xi, yi, k), b = h(xi + 1, yi, k), c = h(xi, yi + 1, k), d = h(xi + 1, yi + 1, k);
    return a + (b - a) * u + (c - a) * v + (a - b - c + d) * u * v;
  },
  fbm(x, y, k = 0) { return 0.5 * K.noise(x, y, k) + 0.3 * K.noise(x * 2.1, y * 2.1, k + 1) + 0.2 * K.noise(x * 4.3, y * 4.3, k + 2); },
  // Distance from (x, y) to the nearest icon rectangle (0 inside); a coarse grid keeps it cheap
  dist(x, y) {
    const g = field; if (!g) return 1e9;
    const cx = Math.min(g.cols - 1, Math.max(0, Math.floor(x / g.cell))), cy = Math.min(g.rows - 1, Math.max(0, Math.floor(y / g.cell)));
    return g.d[cy * g.cols + cx];
  },
  distf(x, y) {                                  // like dist, but bilinear between cells: smooth edges at full resolution
    const g = field; if (!g) return 1e9;
    const fx = Math.min(g.cols - 1.001, Math.max(0, x / g.cell - 0.5)), fy = Math.min(g.rows - 1.001, Math.max(0, y / g.cell - 0.5));
    const i = Math.floor(fx), j = Math.floor(fy), u = fx - i, v = fy - j, k = j * g.cols + i;
    return (g.d[k] * (1 - u) + g.d[k + 1] * u) * (1 - v) + (g.d[k + g.cols] * (1 - u) + g.d[k + g.cols + 1] * u) * v;
  },
  // Samples fn(x, y) every `step` px and returns a bilinear lookup: costly noise once per cell, smooth everywhere
  grid(step, fn) {
    const cols = Math.ceil(W / step) + 2, rows = Math.ceil(H / step) + 2, d = new Float32Array(cols * rows);
    for (let j = 0; j < rows; j++) for (let i = 0; i < cols; i++) d[j * cols + i] = fn(i * step, j * step);
    return (x, y) => {
      const fx = Math.min(cols - 1.001, Math.max(0, x / step)), fy = Math.min(rows - 1.001, Math.max(0, y / step));
      const i = Math.floor(fx), j = Math.floor(fy), u = fx - i, v = fy - j, k = j * cols + i;
      return (d[k] * (1 - u) + d[k + 1] * u) * (1 - v) + (d[k + cols] * (1 - u) + d[k + cols + 1] * u) * v;
    };
  },
  // Fills the whole canvas pixel by pixel at its real resolution; fn(x, y, out) writes r, g, b (and a) into out
  paint(c, fn) {
    const w = c.canvas.width, h = c.canvas.height, s = w / W, img = new ImageData(w, h), d = img.data, o = [0, 0, 0, 255];
    for (let j = 0; j < h; j++) for (let i = 0; i < w; i++) {
      o[3] = 255; fn((i + 0.5) / s, (j + 0.5) / s, o);
      const k = (j * w + i) * 4; d[k] = o[0]; d[k + 1] = o[1]; d[k + 2] = o[2]; d[k + 3] = o[3];
    }
    c.putImageData(img, 0, 0);
    return img;
  },
  // Adds one wobbly rounded outline per icon, grown by pad; filled with "nonzero" the shapes merge into one region
  blobs(c, pad, wobble = 0.25, k = 0) {
    c.beginPath();
    for (const ic of icons) {
      const cx = ic.x + ic.w / 2, cy = ic.y + ic.h / 2, rx = ic.w / 2 + pad, ry = ic.h / 2 + pad, n = 28;
      for (let i = 0; i <= n; i++) {
        const a = (i / n) * Math.PI * 2, ca = Math.cos(a), sa = Math.sin(a);
        const sq = Math.pow(Math.abs(ca) ** 4 + Math.abs(sa) ** 4, -0.25);          // squircle: hugs the icon rectangle
        const wob = 1 + wobble * (K.noise((cx + K.ox) / 60 + ca * 1.3, (cy + K.oy) / 60 + sa * 1.3, k) - 0.5);
        const x = cx + ca * rx * sq * wob, y = cy + sa * ry * sq * wob;
        i ? c.lineTo(x, y) : c.moveTo(x, y);
      }
      c.closePath();
    }
  },
  // Points in open space (at least `clear` px from icons), deterministic for the seed
  // gap: minimum spacing between the points themselves; avoid: earlier points (other objects) to keep `gap` from
  scatter(n, clear, k = 0, margin = 0, gap = 0, avoid = []) {
    const r = K.rng((P.seed | 0) * 31 + k * 977 + 7), out = [];
    const free = (x, y) => !gap || ![...out, ...avoid].some(p => Math.hypot(p.x - x, p.y - y) < gap);
    for (let i = 0, tries = 0; out.length < n && tries < n * 60; tries++) {
      const x = margin + r() * (W - 2 * margin), y = margin + r() * (H - 2 * margin), v = r();
      if (K.dist(x, y) >= clear && free(x, y)) out.push({ x, y, r: v, i: i++ });
    }
    return out;
  },
  shade(hex, f) {                                // lighten (f > 0) or darken (f < 0) a #rrggbb colour
    const n = parseInt(hex.slice(1), 16), m = (v) => Math.round(f > 0 ? v + (255 - v) * f : v * (1 + f));
    return `rgb(${m(n >> 16)},${m((n >> 8) & 255)},${m(n & 255)})`;
  },
};

let field = null, layer = null, old = null, fadeStart = 0, dirty = true, state = null;
function buildField() {
  const cell = 8, cols = Math.ceil(W / cell) + 1, rows = Math.ceil(H / cell) + 1, d = new Float32Array(cols * rows);
  for (let j = 0; j < rows; j++) for (let i = 0; i < cols; i++) {
    const x = i * cell + cell / 2, y = j * cell + cell / 2; let best = 1e9;
    for (const ic of icons) {
      const dx = Math.max(ic.x - x, 0, x - ic.x - ic.w), dy = Math.max(ic.y - y, 0, y - ic.y - ic.h);
      const v = Math.hypot(dx, dy); if (v < best) best = v;
    }
    d[j * cols + i] = best;
  }
  field = { cell, cols, rows, d };
}
function buildLayer() {
  const l = document.createElement('canvas'); l.width = cv.width; l.height = cv.height;
  const c = l.getContext('2d'), s = cv.width / W;
  c.setTransform(s, 0, 0, s, 0, 0);
  state = THEME.build(c, K) || {};
  K.state = state;
  return l;
}
function rebuild(fade) {
  buildField();
  if (fade && layer) { old = layer; fadeStart = performance.now(); }
  layer = buildLayer(); dirty = false;
}
function resize() {
  W = innerWidth; H = innerHeight;
  const s = window.devicePixelRatio || 1;
  cv.width = Math.round(W * s); cv.height = Math.round(H * s); cv._scale = s;
  rebuild(false);
}

let last = 0, lastDraw = 0;
// share.js replaces this binding while recording, so the loop must call it by name
let draw = function (now) {
  if (!layer || layer.width !== cv.width || layer.height !== cv.height || dirty) { buildField(); layer = buildLayer(); old = null; dirty = false; }
  const world = displayLayout, t = (world ? (Date.now() - world.epochMs) : now) / 1000;
  const dt = Math.min(0.1, last ? (now - last) / 1000 : 0); last = now;
  const s = cv.width / W;
  ctx.setTransform(1, 0, 0, 1, 0, 0); ctx.globalAlpha = 1;
  ctx.drawImage(layer, 0, 0);
  if (old) {
    const a = 1 - (now - fadeStart) / 900;
    if (a <= 0 || old.width !== cv.width) old = null; else { ctx.globalAlpha = a; ctx.drawImage(old, 0, 0); ctx.globalAlpha = 1; }
  }
  ctx.setTransform(s, 0, 0, s, 0, 0);
  THEME.frame(ctx, K, t * P.flow, dt * P.flow);
  ctx.setTransform(1, 0, 0, 1, 0, 0);
  const b = Math.max(30, Math.min(100, P.brightness)) / 100;
  if (b < 1) { ctx.fillStyle = `rgba(0,0,0,${1 - b})`; ctx.fillRect(0, 0, cv.width, cv.height); }
  frameN++;
};
const sceneClock = createSceneClock(now => {
  if (now - lastDraw >= 1000 / targetFps - 2) { lastDraw = now; draw(now); }
}, () => { last = 0; });

function applySettings(v) {
  let changed = false;
  for (const k in v) {
    if (!(k in P) || typeof v[k] !== typeof P[k] || P[k] === v[k]) continue;
    P[k] = v[k]; if (k !== 'flow' && k !== 'brightness') changed = true;
  }
  if (changed) { if (P.adaptive === 0) icons = []; else icons = hostIcons; rebuild(true); }
}
let hostIcons = [];
function setIcons(list, fade) { hostIcons = list; icons = P.adaptive === 0 ? [] : list; if (PREVIEW) ghosts(); rebuild(fade); }
function ghosts() {
  let g = document.getElementById('ghosts');
  if (!g) { g = document.createElement('div'); g.id = 'ghosts'; g.style.cssText = 'position:fixed;inset:0;pointer-events:none'; document.body.appendChild(g); }
  g.innerHTML = hostIcons.map(ic => `<div style="position:absolute;left:${ic.x + ic.w * .2}px;top:${ic.y + 6}px;width:${ic.w * .6}px;height:${ic.w * .6}px;border-radius:10px;background:rgba(255,255,255,.55);box-shadow:0 1px 3px rgba(0,0,0,.25)"></div>`).join('');
}
function handle(m) {
  if (m.t === 'displayLayout') {
    displayLayout = m.multi ? m : null; const k = window.devicePixelRatio || 1;
    K.ox = displayLayout ? m.x / k : 0; K.oy = displayLayout ? m.y / k : 0; rebuild(false); return;
  }
  if (m.t === 'fps') { targetFps = m.v === 20 ? 20 : 30; return; }
  if (m.t === 'pause') { sceneClock.setPaused(!PREVIEW && !!m.v); return; }
  if (m.t === 'settings') { applySettings(m.v || {}); return; }
  if (m.t === 'reset') { applySettings(Object.assign({}, DEFAULTS, m.v || {})); return; }
  if (m.t !== 'icons') return;
  const k = window.devicePixelRatio || 1;
  setIcons(m.vis ? m.r.map(([l, t, r, b]) => ({ x: l / k, y: t / k, w: (r - l) / k, h: (b - t) / k })) : [], true);
}
function demoIcons() {                           // opened directly in a browser: a typical left-column layout
  const list = [];
  for (let c = 0; c < 2; c++) for (let r = 0; r < 6; r++) list.push({ x: 8 + c * 82, y: 8 + r * 96, w: 74, h: 86 });
  list.push({ x: W - 90, y: 8, w: 74, h: 86 }, { x: W * 0.55, y: H * 0.45, w: 74, h: 86 });
  return list;
}

document.addEventListener('DOMContentLoaded', () => {
  document.body.style.margin = '0';
  document.body.appendChild(cv);
  resize();
  addEventListener('resize', () => resize());
  if (PREVIEW) {
    addEventListener('message', ev => { if (ev.source === parent) handle(typeof ev.data === 'string' ? JSON.parse(ev.data) : ev.data); });
    parent.postMessage(JSON.stringify({ t: 'ready' }), '*');
  } else if (WALL) {
    const host = window.chrome && window.chrome.webview;
    if (host) { host.addEventListener('message', ev => handle(JSON.parse(ev.data))); host.postMessage('ready'); }
  } else setIcons(demoIcons(), false);
  sceneClock.start();
});
