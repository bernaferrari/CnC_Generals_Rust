//! Chrome-ready standalone 2D Sprite-Stack RTS Sandbox & Asset Viewer exporter.
//!
//! Exports cached Generals 2D slice-strip PNGs + `manifest.json` + a zero-dependency
//! HTML5 Canvas 2D player (`index.html`) modeled after `danielwh2/sprite-stacking`:
//! - LRU angle/state-quantized offscreen sprite cache (60 FPS pure GPU blits)
//! - Full-volume projected ground shadows (not `z = 0`-only)
//! - Dedicated `solidMask` 1px outer silhouette ink + live Faction House-Color tinting (`alpha == 254`)
//! - HiDPI Retina `devicePixelRatio` + `ResizeObserver`
//! - Battlefield RTS mode (box-select, Shift-toggle, right-click move with markers,
//!   WASD/middle-drag pan, Q/E rotate, mouse-wheel zoom, rotating world grid, Delete)
//! - Turntable mode (drag-to-orbit, Play/Pause, Explode spacing slider, Slice Scan `Z-01..Z-N`)

use super::cache::{SpriteCacheManifest, write_file_atomic};
use std::collections::HashSet;
use std::fs;
use std::path::Path;

const CHROME_PLAYER_HTML: &str = r##"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8" />
<meta name="viewport" content="width=device-width,initial-scale=1" />
<title>C&amp;C Generals: Zero Hour — 2D Sprite-Stack Chrome Sandbox</title>
<style>
  :root {
    --bg: #08111e; --panel: #0d1a2ee8; --border: #3b5888; --gold: #e0b86c;
    --accent: #7acef5; --text: #edf2fa; --muted: #8ea2bd;
  }
  * { box-sizing: border-box; margin: 0; padding: 0; }
  html, body { height: 100%; background: var(--bg); color: var(--text); font: 13px/1.4 ui-monospace, SFMono-Regular, Menlo, monospace; overflow: hidden; }
  .app { display: grid; grid-template-columns: 300px 1fr; height: 100%; }
  aside { background: var(--panel); border-right: 1px solid var(--border); display: flex; flex-direction: column; overflow: hidden; }
  header { padding: 14px 16px; border-bottom: 1px solid var(--border); background: #0a1424; }
  header h1 { font-size: 14px; color: var(--gold); letter-spacing: 0.06em; text-transform: uppercase; }
  header p { font-size: 11px; color: var(--muted); margin-top: 3px; }
  .controls { padding: 11px 13px; border-bottom: 1px solid var(--border); display: grid; gap: 7px; }
  .row { display: flex; gap: 6px; align-items: center; justify-content: space-between; }
  .swatches { display: flex; gap: 5px; align-items: center; }
  .swatch { width: 18px; height: 18px; border-radius: 50%; border: 2px solid #2b3f5e; cursor: pointer; padding: 0; }
  .swatch[aria-pressed="true"] { border-color: #ffffff; transform: scale(1.12); }
  button { background: #142642; color: var(--text); border: 1px solid var(--border); border-radius: 3px; padding: 5px 8px; font: inherit; font-size: 11px; cursor: pointer; }
  button:hover { border-color: var(--accent); background: #1d375e; }
  button[aria-pressed="true"] { background: #1f4875; border-color: var(--gold); color: #fff; }
  input[type="range"] { width: 128px; accent-color: var(--accent); }
  input[type="search"] { width: 100%; background: #081222; color: var(--text); border: 1px solid var(--border); border-radius: 3px; padding: 6px 8px; font: inherit; font-size: 12px; }
  .list { flex: 1; overflow-y: auto; padding: 6px; }
  .item { display: flex; justify-content: space-between; align-items: center; gap: 6px; padding: 6px 8px; border-radius: 3px; cursor: pointer; border-left: 2px solid transparent; }
  .item:hover { background: #152844; }
  .item.active { background: #1c3a63; border-left-color: var(--accent); }
  .item .name { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .item small { color: var(--muted); font-size: 10px; display: block; }
  .item .size { color: var(--gold); font-size: 10px; flex-shrink: 0; }
  main { position: relative; overflow: hidden; display: flex; flex-direction: column; }
  canvas { width: 100%; height: 100%; display: block; image-rendering: pixelated; cursor: crosshair; }
  .hud { position: absolute; left: 14px; bottom: 14px; background: #081222e0; border: 1px solid var(--border); padding: 8px 12px; border-radius: 4px; font-size: 11px; color: var(--muted); pointer-events: none; max-width: calc(100% - 28px); }
  .hud strong { color: var(--gold); }
  .err { position: absolute; top: 14px; right: 14px; background: #47171de8; border: 1px solid #e06c75; color: #ffdfe2; padding: 8px 12px; border-radius: 4px; font-size: 11px; display: none; }
</style>
</head>
<body>
<div class="app">
  <aside>
    <header>
      <h1>Generals 2D Stack</h1>
      <p id="stats">Loading manifest.json…</p>
    </header>
    <div class="controls">
      <div class="row">
        <button data-mode="battle" aria-pressed="true">Battlefield RTS</button>
        <button data-mode="turntable" aria-pressed="false">Turntable</button>
        <button id="playBtn" aria-pressed="true" title="Turntable auto-spin">Spin</button>
      </div>
      <div class="row">
        <label>Pitch <span id="squashOut">0.72</span></label>
        <input id="squash" type="range" min="0.45" max="1.00" step="0.01" value="0.72" />
      </div>
      <div class="row">
        <label>Zoom <span id="scaleOut">3x</span></label>
        <input id="scale" type="range" min="1" max="6" step="1" value="3" />
      </div>
      <div class="row">
        <label>Orbit <span id="orbitOut">0°</span></label>
        <input id="orbit" type="range" min="0" max="359" step="1" value="0" />
      </div>
      <div class="row">
        <label>Explode <span id="spacingOut">1.0×</span></label>
        <input id="spacing" type="range" min="0.50" max="3.50" step="0.05" value="1.00" />
      </div>
      <div class="row" id="scanRow" style="display:none">
        <label>Slice Z <span id="scanOut">ALL</span></label>
        <input id="scanZ" type="range" min="1" max="48" step="1" value="48" />
      </div>
      <div class="row">
        <span style="font-size:11px;color:var(--muted)">Faction</span>
        <div class="swatches" id="factionBar">
          <button class="swatch" data-rgb="43,109,246" style="background:#2b6df6" aria-pressed="true" title="USA Blue"></button>
          <button class="swatch" data-rgb="217,56,41" style="background:#d93829" aria-pressed="false" title="China Red"></button>
          <button class="swatch" data-rgb="46,160,67" style="background:#2ea043" aria-pressed="false" title="GLA Green"></button>
          <button class="swatch" data-rgb="224,184,108" style="background:#e0b86c" aria-pressed="false" title="Gold"></button>
          <button class="swatch" data-rgb="155,89,182" style="background:#9b59b6" aria-pressed="false" title="Purple"></button>
          <button class="swatch" data-rgb="" style="background:#94a3b8" aria-pressed="false" title="Original Albedo"></button>
        </div>
      </div>
      <div class="row">
        <button id="spawnBtn">+ Spawn</button>
        <button id="clearBtn">Clear</button>
        <button id="outlineBtn" aria-pressed="true">1px Ink</button>
        <button id="nightBtn" aria-pressed="false">Night</button>
      </div>
      <input id="search" type="search" placeholder="Filter Generals models…" />
    </div>
    <div class="list" id="modelList"></div>
  </aside>
  <main>
    <canvas id="stage"></canvas>
    <div class="err" id="errBanner"></div>
    <div class="hud" id="hud"></div>
  </main>
</div>
<script>
const TAU = Math.PI * 2;
const canvas = document.getElementById('stage');
const ctx = canvas.getContext('2d');
const statsEl = document.getElementById('stats');
const listEl = document.getElementById('modelList');
const hudEl = document.getElementById('hud');
const errEl = document.getElementById('errBanner');
const scanRow = document.getElementById('scanRow');
const scanSlider = document.getElementById('scanZ');
const scanOut = document.getElementById('scanOut');
const orbitSlider = document.getElementById('orbit');
const orbitOut = document.getElementById('orbitOut');

const state = {
  mode: 'battle',
  entries: [],
  loaded: new Map(),
  inflight: new Map(),
  selectedEntry: null,
  squash: 0.72,
  scale: 3,
  orbitDeg: 0,
  spacing: 1.0,
  scanZ: 64,
  turntableSpin: true,
  outline: true,
  night: false,
  teamRgb: [43, 109, 246],
  camX: 0,
  camY: 0,
  cssW: 800,
  cssH: 600,
  dpr: Math.min(2, window.devicePixelRatio || 1),
  units: [],
  markers: [],
  dragBox: null,
  panDrag: null,
  orbitDrag: null,
  keys: { q: false, e: false, w: false, a: false, s: false, d: false },
};

// LRU angle/state-quantized sprite cache (zero per-frame CPU re-rasterization!)
const SPRITE_CACHE_LIMIT = 256;
const spriteCache = new Map();
function cacheGet(key) {
  const v = spriteCache.get(key);
  if (!v) return null;
  spriteCache.delete(key);
  spriteCache.set(key, v);
  return v;
}
function cacheSet(key, val) {
  if (spriteCache.size >= SPRITE_CACHE_LIMIT) {
    const oldest = spriteCache.keys().next().value;
    spriteCache.delete(oldest);
  }
  spriteCache.set(key, val);
}

function showError(msg) {
  errEl.textContent = msg;
  errEl.style.display = msg ? 'block' : 'none';
}

function formatBytes(bytes) {
  if (bytes >= 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
  return `${(bytes / 1024).toFixed(1)} KB`;
}

function syncHud() {
  if (state.mode === 'turntable') {
    hudEl.innerHTML = '<strong>Turntable:</strong> Drag to orbit &amp; pitch · Adjust Explode &amp; Slice Z on left · Click any model to inspect';
  } else {
    hudEl.innerHTML = '<strong>Battlefield RTS:</strong> Left-drag box select (Shift toggles) · Right-click move · WASD/Middle-drag pan · Q/E rotate · Wheel zoom · Delete removes selected';
  }
  scanRow.style.display = state.mode === 'turntable' ? 'flex' : 'none';
}

function loadImage(src) {
  return new Promise((resolve, reject) => {
    const img = new Image();
    img.onload = () => resolve(img);
    img.onerror = () => reject(new Error(`Failed to load ${src}`));
    img.src = src;
  });
}

async function ensureEntry(entry) {
  if (state.loaded.has(entry.key)) return state.loaded.get(entry.key);
  if (state.inflight.has(entry.key)) return state.inflight.get(entry.key);

  const task = (async () => {
    const img = await loadImage(entry.png_file);
    const c = document.createElement('canvas');
    c.width = img.width;
    c.height = img.height;
    const g = c.getContext('2d', { willReadFrequently: true });
    g.drawImage(img, 0, 0);
    const data = g.getImageData(0, 0, img.width, img.height).data;
    const w = entry.slice_width, h = entry.slice_height, n = entry.slice_count;

    // Precompute full-volume vertical footprint union & non-empty slice indices.
    const footprint = new Uint8Array(w * h);
    const nonEmptySlices = [];
    for (let z = 0; z < n; z++) {
      let hasAny = false;
      const zOffX = z * w;
      for (let py = 0; py < h; py++) {
        const rowBase = py * img.width + zOffX;
        const fpRow = py * w;
        for (let px = 0; px < w; px++) {
          if (data[(rowBase + px) * 4 + 3] > 127) {
            footprint[fpRow + px] = 1;
            hasAny = true;
          }
        }
      }
      if (hasAny) nonEmptySlices.push(z);
    }

    const vol = { entry, data, stripW: img.width, w, h, n, footprint, nonEmptySlices };
    state.loaded.set(entry.key, vol);
    state.inflight.delete(entry.key);
    return vol;
  })().catch((err) => {
    state.inflight.delete(entry.key);
    throw err;
  });

  state.inflight.set(entry.key, task);
  return task;
}

// Crisp nearest-neighbor stack rasterizer with LRU caching, solidMask outline,
// full-volume shadow projection, and live HOUSE_COLOR_ALPHA_TAG (254) tinting.
function getRenderedStack(vol, angleRad, squash, spacing, maxSlices, outline, teamRgb) {
  const normA = ((angleRad % TAU) + TAU) % TAU;
  const angleStep = Math.round((normA / TAU) * 96) % 96;
  const qRad = (angleStep / 96) * TAU;
  const clampedSlices = Math.max(1, Math.min(vol.n, maxSlices));
  const teamKey = teamRgb ? `${teamRgb[0]},${teamRgb[1]},${teamRgb[2]}` : 'orig';
  const cacheKey = `${vol.entry.key}|${angleStep}|${squash.toFixed(2)}|${spacing.toFixed(2)}|${clampedSlices}|${outline ? 1 : 0}|${state.night ? 1 : 0}|${teamKey}`;
  const hit = cacheGet(cacheKey);
  if (hit) return hit;

  const diag = Math.ceil(Math.hypot(vol.w, vol.h)) + 8;
  const outW = diag + 6;
  const outH = Math.ceil(diag * squash + clampedSlices * spacing) + 14;
  const cv = document.createElement('canvas');
  cv.width = outW;
  cv.height = outH;
  const g = cv.getContext('2d');
  const imgData = g.createImageData(outW, outH);
  const dst = imgData.data;
  const solidMask = new Uint8Array(outW * outH);

  const cx = (outW - 1) * 0.5;
  const baseY = outH - Math.ceil(diag * squash * 0.5) - 6;
  const halfW = (vol.w - 1) * 0.5;
  const halfH = (vol.h - 1) * 0.5;
  const ca = Math.cos(-qRad), sa = Math.sin(-qRad);
  const invSquash = 1.0 / Math.max(0.25, squash);

  // Full-volume projected ground shadow (never empty even when slice 0 is airborne!)
  const shMinY = Math.max(0, Math.floor(baseY + 2 - diag * squash * 0.52));
  const shMaxY = Math.min(outH - 1, Math.ceil(baseY + 2 + diag * squash * 0.52));
  for (let sy = shMinY; sy <= shMaxY; sy++) {
    const dy = (sy - (baseY + 2)) * invSquash;
    const rowOff = sy * outW;
    for (let sx = 0; sx < outW; sx++) {
      const dx = sx - (cx + 2);
      const ux = Math.round(dx * ca - dy * sa + halfW);
      const uy = Math.round(dx * sa + dy * ca + halfH);
      if (ux < 0 || ux >= vol.w || uy < 0 || uy >= vol.h) continue;
      if (vol.footprint[uy * vol.w + ux]) {
        const d = (rowOff + sx) * 4;
        dst[d] = 8; dst[d + 1] = 14; dst[d + 2] = 24; dst[d + 3] = state.night ? 120 : 92;
      }
    }
  }

  // Bottom-to-top non-empty slices
  for (let i = 0; i < vol.nonEmptySlices.length; i++) {
    const z = vol.nonEmptySlices[i];
    if (z >= clampedSlices) break;
    const liftY = baseY - z * spacing;
    const zOffX = z * vol.w;
    const zFrac = z / Math.max(1, vol.n - 1);
    const shadeR = state.night ? (0.58 + zFrac * 0.16) : (0.94 + zFrac * 0.12);
    const shadeG = state.night ? (0.64 + zFrac * 0.16) : (0.94 + zFrac * 0.12);
    const shadeB = state.night ? (0.82 + zFrac * 0.18) : (0.94 + zFrac * 0.12);

    const minY = Math.max(0, Math.floor(liftY - diag * squash * 0.52));
    const maxY = Math.min(outH - 1, Math.ceil(liftY + diag * squash * 0.52));
    for (let sy = minY; sy <= maxY; sy++) {
      const dy = (sy - liftY) * invSquash;
      const rowOff = sy * outW;
      for (let sx = 0; sx < outW; sx++) {
        const dx = sx - cx;
        const ux = Math.round(dx * ca - dy * sa + halfW);
        const uy = Math.round(dx * sa + dy * ca + halfH);
        if (ux < 0 || ux >= vol.w || uy < 0 || uy >= vol.h) continue;
        const off = (uy * vol.stripW + zOffX + ux) * 4;
        const a = vol.data[off + 3];
        if (a > 127) {
          let r = vol.data[off], gr = vol.data[off + 1], b = vol.data[off + 2];
          // Live faction house-color recoloring for alpha == 254 pixels!
          if (teamRgb && a >= 252 && a <= 254) {
            const lum = Math.min(1.25, Math.max(0.35, ((r * 0.299 + gr * 0.587 + b * 0.114) / 255) * 1.25));
            r = teamRgb[0] * lum;
            gr = teamRgb[1] * lum;
            b = teamRgb[2] * lum;
          }
          const cell = rowOff + sx;
          solidMask[cell] = 1;
          const d = cell * 4;
          dst[d] = Math.min(255, r * shadeR);
          dst[d + 1] = Math.min(255, gr * shadeG);
          dst[d + 2] = Math.min(255, b * shadeB);
          dst[d + 3] = 255;
        }
      }
    }
  }

  // Single-pass 1px ink outline using solidMask (never corrupts alpha==254 house pixels!)
  if (outline) {
    for (let y = 1; y < outH - 1; y++) {
      const row = y * outW;
      for (let x = 1; x < outW - 1; x++) {
        const cell = row + x;
        if (solidMask[cell]) continue;
        if (
          solidMask[cell - outW] ||
          solidMask[cell + outW] ||
          solidMask[cell - 1] ||
          solidMask[cell + 1]
        ) {
          const d = cell * 4;
          dst[d] = 10; dst[d + 1] = 15; dst[d + 2] = 24; dst[d + 3] = 235;
        }
      }
    }
  }

  g.putImageData(imgData, 0, 0);
  const res = { canvas: cv, cx, baseY };
  cacheSet(cacheKey, res);
  return res;
}

async function spawnUnit(entry, x, y) {
  try {
    const vol = await ensureEntry(entry);
    state.units.push({
      vol,
      x: x ?? (state.camX + (Math.random() - 0.5) * 180),
      y: y ?? (state.camY + (Math.random() - 0.5) * 120),
      tx: null, ty: null,
      heading: Math.random() * TAU,
      teamRgb: state.teamRgb ? [...state.teamRgb] : null,
      selected: false,
    });
    showError('');
  } catch (err) {
    showError(err.message);
  }
}

function updateActiveItemClass() {
  const key = state.selectedEntry ? state.selectedEntry.key : '';
  for (const el of listEl.children) {
    el.classList.toggle('active', el.dataset.key === key);
  }
}

function renderList(filter = '') {
  const q = filter.trim().toLowerCase();
  listEl.textContent = '';
  for (const e of state.entries) {
    if (q && !e.model_name.toLowerCase().includes(q) && !e.mesh_name.toLowerCase().includes(q)) continue;
    const item = document.createElement('div');
    item.className = 'item' + (state.selectedEntry === e ? ' active' : '');
    item.dataset.key = e.key;

    const left = document.createElement('div');
    left.className = 'name';
    const title = document.createElement('div');
    title.textContent = e.model_name;
    const sub = document.createElement('small');
    sub.textContent = `${e.mesh_name || 'mesh ' + e.mesh_index} · ${e.slice_width}×${e.slice_height}×${e.slice_count}`;
    left.appendChild(title);
    left.appendChild(sub);

    const sz = document.createElement('span');
    sz.className = 'size';
    sz.textContent = formatBytes(e.png_bytes);

    item.appendChild(left);
    item.appendChild(sz);
    item.onclick = async () => {
      try {
        await ensureEntry(e);
        state.selectedEntry = e;
        scanSlider.max = String(e.slice_count);
        scanSlider.value = String(e.slice_count);
        state.scanZ = e.slice_count;
        scanOut.textContent = 'ALL';
        updateActiveItemClass();
        showError('');
      } catch (err) {
        showError(err.message);
      }
    };
    listEl.appendChild(item);
  }
}

function resizeCanvas() {
  const rect = canvas.getBoundingClientRect();
  state.cssW = Math.max(1, Math.floor(rect.width));
  state.cssH = Math.max(1, Math.floor(rect.height));
  state.dpr = Math.min(2, window.devicePixelRatio || 1);
  const bw = Math.round(state.cssW * state.dpr);
  const bh = Math.round(state.cssH * state.dpr);
  if (canvas.width !== bw || canvas.height !== bh) {
    canvas.width = bw;
    canvas.height = bh;
  }
}
new ResizeObserver(resizeCanvas).observe(canvas);
resizeCanvas();

function worldToScreen(wx, wy) {
  const camRad = (state.orbitDeg * Math.PI) / 180;
  const ca = Math.cos(camRad), sa = Math.sin(camRad);
  const dx = wx - state.camX, dy = wy - state.camY;
  const rx = dx * ca - dy * sa;
  const ry = dx * sa + dy * ca;
  return {
    sx: state.cssW * 0.5 + rx * state.scale,
    sy: state.cssH * 0.5 + ry * state.squash * state.scale,
  };
}

function screenToWorld(mx, my) {
  const camRad = -(state.orbitDeg * Math.PI) / 180;
  const ca = Math.cos(camRad), sa = Math.sin(camRad);
  const rx = (mx - state.cssW * 0.5) / state.scale;
  const ry = (my - state.cssH * 0.5) / (state.scale * state.squash);
  return {
    wx: state.camX + rx * ca - ry * sa,
    wy: state.camY + rx * sa + ry * ca,
  };
}

function drawRotatingWorldGrid() {
  const step = 40;
  const span = 12;
  const gx0 = Math.floor(state.camX / step) * step;
  const gy0 = Math.floor(state.camY / step) * step;
  ctx.strokeStyle = state.night ? 'rgba(122,206,245,0.10)' : 'rgba(28,24,18,0.14)';
  ctx.lineWidth = 1;
  ctx.beginPath();
  for (let i = -span; i <= span; i++) {
    const a = worldToScreen(gx0 + i * step, gy0 - span * step);
    const b = worldToScreen(gx0 + i * step, gy0 + span * step);
    ctx.moveTo(a.sx, a.sy); ctx.lineTo(b.sx, b.sy);
    const c = worldToScreen(gx0 - span * step, gy0 + i * step);
    const d = worldToScreen(gx0 + span * step, gy0 + i * step);
    ctx.moveTo(c.sx, c.sy); ctx.lineTo(d.sx, d.sy);
  }
  ctx.stroke();
}

let lastT = performance.now();
function frame(now) {
  const dt = Math.min(0.05, (now - lastT) / 1000);
  lastT = now;

  if (state.mode === 'battle') {
    if (state.keys.q) state.orbitDeg = (state.orbitDeg - dt * 75 + 360) % 360;
    if (state.keys.e) state.orbitDeg = (state.orbitDeg + dt * 75) % 360;
    if (state.keys.q || state.keys.e) {
      orbitSlider.value = String(Math.round(state.orbitDeg));
      orbitOut.textContent = `${Math.round(state.orbitDeg)}°`;
    }
    const panSpd = (140 / state.scale) * dt;
    const camRad = -(state.orbitDeg * Math.PI) / 180;
    const fwdX = Math.sin(camRad), fwdY = -Math.cos(camRad);
    const rightX = Math.cos(camRad), rightY = Math.sin(camRad);
    if (state.keys.w) { state.camX += fwdX * panSpd; state.camY += fwdY * panSpd; }
    if (state.keys.s) { state.camX -= fwdX * panSpd; state.camY -= fwdY * panSpd; }
    if (state.keys.d) { state.camX += rightX * panSpd; state.camY += rightY * panSpd; }
    if (state.keys.a) { state.camX -= rightX * panSpd; state.camY -= rightY * panSpd; }
  } else if (state.turntableSpin && !state.orbitDrag) {
    state.orbitDeg = (state.orbitDeg + dt * 45) % 360;
    orbitSlider.value = String(Math.round(state.orbitDeg));
    orbitOut.textContent = `${Math.round(state.orbitDeg)}°`;
  }

  ctx.setTransform(state.dpr, 0, 0, state.dpr, 0, 0);
  ctx.imageSmoothingEnabled = false;
  ctx.fillStyle = state.night ? '#0a1222' : '#7a6c50';
  ctx.fillRect(0, 0, state.cssW, state.cssH);

  const s = state.scale;
  const camRad = (state.orbitDeg * Math.PI) / 180;

  if (state.mode === 'turntable') {
    if (state.selectedEntry) {
      const vol = state.loaded.get(state.selectedEntry.key);
      if (vol) {
        const r = getRenderedStack(vol, camRad, state.squash, state.spacing, state.scanZ, state.outline, state.teamRgb);
        const ox = Math.round(state.cssW * 0.5 - r.cx * s);
        const oy = Math.round(state.cssH * 0.60 - r.baseY * s);
        ctx.drawImage(r.canvas, ox, oy, r.canvas.width * s, r.canvas.height * s);
      }
    }
  } else {
    drawRotatingWorldGrid();

    // Move order markers
    for (let i = state.markers.length - 1; i >= 0; i--) {
      const m = state.markers[i];
      m.t += dt;
      if (m.t > 0.65) { state.markers.splice(i, 1); continue; }
      const p = worldToScreen(m.wx, m.wy);
      const rad = (6 + m.t * 18) * (s * 0.4);
      ctx.strokeStyle = `rgba(122,255,155,${(1 - m.t / 0.65).toFixed(2)})`;
      ctx.lineWidth = 1.5;
      ctx.beginPath();
      ctx.ellipse(p.sx, p.sy, rad, rad * state.squash, 0, 0, TAU);
      ctx.stroke();
    }

    const projected = [];
    for (const u of state.units) {
      if (u.tx !== null && u.ty !== null) {
        const dx = u.tx - u.x, dy = u.ty - u.y;
        const dist = Math.hypot(dx, dy);
        if (dist > 1.5) {
          const targetH = Math.atan2(dy, dx);
          const diff = ((((targetH - u.heading) % TAU) + TAU + Math.PI) % TAU) - Math.PI;
          u.heading = ((((u.heading + Math.max(-dt * 4.5, Math.min(dt * 4.5, diff))) % TAU) + TAU) % TAU);
          const spd = 62 * dt;
          u.x += (dx / dist) * Math.min(dist, spd);
          u.y += (dy / dist) * Math.min(dist, spd);
        } else { u.tx = null; u.ty = null; }
      }
      const p = worldToScreen(u.x, u.y);
      projected.push({ u, sx: p.sx, sy: p.sy });
    }
    projected.sort((a, b) => a.sy - b.sy);

    for (const p of projected) {
      const vol = p.u.vol;
      if (p.u.selected) {
        const ringR = Math.hypot(vol.w, vol.h) * 0.42 * s;
        ctx.strokeStyle = '#7acef5';
        ctx.lineWidth = 2;
        ctx.beginPath();
        ctx.ellipse(p.sx, p.sy, ringR, ringR * state.squash, 0, 0, TAU);
        ctx.stroke();
      }
      const r = getRenderedStack(vol, p.u.heading + camRad, state.squash, state.spacing, vol.n, state.outline, p.u.teamRgb);
      ctx.drawImage(r.canvas, Math.round(p.sx - r.cx * s), Math.round(p.sy - r.baseY * s), r.canvas.width * s, r.canvas.height * s);
    }

    if (state.dragBox) {
      const b = state.dragBox;
      ctx.lineWidth = 1;
      ctx.strokeStyle = '#7acef5';
      ctx.fillStyle = 'rgba(122,206,245,0.16)';
      const x = Math.min(b.x0, b.x1), y = Math.min(b.y0, b.y1);
      const w = Math.abs(b.x1 - b.x0), h = Math.abs(b.y1 - b.y0);
      ctx.fillRect(x, y, w, h);
      ctx.strokeRect(x, y, w, h);
    }
  }
  requestAnimationFrame(frame);
}

canvas.addEventListener('contextmenu', (e) => e.preventDefault());
canvas.addEventListener('wheel', (e) => {
  e.preventDefault();
  const dir = e.deltaY < 0 ? 1 : -1;
  state.scale = Math.max(1, Math.min(6, state.scale + dir));
  document.getElementById('scale').value = String(state.scale);
  document.getElementById('scaleOut').textContent = `${state.scale}x`;
}, { passive: false });

canvas.addEventListener('pointerdown', (e) => {
  const rect = canvas.getBoundingClientRect();
  const mx = e.clientX - rect.left, my = e.clientY - rect.top;
  if (state.mode === 'turntable') {
    state.orbitDrag = { x: mx, y: my, orbit: state.orbitDeg, squash: state.squash };
    return;
  }
  if (e.button === 1) {
    state.panDrag = { x: mx, y: my, camX: state.camX, camY: state.camY };
    return;
  }
  if (e.button === 2) {
    const w = screenToWorld(mx, my);
    state.markers.push({ wx: w.wx, wy: w.wy, t: 0 });
    const sel = state.units.filter((u) => u.selected);
    sel.forEach((u, i) => {
      const angle = (i / Math.max(1, sel.length)) * TAU;
      const spread = sel.length > 1 ? 34 : 0;
      u.tx = w.wx + Math.cos(angle) * spread;
      u.ty = w.wy + Math.sin(angle) * spread;
    });
  } else if (e.button === 0) {
    state.dragBox = { x0: mx, y0: my, x1: mx, y1: my, shift: e.shiftKey };
  }
});

canvas.addEventListener('pointermove', (e) => {
  const rect = canvas.getBoundingClientRect();
  const mx = e.clientX - rect.left, my = e.clientY - rect.top;
  if (state.orbitDrag) {
    state.orbitDeg = ((state.orbitDrag.orbit + (mx - state.orbitDrag.x) * 0.6) % 360 + 360) % 360;
    state.squash = Math.max(0.45, Math.min(1.0, state.orbitDrag.squash + (my - state.orbitDrag.y) * 0.002));
    orbitSlider.value = String(Math.round(state.orbitDeg));
    orbitOut.textContent = `${Math.round(state.orbitDeg)}°`;
    document.getElementById('squash').value = state.squash.toFixed(2);
    document.getElementById('squashOut').textContent = state.squash.toFixed(2);
    return;
  }
  if (state.panDrag) {
    const a = screenToWorld(state.panDrag.x, state.panDrag.y);
    const b = screenToWorld(mx, my);
    state.camX = state.panDrag.camX - (b.wx - a.wx);
    state.camY = state.panDrag.camY - (b.wy - a.wy);
    return;
  }
  if (state.dragBox) {
    state.dragBox.x1 = mx;
    state.dragBox.y1 = my;
  }
});

function clearPointerDrags() {
  state.orbitDrag = null;
  state.panDrag = null;
  state.dragBox = null;
}

window.addEventListener('pointerup', () => {
  state.orbitDrag = null;
  state.panDrag = null;
  if (!state.dragBox) return;
  const b = state.dragBox;
  const isClick = Math.hypot(b.x1 - b.x0, b.y1 - b.y0) < 5;
  const x0 = Math.min(b.x0, b.x1), x1 = Math.max(b.x0, b.x1);
  const y0 = Math.min(b.y0, b.y1), y1 = Math.max(b.y0, b.y1);
  const s = state.scale;

  if (isClick) {
    // Pick frontmost unit (highest screen Y) under cursor.
    let best = null, bestSy = -Infinity;
    for (const u of state.units) {
      const p = worldToScreen(u.x, u.y);
      const halfW = Math.max(14, Math.hypot(u.vol.w, u.vol.h) * 0.38 * s);
      const heightPx = Math.max(20, u.vol.n * state.spacing * s + halfW * state.squash);
      if (b.x1 >= p.sx - halfW && b.x1 <= p.sx + halfW && b.y1 >= p.sy - heightPx && b.y1 <= p.sy + halfW * state.squash) {
        if (p.sy > bestSy) { bestSy = p.sy; best = u; }
      }
    }
    if (!b.shift) state.units.forEach((u) => { u.selected = false; });
    if (best) best.selected = b.shift ? !best.selected : true;
  } else {
    for (const u of state.units) {
      const p = worldToScreen(u.x, u.y);
      const halfW = Math.hypot(u.vol.w, u.vol.h) * 0.35 * s;
      const heightPx = u.vol.n * state.spacing * s;
      const overlaps = (p.sx + halfW >= x0) && (p.sx - halfW <= x1) && (p.sy + halfW * 0.5 >= y0) && (p.sy - heightPx <= y1);
      if (b.shift) { if (overlaps) u.selected = true; }
      else u.selected = overlaps;
    }
  }
  state.dragBox = null;
});
window.addEventListener('pointercancel', clearPointerDrags);
window.addEventListener('blur', () => {
  clearPointerDrags();
  for (const k of Object.keys(state.keys)) state.keys[k] = false;
});

window.addEventListener('keydown', (e) => {
  if (e.target && e.target.closest && e.target.closest('input,textarea,select')) return;
  if (e.code === 'KeyQ') state.keys.q = true;
  if (e.code === 'KeyE') state.keys.e = true;
  if (e.code === 'KeyW' || e.code === 'ArrowUp') state.keys.w = true;
  if (e.code === 'KeyS' || e.code === 'ArrowDown') state.keys.s = true;
  if (e.code === 'KeyA' || e.code === 'ArrowLeft') state.keys.a = true;
  if (e.code === 'KeyD' || e.code === 'ArrowRight') state.keys.d = true;
  if (e.code === 'Delete' || e.code === 'Backspace') {
    state.units = state.units.filter((u) => !u.selected);
  }
});
window.addEventListener('keyup', (e) => {
  if (e.code === 'KeyQ') state.keys.q = false;
  if (e.code === 'KeyE') state.keys.e = false;
  if (e.code === 'KeyW' || e.code === 'ArrowUp') state.keys.w = false;
  if (e.code === 'KeyS' || e.code === 'ArrowDown') state.keys.s = false;
  if (e.code === 'KeyA' || e.code === 'ArrowLeft') state.keys.a = false;
  if (e.code === 'KeyD' || e.code === 'ArrowRight') state.keys.d = false;
});

document.querySelectorAll('[data-mode]').forEach((btn) => {
  btn.onclick = () => {
    state.mode = btn.dataset.mode;
    document.querySelectorAll('[data-mode]').forEach((b) => b.setAttribute('aria-pressed', String(b === btn)));
    syncHud();
  };
});
document.getElementById('playBtn').onclick = (e) => {
  state.turntableSpin = !state.turntableSpin;
  e.target.setAttribute('aria-pressed', String(state.turntableSpin));
};
document.getElementById('squash').oninput = (e) => {
  state.squash = Number(e.target.value);
  document.getElementById('squashOut').textContent = state.squash.toFixed(2);
};
document.getElementById('scale').oninput = (e) => {
  state.scale = Number(e.target.value);
  document.getElementById('scaleOut').textContent = `${state.scale}x`;
};
orbitSlider.oninput = (e) => {
  state.orbitDeg = Number(e.target.value);
  orbitOut.textContent = `${state.orbitDeg}°`;
};
document.getElementById('spacing').oninput = (e) => {
  state.spacing = Number(e.target.value);
  document.getElementById('spacingOut').textContent = `${state.spacing.toFixed(2)}×`;
};
scanSlider.oninput = (e) => {
  state.scanZ = Number(e.target.value);
  scanOut.textContent = state.scanZ >= Number(scanSlider.max) ? 'ALL' : `Z-${String(state.scanZ).padStart(2, '0')}`;
};
document.querySelectorAll('#factionBar .swatch').forEach((btn) => {
  btn.onclick = () => {
    document.querySelectorAll('#factionBar .swatch').forEach((b) => b.setAttribute('aria-pressed', String(b === btn)));
    state.teamRgb = btn.dataset.rgb ? btn.dataset.rgb.split(',').map(Number) : null;
    for (const u of state.units) {
      if (u.selected) u.teamRgb = state.teamRgb ? [...state.teamRgb] : null;
    }
  };
});
document.getElementById('outlineBtn').onclick = (e) => {
  state.outline = !state.outline;
  e.target.setAttribute('aria-pressed', String(state.outline));
};
document.getElementById('nightBtn').onclick = (e) => {
  state.night = !state.night;
  e.target.setAttribute('aria-pressed', String(state.night));
};
document.getElementById('spawnBtn').onclick = () => {
  if (state.selectedEntry) spawnUnit(state.selectedEntry);
};
document.getElementById('clearBtn').onclick = () => { state.units = []; };
document.getElementById('search').oninput = (e) => renderList(e.target.value);

async function init() {
  syncHud();
  try {
    const res = await fetch('manifest.json');
    if (!res.ok) throw new Error(`HTTP ${res.status} fetching manifest.json`);
    const manifest = await res.json();
    // Sort primary hulls/buildings first so users see real Generals units right away!
    state.entries = (manifest.entries || []).slice().sort((a, b) => {
      if (a.is_primary_mesh !== b.is_primary_mesh) return a.is_primary_mesh ? -1 : 1;
      return a.model_name.localeCompare(b.model_name) || a.mesh_index - b.mesh_index;
    });
    const uniqueModels = new Set(state.entries.map((e) => e.model_name)).size;
    statsEl.textContent = `${uniqueModels} models (${state.entries.length} parts) · ${formatBytes(manifest.total_png_bytes)} (vs 4 GB desktop)`;
    renderList();

    // Auto-spawn up to 6 distinct primary models (one per unique model_name).
    const seen = new Set();
    const featured = [];
    for (const e of state.entries) {
      if (seen.has(e.model_name)) continue;
      seen.add(e.model_name);
      featured.push(e);
      if (featured.length >= 6) break;
    }
    if (featured.length > 0) {
      state.selectedEntry = featured[0];
      scanSlider.max = String(featured[0].slice_count);
      scanSlider.value = String(featured[0].slice_count);
      state.scanZ = featured[0].slice_count;
      updateActiveItemClass();
      for (let i = 0; i < featured.length; i++) {
        await spawnUnit(featured[i], (i - (featured.length - 1) * 0.5) * 64, (i % 2 === 0 ? -28 : 28));
      }
      if (state.units[0]) state.units[0].selected = true;
    }
  } catch (err) {
    console.error(err);
    statsEl.textContent = 'Serve this folder over HTTP: python3 -m http.server 8080';
    showError(err.message);
  }
  requestAnimationFrame(frame);
}
init();
</script>
</body>
</html>
"##;

fn needs_copy(src: &Path, dst: &Path) -> bool {
    let Ok(src_meta) = fs::metadata(src) else {
        return false;
    };
    let Ok(dst_meta) = fs::metadata(dst) else {
        return true;
    };
    if src_meta.len() != dst_meta.len() {
        return true;
    }
    match (src_meta.modified(), dst_meta.modified()) {
        (Ok(sm), Ok(dm)) => sm > dm,
        _ => true,
    }
}

/// Write a self-contained Chrome 2D Sprite-Stack sandbox (`index.html` + `manifest.json` + PNG strips).
///
/// Updates modified PNGs atomically and prunes stale orphan PNGs from `out_dir`.
pub fn export_chrome_bundle(
    cache_dir: &Path,
    out_dir: &Path,
    manifest: &SpriteCacheManifest,
) -> std::io::Result<()> {
    fs::create_dir_all(out_dir)?;

    let same_dir = match (fs::canonicalize(cache_dir), fs::canonicalize(out_dir)) {
        (Ok(a), Ok(b)) => a == b,
        _ => cache_dir == out_dir,
    };

    let mut seq = 1u64;
    if !same_dir {
        let mut expected_pngs = HashSet::with_capacity(manifest.entries.len());
        for entry in &manifest.entries {
            expected_pngs.insert(entry.png_file.as_str());
            let src = cache_dir.join(&entry.png_file);
            let dst = out_dir.join(&entry.png_file);
            if src.exists() && needs_copy(&src, &dst) {
                let bytes = fs::read(&src)?;
                write_file_atomic(&dst, &bytes, seq)?;
                seq += 1;
            }
        }
        // Prune stale PNG strips that are no longer in the manifest.
        if let Ok(read_dir) = fs::read_dir(out_dir) {
            for item in read_dir.flatten() {
                let path = item.path();
                if path.extension().and_then(|e| e.to_str()) == Some("png") {
                    if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                        if !expected_pngs.contains(name) {
                            let _ = fs::remove_file(&path);
                        }
                    }
                }
            }
        }
        let manifest_bytes = serde_json::to_vec_pretty(manifest)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        write_file_atomic(&out_dir.join("manifest.json"), &manifest_bytes, seq)?;
        seq += 1;
    }

    write_file_atomic(
        &out_dir.join("index.html"),
        CHROME_PLAYER_HTML.as_bytes(),
        seq,
    )?;
    Ok(())
}
