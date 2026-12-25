import * as THREE from 'three';
import type { RtsCameraController } from '../camera/RtsCameraController.ts';

// Fit the light's orthographic camera to the visible patch of ground. Work in
// light space so moving the tactical camera a fraction of a texel doesn't slide
// the shadow across a stationary roof. Cap the horizon for low free-camera shots.
export class SunShadow {
  private readonly right = new THREE.Vector3();
  private readonly up = new THREE.Vector3();
  private readonly ray = new THREE.Vector3();
  private readonly center = new THREE.Vector3();

  fit(sun: THREE.DirectionalLight, direction: THREE.Vector3, ctrl: RtsCameraController): void {
    const { camera, target, distance } = ctrl;
    const { shadow } = sun;
    this.right.crossVectors(camera.up, direction).normalize();
    this.up.crossVectors(direction, this.right);
    let left = Infinity, right = -Infinity, bottom = Infinity, top = -Infinity;
    let depth = 0;
    const height = target.y - camera.position.y;
    const maxRange = Math.min(2200, distance * 2.6);
    for (let i = 0; i < 4; i++) {
      this.ray.set(i & 1 ? 1 : -1, i & 2 ? 1 : -1, 0.5).unproject(camera)
        .sub(camera.position).normalize();
      const range = this.ray.y < -0.001 ? Math.min(maxRange, height / this.ray.y) : maxRange;
      this.ray.multiplyScalar(range).add(camera.position).sub(target);
      const x = this.ray.dot(this.right), y = this.ray.dot(this.up);
      left = Math.min(left, x);
      right = Math.max(right, x);
      bottom = Math.min(bottom, y);
      top = Math.max(top, y);
      depth = Math.max(depth, Math.abs(this.ray.dot(direction)));
    }

    // Reserve margin for elevated objects, terrain relief and off-screen casters.
    const halfW = Math.ceil((right - left) / 32) * 16 + 48;
    const halfH = Math.ceil((top - bottom) / 32) * 16 + 96;
    const texelX = 2 * halfW / shadow.mapSize.x;
    const texelY = 2 * halfH / shadow.mapSize.y;
    const cx = target.dot(this.right), cy = target.dot(this.up);
    this.center.copy(target)
      .addScaledVector(this.right, Math.round((cx + (left + right) / 2) / texelX) * texelX - cx)
      .addScaledVector(this.up, Math.round((cy + (bottom + top) / 2) / texelY) * texelY - cy);
    const offset = Math.ceil(depth / 64) * 64 + 320;
    const lightCamera = shadow.camera;
    if (lightCamera.right !== halfW || lightCamera.top !== halfH || lightCamera.far !== offset * 2) {
      Object.assign(lightCamera, {
        left: -halfW, right: halfW, bottom: -halfH, top: halfH, near: 1, far: offset * 2,
      });
      lightCamera.updateProjectionMatrix();
      shadow.normalBias = Math.max(0.12, Math.max(texelX, texelY) * 0.9);
      shadow.bias = -0.06 / lightCamera.far;
    }
    sun.target.position.copy(this.center);
    sun.position.copy(this.center).addScaledVector(direction, offset);
    sun.target.updateMatrixWorld();
    sun.updateMatrixWorld();
  }
}
