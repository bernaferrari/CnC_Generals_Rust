import * as THREE from 'three';
import type { WireDynamicLight } from '../protocol/types.ts';

// Standard materials use Three's own light array. Keep its length stable so
// firing a weapon never makes the driver recompile all the model shaders.
export class EffectLights {
  readonly lights = Array.from({ length: 4 }, () => new THREE.PointLight(0xffffff, 0, 1, 0));
  private readonly frustum = new THREE.Frustum();
  private readonly matrix = new THREE.Matrix4();
  private readonly sphere = new THREE.Sphere();
  private readonly scores = new Float32Array(this.lights.length);

  update(sources: WireDynamicLight[], camera: THREE.Camera): void {
    for (const light of this.lights) light.intensity = 0;
    if (!sources.length) return;

    this.frustum.setFromProjectionMatrix(this.matrix.multiplyMatrices(camera.projectionMatrix, camera.matrixWorldInverse));
    this.scores.fill(0);
    let weakest = 0;
    for (const source of sources) {
      const { radius, intensity, position, color } = source;
      if (radius <= 0 || intensity <= 0) continue;
      this.sphere.center.set(...position);
      this.sphere.radius = radius;
      if (!this.frustum.intersectsSphere(this.sphere)) continue;

      // Rank by brightness and estimated screen area. Three's zero decay uses
      // a smooth quartic cutoff, so shorten the range to keep the core local.
      const d2 = camera.position.distanceToSquared(this.sphere.center);
      const score = intensity * Math.max(...color) * Math.min(1, radius ** 2 / Math.max(1, d2));
      if (score <= this.scores[weakest]) continue;
      const light = this.lights[weakest];
      light.color.setRGB(...color);
      light.position.copy(this.sphere.center);
      light.distance = radius * 0.72;
      light.intensity = 0.55 * Math.PI * intensity;
      this.scores[weakest] = score;
      for (let i = 0; i < this.scores.length; i++) {
        if (this.scores[i] < this.scores[weakest]) weakest = i;
      }
    }
  }
}
