// All dimensions are world units. Shapes are evaluated at an absolute logic
// time so a pause, a dropped frame and a replay seek produce the same cloud.
import * as THREE from 'three';
import { MAX_BODIES, type GasBody } from './CombatVolumes.ts';
import type { CombatBlast, CombatField } from './CombatScene.ts';
import type { TrailPoint } from './CombatHistory.ts';
import { fieldSeed, fieldChance } from './CombatDebris.ts';

const { smoothstep, clamp } = THREE.MathUtils;
const grow = (t: number, rate: number) => 1 - Math.exp(-t * rate);
const ember = (heat: number) => new THREE.Color(heat, heat * (0.135 + 0.31 * clamp(heat / 5, 0, 1)), heat * 0.034);
const cold = new THREE.Color(0, 0, 0);
const soot = new THREE.Color(0.072, 0.061, 0.057);
const ash = new THREE.Color(0.48, 0.43, 0.39);
const steam = new THREE.Color(0.82, 0.89, 0.96);
// GameClient/effects/particle_field.rs Taint::colors, in linear light.
// Toxic clouds are yellow-green at all three tiers. The motes distinguish them.
const vapour = {
  toxin: [new THREE.Color(.44, .64, .13), new THREE.Color(.70, .90, .40)],
  anthrax: [new THREE.Color(.34, .54, .10), new THREE.Color(.62, .84, .30)],
  gamma: [new THREE.Color(.50, .58, .08), new THREE.Color(.80, .88, .30)],
};
const dust = {
  sand: new THREE.Color(0.64, 0.42, 0.21), earth: new THREE.Color(0.29, 0.225, 0.16),
  snow: new THREE.Color(0.89, 0.93, 1), water: steam, concrete: new THREE.Color(0.51, 0.47, 0.44),
};

export function hash(seed: number): number {
  let n = Math.imul(seed ^ (seed >>> 16), 0x7feb352d);
  n = Math.imul(n ^ (n >>> 15), 0x846ca68b);
  return ((n ^ (n >>> 16)) >>> 0) / 4294967296;
}

type Ground = (x: number, z: number) => number;
const up = new THREE.Vector3(0, 1, 0);
function shift(position: THREE.Vector3, y: number, wind: THREE.Vector3, t: number): THREE.Vector3 {
  return position.clone().addScaledVector(up, y).addScaledVector(wind, t);
}

export class CombatPlumes {
  readonly bodies: GasBody[] = [];
  readonly wind = new THREE.Vector3();
  private terrain: Ground = () => 0;

  get remaining(): number { return MAX_BODIES - this.bodies.length; }

  begin(terrain: Ground, wind?: [number, number]): void {
    this.bodies.length = 0;
    this.wind.set(wind?.[0] ?? 3, 0, wind?.[1] ?? 1.1).clampLength(0, 18);
    this.terrain = terrain;
  }

  private put(center: THREE.Vector3, width: number, height: number, color: THREE.Color,
    emission: THREE.Color, density: number, noise: number, seed: number,
    shape?: Pick<GasBody, 'ring' | 'roll' | 'axis' | 'vapour'>): void {
    if (density < 0.025 || width < 0.18 || height < 0.18 || !this.remaining) return;
    this.bodies.push({ center, radii: new THREE.Vector3(width, height, width), color, emission,
      density, noise, seed: hash(seed) * 100, groundY: this.terrain(center.x, center.z), ...shape });
  }

  // A rising, rolling vortex encloses the hot column. Its upper folds cool
  // first. The rim of condensing water separates and evaporates above it.
  mushroom(b: CombatBlast, neighbors: readonly CombatBlast[]): void {
    const { position: foot, id, age: t, surface } = b;
    const scale = b.nuclear ? 1 : 0.46;
    const u = t / scale;
    const opacity = 1 - smoothstep(u, 11, 25);
    if (opacity < 0.01) return;
    const head = shift(foot, (9 + 129 * grow(u, 0.63) + 1.9 * u) * scale, this.wind, t * 0.64);
    for (const other of neighbors) {
      if (other === b || !other.nuclear) continue;
      const reach = foot.distanceTo(other.position);
      const pull = (1 - smoothstep(reach, 60, 340)) * grow(t, 0.64) * (1 - smoothstep(other.age, 11, 24));
      head.addScaledVector(other.position.clone().sub(foot), 0.15 * pull);
    }
    const open = grow(u + 0.024, 6);
    const ring = (7 + 44 * grow(u, 0.77)) * scale * open;
    const tube = (25 + 10 * grow(u, 0.35)) * open * scale;
    const body = 0.82 * tube;
    const heat = 9.5 * Math.exp(-1.5 * u) + 2.45 * Math.exp(-0.48 * u);
    const roll = 2.9 * Math.log1p(u);
    const worn = 0.56 + 0.32 * smoothstep(u, 2, 17);
    const cap = soot.clone().lerp(ash, 0.25 + 0.67 * smoothstep(u, 1.4, 10));
    const earth = dust[surface];
    const mix = earth.clone().lerp(soot, 0.63);
    this.put(head, tube, body, cap, ember(heat * 0.77), 3.3 * opacity, worn, id, { ring, roll });
    this.put(shift(head, 0.42 * tube, this.wind, 0), tube + ring * 0.8, body * 1.08, cap,
      ember(heat * 0.46), 2.7 * opacity, worn + 0.1, id + 1);
    this.put(shift(head, -tube * 0.39, this.wind, 0), tube * 0.72, tube * 0.67, mix,
      ember(1.9 * heat), 3.8 * opacity, 0.46, id + 2, { ring: ring * 0.92, roll: roll + 0.6 });
    // Lobes break up the cap in silhouette and turn over the rim with it.
    for (let i = 0; i < 12; i++) {
      const phase = i * (Math.PI * 2 / 12) + 0.42 * hash(id) + 0.065 * roll;
      const v = roll * 0.78 + 4 * hash(id + 7 * i);
      const r = ring + tube * (0.41 + 0.36 * Math.sin(v));
      const pos = head.clone().add(new THREE.Vector3(Math.cos(phase) * r, tube * (0.22 + 0.63 * Math.cos(v)), Math.sin(phase) * r));
      const w = tube * (0.59 + 0.38 * hash(id + i * 23));
      this.put(pos, w, w * 1.06, cap, ember(heat * (0.13 + 0.67 * (1 - Math.cos(v)))), opacity * 3.6,
        0.65 + 0.18 * (1 - opacity), id + i + 12);
    }
    for (let i = 0; i < 5; i++) {
      const p = (i + 0.56) / 5;
      const mid = foot.clone().lerp(head, p);
      mid.x += 3 * scale * Math.sin(u * 0.9 + p * 5);
      const width = (16 + 67 * (p - 0.46) ** 2 + 4 * grow(u, 0.4)) * scale * open;
      this.put(mid, width, Math.max(tube * 0.78, (head.y - foot.y) * 0.22), mix,
        ember(heat * (1.3 - 0.8 * p)), 2.6 * opacity, 0.59, id + 34 + i);
    }
    const collar = smoothstep(u, 0.75, 1.5) * (1 - smoothstep(u, 1.8, 4.2));
    this.put(foot.clone().lerp(head, 0.52), 7 * scale, 3.4 * scale, steam, cold, 0.39 * collar, 0.66,
      id + 42, { ring: (29 + 6 * u) * scale, roll: -roll });
    this.put(shift(foot, 8 * scale, this.wind, t * 0.28), scale * (31 + 5 * u), scale * (10 + 1.2 * u),
      earth, ember(heat * 0.34), opacity * 1.25, 0.69, id + 43);
    this.skirt(b, b.nuclear ? 1.65 : 0.95);
  }

  private skirt(b: CombatBlast, duration: number): void {
    const { surface, age, position, id, radius } = b;
    const u = age / duration;
    if (u > 2.6) return;
    const water = surface === 'water';
    const reach = b.frontRadius ?? radius * (1 - (1 - Math.min(u, 1)) ** 2);
    const fade = smoothstep(u, 0, 0.14) * (1 - smoothstep(u, 0.47, water ? 1.2 : 2.6));
    const height = (water ? 0.2 : 0.062) * radius * (0.7 + u);
    this.put(shift(position, height * 0.43, this.wind, age * 0.44), radius * (0.065 + 0.096 * u),
      height, dust[surface], cold, fade * (surface === 'sand' ? 1.6 : 1), 0.63, id + 99,
      { ring: Math.max(1, reach * 0.87), roll: 3.2 * u });
  }

  burst(b: CombatBlast): void {
    const { position, age, radius, id, kind, surface } = b;
    const long = kind === 'napalm';
    const speed = clamp(Math.sqrt(radius / 33), 0.52, 1.9);
    const t = age / speed;
    if (t > (long ? 10 : 5.3)) return;
    const heat = 7.4 * Math.exp(-t * 3.8) + (long ? 1.9 * (1 - smoothstep(t, 4, 9)) : 0.92 * Math.exp(-1.7 * t));
    const thin = 1 - smoothstep(t, long ? 5.4 : 1.2, long ? 10 : 5.3);
    const s = radius * (0.11 + 0.48 * grow(t, 7) + 0.11 * t);
    const y = long ? 0.33 * s : (0.22 + 0.41 * t) * s;
    const center = shift(position, y, this.wind, age * 0.74);
    const color = surface === 'water' ? steam : soot.clone().lerp(ash, 0.42 * smoothstep(t, 0.6, 4.4));
    this.put(center, s, s * 0.92, color, ember(heat * 1.5), thin * 3.6, 0.53, id);
    const n = kind === 'fuel' ? 9 : 5;
    for (let i = 0; i < n; i++) {
      const phase = i * 2.4 + hash(id) * 4;
      const reach = s * (0.6 + 0.39 * hash(id + i + 4));
      const h = hash(id + i + 18);
      const pos = center.clone().add(new THREE.Vector3(Math.cos(phase) * reach, s * (h - 0.24), Math.sin(phase) * reach));
      const flicker = long ? 0.8 + 0.24 * Math.sin(t * 12 + i) : 1;
      this.put(pos, s * 0.63, s * 0.76 * flicker, color, ember(heat * flicker * (1.4 - h * 1.2)), thin * 2.1,
        0.61, id + 7 + i);
    }
    if (long) this.fire(position, id + 57, t, 2 * thin, false);
    this.skirt(b, 0.85);
  }

  fire(p: THREE.Vector3, id: number, t: number, size: number, smokeOnly: boolean): void {
    const s = size * (0.91 + 0.09 * Math.sin(t * 11.4 + id));
    if (!smokeOnly) {
      this.put(shift(p, 7 * s, this.wind, 0.17), 6.5 * s, 11 * s, soot, ember(3.2), 2.5, 0.72, id);
    }
    for (let j = 0; j < 4; j++) {
      const a = ((t * 0.61 + j * 0.25 + hash(id)) % 1);
      const c = shift(p, (smokeOnly ? 2 : 10) + 36 * a * size, this.wind, a * 2.2);
      c.x += Math.sin(t + id + j) * 3 * a;
      this.put(c, (5 + 13 * a) * size, (8 + 16 * a) * size, soot.clone().lerp(ash, a * 0.64),
        smokeOnly ? cold : ember(0.7 * (1 - smoothstep(a, 0, 0.27))),
        1.8 * smoothstep(a, 0, 0.12) * (1 - smoothstep(a, 0.28, 1)), 0.68, id + j + 1);
    }
  }

  field(f: CombatField, time = f.age): void {
    // Fallout has settled. Only the chemical fields have a bank of vapour.
    const { position, strength, kind } = f;
    if (kind === 'radiation' || strength < .03) return;
    const radius = clamp(f.radius, 6, 150);
    const seed = fieldSeed(position);
    const [dense, thin] = vapour[kind];
    const count = Math.min(17, Math.floor(5 + radius * .13));
    const each = radius * 1.55 / Math.sqrt(count);
    const drift = this.wind.clone().clampLength(0, 10).multiplyScalar(.01 * each);
    const base = this.terrain(position.x, position.z);
    const start = 6.28 * fieldChance(seed, 0, 1);
    for (let i = 0; i < count && this.remaining; ++i) {
      const out = radius * .92 * Math.sqrt((i + .35) / count);
      const turn = i * 2.39996 + start;
      const a = 6.28 * fieldChance(seed, i, 2), b = 6.28 * fieldChance(seed, i, 3);
      let dx = Math.cos(turn) * out + Math.sin(time * .23 + a) * each * .30 + drift.x;
      let dz = Math.sin(turn) * out + Math.cos(time * .19 + b) * each * .30 + drift.z;
      // Approximate Rust's air transmission with sampled terrain. A ridge
      // holds the gas on its near side even if the far hollow is deep.
      for (const t of [.25, .5, .75]) {
        if (this.terrain(position.x + dx * t, position.z + dz * t) > base + 4) {
          dx *= .3;
          dz *= .3;
          break;
        }
      }
      const x = position.x + dx, z = position.z + dz;
      const level = this.terrain(x, z);
      if (Math.abs(level - base) > .5 * radius + 8) continue;
      const pool = clamp((base - level) / 14, -.7, .7);
      const wide = each * (.85 + .35 * fieldChance(seed, i, 4)) * (1 + .06 * Math.sin(time * .4 + b));
      const high = (5 + .13 * Math.min(radius, 60)) * (.7 + .6 * fieldChance(seed, i, 5)) * (1 + .4 * pool);
      const edge = 1 - .55 * smoothstep(out / radius, .45, 1);
      const tau = 1.7 * strength * edge * (1 + pool);
      const color = dense.clone().lerp(thin, .35 + .5 * fieldChance(seed, i, 6));
      // CombatVolumes divides by the shortest radius. Match the Rust
      // extinction coefficient tau / (2 * high), including small puddles.
      this.put(new THREE.Vector3(x, level + .55 * high, z), wide, high, color, cold,
        tau * Math.min(wide, high) / (2 * high), 0, seed + i, { vapour: true });
    }
  }

  trail(points: TrailPoint[], id: number, tick: number, scale: number, visible: (x: number, z: number) => boolean,
    inFrustum: (p: THREE.Vector3, radius: number) => boolean, allowance: number): void {
    if (!allowance) return;
    const limit = this.bodies.length + allowance;
    const drift = (p: TrailPoint, age: number) => {
      const c = new THREE.Vector3(p[0], p[1], p[2]).addScaledVector(this.wind, age * 0.88);
      c.y += age * (3.2 + Math.sin(p[3] * 0.18 + id) * 1.7);
      return c;
    };
    for (let i = points.length - 1; i > 0 && this.bodies.length < limit;) {
      const to = points[i];
      const a = Math.max(0, (tick - to[3]) / 30);
      // Anchor the joins to absolute ticks so old smoke doesn't hop when
      // a new point arrives. Thin long paths first in a crowded volley.
      const step = Math.min(10, Math.max(a > 1.5 ? 6 : a > 0.36 ? 3 : 2, Math.ceil(i / (limit - this.bodies.length))));
      const stride = to[3] % step || step;
      i = Math.max(0, i - stride);
      const from = points[i];
      if (a > 170 / 30) break;
      if (!visible(to[0], to[2]) || !visible(from[0], from[2]) || to[3] - from[3] > 12) continue;
      const older = Math.max(0, (tick - from[3]) / 30);
      const half = drift(to, a), mid = drift(from, older).lerp(half, 0.5);
      half.sub(mid);
      if (half.lengthSq() > 120 ** 2 || half.lengthSq() < 0.001) continue;
      const w = scale * (1.29 + 2.8 * Math.sqrt(a) + 1.22 * a);
      if (!inFrustum(mid, half.length() + w)) continue;
      const hot = Math.exp(-a * 14);
      this.put(mid, w, w, steam.clone().lerp(ash, 0.36), ember(1.9 * hot),
        1.06 * (1 - smoothstep(a, 0, 170 / 30)) / (1 + 1.2 * a), Math.min(0.95, 0.24 + 0.15 * a), id, { axis: half });
    }
  }
}
