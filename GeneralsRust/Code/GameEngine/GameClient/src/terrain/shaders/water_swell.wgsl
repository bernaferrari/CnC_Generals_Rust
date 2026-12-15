// Continuous across patch boundaries and independent of the camera. Long
// oblique waves bend the original texture coordinates. The shorter pair
// shifts the balance between crossing ripples without rotating the shore.
fn water_swell(p: vec2f, time: f32) -> vec3f {
    let phase = p.x * vec4f(0.013, -0.007, 0.041, -0.029)
              + p.y * vec4f(0.005, 0.019, 0.023, 0.052)
              + time * vec4f(-0.21, 0.28, -0.47, 0.58);
    let long_wave = sin(phase.xy);
    let chop = sin(phase.zw + long_wave.yx * 1.3);
    return vec3f(long_wave * 0.137 + chop * 0.039,
                 0.5 + dot(chop, vec2f(0.15, 0.09)) + long_wave.x * 0.11);
}

// Directional wave packets. Wave number increases across each band while
// frequency grows more slowly, so short ripples travel over a longer swell.
// World coordinates keep the surface continuous across the map's mesh seams.
struct WindSea {
    slope: vec2f,
    crest: f32,
    wind: f32,
    detail: f32,
}

// Smooth random facets carried with the wind. Sample two skewed lattices
// so repeating sine intersections cannot form rows of identical highlights.
fn sea_facets(p: vec2f) -> vec2f {
    let cell = floor(p);
    let u = fract(p);
    let t = u * u * (3.0 - 2.0 * u);
    let x = cell.x + vec4f(0, 1, 0, 1);
    let y = cell.y + vec4f(0, 0, 1, 1);
    let a = fract(x * 0.1031 + y * 0.11369);
    let b = fract(y * 0.0973 - x * 0.1099);
    let c = (a + 19.19) * b + (b + 31.17) * a;
    let h = fract((a + c) * (b + c));
    let k = fract((b + c) * (a + a + c));
    let l = mix(vec2f(h.x, k.x), vec2f(h.y, k.y), t.x);
    let r = mix(vec2f(h.z, k.z), vec2f(h.w, k.w), t.x);
    return mix(l, r, t.y) * 2.0 - 1.0;
}

// The original standing texture contains a dark streak every 150 units.
// Blend independently offset patches at the corners of a skewed grid. The
// weights have zero derivative at seams. Gradients come from the unwrapped
// UV, so a cell change never selects a coarser mip for a single pixel.
fn sea_patch_offset(cell: vec2f) -> vec2f {
    return fract(vec2f(0.7548777, 0.5698403) * cell.x
               + vec2f(-0.438289, 0.819173) * cell.y);
}

fn sea_albedo(tex: texture_2d<f32>, samp: sampler, uv: vec2f, p: vec2f, swell: vec3f) -> vec4f {
    let grid = p.x * vec2f(0.0101, -0.0042) + p.y * vec2f(0.0042, 0.0101);
    let cell = floor(grid);
    let t = smoothstep(vec2f(0.0), vec2f(1.0), fract(grid));
    let q = uv + 0.44 * swell.xy + 0.035 * sea_facets(grid * 1.8);
    let dx = dpdx(q);
    let dy = dpdy(q);
    let a = textureSampleGrad(tex, samp, q + sea_patch_offset(cell), dx, dy);
    let b = textureSampleGrad(tex, samp, q + sea_patch_offset(cell + vec2f(1, 0)), dx, dy);
    let c = textureSampleGrad(tex, samp, q + sea_patch_offset(cell + vec2f(0, 1)), dx, dy);
    let d = textureSampleGrad(tex, samp, q + sea_patch_offset(cell + vec2f(1, 1)), dx, dy);
    return mix(mix(a, b, t.x), mix(c, d, t.x), t.y);
}

// Vertex opacity already includes the smooth water-depth ramp from the mesh.
// Reduce seabed contrast offshore while preserving the dry boundary.
fn sea_opacity(coverage: f32, material: f32) -> f32 {
    let a = saturate(coverage * material);
    return a + (1.0 - a) * a * smoothstep(0.05, 0.9, coverage) * 0.87;
}

fn wind_sea(p: vec2f, time: f32, swell: vec3f) -> WindSea {
    let weather = p.x * vec2f(0.0063, -0.0157) + p.y * vec2f(0.0091, 0.0043)
                - time * vec2f(0.13, 0.19);
    let wind = smoothstep(-1.1, 1.25, dot(sin(weather), vec2f(0.93, 0.58)) + swell.x);
    let q = p + 13.0 * swell.xy;
    let phase = q.x * vec4f(0.036, 0.091, -0.071, 0.198)
              + q.y * vec4f(0.080, 0.139, 0.219, 0.319)
              - time * vec4f(0.84, 1.15, 1.36, 1.74);
    let waves = sin(phase);
    let slope = cos(phase) * (vec4f(0.084, 0.077, 0.048, 0.042) + waves * 0.022);
    let curl = q + waves.xy * 1.65 + waves.zw * 0.74;
    let drift = curl - vec2f(0.87, 2.15) * time;
    let chop = sea_facets(drift.x * vec2f(0.13, -0.082) + drift.y * vec2f(0.11, 0.29));
    let uv = curl.x * vec2f(0.43, 0.19) + curl.y * vec2f(-0.26, 0.72)
           - time * vec2f(0.29, 0.85) + 0.52 * chop;
    let band = 1.0 - smoothstep(0.32, 1.18, length(fwidth(uv)));
    let fine = sea_facets(uv) * band;
    let tilt = vec2f(dot(slope, vec4f(0.41, 0.55, -0.31, 0.53)),
                     dot(slope, vec4f(0.91, 0.84, 0.95, 0.85)));
    let rough = (chop + 0.68 * fine) * mix(0.058, 0.204, wind);
    let height = dot(waves, vec4f(0.44, 0.29, 0.17, 0.10));
    return WindSea(tilt * (0.63 + 0.59 * wind) + rough, height, wind,
                   0.54 * chop.y + 0.46 * fine.x);
}

fn light_wind_sea(base: vec3f, tint: vec3f, eye: vec3f, surface: WindSea, night: bool) -> vec3f {
    let v = eye * inverseSqrt(max(dot(eye, eye), 0.0001));
    let n = normalize(vec3f(-surface.slope.x, 1.0, -surface.slope.y));
    let facing = saturate(dot(v, n));
    let fresnel = 0.035 + 0.61 * pow(1.0 - facing, 4.0);
    let sky = mix(vec3f(0.10, 0.29, 0.46), vec3f(0.58, 0.78, 0.87), 1.0 - facing);
    let day = select(1.0, 0.18, night);
    let light = normalize(vec3f(0.45, 0.78, 0.42));
    let halfway = normalize(light + v);
    let align = saturate(dot(n, halfway));
    let spec = 0.085 * pow(align, 34.0) + 0.52 * pow(align, 195.0);
    // Let the existing map decide the body colour and transparency. Light
    // through the raised face is strongest where the water is wind-roughened.
    let face = smoothstep(-0.6, 0.86, surface.crest);
    let transmission = vec3f(0.006, 0.101, 0.117) * face * (0.35 + surface.wind);
    let scattered = mix(base, tint * vec3f(0.042, 0.283, 0.383) * day, 0.38);
    let body = scattered * (0.85 + 0.28 * face + 0.17 * surface.detail)
             + tint * transmission * day;
    let reflected = mix(body, sky * tint * day, fresnel);
    let cap = smoothstep(0.62, 0.91, surface.crest + surface.detail * 0.37) * surface.wind;
    return mix(reflected, tint * vec3f(0.76, 0.92, 0.96), cap * 0.44)
         + tint * vec3f(1.0, 0.97, 0.85) * spec * day;
}
