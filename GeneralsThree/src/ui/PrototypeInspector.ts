// Collapsible live prototyping drawer (F1):
// - Lighting & Post-FX sliders (sun azimuth/elevation, intensities, fog, exposure, contrast, saturation)
// - Shader debug modes (Lit, Wireframe, Normals, Tile IDs, Height Heatmap, Shroud)
// - Water optics (caustics, foam, clarity, wave speed)
// - W3D Model Lab tab: search & inspect ANY retail W3D model with house-color swatches

import type { EngineClient } from '../protocol/EngineClient.ts';
import type { GeneralsRenderer } from '../renderer/GeneralsRenderer.ts';
import type { TerrainDebugMode } from '../renderer/terrain/TerrainRenderer.ts';

const HOUSE_SWATCHES: { label: string; color: [number, number, number, number]; hex: string }[] = [
  { label: 'USA Blue', color: [0.22, 0.52, 0.96, 1], hex: '#3884f5' },
  { label: 'China Red', color: [0.88, 0.24, 0.20, 1], hex: '#e03d33' },
  { label: 'GLA Green', color: [0.20, 0.72, 0.34, 1], hex: '#33b857' },
  { label: 'Gold', color: [0.92, 0.74, 0.28, 1], hex: '#ebbd47' },
  { label: 'Purple', color: [0.64, 0.36, 0.84, 1], hex: '#a35cd6' },
  { label: 'Neutral', color: [0.7, 0.74, 0.78, 1], hex: '#b3bdc7' },
];

export interface ReplayInspectorCallbacks {
  onLoadTraceFile: (file: File) => void;
  onLoadSampleTrace: () => void;
  onLoadPackFolder: (files: FileList) => void;
  onPreviewEffects: () => void;
  onLoadLocalPack: () => void;
  onRunBenchmark: () => Promise<string>;
}

export class PrototypeInspector {
  private readonly panel: HTMLElement;
  private open = false;
  private activeTab: 'render' | 'lab' | 'replay' = 'render';
  private selectedHouseColor: [number, number, number, number] = HOUSE_SWATCHES[0].color;
  private currentModelName = '';
  private modelListEl!: HTMLElement;
  private modelMetaEl!: HTMLElement;
  private modelSearchEl!: HTMLInputElement;
  private perfLiveEl!: HTMLElement;
  private benchOutEl!: HTMLElement;
  private lastBenchJson = '';
  private searchTimer: number | null = null;

  constructor(
    root: HTMLElement,
    private readonly renderer: GeneralsRenderer,
    private readonly client: EngineClient,
    private readonly onModeRequest: (mode: 'battle' | 'lab') => void,
    private readonly replayCb: ReplayInspectorCallbacks,
  ) {
    this.panel = document.createElement('div');
    this.panel.className = 'inspector-panel hidden';
    this.panel.innerHTML = `
      <div class="inspector-header">
        <h2>Prototype Inspector</h2>
        <button class="hud-btn" id="insp-close">Close</button>
      </div>
      <div class="inspector-tabs">
        <button class="inspector-tab active" data-tab="render">Renderer</button>
        <button class="inspector-tab" data-tab="lab">W3D Lab</button>
        <button class="inspector-tab" data-tab="replay">Replay &amp; Perf</button>
      </div>
      <div class="inspector-body" id="insp-tab-render">
        <div class="insp-section">
          <div class="insp-section-title">Graphics</div>
          <div class="insp-row">
            <label for="insp-quality">Quality</label>
            <select class="hud-select" id="insp-quality">
              <option value="auto">Automatic</option>
              <option value="low">Low</option>
              <option value="medium">Medium</option>
              <option value="high">High</option>
            </select>
          </div>
          <div class="insp-row">
            <label>Debug View</label>
            <select class="hud-select" id="insp-debug-mode">
              <option value="0">Lit (PBR-lite)</option>
              <option value="1">Wireframe</option>
              <option value="2">World Normals</option>
              <option value="3">Tile Class IDs</option>
              <option value="4">Height Heatmap</option>
              <option value="5">FOW Shroud</option>
            </select>
          </div>
          <div class="insp-check">
            <span>Fog of War Shroud</span>
            <input type="checkbox" id="insp-fow" checked />
          </div>
          <div class="insp-check">
            <span>Real-time Shadows</span>
            <input type="checkbox" id="insp-shadows" checked />
          </div>
          <div class="insp-check">
            <span>Load Retail W3D Models</span>
            <input type="checkbox" id="insp-w3d" checked />
          </div>
          <div class="insp-row">
            <label>Health Bars</label>
            <select class="hud-select" id="insp-hp-mode">
              <option value="selected" selected>Selected / Hover</option>
              <option value="damaged">Damaged</option>
              <option value="always">Always</option>
              <option value="hover">Hover Only</option>
            </select>
          </div>
        </div>

        <div class="insp-section">
          <div class="insp-section-title">Lighting &amp; Atmosphere</div>
          ${this.slider('insp-sun-az', 'Sun Azimuth', -180, 180, 1, renderer.lighting.sunAzimuthDeg, '°')}
          ${this.slider('insp-sun-el', 'Sun Elevation', 8, 88, 1, renderer.lighting.sunElevationDeg, '°')}
          ${this.slider('insp-sun-int', 'Sun Intensity', 0, 3, 0.05, renderer.lighting.sunIntensity)}
          ${this.slider('insp-amb-int', 'Ambient', 0, 2, 0.05, renderer.lighting.ambientIntensity)}
          <div class="insp-check">
            <span>Distance Fog</span>
            <input type="checkbox" id="insp-fog" ${renderer.lighting.fogEnabled ? 'checked' : ''} />
          </div>
          ${this.slider('insp-fov', 'Camera FOV', 22, 75, 1, renderer.cameraCtrl.fov, '°')}
          <div class="insp-check">
            <span>Free Camera (Unclamp)</span>
            <input type="checkbox" id="insp-freecam" />
          </div>
        </div>

        <div class="insp-section">
          <div class="insp-section-title">Water Optics</div>
          ${this.slider('insp-caustics', 'Caustics', 0, 2.5, 0.05, renderer.water.settings.caustics)}
          ${this.slider('insp-foam', 'Shore Foam', 0, 2.5, 0.05, renderer.water.settings.foam)}
          ${this.slider('insp-clarity', 'Clarity', 0, 1.8, 0.05, renderer.water.settings.clarity)}
          ${this.slider('insp-waves', 'Wave Speed', 0, 3.0, 0.05, renderer.water.settings.waveSpeed)}
        </div>

        <div class="insp-section">
          <div class="insp-section-title">Post-Processing</div>
          <div class="insp-check">
            <span>Enable Post Pass</span>
            <input type="checkbox" id="insp-post" checked />
          </div>
          <div class="insp-check">
            <span>Edge smoothing (FXAA)</span>
            <input type="checkbox" id="insp-fxaa" checked />
          </div>
          ${this.slider('insp-ao', 'Contact shading', 0, 1.5, 0.05, renderer.post.settings.occlusion)}
          ${this.slider('insp-exposure', 'Exposure', 0.4, 2.2, 0.05, renderer.post.settings.exposure)}
          ${this.slider('insp-contrast', 'Contrast', 0.6, 1.6, 0.02, renderer.post.settings.contrast)}
          ${this.slider('insp-sat', 'Saturation', 0, 2.0, 0.02, renderer.post.settings.saturation)}
          ${this.slider('insp-vig', 'Vignette', 0, 0.6, 0.02, renderer.post.settings.vignette)}
        </div>
      </div>

      <div class="inspector-body" id="insp-tab-lab" style="display:none">
        <div class="insp-section">
          <div class="insp-section-title">House Color Swatch</div>
          <div class="swatch-bar" id="lab-swatches"></div>
          <div class="insp-check">
            <span>Auto-Spin Turntable</span>
            <input type="checkbox" id="lab-spin" checked />
          </div>
        </div>

        <div class="insp-section">
          <div class="insp-section-title">Retail W3D Models</div>
          <input class="insp-input" id="lab-search" type="search" placeholder="Search W3D (e.g. AVDozer, Tank, Jet)..." />
          <div class="model-list" id="lab-model-list">
            <div class="model-item">Connect Rust bridge to browse retail W3Ds…</div>
          </div>
        </div>

        <div class="insp-section">
          <div class="insp-section-title">Selected Model Info</div>
          <div class="model-meta" id="lab-model-meta">No model loaded.</div>
        </div>
      </div>

      <div class="inspector-body" id="insp-tab-replay" style="display:none">
        <div class="insp-section">
          <div class="insp-section-title">GPU Backend</div>
          <div class="model-meta" id="insp-backend-info">Active: ${renderer.backendLabel}</div>
          <div class="insp-btn-row">
            <button class="hud-btn" id="insp-use-webgl2">WebGL 2</button>
            <button class="hud-btn" id="insp-use-webgpu">Hybrid</button>
            <button class="hud-btn" id="insp-use-native">Native WebGPU</button>
          </div>
        </div>

        <div class="insp-section">
          <div class="insp-section-title">Trace &amp; Offline Pack Replay</div>
          <div class="insp-btn-stack">
            <button class="hud-btn primary" id="insp-effects">Preview Combat Effects</button>
            <button class="hud-btn" id="insp-sample-trace">Load Sample Trace (300f)</button>
            <button class="hud-btn" id="insp-open-trace">Open Trace JSON (.json)</button>
            <input type="file" id="insp-trace-file" accept=".json,application/json" style="display:none" />
            <button class="hud-btn" id="insp-local-pack">Load Local Lone Eagle Pack</button>
            <button class="hud-btn" id="insp-open-pack">Open Pack Folder</button>
            <input type="file" id="insp-pack-dir" webkitdirectory directory multiple style="display:none" />
          </div>
        </div>

        <div class="insp-section">
          <div class="insp-section-title">Performance Benchmark</div>
          <div class="model-meta" id="insp-perf-live">Waiting for frames…</div>
          <div class="insp-btn-row">
            <button class="hud-btn primary" id="insp-run-bench">Run 180f Bench</button>
            <button class="hud-btn" id="insp-copy-bench">Copy JSON</button>
          </div>
          <div class="model-meta" id="insp-bench-out">No benchmark run yet.</div>
        </div>
      </div>
    `;
    root.appendChild(this.panel);

    this.modelListEl = this.panel.querySelector('#lab-model-list')!;
    this.modelMetaEl = this.panel.querySelector('#lab-model-meta')!;
    this.modelSearchEl = this.panel.querySelector('#lab-search')!;
    this.perfLiveEl = this.panel.querySelector('#insp-perf-live')!;
    this.benchOutEl = this.panel.querySelector('#insp-bench-out')!;

    this.wireControls();
    this.buildSwatches();
  }

  syncLighting(): void {
    const { sunAzimuthDeg, sunElevationDeg, fogEnabled } = this.renderer.lighting;
    for (const [id, value] of [['insp-sun-az', sunAzimuthDeg], ['insp-sun-el', sunElevationDeg]] as const) {
      this.panel.querySelector<HTMLInputElement>(`#${id}`)!.value = String(value);
      this.panel.querySelector(`#${id}-val`)!.textContent = `${value}°`;
    }
    this.panel.querySelector<HTMLInputElement>('#insp-fog')!.checked = fogEnabled;
  }

  private slider(id: string, label: string, min: number, max: number, step: number, val: number, unit = ''): string {
    return `
      <div class="insp-row">
        <label for="${id}">${label}</label>
        <input type="range" id="${id}" min="${min}" max="${max}" step="${step}" value="${val}" />
        <span class="mono-val" id="${id}-val">${Number(val).toFixed(step >= 1 ? 0 : 2)}${unit}</span>
      </div>
    `;
  }

  private bindSlider(id: string, onChange: (val: number) => void, unit = '', decimals = 2): void {
    const input = this.panel.querySelector(`#${id}`) as HTMLInputElement;
    const out = this.panel.querySelector(`#${id}-val`)!;
    input.addEventListener('input', () => {
      const v = Number(input.value);
      out.textContent = `${v.toFixed(decimals)}${unit}`;
      onChange(v);
    });
  }

  private buildSwatches(): void {
    const bar = this.panel.querySelector('#lab-swatches')!;
    HOUSE_SWATCHES.forEach((sw, idx) => {
      const el = document.createElement('button');
      el.className = `swatch${idx === 0 ? ' active' : ''}`;
      el.title = sw.label;
      el.style.background = sw.hex;
      el.addEventListener('click', () => {
        bar.querySelectorAll('.swatch').forEach((n) => n.classList.remove('active'));
        el.classList.add('active');
        this.selectedHouseColor = sw.color;
        if (this.currentModelName) {
          void this.inspectModel(this.currentModelName);
        }
      });
      bar.appendChild(el);
    });
  }

  private wireControls(): void {
    this.panel.querySelector('#insp-close')!.addEventListener('click', () => this.setOpen(false));

    this.panel.querySelectorAll('.inspector-tab').forEach((tabBtn) => {
      tabBtn.addEventListener('click', () => {
        const tab = (tabBtn as HTMLElement).dataset.tab as 'render' | 'lab' | 'replay';
        this.selectTab(tab);
      });
    });

    const quality = this.panel.querySelector<HTMLSelectElement>('#insp-quality')!;
    quality.value = this.renderer.quality.mode;
    quality.addEventListener('change', () => {
      this.renderer.setQuality(quality.value);
      const url = new URL(location.href);
      if (quality.value === 'auto') url.searchParams.delete('quality');
      else url.searchParams.set('quality', quality.value);
      history.replaceState(history.state, '', url);
    });
    const switchBackend = (target: 'webgl2' | 'webgpu' | 'webgpu-native') => {
      const url = new URL(window.location.href);
      url.searchParams.set('backend', target);
      window.location.href = url.toString();
    };
    this.panel.querySelector('#insp-use-native')!.addEventListener('click', () => switchBackend('webgpu-native'));
    this.panel.querySelector('#insp-use-webgl2')!.addEventListener('click', () => switchBackend('webgl2'));
    this.panel.querySelector('#insp-use-webgpu')!.addEventListener('click', () => switchBackend('webgpu'));
    this.panel.querySelector('#insp-sample-trace')!.addEventListener('click', () => this.replayCb.onLoadSampleTrace());
    this.panel.querySelector('#insp-effects')!.addEventListener('click', () => this.replayCb.onPreviewEffects());
    this.panel.querySelector('#insp-local-pack')!.addEventListener('click', () => this.replayCb.onLoadLocalPack());

    const traceInput = this.panel.querySelector('#insp-trace-file') as HTMLInputElement;
    this.panel.querySelector('#insp-open-trace')!.addEventListener('click', () => traceInput.click());
    traceInput.addEventListener('change', () => {
      const file = traceInput.files?.[0];
      if (file) this.replayCb.onLoadTraceFile(file);
      traceInput.value = '';
    });

    const packInput = this.panel.querySelector('#insp-pack-dir') as HTMLInputElement;
    this.panel.querySelector('#insp-open-pack')!.addEventListener('click', () => packInput.click());
    packInput.addEventListener('change', () => {
      if (packInput.files && packInput.files.length > 0) {
        this.replayCb.onLoadPackFolder(packInput.files);
      }
      packInput.value = '';
    });

    this.panel.querySelector('#insp-run-bench')!.addEventListener('click', () => {
      this.benchOutEl.textContent = 'Running 180-frame benchmark…';
      void this.replayCb.onRunBenchmark().then((json) => {
        this.lastBenchJson = json;
        this.benchOutEl.textContent = json;
      });
    });
    this.panel.querySelector('#insp-copy-bench')!.addEventListener('click', () => {
      if (!this.lastBenchJson) return;
      void navigator.clipboard?.writeText(this.lastBenchJson);
    });

    (this.panel.querySelector('#insp-debug-mode') as HTMLSelectElement).addEventListener('change', (e) => {
      this.renderer.setTerrainDebugMode(Number((e.target as HTMLSelectElement).value) as TerrainDebugMode);
    });
    (this.panel.querySelector('#insp-fow') as HTMLInputElement).addEventListener('change', (e) => {
      this.renderer.fow.setEnabled((e.target as HTMLInputElement).checked);
    });
    (this.panel.querySelector('#insp-shadows') as HTMLInputElement).addEventListener('change', (e) => {
      this.renderer.lighting.shadowsEnabled = (e.target as HTMLInputElement).checked;
      this.renderer.applyLightingSettings();
    });
    (this.panel.querySelector('#insp-w3d') as HTMLInputElement).addEventListener('change', (e) => {
      this.renderer.entities.useRealW3DModels = (e.target as HTMLInputElement).checked;
    });
    (this.panel.querySelector('#insp-hp-mode') as HTMLSelectElement).addEventListener('change', (e) => {
      this.renderer.overlay.healthBarMode = (e.target as HTMLSelectElement).value as 'selected' | 'damaged' | 'always' | 'hover';
    });
    (this.panel.querySelector('#insp-fog') as HTMLInputElement).addEventListener('change', (e) => {
      this.renderer.lighting.fogEnabled = (e.target as HTMLInputElement).checked;
      this.renderer.applyLightingSettings();
    });
    (this.panel.querySelector('#insp-freecam') as HTMLInputElement).addEventListener('change', (e) => {
      this.renderer.cameraCtrl.freeCam = (e.target as HTMLInputElement).checked;
    });
    (this.panel.querySelector('#insp-post') as HTMLInputElement).addEventListener('change', (e) => {
      this.renderer.post.settings.enabled = (e.target as HTMLInputElement).checked;
    });
    (this.panel.querySelector('#lab-spin') as HTMLInputElement).addEventListener('change', (e) => {
      this.renderer.cameraCtrl.turntableSpin = (e.target as HTMLInputElement).checked;
    });

    this.bindSlider('insp-sun-az', (v) => { this.renderer.lighting.sunAzimuthDeg = v; this.renderer.applyLightingSettings(); }, '°', 0);
    this.bindSlider('insp-sun-el', (v) => { this.renderer.lighting.sunElevationDeg = v; this.renderer.applyLightingSettings(); }, '°', 0);
    this.bindSlider('insp-sun-int', (v) => { this.renderer.lighting.sunIntensity = v; this.renderer.applyLightingSettings(); });
    this.bindSlider('insp-amb-int', (v) => { this.renderer.lighting.ambientIntensity = v; this.renderer.applyLightingSettings(); });
    this.bindSlider('insp-fov', (v) => { this.renderer.cameraCtrl.setFov(v); }, '°', 0);

    this.bindSlider('insp-caustics', (v) => { this.renderer.water.settings.caustics = v; });
    this.bindSlider('insp-foam', (v) => { this.renderer.water.settings.foam = v; });
    this.bindSlider('insp-clarity', (v) => { this.renderer.water.settings.clarity = v; });
    this.bindSlider('insp-waves', (v) => { this.renderer.water.settings.waveSpeed = v; });

    this.panel.querySelector<HTMLInputElement>('#insp-fxaa')!.addEventListener('change', (e) => {
      this.renderer.post.settings.antialias = (e.target as HTMLInputElement).checked;
    });
    this.bindSlider('insp-ao', (v) => { this.renderer.post.settings.occlusion = v; });
    this.bindSlider('insp-exposure', (v) => { this.renderer.post.settings.exposure = v; });
    this.bindSlider('insp-contrast', (v) => { this.renderer.post.settings.contrast = v; });
    this.bindSlider('insp-sat', (v) => { this.renderer.post.settings.saturation = v; });
    this.bindSlider('insp-vig', (v) => { this.renderer.post.settings.vignette = v; });

    this.modelSearchEl.addEventListener('input', () => {
      if (this.searchTimer !== null) window.clearTimeout(this.searchTimer);
      this.searchTimer = window.setTimeout(() => {
        void this.refreshModelList(this.modelSearchEl.value);
      }, 180);
    });
  }

  toggle(): void {
    this.setOpen(!this.open);
  }

  setOpen(open: boolean): void {
    this.open = open;
    this.panel.classList.toggle('hidden', !open);
    document.body.classList.toggle('inspector-open', open);
  }

  selectTab(tab: 'render' | 'lab' | 'replay'): void {
    this.activeTab = tab;
    this.panel.querySelectorAll('.inspector-tab').forEach((btn) => {
      btn.classList.toggle('active', (btn as HTMLElement).dataset.tab === tab);
    });
    (this.panel.querySelector('#insp-tab-render') as HTMLElement).style.display = tab === 'render' ? 'flex' : 'none';
    (this.panel.querySelector('#insp-tab-lab') as HTMLElement).style.display = tab === 'lab' ? 'flex' : 'none';
    (this.panel.querySelector('#insp-tab-replay') as HTMLElement).style.display = tab === 'replay' ? 'flex' : 'none';
    if (tab === 'lab') {
      this.onModeRequest('lab');
      void this.refreshModelList(this.modelSearchEl.value);
    } else {
      this.onModeRequest('battle');
    }
  }

  get currentTab(): 'render' | 'lab' | 'replay' {
    return this.activeTab;
  }

  updatePerf(): void {
    if (!this.open || this.activeTab !== 'replay') return;
    const p = this.renderer.lastPerf;
    if (!p) return;
    this.perfLiveEl.textContent = [
      `Backend:    ${p.backend} (${p.mode})`,
      `Quality:    ${this.renderer.quality.profile.name}`,
      `FPS / Avg:  ${p.fps} fps · ${p.avgFrameMs.toFixed(2)} ms`,
      `p50/p95/99: ${p.p50FrameMs.toFixed(2)} / ${p.p95FrameMs.toFixed(2)} / ${p.p99FrameMs.toFixed(2)} ms`,
      `Draw Calls: ${p.drawCalls} · Tris: ${p.triangles.toLocaleString()}`,
      `Objects:    ${p.entities} · Geos: ${p.geometries} · Tex: ${p.textures}`,
    ].join('\n');
  }

  async refreshModelList(query = ''): Promise<void> {
    const models = await this.client.fetchModelList(query, 150);
    this.modelListEl.innerHTML = '';
    if (models.length === 0) {
      const empty = document.createElement('div');
      empty.className = 'model-item';
      empty.textContent = 'No W3D models returned (is Rust bridge running?).';
      this.modelListEl.appendChild(empty);
      return;
    }
    for (const name of models) {
      const el = document.createElement('div');
      el.className = `model-item${name === this.currentModelName ? ' active' : ''}`;
      el.textContent = name;
      el.addEventListener('click', () => {
        this.modelListEl.querySelectorAll('.model-item').forEach((n) => n.classList.remove('active'));
        el.classList.add('active');
        void this.inspectModel(name);
      });
      this.modelListEl.appendChild(el);
    }
    if (!this.currentModelName && models.length > 0) {
      const preferred = models.find((m) => /avdozer|avcrusad|abcmdcntr|nvoverl/i.test(m)) ?? models[0];
      void this.inspectModel(preferred);
    }
  }

  async inspectModel(name: string): Promise<void> {
    this.currentModelName = name;
    this.modelMetaEl.textContent = `Loading ${name}…`;
    const wire = await this.renderer.loadLabModel(name, this.selectedHouseColor);
    if (!wire) {
      this.modelMetaEl.textContent = `Could not load ${name}.`;
      return;
    }
    const tris = Math.round(wire.meshes.reduce((a, m) => a + m.indexCount / 3, 0));
    const texCount = new Set(wire.meshes.map((m) => m.material.textureName).filter(Boolean)).size;
    const pivotCount = wire.hierarchy?.pivots.length ?? 0;
    const animNames = wire.animations.map((a) => a.name).join(', ') || 'none';
    this.modelMetaEl.textContent = [
      `Model:      ${wire.name}`,
      `Meshes:     ${wire.meshes.length} (${tris.toLocaleString()} tris)`,
      `Textures:   ${texCount}`,
      `Bones:      ${pivotCount}`,
      `Animations: ${animNames}`,
      `Bounds:     [${wire.boundsMin.map((v) => v.toFixed(1)).join(', ')}] → [${wire.boundsMax.map((v) => v.toFixed(1)).join(', ')}]`,
    ].join('\n');
  }
}
