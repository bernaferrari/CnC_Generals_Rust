// Our own trees and the leaves they lose. World Y is up here; growth and the
// instance records are Z up, as in the simulation.
@group(0) @binding(0) var<uniform> camera: Camera;
@group(1) @binding(0) var leaf_sheet: texture_2d_array<f32>;
@group(1) @binding(1) var leaf_sampler: sampler;
@group(2) @binding(0) var shroud_texture: texture_2d<f32>;
@group(2) @binding(1) var shroud_sampler: sampler;
@group(2) @binding(2) var<uniform> shroud: ShroudParams;

struct Air {
    sun: vec4f,
    ambient: vec4f,
    diffuse: vec4f,
    sway: array<vec4f, 10>,
}
@group(3) @binding(0) var<uniform> air: Air;

struct Leaf {
    @location(0) at: vec3f,
    @location(1) flex: f32,
    @location(2) normal: vec3f,
    @location(3) hold: f32,
    @location(4) corner_uv: vec4f,
    @location(5) look: vec4f, // layer, open, phase, hue
}

struct Stem {
    @location(6) root_height: vec4f,
    @location(7) lean: vec4f,
    @location(8) reach_yaw_bend: vec4f,
    @location(9) torn_scorch: vec4f,
    @location(10) tint_charred: vec4f,
    @location(11) bark_lost: vec4f,
    @location(12) state: vec4f, // snow, burning, sway, down
    @location(13) ash: vec4f, // way it blows, share gone
}

struct Shown {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
    @location(1) @interpolate(flat) layer: i32,
    @location(2) light: vec3f,
    @location(3) tint: vec3f,
    @location(4) ground: vec2f,
    // hold (negative is wood), loss, charred, burning
    @location(5) state: vec4f,
    // brightness of the leaf face, light through it, snow, hue
    @location(6) look: vec4f,
    // is it ash, share of this flake gone, glow
    @location(7) ash: vec3f,
}

fn turned(q: vec4f, v: vec3f) -> vec3f {
    return v + 2. * cross(q.xyz, cross(q.xyz, v) + q.w * v);
}

fn hash(p: vec2f) -> f32 {
    return fract(sin(dot(p, vec2f(12.9898, 78.233))) * 43758.5453);
}

fn daylight(shade: f32, open: f32, up: f32) -> vec3f {
    let sky = air.ambient.rgb * (0.80 + 0.45 * up) * (0.45 + 0.55 * open);
    let lit = painted_sun(min(sky + air.diffuse.rgb * shade * mix(0.35, 1., open), vec3f(1.15)));
    return select(lit, lit * vec3f(0.99, 1.10, 1.24), (u32(camera.position.w) & 16u) != 0u);
}

@vertex
fn vs_tree(leaf: Leaf, stem: Stem) -> Shown {
    var out: Shown;
    let root = stem.root_height.xyz;
    let height = stem.root_height.w;
    let reach = stem.reach_yaw_bend.x;
    let wood = leaf.hold < 0.;
    let stump = leaf.hold < -1.5;
    let up = turned(stem.lean, vec3f(0., 0., 1.));
    let yaw = vec2f(cos(stem.reach_yaw_bend.y), sin(stem.reach_yaw_bend.y));
    var p = leaf.at * vec3f(reach, reach, height);
    var n = leaf.normal;
    p = vec3f(p.x * yaw.x - p.y * yaw.y, p.x * yaw.y + p.y * yaw.x, p.z);
    n = vec3f(n.x * yaw.x - n.y * yaw.y, n.x * yaw.y + n.y * yaw.x, n.z);

    // The side toward the blast or the fire suffers first.
    let face = p.xy / max(length(p.xy), 0.01);
    let fire = stem.torn_scorch.zw;
    let shade = saturate((length(fire) - dot(face, fire)) * 0.5);
    let lost = stem.bark_lost.w;
    let ashen = step(1e-5, stem.ash.z);
    let charred = mix(stem.tint_charred.w * (1. - shade * (1. - lost)), 1., ashen);
    let torn = max(dot(face, stem.torn_scorch.xy), 0.) * 1.15 + length(stem.torn_scorch.xy) * 0.12;
    let loss = saturate(lost * 1.04 + torn);
    let gone = select(smoothstep(leaf.hold * 0.88 - 0.10, leaf.hold * 0.88 + 0.12, loss), 0., wood);

    let along = saturate(leaf.at.z);
    var contact = 0.;
    if (stump) {
        // Splinters show once the trunk above them has gone over.
        p *= smoothstep(0.999, 0.94, up.z);
    } else {
        let shift = stem.reach_yaw_bend.zw * (along * (0.35 + 0.65 * along) * max(p.z, 0.));
        p += vec3f(shift, -dot(shift, shift) / max(2. * p.z, 0.1));
        // A broken trunk hangs together by its longest fibres.
        p = turned(stem.lean, p);
        n = turned(stem.lean, n);
        contact = smoothstep(0., 1., 1. - max(up.z, 0.) / 0.6);
        if (contact > 0.) {
            let lie = normalize(up.xy + vec2f(1e-5));
            let across = dot(p.xy, vec2f(-lie.y, lie.x));
            if (wood) {
                p.z = max(p.z, 0.) + contact * reach * 0.045;
            } else {
                // Boughs under the trunk splay out over the ground.
                let rest = reach * (0.05 + 0.10 * leaf.look.z);
                let sunk = max(rest - p.z, 0.) * contact;
                p.z = p.z + sunk - contact * max(p.z - rest, 0.) * 0.30;
                p += vec3f(vec2f(-lie.y, lie.x) * (sign(across) * sunk * 0.55), 0.);
            }
        }
    }

    // Ash stands as the tree did. A gust takes the near side and the top first.
    let blown = saturate((stem.ash.z - 0.25) / 0.75);
    let when = 0.34 * leaf.look.z + 0.22 * (0.5 + 0.5 * dot(face, stem.ash.xy)) + 0.16 * (1. - along);
    var adrift = select(0., saturate((blown - when) / 0.30), blown > 0.);
    if (ashen > 0. && blown > 0.) {
        if (wood) {
            // The trunk crumbles down to what the ground still holds.
            adrift = blown;
            let cut = height * mix(1.05, 0.07 + 0.05 * fract(root.x * 0.37), smoothstep(0.10, 0.75, blown));
            if (p.z > cut) { p = vec3f(p.xy * 0.12, cut); }
        } else {
            let far = adrift * (0.6 + 0.8 * leaf.look.w);
            p += vec3f(stem.ash.xy * (height * 1.5 * far * far + height * 0.35 * far), height * 0.28 * sin(far * 2.6) * leaf.look.z);
        }
    }
    let glowing = ashen * (saturate(1. - stem.ash.z / 0.055) + 0.55 * smoothstep(0., 0.15, adrift) * (1. - smoothstep(0.3, 0.8, adrift)));

    var at = (root + p).xzy;
    var normal = n.xzy;
    let mode = u32(camera.position.w);
    let above = max(p.z, 0.);
    let free = (1. - contact) * select(1., 0., stump);
    var flutter = 0.;
    var flash = vec3f(0.);
    if ((mode & 8u) != 0u) {
        let sway = air.sway[clamp(u32(stem.state.z), 1u, 10u) - 1u].xzy;
        let phase = foliage_phase(root.xy);
        let gust = foliage_gust(phase, along);
        let breeze = saturate(length(sway) * 9.);
        at += free * above * sway * (0.75 + 0.35 * gust) * along;
        flutter = sin(camera.time * (4.4 + 2.2 * leaf.look.z) + leaf.look.z * 40. + phase * 3.) * (0.25 + breeze);
        let flow = surface_flow(at, at, 0.38);
        let response = flow / (1. + 0.55 * flow.z);
        let flex = free * along * above;
        at += vec3f(response.x, -0.42 * response.z, response.y) * (0.115 * flex);
        flutter += sin(camera.time * 31. + leaf.look.z * 90.) * min(length(flow) * 0.9, 1.6);
        if (!wood) {
            // Every bough moves about its own joint.
            at += vec3f(0.35, 1., 0.35) * (flutter * leaf.flex * reach * 0.016 * (1. - 0.7 * contact));
        }
    }
    var mask = surface_mask(at);
    while (mask != 0u) {
        let i = countTrailingZeros(mask);
        mask &= mask - 1u;
        let pulse = camera.pulses.lights[i].center_inv_range.xzyw;
        let delta = (at - pulse.xyz) * pulse.w;
        let falloff = saturate(1. - dot(delta, delta));
        let toward = saturate(0.55 - 0.45 * dot(normal, normalize(delta + vec3f(1e-4))));
        flash += max(camera.pulses.lights[i].rgb.rgb, vec3f(0.)) * (falloff * falloff * toward);
    }

    // Clusters turn to face the eye. What burnt or tore away is gone.
    let right = vec3f(camera.view[0].x, camera.view[1].x, camera.view[2].x);
    let top = vec3f(camera.view[0].y, camera.view[1].y, camera.view[2].y);
    let eye = vec3f(camera.view[0].z, camera.view[1].z, camera.view[2].z);
    let spin = flutter * 0.10;
    let corner = vec2f(leaf.corner_uv.x - leaf.corner_uv.y * spin, leaf.corner_uv.y + leaf.corner_uv.x * spin);
    let size = reach * (1. - 0.75 * gone) * (1. + 0.9 * adrift * f32(!wood));
    at += (right * corner.x + top * corner.y) * size;
    if (contact > 0. && !wood) { at.y = max(at.y, root.z + 0.15); }
    // A bough is cut in the fragment stage: its ends rarely fail together.
    if ((gone > 0.995 || (adrift > 0.99 && !wood)) && any(leaf.corner_uv.xy != vec2f(0.))) { at = vec3f(0., -1e5, 0.); }

    let sun = normalize(air.sun.xyz).xzy;
    if (!wood) { normal = normalize(mix(normal, vec3f(normal.x * 0.4, 1., normal.z * 0.4), 0.7 * contact)); }
    let ndl = dot(normal, sun);
    let through = pow(saturate(-dot(eye, sun)), 3.) * 0.35;
    let shade_lit = select(saturate(ndl * 0.68 + 0.32) + through, saturate(ndl), wood);
    out.light = daylight(shade_lit, leaf.look.y, normal.y);
    out.light += max(vec3f(0.), 1.15 - out.light) * (0.85 * flash / (1. + flash));
    let tone = 0.90 + 0.20 * leaf.look.w;
    out.tint = select(stem.tint_charred.rgb * vec3f(tone * (0.92 + 0.16 * leaf.look.z), tone, tone), stem.bark_lost.rgb, wood);
    if (!wood) {
        // Frost takes the yellow out of the green. Cut boughs dry and go dull.
        let level = dot(out.tint, vec3f(0.30, 0.55, 0.15));
        out.tint = mix(out.tint, mix(vec3f(level), out.tint, 0.62) * vec3f(0.76, 0.84, 0.84), 0.85 * stem.state.x);
        out.tint = mix(out.tint, vec3f(1.12, 0.92, 0.62) * level, 0.62 * contact * (1. - 0.5 * stem.state.x));
    }
    out.clip = camera.view_proj * vec4f(at, 1.);
    out.uv = leaf.corner_uv.zw;
    out.layer = i32(leaf.look.x);
    out.ground = at.xz;
    out.state = vec4f(leaf.hold, loss, charred, stem.state.y);
    // What lies in the snow is half buried in it.
    let dusted = mix(smoothstep(-0.15, 0.55, normal.y), 0.55 + 0.45 * leaf.look.z, contact);
    out.look = vec4f(leaf.flex + 1.6 * contact * f32(!wood), along, stem.state.x * dusted * (1. - loss), leaf.look.w);
    out.ash = vec3f(ashen, adrift, glowing);
    return out;
}

fn embers(place: vec2f, damage: f32) -> vec3f {
    let grain = sin(dot(place, vec2f(41.3, 67.9)));
    let pulse = sin(camera.time * 6.8 + dot(place, vec2f(3.7, 5.1)));
    return vec3f(1., 0.25, 0.04) * (smoothstep(0.25, 0.98, grain + 0.2 * pulse) * (0.75 + 0.25 * pulse) * damage);
}

@fragment
fn fs_tree(in: Shown) -> @location(0) vec4f {
    let sheet = textureSample(leaf_sheet, leaf_sampler, in.uv, in.layer);
    let fog = sample_projected_shroud(shroud_texture, shroud_sampler, shroud, in.ground);
    let char_ = saturate(in.state.z);
    var color: vec3f;
    var glow = vec3f(0.);
    if (in.state.x < 0.) {
        // Bark in plates and rings; hue 1 is the pale wood inside.
        let ring = sin(in.uv.y * 210. + 2.4 * sin(in.uv.x * 25.1));
        let plate = sin(in.uv.x * 50.3 + 3. * sin(in.uv.y * 38.));
        var bark = in.tint * (0.84 + 0.12 * ring + 0.10 * plate);
        let pale = in.tint.g > 0.7;
        if (pale) { bark = mix(in.tint, vec3f(0.17, 0.15, 0.14), smoothstep(0.72, 0.9, sin(in.uv.y * 95. + 2. * sin(in.uv.x * 12.6)))); }
        let heart = smoothstep(0.55, 0.85, in.look.w);
        bark = mix(bark, vec3f(0.78, 0.60, 0.38) * (0.9 + 0.1 * ring), heart);
        color = mix(bark, vec3f(0.055, 0.050, 0.048) * (1. + 0.4 * plate), char_ * 0.95);
        glow = embers(in.uv * vec2f(4., 30.), char_) * in.state.w * 0.8;
        color = mix(color, vec3f(0.20, 0.19, 0.18) * (1. + 0.5 * plate), in.ash.x * 0.6);
    } else {
        let hot = smoothstep(in.state.x * 0.88 - 0.30, in.state.x * 0.88 + 0.05, in.state.y);
        let gone = smoothstep(in.state.x * 0.88 - 0.10, in.state.x * 0.88 + 0.12, in.state.y);
        // The flakes get finer as they thin out.
        if (in.ash.y > 0.) {
            let flake = min(hash(floor(in.uv * 22.)), hash(floor(in.uv * 57.) + 9.) + 0.25);
            if (flake < 0.30 + 1.1 * in.ash.y || sheet.a < 0.45) { discard; }
        }
        if (sheet.a < 0.45 + 0.35 * hot * select(0., 1. - in.ash.x, char_ > 0.02) + 0.6 * gone) { discard; }
        let face = sheet.r * 1.25;
        let hue = sheet.b - 0.5;
        let leaf = in.tint * (0.52 + 0.62 * face) * (1. + vec3f(0.22, 0.05, -0.12) * hue);
        // Sun through thin leaves turns them gold at the edge of the crown.
        color = leaf * mix(vec3f(0.96, 1., 1.03), vec3f(1.10, 1.05, 0.86), sheet.g * in.look.y);
        color = mix(color, vec3f(0.90, 0.93, 0.97) * (0.72 + 0.34 * face), in.look.z * smoothstep(0.52, 0.78, face * 0.72 + in.look.x * 0.12));
        let dry = vec3f(0.55, 0.33, 0.12) * (0.5 + 0.6 * face);
        let coal = vec3f(0.075, 0.062, 0.055) * (0.6 + 0.8 * face);
        color = mix(color, dry, smoothstep(0.04, 0.42, char_));
        color = mix(color, coal, smoothstep(0.30, 0.90, char_));
        glow = embers(in.uv * 14., char_ * hot) * in.state.w * 1.3;
        // Pale flakes over black, white hot for the first half second.
        color = mix(color, mix(vec3f(0.10, 0.095, 0.09), vec3f(0.46, 0.44, 0.42), face * 0.9), in.ash.x);
    }
    glow += vec3f(1.5, 0.62, 0.16) * (in.ash.z * (0.35 + 0.65 * smoothstep(0.35, 0.8, sheet.r)));
    return vec4f((color * in.light + glow) * fog, 1.);
}

struct Flurry {
    @location(0) at_born: vec4f,
    @location(1) speed_spread: vec4f,
    @location(2) tint_count: vec4f,
    @location(3) rest: vec4f, // ground, tall, size, seed
}

struct Loose {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
    @location(1) color: vec3f,
    @location(2) ground: vec2f,
}

// A leaf thrown off slows within a second, then rocks its way down and lies
// where it lands until it curls up. Nothing is stepped: age says it all.
@vertex
fn vs_loose(@builtin(vertex_index) vertex: u32, flurry: Flurry) -> Loose {
    var out: Loose;
    let i = f32(vertex / 6u);
    let seed = flurry.rest.w;
    let a = hash(vec2f(i, seed));
    let b = hash(vec2f(i + 17.3, seed * 1.7));
    let c = hash(vec2f(i + 41.9, seed * 2.3));
    let d = hash(vec2f(i + 71.1, seed * 3.1));
    let age = camera.time - flurry.at_born.w - c * 0.22;
    if (i >= flurry.tint_count.w || age < 0.) {
        out.clip = vec4f(0., 0., -1., 1.);
        return out;
    }
    let around = vec2f(cos(a * 6.2832), sin(a * 6.2832));
    let start = flurry.at_born.xyz + vec3f(around * (sqrt(b) * flurry.speed_spread.w), (d * 2. - 1.) * flurry.rest.y);
    let throw_ = flurry.speed_spread.xyz * (0.35 + 0.95 * c) + vec3f(around * (3. + 9. * d), 5. * b);
    let drag = 1.9 + b;
    let sink = 5.5 + 4.5 * d;
    let above = max(start.z - flurry.rest.x, 0.5) + throw_.z / drag;
    let landing = max(above / sink, 0.35);
    let t = min(age, landing);
    let slowed = (1. - exp(-drag * t)) / drag;
    let rock = sin(t * (3.1 + 2.4 * a) + d * 6.28);
    var p = start + throw_ * slowed;
    p.z -= sink * t;
    let wind = camera.foliage_wind.xy * camera.foliage_wind.z;
    let calm = smoothstep(0., 0.7, t);
    p += vec3f(wind * (22. * t) + around.yx * (rock * 1.5 * calm), abs(rock) * 0.6 * calm);
    p.z = max(p.z, flurry.rest.x + 0.12);
    let flying = 1. - smoothstep(landing - 0.15, landing, age);
    let turn = a * 6.28 + flying * age * (2. + 5. * b);
    let tip = flying * (0.9 * rock + 0.8 * sin(age * (5. + 3. * c)));
    let life = 1. - smoothstep(13. + 7. * d, 15. + 7. * d, age);
    var q = array<vec2f, 6>(vec2f(-1., -1.), vec2f(1., -1.), vec2f(1., 1.), vec2f(-1., -1.), vec2f(1., 1.), vec2f(-1., 1.))[vertex % 6u];
    out.uv = q;
    q *= vec2f(0.46, 1.) * (flurry.rest.z * (0.7 + 0.6 * b) * life);
    let x = vec3f(cos(turn), sin(turn), 0.);
    let y = vec3f(-sin(turn) * cos(tip), cos(turn) * cos(tip), sin(tip));
    p += x * q.x + y * q.y;
    let n = cross(x, y);
    let sun = normalize(air.sun.xyz);
    let light = daylight(0.35 + 0.65 * abs(dot(n, sun)), 1., 0.8);
    // Leaves on the ground dry out.
    let dry = smoothstep(landing + 2., landing + 12., age) * 0.45;
    out.color = mix(flurry.tint_count.rgb * (1.05 + 0.6 * c), vec3f(0.42, 0.30, 0.15), dry * step(flurry.tint_count.b, 0.6)) * light;
    out.clip = camera.view_proj * vec4f(p.xzy, 1.);
    out.ground = p.xy;
    return out;
}

@fragment
fn fs_loose(in: Loose) -> @location(0) vec4f {
    let fog = sample_projected_shroud(shroud_texture, shroud_sampler, shroud, in.ground);
    let half_ = 1. - in.uv.y * in.uv.y;
    if (abs(in.uv.x) > half_) { discard; }
    let rib = 0.82 + 0.30 * smoothstep(0., 0.5, abs(in.uv.x));
    return vec4f(in.color * (rib * fog), 1.);
}
