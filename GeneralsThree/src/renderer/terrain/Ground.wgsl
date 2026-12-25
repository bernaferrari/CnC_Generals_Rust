fn ground(p: vec3f, n: vec3f, origin: vec2f, scale: f32, tiles: texture_2d_array<f32>,
  filtering: sampler, corners: texture_2d<f32>, classes: texture_2d<f32>, detail: f32) -> vec4f {
  // Compute gradients before branching on layer ID, including over UV seams.
  let dx = dpdx(p);
  let dy = dpdy(p);
  let axes = pow(abs(n), vec3f(4.0));
  let grid = (p.xz - origin) / scale;
  let cell = vec2i(floor(grid));
  let limit = vec2i(textureDimensions(corners)) - 1;
  var paint: array<vec4f, 4>;
  var flags = vec4f(0.0);
  for (var i = 0; i < 4; i++) {
    let at = clamp(cell + vec2i(i % 2, i / 2), vec2i(0), limit);
    let c = textureLoad(corners, at, 0);
    paint[i] = vec4f(round(c.rg * 255.0), c.ba);
    flags[i] = round(c.a * 255.0);
  }
  let f0 = fract(grid);
  let soft = step(vec4f(2.0), flags);
  let natural = mix(mix(soft.x, soft.y, f0.x), mix(soft.z, soft.w, f0.x), f0.y);
  let drift = groundNoise(p.xz * 0.021) + 0.35 * groundNoise(p.zx * 0.067);
  let warp = vec2f(groundNoise(p.xz * 0.14), groundNoise(p.zx * 0.14 + 4.2));
  let f = smoothstep(vec2f(0), vec2f(1), f0 + natural * f0 * (1.0 - f0) * warp);
  let diagonal = select(min(f.x, f.y), max(f.x + f.y - 1.0, 0.0), (i32(flags.x) & 1) == 1);
  let far = mix(diagonal, f.x * f.y, natural * 0.32);
  let kernel = vec4f(1.0 - f.x - f.y + far, f.x - far, f.y - far, far);

  // Merge repeated corners. A junction may have eight distinct layers.
  var ids: array<i32, 8>;
  var weights: array<f32, 8>;
  var count = 0;
  for (var i = 0; i < 4; i++) {
    for (var j = 0; j < 2; j++) {
      let id = i32(paint[i][j]);
      let weight = kernel[i] * select(1.0 - paint[i].b, paint[i].b, j == 1);
      if (weight < 0.001) { continue; }
      var k = 0;
      while (k < count && ids[k] != id) { k++; }
      if (k == count) { ids[k] = id; count++; }
      weights[k] += weight;
    }
  }
  var sum = vec4f(0.0);
  var mass = 0.0;
  for (var i = 0; i < count; i++) {
    let id = ids[i];
    let info = textureLoad(classes, vec2i(id, 0), 0).rg;
    let s = vec2f(info.x, -info.x);
    let uv = p.xz * s;
    var layer = textureSampleGrad(tiles, filtering, uv, id, dx.xz * s, dy.xz * s);
    if (info.y < 0.5 && detail > 0.5) {
      let spin = mat2x2f(0.75, 0.46, -0.46, 0.75);
      let second = textureSampleGrad(tiles, filtering, spin * uv + 0.37, id, spin * (dx.xz * s), spin * (dy.xz * s));
      layer = mix(layer, second, smoothstep(-0.22, 0.22, drift + 0.22 * (second.a - layer.a)));
    }
    // Project onto cliff faces to avoid stretching the horizontal paint.
    var axisMass = axes.y;
    layer *= axes.y;
    if (axes.x > 0.001) {
      layer += axes.x * textureSampleGrad(tiles, filtering, p.zy * s, id, dx.zy * s, dy.zy * s);
      axisMass += axes.x;
    }
    if (axes.z > 0.001) {
      layer += axes.z * textureSampleGrad(tiles, filtering, p.xy * s, id, dx.xy * s, dy.xy * s);
      axisMass += axes.z;
    }
    layer /= max(0.001, axisMass);
    let amount = weights[i] * max(0.1, 1.0 + natural * (layer.a - 0.5) * 1.8);
    sum += layer * amount;
    mass += amount;
  }
  return sum / max(0.001, mass);
}

fn groundHash(p: vec2f) -> f32 {
  var h = fract(p.xyx * vec3f(0.1031, 0.1030, 0.0973));
  h += vec3f(dot(h, h.yzx + 33.33));
  return fract((h.x + h.y) * h.z);
}

fn groundNoise(p: vec2f) -> f32 {
  let i = floor(p);
  let f = smoothstep(vec2f(0), vec2f(1), fract(p));
  return mix(mix(groundHash(i), groundHash(i + vec2f(1, 0)), f.x),
             mix(groundHash(i + vec2f(0, 1)), groundHash(i + 1.0), f.x), f.y) - 0.5;
}
