import type { MeshStandardMaterial } from 'three';
import { output, positionWorld, sampler, texture, uniform, vec4, wgslFn } from 'three/tsl';
import type { FowUniforms } from './FowSystem.ts';
import shroudLight from './Shroud.wgsl?raw';

// Three's WebGPU material conversion skips onBeforeCompile. Modulate the
// lit result so shroud also covers specular highlights and emissive decals.
// Preserve the original material alpha for leaf cutouts and fading debris.
export function nativeShroud(u: FowUniforms) {
  const map = texture(u.uShroudTex.value);
  const shade = wgslFn(shroudLight)(positionWorld.xz, map, sampler(map),
    uniform(u.uShroudOrigin.value), uniform(u.uShroudSize.value),
    uniform(0).onRenderUpdate(() => u.uShroudActive.value), uniform(u.uShroudTint.value));
  const outputNode = vec4(output.rgb.mul(shade), output.a);
  return {
    attach(material: MeshStandardMaterial) {
      Object.assign(material, { outputNode });
    },
    update() { map.value = u.uShroudTex.value; },
  };
}
