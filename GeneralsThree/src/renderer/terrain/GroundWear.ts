import * as THREE from 'three';
import type { WireFrame } from '../../protocol/types.ts';
import type { FowSystem } from '../fow/FowSystem.ts';
import type { CombatScene } from '../vfx/CombatScene.ts';

type Path = { x: number; z: number; frame: number; phase: number };
type Rut = Path & { dx: number; dz: number; gauge: number; heavy: boolean };
type Scar = { x: number; z: number; radius: number; start: number; life: number; depth: number };
const { clamp, smoothstep } = THREE.MathUtils;

// Bounded ground memory. R/G are the excavated bowl and ejecta rim,
// B is compacted tread, A is vegetation pressure (including contaminants).
// The texture is an appearance field only. It never shifts gameplay heights.
export class GroundWear {
  readonly texture: THREE.DataTexture;
  readonly uv: THREE.Vector4;
  private readonly pixels: Uint8Array;
  private readonly size: number;
  private readonly scale: number;
  private readonly paths = new Map<number, Path>();
  private readonly ruts: Rut[] = [];
  private readonly scars = new Map<string, Scar>();
  private last = -1;
  private painted = false;

  constructor(x: number, z: number, span: number) {
    this.size = Math.min(1280, Math.max(64, Math.ceil(span / 1.2)));
    this.scale = this.size / span;
    this.uv = new THREE.Vector4(x, z, 1 / span, 1 / span);
    this.pixels = new Uint8Array(this.size * this.size * 4);
    this.texture = new THREE.DataTexture(this.pixels, this.size, this.size, THREE.RGBAFormat);
    this.texture.minFilter = this.texture.magFilter = THREE.LinearFilter;
    this.texture.needsUpdate = true;
  }

  private stamp(x: number, z: number, radius: number, channel: number, strength: number): void {
    const cx = (x - this.uv.x) * this.scale - 0.5, cz = (z - this.uv.y) * this.scale - 0.5;
    const r = Math.max(1.05, radius * this.scale);
    const x0 = Math.max(0, Math.ceil(cx - r)), x1 = Math.min(this.size - 1, Math.floor(cx + r));
    const z0 = Math.max(0, Math.ceil(cz - r)), z1 = Math.min(this.size - 1, Math.floor(cz + r));
    for (let row = z0; row <= z1; ++row) {
      for (let col = x0; col <= x1; ++col) {
        const d = ((col - cx) ** 2 + (row - cz) ** 2) / (r * r);
        if (d > 1) continue;
        const p = (row * this.size + col) * 4 + channel;
        if (channel === 0) {
          const noise = ((col * 23 + row * 17) % 29) / 29;
          const q = Math.sqrt(d) * (0.95 + noise * 0.1);
          this.pixels[p] = Math.max(this.pixels[p], strength * (1 - smoothstep(q, 0.04, 0.68)));
          this.pixels[p + 1] = Math.max(this.pixels[p + 1],
            strength * (0.74 + 0.26 * noise) * (1 - smoothstep(Math.abs(q - 0.69), 0, 0.26)));
        } else {
          this.pixels[p] = Math.max(this.pixels[p], strength * (1 - smoothstep(d, 0.16, 1)));
        }
      }
    }
  }

  update(frame: WireFrame, combat: CombatScene, fow: FowSystem, height: (x: number, z: number) => number): void {
    const now = frame.frame;
    if (now < this.last) {
      this.paths.clear();
      this.ruts.length = 0;
      this.scars.clear();
      this.last = -1;
    }
    if (this.last >= 0 && now - this.last < 4) return;
    const previous = this.last;
    this.last = now;
    for (const o of frame.objects) {
      if (o.objectType !== 'vehicle' || o.destroyed || o.effectivelyStealthed || o.presentationOpacity < 0.1) continue;
      const [x, y, z] = o.position;
      if (!fow.visibleAt(x, z) || Math.abs(y - height(x, z)) > 5) continue;
      const prior = this.paths.get(o.id);
      let phase = 0;
      if (prior && prior.frame === previous && now - previous <= 15) {
        const dx = x - prior.x, dz = z - prior.z;
        const length = Math.hypot(dx, dz);
        if (length > 0.25 && length < 40) {
          const heavy = /tank|overlord|dozer|battle|crusader|paladin|maurader|marauder/i.test(o.templateName);
          const gauge = clamp(o.selectionRadius * 0.42, 3.7, 9);
          this.ruts.push({ ...prior, dx, dz, gauge, heavy });
          phase = prior.phase + length;
        } else if (length <= 0.25) {
          prior.frame = now;
          continue;
        }
      }
      this.paths.set(o.id, { x, z, frame: now, phase });
    }
    for (const [id, path] of this.paths) if (path.frame !== now) this.paths.delete(id);
    while (this.ruts.length && (this.ruts.length > 1600 || now - this.ruts[0].frame > 720)) this.ruts.shift();
    for (const strike of combat.history.strikes) {
      const { kind, start, position: { x, y, z }, radius } = strike;
      if (kind === 'muzzle' || kind === 'hit' || start > now || !fow.visibleAt(x, z)) continue;
      const key = [strike.id, start, x, z].join(':');
      if (this.scars.has(key) || y - height(x, z) > radius * 0.65) continue;
      const surface = combat.ground.surfaceAt(x, z);
      if (surface === 'water' || combat.ground.heightAt(x, z) > height(x, z) + 1) continue;
      this.scars.set(key, { x, z, start, radius: radius * (kind === 'nuclear' ? 0.72 : 0.65),
        life: kind === 'nuclear' ? 3600 : 1500, depth: kind === 'napalm' ? 0.28 : surface === 'concrete' ? 0.45 : 1 });
    }
    for (const [key, scar] of this.scars) if (now - scar.start > scar.life || this.scars.size > 128) this.scars.delete(key);
    const active = !!(this.scars.size || this.ruts.length || combat.fields.length);
    if (!active && !this.painted) return;
    this.painted = active;
    this.pixels.fill(0);
    for (const s of this.scars.values()) {
      const fade = 1 - smoothstep((now - s.start) / s.life, 0.45, 1);
      this.stamp(s.x, s.z, s.radius, 0, 255 * fade * s.depth);
      this.stamp(s.x, s.z, s.radius * 1.4, 3, 255 * fade);
    }
    for (const f of combat.fields) this.stamp(f.position.x, f.position.z, f.radius, 3, 245 * f.strength);
    for (const rut of this.ruts) {
      const length = Math.hypot(rut.dx, rut.dz);
      const steps = Math.ceil(length * this.scale * 1.6);
      const fade = 1 - smoothstep(now - rut.frame, 300, 720);
      for (let i = 0; i <= steps; ++i) {
        const t = i / steps;
        const x = rut.x + rut.dx * t, z = rut.z + rut.dz * t;
        const pressure = rut.heavy ? 215 + 39 * Math.sin((rut.phase + length * t) * 1.95) : 156;
        for (const side of [-rut.gauge, rut.gauge]) {
          this.stamp(x + side * rut.dz / length, z - side * rut.dx / length,
            rut.gauge * (rut.heavy ? 0.55 : 0.35), 2, pressure * fade);
        }
      }
    }
    this.texture.needsUpdate = true;
  }

  dispose(): void {
    this.texture.dispose();
  }
}
