import { DataTexture, FloatType, MeshBasicNodeMaterial, RGBAFormat, type DirectionalLight,
  type ShaderMaterial } from 'three/webgpu';
import { attribute, cameraPosition, normalWorld, positionWorld, sampler, shadow, texture,
  uniform, wgslFn } from 'three/tsl';
import shroudLight from '../fow/Shroud.wgsl?raw';
import river from './Water.wgsl?raw';

// Reuse the water controller's scene bindings. Texture nodes keep their
// identity across mirror resizes and shroud grid replacements.
export function nativeWater(u: ShaderMaterial['uniforms'], sun: DirectionalLight) {
  const material = new MeshBasicNodeMaterial({ transparent: true, depthWrite: false, fog: false });
  const data = new Float32Array(u.uLightPos.value.length * 12);
  const effects = new DataTexture(data, 3, data.length / 12, RGBAFormat, FloatType);
  const waves = texture(u.uWaves.value);
  const mirror = texture(u.uMirror.value);
  const shroud = texture(u.uShroudTex.value);
  const scalar = (key: string, type = 'float') => uniform(0, type).onRenderUpdate(() => u[key].value);
  const sunlight = shadow(sun);
  const shadows = uniform(1).onRenderUpdate(() => sun.castShadow ? 1 : 0);
  material.fragmentNode = wgslFn(river + shroudLight)(
    positionWorld, normalWorld, attribute('current', 'vec2'), cameraPosition,
    texture(u.uHeightTex.value ?? u.uWaves.value), uniform(u.uHeightSize.value),
    uniform(u.uHeightOrigin.value), uniform(Number(u.uHasBed.value)),
    waves, sampler(waves), scalar('uTime'),
    mirror, sampler(mirror), scalar('uMirrorLevel'), uniform(u.uMirrorVP.value),
    uniform(u.uWaterColor.value), uniform(u.uSunDir.value), uniform(u.uSunColor.value),
    scalar('uDaylight'), sunlight.r.mul(shadows).add(shadows.oneMinus()),
    scalar('uLightCount', 'int'), scalar('uRotorCount', 'int'), texture(effects),
    uniform(u.uFogColor.value), scalar('uFogStart'), scalar('uFogEnd'),
    scalar('uCaustics'), scalar('uFoam'), scalar('uClarity'), scalar('uBaseOpacity'), scalar('uClearDepth'),
    shroud, sampler(shroud), uniform(u.uShroudOrigin.value), uniform(u.uShroudSize.value),
    scalar('uShroudActive'), uniform(u.uShroudTint.value),
  );
  material.addEventListener('dispose', () => effects.dispose());
  return {
    material,
    update() {
      shroud.value = u.uShroudTex.value;
      for (let i = 0; i < u.uLightCount.value; i++) {
        u.uLightPos.value[i].toArray(data, i * 12);
        u.uLightColor.value[i].toArray(data, i * 12 + 4);
      }
      for (let i = 0; i < u.uRotorCount.value; i++) u.uRotors.value[i].toArray(data, i * 12 + 8);
      if (!effects.version || u.uLightCount.value || u.uRotorCount.value) effects.needsUpdate = true;
    },
  };
}
