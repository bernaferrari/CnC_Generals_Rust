import * as THREE from 'three';
import type { WireFrame } from '../../protocol/types.ts';
import type { CombatScene } from '../vfx/CombatScene.ts';
import type { FowSystem } from '../fow/FowSystem.ts';
import type { GroundWear } from './GroundWear.ts';

const vertexWind = /* glsl */ `
  uniform float grassRange;
  uniform vec2 breeze;
  uniform float breezeTime;
  uniform vec4 gusts[8];
  uniform int gustCount;
  vec2 vegetationWind(vec3 root, float height) {
    float phase = dot(root.xz, vec2(0.047, 0.024)) - breezeTime * 1.95;
    float wave = 0.75 + 0.37 * sin(phase) + 0.22 * cos(phase * 1.53 - root.z * 0.058);
    vec2 displacement = breeze * wave * (0.45 + 0.13 * sin(root.x * 1.78 + breezeTime * 4.0));
    for (int i = 0; i < gustCount; ++i) {
      vec4 source = gusts[i];
      vec2 radial = root.xz - source.xy;
      float d = length(radial);
      float force = source.w < 0.0
        ? -source.w * (1.0 - smoothstep(0.25, 1.0, d / source.z))
        : source.w * (1.0 - smoothstep(0.0, 1.0, abs(d - source.z) / (source.z * 0.23 + 10.)));
      displacement += radial / max(1., d) * force;
    }
    return displacement * height;
  }
`;

// Shared canopy and grass displacement. Trees render the same motion in the
// depth pass so a moving branch and its leaf cutout cast a single silhouette.
export class VegetationWind {
  native?: typeof import('./NativeWind.ts').nativeWind;
  readonly uniforms = {
    grassRange: { value: 735 }, breezeTime: { value: 0 }, breeze: { value: new THREE.Vector2() },
    gusts: { value: Array.from({ length: 8 }, () => new THREE.Vector4()) }, gustCount: { value: 0 },
  };

  update(frame: WireFrame, combat: CombatScene, fow?: FowSystem): void {
    const { breezeTime, breeze, gusts, gustCount } = this.uniforms;
    breezeTime.value = combat.time;
    breeze.value.set(...(frame.windXz ?? [3, 1.1] as const)).clampLength(0, 14);
    let n = 0;
    for (const blast of combat.blasts) {
      if (n === gusts.value.length) break;
      if (blast.kind === 'muzzle' || blast.kind === 'hit') continue;
      const t = blast.age / (blast.nuclear ? 2.5 : 0.84);
      if (t >= 1 || t < 0) continue;
      const radius = blast.frontRadius ?? blast.radius * 1.6 * Math.sqrt(t);
      gusts.value[n++].set(blast.position.x, blast.position.z, radius, (blast.nuclear ? 15 : 9) * (1 - t));
    }
    for (const o of frame.objects) {
      if (n === gusts.value.length) break;
      if (o.objectType !== 'aircraft' || o.destroyed || o.effectivelyStealthed || o.presentationOpacity < 0.1) continue;
      if (!/comanche|helix|chinook|helicopter|littlebird/i.test(o.templateName)) continue;
      const [x, y, z] = o.position;
      if (fow && !fow.visibleAt(x, z)) continue;
      const fade = 1 - THREE.MathUtils.smoothstep(y - combat.ground.heightAt(x, z), 30, 110);
      if (fade > 0) gusts.value[n++].set(x, z, Math.max(o.selectionRadius * 2.7, 34), -8 * fade);
    }
    gustCount.value = n;
  }

  attach(mesh: THREE.InstancedMesh<THREE.BufferGeometry, THREE.MeshStandardMaterial>, wear?: GroundWear): void {
    if (!mesh.geometry.boundingBox) mesh.geometry.computeBoundingBox();
    const bounds = mesh.geometry.boundingBox;
    const range = new THREE.Vector2(bounds?.min.y ?? 0, 1 / Math.max(1, bounds ? bounds.max.y - bounds.min.y : 1));
    if (this.native) return this.native(mesh.material, range, this.uniforms, wear);
    const apply = (material: THREE.Material) => {
      const previous = material.onBeforeCompile;
      const key = material.customProgramCacheKey();
      material.customProgramCacheKey = () => key + (wear ? ':meadow' : ':grove');
      material.onBeforeCompile = (shader, renderer) => {
        previous.call(material, shader, renderer);
        Object.assign(shader.uniforms, this.uniforms, { stemBounds: { value: range } });
        if (wear) Object.assign(shader.uniforms, { wearMap: { value: wear.texture }, wearUv: { value: wear.uv } });
        shader.vertexShader = vertexWind + `
          uniform vec2 stemBounds;
          ${wear ? 'uniform sampler2D wearMap; uniform vec4 wearUv;' : ''}
        ` + shader.vertexShader.replace('#include <begin_vertex>', `
          #include <begin_vertex>
          vec3 root = instanceMatrix[3].xyz;
          float span = clamp((position.y - stemBounds.x) * stemBounds.y, 0., 1.);
          vec2 drift = vegetationWind(root, span * span);
          ${wear ? `
            vec4 wear = texture2D(wearMap, (root.xz - wearUv.xy) * wearUv.zw);
            float crushed = max(wear.a, wear.b);
            transformed.y *= 1. - smoothstep(.08, .92, crushed);
            transformed.x += span * crushed * 1.2;
            drift *= .21 * (1. - crushed);
            transformed *= 1. - smoothstep(grassRange * .58, grassRange, length(root - cameraPosition));
          ` : `
            // Leave roots fixed, and let wind die as the trunk topples.
            drift *= smoothstep(.14, .92, normalize(instanceMatrix[1].xyz).y)
              * min(.48, .010 / stemBounds.y);
            drift.y += .08 * span * sin(breezeTime * 5. + position.x * 1.8 + root.z);
          `}
          vec3 offset = vec3(drift.x, 0., drift.y);
          transformed += transpose(mat3(instanceMatrix)) * offset /
            max(dot(instanceMatrix[0].xyz, instanceMatrix[0].xyz), 0.001);
        `);
      };
    };
    apply(mesh.material);
    if (mesh.castShadow) {
      const depth = new THREE.MeshDepthMaterial({ depthPacking: THREE.RGBADepthPacking });
      apply(depth);
      mesh.customDepthMaterial = depth;
    }
  }
}
