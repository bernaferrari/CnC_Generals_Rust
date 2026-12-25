import * as THREE from 'three';
import type { FowSystem } from '../fow/FowSystem.ts';
import { projectShroud } from '../fow/ProjectedShroud.ts';
import type { CombatBlast, CombatField } from './CombatScene.ts';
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

export class CombatDebris {
  private readonly fragments;
  private readonly flecks;
  constructor(parent: THREE.Group, private readonly ground: CombatSurface, private readonly fow: FowSystem, standard: boolean) {
    const solid = new THREE.MeshStandardMaterial({
      roughness: .86, vertexColors: true, transparent: true, depthWrite: false,
    });
    if (!standard) projectShroud(solid, fow);
    this.fragments = new Fragments('blast-fragments', new THREE.IcosahedronGeometry(1, 0), solid, 1536);
    this.flecks = new Fragments('field-motes', new THREE.OctahedronGeometry(1), new THREE.MeshBasicMaterial({
      vertexColors: true, transparent: true, depthWrite: false, blending: THREE.AdditiveBlending,
    }), 768);
    parent.add(this.fragments.mesh, this.flecks.mesh);
  }

  begin(): void {
    this.fragments.mesh.count = this.flecks.mesh.count = 0;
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

  field(f: CombatField, tint: THREE.Color, strength: number): void {
    const fallout = f.kind === 'radiation';
    const n = fallout ? Math.min(180, Math.ceil(f.radius * 1.36)) : Math.min(84, Math.max(12, Math.ceil(f.radius * .89)));
    for (let i = 0; i < n; i++) {
      const seed = scatter(f.id, i * 3);
      const t = (f.age * (.23 + .34 * seed) + scatter(f.id, i * 3 + 1)) % 1;
      const angle = i * 2.399963 + t * .27;
      const r = f.radius * .82 * Math.sqrt(scatter(f.id, i * 3 + 2));
      const x = f.position.x + Math.cos(angle) * r + t * 4;
      const z = f.position.z + Math.sin(angle) * r;
      if (!this.fow.visibleAt(x, z)) continue;
      const bed = this.ground.height(x, z);
      const size = Math.min(.74, f.radius * .013) * (.46 + seed);
      if (fallout) {
        // Fallout sifts down through the haze. A few grains catch the light
        // at once, giving a narrow hot spark a much fainter surrounding halo.
        const y = bed + .6 + Math.min(48, f.radius * .4) * (1 - t) * (.42 + .65 * seed);
        const twinkle = (.5 + .5 * Math.cos(i + t * 22)) ** 5;
        const glow = strength * Math.sin(t * Math.PI) * (.16 + .84 * twinkle);
        const w = size * (.63 + .46 * twinkle);
        this.flecks.add(x, y, z, w, 1.34 * w, angle, .28, tint, 6.4, glow);
        if (twinkle > .12) this.flecks.add(x, y, z, w * 2.6, w * 2.6, angle, 0, tint, 1.8, .12 * glow);
        continue;
      }
      const y = bed + .45 + Math.min(18, f.radius * .26) * t * t;
      const glow = strength * Math.sin(t * Math.PI) * (.67 + .33 * Math.sin(t * 15 + i));
      this.flecks.add(x, y, z, size, size * (1.3 + 2 * t), angle, .25, tint, 3.2, glow);
    }
  }

  upload(): void {
    this.fragments.upload();
    this.flecks.upload();
  }

  dispose(): void {
    this.fragments.dispose();
    this.flecks.dispose();
  }
}
