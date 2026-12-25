// A single instanced draw covers the nonempty tiles. No volume proxy geometry
// is left in the main pass or its depth buffer.
export const gasVertex = /* glsl */ `
  in vec2 tile;
  flat out ivec2 bin;
  void main() {
    bin = ivec2(tile);
    ivec2 cell = ivec2(bin.x % TILE_COLUMNS, bin.x / TILE_COLUMNS);
    vec2 uv = (vec2(cell) + position.xy) / vec2(TILE_COLUMNS, TILE_ROWS);
    gl_Position = vec4(uv * 2.0 - 1.0, 0.0, 1.0);
  }
`;

// We reconstruct the exact scene depth used by each reduced-resolution ray.
// Use a hardware-filtered sample in clear areas. At an occluder the four taps
// must come from the same surface as the full-resolution pixel.
export const gasCompositeGLSL = /* glsl */ `
  vec4 sampleCombatGas(sampler2D gasTex, sampler2D depthTex, vec2 uv) {
    vec4 filtered = texture2D(gasTex, uv);
    if (max(max(filtered.r, filtered.g), max(filtered.b, filtered.a)) < 0.0001) return vec4(0.0);
    ivec2 lowSize = textureSize(gasTex, 0);
    ivec2 highSize = textureSize(depthTex, 0);
    ivec2 highPixel = clamp(ivec2(uv * vec2(highSize)), ivec2(0), highSize - 1);
    float surface = 1.0 - texelFetch(depthTex, highPixel, 0).r;
    vec2 coord = uv * vec2(lowSize) - 0.5;
    vec2 f = fract(coord);
    vec4 sum = vec4(0.0);
    float total = 0.0;
    for (int y = 0; y < 2; y++) {
      for (int x = 0; x < 2; x++) {
        ivec2 p = clamp(ivec2(floor(coord)) + ivec2(x, y), ivec2(0), lowSize - 1);
        ivec2 q = ivec2((vec2(p) + 0.5) / vec2(lowSize) * vec2(highSize));
        float neighbor = 1.0 - texelFetch(depthTex, q, 0).r;
        float difference = abs(surface - neighbor) / max(max(surface, neighbor), 1e-6);
        float weight = (x == 0 ? 1.0 - f.x : f.x) * (y == 0 ? 1.0 - f.y : f.y);
        weight *= 1.0 - smoothstep(0.012, 0.055, difference);
        sum += texelFetch(gasTex, p, 0) * weight;
        total += weight;
      }
    }
    return sum / max(total, 0.001);
  }
`;

export const gasFragment = /* glsl */ `
  precision highp sampler3D;
  uniform sampler2D uSceneDepth;
  uniform sampler2D uCandidates;
  uniform sampler2D uBodies;
  uniform sampler3D uBillows;
  uniform mat4 uInvProjection;
  uniform mat4 uCameraWorld;
  uniform vec2 uSize;
  uniform float uTime;
  uniform vec3 uSun;
  uniform float uNight;
  uniform int uSteps;
  uniform int uFireCount;
  uniform vec4 uFirePositions[MAX_FIRES]; // xyz, squared source radius
  uniform vec4 uFireColors[MAX_FIRES];    // rgb, inverse squared reach
  flat in ivec2 bin;
  out vec4 result;

  struct Body {
    vec4 center;   // xyz position, w ring radius
    vec4 size;     // xyz radii, w extinction coefficient
    vec4 tint;     // rgb linear albedo, w turbulence (2 for heavy vapour)
    vec4 fire;     // rgb linear radiance, w stable phase
    vec4 path;     // xyz trail half-vector, w ring roll
  };

  Body readBody(int id) {
    return Body(texelFetch(uBodies, ivec2(0, id), 0), texelFetch(uBodies, ivec2(1, id), 0),
                texelFetch(uBodies, ivec2(2, id), 0), texelFetch(uBodies, ivec2(3, id), 0),
                texelFetch(uBodies, ivec2(4, id), 0));
  }

  // For a capsule, subtract the nearest point on its spine. For a torus,
  // subtract the nearest point on its major circle.
  vec3 relativePoint(Body b, vec3 p) {
    vec3 q = p - b.center.xyz;
    float axis2 = dot(b.path.xyz, b.path.xyz);
    if (axis2 > 0.0) {
      q -= b.path.xyz * clamp(dot(q, b.path.xyz) / axis2, -1.0, 1.0);
      return q / b.size.x;
    }
    if (b.center.w > 0.0) {
      return vec3((length(q.xz) - b.center.w) / b.size.x, q.y / b.size.y, 0.0);
    }
    return q / b.size.xyz;
  }

  // Closest approach avoids cancellation for a tiny cloud far from the eye.
  // Rings and trails need a conservative bound; their exact shape is evaluated
  // at each step, so neither fills in its empty interior.
  vec2 intersection(Body b, vec3 eye, vec3 ray) {
    vec3 origin = eye - b.center.xyz;
    vec3 direction = ray;
    float arm = length(b.path.xyz);
    if (arm > 0.0) {
      vec3 axis = b.path.xyz / arm;
      vec2 along = vec2(dot(origin, axis), dot(ray, axis));
      origin = (origin - axis * along.x) / b.size.x + axis * along.x / (arm + b.size.x);
      direction = (ray - axis * along.y) / b.size.x + axis * along.y / (arm + b.size.x);
      origin *= 0.707107;
      direction *= 0.707107;
    } else if (b.center.w > 0.0) {
      // A short cylinder is a close bound for a broad rolling ring. A
      // spherical bound spends most of the steps marching through its hole.
      float dy = abs(ray.y) > 0.000001 ? ray.y : 0.000001;
      vec2 ends = (vec2(-b.size.y, b.size.y) - origin.y) / dy;
      float inv = 1.0 / max(1e-12, dot(ray.xz, ray.xz));
      float at = -dot(origin.xz, ray.xz) * inv;
      vec2 nearest = origin.xz + ray.xz * at;
      float outer = b.center.w + b.size.x;
      float halfSpan = sqrt(max(0.0, outer * outer - dot(nearest, nearest)) * inv);
      vec2 range = vec2(max(min(ends.x, ends.y), at - halfSpan), min(max(ends.x, ends.y), at + halfSpan));
      float hole = b.center.w - b.size.x;
      if (hole > 0.0 && length(origin.xz + ray.xz * range.x) < hole &&
          length(origin.xz + ray.xz * range.y) < hole) return vec2(0.0);
      return range;
    } else {
      origin /= b.size.xyz;
      direction /= b.size.xyz;
    }
    float inv = 1.0 / max(1e-12, dot(direction, direction));
    float center = -dot(origin, direction) * inv;
    vec3 nearest = origin + center * direction;
    float halfLength = sqrt(max(0.0, 1.0 - dot(nearest, nearest)) * inv);
    return vec2(center - halfLength, center + halfLength);
  }

  // Advection lives in local space so a rising plume carries its billows.
  // A mushroom ring turns its inner wall up and its outer rim down.
  vec3 grainPoint(Body b, vec3 p, float radius) {
    vec3 q = p - b.center.xyz;
    if (b.center.w > 0.0) {
      float radial = length(q.xz);
      vec2 delta = vec2(radial - b.center.w, q.y);
      float c = cos(b.path.w), s = sin(b.path.w);
      vec2 rolled = mat2(c, s, -s, c) * delta;
      q.xz += q.xz / max(0.001, radial) * (rolled.x - delta.x);
      q.y = rolled.y;
    }
    vec3 phase = fract(b.fire.w * vec3(0.11369, 0.13787, 0.19793));
    return q / (max(0.5, radius) * 1.94) + phase - uTime * vec3(0.009, 0.075, -0.013);
  }

  float billow(vec3 p, float lod) {
    vec3 cloud = textureLod(uBillows, p, lod).rgb;
    vec3 fold = textureLod(uBillows, p * 2.18 + 0.17 * cloud.grr, lod).rgb;
    float field = dot(cloud.rg, vec2(0.48, 0.27)) + dot(fold.rg, vec2(0.15, 0.10));
    return clamp(0.5 + (field - 0.5) * 1.4, 0.0, 1.0);
  }

  // Keep a fixed, bounded working set even in a dense battle.
  const int MAX_HITS = 40;
  const int MAX_STEPS = 34;
  int hitIds[MAX_HITS];
  vec2 spans[MAX_HITS];
  int count = 0;

  void main() {
    vec2 uv = gl_FragCoord.xy / uSize;
    float depth = texelFetch(uSceneDepth, ivec2(uv * vec2(textureSize(uSceneDepth, 0))), 0).r;
    vec4 view = uInvProjection * vec4(uv * 2.0 - 1.0, depth * 2.0 - 1.0, 1.0);
    vec3 eye = uCameraWorld[3].xyz;
    vec3 end = mat3(uCameraWorld) * (view.xyz / view.w);
    float reach = length(end);
    vec3 ray = end / reach;
    vec3 surface = eye + end;
    vec3 normal = normalize(cross(dFdx(surface), dFdy(surface)) + vec3(0.0, 0.00001, 0.0));
    if (dot(normal, ray) > 0.0) normal = -normal;

    float start = reach, finish = 0.0, finest = 1e5, occupied = 0.0;
    float shadow = 0.0;
    vec3 bounce = vec3(0.0);
    for (int k = 0; k < bin.y; ++k) {
      ivec2 entry = ivec2(texelFetch(uCandidates, ivec2(k, bin.x), 0).rg * 255.0 + 0.5);
      Body b = readBody(entry.x);
      if ((entry.y & 1) != 0 && count < MAX_HITS) {
        vec2 span = intersection(b, eye, ray);
        span = vec2(max(span.x, 0.0), min(span.y, reach));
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
      if (depth >= 1.0) continue;
      vec2 sunSpan = (entry.y & 2) != 0 ? intersection(b, surface, uSun) : vec2(0.0);
      sunSpan.x = max(sunSpan.x, 0.0);
      float chord = sunSpan.y - sunSpan.x;
      if (chord > 0.0) {
        // Integrate the smooth envelope along the sun ray. Two samples
        // preserve an open centre in the shadows of rolling rings.
        vec3 a = relativePoint(b, surface + uSun * (sunSpan.x + chord * 0.32));
        vec3 c = relativePoint(b, surface + uSun * (sunSpan.x + chord * 0.68));
        float fill = max(0.0, 1.0 - dot(a, a)) + max(0.0, 1.0 - dot(c, c));
        float radius = min(b.size.x, min(b.size.y, b.size.z));
        vec3 q = grainPoint(b, surface + uSun * (sunSpan.x + chord * 0.5), radius);
        float cloud = textureLod(uBillows, q, 1.0).r;
        float erosion = b.tint.a > 1.0 ? 0.42 : b.tint.a;
        shadow += b.size.w * max(0.0, fill - erosion * (1.0 - cloud)) * chord * 0.29;
      }
      if ((entry.y & 4) != 0) {
        vec3 delta = b.center.xyz - surface;
        float size = max(b.size.x, max(b.size.y, b.size.z));
        float fall = max(0.0, 1.0 - dot(delta, delta) / (6.76 * size * size));
        float facing = max(0.0, dot(normal, delta / max(length(delta), 0.001)));
        bounce += b.fire.rgb * (fall * fall * (0.06 + 0.23 * facing) * min(1.0, b.size.w * size));
      }
    }

    vec3 scattering = vec3(0.0);
    float clear = 1.0;
    // A stable, aperiodic offset avoids visible diagonal bands in large plumes.
    vec3 seed = fract(gl_FragCoord.xyx * vec3(0.1031, 0.1030, 0.0973));
    seed += dot(seed, seed.yzx + 33.33);
    float jitter = fract((seed.x + seed.y) * seed.z);
    float phase = 0.75 + 0.75 * pow(max(0.0, 0.5 + 0.5 * dot(ray, uSun)), 4.0);
    // A distant cloud behind a thin nearby trail mustn't turn the air gap
    // into one huge step that skips both. Skip empty spans explicitly below.
    vec3 daylight = mix(vec3(1.12, 1.02, .86), vec3(.33, .39, .54), uNight);
    vec3 sky = mix(vec3(.42, .50, .60), vec3(.17, .20, .29), uNight);
    vec3 ground = mix(vec3(.30, .26, .20), vec3(.09, .09, .12), uNight);
    float stepSize = max(0.125 * finest, min(occupied, finish - start) / float(uSteps));
    float t = start;
    for (int stepIndex = 0; stepIndex < MAX_STEPS; ++stepIndex) {
      if (stepIndex >= uSteps || t >= finish || clear < 0.018) break;
      float stepLength = min(stepSize, finish - t);
      float at = t + stepLength * (0.36 + 0.28 * jitter);
      vec3 p = eye + ray * at;
      float extinction = 0.0;
      vec3 source = vec3(0.0);
      vec4 vapour = vec4(0.0);
      vec3 composition = vec3(0.0);
      float optical = 0.0;
      vec3 directSun = vec3(0.0);
      vec3 albedo = vec3(0.0);
      float nextStart = finish;
      for (int i = 0; i < count; ++i) {
        if (at < spans[i].x) {
          nextStart = min(nextStart, spans[i].x);
          continue;
        }
        if (at > spans[i].y) continue;
        nextStart = t;
        Body b = readBody(hitIds[i]);
        vec3 q = relativePoint(b, p);
        float fill = 1.0 - dot(q, q);
        if (fill <= 0.0) continue;
        float radius = min(b.size.x, min(b.size.y, b.size.z));
        float roughness = b.tint.a;
        if (roughness > 1.0) {
          // Rust's gas_volume.wgsl uses mass-weighted extinction and tint.
          // Neighbouring sources share air instead of each lighting a sphere.
          float mass = fill * b.size.w;
          vapour += mass * vec4(1.0, b.size.w, fill * fill, q.y);
          composition += mass * b.tint.rgb;
          vec3 sampleSun = q + uSun * (max(2.0, radius * 0.42) * 1.4) / b.size.xyz;
          optical += .61 * max(0.0, 1.0 - dot(sampleSun, sampleSun)) * radius * b.size.w;
          continue;
        }
        vec3 coord = grainPoint(b, p, radius);
        float lod = clamp(log2(stepLength * 2.5 / radius), 0.0, 2.0);
        float lobe = billow(coord, lod);
        float erosion = roughness * (1.02 - lobe);
        float matter = smoothstep(0.0, 0.18, fill - erosion)
                     * mix(fill, 0.32 + 1.28 * lobe, roughness);
        if (matter < 0.002) continue;

        // Short light march through the same turbulent density field.
        float alongSun = textureLod(uBillows, coord + uSun * 0.087, lod).r;
        float gradient = clamp(0.52 + (lobe - alongSun) * 1.8, 0.0, 1.0);
        vec3 sunPoint = relativePoint(b, p + uSun * (radius * 0.57));
        float shadowDepth = max(0.0, 1.0 - dot(sunPoint, sunPoint))
                          * radius * b.size.w * mix(0.65, 1.3, alongSun);
        optical += shadowDepth;
        vec3 air = mix(ground, sky, clamp(q.y * 0.5 + 0.53, 0.0, 1.0));
        vec3 sun = b.tint.rgb * daylight * phase * (0.28 + 1.17 * gradient);
        vec3 lit = b.tint.rgb * air * (0.45 + lobe);

        float heat = max(b.fire.r, max(b.fire.g, b.fire.b));
        if (heat > 0.001) {
          // A charred surface breaks up to reveal hot folds and a luminous
          // core. Keep the HDR energy for bloom and preserve toxin hues.
          float fuel = 0.59 * fill + 0.15 - q.y * 0.18 + (0.53 - lobe) * 1.65;
          float burn = smoothstep(0.28, 0.91, fuel);
          float hot = smoothstep(0.74, 1.25, fuel);
          float warm = smoothstep(0.15, 0.58, (b.fire.r - b.fire.b) / heat);
          vec3 flame = mix(b.fire.rgb, heat * vec3(1.0, 0.74, 0.32), hot * warm * 0.84);
          flame *= mix(vec3(1.0), vec3(1.0, 0.39, 0.21), warm * (1.0 - burn));
          sun *= 0.4 + 0.6 * burn;
          lit = lit * (0.4 + 0.6 * burn) + flame * (0.013 + burn * (0.33 + 1.15 * hot));
        }
        float sigma = matter * b.size.w;
        extinction += sigma;
        source += sigma * lit;
        directSun += sigma * sun;
        albedo += sigma * b.tint.rgb;
      }
      if (vapour.x > 0.00001) {
        // One gently lifting world-space fold across the entire bank. Its
        // large grain and gradual transition differ from rolling blast smoke.
        float sigma = vapour.y / vapour.x;
        float core = pow(vapour.z / max(0.000001, sigma), 1.0 / 3.0);
        vec3 pos = p - vec3(0.0, uTime * 4.0, 0.0);
        vec3 broad = textureLod(uBillows, pos / 104.0, 0.0).rgb;
        vec3 fine = textureLod(uBillows, pos / 33.0 + broad.g * 0.10, 1.0).rgb;
        float lobe = smoothstep(0.20, 0.80, dot(broad.rg, vec2(0.58, 0.24)) + fine.r * 0.18);
        float bite = (1.0 - lobe) * 0.94 * 0.38 + fine.g * 0.16;
        float matter = smoothstep(0.0, 0.85, core - bite) * smoothstep(0.0, 0.38, core);
        lobe = mix(lobe, 0.8, 0.7);
        vec2 toward = textureLod(uBillows, (pos + uSun * 7.5) / 104.0, 1.0).rg;
        float shade = smoothstep(0.2, 0.8, dot(toward, vec2(0.64, 0.36)));
        float facing = smoothstep(-0.6, 0.6, lobe - shade);
        float rise = clamp(0.62 + 0.5 * vapour.w / vapour.x, 0.0, 1.0);
        vec3 tint = composition * (sigma * matter / vapour.x);
        extinction += sigma * matter;
        source += tint * mix(ground, sky, rise) * mix(0.46, 1.06, lobe);
        directSun += tint * daylight * phase * mix(0.3, 1.3, facing);
        albedo += tint;
      }
      if (extinction > 0.00001) {
        // Shared optical depth softens the sunlight behind overlapping
        // plumes. Emission remains independent of sunlight and time of day.
        source += directSun * max(exp(-optical), .34 * exp(-.18 * optical));
        vec3 fires = vec3(0.0);
        for (int lightIndex = 0; lightIndex < uFireCount; lightIndex++) {
          vec4 origin = uFirePositions[lightIndex];
          vec4 color = uFireColors[lightIndex];
          vec3 to = origin.xyz - p;
          float d2 = dot(to, to);
          float fall = max(0.0, 1.0 - d2 * color.w);
          fires += color.rgb * (fall * fall * origin.w / (origin.w + d2));
        }
        source += fires * (albedo + .045 * extinction) * max(.22, exp(-.58 * optical));
        float absorbed = 1.0 - exp(-extinction * stepLength);
        scattering += clear * absorbed * (source / extinction);
        clear *= 1.0 - absorbed;
      }
      t = max(t + stepLength, nextStart);
    }

    // The uncovered fraction still sees the terrain, darkened by the gas
    // above it and illuminated by burning gas. This is linear premultiplied HDR.
    float shade = mix(.48, .22, uNight) * (1.0 - exp(-shadow));
    scattering += clear * bounce / (1.0 + 0.58 * max(bounce.r, max(bounce.g, bounce.b)));
    result = vec4(scattering, 1.0 - clear * (1.0 - shade));
  }
`;
