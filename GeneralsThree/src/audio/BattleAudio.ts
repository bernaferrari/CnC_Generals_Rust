import { Vector3, type Camera } from 'three';
import type { CombatScene } from '../renderer/vfx/CombatScene.ts';
import { missileScale } from '../renderer/vfx/CombatHistory.ts';
import type { WireFrame } from '../protocol/types.ts';

const preference = 'generals-three.sound';
const clamp = (n: number) => Math.max(-1, Math.min(1, n));

/** Non-musical effects built from filtered noise and short pressure impulses.
 * Listen to the visible interpolated scene, never the hidden replay future. */
export class BattleAudio {
  private context?: AudioContext;
  private master?: GainNode;
  private noise?: AudioBuffer;
  private enabled = false;
  private readonly sources = new Set<AudioScheduledSourceNode>();
  private readonly last = new Map<string, number>();
  private readonly point = new Vector3();
  private time = -1;
  private revision = -1;
  private paused = true;
  private nextHiss = 0;

  constructor(private button: HTMLButtonElement) {
    try { this.enabled = localStorage.getItem(preference) === 'on'; } catch { /* storage unavailable */ }
    this.label();
    button.addEventListener('click', () => {
      this.enabled = !this.enabled;
      try { localStorage.setItem(preference, this.enabled ? 'on' : 'off'); } catch { /* private window */ }
      if (this.enabled) this.unlock();
      else this.stop();
      this.label();
    });
    window.addEventListener('pointerdown', this.unlock);
    window.addEventListener('keydown', this.unlock);
    document.addEventListener('visibilitychange', () => { if (document.hidden) this.stop(); });
  }

  private label(): void {
    this.button.textContent = this.enabled ? 'Sound on' : 'Sound off';
    this.button.setAttribute('aria-pressed', String(this.enabled));
    this.button.classList.toggle('active', this.enabled);
  }

  private unlock = (): void => {
    if (!this.enabled) return;
    if (!this.context) {
      const ctx = this.context = new AudioContext();
      this.master = ctx.createGain();
      this.master.gain.value = 0.42;
      const compressor = ctx.createDynamicsCompressor();
      compressor.threshold.value = -18;
      compressor.ratio.value = 6;
      this.master.connect(compressor).connect(ctx.destination);
      this.noise = ctx.createBuffer(1, ctx.sampleRate * 3, ctx.sampleRate);
      const samples = this.noise.getChannelData(0);
      for (let i = 0; i < samples.length; i++) samples[i] = 2 * Math.random() - 1;
    }
    if (this.context.state === 'suspended') void this.context.resume();
  };

  private stop(): void {
    for (const s of this.sources) s.stop();
    this.sources.clear();
    this.last.clear();
    this.nextHiss = 0;
    this.paused = true;
  }

  private sound(pan: number, volume: number, delay: number, duration: number,
    startHz: number, endHz: number, thump = false): void {
    const c = this.context!;
    if (this.sources.size >= 48 || volume < 0.004) return;
    const t = c.currentTime + delay;
    const panner = c.createStereoPanner();
    panner.pan.value = clamp(pan);
    const envelope = c.createGain();
    envelope.gain.setValueAtTime(0, t);
    envelope.gain.linearRampToValueAtTime(volume, t + Math.min(0.012, duration * 0.08));
    envelope.gain.exponentialRampToValueAtTime(0.0001, t + duration);
    envelope.connect(panner).connect(this.master!);
    let source: AudioScheduledSourceNode;
    let frequency: AudioParam;
    if (thump) {
      const pulse = c.createOscillator();
      pulse.connect(envelope);
      frequency = pulse.frequency;
      source = pulse;
    } else {
      const noise = c.createBufferSource();
      noise.buffer = this.noise!;
      noise.loop = true;
      const filter = c.createBiquadFilter();
      filter.type = 'lowpass';
      filter.Q.value = 1.2;
      noise.connect(filter).connect(envelope);
      frequency = filter.frequency;
      source = noise;
    }
    frequency.setValueAtTime(startHz, t);
    frequency.exponentialRampToValueAtTime(endHz, t + duration);
    this.sources.add(source);
    source.onended = () => { this.sources.delete(source); panner.disconnect(); };
    source.start(t);
    source.stop(t + duration);
  }

  update(frame: WireFrame | null, scene: CombatScene, camera: Camera): void {
    if (!this.enabled || !this.context || this.context.state !== 'running') return;
    if (!frame || frame.simPaused || document.hidden) {
      if (!this.paused) this.stop();
      return;
    }
    const t = scene.time;
    if (this.revision !== frame.worldRevision || t < this.time || t - this.time > 0.75) this.stop();
    if (!this.paused && t === this.time) return;
    this.revision = frame.worldRevision;
    this.time = t;
    for (const [key, age] of this.last) if (age < t - 4) this.last.delete(key);
    for (const b of scene.blasts) {
      const key = 'b' + b.id;
      if (b.age > 0.28 || b.age < 0 || this.last.has(key)) continue;
      this.last.set(key, t);
      if (this.paused && b.age > 0.05) continue;
      const range = camera.position.distanceTo(b.position);
      const pan = this.point.copy(b.position).project(camera).x;
      const level = 1 / (1 + (range / 530) ** 2);
      const delay = Math.min(0.7, Math.max(0, range - 250) / 1400);
      const big = b.nuclear || b.kind === 'atomic';
      const shot = b.kind === 'hit' || b.kind === 'muzzle';
      const strength = level * (big ? 1.45 : shot ? 0.18 : Math.min(1, 0.22 + b.radius / 100));
      this.sound(pan, strength, delay, big ? 1.3 : shot ? 0.11 : 0.54, shot ? 6500 : 3400, 220);
      this.sound(pan, strength * 0.64, delay, big ? 2.7 : shot ? 0.11 : 0.65, shot ? 230 : 105, big ? 26 : 44, true);
      if (big) {
        this.sound(pan, level * 2.4, delay + 0.13, 5.4, 550, 65);
        this.sound(pan * -0.5, level * 0.85, delay + 0.55, 4.5, 1000, 90);
      }
    }
    for (const p of scene.projectiles) {
      const intensity = missileScale(p);
      if (!intensity || t - (this.last.get('p' + p.id) ?? -10) < 0.21) continue;
      this.last.set('p' + p.id, t);
      const range = this.point.fromArray(p.position).distanceTo(camera.position);
      this.sound(this.point.project(camera).x, 0.17 * intensity / (1 + (range / 450) ** 2),
        0, 0.72, 2000, 480);
    }
    if (t >= this.nextHiss) {
      let strongest = 0, pan = 0, radiation = false;
      const hazard = (x: number, z: number, strength: number, nuclear: boolean) => {
        const d = this.point.set(x, 0, z).distanceTo(camera.position);
        const level = Math.min(1, strength) / (1 + (d / 320) ** 2);
        if (level <= strongest) return;
        strongest = level;
        pan = this.point.project(camera).x;
        radiation = nuclear;
      };
      if (frame.contamination) {
        for (const [x, z, r, gas, dissolved] of frame.contamination) {
          hazard(x, z, Math.max(r, gas, dissolved), r > gas + dissolved);
        }
      } else {
        for (const f of scene.fields) hazard(f.position.x, f.position.z, f.strength, f.kind === 'radiation');
      }
      if (strongest > 0.015) {
        if (radiation) this.sound(pan, 0.3 * strongest, 0, 0.025, 6300, 1200);
        else this.sound(pan, 0.07 * strongest, 0, 1.12, 5900, 700);
      }
      this.nextHiss = t + (radiation ? 0.05 + Math.random() * 0.17 : 0.32);
    }
    this.paused = false;
  }
}
