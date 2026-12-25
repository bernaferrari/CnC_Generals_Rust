import * as THREE from 'three';
import { mergeGeometries } from 'three/addons/utils/BufferGeometryUtils.js';
import type { CombatScene } from './CombatScene.ts';
import { missileScale } from './CombatHistory.ts';
import { fitGasBodies } from './CombatVolumes.ts';
import { hash } from './CombatPlumes.ts';

interface Batch {
  add(matrix: THREE.Matrix4, r: number, g: number, b: number, alpha: number): void;
}

// Shared by all unmodelled rockets. The same mesh also fills the gap while
// the asset server is still loading the W3D model.
export function missileGeometry(): THREE.BufferGeometry {
  const parts: THREE.BufferGeometry[] = [];
  const add = (geometry: THREE.BufferGeometry, paint: number) => {
    const c = new THREE.Color(paint);
    const count = geometry.getAttribute('position').count;
    const rgb = new THREE.BufferAttribute(new Float32Array(count * 3), 3);
    for (let i = 0; i < count; ++i) rgb.setXYZ(i, c.r, c.g, c.b);
    geometry.setAttribute('color', rgb);
    parts.push(geometry);
  };
  add(new THREE.CylinderGeometry(0.85, 0.85, 7, 12), 0xd8dfdf);
  add(new THREE.ConeGeometry(0.86, 3.3, 12).translate(0, 5.15, 0), 0xc0371e);
  add(new THREE.CylinderGeometry(0.87, 0.87, 0.46, 12).translate(0, 2.3, 0), 0x403b35);
  add(new THREE.CylinderGeometry(0.63, 0.78, 1.1, 12).translate(0, -4, 0), 0x393839);
  for (let i = 0; i < 4; i++) {
    const fin = new THREE.BoxGeometry(1.6, 1.7, 0.12);
    const p = fin.getAttribute('position');
    for (let j = 0; j < p.count; j++) {
      const edge = p.getX(j) > 0;
      p.setY(j, p.getY(j) * (edge ? 0.53 : 1) - (edge ? 0.94 : 0));
    }
    fin.computeVertexNormals();
    add(fin.translate(1.22, -2.65, 0).rotateY(i * Math.PI / 2), 0x5e686b);
  }
  const combined = mergeGeometries(parts);
  for (const part of parts) part.dispose();
  return combined.rotateX(Math.PI / 2);
}

export class CombatSprites {
  private readonly sprite = new THREE.Object3D();
  private readonly velocity = new THREE.Vector3();
  private readonly point = new THREE.Vector3();

  constructor(private readonly glow: Batch, private readonly smoke: Batch) {}

  private face(camera: THREE.Camera, p: THREE.Vector3, width: number, height = width, angle = 0): THREE.Matrix4 {
    const obj = this.sprite;
    obj.position.copy(p);
    obj.quaternion.copy(camera.quaternion);
    if (angle) obj.rotateZ(angle);
    obj.scale.set(width, height, 1);
    obj.updateMatrix();
    return obj.matrix;
  }

  update(camera: THREE.Camera, scene: CombatScene, spriteFallback: boolean): void {
    const view = camera.matrixWorldInverse.elements;
    const p = this.point;
    for (const projectile of scene.projectiles) {
      const size = missileScale(projectile);
      const v = this.velocity.set(...projectile.velocity);
      if (!size || v.lengthSq() < 0.0001) continue;
      v.normalize();
      const angle = Math.atan2(view[1] * v.x + view[5] * v.y + view[9] * v.z, view[0] * v.x + view[4] * v.y + view[8] * v.z);
      const flicker = 1 + 0.1 * Math.sin(scene.time * 52 + projectile.id);
      p.set(...projectile.position).addScaledVector(v, -size * 4.6);
      this.glow.add(this.face(camera, p, size * 10), 4.7, 1.35, 0.22, 0.84 * flicker);
      p.addScaledVector(v, -size * 2.2);
      this.glow.add(this.face(camera, p, 11 * size * flicker, 2.5 * size, angle), 11, 6, 2.3, 0.95);
    }

    for (const b of scene.blasts) {
      const { id, age: t, radius: r, position } = b;
      const small = b.kind === 'muzzle' || b.kind === 'hit';
      const duration = small ? 0.32 : b.nuclear ? 2.5 : 1.4;
      if (t > duration) continue;
      const flash = Math.exp(-(small ? 28 : b.nuclear ? 7 : 15) * t);
      if (flash > 0.009) {
        p.copy(position);
        p.y += r * 0.11;
        this.glow.add(this.face(camera, p, r * (1.7 + flash)), 9.5, 5.7, 2.8, flash);
      }
      const count = small ? 8 : b.nuclear ? 140 : Math.min(78, Math.ceil(r * 1.25));
      for (let i = 0; i < count; i++) {
        const seed = Math.imul(id, 131) + i * 7;
        const life = duration * (0.35 + 0.65 * hash(seed));
        if (t >= life) continue;
        const angle = hash(seed + 1) * Math.PI * 2;
        const speed = (small ? 48 : 43 + r) * (0.52 + hash(seed + 2));
        const rise = (0.12 + 0.95 * hash(seed + 3)) * speed;
        const dx = Math.cos(angle) * speed, dz = Math.sin(angle) * speed;
        const drag = Math.exp(-1.45 * t);
        const travel = (1 - drag) / 1.45;
        p.set(position.x + dx * travel, position.y + 1 + rise * travel - 36 * t * t, position.z + dz * travel);
        if (p.y < position.y) continue;
        const dy = rise * drag - 72 * t;
        const vx = (view[0] * dx + view[8] * dz) * drag + view[4] * dy;
        const vy = (view[1] * dx + view[9] * dz) * drag + view[5] * dy;
        const bright = 1 - t / life;
        const size = (small ? 0.89 : 1.6 + r * 0.01) * (0.6 + 0.4 * bright);
        const width = size + Math.min(r * 0.5, Math.hypot(vx, vy) * 0.12);
        const m = this.face(camera, p, width, size, Math.atan2(vy, vx));
        this.glow.add(m, 6.8, 0.9 + 2.4 * bright, 0.7 * bright, bright);
      }
    }

    if (!spriteFallback) return;
    // Fallback when post processing or native WGSL is unavailable. Sample the same
    // shapes at their simulation time, including the hollow rings and wakes.
    const bodies = fitGasBodies(scene.plumes.bodies).slice();
    const depth = (v: THREE.Vector3) => v.x * view[2] + v.y * view[6] + v.z * view[10];
    bodies.sort((a, b) => depth(a.center) - depth(b.center));
    for (const body of bodies) {
      const { color: c, emission: e, radii, axis, ring, density, seed } = body;
      const count = ring ? 22 : axis ? Math.min(16, 2 + Math.ceil(axis.length() * 2 / radii.x)) : 1;
      for (let i = 0; i < count; ++i) {
        p.copy(body.center);
        const angle = i * 2 * Math.PI / count + seed;
        if (axis) p.addScaledVector(axis, 2 * i / (count - 1) - 1);
        if (ring) {
          p.x += Math.cos(angle) * ring;
          p.z += Math.sin(angle) * ring;
        }
        const roll = body.roll ?? 0;
        const width = 2.22 + 0.26 * Math.sin(angle * 3 + roll);
        const m = this.face(camera, p, radii.x * width, radii.y * width,
          Math.sin(angle) * 0.9 + 0.25 * roll);
        // Overlapping hot sprites otherwise add up to a featureless white
        // disk. Mix emission into each opaque fold, reserving additive light
        // for the thin boundary where smoke scatters it.
        const opacity = 1 - Math.exp(-density * (axis ? 0.16 : ring ? 0.34 : 0.87));
        const shade = 0.88 + 0.28 * Math.sin(2 * angle + roll);
        const heat = (0.33 + 0.23 * Math.cos(angle * 3 - roll)) / (1 + 0.43 * e.r);
        this.smoke.add(m, c.r * shade + e.r * heat, c.g * shade + e.g * heat,
          c.b * shade + e.b * heat, opacity);
        if (e.r + e.g + e.b > 0.03) {
          this.glow.add(m, e.r, e.g * 0.78, e.b * 0.6, opacity * (ring ? 0.033 : 0.13));
        }
      }
    }
  }
}
