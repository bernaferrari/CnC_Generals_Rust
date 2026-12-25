import { DataTexture, FloatType, MeshStandardNodeMaterial, RGFormat, type DataArrayTexture, type Vector2 } from 'three/webgpu';
import { mix, normalView, normalWorld, positionView, positionWorld, sampler, texture, uniform, vec3, wgslFn } from 'three/tsl';
import type { FowUniforms } from '../fow/FowSystem.ts';
import type { GroundWear } from './GroundWear.ts';
import shroudLight from '../fow/Shroud.wgsl?raw';
import ground from './Ground.wgsl?raw';

const relief = wgslFn(`
fn relief(p: vec3f, n: vec3f, grain: f32, wear: vec3f) -> vec3f {
  let dx = dpdx(p);
  let dy = dpdy(p);
  let u = cross(dy, n);
  let v = cross(n, dx);
  let det = dot(dx, u);
  let fade = 1.0 - smoothstep(0.45, 1.25, max(length(dx), length(dy)));
  let height = dot(wear, vec3f(-4.5, 1.8, -0.5)) + grain * fade * 0.14;
  let slope = (u * dpdx(height) + v * dpdy(height)) * sign(det) / max(0.00001, abs(det));
  return normalize(n - slope);
}`);

export function nativeGround(layers: DataArrayTexture, corners: DataTexture, info: Vector2[],
  origin: Vector2, scale: number, wear: GroundWear, fow: FowUniforms, detail: () => number) {
  const classes = new DataTexture(new Float32Array(info.flatMap(v => v.toArray())), info.length, 1, RGFormat, FloatType);
  classes.needsUpdate = true;
  const material = new MeshStandardNodeMaterial({ roughness: 0.94, metalness: 0.01 });
  const array = texture(layers);
  const paint = wgslFn(ground)(positionWorld, normalWorld, uniform(origin), uniform(scale),
    array, sampler(array), texture(corners), texture(classes), uniform(1).onRenderUpdate(detail)).toVar();
  const transform = uniform(wear.uv);
  const mask = texture(wear.texture, positionWorld.xz.sub(transform.xy).mul(transform.zw)).toVar();
  const shroud = texture(fow.uShroudTex.value);
  const shade = wgslFn(shroudLight)(positionWorld.xz, shroud, sampler(shroud),
    uniform(fow.uShroudOrigin.value), uniform(fow.uShroudSize.value),
    uniform(0).onRenderUpdate(() => fow.uShroudActive.value), uniform(fow.uShroudTint.value));
  const soil = mix(paint.rgb, vec3(.073, .049, .036), mask.g.mul(.3024));
  material.colorNode = soil.mul(mask.r.mul(.72).oneMinus()).mul(mask.b.mul(.46).oneMinus()).mul(shade);
  material.normalNode = relief(positionView, normalView, paint.a, mask.rgb);
  material.addEventListener('dispose', () => classes.dispose());
  return { material, update() { shroud.value = fow.uShroudTex.value; } };
}
