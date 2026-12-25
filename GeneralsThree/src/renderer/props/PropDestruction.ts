import * as THREE from 'three';
import type { WireWorldProp } from '../../protocol/types.ts';

export interface PropDamage {
  /** Original index in world.props, before grouping by model or texture. */
  index: number;
  burning?: boolean;
  /** Seconds since the damaging front reached this prop. */
  age: number;
  direction: [number, number];
  kind: 'tree' | 'structure';
}

export type IndexedProp = WireWorldProp & { index: number };
type Part = { mesh: THREE.InstancedMesh; slot: number; base: THREE.Matrix4; tint: THREE.Color };
interface Target {
  root: THREE.Vector3;
  height: number;
  brush: boolean;
  parts: Part[];
}
interface Pose {
  age: number;
  kind: PropDamage['kind'];
  x: number;
  z: number;
  seen: boolean;
}

const { clamp, smoothstep } = THREE.MathUtils;
const up = new THREE.Vector3(0, 1, 0);

/** The same prop can appear in several W3D submeshes or a procedural batch.
 * Retain their bind transforms and tint. Every pose is absolute, including a
 * seek before an impact or a model finishing its load after that impact. */
export class PropDestruction {
  private readonly targets: Target[] = [];
  private readonly poses = new Map<number, Pose>();
  private readonly axis = new THREE.Vector3();
  private readonly side = new THREE.Vector3();
  private readonly hinge = new THREE.Matrix4();
  private readonly inverse = new THREE.Matrix4();
  private readonly bend = new THREE.Matrix4();
  private readonly delta = new THREE.Matrix4();
  private readonly matrix = new THREE.Matrix4();
  private readonly tint = new THREE.Color();
  private readonly color = new THREE.Color();
  private readonly sphere = new THREE.Sphere();
  private ground?: (x: number, z: number) => number;

  reset(ground?: (x: number, z: number) => number): void {
    this.ground = ground;
    this.targets.length = 0;
    this.poses.clear();
  }

  register(mesh: THREE.InstancedMesh, instances: IndexedProp[]): void {
    mesh.instanceMatrix.setUsage(THREE.DynamicDrawUsage);
    mesh.instanceColor!.setUsage(THREE.DynamicDrawUsage);
    if (!mesh.geometry.boundingBox) mesh.geometry.computeBoundingBox();
    mesh.computeBoundingSphere();
    const bounds = new THREE.Box3();
    instances.forEach((p, slot) => {
      const target: Target = this.targets[p.index] ??= {
        root: new THREE.Vector3(...p.position), height: 1,
        brush: /bush|stump|shrub|hedge/i.test(p.modelKey + p.templateName), parts: [],
      };
      const base = new THREE.Matrix4(), tint = new THREE.Color();
      mesh.getMatrixAt(slot, base);
      mesh.getColorAt(slot, tint);
      target.parts.push({ mesh, slot, base, tint });
      bounds.copy(mesh.geometry.boundingBox!).applyMatrix4(base);
      target.height = Math.max(target.height, bounds.max.y - target.root.y);
      const pose = this.poses.get(p.index);
      if (pose) this.apply(target, pose);
    });
  }

  update(damage: readonly PropDamage[]): void {
    for (const pose of this.poses.values()) pose.seen = false;
    for (const d of damage) {
      if (!(d.age > 0)) continue;
      // All motion, including the last bounce, is over by this age. A held
      // preview or long-lived ruin needs no further GPU uploads.
      const age = Math.min(2, d.age);
      const [x, z] = d.direction;
      let pose = this.poses.get(d.index);
      if (pose) {
        pose.seen = true;
        if (pose.age === age && pose.x === x && pose.z === z && pose.kind === d.kind) continue;
        pose.age = age;
        pose.x = x;
        pose.z = z;
        pose.kind = d.kind;
      } else {
        pose = { age, kind: d.kind, x, z, seen: true };
        this.poses.set(d.index, pose);
      }
      const target = this.targets[d.index];
      if (target) this.apply(target, pose);
    }
    for (const [index, pose] of this.poses) {
      if (pose.seen) continue;
      const target = this.targets[index];
      if (target) this.apply(target);
      this.poses.delete(index);
    }
  }

  private apply(target: Target, pose?: Pose): void {
    if (pose) this.transform(target, pose);
    for (const { mesh, slot, base, tint } of target.parts) {
      const matrix = pose ? this.matrix.multiplyMatrices(this.delta, base) : base;
      mesh.setMatrixAt(slot, matrix);
      mesh.setColorAt(slot, pose ? this.color.copy(tint).multiply(this.tint) : tint);
      mesh.instanceMatrix.needsUpdate = true;
      mesh.instanceColor!.needsUpdate = true;
      // A falling crown can cross the old batch bounds. Grow the culling
      // sphere only for this instance, without rescanning the entire stand.
      if (pose) mesh.boundingSphere!.union(this.sphere.copy(mesh.geometry.boundingSphere!).applyMatrix4(matrix));
    }
  }

  private transform({ root, height, brush }: Target, { x, z, age, kind }: Pose): void {
    // Align local X to the impulse and rotate around a fixed horizontal
    // hinge through the root, independent of each imported model's yaw.
    this.axis.set(x, 0, z);
    if (!(this.axis.lengthSq() > 1e-8)) this.axis.set(1, 0, 0);
    this.axis.normalize();
    // Same location-dependent root variation as Rust's TreeStand.
    const variation = Math.sin(.731 * root.x + 1.913 * root.z);
    if (kind === 'tree') this.axis.applyAxisAngle(up, -.21 * variation);
    this.side.crossVectors(this.axis, up);
    this.hinge.makeBasis(this.axis, up, this.side).setPosition(root);
    this.inverse.copy(this.hinge).invert();
    const scorch = smoothstep(age, 0, .48 + .11 * variation);

    if (kind === 'tree' && !brush && height > 10) {
      const duration = clamp(.13 * Math.sqrt(height) + .09 * variation, .46, 1.24);
      const t = Math.min(1, age / duration);
      let slope = -.6;
      // The first ridge that the trunk can reach supports the whole tree.
      for (const fraction of [.28, .56, .9]) {
        const r = fraction * height;
        const y = this.ground?.(root.x + this.axis.x * r, root.z + this.axis.z * r) ?? root.y;
        slope = Math.max(slope, (y - root.y) / r);
      }
      const rest = Math.PI * .5 - Math.atan(Math.min(.85, slope) + .09);
      const bounce = clamp((age - duration) / .32, 0, 1);
      const angle = rest * t * (.27 + .73 * t) - .54 * bounce * (1 - bounce);
      // Rust's tree_buffer lays the horizontal fans back along the log on
      // contact. Compress and rake these cards so they still have a canopy
      // silhouette from above, instead of turning into edge-on vertical fins.
      const fold = smoothstep(t, .68, 1);
      const width = 1 - .35 * scorch;
      this.bend.set(
        width * (1 - .76 * fold), 0, 0, 0,
        .52 * fold, 1 - .06 * fold, 0, 0,
        0, 0, width, 0,
        0, 0, 0, 1,
      );
      this.delta.makeRotationZ(-angle).multiply(this.bend);
    } else {
      // Flexible brush folds almost immediately. A building briefly leans
      // away from the impact before its upper storeys settle over the base.
      const shrub = kind === 'tree';
      const t = smoothstep(age, 0, shrub ? .48 : 1.25 + .17 * variation);
      const drop = t * t;
      this.delta.set(
        1 - (shrub ? .29 : .09) * t, (shrub ? .45 : .14) * t, 0, 0,
        0, 1 - (shrub ? .77 : .91) * drop, 0, 0,
        0, 0, 1 - (shrub ? .35 : .08) * t, 0,
        0, 0, 0, 1,
      );
    }
    this.delta.premultiply(this.hinge).multiply(this.inverse);
    const ash = kind === 'tree' ? .13 : .21;
    this.tint.setRGB(1 - (1 - ash * 1.43) * scorch, 1 - (1 - ash * .76) * scorch,
      1 - (1 - ash * .61) * scorch);
  }
}
