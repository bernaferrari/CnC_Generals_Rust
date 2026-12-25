import { Vector2, type MeshStandardMaterial } from 'three/webgpu';
import { cameraPosition, float, positionGeometry, positionLocal, texture, uniform, wgslFn } from 'three/tsl';
import type { VegetationWind } from './VegetationWind.ts';
import type { GroundWear } from './GroundWear.ts';

// Three applies the instance transform before positionNode. Work in the
// transformed space so all trees bend in the same world wind direction.
const displace = wgslFn(`
fn sway(p: vec3f, height: f32, bounds: vec2f, eye: vec3f, wind: vec2f, time: f32,
  grassRange: f32, grass: f32, crushed: f32, count: i32, a: vec4f, b: vec4f, c: vec4f, d: vec4f,
  e: vec4f, f: vec4f, g: vec4f, h: vec4f) -> vec3f {
  let span = saturate((height - bounds.x) * bounds.y);
  let phase = dot(p.xz, vec2f(0.047, 0.024)) - time * 1.95;
  let distanceFade = 1.0 - smoothstep(0.58 * grassRange, grassRange, distance(p, eye));
  var motion = wind * (0.36 + 0.19 * sin(phase) + 0.11 * cos(phase * 1.53 - p.z * 0.058));
  let sources = array<vec4f, 8>(a,b,c,d,e,f,g,h);
  for (var i = 0; i < count; i++) {
    let source = sources[i];
    let radial = p.xz - source.xy;
    let r = length(radial);
    let front = 1.0 - smoothstep(0.0, 1.0, abs(r - source.z) / (source.z * 0.23 + 10.0));
    let rotor = 1.0 - smoothstep(0.25, 1.0, r / max(source.z, 0.001));
    motion += radial / max(1.0, r) * abs(source.w) * select(front, rotor, source.w < 0.0);
  }
  motion *= span * span * mix(min(0.48, 0.01 / bounds.y), 0.21, grass) * distanceFade;
  let sink = grass * (1.0 - distanceFade * (1.0 - smoothstep(0.08, 0.92, crushed)));
  return p + vec3f(motion.x, -sink * span * 5.0, motion.y);
}`);

export function nativeWind(material: MeshStandardMaterial, range: Vector2, u: VegetationWind['uniforms'], wear?: GroundWear) {
  const footprint = wear && texture(wear.texture,
    positionLocal.xz.sub(uniform(wear.uv).xy).mul(uniform(wear.uv).zw)).level(0);
  const positionNode = displace(positionLocal, positionGeometry.y, uniform(range), cameraPosition,
    uniform(u.breeze.value), uniform(0).onRenderUpdate(() => u.breezeTime.value),
    uniform(735).onRenderUpdate(() => u.grassRange.value), float(wear ? 1 : 0),
    footprint ? footprint.a.max(footprint.b) : float(0),
    uniform(0, 'int').onRenderUpdate(() => u.gustCount.value), ...u.gusts.value.map(v => uniform(v)));
  Object.assign(material, { positionNode });
}
