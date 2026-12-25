import * as THREE from 'three';
import type { WireObject } from '../../protocol/types.ts';
import type { Collapse } from '../vfx/DestructionHistory.ts';
import { impulse, type Wound } from './ActorDamage.ts';

interface Surface {
  mesh: THREE.Mesh;
  original: THREE.BufferGeometry;
  geometry: THREE.BufferGeometry;
  positions: THREE.BufferAttribute;
  normals: THREE.BufferAttribute;
  bind: THREE.Matrix4;
  inverse: THREE.Matrix4;
  panels: Panel[];
}
interface Panel {
  center: THREE.Vector3;
  count: number;
  seed: number;
  matrix: THREE.Matrix4;
}

const { clamp, smoothstep } = THREE.MathUtils;

// Split only a damaged instance, never the cache's shared artist mesh. Each
// cell carries its original triangles, UVs, normals and material. A roof
// section shares the wall's impact score but releases later than its support.
export class StructureBreakup {
  private readonly surfaces: Surface[] = [];
  private readonly panels = new Map<string, Panel>();
  private readonly size = new THREE.Vector3();
  private readonly center = new THREE.Vector3();
  private readonly scratch = new THREE.Vector3();
  private readonly transform = new THREE.Matrix4();
  private readonly rotation = new THREE.Euler();
  private last = -Infinity;
  private health = 1;
  private settled = false;

  constructor(root: THREE.Group) {
    root.updateWorldMatrix(true, true);
    const inverse = root.matrixWorld.clone().invert();
    const bounds = new THREE.Box3();
    root.traverse(node => {
      if (!(node instanceof THREE.Mesh) || node instanceof THREE.SkinnedMesh || !node.visible) return;
      const original: THREE.BufferGeometry = node.geometry;
      if (!original.attributes.position || !original.attributes.normal) return;
      const bind = new THREE.Matrix4().multiplyMatrices(inverse, node.matrixWorld);
      if (!original.boundingBox) original.computeBoundingBox();
      bounds.union(original.boundingBox!.clone().applyMatrix4(bind));
      const geometry = original.index ? original.toNonIndexed() : original.clone();
      const positions = geometry.attributes.position as THREE.BufferAttribute;
      const normals = geometry.attributes.normal as THREE.BufferAttribute;
      geometry.setAttribute('position', positions.clone().setUsage(THREE.DynamicDrawUsage));
      geometry.setAttribute('normal', normals.clone().setUsage(THREE.DynamicDrawUsage));
      this.surfaces.push({ mesh: node, geometry, original, positions, normals, bind,
        inverse: bind.clone().invert(), panels: [] });
      node.geometry = geometry;
    });
    bounds.getSize(this.size);
    bounds.getCenter(this.center);
    const span = Math.max(5, Math.max(this.size.x, this.size.z) / 9);
    const height = Math.max(4, this.size.y / 5);
    const point = this.scratch, centroid = new THREE.Vector3();
    for (const surface of this.surfaces) {
      for (let i = 0; i < surface.positions.count; i += 3) {
        centroid.setScalar(0);
        for (let v = 0; v < 3; v++) centroid.add(point.fromBufferAttribute(surface.positions, i + v));
        centroid.multiplyScalar(1 / 3).applyMatrix4(surface.bind);
        const x = Math.floor((centroid.x - bounds.min.x) / span);
        const z = Math.floor((centroid.z - bounds.min.z) / span);
        const y = Math.floor((centroid.y - bounds.min.y) / height);
        const key = x + '/' + y + '/' + z;
        let piece = this.panels.get(key);
        if (!piece) {
          piece = { center: new THREE.Vector3(), matrix: new THREE.Matrix4(), count: 0,
            seed: ((x * 533 + z * 827 + y * 223 + 59) % 997) / 997 };
          this.panels.set(key, piece);
        }
        piece.center.add(centroid);
        piece.count++;
        surface.panels.push(piece);
      }
    }
    for (const p of this.panels.values()) p.center.divideScalar(p.count);
  }

  update(o: WireObject, tick: number, hits?: Wound[], loss?: Collapse): void {
    const kicks = loss?.kicks;
    const recent = kicks?.at(-1)?.tick ?? -Infinity;
    const latest = Math.max(recent, loss?.frame ?? hits?.at(-1)?.tick ?? 0);
    if (this.settled && this.last === latest && tick >= latest + 90 && this.health === o.healthFraction) return;
    this.health = o.healthFraction;
    this.settled = tick >= latest + 90;
    this.last = latest;
    const c = Math.cos(o.orientation), s = Math.sin(o.orientation);
    const radius = Math.max(this.size.x, this.size.z, 10) * .5;
    const amount = clamp((.82 - o.healthFraction) * .85, 0, .7);
    for (const p of this.panels.values()) {
      const r = p.seed, center = p.center;
      const x = (center.x - this.center.x) / radius, z = (center.z - this.center.z) / radius;
      const y = clamp(center.y / Math.max(1, this.size.y), 0, 1);
      let since = Infinity;
      if (hits?.length) {
        for (const hit of hits) {
          const toward = (c * x + s * z) * hit.dx + (c * z - s * x) * hit.dz;
          const severity = Math.min(amount, (.82 - hit.left) * .85);
          if (toward + .25 * r > 1.2 - severity * 2 && y > .05) {
            since = Math.min(since, hit.tick + y * 5);
          }
        }
      } else if (r < amount * .64 && y > .12) since = 0;
      if (loss) since = Math.min(since, loss.frame + y * 7 + 6 * r);
      if (tick <= since) { p.matrix.identity(); continue; }
      const age = (tick - since) / 30;
      const speed = Math.sqrt(Math.max(1, center.y) / 37);
      const t = clamp(age / speed, 0, 1);
      const spread = (1 - Math.exp(-3 * age)) * radius * (.08 + .3 * r);
      const sink = .95 * t * t;
      let px = center.x + x * spread, pz = center.z + z * spread;
      let py = center.y * (1 - sink) + (1 - y) * t * 1.6;
      let spin = 0;
      for (const kick of kicks ?? []) {
        const [travel, lift] = impulse(kick, tick, .38 + .42 * r);
        px += (c * kick.dx - s * kick.dz) * travel;
        pz += (s * kick.dx + c * kick.dz) * travel;
        py += lift;
        spin += travel * .07;
      }
      const roll = t * (1.15 + .5 * r) + spin;
      this.rotation.set(z * roll, (r - .5) * t + spin, -x * roll);
      const shrink = loss?.rubbleReady ? 1 - smoothstep(loss.age, 1.25, 2.18) : 1;
      p.matrix.makeRotationFromEuler(this.rotation).scale(this.scratch.setScalar(shrink));
      this.scratch.copy(center).applyMatrix4(p.matrix);
      p.matrix.setPosition(px - this.scratch.x, py - this.scratch.y, pz - this.scratch.z);
    }
    for (const surface of this.surfaces) {
      const { positions, normals, geometry, panels } = surface;
      const out = geometry.attributes.position, normal = geometry.attributes.normal;
      for (let i = 0; i < panels.length; i++) {
        const m = this.transform.multiplyMatrices(surface.inverse, panels[i].matrix).multiply(surface.bind);
        for (let v = i * 3; v < i * 3 + 3; v++) {
          const p = this.scratch.fromBufferAttribute(positions, v).applyMatrix4(m);
          out.setXYZ(v, p.x, p.y, p.z);
          p.fromBufferAttribute(normals, v).transformDirection(m);
          normal.setXYZ(v, p.x, p.y, p.z);
        }
      }
      out.needsUpdate = normal.needsUpdate = true;
      geometry.computeBoundingSphere();
    }
  }

  dispose(): void {
    for (const surface of this.surfaces) {
      surface.mesh.geometry = surface.original;
      surface.geometry.dispose();
    }
  }
}
