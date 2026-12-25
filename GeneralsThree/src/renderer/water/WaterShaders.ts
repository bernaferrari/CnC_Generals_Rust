import { projectedShroud } from '../fow/ProjectedShroud.ts';
export const waterVertex = /* glsl */ `
  #include <common>
  #include <shadowmap_pars_vertex>
  attribute vec2 current;
  varying vec3 vWorldPos;
  varying vec3 vNormal;
  varying vec2 vCurrent;

  void main() {
    vec4 worldPosition = modelMatrix * vec4(position, 1.0);
    vec3 transformedNormal = normalMatrix * normal;
    vWorldPos = worldPosition.xyz;
    vNormal = normalize(mat3(modelMatrix) * normal);
    vCurrent = current;
    gl_Position = projectionMatrix * viewMatrix * worldPosition;
    #include <shadowmap_vertex>
  }
`;

export const waterFragment = /* glsl */ `
  #include <common>
  #include <packing>
  #include <shadowmap_pars_fragment>
  uniform bool receiveShadow;
  #include <shadowmask_pars_fragment>

  uniform float uTime;
  uniform bool uHasBed;
  uniform sampler2D uHeightTex;
  uniform vec2 uHeightOrigin;
  uniform vec2 uHeightSize;
  uniform sampler2D uWaves;
  uniform mat4 uMirrorVP;
  uniform float uMirrorLevel;
  uniform sampler2D uMirror;
  uniform vec3 uWaterColor;
  uniform vec3 uSunDir;
  uniform vec3 uSunColor;
  uniform float uDaylight;
  uniform int uLightCount;
  uniform vec4 uLightPos[MAX_WATER_LIGHTS];
  uniform vec4 uLightColor[MAX_WATER_LIGHTS];
  uniform int uRotorCount;
  uniform vec4 uRotors[MAX_ROTORS];
  uniform vec3 uFogColor;
  uniform float uFogStart;
  uniform float uFogEnd;
  uniform float uCaustics;
  uniform float uFoam;
  uniform float uClarity;
  uniform float uBaseOpacity;
  uniform float uClearDepth;
  ${projectedShroud}

  varying vec3 vWorldPos;
  varying vec3 vNormal;
  varying vec2 vCurrent;

  // Match TerrainRenderer's two triangles per cell, not bilinear texture
  // filtering. Sample the actual grid vertices, including the playable border.
  vec3 waterColumn(vec3 p) {
    if (!uHasBed) return vec3(0.0, 0.0, 8.0);
    ivec2 limit = textureSize(uHeightTex, 0) - 1;
    vec2 cellsPerUnit = vec2(limit) / uHeightSize;
    vec2 grid = clamp((p.xz - uHeightOrigin) * cellsPerUnit, vec2(0.0), vec2(limit));
    ivec2 lo = ivec2(grid);
    ivec2 hi = min(lo + 1, limit);
    vec2 f = fract(grid);
    vec2 origin = texelFetch(uHeightTex, lo, 0).rg;
    float a = origin.r;
    float b = texelFetch(uHeightTex, ivec2(hi.x, lo.y), 0).r;
    float c = texelFetch(uHeightTex, ivec2(lo.x, hi.y), 0).r;
    float d = texelFetch(uHeightTex, hi, 0).r;
    float farWeight = origin.g > 0.5 ? max(f.x + f.y - 1.0, 0.0) : min(f.x, f.y);
    float h = a + (b - a) * f.x + (c - a) * f.y + (a - b - c + d) * farWeight;
    // Smooth the bank slope separately so a diagonal never draws a foam line.
    vec2 bank = vec2(mix(b - a, d - c, f.y), mix(c - a, d - b, f.x));
    return vec3(bank * cellsPerUnit, p.y - h);
  }

  // Two staggered phases keep the texture moving downstream without letting
  // differences in bank velocity stretch it out over a long match.
  vec4 advect(vec2 p, vec2 velocity, float period, float scale) {
    float t = fract(uTime / period);
    float t2 = fract(t + 0.5);
    vec4 a = texture2D(uWaves, (p - velocity * ((t - 0.5) * period)) * scale);
    vec4 b = texture2D(uWaves, (p - velocity * ((t2 - 0.5) * period)) * scale + vec2(0.34, 0.71));
    float blend = smoothstep(0.0, 1.0, abs(t * 2.0 - 1.0));
    return (mix(a, b, blend) * 2.0 - 1.0) * inversesqrt(1.0 - 2.0 * blend * (1.0 - blend));
  }

  void main() {
    vec2 p = vWorldPos.xz;
    float footprint = length(fwidth(p));
    vec3 bed = waterColumn(vWorldPos);
    float depth = bed.z;
    if (depth <= 0.0) discard;

    vec2 flow = vCurrent * (2.1 + 2.9 * smoothstep(0.2, 5.0, depth));
    vec4 swell = advect(p, flow + vec2(1.8, -0.8), 10.0, 1.0 / 430.0);
    vec4 ripple = advect(p + swell.xy * 2.0, flow + vec2(-0.5, 0.9), 6.5, 1.0 / 124.0);
    vec2 slope = swell.xy * 0.19 + ripple.xy * 0.25;
    float washFoam = 0.0;
    for (int i = 0; i < uRotorCount; ++i) {
      vec3 delta = vWorldPos - uRotors[i].xyz;
      float radius = uRotors[i].w;
      float d = length(delta.xz);
      if (d >= radius || delta.y > 0.0) continue;
      float wash = (1.0 - smoothstep(32.0, 95.0, -delta.y)) * (1.0 - smoothstep(0.45, 1.0, d / radius));
      float rings = sin(d * 1.1 - uTime * 8.0 + ripple.w * 2.2);
      slope += wash * (delta.xz / max(d, 1.0) * rings + ripple.xy) * 0.17;
      washFoam += wash * smoothstep(0.15, 0.43, d / radius) * smoothstep(0.15, 1.0, rings + ripple.w);
    }
    vec3 N = normalize(vNormal - vec3(slope.x, 0.0, slope.y));
    vec3 V = normalize(cameraPosition - vWorldPos);
    float facing = saturate(dot(N, V));
    float lit = getShadowMask();
    vec3 sun = uSunColor * lit;
    vec3 light = uDaylight * (vec3(0.40, 0.48, 0.55) + sun * 0.43);

    // Refract the optical depth along the local riverbed, keeping the actual
    // shoreline fixed. Light returning through the shallows reveals the bed.
    float bent = max(0.0, depth - dot(bed.xy, slope) * min(depth, 12.0) * 0.25);
    float path = bent / max(facing, 0.50);
    float transmission = exp(-path / (uClearDepth * max(uClarity, 0.05)));
    vec3 body = mix(uWaterColor, vec3(0.043, 0.32, 0.27), transmission);
    body *= 0.91 + 0.25 * swell.w + 0.11 * ripple.z;
    float net = max(0.0, 1.0 - abs(swell.x + ripple.y) * 2.3);
    float resolved = 1.0 - smoothstep(0.65, 2.6, footprint);
    float caustic = pow4(net) * transmission * smoothstep(0.18, 0.95, depth) * resolved;
    vec3 col = body * light + uDaylight * sun * vec3(0.10, 0.15, 0.11) * caustic * uCaustics;

    // Reflect the sky gradient and passing clouds, with brighter grazing angles.
    vec3 ray = reflect(-V, N);
    vec2 clouds = (p + ray.xz * 210.0 / max(ray.y, 0.32)) / 3200.0;
    float cloud = texture2D(uWaves, clouds + uTime * vec2(0.001, 0.0003)).a;
    vec3 sky = mix(uFogColor, vec3(0.11, 0.31, 0.56), saturate(ray.y));
    sky = mix(sky, vec3(0.78, 0.83, 0.89), 0.48 * smoothstep(0.42, 0.89, cloud));
    vec3 reflected = sky * light;
    float plane = 1.0 - smoothstep(0.3, 3.0, abs(uMirrorLevel - vWorldPos.y));
    if (plane > 0.0) {
      vec4 q = uMirrorVP * vec4(vWorldPos, 1.0);
      vec2 uv = 0.5 + 0.5 * q.xy / max(0.001, q.w);
      uv += slope * vec2(0.021, 0.047) * smoothstep(0.0, 2.5, depth);
      vec2 edge = smoothstep(vec2(0.0), vec2(0.04), min(uv, 1.0 - uv));
      vec3 sceneColor = texture2D(uMirror, uv).rgb;
      reflected = mix(reflected, sceneColor, edge.x * edge.y * plane);
    }
    float mirror = 0.085 + 0.095 * plane + 0.68 * pow4(1.0 - facing);
    col = mix(col, reflected, mirror * smoothstep(0.0, 1.1, depth));
    float alignment = saturate(dot(N, normalize(uSunDir + V)));
    float glint = pow(alignment, 340.0) * resolved * smoothstep(-0.2, 0.5, ripple.w);
    col += uDaylight * sun * (0.045 * pow(alignment, 24.0) + 1.3 * glint);
    for (int i = 0; i < uLightCount; ++i) {
      vec3 delta = uLightPos[i].xyz - vWorldPos;
      float r = uLightPos[i].w;
      float d = length(delta);
      if (d >= r) continue;
      vec3 L = delta / max(d, 0.001);
      float att = pow2(1.0 - d / r) * uLightColor[i].w;
      float spark = pow(saturate(dot(ray, L)), 48.0);
      col += uLightColor[i].rgb * att * (body * saturate(dot(N, L)) + 0.8 * spark);
    }

    // Break the foam into patches and leave flat submerged sandbars clear.
    float bankDistance = depth / max(length(bed.xy), 0.02);
    float surge = 0.5 + 0.5 * sin(0.91 * uTime + dot(p, vec2(0.035, 0.042)) + swell.z);
    float reach = 1.65 + 2.8 * surge;
    float wash = 1.0 - smoothstep(0.0, reach, bankDistance);
    float lip = 1.0 - smoothstep(0.0, 1.25 + footprint, abs(bankDistance - reach));
    float bubbles = smoothstep(-0.45, 0.50, swell.w + ripple.z + ripple.w * 0.55);
    float foam = saturate(uFoam * bubbles * (0.84 * wash + 0.35 * surge * lip + 0.72 * washFoam));
    col = mix(col, vec3(0.77, 0.87, 0.90) * light, foam);
    float cover = mix(uBaseOpacity, 1.0, 0.96) * (1.0 - 0.88 * transmission * sqrt(transmission));
    float alpha = max(cover, foam * 0.9) * smoothstep(0.0, 0.26, depth);

    col *= shroudLight(visibilityAt(p));
    if (uFogEnd > uFogStart) {
      float f = saturate((length(cameraPosition - vWorldPos) - uFogStart) / (uFogEnd - uFogStart));
      col = mix(col, uFogColor, f);
    }

    gl_FragColor = vec4(col, alpha);
    #include <tonemapping_fragment>
    #include <colorspace_fragment>
  }
`;
