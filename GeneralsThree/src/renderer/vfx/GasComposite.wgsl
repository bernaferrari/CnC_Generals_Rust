fn resolveGas(uv: vec2f, scene: texture_2d<f32>, gas: texture_2d<f32>, smp: sampler,
              depth: texture_depth_multisampled_2d, fires: i32) -> vec4f {
  let high = vec2f(textureDimensions(scene));
  let pixel = vec2i(high * uv);
  let base = textureLoad(scene, pixel, 0).rgb;
  let filtered = textureSampleLevel(gas, smp, uv, 0.0);
  if (fires == 0 && filtered.a < 0.0001) { return vec4f(base, 1.0); }
  let low = vec2f(textureDimensions(gas));
  let surface = 1.0 - textureLoad(depth, pixel, 0);
  let coord = uv * low - 0.5;
  let f = fract(coord);
  var sum = vec4f(0.0);
  var total = 0.0;
  // Reject samples from behind silhouettes when upscaling the plume.
  for (var y = 0; y < 2; y++) {
    for (var x = 0; x < 2; x++) {
      let p = clamp(vec2i(floor(coord)) + vec2i(x,y), vec2i(0), vec2i(low) - 1);
      let q = vec2i((vec2f(p) + 0.5) / low * high);
      let neighbor = 1.0 - textureLoad(depth, q, 0);
      let delta = abs(surface - neighbor) / max(max(surface, neighbor), 1e-6);
      let w = select(1.0 - f.x, f.x, x == 1) * select(1.0 - f.y, f.y, y == 1)
              * (1.0 - smoothstep(0.012, 0.055, delta));
      sum += textureLoad(gas, p, 0) * w;
      total += w;
    }
  }
  let cloud = sum / max(total, 0.001);
  // Scatter only excess HDR radiance into a soft halo around hot folds.
  var glow = vec3f(0.0);
  for (var i = 0; i < 16 && fires > 0; i++) {
    let theta = f32(i) * 2.39996;
    let offset = vec2f(cos(theta), sin(theta)) * (1.5 + 0.14 * f32(i*i)) / low.y;
    let light = textureSampleLevel(gas, smp, uv + offset * vec2f(low.y/low.x, 1.0), 0.0).rgb;
    glow += max(light - 1.0, vec3f(0.0)) / (1.0 + light);
  }
  return vec4f(base * (1.0 - cloud.a) + cloud.rgb + glow * 0.032, 1.0);
}
