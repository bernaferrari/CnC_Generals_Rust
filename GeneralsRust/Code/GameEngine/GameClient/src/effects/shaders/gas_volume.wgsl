// One shared medium for smoke, dust, steam and fire.
//
// Each body is an ellipsoid, a rolling torus or a length of smoke trail. Bodies add into a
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
    // xy = target size, z = body count, w = fire count
    size: vec4f,
    rows: array<vec4u, 8>,
    fires: array<Fire, 8>,
};
// Burning gas gathered into a few lights for everything around it.
struct Fire {
    // xyz = centre, w = radius of the glowing gas
    center: vec4f,
    // rgb = brightness at its surface, w = how far it carries
    light: vec4f,
};
struct Body {
    // xyz = centre, w = major radius of a torus, 0 for an ellipsoid
    center: vec4f,
    // x = horizontal radius, y = vertical radius, z = optical depth per unit, w = heat
    shape: vec4f,
    // rgb = albedo, w = 0 solid billows .. 1 torn wisps, 2 smooth vapour
    tint: vec4f,
    // x = angle rolled around the torus tube, y = share of noise carried along
    // zw = reciprocal radius and height, shared by all ray samples
    motion: vec4f,
    // A length of trail: xyz = unit axis, w = half length. w = 0 otherwise.
    axis: vec4f,
};

@group(0) @binding(0) var<uniform> gas: Gas;
@group(0) @binding(1) var<storage, read> bodies: array<Body>;
// Two words naming the nonempty ones, then two 1024-bit masks per tile (view, shadow).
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
// Where the view ray enters and leaves each of them, how squarely it hits,
// and the share of the body that is marched, not veiled.
var<private> active_span: array<vec4f, MAX_ACTIVE>;
var<private> active_count: u32;

// x = closeness to the axis of a trail, y = share this length has of the
// joint with its neighbour, where one fades out as the other fades in.
fn tube(b: Body, q: vec3f) -> vec2f {
    let s = dot(q, b.axis.xyz);
    let across = q - b.axis.xyz * s;
    let blend = min(b.shape.x, b.axis.w);
    return vec2f(
        max(0., 1. - dot(across, across) * b.motion.z * b.motion.z),
        saturate(0.5 + 0.5 * (b.axis.w - abs(s)) / blend),
    );
}

// Where a ray crosses a trail: enter, leave, and how squarely it hits.
fn tube_span(b: Body, eye: vec3f, ray: vec3f) -> vec3f {
    let o = eye - b.center.xyz;
    let on = dot(o, b.axis.xyz);
    let dn = dot(ray, b.axis.xyz);
    let op = (o - b.axis.xyz * on) * b.motion.z;
    let dp = (ray - b.axis.xyz * dn) * b.motion.z;
    let dd = max(dot(dp, dp), 1e-7);
    let h = dot(op, dp);
    let disc = h * h - dd * (dot(op, op) - 1.);
    if disc <= 0. { return vec3f(0.); }
    let root = sqrt(disc);
    var span = vec2f(-h - root, root - h) / dd;
    let cap = b.axis.w + min(b.shape.x, b.axis.w);
    let slope = select(dn, 1e-6, abs(dn) < 1e-6);
    let ends = (vec2f(-cap, cap) - on) / slope;
    span = vec2f(max(span.x, min(ends.x, ends.y)), min(span.y, max(ends.x, ends.y)));
    return vec3f(span, disc / dd);
}

// Ordinary puffs only need a squared distance. Only a rolling ring
// needs the distance to its axis.
fn falloff(b: Body, p: vec3f) -> f32 {
    let q = p - b.center.xyz;
    if b.axis.w > 0. {
        let t = tube(b, q);
        // Two lengths meet with weights whose cubes add up to one, the
        // measure the field uses for depth, so a joint never pinches.
        return t.x * pow(t.y, 0.3333);
    }
    if b.center.w == 0. {
        let local = q * b.motion.zzw;
        return max(0., 1. - dot(local, local));
    }
    let local = vec2f(length(q.xy) - b.center.w, q.z) * b.motion.zw;
    return max(0., 1. - dot(local, local));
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
    // 1 deep inside the gas, 0 at its skin.
    core: f32,
    // -1 at the underside of the gas, 1 at its top.
    rise: f32,
    // 1 for heavy vapour that lies in banks, 0 for smoke.
    vapour: f32,
    // Where this sample sits in the noise.
    at: vec3f,
    // Next body along the ray, for skipping clear air.
    next: f32,
};

// How far a puff is too small for the common grain. A gun's breath or a
// spark's smoke needs folds of its own size or it shows as a plain ball.
fn tiny(size: f32) -> f32 { return 1. - smoothstep(3.5, 9., size); }

fn lobes(at: vec3f, grain: f32, size: f32) -> vec2f {
    let broad = textureSampleLevel(noise_map, noise_sampler, at / 104., 0.);
    let fine = textureSampleLevel(noise_map, noise_sampler, at / 33. + broad.g * 0.10, 1.);
    var small = fine.r * 0.66 + fine.g * 0.34;
    let less = tiny(size);
    if less > 0. {
        let own = textureSampleLevel(noise_map, noise_sampler, at / 12.5 + fine.g * 0.08, 0.);
        small = mix(small, own.r * 0.72 + fine.r * 0.28, less);
    }
    let large = broad.r * 0.58 + broad.g * 0.24 + fine.r * 0.18;
    return vec2f(smoothstep(0.20, 0.80, mix(small, large, grain)), fine.b);
}

// The same lobes from the scale that matters most, for shading only.
fn main_lobe(at: vec3f, grain: f32, size: f32) -> f32 {
    let big = grain > 0.5;
    let own = size < 5.;
    let n = textureSampleLevel(noise_map, noise_sampler, at / select(select(33., 12.5, own), 104., big), 1.);
    return smoothstep(0.20, 0.80, n.r * 0.64 + n.g * 0.36);
}

// Between two depth crossings the same bodies contribute. Preserve the
// original summation order. Refinement may step backwards, even past the
// last entry plane, so the cached interval has a lower bound too.
struct Interval {
    lo: f32,
    hi: f32,
    next: f32,
    bits: vec2u,
};

fn interval_at(t: f32) -> Interval {
    var run = Interval(t, 1e6, 1e6, vec2u(0u));
    for (var i = 0u; i < active_count; i++) {
        let span = active_span[i];
        if t < span.x {
            run.next = min(run.next, span.x);
        } else if t <= span.y {
            run.hi = min(run.hi, span.y);
            run.bits[i >> 5u] |= 1u << (i & 31u);
        }
    }
    run.hi = min(run.hi, run.next);
    return run;
}

fn sample_gas(p: vec3f, t: f32, run: Interval) -> Sample {
    var s: Sample;
    s.next = 1e6;
    var torn = 0.;
    var solid = 0.;
    var blaze = 0.;
    var mass = 0.;
    var lead = 0.;
    var carry = vec3f(0.);
    var bits = run.bits;
    let grouped = active_count >= 8u;
    if grouped { s.next = run.next; }
    for (var lane = 0u; lane < active_count; lane++) {
        var k = lane;
        if grouped {
            if (bits.x | bits.y) == 0u { break; }
            let word = select(0u, 1u, bits.x == 0u);
            k = word * 32u + countTrailingZeros(bits[word]);
            bits[word] &= bits[word] - 1u;
        }
        let span = active_span[k];
        if !grouped {
            if t < span.x { s.next = min(s.next, span.x); continue; }
            if t > span.y { continue; }
        }
        let b = bodies[active_bodies[k]];
        let w = falloff(b, p) * span.w;
        if w <= 0. { continue; }
        s.fill += w;
        // Matter decides, not volume: a wisp of steam around a fireball must
        // not water down its heat, its colour or its folds.
        let m = w * b.shape.z;
        mass += m;
        // Detail follows the heavier body, so two moving clouds meet cleanly.
        let grip = m * m * m;
        lead += grip;
        solid += m * w * w;
        s.sigma += m * b.shape.z;
        s.heat += m * b.shape.w;
        // The light of a new sun outshines whatever cooler gas is mixed in.
        blaze = max(blaze, b.shape.w * smoothstep(0., 0.02, w));
        s.tint += m * b.tint.rgb;
        torn += m * b.tint.w;
        s.size += m * min(b.shape.x, b.shape.y);
        let q = p - b.center.xyz;
        s.rise += m * ((q.z - b.axis.z * dot(q, b.axis.xyz)) * b.motion.w);
        if b.center.w > 0. {
            let across = length(q.xy);
            let offset = vec2f(across - b.center.w, q.z);
            // Undo the roll: the inner wall climbs, the rim falls.
            let c = cos(b.motion.x);
            let n = sin(b.motion.x);
            let rolled = vec2f(c * offset.x - n * offset.y, n * offset.x + c * offset.y);
            let move_by = rolled - offset;
            carry += grip * (vec3f(q.xy / max(across, 0.001) * move_by.x, move_by.y) - b.center.xyz * b.motion.y);
        } else {
            carry -= grip * b.center.xyz * b.motion.y;
        }
    }
    if s.fill <= 0.01 { return s; }
    let inv = 1. / max(mass, 1e-6);
    s.sigma *= inv; s.heat *= inv; if blaze > 1. { s.heat = max(s.heat, blaze); } s.tint *= inv; torn *= inv; s.size *= inv; s.rise *= inv;
    // Heavy vapour does not climb like smoke. It creeps, and its folds turn
    // over in place.
    let vapour = saturate(torn - 1.);
    s.vapour = vapour;
    torn = min(torn, 1.);
    let grain = max(smoothstep(9., 30., s.size), 0.45 * vapour);
    var at = p + carry / max(lead, 1e-12) - gas.eye.w * mix(vec3f(0., 0., 4.), vec3f(2.2, 1.5, 1.4), vapour);
    if vapour > 0. {
        // Draw the folds out into curls, or a bank looks like cotton wool.
        let swirl = textureSampleLevel(noise_map, noise_sampler, p / 88. + vec3f(0., 0., gas.eye.w * 0.012), 0.);
        at += vapour * (vec3f(swirl.r, swirl.g, swirl.r + swirl.g - 0.5) - 0.5) * vec3f(36., 36., 15.);
    }
    s.at = at;
    let shape = lobes(at, grain, s.size);
    s.lobe = shape.x;
    // Bite the creases out of the smooth body. Its middle stays solid.
    let bite = (1. - s.lobe) * mix(0.70, 0.94, torn) + shape.y * torn * 0.16;
    let core = pow(solid / max(s.sigma, 1e-6), 0.3333);
    s.core = saturate(core);
    // Thin out toward the rim, so a lone lobe never pops in at full weight.
    s.density = smoothstep(0., mix(mix(0.10, 0.40, torn), 0.55, vapour), core - bite) * smoothstep(0., 0.38, core);
    // Thin vapour is bright and yellow, a deep bank of it dark and green.
    s.tint *= mix(vec3f(1.), mix(vec3f(1.30, 1.18, 0.88), vec3f(0.56, 0.72, 0.50), smoothstep(0.15, 0.95, core * (0.55 + 0.6 * s.density))), vapour);
    if s.density > 0.003 {
        let toward = main_lobe(at + gas.sun.xyz * mix(min(2.6, 0.5 * s.size), 7.5, grain), grain, s.size);
        let edge = mix(0.6, 0.38, vapour);
        s.facing = smoothstep(-edge, edge, s.lobe - toward);
    }
    return s;
}

// Sun and fire look through the very same bodies. Share the traversal
// and the grazing factor, retaining both independent shadow samples.
fn haze(sun: vec3f, fire: vec3f, lit: bool) -> vec2f {
    var sum = vec2f(0.);
    for (var i = 0u; i < active_count; i++) {
        let b = bodies[active_bodies[i]];
        let sigma = b.shape.z * active_span[i].z;
        sum.x += falloff(b, sun) * sigma;
        if lit { sum.y += falloff(b, fire) * sigma; }
    }
    return sum;
}

fn flame(t: f32) -> vec3f {
    let ember = mix(vec3f(0.30, 0.03, 0.005), vec3f(1.02, 0.25, 0.03), smoothstep(0.02, 0.36, t));
    let fire = mix(ember, vec3f(1.16, 0.62, 0.15), smoothstep(0.30, 0.66, t));
    let hot = mix(fire, vec3f(1.28, 1.08, 0.74), smoothstep(0.64, 1., t));
    return mix(hot, vec3f(1.9, 1.86, 1.78), smoothstep(1.1, 1.9, t));
}

// Firelight arriving at a point: xyz = direction weighted by brightness.
struct Glow { rgb: vec3f, toward: vec3f };
fn firelight(p: vec3f) -> Glow {
    var g = Glow(vec3f(0.), vec3f(0.));
    for (var i = 0u; i < u32(gas.size.w); i++) {
        let f = gas.fires[i];
        let to = f.center.xyz - p;
        let d2 = dot(to, to);
        let edge = max(0., 1. - d2 / (f.light.w * f.light.w));
        if edge <= 0. { continue; }
        let r2 = f.center.w * f.center.w;
        let e = edge * edge * r2 / (d2 + 0.45 * r2);
        g.rgb += f.light.rgb * e;
        g.toward += to * (e * f.light.r / sqrt(d2 + 1.));
    }
    return g;
}

// Many fires at once warm a cloud, they do not bleach it: each one adds less
// than the last, and what is already bright has little room left.
fn warmed(unlit: vec3f, added: vec3f) -> vec3f {
    let peak = max(added.r, max(added.g, 0.0001));
    let room = 1. - 0.65 * saturate(max(unlit.r, unlit.g));
    return unlit + added * (0.85 * (1. - exp(-peak / 0.85)) / peak * room);
}

// Air between the eye and `far` lit by each fire. A point light in thin haze
// has a closed-form integral, so the halo costs no march.
fn halo(eye: vec3f, ray: vec3f, far: f32, front: f32, clear: f32) -> vec3f {
    var sum = vec3f(0.);
    for (var i = 0u; i < u32(gas.size.w); i++) {
        let f = gas.fires[i];
        let to = f.center.xyz - eye;
        let along = dot(to, ray);
        let miss = max(0., dot(to, to) - along * along);
        let edge = max(0., 1. - miss / (f.light.w * f.light.w));
        if edge <= 0. { continue; }
        let h = sqrt(miss + 0.30 * f.center.w * f.center.w);
        var end = atan((far - along) / h);
        if front < far && clear < 1. {
            end = mix(atan((front - along) / h), end, clear);
        }
        let arc = end + atan(along / h);
        sum += f.light.rgb * (edge * edge * arc * f.center.w / h);
    }
    return sum;
}

fn dither(p: vec2f) -> f32 {
    return fract(52.9829189 * fract(dot(p, vec2f(0.06711056, 0.00583715))));
}

// Light scatters round smoke, so its shadow melts away the further it falls.
// Without this a tall column draws one long dark ribbon with straight edges.
fn melted(fall: f32) -> f32 {
    let far = fall / 110.;
    return 1. / (1. + far * far);
}

// How the gas lights the surface behind this pixel: w is the sunlight left
// after every body above it, rgb is firelight. A chord through an ellipsoid
// has a closed form, so neither needs a ray of its own.
fn cast_light(p: vec3f, n: vec3f, ray: vec3f, tile: u32) -> vec4f {
    var depth = 0.;
    // How far the shade has fallen, weighed by what cast it.
    var fallen = 0.;
    var words = tiles[tile * 66u + 1u];
    while words != 0u {
        let word = countTrailingZeros(words);
        words &= words - 1u;
        var bits = tiles[tile * 66u + 34u + word];
        while bits != 0u {
            let b = bodies[word * 32u + countTrailingZeros(bits)];
            bits &= bits - 1u;
            if b.axis.w > 0. {
                let span = tube_span(b, p, gas.sun.xyz);
                if span.y <= 0. || span.y <= span.x { continue; }
                let at = max(0., 0.5 * (span.x + span.y));
                let t = tube(b, p + gas.sun.xyz * at - b.center.xyz);
                let thick = b.shape.z * t.x * t.y * 0.67 * (span.y - max(span.x, 0.));
                depth += thick;
                fallen += thick * at;
                continue;
            }
            let r = vec3f(vec2f(b.shape.x + b.center.w), b.shape.y);
            let o = (p - b.center.xyz) / r;
            let d = gas.sun.xyz / r;
            let dd = dot(d, d);
            let t = max(0., -dot(o, d) / dd);
            let near = o + d * t;
            let open = 1. - dot(near, near);
            if open <= 0. { continue; }
            let thick = b.shape.z * open * sqrt(open) / sqrt(dd) * smoothstep(0., 0.35, t * sqrt(dd));
            depth += thick;
            fallen += thick * t;
        }
    }
    let g = firelight(p + n);
    let level = length(g.toward);
    var lit = vec3f(0.);
    if level > 0.002 {
        let facing = 0.30 + 0.70 * saturate(dot(n, g.toward) / level);
        lit = g.rgb * facing * 0.42;
        // Smooth faces mirror the fire at a shallow angle. One bounce, and the
        // reflected ray only has to pass near a glowing ball to pick it up.
        let gloss = pow(1. - saturate(-dot(n, ray)), 3.);
        lit += gloss * 0.10 * halo(p + n, reflect(ray, n), 1e5, 1e5, 1.);
    }
    // Roll off softly, so stacked fires never burn out to a flat disc.
    let peak = max(lit.r, 0.0001);
    return vec4f(lit * ((1. - exp(-1.25 * peak)) / peak), 1. - (1. - exp(-0.8 * depth)) * melted(fallen / max(depth, 1e-4)));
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
    // One lookup replaces a march through anything thin: ground haze, old
    // dust and the soft rims of thicker puffs.
    var veil = 0.;
    var veil_tint = vec3f(0.);
    var veil_t = 0.;
    // Where thick gas starts, to put the veil on the right side of it.
    var hit_t = 1e6;
    var words = tiles[tile * 66u];
    while words != 0u {
        let word = countTrailingZeros(words);
        words &= words - 1u;
        var bits = tiles[tile * 66u + 2u + word];
        while bits != 0u {
            let id = word * 32u + countTrailingZeros(bits);
            bits &= bits - 1u;
            let b = bodies[id];
            var span: vec3f;
            if b.axis.w > 0. {
                span = tube_span(b, eye, ray);
            } else {
                let r = vec3f(vec2f(b.shape.x + b.center.w), b.shape.y);
                let o = (eye - b.center.xyz) / r;
                let d = ray / r;
                let dd = dot(d, d);
                let half_b = dot(o, d);
                let disc = half_b * half_b - dd * (dot(o, o) - 1.);
                if disc <= 0. { continue; }
                let root = sqrt(disc);
                span = vec3f((-half_b - root) / dd, (root - half_b) / dd, disc / dd);
            }
            let t0 = max(0., span.x);
            let t1 = min(reach, span.y);
            if t1 <= t0 { continue; }
            // Bodies cross over between the two as they thin out.
            // Banks of vapour keep their depth until they are nearly gone.
            let through = b.shape.z * (t1 - t0);
            let solid = max(select(smoothstep(0.45, 1.1, through) * (1. - smoothstep(0.86, 0.93, b.tint.w)),
                smoothstep(0.25, 0.7, through), b.tint.w > 1.), smoothstep(0.01, 0.03, b.shape.w));
            // A crowded ray veils what it has no room to march, or that gas
            // would come and go with the order of the list.
            let share = select(1. - solid, 1., active_count == MAX_ACTIVE);
            if share > 0. {
                let mid = 0.5 * (t0 + t1);
                let q = eye + ray * mid - b.center.xyz;
                var open: f32;
                if b.axis.w > 0. {
                    let t = tube(b, q);
                    open = t.x * t.y;
                } else {
                    let e = q / vec3f(vec2f(b.shape.x + b.center.w), b.shape.y);
                    open = max(0., 1. - dot(e, e));
                }
                let n = main_lobe(eye + ray * mid - vec3f(0., 0., gas.eye.w * 2.), 0., min(b.shape.x, b.shape.y));
                let tau = share * b.shape.z * open * (t1 - t0) * 0.67 * smoothstep(0.10, 0.85, n + 0.35 * open);
                veil += tau;
                veil_tint += tau * b.tint.rgb;
                veil_t += tau * mid;
                if solid <= 0.02 { continue; }
            }
            if active_count == MAX_ACTIVE { continue; }
            near_t = min(near_t, t0);
            far_t = max(far_t, t1);
            finest = min(finest, min(b.shape.x, b.shape.y));
            active_bodies[active_count] = id;
            active_span[active_count] = vec4f(t0, t1, smoothstep(0., 0.45, span.z), solid);
            active_count++;
        }
    }

    var light = vec3f(0.);
    var clear = 1.;
    let lit_by_fire = gas.size.w > 0.;
    let night = gas.sun.w;
    let sun_light = mix(vec3f(1.12, 1.02, 0.86), vec3f(0.33, 0.39, 0.54), night);
    let sky_light = mix(vec3f(0.42, 0.50, 0.60), vec3f(0.17, 0.20, 0.29), night);
    let ground_light = mix(vec3f(0.30, 0.26, 0.20), vec3f(0.09, 0.09, 0.12), night);
    if active_count > 0u && far_t > near_t {
        let span = far_t - near_t;
        let toward = dot(ray, gas.sun.xyz);
        // Bright rims when the sun is behind the smoke.
        let rim = 0.80 + 0.60 * pow(saturate(0.5 + 0.5 * toward), 4.);
        let offset = 0.15 + 0.7 * dither(pos.xy);
        // Stride by the size of the gas at hand, not by the length of the ray.
        // A pile of many bodies hides its own detail, so longer strides do.
        let pace = 0.28 * (1. + 0.05 * f32(max(active_count, 6u) - 6u));
        var stride = clamp(finest * pace, span / 50., span / 6.);
        var t = near_t + stride * offset;
        var close = 0;
        var taken = stride;
        var run: Interval;
        var optical = vec2f(0.);
        for (var i = 0; i < 32 && t < far_t; i++) {
            let p = eye + ray * t;
            if active_count >= 8u && (t < run.lo || t >= run.hi) {
                run = interval_at(t);
            }
            let s = sample_gas(p, t, run);
            // Hurry as steps run out, so no ray ends inside a cloud.
            if s.fill > 0.01 { stride = clamp(s.size * pace * (1. + 0.6 * s.vapour), span / 50., span / 6.) * (1. + 0.05 * f32(i)); }
            // Dust in front of a fireball must not use up the ray before it gets
            // there. Whatever is left of the way is always within reach.
            let least = 0.6 * (far_t - t) / f32(32 - i);
            stride = max(stride, least);
            let fine = max(stride * 0.36, 0.5 * least);
            if s.density <= 0.003 {
                let gap = s.fill <= 0.;
                taken = select(stride, fine, close > 0);
                t = select(t + taken, max(t + fine, s.next + fine * offset), gap);
                taken = select(taken, fine, gap);
                close = select(close - 1, 0, gap);
                continue;
            }
            // Only a dense surface earns fine steps. Thin gas has none to find.
            let firm = smoothstep(0.15, 0.7, s.sigma * stride) * (1. - 0.8 * s.vapour);
            if firm > 0.3 && clear > 0.5 && close == 0 && taken > 2. * fine {
                // Came in on a long step: go back and find the surface precisely.
                t = max(near_t, t - taken) + fine * offset;
                taken = fine;
                close = 5;
                continue;
            }
            close = select(close - 1, 4, firm > 0.3);
            hit_t = min(hit_t, t);
            // Hidden depths need less precision.
            let step = mix(stride, fine, smoothstep(0.1, 0.8, clear) * select(firm, 1., close > 0));
            t += step;
            taken = step;

            // Light through the gas toward the sun, from one smooth tap.
            let h = max(s.size * 0.42, 2.);
            var g: Glow;
            if lit_by_fire && s.heat < 0.6 && clear > 0.08 { g = firelight(p); }
            let level = length(g.toward);
            let way = g.toward / max(level, 0.004);
            // Lobes facing out cool to soot first. Fire shows in the folds.
            // Air feeds the underside and the heart. The crown and skin cool first.
            let fold = 1. - s.lobe;
            let temp = s.heat * 1.24 - 0.50 + (0.56 + 0.55 * s.heat) * (fold - 0.38) * (1.25 - 0.6 * s.heat)
                + s.heat * (0.34 * (s.core - 0.42) - 0.20 * s.rise);
            let burning = select(0., smoothstep(-0.04, 0.30, temp), s.heat > 0.004);
            // Asking every body for its shade is the dearest part of a step.
            // Flame outshines the answer.
            if burning < 0.96 {
                optical = haze(p + gas.sun.xyz * h * 1.4, p + way * h * 1.2, level > 0.004);
            }
            let tau = 1.45 * h * optical.x;
            // Multiple scattering keeps thick gas from going black.
            let direct = max(exp(-tau), 0.34 * exp(-0.18 * tau)) * mix(mix(0.30, 0.12, s.vapour), mix(1.30, 1.72, s.vapour), s.facing);
            let crease = mix(mix(0.46, 0.30, s.vapour), 1.06, s.lobe);
            let ambient = mix(ground_light, sky_light, saturate(0.62 + 0.5 * s.rise));
            // Vapour is clearer than soot: light comes through and picks up its colour.
            var glow = s.tint * (sun_light * direct * rim + ambient * crease) * (1. + 0.30 * s.vapour);
            // It shines a little by itself, most of all down in its folds.
            glow += s.vapour * s.tint * s.tint * (0.07 + 0.30 * (1. - s.lobe)) * (0.8 - 0.4 * s.rise);
            if s.heat > 0.004 {
                // Burning folds still have form: they shine brighter where they bulge.
                let relief = mix(0.70, 1.16, s.lobe) * mix(0.90, 1.08, s.facing);
                let fresh = smoothstep(0.55, 0.95, s.heat);
                // Fresh soot is nearly black beside the flame and pales as it cools.
                let charred = smoothstep(-0.55, -0.02, temp) * smoothstep(0.10, 0.55, s.heat);
                glow = mix(glow * mix(mix(1., 0.62, saturate(s.heat * 3.)), 0.27, charred),
                    flame(max(temp * 1.12, 0.)) * mix(relief, 1., fresh), burning);
                // Fire inside lights the soot around it.
                glow += vec3f(0.36, 0.11, 0.015) * s.heat * (0.3 + fold) * (1. - burning);
            }
            if level > 0.004 {
                let grain = smoothstep(9., 30., s.size);
                let nearer = main_lobe(s.at + way * mix(min(2.6, 0.5 * s.size), 7.5, grain), grain, s.size);
                let side = smoothstep(-0.6, 0.6, s.lobe - nearer);
                let reachable = max(exp(-0.9 * h * optical.y), 0.22);
                glow = warmed(glow, (0.10 + 0.90 * s.tint) * g.rgb * (reachable * mix(0.22, 1.35, side) * (1. - s.heat / 0.6)));
            }
            // However deep the poison, whoever stands in it can be made out.
            let hides = mix(1., smoothstep(0.42, 0.85, clear), s.vapour);
            let absorb = (1. - exp(-s.sigma * s.density * step)) * hides;
            light += clear * absorb * glow;
            clear *= 1. - absorb;
            if clear < 0.04 { clear = 0.; break; }
        }
    }

    if veil > 0.002 {
        let absorb = 1. - exp(-veil);
        var fall = sun_light * 0.55 + sky_light * 0.6;
        if lit_by_fire { fall = warmed(fall, 0.8 * firelight(eye + ray * (veil_t / veil)).rgb); }
        let glow = absorb * veil_tint / veil * fall;
        let ahead = smoothstep(-20., 20., hit_t - veil_t / veil);
        light = mix(light + clear * glow, glow + (1. - absorb) * light, ahead);
        clear *= 1. - absorb;
    }

    // The cloud darkens the ground it floats over. Sky pixels have no ground.
    // and its fire lights what faces it.
    var shade = 1.;
    if depth < 1. && clear > 0.01 {
        let thrown = cast_light(surface, normal, ray, tile);
        shade = mix(1., mix(0.44, 0.75, night), 1. - thrown.w);
        // Thin smoke lets warm light through, so shadow edges glow a little.
        let warm = thrown.w * (1. - thrown.w) * (1. - night) * vec3f(0.16, 0.085, 0.02);
        light += clear * (thrown.rgb * mix(0.80, 0.95, night) + warm);
    }
    if lit_by_fire {
        let air = mix(0.030, 0.055, night);
        light += air * halo(eye, ray, reach, hit_t, clear);
    }
    let cover = 1. - clear * shade;
    if cover + light.r <= 0.002 { discard; }
    return vec4f(light, cover);
}
