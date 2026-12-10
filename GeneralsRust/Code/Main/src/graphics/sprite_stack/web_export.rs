//! Chrome-ready standalone 2D Sprite-Stack RTS Sandbox & Asset Viewer exporter.
//!
//! Exports cached Generals 2D slice-strip PNGs + `manifest.json` + a zero-dependency
//! HTML5 Canvas 2D player (`index.html`) directly modeled after
//! `danielwh2/sprite-stacking` (`scripts/viewer.html`).
//!
//! Instead of shipping a 4 GB 3D desktop install, the exported Chrome bundle is
//! typically a few megabytes of compressed 2D slice-strip PNGs and runs at 60 FPS
//! in Chrome using nearest-neighbor sprite stacking (`imageSmoothingEnabled = false`),
//! symmetric `(w - 1) * 0.5` pivots, single-pass 1px outer silhouettes, projected
//! shadows, and live RTS box-selection + move commands.

use super::cache::SpriteCacheManifest;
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
  .app { display: grid; grid-template-columns: 280px 1fr; height: 100%; }
  aside { background: var(--panel); border-right: 1px solid var(--border); display: flex; flex-direction: column; overflow: hidden; }
  header { padding: 14px 16px; border-bottom: 1px solid var(--border); background: #0a1424; }
  header h1 { font-size: 14px; color: var(--gold); letter-spacing: 0.06em; text-transform: uppercase; }
  header p { font-size: 11px; color: var(--muted); margin-top: 3px; }
  .controls { padding: 12px 14px; border-bottom: 1px solid var(--border); display: grid; gap: 8px; }
  .row { display: flex; gap: 6px; align-items: center; justify-content: space-between; }
  button { background: #142642; color: var(--text); border: 1px solid var(--border); border-radius: 3px; padding: 5px 9px; font: inherit; font-size: 11px; cursor: pointer; }
  button:hover { border-color: var(--accent); background: #1d375e; }
  button[aria-pressed="true"] { background: #1f4875; border-color: var(--gold); color: #fff; }
  input[type="range"] { width: 120px; accent-color: var(--accent); }
  input[type="search"] { width: 100%; background: #081222; color: var(--text); border: 1px solid var(--border); border-radius: 3px; padding: 6px 8px; font: inherit; font-size: 12px; }
  .list { flex: 1; overflow-y: auto; padding: 6px; }
  .item { display: flex; justify-content: space-between; align-items: center; padding: 6px 8px; border-radius: 3px; cursor: pointer; border-left: 2px solid transparent; }
  .item:hover { background: #152844; }
  .item.active { background: #1c3a63; border-left-color: var(--accent); }
  .item small { color: var(--muted); font-size: 10px; }
  main { position: relative; overflow: hidden; display: flex; flex-direction: column; }
  canvas { width: 100%; height: 100%; display: block; image-rendering: pixelated; cursor: crosshair; }
  .hud { position: absolute; left: 14px; bottom: 14px; background: #081222d8; border: 1px solid var(--border); padding: 8px 12px; border-radius: 4px; font-size: 11px; color: var(--muted); pointer-events: none; }
  .hud strong { color: var(--gold); }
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
      </div>
      <div class="row">
        <label>Pitch <span id="squashOut">0.72</span></label>
        <input id="squash" type="range" min="0.45" max="1.00" step="0.01" value="0.72" />
      </div>
      <div class="row">
        <label>Scale <span id="scaleOut">3x</span></label>
        <input id="scale" type="range" min="1" max="6" step="1" value="3" />
      </div>
      <div class="row">
        <label>Orbit <span id="orbitOut">0°</span></label>
        <input id="orbit" type="range" min="0" max="359" step="1" value="0" />
      </div>
      <div class="row">
        <button id="spawnBtn">+ Spawn Unit</button>
        <button id="outlineBtn" aria-pressed="true">1px Ink</button>
        <button id="nightBtn" aria-pressed="false">Night</button>
      </div>
      <input id="search" type="search" placeholder="Filter Generals models…" />
    </div>
    <div class="list" id="modelList"></div>
  </aside>
  <main>
    <canvas id="stage"></canvas>
    <div class="hud" id="hud">
      <strong>Battlefield:</strong> Left-drag box select · Right-click move · Q/E rotate camera · Click model on left to inspect or spawn
    </div>
  </main>
</div>
<script>
const canvas = document.getElementById('stage');
const ctx = canvas.getContext('2d');
const statsEl = document.getElementById('stats');
const listEl = document.getElementById('modelList');
const hudEl = document.getElementById('hud');

const state = {
  mode: 'battle',
  entries: [],
  loaded: new Map(),
  selectedEntry: null,
  squash: 0.72,
  scale: 3,
  orbitDeg: 0,
  turntableDeg: 35,
  outline: true,
  night: false,
  units: [],
  dragBox: null,
  keys: { q: false, e: false },
};

const scratch = document.createElement('canvas');
const sctx = scratch.getContext('2d', { willReadFrequently: true });

function loadImage(src) {
  return new Promise((resolve, reject) => {
    const img = new Image();
    img.onload = () => resolve(img);
    img.onerror = reject;
    img.src = src;
  });
}

async function ensureEntry(entry) {
  if (state.loaded.has(entry.key)) return state.loaded.get(entry.key);
  const img = await loadImage(entry.png_file);
  if (img.width % entry.slice_count !== 0) {
    console.warn('Strip width mismatch for', entry.key);
  }
  const c = document.createElement('canvas');
  c.width = img.width;
  c.height = img.height;
  const g = c.getContext('2d', { willReadFrequently: true });
  g.drawImage(img, 0, 0);
  const data = g.getImageData(0, 0, img.width, img.height).data;
  const vol = { entry, data, stripW: img.width, w: entry.slice_width, h: entry.slice_height, n: entry.slice_count };
  state.loaded.set(entry.key, vol);
  return vol;
}

// Crisp nearest-neighbor software stack rasterizer (symmetric pivot + 1px outline)
function rasterizeStack(vol, angleRad, squash, spacing, outline) {
  const diag = Math.ceil(Math.hypot(vol.w, vol.h)) + 6;
  const outW = diag;
  const outH = Math.ceil(diag * squash + vol.n * spacing) + 10;
  if (scratch.width !== outW || scratch.height !== outH) {
    scratch.width = outW;
    scratch.height = outH;
  }
  const imgData = sctx.createImageData(outW, outH);
  const dst = imgData.data;
  const cx = (outW - 1) * 0.5;
  const baseY = outH - Math.ceil(diag * squash * 0.5) - 4;
  const halfW = (vol.w - 1) * 0.5;
  const halfH = (vol.h - 1) * 0.5;
  const ca = Math.cos(-angleRad), sa = Math.sin(-angleRad);
  const invSquash = 1.0 / Math.max(0.25, squash);

  // Projected ground shadow at z = 0
  for (let sy = 0; sy < outH; sy++) {
    const dy = (sy - (baseY + 2)) * invSquash;
    for (let sx = 0; sx < outW; sx++) {
      const dx = sx - (cx + 2);
      const ux = Math.round(dx * ca - dy * sa + halfW);
      const uy = Math.round(dx * sa + dy * ca + halfH);
      if (ux < 0 || ux >= vol.w || uy < 0 || uy >= vol.h) continue;
      const off = (uy * vol.stripW + ux) * 4;
      if (vol.data[off + 3] > 127) {
        const d = (sy * outW + sx) * 4;
        dst[d] = 8; dst[d + 1] = 14; dst[d + 2] = 24; dst[d + 3] = 95;
      }
    }
  }

  // Bottom-to-top slices
  for (let z = 0; z < vol.n; z++) {
    const liftY = baseY - z * spacing;
    const zOffX = z * vol.w;
    const shade = (state.night ? 0.65 : 0.92) + (z / Math.max(1, vol.n - 1)) * 0.16;
    const minY = Math.max(0, Math.floor(liftY - diag * squash * 0.52));
    const maxY = Math.min(outH - 1, Math.ceil(liftY + diag * squash * 0.52));
    for (let sy = minY; sy <= maxY; sy++) {
      const dy = (sy - liftY) * invSquash;
      for (let sx = 0; sx < outW; sx++) {
        const dx = sx - cx;
        const ux = Math.round(dx * ca - dy * sa + halfW);
        const uy = Math.round(dx * sa + dy * ca + halfH);
        if (ux < 0 || ux >= vol.w || uy < 0 || uy >= vol.h) continue;
        const off = (uy * vol.stripW + zOffX + ux) * 4;
        if (vol.data[off + 3] > 127) {
          const d = (sy * outW + sx) * 4;
          dst[d] = Math.min(255, vol.data[off] * shade);
          dst[d + 1] = Math.min(255, vol.data[off + 1] * shade);
          dst[d + 2] = Math.min(255, vol.data[off + 2] * shade);
          dst[d + 3] = 255;
        }
      }
    }
  }

  // Single-pass 1px ink outline around the finished silhouette (never per-slice)
  if (outline) {
    const copy = new Uint8ClampedArray(dst);
    for (let y = 1; y < outH - 1; y++) {
      for (let x = 1; x < outW - 1; x++) {
        const idx = (y * outW + x) * 4;
        if (copy[idx + 3] === 255) continue;
        if (
          copy[((y - 1) * outW + x) * 4 + 3] === 255 ||
          copy[((y + 1) * outW + x) * 4 + 3] === 255 ||
          copy[(y * outW + x - 1) * 4 + 3] === 255 ||
          copy[(y * outW + x + 1) * 4 + 3] === 255
        ) {
          dst[idx] = 10; dst[idx + 1] = 15; dst[idx + 2] = 24; dst[idx + 3] = 235;
        }
      }
    }
  }
  sctx.putImageData(imgData, 0, 0);
  return { canvas: scratch, cx, baseY };
}

async function spawnUnit(entry, x, y) {
  const vol = await ensureEntry(entry);
  state.units.push({
    vol,
    x: x ?? (Math.random() - 0.5) * 260,
    y: y ?? (Math.random() - 0.5) * 160,
    tx: null, ty: null,
    heading: Math.random() * Math.PI * 2,
    selected: false,
  });
}

function renderList(filter = '') {
  const q = filter.trim().toLowerCase();
  listEl.innerHTML = '';
  for (const e of state.entries) {
    if (q && !e.model_name.toLowerCase().includes(q) && !e.mesh_name.toLowerCase().includes(q)) continue;
    const div = document.createElement('div');
    div.className = 'item' + (state.selectedEntry === e ? ' active' : '');
    div.innerHTML = `<span>${e.model_name}<br><small>${e.mesh_name || 'mesh ' + e.mesh_index} · ${e.slice_width}×${e.slice_height}×${e.slice_count}</small></span><small>${(e.png_bytes / 1024).toFixed(1)} KB</small>`;
    div.onclick = async () => {
      state.selectedEntry = e;
      await ensureEntry(e);
      renderList(document.getElementById('search').value);
    };
    listEl.appendChild(div);
  }
}

let lastT = performance.now();
function frame(now) {
  const dt = Math.min(0.05, (now - lastT) / 1000);
  lastT = now;

  if (state.keys.q) state.orbitDeg = (state.orbitDeg - dt * 75 + 360) % 360;
  if (state.keys.e) state.orbitDeg = (state.orbitDeg + dt * 75) % 360;
  if (state.mode === 'turntable') state.turntableDeg = (state.turntableDeg + dt * 48) % 360;

  const rect = canvas.getBoundingClientRect();
  const cw = Math.max(320, Math.floor(rect.width));
  const ch = Math.max(240, Math.floor(rect.height));
  if (canvas.width !== cw || canvas.height !== ch) { canvas.width = cw; canvas.height = ch; }

  ctx.imageSmoothingEnabled = false;
  ctx.fillStyle = state.night ? '#0a1222' : '#7a6c50';
  ctx.fillRect(0, 0, cw, ch);

  // Subtle tactical grid
  const s = state.scale;
  ctx.strokeStyle = state.night ? 'rgba(122,206,245,0.08)' : 'rgba(28,24,18,0.12)';
  ctx.lineWidth = 1;
  const step = 32 * s;
  for (let x = (cw / 2) % step; x < cw; x += step) { ctx.beginPath(); ctx.moveTo(x, 0); ctx.lineTo(x, ch); ctx.stroke(); }
  for (let y = (ch / 2) % step; y < ch; y += step) { ctx.beginPath(); ctx.moveTo(0, y); ctx.lineTo(cw, y); ctx.stroke(); }

  const camRad = (state.orbitDeg * Math.PI) / 180;
  const ca = Math.cos(camRad), sa = Math.sin(camRad);

  if (state.mode === 'turntable' && state.selectedEntry) {
    const vol = state.loaded.get(state.selectedEntry.key);
    if (vol) {
      const r = rasterizeStack(vol, (state.turntableDeg * Math.PI) / 180, state.squash, 1.0, state.outline);
      const ox = Math.round(cw * 0.5 - r.cx * s);
      const oy = Math.round(ch * 0.58 - r.baseY * s);
      ctx.drawImage(r.canvas, ox, oy, r.canvas.width * s, r.canvas.height * s);
    }
  } else {
    // Update & Y-sort battlefield units
    const projected = [];
    for (const u of state.units) {
      if (u.tx !== null && u.ty !== null) {
        const dx = u.tx - u.x, dy = u.ty - u.y;
        const dist = Math.hypot(dx, dy);
        if (dist > 2) {
          const targetH = Math.atan2(dy, dx);
          let diff = ((targetH - u.heading + Math.PI * 3) % (Math.PI * 2)) - Math.PI;
          u.heading += Math.max(-dt * 4.5, Math.min(dt * 4.5, diff));
          const spd = 62 * dt;
          u.x += (dx / dist) * Math.min(dist, spd);
          u.y += (dy / dist) * Math.min(dist, spd);
        } else { u.tx = null; u.ty = null; }
      }
      const rx = u.x * ca - u.y * sa;
      const ry = u.x * sa + u.y * ca;
      const sx = cw * 0.5 + rx * s;
      const sy = ch * 0.5 + ry * state.squash * s;
      projected.push({ u, sx, sy });
    }
    projected.sort((a, b) => a.sy - b.sy);

    for (const p of projected) {
      if (p.u.selected) {
        ctx.strokeStyle = '#7acef5';
        ctx.lineWidth = 2;
        ctx.beginPath();
        ctx.ellipse(p.sx, p.sy, 18 * s * 0.5, 18 * s * 0.5 * state.squash, 0, 0, Math.PI * 2);
        ctx.stroke();
      }
      const r = rasterizeStack(p.u.vol, p.u.heading + camRad, state.squash, 1.0, state.outline);
      ctx.drawImage(r.canvas, Math.round(p.sx - r.cx * s), Math.round(p.sy - r.baseY * s), r.canvas.width * s, r.canvas.height * s);
    }

    if (state.dragBox) {
      const b = state.dragBox;
      ctx.strokeStyle = '#7acef5';
      ctx.fillStyle = 'rgba(122,206,245,0.15)';
      const x = Math.min(b.x0, b.x1), y = Math.min(b.y0, b.y1);
      const w = Math.abs(b.x1 - b.x0), h = Math.abs(b.y1 - b.y0);
      ctx.fillRect(x, y, w, h);
      ctx.strokeRect(x, y, w, h);
    }
  }
  requestAnimationFrame(frame);
}

canvas.addEventListener('contextmenu', (e) => e.preventDefault());
canvas.addEventListener('pointerdown', (e) => {
  const rect = canvas.getBoundingClientRect();
  const mx = e.clientX - rect.left, my = e.clientY - rect.top;
  if (e.button === 2 && state.mode === 'battle') {
    const camRad = -(state.orbitDeg * Math.PI) / 180;
    const rx = (mx - canvas.width * 0.5) / state.scale;
    const ry = (my - canvas.height * 0.5) / (state.scale * state.squash);
    const wx = rx * Math.cos(camRad) - ry * Math.sin(camRad);
    const wy = rx * Math.sin(camRad) + ry * Math.cos(camRad);
    const sel = state.units.filter((u) => u.selected);
    sel.forEach((u, i) => {
      const angle = (i / Math.max(1, sel.length)) * Math.PI * 2;
      const spread = sel.length > 1 ? 26 : 0;
      u.tx = wx + Math.cos(angle) * spread;
      u.ty = wy + Math.sin(angle) * spread;
    });
  } else if (e.button === 0 && state.mode === 'battle') {
    state.dragBox = { x0: mx, y0: my, x1: mx, y1: my };
  }
});
canvas.addEventListener('pointermove', (e) => {
  if (!state.dragBox) return;
  const rect = canvas.getBoundingClientRect();
  state.dragBox.x1 = e.clientX - rect.left;
  state.dragBox.y1 = e.clientY - rect.top;
});
window.addEventListener('pointerup', () => {
  if (!state.dragBox) return;
  const b = state.dragBox;
  const x0 = Math.min(b.x0, b.x1) - 18, x1 = Math.max(b.x0, b.x1) + 18;
  const y0 = Math.min(b.y0, b.y1) - 18, y1 = Math.max(b.y0, b.y1) + 18;
  const camRad = (state.orbitDeg * Math.PI) / 180;
  const ca = Math.cos(camRad), sa = Math.sin(camRad);
  for (const u of state.units) {
    const rx = u.x * ca - u.y * sa;
    const ry = u.x * sa + u.y * ca;
    const sx = canvas.width * 0.5 + rx * state.scale;
    const sy = canvas.height * 0.5 + ry * state.squash * state.scale;
    u.selected = sx >= x0 && sx <= x1 && sy >= y0 && sy <= y1;
  }
  state.dragBox = null;
});

window.addEventListener('keydown', (e) => {
  if (e.code === 'KeyQ') state.keys.q = true;
  if (e.code === 'KeyE') state.keys.e = true;
});
window.addEventListener('keyup', (e) => {
  if (e.code === 'KeyQ') state.keys.q = false;
  if (e.code === 'KeyE') state.keys.e = false;
});

document.querySelectorAll('[data-mode]').forEach((btn) => {
  btn.onclick = () => {
    state.mode = btn.dataset.mode;
    document.querySelectorAll('[data-mode]').forEach((b) => b.setAttribute('aria-pressed', String(b === btn)));
  };
});
document.getElementById('squash').oninput = (e) => {
  state.squash = Number(e.target.value);
  document.getElementById('squashOut').textContent = state.squash.toFixed(2);
};
document.getElementById('scale').oninput = (e) => {
  state.scale = Number(e.target.value);
  document.getElementById('scaleOut').textContent = `${state.scale}x`;
};
document.getElementById('orbit').oninput = (e) => {
  state.orbitDeg = Number(e.target.value);
  document.getElementById('orbitOut').textContent = `${state.orbitDeg}°`;
};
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
document.getElementById('search').oninput = (e) => renderList(e.target.value);

async function init() {
  try {
    const res = await fetch('manifest.json');
    const manifest = await res.json();
    state.entries = manifest.entries || [];
    const kb = (manifest.total_png_bytes / 1024).toFixed(1);
    statsEl.textContent = `${state.entries.length} stacked models · ${kb} KB total (vs 4 GB desktop)`;
    renderList();
    if (state.entries.length > 0) {
      state.selectedEntry = state.entries[0];
      await ensureEntry(state.selectedEntry);
      // Spawn up to 6 diverse cached models on the battlefield immediately!
      for (let i = 0; i < Math.min(6, state.entries.length); i++) {
        await spawnUnit(state.entries[i], (i - 2.5) * 48, (i % 2 === 0 ? -24 : 24));
      }
      if (state.units[0]) state.units[0].selected = true;
      renderList();
    }
  } catch (err) {
    statsEl.textContent = 'Run a local HTTP server in this folder (python3 -m http.server) to load manifest.json';
  }
  requestAnimationFrame(frame);
}
init();
</script>
</body>
</html>
"##;

/// Write a self-contained Chrome 2D Sprite-Stack sandbox (`index.html` + `manifest.json` + PNG strips).
pub fn export_chrome_bundle(
    cache_dir: &Path,
    out_dir: &Path,
    manifest: &SpriteCacheManifest,
) -> std::io::Result<()> {
    fs::create_dir_all(out_dir)?;
    if cache_dir != out_dir {
        for entry in &manifest.entries {
            let src = cache_dir.join(&entry.png_file);
            let dst = out_dir.join(&entry.png_file);
            if src.exists() && !dst.exists() {
                fs::copy(&src, &dst)?;
            }
        }
        let manifest_bytes = serde_json::to_vec_pretty(manifest)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        fs::write(out_dir.join("manifest.json"), manifest_bytes)?;
    }
    fs::write(out_dir.join("index.html"), CHROME_PLAYER_HTML)?;
    Ok(())
}
