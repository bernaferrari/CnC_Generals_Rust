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
  origin: Vector2, scale: number, heights: Vector2, wear: GroundWear, fow: FowUniforms, detail: () => number) {
  const classes = new DataTexture(new Float32Array(info.flatMap(v => v.toArray())), info.length, 1, RGFormat, FloatType);
  classes.needsUpdate = true;
  const material = new MeshStandardNodeMaterial({ roughness: 0.94, metalness: 0.01 });
  const array = texture(layers);
  const map = texture(corners);
  const paint = wgslFn(ground)(positionWorld, normalWorld, uniform(origin), uniform(scale),
    array, sampler(array), map, texture(classes), uniform(1).onRenderUpdate(detail)).toVar();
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
  // Compile the inspector separately so the normal draw never samples
  // debug colors or branches on the inspector setting.
  const mode = uniform(0, 'int');
  const debug = wgslFn(`
    fn inspectTerrain(view: i32, p: vec3f, n: vec3f, shade: vec3f, darkTint: vec3f,
        tiles: texture_2d<f32>, grid: vec2f, count: f32, heights: vec2f) -> vec4f {
      if (view == 2) { return vec4f(n * 0.5 + 0.5, 1.0); }
      if (view == 3) {
        let at = clamp(vec2i(round(grid)), vec2i(0), vec2i(textureDimensions(tiles)) - 1);
        let id = round(textureLoad(tiles, at, 0).r * 255.0) / count;
        return vec4f(0.5 + 0.5 * cos(6.283185 * (id + vec3f(0.0, 0.33, 0.67))), 1.0);
      }
      if (view == 4) {
        let t = saturate((p.y - heights.x) / (heights.y - heights.x));
        let low = mix(vec3f(.08,.22,.55), vec3f(.18,.72,.36), smoothstep(0.0,.45,t));
        let high = mix(vec3f(.88,.72,.20), vec3f(.95,.26,.18), smoothstep(.65,1.0,t));
        let line = 1.0 - smoothstep(0.0, .08, abs(fract(p.y * .1) - .5));
        return vec4f(mix(mix(low, high, smoothstep(.4,.85,t)), vec3f(.05), line * .45), 1.0);
      }
      let dark = .041 * mix(1.0, darkTint.r, .55);
      let level = sqrt(saturate((shade.r - dark) / (1.0 - dark)));
      return vec4f(vec3f(level), 1.0);
    }`)(mode, positionWorld, normalWorld, shade, uniform(fow.uShroudTint.value), map,
      positionWorld.xz.sub(uniform(origin)).div(scale), uniform(layers.image.depth), uniform(heights));
  return {
    material,
    update() { shroud.value = fow.uShroudTex.value; },
    setDebugMode(value: number) {
      mode.value = value;
      const fragment = value > 1 ? debug : null;
      if (fragment !== material.fragmentNode || material.wireframe !== (value === 1)) {
        material.fragmentNode = fragment;
        material.wireframe = value === 1;
        material.needsUpdate = true;
      }
    },
  };
}
