fn river(vWorldPos: vec3f, vNormal: vec3f, vCurrent: vec2f, cameraPosition: vec3f,
  uHeightTex: texture_2d<f32>, uHeightSize: vec2f, uHeightOrigin: vec2f, uHasBed: f32,
  uWaves: texture_2d<f32>, waveSampler: sampler, uTime: f32,
  uMirror: texture_2d<f32>, mirrorSampler: sampler, uMirrorLevel: f32, uMirrorVP: mat4x4f,
  uWaterColor: vec3f, uSunDir: vec3f, uSunColor: vec3f, uDaylight: f32, lit: f32,
  uLightCount: i32, uRotorCount: i32, effects: texture_2d<f32>,
  uFogColor: vec3f, uFogStart: f32, uFogEnd: f32, uCaustics: f32, uFoam: f32,
  uClarity: f32, uBaseOpacity: f32, uClearDepth: f32, uShroudTex: texture_2d<f32>,
  shroudSampler: sampler, uShroudOrigin: vec2f, uShroudSize: vec2f, uShroudActive: f32,
  uShroudTint: vec3f) -> vec4f {
  let p = vWorldPos.xz;
  let footprint = length(fwidth(p));
  let bed = waterColumn(vWorldPos, uHeightTex, uHeightSize, uHeightOrigin, uHasBed);
  let depth = max(bed.z, 0.0);

  let flow = vCurrent * (2.1 + 2.9 * smoothstep(0.2, 5.0, depth));
  let swell = advect(uWaves, waveSampler, uTime, p, flow + vec2f(1.8, -0.8), 10.0, 1.0 / 430.0);
  let ripple = advect(uWaves, waveSampler, uTime, p + swell.xy * 2.0, flow + vec2f(-0.5, 0.9), 6.5, 1.0 / 124.0);
  var slope = swell.xy * 0.19 + ripple.xy * 0.25;
  var washFoam = 0.0;
  for (var i = 0; i < uRotorCount; i++) {
    let delta = vWorldPos - textureLoad(effects, vec2i(2, i), 0).xyz;
    let radius = textureLoad(effects, vec2i(2, i), 0).w;
    let d = length(delta.xz);
    if (d >= radius || delta.y > 0.0) { continue; }
    let wash = (1.0 - smoothstep(32.0, 95.0, -delta.y)) * (1.0 - smoothstep(0.45, 1.0, d / radius));
    let rings = sin(d * 1.1 - uTime * 8.0 + ripple.w * 2.2);
    slope += wash * (delta.xz / max(d, 1.0) * rings + ripple.xy) * 0.17;
    washFoam += wash * smoothstep(0.15, 0.43, d / radius) * smoothstep(0.15, 1.0, rings + ripple.w);
  }
  let N = normalize(vNormal - vec3f(slope.x, 0.0, slope.y));
  let V = normalize(cameraPosition - vWorldPos);
  let facing = saturate(dot(N, V));
  let sun = uSunColor * lit;
  let light = uDaylight * (vec3f(0.40, 0.48, 0.55) + sun * 0.43);

  // Refract the optical depth along the local riverbed, keeping the actual
  // shoreline fixed. Light returning through the shallows reveals the bed.
  let bent = max(0.0, depth - dot(bed.xy, slope) * min(depth, 12.0) * 0.25);
  let path = bent / max(facing, 0.50);
  let transmission = exp(-path / (uClearDepth * max(uClarity, 0.05)));
  var body = mix(uWaterColor, vec3f(0.043, 0.32, 0.27), transmission);
  body *= 0.91 + 0.25 * swell.w + 0.11 * ripple.z;
  let net = max(0.0, 1.0 - abs(swell.x + ripple.y) * 2.3);
  let resolved = 1.0 - smoothstep(0.65, 2.6, footprint);
  let caustic = pow(net, 4.0) * transmission * smoothstep(0.18, 0.95, depth) * resolved;
  var col = body * light + uDaylight * sun * vec3f(0.10, 0.15, 0.11) * caustic * uCaustics;

  // Reflect the sky gradient and passing clouds, with brighter grazing angles.
  let ray = reflect(-V, N);
  let clouds = (p + ray.xz * 210.0 / max(ray.y, 0.32)) / 3200.0;
  let cloud = textureSample(uWaves, waveSampler, clouds + uTime * vec2f(0.001, 0.0003)).a;
  var sky = mix(uFogColor, vec3f(0.11, 0.31, 0.56), saturate(ray.y));
  sky = mix(sky, vec3f(0.78, 0.83, 0.89), 0.48 * smoothstep(0.42, 0.89, cloud));
  var reflected = sky * light;
  let plane = 1.0 - smoothstep(0.3, 3.0, abs(uMirrorLevel - vWorldPos.y));
  if (plane > 0.0) {
    let q = uMirrorVP * vec4f(vWorldPos, 1.0);
    var uv = 0.5 + 0.5 * q.xy / max(0.001, q.w);
    uv += slope * vec2f(0.021, 0.047) * smoothstep(0.0, 2.5, depth);
    let edge = smoothstep(vec2f(0.0), vec2f(0.04), min(uv, 1.0 - uv));
    let sceneColor = textureSampleLevel(uMirror, mirrorSampler, vec2f(uv.x, 1.0 - uv.y), 0.0).rgb;
    // Open sky in the mirror is cleared to fog color. Restore the moving
    // cloud layer there while preserving dark bridge and tree silhouettes.
    let geometry = smoothstep(0.015, 0.12, distance(sceneColor, uFogColor));
    reflected = mix(reflected, sceneColor, edge.x * edge.y * plane * geometry);
  }
  let mirror = 0.06 + 0.075 * plane + 0.68 * pow(1.0 - facing, 4.0);
  // Selective absorption gives the shallows a green cast and keeps deep
  // sections blue even with a bright overcast sky in the reflection.
  reflected *= mix(vec3f(0.49, 0.84, 1.0), vec3f(1.0), pow(1.0 - facing, 3.0));
  col = mix(col, reflected, mirror * smoothstep(0.0, 1.1, depth));
  let alignment = saturate(dot(N, normalize(uSunDir + V)));
  let glint = pow(alignment, 340.0) * resolved * smoothstep(-0.2, 0.5, ripple.w);
  col += uDaylight * sun * (0.045 * pow(alignment, 24.0) + 1.3 * glint);
  for (var i = 0; i < uLightCount; i++) {
    let delta = textureLoad(effects, vec2i(0, i), 0).xyz - vWorldPos;
    let r = textureLoad(effects, vec2i(0, i), 0).w;
    let d = length(delta);
    if (d >= r) { continue; }
    let L = delta / max(d, 0.001);
    let att = pow(1.0 - d / r, 2.0) * textureLoad(effects, vec2i(1, i), 0).w;
    let spark = pow(saturate(dot(ray, L)), 48.0);
    col += textureLoad(effects, vec2i(1, i), 0).rgb * att * (body * saturate(dot(N, L)) + 0.8 * spark);
  }

  // Break the foam into patches and leave flat submerged sandbars clear.
  let bankDistance = depth / max(length(bed.xy), 0.02);
  let surge = 0.5 + 0.5 * sin(0.91 * uTime + dot(p, vec2f(0.035, 0.042)) + swell.z);
  let reach = 1.65 + 2.8 * surge;
  let wash = 1.0 - smoothstep(0.0, reach, bankDistance);
  let lip = 1.0 - smoothstep(0.0, 1.25 + footprint, abs(bankDistance - reach));
  let bubbles = smoothstep(-0.45, 0.50, swell.w + ripple.z + ripple.w * 0.55);
  let foam = saturate(uFoam * bubbles * (0.96 * wash + 0.46 * surge * lip + 0.72 * washFoam));
  col = mix(col, vec3f(0.77, 0.87, 0.90) * light, foam);
  let cover = mix(uBaseOpacity, 1.0, 0.96) * (1.0 - 0.88 * transmission * sqrt(transmission));
  let alpha = max(cover, foam * 0.9) * smoothstep(0.0, 0.26, depth);

  col *= shroudLight(p, uShroudTex, shroudSampler, uShroudOrigin, uShroudSize, uShroudActive, uShroudTint);
  if (uFogEnd > uFogStart) {
    let f = saturate((length(cameraPosition - vWorldPos) - uFogStart) / (uFogEnd - uFogStart));
    col = mix(col, uFogColor, f);
  }

  return vec4f(col, alpha);
}
// Match TerrainRenderer's two triangles per cell, not bilinear texture
// filtering. Sample the actual grid vertices, including the playable border.
fn waterColumn(p: vec3f, uHeightTex: texture_2d<f32>, uHeightSize: vec2f, uHeightOrigin: vec2f, uHasBed: f32) -> vec3f {
  if (uHasBed < 0.5) { return vec3f(0.0, 0.0, 8.0); }
  let limit = vec2i(textureDimensions(uHeightTex, 0)) - 1;
  let cellsPerUnit = vec2f(limit) / uHeightSize;
  let grid = clamp((p.xz - uHeightOrigin) * cellsPerUnit, vec2f(0.0), vec2f(limit));
  let lo = vec2i(grid);
  let hi = min(lo + 1, limit);
  let f = fract(grid);
  let origin = textureLoad(uHeightTex, lo, 0).rg;
  let a = origin.r;
  let b = textureLoad(uHeightTex, vec2i(hi.x, lo.y), 0).r;
  let c = textureLoad(uHeightTex, vec2i(lo.x, hi.y), 0).r;
  let d = textureLoad(uHeightTex, hi, 0).r;
  let farWeight = select(min(f.x, f.y), max(f.x + f.y - 1.0, 0.0), origin.g > 0.5);
  let h = a + (b - a) * f.x + (c - a) * f.y + (a - b - c + d) * farWeight;
  // Smooth the bank slope separately so a diagonal never draws a foam line.
  let bank = vec2f(mix(b - a, d - c, f.y), mix(c - a, d - b, f.x));
  return vec3f(bank * cellsPerUnit, p.y - h);
}

// Two staggered phases keep the texture moving downstream without letting
// differences in bank velocity stretch it out over a long match.
fn advect(uWaves: texture_2d<f32>, waveSampler: sampler, uTime: f32, p: vec2f, velocity: vec2f, period: f32, scale: f32) -> vec4f {
  let t = fract(uTime / period);
  let t2 = fract(t + 0.5);
  let a = textureSample(uWaves, waveSampler, (p - velocity * ((t - 0.5) * period)) * scale);
  let b = textureSample(uWaves, waveSampler, (p - velocity * ((t2 - 0.5) * period)) * scale + vec2f(0.34, 0.71));
  let blend = smoothstep(0.0, 1.0, abs(t * 2.0 - 1.0));
  return (mix(a, b, blend) * 2.0 - 1.0) * inverseSqrt(1.0 - 2.0 * blend * (1.0 - blend));
}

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
