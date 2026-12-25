fn combatGas(uv: vec2f, uSceneDepth: texture_depth_multisampled_2d, uCandidates: texture_2d<f32>,
  uBodies: texture_2d<f32>, uBillows: texture_3d<f32>, coarse: texture_3d<f32>, smp: sampler,
  counts: texture_2d<f32>, lights: texture_2d<f32>, uInvProjection: mat4x4f,
  uCameraWorld: mat4x4f, uSun: vec3f, uTime: f32, uNight: f32, uFireCount: i32,
  steps: i32, grid: vec2f, uSize: vec2f) -> vec4f {
  let ndc = vec2f(uv.x, 1.0 - uv.y);
  let tile = vec2i(ndc * grid);
  let bin = vec2i(tile.y * i32(grid.x) + tile.x, i32(textureLoad(counts, tile, 0).r * 255.0 + 0.5));
  var hitIds: array<i32, 40>;
  var spans: array<vec2f, 40>;
  var count = 0;
  let depth = textureLoad(uSceneDepth, vec2i(uv * vec2f(textureDimensions(uSceneDepth))), 0);
  let view = uInvProjection * vec4f(ndc * 2.0 - 1.0, depth, 1.0);
  let eye = uCameraWorld[3].xyz;
  let end = (uCameraWorld * vec4f(view.xyz / view.w, 0.0)).xyz;
  let reach = length(end);
  let ray = end / reach;
  let surface = eye + end;
  var normal = normalize(cross(dpdx(surface), dpdy(surface)) + vec3f(0.0, 0.00001, 0.0));
  if (bin.y == 0) { return vec4f(0.0); }
  if (dot(normal, ray) > 0.0) { normal = -normal; }

  var start = reach; var finish = 0.0; var finest = 1e5; var occupied = 0.0;
  var shadow = 0.0;
  var bounce = vec3f(0.0);
  for (var k = 0; k < bin.y; k++) {
    let entry = vec2i(textureLoad(uCandidates, vec2i(k, bin.x), 0).rg * 255.0 + 0.5);
    let b = readBody(uBodies, entry.x);
    if ((entry.y & 1) != 0 && count < 40) {
      var span = intersection(b, eye, ray);
      span = vec2f(max(span.x, 0.0), min(span.y, reach));
      if (span.y > span.x) {
        hitIds[count] = entry.x;
        spans[count] = span;
        count++;
        start = min(start, span.x);
        finish = max(finish, span.y);
        occupied += span.y - span.x;
        finest = min(finest, min(b.size.x, min(b.size.y, b.size.z)));
      }
    }
    if (depth >= 1.0) { continue; }
    var sunSpan = vec2f(0.0);
    if ((entry.y & 2) != 0) { sunSpan = intersection(b, surface, uSun); }
    sunSpan.x = max(sunSpan.x, 0.0);
    let chord = sunSpan.y - sunSpan.x;
    if (chord > 0.0) {
      // Integrate the smooth envelope along the sun ray. Two samples
      // preserve an open centre in the shadows of rolling rings.
      let a = relativePoint(b, surface + uSun * (sunSpan.x + chord * 0.32));
      let c = relativePoint(b, surface + uSun * (sunSpan.x + chord * 0.68));
      let fill = max(0.0, 1.0 - dot(a, a)) + max(0.0, 1.0 - dot(c, c));
      let radius = min(b.size.x, min(b.size.y, b.size.z));
      var q = grainPoint(uTime, b, surface + uSun * (sunSpan.x + chord * 0.5), radius);
      let cloud = textureSampleLevel(coarse, smp, q, 0.0).r;
      let erosion = select(b.tint.a, 0.42, b.tint.a > 1.0);
      shadow += b.size.w * max(0.0, fill - erosion * (1.0 - cloud)) * chord * 0.29;
    }
    if ((entry.y & 4) != 0) {
      let delta = b.center.xyz - surface;
      let size = max(b.size.x, max(b.size.y, b.size.z));
      let fall = max(0.0, 1.0 - dot(delta, delta) / (6.76 * size * size));
      let facing = max(0.0, dot(normal, delta / max(length(delta), 0.001)));
      bounce += b.fire.rgb * (fall * fall * (0.06 + 0.23 * facing) * min(1.0, b.size.w * size));
    }
  }

  var scattering = vec3f(0.0);
  var clear = 1.0;
  // A stable, aperiodic offset avoids visible diagonal bands in large plumes.
  var seed = fract((ndc * uSize).xyx * vec3f(0.1031, 0.1030, 0.0973));
  seed += vec3f(dot(seed, seed.yzx + 33.33));
  let jitter = fract((seed.x + seed.y) * seed.z);
  let phase = 0.75 + 0.75 * pow(max(0.0, 0.5 + 0.5 * dot(ray, uSun)), 4.0);
  // A distant cloud behind a thin nearby trail mustn't turn the air gap
  // into one huge step that skips both. Skip empty spans explicitly below.
  let daylight = mix(vec3f(1.12, 1.02, .86), vec3f(.33, .39, .54), uNight);
  let sky = mix(vec3f(.42, .50, .60), vec3f(.17, .20, .29), uNight);
  let ground = mix(vec3f(.30, .26, .20), vec3f(.09, .09, .12), uNight);
  let stepSize = max(0.125 * finest, min(occupied, finish - start) / f32(steps));
  var t = start;
  for (var stepIndex = 0; stepIndex < steps; stepIndex++) {
    if (t >= finish || clear < 0.018) { break; }
    let stepLength = min(stepSize, finish - t);
    let at = t + stepLength * (0.36 + 0.28 * jitter);
    let p = eye + ray * at;
    var extinction = 0.0;
    var source = vec3f(0.0);
    var vapour = vec4f(0.0);
    var composition = vec3f(0.0);
    var optical = 0.0;
    var directSun = vec3f(0.0);
    var albedo = vec3f(0.0);
    var nextStart = finish;
    for (var i = 0; i < count; i++) {
      if (at < spans[i].x) {
        nextStart = min(nextStart, spans[i].x);
        continue;
      }
      if (at > spans[i].y) { continue; }
      nextStart = t;
      let b = readBody(uBodies, hitIds[i]);
      var q = relativePoint(b, p);
      let fill = 1.0 - dot(q, q);
      if (fill <= 0.0) { continue; }
      let radius = min(b.size.x, min(b.size.y, b.size.z));
      let roughness = b.tint.a;
      if (roughness > 1.0) {
        // Rust's gas_volume.wgsl uses mass-weighted extinction and tint.
        // Neighbouring sources share air instead of each lighting a sphere.
        let mass = fill * b.size.w;
        vapour += mass * vec4f(1.0, b.size.w, fill * fill, q.y);
        composition += mass * b.tint.rgb;
        let sampleSun = q + uSun * (max(2.0, radius * 0.42) * 1.4) / b.size.xyz;
        optical += .61 * max(0.0, 1.0 - dot(sampleSun, sampleSun)) * radius * b.size.w;
        continue;
      }
      let coord = grainPoint(uTime, b, p, radius);
      let lod = clamp(log2(stepLength * 2.5 / radius), 0.0, 2.0);
      var lobe = billow(uBillows, coarse, smp, coord, lod);
      let erosion = roughness * (1.02 - lobe);
      let matter = smoothstep(0.0, 0.18, fill - erosion)
                   * mix(fill, 0.32 + 1.28 * lobe, roughness);
      if (matter < 0.002) { continue; }

      // Short light march through the same turbulent density field.
      let alongSun = textureSampleLevel(uBillows, smp, coord + uSun * 0.087, 0.0).r;
      let gradient = clamp(0.52 + (lobe - alongSun) * 1.8, 0.0, 1.0);
      let sunPoint = relativePoint(b, p + uSun * (radius * 0.57));
      let shadowDepth = max(0.0, 1.0 - dot(sunPoint, sunPoint))
                        * radius * b.size.w * mix(0.65, 1.3, alongSun);
      optical += shadowDepth;
      let air = mix(ground, sky, clamp(q.y * 0.5 + 0.53, 0.0, 1.0));
      var sun = b.tint.rgb * daylight * phase * (0.28 + 1.17 * gradient);
      var lit = b.tint.rgb * air * (0.45 + lobe);

      let heat = max(b.fire.r, max(b.fire.g, b.fire.b));
      if (heat > 0.001) {
        // A charred surface breaks up to reveal hot folds and a luminous
        // core. Keep the HDR energy for bloom and preserve toxin hues.
        let fuel = 0.59 * fill + 0.15 - q.y * 0.18 + (0.53 - lobe) * 1.65;
        let burn = smoothstep(0.28, 0.91, fuel);
        let hot = smoothstep(0.74, 1.25, fuel);
        let warm = smoothstep(0.15, 0.58, (b.fire.r - b.fire.b) / heat);
        var flame = mix(b.fire.rgb, heat * vec3f(1.0, 0.74, 0.32), hot * warm * 0.84);
        flame *= mix(vec3f(1.0), vec3f(1.0, 0.39, 0.21), warm * (1.0 - burn));
        sun *= 0.4 + 0.6 * burn;
        lit = lit * (0.4 + 0.6 * burn) + flame * (0.013 + burn * (0.33 + 1.15 * hot));
      }
      let sigma = matter * b.size.w;
      extinction += sigma;
      source += sigma * lit;
      directSun += sigma * sun;
      albedo += sigma * b.tint.rgb;
    }
    if (vapour.x > 0.00001) {
      // One gently lifting world-space fold across the entire bank. Its
      // large grain and gradual transition differ from rolling blast smoke.
      let sigma = vapour.y / vapour.x;
      let core = pow(vapour.z / max(0.000001, sigma), 1.0 / 3.0);
      let pos = p - vec3f(0.0, uTime * 4.0, 0.0);
      let broad = textureSampleLevel(uBillows, smp, pos / 104.0, 0.0).rgb;
      let fine = textureSampleLevel(coarse, smp, pos / 33.0 + broad.g * 0.10, 0.0).rgb;
      var lobe = smoothstep(0.20, 0.80, dot(broad.rg, vec2f(0.58, 0.24)) + fine.r * 0.18);
      let bite = (1.0 - lobe) * 0.94 * 0.38 + fine.g * 0.16;
      let matter = smoothstep(0.0, 0.85, core - bite) * smoothstep(0.0, 0.38, core);
      lobe = mix(lobe, 0.8, 0.7);
      let toward = textureSampleLevel(coarse, smp, (pos + uSun * 7.5) / 104.0, 0.0).rg;
      let shade = smoothstep(0.2, 0.8, dot(toward, vec2f(0.64, 0.36)));
      let facing = smoothstep(-0.6, 0.6, lobe - shade);
      let rise = clamp(0.62 + 0.5 * vapour.w / vapour.x, 0.0, 1.0);
      let tint = composition * (sigma * matter / vapour.x);
      extinction += sigma * matter;
      source += tint * mix(ground, sky, rise) * mix(0.46, 1.06, lobe);
      directSun += tint * daylight * phase * mix(0.3, 1.3, facing);
      albedo += tint;
    }
    if (extinction > 0.00001) {
      // Shared optical depth softens the sunlight behind overlapping
      // plumes. Emission remains independent of sunlight and time of day.
      source += directSun * max(exp(-optical), .34 * exp(-.18 * optical));
      var fires = vec3f(0.0);
      for (var lightIndex = 0; lightIndex < uFireCount; lightIndex++) {
        var origin = textureLoad(lights, vec2i(0, lightIndex), 0);
        let color = textureLoad(lights, vec2i(1, lightIndex), 0);
        let to = origin.xyz - p;
        let d2 = dot(to, to);
        let fall = max(0.0, 1.0 - d2 * color.w);
        fires += color.rgb * (fall * fall * origin.w / (origin.w + d2));
      }
      source += fires * (albedo + .045 * extinction) * max(.22, exp(-.58 * optical));
      let absorbed = 1.0 - exp(-extinction * stepLength);
      scattering += clear * absorbed * (source / extinction);
      clear *= 1.0 - absorbed;
    }
    t = max(t + stepLength, nextStart);
  }

  // The uncovered fraction still sees the terrain, darkened by the gas
  // above it and illuminated by burning gas. This is linear premultiplied HDR.
  let shade = mix(.48, .22, uNight) * (1.0 - exp(-shadow));
  scattering += clear * bounce / (1.0 + 0.58 * max(bounce.r, max(bounce.g, bounce.b)));
  return vec4f(scattering, 1.0 - clear * (1.0 - shade));
}
struct Body {
  center: vec4f,   // xyz position, w ring radius
  size: vec4f,     // xyz radii, w extinction coefficient
  tint: vec4f,     // rgb linear albedo, w turbulence (2 for heavy vapour)
  fire: vec4f,     // rgb linear radiance, w stable phase
  path: vec4f,     // xyz trail half-vector, w ring roll
}

fn readBody(uBodies: texture_2d<f32>, id: i32) -> Body {
  return Body(textureLoad(uBodies, vec2i(0, id), 0), textureLoad(uBodies, vec2i(1, id), 0),
              textureLoad(uBodies, vec2i(2, id), 0), textureLoad(uBodies, vec2i(3, id), 0),
              textureLoad(uBodies, vec2i(4, id), 0));
}

// For a capsule, subtract the nearest point on its spine. For a torus,
// subtract the nearest point on its major circle.
fn relativePoint(b: Body, p: vec3f) -> vec3f {
  var q = p - b.center.xyz;
  let axis2 = dot(b.path.xyz, b.path.xyz);
  if (axis2 > 0.0) {
    q -= b.path.xyz * clamp(dot(q, b.path.xyz) / axis2, -1.0, 1.0);
    return q / b.size.x;
  }
  if (b.center.w > 0.0) {
    return vec3f((length(q.xz) - b.center.w) / b.size.x, q.y / b.size.y, 0.0);
  }
  return q / b.size.xyz;
}

// Closest approach avoids cancellation for a tiny cloud far from the eye.
// Rings and trails need a conservative bound; their exact shape is evaluated
// at each step, so neither fills in its empty interior.
fn intersection(b: Body, eye: vec3f, ray: vec3f) -> vec2f {
  var origin = eye - b.center.xyz;
  var direction = ray;
  let arm = length(b.path.xyz);
  if (arm > 0.0) {
    let axis = b.path.xyz / arm;
    let along = vec2f(dot(origin, axis), dot(ray, axis));
    origin = (origin - axis * along.x) / b.size.x + axis * along.x / (arm + b.size.x);
    direction = (ray - axis * along.y) / b.size.x + axis * along.y / (arm + b.size.x);
    origin *= 0.707107;
    direction *= 0.707107;
  } else if (b.center.w > 0.0) {
    // A short cylinder is a close bound for a broad rolling ring. A
    // spherical bound spends most of the steps marching through its hole.
    let dy = select(0.000001, ray.y, abs(ray.y) > 0.000001);
    let ends = (vec2f(-b.size.y, b.size.y) - origin.y) / dy;
    let inv = 1.0 / max(1e-12, dot(ray.xz, ray.xz));
    let at = -dot(origin.xz, ray.xz) * inv;
    let nearest = origin.xz + ray.xz * at;
    let outer = b.center.w + b.size.x;
    let halfSpan = sqrt(max(0.0, outer * outer - dot(nearest, nearest)) * inv);
    let range = vec2f(max(min(ends.x, ends.y), at - halfSpan), min(max(ends.x, ends.y), at + halfSpan));
    let hole = b.center.w - b.size.x;
    if (hole > 0.0 && length(origin.xz + ray.xz * range.x) < hole &&
        length(origin.xz + ray.xz * range.y) < hole) { return vec2f(0.0); }
    return range;
  } else {
    origin /= b.size.xyz;
    direction /= b.size.xyz;
  }
  let inv = 1.0 / max(1e-12, dot(direction, direction));
  let center = -dot(origin, direction) * inv;
  let nearest = origin + center * direction;
  let halfLength = sqrt(max(0.0, 1.0 - dot(nearest, nearest)) * inv);
  return vec2f(center - halfLength, center + halfLength);
}

// Advection lives in local space so a rising plume carries its billows.
// A mushroom ring turns its inner wall up and its outer rim down.
fn grainPoint(uTime: f32, b: Body, p: vec3f, radius: f32) -> vec3f {
  var q = p - b.center.xyz;
  if (b.center.w > 0.0) {
    let radial = length(q.xz);
    let delta = vec2f(radial - b.center.w, q.y);
    let c = cos(b.path.w); let s = sin(b.path.w);
    let rolled = mat2x2f(c, s, -s, c) * delta;
    let horizontal = q.xz + q.xz / max(0.001, radial) * (rolled.x - delta.x);
    q = vec3f(horizontal.x, rolled.y, horizontal.y);
  }
  let phase = fract(b.fire.w * vec3f(0.11369, 0.13787, 0.19793));
  return q / (max(0.5, radius) * 1.94) + phase - uTime * vec3f(0.009, 0.075, -0.013);
}

fn billow(uBillows: texture_3d<f32>, coarse: texture_3d<f32>, smp: sampler, p: vec3f, lod: f32) -> f32 {
  var cloud: vec3f;
  if (lod > 0.5) {
    cloud = textureSampleLevel(coarse, smp, p, 0.0).rgb;
  } else {
    cloud = textureSampleLevel(uBillows, smp, p, 0.0).rgb;
  }
  let fold = textureSampleLevel(uBillows, smp, p * 2.18 + 0.17 * cloud.grr, 0.0).rgb;
  let field = dot(cloud.rg, vec2f(0.48, 0.27)) + dot(fold.rg, vec2f(0.15, 0.10));
  return clamp(0.5 + (field - 0.5) * 1.4, 0.0, 1.0);
}
