struct Camera {
    view_proj: mat4x4<f32>,
    view: mat4x4<f32>,
    proj: mat4x4<f32>,
    position: vec4<f32>,
    time: f32,
    _grid_x: f32,
    _grid_z: f32,
    _grid_step: f32,
    fog_color: vec4f,
    fog_range: vec4f,
    grid: array<vec4f, 6>,
    pulses: array<array<vec4f, 2>, 4>,
    wakes: array<vec4f, 4>,
    coastal_rocks: array<vec4f, 8>,
    wash: array<array<vec4f, 4>, 3>,
    wash_weights: vec4f,
}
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
    shelf_noise: f32,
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

// Retain the map palette and coverage. Warp the material in world space
// independently of the moving normals so its painted marks never drive waves.
fn sea_albedo(tex: texture_2d<f32>, samp: sampler, uv: vec2f, p: vec2f, swell: vec3f) -> vec4f {
    let warp = sea_facets(p * 0.0097 + swell.xy * 0.18);
    let q = uv + 0.31 * warp + 0.13 * swell.xy;
    let r = q.x * vec2f(-0.39, 0.74) + q.y * vec2f(0.74, 0.39);
    let a = textureSample(tex, samp, q);
    let b = textureSample(tex, samp, r + vec2f(0.32, 0.72));
    return mix(a, b, 0.5 + 0.31 * warp.x);
}

// Vertex opacity already includes the smooth water-depth ramp from the mesh.
// Reduce seabed contrast offshore while preserving the dry boundary.
fn sea_opacity(coverage: f32, material: f32, depth: f32) -> f32 {
    let a = saturate(coverage * material);
    let surface = a + (1.0 - a) * a * smoothstep(0.05, 0.9, coverage) * 0.87;
    // The seabed is a second tiled material beneath the animated surface.
    // Attenuate its contrast along the down-and-back light path. Preserve
    // transparent texels, the first few units of surf and unsampled planes.
    let path = max(depth - 3.0, 0.0) * smoothstep(0.0, 0.45, a);
    return 1.0 - (1.0 - surface) * exp(-0.18 * path);
}

// Horizontal outflow and agitation in world space. Old pressure samples
// expand where they were deposited, independently of the current aircraft.
fn pressure_at(p: vec3f, src: vec4f, age: f32) -> vec3f {
    let delta = (p - src.xyz) / abs(src.w);
    let offset = delta.xz / (1.0 + 0.62 * age);
    let envelope = saturate(1.0 - dot(offset, offset));
    let clearance = saturate(1.0 - abs(delta.y) * select(1.8, 0.30, src.w > 0.0));
    let power = clearance * envelope * envelope;
    return vec3f(offset * 3.0, 1.0) * power;
}

fn water_flow(p: vec3f, depth: f32, swell: vec3f) -> vec3f {
    if ((u32(camera.position.w) & 8u) == 0u) { return vec3f(0.); }
    var flow = vec3f(0.);
    let point = p + vec3f(swell.x, 0., swell.y) * 14.;
    for (var i = 0u; i < 4u; i++) {
        let src = camera.wakes[i];
        if (src.w == 0.) { break; }
        flow += pressure_at(point, src, 0.);
    }
    for (var j = 0u; j < 3u; j++) {
        let weight = camera.wash_weights[j];
        if (weight <= 0.) { continue; }
        let age = (f32(j) + camera.wash_weights.w) / 3.;
        for (var i = 0u; i < 4u; i++) {
            let src = camera.wash[j][i];
            if (src.w <= 0.) { break; }
            flow += pressure_at(point, src, age) * weight * 0.72;
        }
    }
    if (flow.z <= 0.) { return vec3f(0.); }
    // Lose energy in the last shallow strip. Unknown depths are open water.
    let wet = select(smoothstep(0.0, 1.8, depth), 1., depth < 0.);
    let gust = sea_facets(p.xz * 0.093 + swell.yx + camera.time * vec2f(-0.37, 0.58));
    return vec3f(flow.xy + gust * flow.z * 0.36, flow.z)
        * (wet / (1. + 0.55 * flow.z));
}

fn wind_sea(p: vec2f, time: f32, swell: vec3f, flow: vec3f) -> WindSea {
    // A slow pressure field changes crest spacing and direction. The second
    // field stays on the seabed, so light patches do not slide with the wind.
    let pressure = sea_facets(p * 0.0061 - time * vec2f(0.011, 0.021));
    let shelf = sea_facets(p * 0.0127 + 0.49 * sea_facets(p * 0.023));
    let wind = saturate(smoothstep(-0.75, 0.83, pressure.x + 0.43 * pressure.y + swell.x) + flow.z * 0.74);
    // A group travels more slowly than its crests. Offset each crossing
    // train separately so neighbouring crests cannot repeat a whole row.
    let group = sea_facets(p * 0.026 - time * vec2f(0.048, 0.103) + pressure * 0.46);
    // Advect the existing wave trains and steepen their short crests.
    // This same slope drives mirror distortion, glints and breaking foam.
    let q = p + 12.0 * swell.xy + 22.0 * pressure - flow.xy * 7.0;
    let offsets = vec4f(group, group.y - group.x, group.x + group.y);
    let phase = q.x * vec4f(0.025, 0.124, -0.086, 0.225)
              + q.y * vec4f(0.084, 0.108, 0.212, 0.291) + offsets * 2.2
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
    let tilt = vec2f(dot(slope, vec4f(0.29, 0.75, -0.38, 0.61)),
                     dot(slope, vec4f(0.96, 0.66, 0.93, 0.79)));
    let rough = (chop + 0.68 * fine) * mix(0.058, 0.204, wind);
    let height = dot(waves, vec4f(0.31, 0.28, 0.23, 0.18))
               + 0.19 * group.x + 0.12 * chop.x;
    let turbulence = flow.z * (0.26 * chop + 0.17 * fine);
    let compression = dot(flow.xy, tilt) * 1.65 + flow.z * (0.15 + 0.25 * chop.x);
    return WindSea(tilt * (0.63 + 0.59 * wind) + rough + turbulence + flow.xy * 0.16,
                   height + compression, wind,
                   0.54 * chop.y + 0.46 * fine.x, 0.65 * shelf.x + 0.35 * shelf.y);
}

fn light_wind_sea(base: vec3f, tint: vec3f, eye: vec3f, surface: WindSea, depth: f32, night: bool) -> vec3f {
    let v = eye * inverseSqrt(max(dot(eye, eye), 0.0001));
    let n = normalize(vec3f(-surface.slope.x, 1.0, -surface.slope.y));
    let facing = saturate(dot(v, n));
    let fresnel = 0.035 + 0.61 * pow(1.0 - facing, 4.0);
    let sky = mix(vec3f(0.10, 0.29, 0.46), vec3f(0.58, 0.78, 0.87), 1.0 - facing);
    let day = select(1.0, 0.18, night);
    let light = normalize(vec3f(0.45, 0.78, 0.42));
    let halfway = normalize(light + v);
    let align = saturate(dot(n, halfway));
    let spec = 0.047 * pow(align, 44.0) + (0.17 + 0.34 * surface.wind) * pow(align, 470.0);
    // Approximate the refracted light path. Water attenuates red first.
    // A mesh without a terrain sample gets the open-water response.
    let column = select(32.0, depth, depth >= 0.0);
    let path = column * inverseSqrt(0.44 + 0.56 * facing * facing);
    let through = exp(-path * vec3f(0.16, 0.059, 0.039));
    let shelf = saturate(0.56 + surface.shelf_noise * 0.72);
    let shoal = mix(vec3f(0.04, 0.52, 0.51), vec3f(0.19, 0.89, 0.79), shelf);
    let deep = mix(vec3f(0.009, 0.085, 0.135), vec3f(0.023, 0.33, 0.42), shelf * shelf);
    let scatter = mix(deep, shoal, through);
    let breaking = 1.0 - smoothstep(2.0, 13.0, column);
    let face = smoothstep(-0.55, 0.8, surface.crest + 0.26 * surface.detail);
    // Leave only a trace of the painted diagonal grain in deep water.
    let body = mix(base, tint * scatter * day, 0.76 + 0.20 * smoothstep(3.0, 19.0, column))
             * (0.84 + 0.28 * face + 0.10 * surface.detail)
             + tint * vec3f(0.0, 0.082, 0.072) * face * surface.wind * day;
    let reflected = mix(body, sky * tint * day, fresnel);
    let crest = surface.crest + 0.49 * surface.detail + 0.12 * surface.shelf_noise;
    let cap = smoothstep(0.72 - 0.16 * breaking, 1.12, crest)
            * (0.09 + 0.44 * surface.wind + 0.31 * breaking);
    return mix(reflected, tint * vec3f(0.82, 0.96, 1.0) * day, cap)
         + tint * vec3f(1.0, 0.97, 0.85) * spec * day;
}

// Keep temporary illumination and disturbed water on the same terrain clock.
// Input light pulses and wakes are packed from the current view only.
fn surface_response(base: vec3f, p: vec3f, detail: f32) -> vec3f {
    let flags = u32(camera.position.w);
    let motion = (flags & 8u) != 0u;
    var color = base;
    var foam = 0.0;
    for (var i = 0u; i < 4u; i++) {
        let light = camera.pulses[i][0];
        if (light.w == 0.0) { break; }
        let pulse = camera.pulses[i][1];
        let delta = (p - light.xyz) * light.w;
        let d2 = dot(delta, delta);
        if (d2 < 1.0) {
            let range = 1.0 - sqrt(d2);
            let facing = (camera.position.xyz - p);
            let eye = facing * inverseSqrt(max(0.0001, dot(facing, facing)));
            let ray = delta * inverseSqrt(max(d2, 0.0001));
            let spark = saturate(dot(reflect(ray, vec3f(0,1,0)), eye) + detail * 0.16);
            color += pulse.rgb * range * range * (0.25 + 0.85 * pow(spark, 12.0));
            if (motion && pulse.w > 0.0) {
                let front = abs(length(delta.xz) + detail * 0.035 - pulse.w * 0.043);
                foam += (1.0 - smoothstep(0.0, 0.06, front)) * range
                     * saturate(1.0 - 6.0 * abs(delta.y)) * saturate(pulse.r);
            }
        }
    }
    // Near rocks the bottom occludes skylight and the incoming swell
    // breaks into patches. A stationary mask holds the wash to the reef.
    var reef = 0.0;
    for (var i = 0u; i < 8u; i++) {
        let rock = camera.coastal_rocks[i];
        if (rock.w <= 0.0) { break; }
        let delta = p - rock.xyz;
        let d2 = dot(delta.xz, delta.xz) / (rock.w * rock.w);
        let exposed = smoothstep(-4.0, 1.0, delta.y) * (1.0 - smoothstep(12.0, 23.0, delta.y));
        reef = max(reef, exposed * (1.0 - smoothstep(0.05, 1.0, d2)));
    }
    if (reef > 0.0) {
        let t = select(0.0, camera.time, motion);
        let breakup = sea_facets(p.xz * 0.071);
        let wash = sea_facets(p.xz * 0.26 + breakup + vec2f(0.22, -0.46) * t);
        let froth = smoothstep(0.27, 0.93, wash.x + 0.65 * breakup.y + 0.42 * detail);
        color *= mix(vec3f(1.0), vec3f(0.58, 0.79, 0.83), reef);
        foam += 0.44 * reef * froth;
    }
    if (motion) {
        if ((flags & 64u) != 0u) {
            let cell = p.xz * 0.14;
            let seed = fract(sin(dot(floor(cell), vec2f(4.57, 13.71))) * 891.7);
            let age = fract(camera.time * 1.4 + seed);
            let center = 0.36 + vec2f(seed, fract(seed * 27.0)) * 0.28;
            let ring = abs(length(fract(cell) - center) - 0.30 * age);
            foam += 0.18 * (1.0 - smoothstep(0.0, 0.05, ring)) * (1.0 - age);
        }
    }
    return mix(color, vec3f(0.81, 0.95, 1.0), saturate(foam) * select(1.0, 0.28, (flags & 16u) != 0u));
}
