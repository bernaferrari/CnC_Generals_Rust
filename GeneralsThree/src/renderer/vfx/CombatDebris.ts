import * as THREE from 'three';
import type { FowSystem } from '../fow/FowSystem.ts';
import { projectShroud } from '../fow/ProjectedShroud.ts';
import type { CombatBlast, CombatField } from './CombatScene.ts';
import type { FieldGrid } from './CombatGround.ts';
import type { CombatSurface } from './CombatSurface.ts';

// Dry turf lifts in clods, sand fans out low, and a narrower jet erupts
// vertically from water. Values are relative to the crater's radius.
export const SURFACES = {
  earth:    { tint: new THREE.Color(0x9a7650), launch: .47, spread: .76, debris: 34 },
  sand:     { tint: new THREE.Color(0xdeaf6a), launch: .32, spread: 1.05, debris: 26 },
  snow:     { tint: new THREE.Color(0xdbefff), launch: .59, spread: .82, debris: 52 },
  concrete: { tint: new THREE.Color(0xa4a099), launch: .31, spread: .93, debris: 40 },
  water:    { tint: new THREE.Color(0xb6e9ff), launch: 1.06, spread: .52, debris: 106 },
};

// Arithmetic only, indexed by event and fragment. Seeking backward or skipping
// simulation ticks must reproduce the same trajectories, including the bounce.
function scatter(id: number, i: number): number {
  let h = Math.imul(id, 0x65d200ce) + Math.imul(i + 1, 0x9e3779b9);
  h = Math.imul(h ^ (h >>> 16), 0x7feb352d);
  h = Math.imul(h ^ (h >>> 15), 0x846ca68b);
  return ((h ^ (h >>> 16)) >>> 0) / 4294967296;
}

// Rust seeds vapour and motes from the X/Z site, not the emitter ID.
// Repeating pulses and replay seeks therefore preserve the same bank.
export function fieldSeed(p: THREE.Vector3): number {
  const f = new Float32Array([p.x, p.z]);
  const [x, z] = new Uint32Array(f.buffer);
  return x ^ ((z << 13) | (z >>> 19));
}

function mixBits(h: number): number {
  h = Math.imul(h ^ (h >>> 15), 0x2c1b3c6d);
  h = Math.imul(h ^ (h >>> 12), 0x297a2d39);
  return ((h ^ (h >>> 15)) >>> 0) / 0xffffffff;
}

export function fieldChance(seed: number, i: number, lane: number): number {
  return mixBits(seed ^ Math.imul(i, 0x9e3779b9) ^ Math.imul(lane, 0x85ebca6b));
}

// Sim/environment/landscape.rs stores contaminants on a 16-unit grid.
// The bridge sends source intensity, without the full advected cell grid.
export const SPAN = 16;
const FALLOUT_HARMS = .1;
const TAU = Math.PI * 2;
const ASH = new THREE.Color(.36, .35, .34);
const HOT = new THREE.Color(3.4, 3, 1.7);
const COOL = new THREE.Color(1.5, .80, .12);
const { smoothstep } = THREE.MathUtils;

function dice(cell: number, slot: number, turn: number, lane: number): number {
  return mixBits(cell ^ Math.imul(slot, 0xc2b2ae35) ^ Math.imul(turn, 0x27d4eb2f) ^ Math.imul(lane, 0x165667b1));
}

class Fragments {
  readonly mesh;
  private readonly rgba;
  private readonly dummy = new THREE.Object3D();

  constructor(name: string, geometry: THREE.BufferGeometry, material: THREE.Material, private readonly limit: number) {
    this.rgba = new THREE.InstancedBufferAttribute(new Float32Array(limit * 4), 4).setUsage(THREE.DynamicDrawUsage);
    geometry.setAttribute('color', this.rgba);
    this.mesh = new THREE.InstancedMesh(geometry, material, limit);
    this.mesh.name = name;
    this.mesh.frustumCulled = false;
    this.mesh.instanceMatrix.setUsage(THREE.DynamicDrawUsage);
    this.mesh.visible = false;
    this.mesh.count = 0;
    this.mesh.renderOrder = 2;
  }

  add(x: number, y: number, z: number, width: number, height: number, angle: number, roll: number,
      color: THREE.Color, brightness: number, alpha: number): void {
    if (this.mesh.count >= this.limit || alpha <= 0.005) return;
    const i = this.mesh.count++;
    this.dummy.position.set(x, y, z);
    this.dummy.rotation.set(0, angle, roll, 'YXZ');
    this.dummy.scale.set(width, height, width * .76);
    this.dummy.updateMatrix();
    this.mesh.setMatrixAt(i, this.dummy.matrix);
    this.rgba.setXYZW(i, color.r * brightness, color.g * brightness, color.b * brightness, alpha);
  }

  upload(): void {
    this.mesh.visible = this.mesh.count > 0;
    if (!this.mesh.visible) return;
    for (const attr of [this.rgba, this.mesh.instanceMatrix]) {
      attr.clearUpdateRanges();
      attr.addUpdateRange(0, attr.itemSize * this.mesh.count);
      attr.needsUpdate = true;
    }
  }

  dispose(): void {
    this.mesh.removeFromParent();
    this.mesh.material.dispose();
    this.mesh.geometry.dispose();
    this.mesh.dispose();
  }
}

// Rust uses billboard motes and streaks. Preserve the bright centre and
// fading edges of the track at any viewing angle. A track's local Y axis
// contains its full world-space segment, even when it points at the eye.
function airParticles(name: string, kind: 'track' | 'ash' | 'mote', limit: number, standard: boolean): Fragments {
  const blending = kind === 'ash' ? THREE.NormalBlending : THREE.AdditiveBlending;
  const common = { transparent: true, depthWrite: false, blending };
  if (standard) {
    const shape = kind === 'track' ? new THREE.CylinderGeometry(1, .72, 1, 5, 1, true) : new THREE.OctahedronGeometry(1);
    return new Fragments(name, shape, new THREE.MeshBasicMaterial({ ...common, vertexColors: true }), limit);
  }
  const material = new THREE.ShaderMaterial({
    ...common, defines: { TRACK: kind === 'track', MOTE: kind === 'mote' },
    vertexShader: /* glsl */ `
      attribute vec4 color;
      varying vec4 vTint;
      varying vec2 vLocal;
      void main() {
        vec4 at = modelViewMatrix * instanceMatrix[3];
        float size = length(instanceMatrix[0].xyz);
        #ifdef TRACK
          vec3 axis = mat3(modelViewMatrix) * instanceMatrix[1].xyz;
          vec3 tangent = cross(at.xyz, axis);
          at.xyz += axis * position.y * .5 + tangent / max(length(tangent), .0001) * position.x * size * 2.;
        #elif defined(MOTE)
          at.xy += position.xy * size * 1.65;
        #else
          at.xy += position.xy * size;
        #endif
        vTint = color;
        vLocal = position.xy;
        gl_Position = projectionMatrix * at;
      }
    `,
    fragmentShader: /* glsl */ `
      varying vec4 vTint;
      varying vec2 vLocal;
      void main() {
        float r = dot(vLocal, vLocal);
        #ifdef TRACK
          float across = vLocal.x * vLocal.x;
          float fade = (.86 * exp2(-13. * across) + .14 * exp2(-3. * across)) * (.9 + .1 * vLocal.y);
        #elif defined(MOTE)
          float fade = .83 * exp2(-15. * r) + .17 * exp2(-4. * r);
        #else
          float fade = 1. - smoothstep(.08, 1., r);
        #endif
        gl_FragColor = vec4(vTint.rgb, vTint.a * fade);
        #include <tonemapping_fragment>
        #include <colorspace_fragment>
      }
    `,
  });
  return new Fragments(name, new THREE.PlaneGeometry(2, 2), material, limit);
}

export class CombatDebris {
  private readonly fragments;
  private readonly flecks;
  private readonly rays;
  private readonly ash;
  private readonly hot = new THREE.Color();
  private readonly wind = new THREE.Vector3();
  private time = 0;
  constructor(parent: THREE.Group, private readonly ground: CombatSurface, private readonly fow: FowSystem, standard: boolean) {
    const solid = new THREE.MeshStandardMaterial({
      roughness: .86, vertexColors: true, transparent: true, depthWrite: false,
    });
    if (!standard) projectShroud(solid, fow);
    this.fragments = new Fragments('blast-fragments', new THREE.IcosahedronGeometry(1, 0), solid, 1536);
    this.flecks = airParticles('field-motes', 'mote', 768, standard);
    this.rays = airParticles('fallout-tracks', 'track', 1400, standard);
    this.ash = airParticles('fallout-ash', 'ash', 1400, standard);
    parent.add(this.fragments.mesh, this.flecks.mesh, this.rays.mesh, this.ash.mesh);
  }

  begin(time: number, wind?: THREE.Vector3): void {
    this.time = time;
    if (wind) this.wind.copy(wind).clampLength(0, 10);
    else this.wind.set(0, 0, 0);
    this.fragments.mesh.count = this.flecks.mesh.count = this.rays.mesh.count = this.ash.mesh.count = 0;
  }

  blast(b: CombatBlast): void {
    if (b.age > 4.5) return;
    const s = SURFACES[b.surface];
    const wet = b.surface === 'water';
    const n = Math.ceil(s.debris * THREE.MathUtils.clamp(b.radius / 38, .5, 2.4));
    const size = Math.min(95, b.radius);
    const baseY = this.ground.height(b.position.x, b.position.z);
    for (let i = 0; i < n; i++) {
      const a = scatter(b.id, i * 5);
      const spread = scatter(b.id, i * 5 + 1);
      const angle = i * 2.399963 + .45 * a;
      const launch = (wet ? .32 : .09) * scatter(b.id, i * 5 + 2);
      const age = b.age - launch;
      if (age < 0) continue;
      const peak = size * s.launch * (.13 + .87 * a * a);
      // The projectile returns to its starting plane under constant gravity.
      const flight = Math.sqrt(8 * peak / 62);
      const t = age / flight;
      if (t > (wet ? 1 : 1.23)) continue;
      const distance = size * s.spread * (.16 + .84 * spread) * (1.14 - .32 * a) * t;
      const x = b.position.x + Math.cos(angle) * distance;
      const z = b.position.z + Math.sin(angle) * distance;
      if (!this.fow.visibleAt(x, z)) continue;
      const floor = this.ground.height(x, z);
      const bounce = (t - 1) / .23;
      const y = t < 1 ? baseY + 4 * peak * t * (1 - t) : floor + .22 * peak * bounce * (1 - bounce);
      if (y < floor - .2) continue;
      const diameter = size * (wet ? .012 : .022) * (.32 + scatter(b.id, i * 5 + 3));
      const turn = wet ? (2 * t - 1) * .47 : i + 9 * age;
      const bright = wet ? 1.48 : .35 + scatter(b.id, i * 5 + 4);
      this.fragments.add(x, y, z, diameter, diameter * (wet ? 3.7 : .68), -angle, turn, s.tint,
        bright, (wet ? .74 : 1) * (1 - THREE.MathUtils.smoothstep(t, .82, wet ? 1 : 1.23)));
    }
  }

  field(f: CombatField, tint: THREE.Color, strength: number, grid: FieldGrid, dose: number): void {
    if (f.kind === 'radiation') this.fallout(grid, dose);
    if (strength < .1) return;
    const seed = fieldSeed(f.position);
    const radius = THREE.MathUtils.clamp(f.radius, 6, 150);
    const count = Math.floor(Math.min(34, 4 + radius * .30));
    const t = this.time;
    for (let i = 0; i < count; i++) {
      const life = 2.4 + 2.2 * fieldChance(seed, i, 11);
      const clock = t / life + fieldChance(seed, i, 12);
      const u = clock % 1;
      const turn = i + 97 * (Math.floor(clock) % 512);
      const angle = 6.28 * fieldChance(seed, turn, 13);
      const r = radius * .9 * Math.sqrt(fieldChance(seed, turn, 14));
      const x = f.position.x + Math.cos(angle) * r + Math.sin(t * 1.1 + 9 * fieldChance(seed, turn, 15)) * 1.6
        + this.wind.x * .25 * u * life;
      const z = f.position.z + Math.sin(angle) * r + Math.cos(t * .9 + 9 * fieldChance(seed, turn, 16)) * 1.6
        + this.wind.z * .25 * u * life;
      if (!this.fow.visibleAt(x, z)) continue;
      const show = strength * smoothstep(u, 0, .15) * (1 - smoothstep(u, .55, 1))
        * (.75 + .25 * Math.sin(t * 7 + 20 * fieldChance(seed, turn, 17)));
      const size = .5 * (1.5 + 1.3 * fieldChance(seed, turn, 18));
      const y = this.ground.height(x, z) + 2 + u * (9 + 12 * fieldChance(seed, turn, 19));
      this.flecks.add(x, y, z, size, size, angle, u, tint, 1.5, show);
    }
  }

  private fallout(grid: FieldGrid, dose: number): void {
    for (const { x, z, weight } of grid.cells) {
      const amount = dose * weight;
      if (amount <= FALLOUT_HARMS || !this.fow.visibleAt(x, z)) continue;
      const cell = Math.imul(x, 0x9e3779b9) ^ Math.imul(z, 0x85ebca6b);
      const y = this.ground.height(x, z);
      this.tracks(x, y, z, cell, amount);
      this.flake(x, y, z, cell, amount);
    }
  }

  // GameClient/effects/particle_rays.rs. Each dry, dangerous cell throws
  // short heavy tracks or curling four-piece light ones. They hang for .75s.
  private tracks(x: number, y: number, z: number, cell: number, dose: number): void {
    const rate = 1 - Math.exp(-.75 * dose);
    for (let slot = 0; slot < 3; ++slot) {
      const period = 1.1 + 1.3 * dice(cell, slot, 0, 0);
      const clock = this.time / period + dice(cell, slot, 0, 1);
      const turn = Math.floor(clock);
      const age = (clock - turn) * period;
      if (age > .75 || dice(cell, slot, turn, 2) > rate) continue;
      const heavy = dice(cell, slot, turn, 3) < .4;
      let ax = x + SPAN * (dice(cell, slot, turn, 4) - .5), ay = y + .6;
      let az = z + SPAN * (dice(cell, slot, turn, 5) - .5);
      let heading = TAU * dice(cell, slot, turn, 6);
      const climb = (heavy ? .25 : .6) + .7 * dice(cell, slot, turn, 7);
      const length = (heavy ? 12 : 26) + (heavy ? 12 : 30) * dice(cell, slot, turn, 8);
      const joints = heavy ? 1 : 4;
      const step = length * Math.min(1, age / .06) / joints;
      const fade = Math.exp(-4.5 * Math.max(0, age - .09));
      this.hot.copy(HOT).lerp(COOL, Math.min(1, 4 * age));
      for (let k = 0; k < joints; ++k) {
        const pitch = climb * (1 - .18 * k);
        const dx = Math.cos(heading) * Math.cos(pitch) * step;
        const dy = Math.sin(pitch) * step;
        const dz = Math.sin(heading) * Math.cos(pitch) * step;
        const thin = 1 - .6 * (k + 1) / (joints + 1);
        const w = .25 * (heavy ? 3 : 1.7) * thin * (1 + 1.4 * age);
        this.rays.add(ax + .5 * dx, ay + .5 * dy, az + .5 * dz, w, step, -heading, pitch - Math.PI / 2,
          this.hot, 1, fade * thin);
        ax += dx;
        ay += dy;
        az += dz;
        heading += 1.7 * (dice(cell, slot, turn, 10 + k) - .5);
      }
    }
  }

  private flake(x: number, y: number, z: number, cell: number, dose: number): void {
    const clock = this.time / (7 + 4 * dice(cell, 9, 0, 0)) + dice(cell, 9, 0, 1);
    const turn = Math.floor(clock), u = clock - turn;
    if (dice(cell, 9, turn, 2) > Math.min(.9, Math.sqrt(.45 * dose))) return;
    const drift = Math.min(1, 8 / (this.wind.length() || 1)) * (u - 1) * 1.5;
    const sx = 2.5 * Math.sin(this.time * .9 + TAU * dice(cell, 9, turn, 3));
    const sz = 2.5 * Math.cos(this.time * .7 + TAU * dice(cell, 9, turn, 4));
    x += SPAN * (dice(cell, 9, turn, 5) - .5) + sx + this.wind.x * drift;
    z += SPAN * (dice(cell, 9, turn, 6) - .5) + sz + this.wind.z * drift;
    y += .4 + (34 + 26 * dice(cell, 9, turn, 7)) * (1 - u);
    const size = .5 * (1.1 + 1.3 * dice(cell, 9, turn, 8));
    const show = Math.min(1, 6 * u) * Math.min(1, 12 * (1 - u));
    this.ash.add(x, y, z, size, size, turn, u, ASH, 1, .85 * show);
  }

  upload(): void {
    this.fragments.upload();
    this.flecks.upload();
    this.rays.upload();
    this.ash.upload();
  }

  dispose(): void {
    this.fragments.dispose();
    this.flecks.dispose();
    this.rays.dispose();
    this.ash.dispose();
  }
}
