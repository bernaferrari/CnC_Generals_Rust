fn shroudLight(xz: vec2f, uShroudTex: texture_2d<f32>, shroudSampler: sampler, uShroudOrigin: vec2f,
    uShroudSize: vec2f, uShroudActive: f32, uShroudTint: vec3f) -> vec3f {
  if (uShroudActive < 0.5) { return vec3f(1.0); }
  let size = vec2f(textureDimensions(uShroudTex, 0));
  let p = (xz - uShroudOrigin) / uShroudSize * size - 0.5;
  let f = fract(p); let g = 1.0 - f;
  let a = g * g * g / 6.0;
  let d = f * f * f / 6.0;
  let low = a + (4.0 - 6.0 * f * f + 3.0 * f * f * f) / 6.0;
  let high = 1.0 - low;
  let base = floor(p) + 0.5;
  let lo = (base - a / low) / size;
  let hi = (base + 1.0 + d / high) / size;
  let top = vec2f(textureSampleLevel(uShroudTex, shroudSampler,  lo, 0.0).r, textureSampleLevel(uShroudTex, shroudSampler,  vec2f(hi.x, lo.y), 0.0).r);
  let bottom = vec2f(textureSampleLevel(uShroudTex, shroudSampler,  vec2f(lo.x, hi.y), 0.0).r, textureSampleLevel(uShroudTex, shroudSampler,  hi, 0.0).r);
  let level = dot(mix(top, bottom, high.y), vec2f(low.x, high.x));
  // Keep a faint, cool silhouette of the land beyond explored cells.
  let dark = vec3f(0.041, 0.058, 0.089) * mix(vec3f(1.0), uShroudTint, 0.55);
  return mix(dark, vec3f(1.0), level * level);
}
