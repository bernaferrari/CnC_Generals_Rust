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

fn water_flow(p: vec3f, depth: f32, swell: vec3f) -> vec3f {
    if ((u32(camera.position.w) & 8u) == 0u) { return vec3f(0.); }
    let point = p + vec3f(swell.x, 0., swell.y) * 14.;
    let flow = surface_flow(point, p, 0.72);
    if (all(flow == vec3f(0.))) { return vec3f(0.); }
    // Lose energy in the last shallow strip. Unknown depths are open water.
    let wet = select(smoothstep(0.0, 1.8, depth), 1., depth < 0.);
    let gust = sea_facets(p.xz * 0.093 + swell.yx + camera.time * vec2f(-0.37, 0.58));
    // Downwash rings run outward from the rotor axis (xy / 3z is the
    // offset from one disc's axis); the slope tilts each crest outward.
    let out = flow.xy / max(length(flow.xy), 1e-4);
    let ring = cos(length(flow.xy) / max(3. * flow.z, 1e-4) * 26. - camera.time * 9.5);
    return vec3f(flow.xy + gust * flow.z * 0.36 + out * (ring * flow.z * 0.42), flow.z)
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

// Air escaping from sinking hulls: a boil of popping bubbles over the hull
// and rings widening from it. Slots pair [x, waterline, z, radius] with
// [flood seconds, release, seed, 0]; an empty slot ends the list, so
// Classic (all slots empty) is unchanged.
fn sink_air(p: vec3f, detail: f32, motion: bool) -> f32 {
    var foam = 0.0;
    for (var i = 0u; i < 8u; i++) {
        let site = camera.sink_rings[2u * i];
        if (site.w <= 0.0) { break; }
        let phase = camera.sink_rings[2u * i + 1u];
        let delta = p - site.xyz;
        let d = length(delta.xz) / site.w;
        // Another pool at a different elevation cannot see this hull.
        if (abs(delta.y) > 12.0 || d > 4.0) { continue; }
        let release = saturate(phase.y);
        let t = select(0.0, camera.time, motion);
        let boil = 1.0 - smoothstep(0.2, 1.05, d);
        let cell = p.xz * 0.55 + phase.z;
        let h = fract(sin(dot(floor(cell), vec2f(12.99, 78.23))) * 43758.5);
        let life = fract(t * (0.7 + 0.6 * h) + h * 7.0);
        let centre = 0.3 + 0.4 * vec2f(h, fract(h * 31.7));
        let rim = abs(length(fract(cell) - centre) - 0.06 - 0.22 * life);
        let bubble = (1.0 - smoothstep(0.0, 0.05, rim)) * (1.0 - life)
                   * step(h, 0.35 + 0.6 * release);
        let froth = smoothstep(0.1, 0.9, sea_facets(p.xz * 0.21 + vec2f(0.3, -0.2) * t).x + detail * 0.4);
        foam += boil * release * (0.55 * bubble + 0.3 * froth + 0.12);
        if (motion && phase.x > 0.0) {
            // A ring leaves the hull every 0.8 s and widens as it fades.
            for (var k = 0u; k < 3u; k++) {
                let age = fract(phase.x / 2.4 + f32(k) / 3.0);
                if (phase.x < age * 2.4) { continue; }
                let radius = 0.85 + 2.8 * age * (1.6 - 0.6 * age);
                let rough = sea_facets(p.xz * 0.35 + vec2f(age, phase.z)).x;
                let edge = abs(d - radius + rough * 0.05);
                foam += 0.8 * release * pow(1.0 - age, 1.5)
                      * (1.0 - smoothstep(0.0, 0.04 + 0.06 * age, edge));
            }
        }
    }
    return foam;
}

// Keep temporary illumination and disturbed water on the same terrain clock.
// Input light pulses and wakes are packed from the current view only.
fn surface_response(base: vec3f, p: vec3f, detail: f32, depth: f32) -> vec3f {
    let flags = u32(camera.position.w);
    let motion = (flags & 8u) != 0u;
    var color = base;
    var foam = 0.0;
    var mask = surface_mask(p);
    while (mask != 0u) {
        let i = countTrailingZeros(mask);
        mask &= mask - 1u;
        let light = camera.pulses.lights[i].center_inv_range.xzyw;
        let pulse = camera.pulses.lights[i].rgb;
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
                // The initial pressure travels faster than the collapsing
                // spray. Break both fronts against the existing swell.
                let contact = saturate(1.0 - 6.0 * abs(delta.y)) * saturate(pulse.r);
                let age = saturate(pulse.w / 32.0);
                let distance = length(delta.xz);
                let radius = 0.91 * age * (2.0 - age);
                let rough = sea_facets(p.xz * 0.39 + vec2f(detail, age));
                let offset = distance - radius + detail * 0.046 + rough.x * 0.066;
                let crest = 1.0 - smoothstep(0.0, 0.045 + 0.085 * age, abs(offset));
                let churn = 1.0 - smoothstep(0.0, 0.32, abs(offset + 0.17));
                // A dark trough just inside the broken front separates the
                // bright rim from the lower spray collapsing behind it.
                let trough = 1. - smoothstep(0., 0.064, abs(offset + 0.094));
                let wash = smoothstep(-0.52, 0.43, rough.y + detail * 0.61);
                let strength = contact * (1. - age);
                color *= 1. - 0.17 * strength * trough;
                foam += strength * (crest * (0.12 + 1.12 * wash) + churn * (0.11 + 0.24 * wash));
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
        // A separate pool at another elevation cannot receive this wash.
        if (abs(delta.y) <= 0.5) {
            reef = max(reef, 1.0 - smoothstep(0.05, 1.0, d2));
        }
    }
    // Negative depth denotes an unsampled surface.
    reef *= 1.0 - smoothstep(12.0, 23.0, depth);
    if (reef > 0.0) {
        let t = select(0.0, camera.time, motion);
        let breakup = sea_facets(p.xz * 0.071);
        let wash = sea_facets(p.xz * 0.26 + breakup + vec2f(0.22, -0.46) * t);
        let froth = smoothstep(0.27, 0.93, wash.x + 0.65 * breakup.y + 0.42 * detail);
        color *= mix(vec3f(1.0), vec3f(0.58, 0.79, 0.83), reef);
        foam += 0.44 * reef * froth;
    }
    foam += sink_air(p, detail, motion);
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
