// X is the reciprocal material repeat distance, Y suppresses the second
// projection on hard surfaces (paving lines must stay straight).
uniform vec2 uLayerInfo[64];

float noiseHash(vec2 p) {
  vec3 p3 = fract(p.xyx * vec3(0.1031, 0.1030, 0.0973));
  p3 += dot(p3, p3.yzx + 33.33);
  return fract((p3.x + p3.y) * p3.z);
}

float groundNoise(vec2 p) {
  vec2 i = floor(p);
  vec2 f = smoothstep(vec2(0.), vec2(1.), fract(p));
  return mix(mix(noiseHash(i), noiseHash(i + vec2(1., 0.)), f.x),
             mix(noiseHash(i + vec2(0., 1.)), noiseHash(i + 1.), f.x), f.y) - 0.5;
}

vec4 groundCorner(ivec2 cell) {
  vec4 c = texelFetch(uTileMap, clamp(cell, ivec2(0), ivec2(uMapDims) - 1), 0);
  return vec4(round(c.rg * 255.), c.b, round(c.a * 255.));
}

// Derivatives are taken before the material selection branches. Adjacent
// fragments can select unrelated layers and must still use the same mip.
vec4 groundLayer(float layer, vec3 dx, vec3 dy, vec3 axes, float drift) {
  vec2 info = uLayerInfo[int(layer)];
  vec2 scale = vec2(info.x, -info.x);
  vec2 uv = vWorldPos.xz * scale;
  vec2 du = dx.xz * scale, dv = dy.xz * scale;
  vec4 grain = textureGrad(uTileArray, vec3(uv, layer), du, dv);
  if (info.y < 0.5) {
    // Let two patches of the same natural material trade places gradually.
    // A non-axis-aligned second projection breaks up regular repetitions.
    mat2 turn = mat2(0.75, 0.46, -0.46, 0.75);
    vec4 second = textureGrad(uTileArray, vec3(turn * uv + 0.37, layer), turn * du, turn * dv);
    grain = mix(grain, second, smoothstep(-0.22, 0.22, drift + 0.22 * (second.a - grain.a)));
  }
  grain *= axes.y;
  if (axes.x > 0.001) {
    grain += axes.x * textureGrad(uTileArray, vec3(vWorldPos.zy * scale, layer), dx.zy * scale, dy.zy * scale);
  }
  if (axes.z > 0.001) {
    grain += axes.z * textureGrad(uTileArray, vec3(vWorldPos.xy * scale, layer), dx.xy * scale, dy.xy * scale);
  }
  return grain;
}

vec4 groundMaterial(vec3 normal, vec2 grid, vec3 dx, vec3 dy) {
  vec3 axes = pow(abs(normal), vec3(4.0));
  axes /= max(dot(axes, vec3(1.0)), 0.001);
  float drift = groundNoise(vWorldPos.xz * 0.021) + 0.35 * groundNoise(vWorldPos.zx * 0.067);
  ivec2 base = ivec2(floor(grid));
  vec4 corners[4];
  corners[0] = groundCorner(base);
  corners[1] = groundCorner(base + ivec2(1, 0));
  corners[2] = groundCorner(base + ivec2(0, 1));
  corners[3] = groundCorner(base + ivec2(1, 1));
  float first = corners[0].r;
  if (corners[0].g == first && all(equal(corners[1].rg, vec2(first))) &&
      all(equal(corners[2].rg, vec2(first))) && all(equal(corners[3].rg, vec2(first)))) {
    return groundLayer(first, dx, dy, axes, drift);
  }

  vec2 f = fract(grid);
  // Perturb the interpolation only inside natural cells, preserving the
  // shared boundary values and the crisp edges of built surfaces.
  vec4 flags = vec4(corners[0].a, corners[1].a, corners[2].a, corners[3].a);
  vec4 soft = step(vec4(2.), flags);
  float natural = mix(mix(soft.x, soft.y, f.x), mix(soft.z, soft.w, f.x), f.y);
  vec2 warp = vec2(groundNoise(vWorldPos.xz * 0.14), groundNoise(vWorldPos.zx * 0.14 + 4.2));
  f = smoothstep(vec2(0.), vec2(1.), f + natural * f * (1. - f) * warp);
  // Use the same diagonal as the mesh for diagonal paint. A small
  // bilinear contribution softens the crease on organic surfaces.
  float farWeight = mod(flags.x, 2.) > 0.5 ? max(f.x + f.y - 1., 0.) : min(f.x, f.y);
  farWeight = mix(farWeight, f.x * f.y, natural * 0.32);
  vec4 kernel = vec4(1. - f.x - f.y + farWeight, f.x - farWeight, f.y - farWeight, farWeight);
  vec4 ids = vec4(-1.), weights = vec4(0.);
  for (int i = 0; i < 4; ++i) {
    for (int j = 0; j < 2; ++j) {
      float id = corners[i][j];
      float w = kernel[i] * (j == 0 ? 1. - corners[i].b : corners[i].b);
      if (w <= 0.001) continue;
      for (int k = 0; k < 4; ++k) {
        if (ids[k] < 0. || ids[k] == id) {
          ids[k] = id;
          weights[k] += w;
          break;
        }
      }
    }
  }
  // Bright grains catch the light and persist at the edges of a patch.
  vec4 outColor = vec4(0.);
  float sum = 0.;
  for (int k = 0; k < 4; ++k) {
    if (ids[k] < 0.) continue;
    vec4 layer = groundLayer(ids[k], dx, dy, axes, drift);
    float w = weights[k] * max(0.1, 1. + natural * (layer.a - 0.5) * 1.8);
    outColor += layer * w;
    sum += w;
  }
  return outColor / max(sum, 0.001);
}

// Compute the tangential height gradient in world space. Small grains fade
// out as their footprint shrinks, avoiding sparkle when zooming the camera.
vec3 grainNormal(vec3 normal, vec3 dx, vec3 dy, float grain) {
  vec3 u = cross(dy, normal);
  vec3 v = cross(normal, dx);
  float det = dot(dx, u);
  vec3 grad = sign(det) * (u * dFdx(grain) + v * dFdy(grain)) / max(abs(det), 0.00001);
  float footprint = max(length(dx), length(dy));
  return normalize(normal - grad * (0.14 * (1. - smoothstep(0.45, 1.25, footprint))));
}
