// One shared medium for smoke, dust, steam and fire.
//
// Each body is an ellipsoid or a rolling torus of gas. Bodies add into a
// single density field, so two blasts that meet become one cloud with one
// silhouette, one interior and one shadow. Nothing here is a sprite.
//
// Particle space: X east, Y north, Z up.

struct Gas {
    clip_to_world: mat4x4f,
    // xyz = camera, w = seconds
    eye: vec4f,
    // xyz = toward the sun, w = 1 at night
    sun: vec4f,
    // xy = target size, z = body count
    size: vec4f,
    rows: array<vec4u, 8>,
};
struct Body {
    // xyz = centre, w = major radius of a torus, 0 for an ellipsoid
    center: vec4f,
    // x = horizontal radius, y = vertical radius, z = optical depth per unit, w = heat
    shape: vec4f,
    // rgb = albedo, w = 0 solid billows .. 1 torn wisps
    tint: vec4f,
    // x = angle rolled around the torus tube, y = share of noise carried along
    motion: vec4f,
};

@group(0) @binding(0) var<uniform> gas: Gas;
@group(0) @binding(1) var<storage, read> bodies: array<Body>;
// Two masks of 256 bits per tile: bodies on the view ray, then their shadows.
@group(0) @binding(2) var<storage, read> tiles: array<u32>;
@group(0) @binding(3) var depth_map: texture_depth_2d;
@group(0) @binding(4) var noise_map: texture_3d<f32>;
@group(0) @binding(5) var noise_sampler: sampler;

@vertex
fn vs_gas(@builtin(vertex_index) index: u32, @builtin(instance_index) tile: u32)
    -> @builtin(position) vec4f {
    let x = tile % 32u;
    let y = tile / 32u;
    let row = gas.rows[y / 4u][y % 4u];
    let starts = row & ~(row << 1u);
    if (starts & (1u << x)) == 0u { return vec4f(2., 2., 0., 1.); }
    let width = countTrailingZeros(~(row >> x));
    let corners = array<vec2u, 6>(
        vec2u(0, 0), vec2u(1, 0), vec2u(0, 1),
        vec2u(0, 1), vec2u(1, 0), vec2u(1, 1),
    );
    let p = vec2u(x, y) + corners[index] * vec2u(width, 1);
    return vec4f(vec2f(p) * (2. / 32.) - 1., 0., 1.);
}

const MAX_ACTIVE: u32 = 40u;
var<private> active_bodies: array<u32, MAX_ACTIVE>;
var<private> active_count: u32;

// Offset inside the body, scaled so its surface is at length 1.
fn local(b: Body, p: vec3f) -> vec2f {
    let q = p - b.center.xyz;
    return vec2f(length(q.xy) - b.center.w, q.z) / b.shape.xy;
}

struct Sample {
    density: f32,
    sigma: f32,
    heat: f32,
    tint: vec3f,
    // Summed coverage of every body here, before detail.
    fill: f32,
    size: f32,
    // 1 on a rounded lobe, 0 in the crease between lobes.
    lobe: f32,
    // 0 where a lobe turns away from the sun, 1 where it faces it.
    facing: f32,
};

fn lobes(at: vec3f, grain: f32) -> vec2f {
    let broad = textureSampleLevel(noise_map, noise_sampler, at / 104., 0.);
    let fine = textureSampleLevel(noise_map, noise_sampler, at / 33. + broad.g * 0.10, 0.);
    let small = fine.r * 0.66 + fine.g * 0.34;
    let large = broad.r * 0.58 + broad.g * 0.24 + fine.r * 0.18;
    return vec2f(smoothstep(0.20, 0.80, mix(small, large, grain)), fine.b);
}

fn sample_gas(p: vec3f) -> Sample {
    var s: Sample;
    var torn = 0.;
    var solid = 0.;
    var carry = vec3f(0.);
    for (var k = 0u; k < active_count; k++) {
        let b = bodies[active_bodies[k]];
        let q = p - b.center.xyz;
        let across = length(q.xy);
        let offset = vec2f(across - b.center.w, q.z);
        let u = offset / b.shape.xy;
        let w = max(0., 1. - dot(u, u));
        if w <= 0. { continue; }
        s.fill += w;
        solid += w * w * w;
        s.sigma += w * b.shape.z;
        s.heat += w * b.shape.w;
        s.tint += w * b.tint.rgb;
        torn += w * b.tint.w;
        s.size += w * min(b.shape.x, b.shape.y);
        if b.center.w > 0. {
            // Undo the roll: the inner wall climbs, the rim falls.
            let c = cos(b.motion.x);
            let n = sin(b.motion.x);
            let rolled = vec2f(c * offset.x - n * offset.y, n * offset.x + c * offset.y);
            let move_by = rolled - offset;
            carry += w * (vec3f(q.xy / max(across, 0.001) * move_by.x, move_by.y) - b.center.xyz * b.motion.y);
        } else {
            carry -= w * b.center.xyz * b.motion.y;
        }
    }
    if s.fill <= 0.01 { return s; }
    let inv = 1. / s.fill;
    s.sigma *= inv; s.heat *= inv; s.tint *= inv; torn *= inv; s.size *= inv;
    let grain = smoothstep(9., 30., s.size);
    let at = p + carry * inv - vec3f(0., 0., gas.eye.w * 4.);
    let shape = lobes(at, grain);
    s.lobe = shape.x;
    // Bite the creases out of the smooth body. Its middle stays solid.
    let bite = (1. - s.lobe) * mix(0.70, 0.94, torn) + shape.y * torn * 0.16;
    s.density = smoothstep(0., mix(0.10, 0.40, torn), pow(solid, 0.3333) - bite);
    if s.density > 0.003 {
        let toward = lobes(at + gas.sun.xyz * mix(2.6, 7.5, grain), grain).x;
        s.facing = saturate(0.5 + 1.15 * (s.lobe - toward));
    }
    return s;
}

// Optical depth per unit, without detail. Used for light.
fn haze(p: vec3f) -> f32 {
    var sum = 0.;
    for (var i = 0u; i < active_count; i++) {
        let b = bodies[active_bodies[i]];
        let u = local(b, p);
        let w = max(0., 1. - dot(u, u));
        sum += w * b.shape.z;
    }
    return sum;
}

fn flame(t: f32) -> vec3f {
    let ember = mix(vec3f(0.30, 0.03, 0.005), vec3f(1.02, 0.25, 0.03), smoothstep(0.02, 0.36, t));
    let fire = mix(ember, vec3f(1.16, 0.62, 0.15), smoothstep(0.30, 0.66, t));
    return mix(fire, vec3f(1.28, 1.08, 0.74), smoothstep(0.64, 1., t));
}

fn dither(p: vec2f) -> f32 {
    return fract(52.9829189 * fract(dot(p, vec2f(0.06711056, 0.00583715))));
}

// How the gas lights the surface behind this pixel: w is the sunlight left
// after every body above it, rgb is firelight. A chord through an ellipsoid
// has a closed form, so neither needs a ray of its own.
fn cast_light(p: vec3f, n: vec3f, tile: u32) -> vec4f {
    var depth = 0.;
    var fire = 0.;
    for (var word = 0u; word < 8u; word++) {
        var bits = tiles[tile * 16u + 8u + word];
        while bits != 0u {
            let b = bodies[word * 32u + countTrailingZeros(bits)];
            bits &= bits - 1u;
            let r = vec3f(vec2f(b.shape.x + b.center.w), b.shape.y);
            let o = (p - b.center.xyz) / r;
            let d = gas.sun.xyz / r;
            let dd = dot(d, d);
            let t = max(0., -dot(o, d) / dd);
            let near = o + d * t;
            let open = max(0., 1. - dot(near, near));
            depth += b.shape.z * open * sqrt(open) / sqrt(dd) * smoothstep(0., 0.35, t * sqrt(dd));
            if b.shape.w > 0.12 {
                let to = b.center.xyz - p;
                let reach = 2.6 * max(r.x, r.z);
                let away = dot(to, to) / (reach * reach);
                let fade = max(0., 1. - away);
                let facing = 0.25 + 0.75 * saturate(dot(n, to) / max(length(to), 1.));
                fire += b.shape.w * b.shape.w * facing * fade * fade / (1. + 4. * away)
                    * min(1., b.shape.z * b.shape.x);
            }
        }
    }
    return vec4f(vec3f(0.85, 0.31, 0.06) * (1. - exp(-1.3 * fire)), exp(-0.8 * depth));
}

@fragment
fn fs_gas(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let uv = pos.xy / gas.size.xy;
    let cell = min(vec2u(uv * 32.), vec2u(31u));
    // Rows were built bottom-up in clip space.
    let tile = (31u - cell.y) * 32u + cell.x;
    let ndc = vec2f(uv.x * 2. - 1., 1. - uv.y * 2.);
    let depth = textureLoad(depth_map, vec2i(pos.xy), 0);
    let far = gas.clip_to_world * vec4f(ndc, depth, 1.);
    let surface = far.xyz / far.w;
    let eye = gas.eye.xyz;
    let reach = distance(surface, eye);
    let ray = (surface - eye) / max(reach, 0.001);

    var normal = normalize(cross(dpdx(surface), dpdy(surface)) + vec3f(0., 0., 1e-6));
    if dot(normal, ray) > 0. { normal = -normal; }

    // Keep only what this ray crosses, and march only that stretch.
    active_count = 0u;
    var near_t = reach;
    var far_t = 0.;
    var finest = 1e6;
    for (var word = 0u; word < 8u; word++) {
        var bits = tiles[tile * 16u + word];
        while bits != 0u {
            let id = word * 32u + countTrailingZeros(bits);
            bits &= bits - 1u;
            let b = bodies[id];
            let r = vec3f(vec2f(b.shape.x + b.center.w), b.shape.y);
            let o = (eye - b.center.xyz) / r;
            let d = ray / r;
            let dd = dot(d, d);
            let half_b = dot(o, d);
            let disc = half_b * half_b - dd * (dot(o, o) - 1.);
            if disc <= 0. { continue; }
            let root = sqrt(disc);
            let t0 = max(0., (-half_b - root) / dd);
            let t1 = min(reach, (root - half_b) / dd);
            if t1 <= t0 || active_count == MAX_ACTIVE { continue; }
            near_t = min(near_t, t0);
            far_t = max(far_t, t1);
            finest = min(finest, min(b.shape.x, b.shape.y));
            active_bodies[active_count] = id;
            active_count++;
        }
    }

    var light = vec3f(0.);
    var clear = 1.;
    let night = gas.sun.w;
    let sun_light = mix(vec3f(1.30, 1.18, 0.98), vec3f(0.17, 0.21, 0.30), night);
    let sky_light = mix(vec3f(0.42, 0.50, 0.60), vec3f(0.07, 0.09, 0.14), night);
    let ground_light = mix(vec3f(0.30, 0.26, 0.20), vec3f(0.035, 0.035, 0.045), night);
    if active_count > 0u && far_t > near_t {
        let span = far_t - near_t;
        // Long strides through clear air, short ones once inside gas.
        let coarse = clamp(finest * 0.30, span / 30., span / 6.);
        let fine = coarse * 0.28;
        let toward = dot(ray, gas.sun.xyz);
        // Bright rims when the sun is behind the smoke.
        let rim = 0.80 + 0.60 * pow(saturate(0.5 + 0.5 * toward), 4.);
        let offset = dither(pos.xy);
        var t = near_t + coarse * offset;
        var close = 0;
        for (var i = 0; i < 46 && t < far_t; i++) {
            let p = eye + ray * t;
            let s = sample_gas(p);
            if s.density <= 0.003 {
                t += select(coarse, fine, close > 0);
                close--;
                continue;
            }
            if close <= 0 {
                // Entered gas: step back and find the surface precisely.
                t = max(near_t, t - coarse) + fine * offset;
                close = 6;
                continue;
            }
            close = 6;
            // Hidden depths need less precision.
            let step = mix(coarse, fine, smoothstep(0.1, 0.8, clear));
            t += step;

            // Light through the gas toward the sun, from two smooth taps.
            let h = max(s.size * 0.42, 2.);
            let l0 = haze(p + gas.sun.xyz * h * 0.6);
            let l1 = haze(p + gas.sun.xyz * h * 2.1);
            let tau = h * (0.9 * l0 + 1.6 * l1) * 0.6;
            // Multiple scattering keeps thick gas from going black.
            let direct = max(exp(-tau), 0.34 * exp(-0.18 * tau)) * mix(0.30, 1.30, s.facing);
            let crease = mix(0.46, 1.06, s.lobe);
            let up = saturate(0.5 + 0.5 * (s.fill - haze(p + vec3f(0., 0., h)) / max(s.sigma, 0.001)));
            let ambient = mix(ground_light, sky_light, 0.35 + 0.65 * up);
            var glow = s.tint * (sun_light * direct * rim + ambient * crease);
            if s.heat > 0.004 {
                // Lobes facing out cool to soot first. Fire shows in the folds.
                let fold = 1. - s.lobe;
                let temp = s.heat * 1.24 - 0.46 + 0.62 * (fold - 0.40) * (1.25 - 0.6 * s.heat);
                let burning = smoothstep(0., 0.20, temp);
                glow = mix(glow * mix(1., 0.42, saturate(s.heat * 2.)), flame(saturate(temp)), burning);
                // Fire inside lights the soot around it.
                glow += vec3f(0.36, 0.11, 0.015) * s.heat * (0.3 + fold) * (1. - burning);
            }
            let absorb = 1. - exp(-s.sigma * s.density * step);
            light += clear * absorb * glow;
            clear *= 1. - absorb;
            if clear < 0.02 { clear = 0.; break; }
        }
    }

    // The cloud darkens the ground it floats over. Sky pixels have no ground.
    // and its fire lights what faces it.
    var shade = 1.;
    if depth < 1. && clear > 0.01 {
        let thrown = cast_light(surface, normal, tile);
        shade = mix(1., mix(0.44, 0.75, night), 1. - thrown.w);
        // Thin smoke lets warm light through, so shadow edges glow a little.
        let warm = thrown.w * (1. - thrown.w) * (1. - night) * vec3f(0.16, 0.085, 0.02);
        light += clear * (thrown.rgb * mix(0.80, 1.05, night) + warm);
    }
    let cover = 1. - clear * shade;
    if cover + light.r <= 0.002 { discard; }
    return vec4f(light, cover);
}
