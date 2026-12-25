// Docked bottom-center timeline scrubber bar for deterministic replay of
// `generals.frame_trace.v2` traces and `generals.scene_pack.v1` offline packs.

import { EFFECTS, type PreviewKind } from '../protocol/CombatPreview.ts';
import type { TimelineController } from '../protocol/TracePlayer.ts';

export class TimelineBar {
  private readonly el: HTMLElement;
  private readonly playBtn: HTMLButtonElement;
  private readonly slider: HTMLInputElement;
  private readonly frameLabel: HTMLElement;
  private readonly effectSelect: HTMLSelectElement;
  private readonly sourceLabel: HTMLElement;
  private readonly speedSelect: HTMLSelectElement;
  private readonly loopCheck: HTMLInputElement;
  private timeline: TimelineController | null = null;
  private dragging = false;

  constructor(root: HTMLElement, private readonly onExit: () => void, onEffect: (kind: PreviewKind) => void) {
    this.el = document.createElement('div');
    this.el.className = 'timeline-bar interactive hidden';
    this.el.innerHTML = `
      <div class="timeline-top">
        <span class="timeline-source" id="tl-source">Replay</span>
        <select class="hud-select" id="tl-effect" aria-label="Combat effect" hidden></select>
        <span class="timeline-frame" id="tl-frame">0 / 0</span>
        <label class="timeline-loop"><input type="checkbox" id="tl-loop" checked /> Loop</label>
        <button class="hud-btn" id="tl-exit">Exit Replay</button>
      </div>
      <div class="timeline-controls">
        <button class="hud-btn primary" id="tl-play">Pause</button>
        <button class="hud-btn" id="tl-prev" title="Step back 1 frame">&lt;</button>
        <input type="range" id="tl-slider" min="0" max="1" step="1" value="0" />
        <button class="hud-btn" id="tl-next" title="Step forward 1 frame">&gt;</button>
        <select class="hud-select" id="tl-speed" title="Playback speed">
          <option value="0.25">0.25×</option>
          <option value="0.5">0.5×</option>
          <option value="1" selected>1×</option>
          <option value="2">2×</option>
          <option value="4">4×</option>
        </select>
      </div>
    `;
    root.appendChild(this.el);

    this.effectSelect = this.el.querySelector('#tl-effect')!;
    const labels: Record<PreviewKind, string> = {
      nuke: 'Nuclear strike', missile: 'Missile volley', explosion: 'Chain reaction',
      toxin: 'Toxin clouds', radiation: 'Radiation',
    };
    for (const kind of EFFECTS) this.effectSelect.add(new Option(labels[kind], kind));
    this.effectSelect.addEventListener('change', () => onEffect(EFFECTS[this.effectSelect.selectedIndex]));
    this.playBtn = this.el.querySelector('#tl-play')!;
    this.slider = this.el.querySelector('#tl-slider')!;
    this.frameLabel = this.el.querySelector('#tl-frame')!;
    this.sourceLabel = this.el.querySelector('#tl-source')!;
    this.speedSelect = this.el.querySelector('#tl-speed')!;
    this.loopCheck = this.el.querySelector('#tl-loop')!;

    this.playBtn.addEventListener('click', () => {
      if (!this.timeline) return;
      this.timeline.setPlaying(!this.timeline.playing);
      this.sync();
    });
    this.el.querySelector('#tl-prev')!.addEventListener('click', () => {
      if (!this.timeline) return;
      this.timeline.step(-1);
      this.sync();
    });
    this.el.querySelector('#tl-next')!.addEventListener('click', () => {
      if (!this.timeline) return;
      this.timeline.step(1);
      this.sync();
    });
    this.slider.addEventListener('pointerdown', () => {
      this.dragging = true;
    });
    this.slider.addEventListener('pointerup', () => {
      this.dragging = false;
    });
    this.slider.addEventListener('input', () => {
      if (!this.timeline) return;
      this.timeline.seek(Number(this.slider.value));
      this.sync(true);
    });
    this.speedSelect.addEventListener('change', () => {
      if (!this.timeline) return;
      this.timeline.speed = Number(this.speedSelect.value);
    });
    this.loopCheck.addEventListener('change', () => {
      if (!this.timeline) return;
      this.timeline.loop = this.loopCheck.checked;
    });
    this.el.querySelector('#tl-exit')!.addEventListener('click', () => {
      this.onExit();
    });
  }

  attach(timeline: TimelineController | null, effect?: PreviewKind): void {
    this.effectSelect.hidden = !effect;
    this.sourceLabel.hidden = !!effect;
    if (effect) this.effectSelect.value = effect;
    this.timeline = timeline;
    if (!timeline) {
      this.el.classList.add('hidden');
      return;
    }
    this.slider.min = String(timeline.firstFrame);
    this.slider.max = String(timeline.finalFrame);
    this.slider.value = String(Math.round(timeline.tick));
    this.sourceLabel.textContent = timeline.source.label;
    this.loopCheck.checked = timeline.loop;
    this.speedSelect.value = String(timeline.speed);
    this.el.classList.remove('hidden');
    this.sync();
  }

  sync(forceSlider = false): void {
    const tl = this.timeline;
    if (!tl) return;
    this.playBtn.textContent = tl.playing ? 'Pause' : 'Play';
    this.playBtn.classList.toggle('active', !tl.playing);
    const cur = Math.round(tl.tick);
    this.frameLabel.textContent = `Frame ${cur} / ${tl.finalFrame}`;
    if (!this.dragging || forceSlider) {
      this.slider.value = String(cur);
    }
  }
}
