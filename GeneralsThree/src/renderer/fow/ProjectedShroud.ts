import type * as THREE from 'three';
import type { FowSystem } from './FowSystem.ts';

// Same four bilinear taps as GameClient/terrain/shaders/projected_shroud_sample.wgsl.
// Cubic B-spline weights smooth the corners of cells as a unit uncovers the map.
export const projectedShroud = /* glsl */ `
  uniform sampler2D uShroudTex;
  uniform vec2 uShroudOrigin;
  uniform vec2 uShroudSize;
  uniform float uShroudActive;
  uniform vec3 uShroudTint;

  float visibilityAt(vec2 xz) {
    if (uShroudActive < 0.5) return 1.0;
    vec2 size = vec2(textureSize(uShroudTex, 0));
    vec2 p = (xz - uShroudOrigin) / uShroudSize * size - 0.5;
    vec2 f = fract(p), g = 1.0 - f;
    vec2 a = g * g * g / 6.0;
    vec2 d = f * f * f / 6.0;
    vec2 low = a + (4.0 - 6.0 * f * f + 3.0 * f * f * f) / 6.0;
    vec2 high = 1.0 - low;
    vec2 base = floor(p) + 0.5;
    vec2 lo = (base - a / low) / size;
    vec2 hi = (base + 1.0 + d / high) / size;
    vec2 top = vec2(texture(uShroudTex, lo).r, texture(uShroudTex, vec2(hi.x, lo.y)).r);
    vec2 bottom = vec2(texture(uShroudTex, vec2(lo.x, hi.y)).r, texture(uShroudTex, hi).r);
    return dot(mix(top, bottom, high.y), vec2(low.x, high.x));
  }

  vec3 shroudLight(float level) {
    // Keep a faint, cool silhouette of the land beyond explored cells.
    vec3 dark = vec3(0.041, 0.058, 0.089) * mix(vec3(1.0), uShroudTint, 0.55);
    return mix(dark, vec3(1.0), level * level);
  }
`;

// Opaque and cutout map objects share the exact same projection as the bed.
// Use transformed positions after skinning and apply instance transforms once.
export function projectShroud(material: THREE.MeshStandardMaterial, fow: FowSystem): void {
  if (fow.native) return fow.native.attach(material);
  material.onBeforeCompile = (program) => {
    Object.assign(program.uniforms, fow.uniforms);
    program.vertexShader = 'varying vec2 vShroudXZ;\n' +
      program.vertexShader.replace('#include <project_vertex>', `
        #include <project_vertex>
        vec4 shroudPosition = vec4(transformed, 1.0);
        #ifdef USE_INSTANCING
          shroudPosition = instanceMatrix * shroudPosition;
        #endif
        vShroudXZ = (modelMatrix * shroudPosition).xz;
      `);
    program.fragmentShader = projectedShroud + 'varying vec2 vShroudXZ;\n' +
      program.fragmentShader.replace('#include <opaque_fragment>', `
        outgoingLight *= shroudLight(visibilityAt(vShroudXZ));
        #include <opaque_fragment>
      `);
  };
}
