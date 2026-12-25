// Compact tactical HUD: connection badge, economy/power, FPS/draw telemetry,
// sim playback controls, map switcher, minimap, selection card, and action buttons.

import type { ClientCommand, WireAction, WireFrame } from '../protocol/types.ts';
import type { RenderStats } from '../renderer/GeneralsRenderer.ts';
import { actionLabel, CommandPanel } from './CommandPanel.ts';
import { Minimap } from './Minimap.ts';
import type { RtsCameraController } from '../camera/RtsCameraController.ts';

export interface HudCallbacks {
  sendCommand: (cmd: ClientCommand) => void;
  onToggleInspector: () => void;
  onToggleLab: () => void;
  onArmAttackMove: () => void;
  onResetCamera: () => void;
  onAction: (action: WireAction) => void;
  onStartPlacement?: (templateName: string) => void;
  getSelectedIds: () => number[];
  sampleHeight: (x: number, z: number) => number;
}

const STRUCTURE_CAMEO_RE =
  /(PowerPlant|Barracks|SupplyCenter|SupplyStash|Patriot|FireBase|WarFactory|Airfield|StrategyCenter|CommandCenter|ParticleCannon|ArmsDealer|TunnelNetwork|StingerSite|Reactor|Propaganda|NuclearMissile|SpeakerTower|Palace|ScudStorm|BlackMarket|DropZone|InternetCenter)/i;

function formatTime(sec: number): string {
  const s = Math.max(0, Math.floor(sec));
  const m = Math.floor(s / 60);
  const r = s % 60;
  return `${String(m).padStart(2, '0')}:${String(r).padStart(2, '0')}`;
}

export class Hud {
  readonly minimap: Minimap;
  private readonly modeBadge: HTMLElement;
  private readonly backendBadge: HTMLElement;
  private readonly suppliesEl: HTMLElement;
  private readonly powerEl: HTMLElement;
  private readonly timeEl: HTMLElement;
  private readonly fpsEl: HTMLElement;
  private readonly callsEl: HTMLElement;
  private readonly entsEl: HTMLElement;
  private readonly pauseBtn: HTMLButtonElement;
  private readonly speedSelect: HTMLSelectElement;
  private readonly mapSelect: HTMLSelectElement;
  private readonly labBtn: HTMLButtonElement;
  private readonly mapNameEl: HTMLElement;
  private readonly selTitleEl: HTMLElement;
  private readonly selSubEl: HTMLElement;
  private readonly selHpFill: HTMLElement;
  private readonly commands: CommandPanel;
  private readonly rankButton: HTMLButtonElement;
  private promotions = false;
  private readonly selectionCard: HTMLElement;
  private readonly bottomDeck: HTMLElement;
  private lastMapListKey = '';


  constructor(root: HTMLElement, camera: RtsCameraController, cb: HudCallbacks) {
    root.innerHTML = `
      <div class="top-bar">
        <div class="hud-cluster interactive">
          <div class="brand-mark">
            <span class="brand-dot"></span>
            <span class="brand-title">GeneralsThree</span>
          </div>
          <span class="badge demo" id="hud-mode-badge">OFFLINE DEMO</span>
          <span class="badge backend" id="hud-backend-badge">WebGL 2</span>
          <div class="stat-pill"><span class="lbl">$</span><span class="val gold" id="hud-supplies">0</span></div>
          <div class="stat-pill"><span class="lbl">PWR</span><span class="val green" id="hud-power">0</span></div>
          <div class="stat-pill"><span class="lbl">TIME</span><span class="val" id="hud-time">00:00</span></div>
        </div>

        <div class="hud-cluster interactive">
          <select class="hud-select" id="hud-map-select" title="Switch map"></select>
          <button class="hud-btn" id="hud-pause-btn" title="Pause / Resume (Space)">Pause</button>
          <button class="hud-btn" id="hud-step-btn" title="Step 1 logic frame">Step</button>
          <select class="hud-select" id="hud-speed-select" title="Simulation speed">
            <option value="0.5">0.5×</option>
            <option value="1" selected>1×</option>
            <option value="2">2×</option>
            <option value="4">4×</option>
          </select>
        </div>

        <div class="hud-cluster interactive">
          <div class="stat-pill"><span class="lbl">FPS</span><span class="val" id="hud-fps">60</span></div>
          <div class="stat-pill"><span class="lbl">CALLS</span><span class="val" id="hud-calls">0</span></div>
          <div class="stat-pill"><span class="lbl">ENTS</span><span class="val" id="hud-ents">0</span></div>
          <button class="hud-btn" id="hud-sound" title="Toggle battlefield sound effects">Sound off</button>
          <button class="hud-btn" id="hud-lab-btn">Model Lab</button>
          <button class="hud-btn primary" id="hud-inspector-btn">Inspector (F1)</button>
        </div>
      </div>

      <div class="bottom-deck" id="hud-bottom-deck">
        <div class="minimap-card interactive">
          <div class="minimap-head">
            <span id="hud-map-name">Battlefield</span>
            <span>Radar</span>
          </div>
          <canvas id="minimap-canvas" width="198" height="198"></canvas>
        </div>

        <div class="selection-card interactive">
          <div class="selection-header">
            <div>
              <div class="selection-title" id="hud-sel-title">No selection</div>
              <div class="selection-sub" id="hud-sel-sub">Left-click or drag box to select units</div>
            </div>
            <div class="cmd-grid">
              <button class="hud-btn" id="cmd-attack-move" title="Attack-Move (F)">Atk-Move</button>
              <button class="hud-btn" id="cmd-stop" title="Stop (X)">Stop</button>
              <button class="hud-btn" id="cmd-home" title="Center camera (H)">Base</button>
            </div>
          </div>
          <div class="hp-bar-track"><div class="hp-bar-fill" id="hud-sel-hp" style="width:0%"></div></div>
          <button class="hud-btn" id="hud-promotions" hidden aria-pressed="false"></button>
          <div class="cameo-row" id="hud-cameo-row"></div>
        </div>

        <div class="controls-hint">
          <strong>WASD / RMB Drag</strong> Pan · <strong>Mid-Drag / Q·E</strong> Orbit<br/>
          <strong>Wheel</strong> Zoom · <strong>LMB Drag</strong> Select · <strong>RMB</strong> Order<br/>
          <strong>Space</strong> Pause · <strong>F1</strong> Prototype Inspector
        </div>
      </div>
    `;

    this.modeBadge = root.querySelector('#hud-mode-badge')!;
    this.backendBadge = root.querySelector('#hud-backend-badge')!;
    this.suppliesEl = root.querySelector('#hud-supplies')!;
    this.powerEl = root.querySelector('#hud-power')!;
    this.timeEl = root.querySelector('#hud-time')!;
    this.fpsEl = root.querySelector('#hud-fps')!;
    this.callsEl = root.querySelector('#hud-calls')!;
    this.entsEl = root.querySelector('#hud-ents')!;
    this.pauseBtn = root.querySelector('#hud-pause-btn')!;
    this.speedSelect = root.querySelector('#hud-speed-select')!;
    this.mapSelect = root.querySelector('#hud-map-select')!;
    this.labBtn = root.querySelector('#hud-lab-btn')!;
    this.mapNameEl = root.querySelector('#hud-map-name')!;
    this.selTitleEl = root.querySelector('#hud-sel-title')!;
    this.selSubEl = root.querySelector('#hud-sel-sub')!;
    this.selHpFill = root.querySelector('#hud-sel-hp')!;
    this.rankButton = root.querySelector('#hud-promotions')!;
    this.rankButton.addEventListener('click', () => {
      this.promotions = !this.promotions;
      this.rankButton.setAttribute('aria-pressed', String(this.promotions));
    });
    this.commands = new CommandPanel(root.querySelector('#hud-cameo-row')!, action => {
      if (action.kind === 'build' || (action.kind === 'legacy' && STRUCTURE_CAMEO_RE.test(action.label))) {
        cb.onStartPlacement?.(action.label);
      } else if (action.kind === 'legacy') {
        cb.sendCommand({ type: 'trainUnit', producerId: action.sourceId, templateName: action.label, quantity: 1 });
      } else {
        cb.onAction(action);
      }
    });
    this.selectionCard = root.querySelector('.selection-card')!;
    this.bottomDeck = root.querySelector('#hud-bottom-deck')!;

    const minimapCanvas = root.querySelector('#minimap-canvas') as HTMLCanvasElement;
    this.minimap = new Minimap(minimapCanvas, camera, cb.getSelectedIds, cb.sendCommand, cb.sampleHeight);

    this.pauseBtn.addEventListener('click', () => {
      const paused = this.pauseBtn.dataset.paused === '1';
      cb.sendCommand({ type: 'simControl', paused: !paused });
    });
    root.querySelector('#hud-step-btn')!.addEventListener('click', () => {
      cb.sendCommand({ type: 'simControl', paused: true, step: 1 });
    });
    this.speedSelect.addEventListener('change', () => {
      cb.sendCommand({ type: 'simControl', speed: Number(this.speedSelect.value) });
    });
    this.mapSelect.addEventListener('change', () => {
      if (this.mapSelect.value) {
        cb.sendCommand({ type: 'loadMap', mapPath: this.mapSelect.value });
      }
    });
    this.labBtn.addEventListener('click', () => cb.onToggleLab());
    root.querySelector('#hud-inspector-btn')!.addEventListener('click', () => cb.onToggleInspector());
    root.querySelector('#cmd-attack-move')!.addEventListener('click', () => cb.onArmAttackMove());
    root.querySelector('#cmd-stop')!.addEventListener('click', () => {
      const ids = cb.getSelectedIds();
      if (ids.length > 0) cb.sendCommand({ type: 'stop', ids });
    });
    root.querySelector('#cmd-home')!.addEventListener('click', () => cb.onResetCamera());
  }

  setConnectionMode(live: boolean): void {
    this.setModeLabel(live ? 'live' : 'demo');
  }

  setModeLabel(mode: 'effects' | 'live' | 'pack' | 'trace' | 'demo'): void {
    const map: Record<typeof mode, [string, string]> = {
      effects: ['EFFECTS PREVIEW', 'trace'],
      live: ['LIVE RUST BRIDGE', 'live'],
      pack: ['OFFLINE PACK', 'pack'],
      trace: ['TRACE REPLAY', 'trace'],
      demo: ['OFFLINE DEMO', 'demo'],
    };
    const [text, cls] = map[mode];
    this.modeBadge.textContent = text;
    this.modeBadge.className = `badge ${cls}`;
  }

  setBackendLabel(label: string): void {
    this.backendBadge.textContent = label;
  }

  setReplayActive(active: boolean): void {
    this.selectionCard.style.display = active ? 'none' : '';
    this.promotions = false;
    this.rankButton.setAttribute('aria-pressed', 'false');
  }

  setLabActive(active: boolean): void {
    this.labBtn.classList.toggle('active', active);
    this.bottomDeck.style.display = active ? 'none' : 'flex';
  }

  setMapName(name: string): void {
    const clean = name.replace(/\\/g, '/').split('/').pop()?.replace(/\.map$/i, '') || name;
    this.mapNameEl.textContent = clean;
  }

  setMaps(maps: string[], currentPath: string): void {
    const key = maps.join('|') + '@' + currentPath;
    if (key === this.lastMapListKey) return;
    this.lastMapListKey = key;
    this.mapSelect.innerHTML = '';
    if (maps.length === 0) {
      const opt = document.createElement('option');
      opt.value = '';
      opt.textContent = this.mapNameEl.textContent || 'Demo Map';
      this.mapSelect.appendChild(opt);
      this.mapSelect.disabled = true;
      return;
    }
    this.mapSelect.disabled = false;
    const norm = (s: string) => s.replace(/\\/g, '/').toLowerCase();
    const curNorm = norm(currentPath);
    const list = maps.slice(0, 40);
    if (currentPath && !list.some((m) => norm(m) === curNorm)) {
      list.unshift(currentPath);
    }
    for (const m of list) {
      const opt = document.createElement('option');
      opt.value = m;
      opt.textContent = m.replace(/\\/g, '/').split('/').pop()?.replace(/\.map$/i, '') ?? m;
      if (norm(m) === curNorm) opt.selected = true;
      this.mapSelect.appendChild(opt);
    }
  }

  update(
    frame: WireFrame | null,
    stats: RenderStats,
    minimapBase: HTMLCanvasElement | null,
    fowOverlay?: {
      canvas: HTMLCanvasElement | null;
      bounds: { minX: number; minZ: number; sizeX: number; sizeZ: number } | null;
      enabled: boolean;
    },
  ): void {
    this.fpsEl.textContent = String(stats.fps);
    this.callsEl.textContent = String(stats.drawCalls);
    this.entsEl.textContent = String(stats.entityCount);

    if (!frame) return;

    this.suppliesEl.textContent = frame.hud.localSupplies.toLocaleString();
    const pwr = frame.hud.localPowerProduced - frame.hud.localPowerConsumed;
    this.powerEl.textContent = `${pwr >= 0 ? '+' : ''}${pwr}`;
    this.powerEl.className = `val ${pwr >= 0 ? 'green' : 'red'}`;
    this.timeEl.textContent = formatTime(frame.timeSeconds);

    this.pauseBtn.dataset.paused = frame.simPaused ? '1' : '0';
    this.pauseBtn.textContent = frame.simPaused ? 'Play' : 'Pause';
    this.pauseBtn.classList.toggle('active', frame.simPaused);

    const selected = frame.objects.filter((o) => o.selected && !o.destroyed);
    if (selected.length === 0) {
      this.selTitleEl.textContent = 'No selection';
      this.selSubEl.textContent = `Frame ${frame.frame} · ${frame.objects.length} objects`;
      this.selHpFill.style.width = '0%';
    } else if (selected.length === 1) {
      const u = selected[0];
      this.selTitleEl.textContent = actionLabel(u.templateName);
      this.selSubEl.textContent = `${u.team} · ${u.objectType} · ${Math.round(u.healthCurrent)}/${Math.round(u.healthMax)} HP · ${u.veterancy}`;
      this.selHpFill.style.width = `${Math.round(u.healthFraction * 100)}%`;
      this.selHpFill.style.background = u.healthFraction > 0.6 ? '#4ade80' : u.healthFraction > 0.3 ? '#facc15' : '#ef4444';
    } else {
      const avg = selected.reduce((a, b) => a + b.healthFraction, 0) / selected.length;
      this.selTitleEl.textContent = `${selected.length} units selected`;
      this.selSubEl.textContent = selected.map((u) => u.templateName.replace(/^(America|China|GLA)/, '')).slice(0, 4).join(', ');
      this.selHpFill.style.width = `${Math.round(avg * 100)}%`;
      this.selHpFill.style.background = '#4ade80';
    }

    if (!this.selectionCard.style.display) {
      const hud = frame.hud;
      this.rankButton.hidden = !hud.actions?.some(a => a.kind === 'promotion');
      if (!this.rankButton.hidden) {
        const points = hud.promotionPoints ?? 0;
        const progress = Math.min(100, Math.max(0, hud.rankProgress ?? 0));
        this.rankButton.style.setProperty('--progress', progress + '%');
        this.rankButton.classList.toggle('active', points > 0 || this.promotions);
        this.rankButton.textContent = this.promotions ? '‹ Back to orders'
          : `Rank ${hud.rank} · Promotions · ${points} point${points === 1 ? '' : 's'}`;
      }
      this.commands.update(hud, this.promotions && !this.rankButton.hidden);
    }
    this.minimap.render(minimapBase, frame.objects, fowOverlay);
  }
}
