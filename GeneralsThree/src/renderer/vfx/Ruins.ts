// Deterministic fragments left behind as an object collapses. Use the same
// batch for falling masonry and the settled wreckage. Nothing here is
// selectable, collidable, or fed back to the simulation.
import * as THREE from 'three';
import type { InstancedW3DHandle, W3DModelCache } from '../../assets/W3DModelCache.ts';
import type { Collapse, DestructionHistory } from './DestructionHistory.ts';
import { hash } from './CombatPlumes.ts';
import { impulse } from '../entities/ActorDamage.ts';
import { poseRemains } from '../entities/Remains.ts';

function release(handle?: InstancedW3DHandle): void {
  handle?.root.removeFromParent();
  handle?.dispose();
}

const { clamp, smoothstep } = THREE.MathUtils;

export class Ruins {
  readonly group = new THREE.Group();
  private readonly geometry = new THREE.BoxGeometry();
  private readonly material = new THREE.MeshStandardMaterial({ roughness: 0.98, flatShading: true });
  private readonly mesh = new THREE.InstancedMesh(this.geometry, this.material, 4096);
  private readonly pose = new THREE.Object3D();
  private readonly color = new THREE.Color();
  private cache?: W3DModelCache;
  private readonly models = new Map<number, { source: number; seen: boolean; handle?: InstancedW3DHandle }>();

  reset(cache?: W3DModelCache): void {
    this.cache = cache;
    this.mesh.count = 0;
    for (const entry of this.models.values()) release(entry.handle);
    this.models.clear();
  }

  private rubble(loss: Collapse, ground: (x: number, z: number) => number): boolean {
    if (!this.cache || !loss.modelKey) return false;
    let entry = this.models.get(loss.id);
    if (!entry || entry.source !== loss.frame) {
      release(entry?.handle);
      const record = { source: loss.frame, seen: true, handle: undefined as InstancedW3DHandle | undefined };
      this.models.set(loss.id, record);
      const tint: [number, number, number, number] = loss.actor?.teamColor ?? loss.teamColor ?? [1, 1, 1, 1];
      const loading = loss.isStructure ? this.cache.loadRubble(loss.modelKey, tint)
        : this.cache.instantiate(loss.modelKey, tint);
      void loading.then(handle => {
        if (!handle) return;
        if (this.models.get(loss.id) !== record) {
          handle.dispose();
          return;
        }
        record.handle = handle;
        if (!loss.isStructure) {
          for (const mat of handle.materials) {
            mat.color.multiplyScalar(.24);
            mat.emissive.setScalar(0);
          }
        }
        handle.root.visible = false;
        this.group.add(handle.root);
      });
      entry = record;
    }
    entry.seen = true;
    if (!entry.handle) return false;
    const { root } = entry.handle;
    if (!loss.isStructure) {
      root.visible = true;
      root.scale.setScalar(loss.meshScale ?? 1);
      poseRemains(root, root, loss, ground);
      return true;
    }
    root.visible = loss.age >= 0.35;
    root.position.set(loss.position[0], ground(loss.position[0], loss.position[2]), loss.position[2]);
    root.rotation.y = loss.actor?.orientation ?? loss.orientation ?? 0;
    root.scale.setScalar(loss.actor?.meshScale || loss.meshScale || 1);
    return root.visible;
  }

  constructor() {
    this.group.name = 'wreckage';
    this.mesh.count = 0;
    this.mesh.frustumCulled = false;
    this.mesh.castShadow = this.mesh.receiveShadow = true;
    this.mesh.instanceMatrix.setUsage(THREE.DynamicDrawUsage);
    this.group.add(this.mesh);
  }

  private emit(color: number, brightness: number): void {
    const index = this.mesh.count++;
    this.pose.updateMatrix();
    this.mesh.setMatrixAt(index, this.pose.matrix);
    this.mesh.setColorAt(index, this.color.setHex(color).multiplyScalar(brightness));
  }

  update(records: readonly Collapse[], ground: (x: number, z: number) => number,
    inView: (p: THREE.Vector3, radius: number) => boolean, damage?: DestructionHistory): void {
    this.mesh.count = 0;
    const pose = this.pose;
    for (const entry of this.models.values()) entry.seen = false;
    for (const loss of records) {
      const { age, id, position: [x, , z], isStructure, isTree } = loss;
      // A connected client retains a unit's last skinned pose. A late
      // connection instead reconstructs the mesh from the bridge history.
      if (!isStructure && !isTree && loss.actor) continue;
      if (age < 0.04 || !inView(pose.position.set(...loss.position), loss.radius * 1.6 + 14)) continue;
      const direction = loss.direction ?? [1, 0];
      const yaw = Math.atan2(direction[1], direction[0]);
      if (isTree) {
        // The crown is gone. Leave a snapped stump and a charred trunk.
        if (this.mesh.count + 2 > this.mesh.instanceMatrix.count) break;
        const length = clamp(loss.height * 0.78, 12, 44);
        pose.position.set(x, ground(x, z) + 1.6, z);
        pose.rotation.set(0.09, yaw, 0.11);
        pose.scale.set(1.8, 4.2, 2.1);
        this.emit(0x392f24, 1);
        if (age < 0.82) continue;
        const px = x + direction[0] * length * 0.52, pz = z + direction[1] * length * 0.52;
        pose.position.set(px, ground(px, pz) + 0.65, pz);
        pose.rotation.set(0, -yaw, 0.02, 'YXZ');
        pose.scale.set(length, 1.4, 1.3);
        this.emit(0x423529, 1);
        continue;
      }
      const authored = this.rubble(loss, ground);
      loss.rubbleReady = authored;
      const tick = damage?.actors.tick ?? loss.frame + age * 30;
      const kicks = loss.kicks?.filter(k => k.tick > loss.frame + 10) ?? [];
      const last = kicks.at(-1);
      const stirred = last ? 1 - smoothstep(tick - last.tick, 40, 62) : 0;
      if (authored && (!isStructure || (age >= 1.75 && !stirred))) continue;
      const r = clamp(loss.radius * (isStructure ? 0.78 : 0.63), 3, 58);
      const count = isStructure ? Math.round((loss.actor && this.cache ? .35 : 1) * (38 + r * 1.9)) : 16;
      const height = clamp(loss.height, 6, 55);
      for (let i = 0; i < count && this.mesh.count < this.mesh.instanceMatrix.count; i++) {
        const seed = Math.imul(id, 1073) + i * 11;
        const rand = (slot: number) => hash(seed + slot);
        const spread = Math.sqrt(rand(1)), a = 2.4 * i + yaw;
        const slab = i % 6 === 0;
        const upright = isStructure && i % 13 === 1;
        const size = (0.055 + 0.119 * rand(2)) * r * (1.12 - 0.57 * spread);
        const t = clamp((age - rand(3) * 0.36) / (0.42 + 0.75 * rand(4)), 0, 1);
        if (!t) continue;
        const airborne = 4 * t * (1 - t);
        const distance = r * spread * (0.61 + 0.59 * t);
        let px = x + Math.cos(a) * distance, pz = z + Math.sin(a) * distance;
        const h = upright ? 2.9 * size : slab ? 0.34 * size : size;
        let lift = (0.1 + 0.6 * rand(5)) * height * airborne;
        for (const push of kicks) {
          const [travel, up] = impulse(push, tick, (slab ? .4 : .9) * (.51 + rand(10)));
          px += (push.dx + .42 * Math.cos(a)) * travel;
          pz += (push.dz + .42 * Math.sin(a)) * travel;
          lift += up;
        }
        const pile = 0.24 * Math.min(height, r) * (1 - spread) ** 2;
        pose.position.set(px, ground(px, pz) + lift + pile + h * 0.29, pz);
        pose.rotation.set((rand(6) - 0.5) * 1.2 + 3.6 * airborne, rand(7) * 6.28, rand(8) - 0.5 + 2 * airborne, 'YXZ');
        const scale = smoothstep(t, 0, 0.23) * (authored ? Math.max(stirred, 1 - smoothstep(age, 0.6, 1.75)) : 1);
        pose.scale.set(size * (slab || upright ? 2.7 : 1.26), h, size * (upright ? 0.32 : 0.93)).multiplyScalar(scale);
        this.emit(slab ? 0x746d64 : upright ? 0x695747 : i % 3 ? 0x514941 : 0x29282a, 0.58 + 0.76 * rand(9));
      }
    }
    for (const [id, entry] of this.models) {
      if (entry.seen) continue;
      release(entry.handle);
      this.models.delete(id);
    }
    this.mesh.visible = this.mesh.count > 0;
    if (!this.mesh.visible) return;
    for (const attribute of [this.mesh.instanceMatrix, this.mesh.instanceColor!]) {
      attribute.clearUpdateRanges();
      attribute.addUpdateRange(0, this.mesh.count * attribute.itemSize);
      attribute.needsUpdate = true;
    }
  }

  dispose(): void {
    this.reset();
    this.mesh.dispose();
    this.material.dispose();
    this.geometry.dispose();
  }
}
