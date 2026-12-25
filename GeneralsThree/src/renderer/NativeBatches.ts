import * as THREE from 'three';
import type { Node } from 'three/webgpu';

// Three r175 picks a fixed uniform array for <=1000 visible instances, then
// binds the entire backing allocation. A growing effect batch can exceed
// either the declared array length or WebGPU's 64 KiB uniform limit. Give
// TSL a stable array size for small pools and select instanced attributes
// for larger ones. Degenerate spare triangles cover no pixels.
const ATTRIBUTE_THRESHOLD = 1001;

export class NativeBatches {
  constructor(private readonly rgba?: Node) {}

  private readonly restore: [THREE.InstancedMesh, number][] = [];
  private readonly previous = new WeakMap<THREE.InstancedMesh, number>();

  private prepare = (o: THREE.Object3D): void => {
    if (!(o instanceof THREE.InstancedMesh)) return;
    const { instanceMatrix, count } = o;
    // r175 NodeMaterial reads the RGB channels only. Keep the per-particle
    // opacity, including the end of each trail and the spaces between sparks.
    if (this.rgba && o.geometry.getAttribute('color')?.itemSize === 4 &&
      !Array.isArray(o.material) && o.material.vertexColors) {
      Object.assign(o.material, { vertexColors: false, colorNode: this.rgba });
      o.material.needsUpdate = true;
    }
    if (count === 0) {
      // Three may prepare a bind group even for a zero-instance draw.
      this.restore.push([o, 0]);
      o.visible = false;
      return;
    }
    const required = Math.min(ATTRIBUTE_THRESHOLD, instanceMatrix.count);
    const last = this.previous.get(o) ?? required;
    this.previous.set(o, Math.min(count, required));
    if (count >= required) return;
    if (last > count) {
      instanceMatrix.array.fill(0, count * 16, last * 16);
      instanceMatrix.needsUpdate = true;
    }
    this.restore.push([o, count]);
    o.count = required;
  };

  render(scene: THREE.Scene, draw: () => void): void {
    try {
      scene.traverseVisible(this.prepare);
      draw();
    } finally {
      for (const [pool, count] of this.restore) {
        pool.count = count;
        if (!count) pool.visible = true;
      }
      this.restore.length = 0;
    }
  }
}
