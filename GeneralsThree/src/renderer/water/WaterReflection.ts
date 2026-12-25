import { profiles } from '../Quality.ts';
import * as THREE from 'three';

// Reflect the eye, up and aim vectors in a horizontal lake. Replacing the
// near clip plane also clips custom terrain and VFX shaders, which do not
// implement Three's material clipping chunks.
export function mirrorCamera(camera: THREE.PerspectiveCamera, level: number, mirror: THREE.PerspectiveCamera): void {
  mirror.copy(camera, false);
  const aim = camera.getWorldDirection(new THREE.Vector3()).add(camera.position);
  aim.y = 2 * level - aim.y;
  mirror.position.y = 2 * level - camera.position.y;
  mirror.up.setFromMatrixColumn(camera.matrixWorld, 1);
  mirror.up.y *= -1;
  mirror.lookAt(aim);
  mirror.updateMatrixWorld();
  const plane = new THREE.Plane(new THREE.Vector3(0, 1, 0), -level + 0.05).applyMatrix4(mirror.matrixWorldInverse);
  const clip = new THREE.Vector4(...plane.normal.toArray(), plane.constant);
  // Oblique frustum clipping (Lengyel). Keep the opposite far corner fixed.
  const far = new THREE.Vector4(Math.sign(clip.x), Math.sign(clip.y), 1, 1)
    .applyMatrix4(camera.projectionMatrixInverse);
  // WebGPU clips against z = 0. WebGL clips against z = -w.
  const native = camera.coordinateSystem === THREE.WebGPUCoordinateSystem;
  clip.multiplyScalar((native ? 1 : 2) / clip.dot(far));
  const p = mirror.projectionMatrix.elements;
  p[2] = clip.x;
  p[6] = clip.y;
  p[10] = clip.z + (native ? 0 : 1);
  p[14] = clip.w;
  mirror.projectionMatrixInverse.copy(mirror.projectionMatrix).invert();
}

// One mirror for the dominant visible water level. Avoid a full secondary
// render for tiny or offscreen ponds. Water on other levels retains sky.
export class WaterReflection {
  private target?: THREE.WebGLRenderTarget;
  private readonly camera = new THREE.PerspectiveCamera();
  private readonly frustum = new THREE.Frustum();
  private readonly matrix = new THREE.Matrix4();
  private readonly bounds = new THREE.Box3();
  private readonly size = new THREE.Vector2();
  private readonly point = new THREE.Vector3();
  private last = -Infinity;
  readonly uniforms = {
    uMirror: { value: null as THREE.Texture | null },
    uMirrorVP: { value: new THREE.Matrix4() },
    uMirrorLevel: { value: -1e6 },
  };

  // Bind a stable texture before compiling the node material, even when
  // the first frame has all water outside the frustum.
  bindTexture(): THREE.WebGLRenderTarget {
    this.target ??= new THREE.WebGLRenderTarget(1, 1, { type: THREE.HalfFloatType });
    this.uniforms.uMirror.value = this.target.texture;
    return this.target;
  }

  render(renderer: THREE.WebGLRenderer, scene: THREE.Scene, camera: THREE.PerspectiveCamera, group: THREE.Group, detail = 2): void {
    const profile = profiles[detail];
    const u = this.uniforms;
    this.matrix.multiplyMatrices(camera.projectionMatrix, camera.matrixWorldInverse);
    this.frustum.setFromProjectionMatrix(this.matrix, camera.coordinateSystem);
    let best = 0.002, level = -1e6;
    for (const mesh of group.children) {
      if (!(mesh instanceof THREE.Mesh) || !mesh.visible) continue;
      const geometry = mesh.geometry;
      if (!geometry.boundingBox) geometry.computeBoundingBox();
      const box = this.bounds.copy(geometry.boundingBox);
      if (!this.frustum.intersectsBox(box) || camera.position.y < box.max.y + 1) continue;
      const distance = Math.max(1, box.distanceToPoint(camera.position));
      const area = (box.max.x - box.min.x) * (box.max.z - box.min.z) / (distance * distance);
      if (area > best) {
        best = area;
        level = box.getCenter(this.point).y;
      }
    }
    if (level < -1e5) {
      u.uMirrorLevel.value = -1e6;
      return;
    }
    // Reprojection follows a moving camera between updates. This caps the
    // second scene draw on high refresh rate displays.
    const now = performance.now();
    if (u.uMirrorLevel.value === level && now - this.last < 1000 / profile.hz) return;
    this.last = now;
    renderer.getDrawingBufferSize(this.size);
    const scale = Math.min(0.45, profile.mirror / this.size.x, profile.mirror * 0.625 / this.size.y);
    const w = Math.max(1, Math.round(this.size.x * scale)), h = Math.max(1, Math.round(this.size.y * scale));
    const target = this.bindTexture();
    target.setSize(w, h);
    mirrorCamera(camera, level, this.camera);
    u.uMirrorVP.value.multiplyMatrices(this.camera.projectionMatrix, this.camera.matrixWorldInverse);
    u.uMirrorLevel.value = level;
    const old = renderer.getRenderTarget();
    const shadow = renderer.shadowMap.autoUpdate;
    const visible = group.visible;
    try {
      group.visible = false;
      renderer.shadowMap.autoUpdate = false;
      renderer.setRenderTarget(target);
      if (!renderer.autoClear) renderer.clear();
      renderer.render(scene, this.camera);
    } finally {
      renderer.setRenderTarget(old);
      renderer.shadowMap.autoUpdate = shadow;
      group.visible = visible;
    }
  }

  clear(): void {
    this.target?.dispose();
    this.target = undefined;
    this.uniforms.uMirror.value = null;
    this.uniforms.uMirrorLevel.value = -1e6;
    this.last = -Infinity;
  }
}
