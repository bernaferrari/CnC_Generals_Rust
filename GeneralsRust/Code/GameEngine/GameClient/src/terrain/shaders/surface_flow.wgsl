// World Y is up. Positive sources blow down, negative sources displace
// material beside a moving hull. Keep this profile in sync with SurfaceAirflow.
// Clip the source-to-receiver segment to the building height first.
// Negative minor radius denotes a round footprint. As in Hull::hit,
// a source already inside its own footprint can blow outward.
fn sheltered(origin: vec3f, receiver: vec3f, slot: u32) -> bool {
    var mask = camera.wall_masks[slot / 4u][slot % 4u];
    let travel = receiver - origin;
    while (mask != 0u) {
        let i = countTrailingZeros(mask);
        mask &= mask - 1u;
        let wall = camera.walls[i][0];
        let start = origin - wall.xyz;
        let h = wall.w + 0.005;
        if (min(start.y, receiver.y - wall.y) >= h || max(start.y, receiver.y - wall.y) <= -h) {
            continue;
        }
        var lo = 0.;
        var hi = 1.;
        if (abs(travel.y) > 1e-6) {
            let range = (vec2f(-h, h) - start.y) / travel.y;
            lo = max(lo, min(range.x, range.y));
            hi = min(hi, max(range.x, range.y));
        }
        if (lo >= hi) { continue; }
        let shape = camera.walls[i][1];
        if (shape.w < 0.) {
            let r = shape.z + 0.005;
            if (lo == 0. && dot(start.xz, start.xz) < r*r) { continue; }
            let t = clamp(-dot(start.xz, travel.xz) / max(1e-9, dot(travel.xz, travel.xz)), lo, hi);
            let closest = start.xz + travel.xz * t;
            if (dot(closest, closest) < r*r) { return true; }
        } else {
            let side = vec2f(-shape.y, shape.x);
            let a = vec2f(dot(start.xz, shape.xy), dot(start.xz, side));
            let b = vec2f(dot(travel.xz, shape.xy), dot(travel.xz, side));
            let extent = shape.zw + 0.005;
            if (lo == 0. && all(abs(a) < extent)) { continue; }
            let parallel = abs(b) < vec2f(1e-6);
            if (any(parallel & (abs(a) >= extent))) { continue; }
            let velocity = select(b, vec2f(1.), parallel);
            let l = (-extent - a) / velocity;
            let r = (extent - a) / velocity;
            let near = select(min(l, r), vec2f(0.), parallel);
            let far = select(max(l, r), vec2f(1.), parallel);
            if (max(lo, max(near.x, near.y)) < min(hi, min(far.x, far.y))) { return true; }
        }
    }
    return false;
}

fn pressure_at(p: vec3f, receiver: vec3f, src: vec4f, age: f32, ceiling: f32, slot: u32) -> vec3f {
    if (src.w > 0. && src.y >= ceiling) { return vec3f(0.); }
    let radius = abs(src.w);
    let gap = src.y - p.y;
    let offset = (p.xz - src.xz) / (radius * (1.0 + 0.62 * age));
    let envelope = saturate(1.0 - dot(offset, offset));
    let rotor = saturate(gap / 8.0) * saturate(1.0 - 0.30 * gap / radius);
    let hull = saturate(1.0 - 1.8 * abs(gap) / radius);
    let power = select(hull, rotor, src.w > 0.0) * envelope * envelope;
    if (power <= 0. || sheltered(src.xyz, receiver, slot)) { return vec3f(0.); }
    return vec3f(offset * 3.0, 1.0) * power;
}

// Use the actual receiver position for cover. Wave distortion belongs
// to the pressure field and must never shift the edge of a stationary deck.
fn wind_ceiling(p: vec3f) -> f32 {
    let cell = pulse_cell(p.xz);
    var mask = camera.deck_cells[cell / 4u][cell % 4u];
    var ceiling = 1e30;
    while (mask != 0u) {
        let i = countTrailingZeros(mask);
        mask &= mask - 1u;
        let ab = camera.decks[i][0] - p.xzxz;
        let plane = camera.decks[i][2];
        let z = plane.z - dot(ab.xy, plane.xy);
        if (z <= p.y || z >= ceiling) { continue; }
        let cd = camera.decks[i][1] - p.xzxz;
        let x = vec4f(ab.xz, cd.xz);
        let y = vec4f(ab.yw, cd.yw);
        let sides = x * y.yzwx - y * x.yzwx;
        if (all(sides >= vec4f(0.)) || all(sides <= vec4f(0.))) { ceiling = z; }
    }
    return ceiling;
}

// A wake stays where it was deposited as the source moves on.
fn surface_flow(point: vec3f, receiver: vec3f, persistence: f32) -> vec3f {
    var flow = vec3f(0.);
    let cell = vec2i(floor(point.xz / 64.0)) & vec2i(7);
    let masks = camera.flow_cells[cell.y * 8 + cell.x];
    let index = u32(cell.y * 8 + cell.x);
    let pair = camera.wing_cells[index / 8u][(index / 2u) % 4u];
    var wings = (pair >> (16u * (index % 2u))) & 0xffffu;
    if (wings == 0u && all(masks == vec4u(0u))) { return flow; }
    let ceiling = wind_ceiling(receiver);
    // Same trailing footprint as generals_sim::airflow::WingWake::sample.
    // A passing wing draws material along its path without rotor downwash.
    while (wings != 0u) {
        let i = countTrailingZeros(wings);
        wings &= wings - 1u;
        let src = camera.wings[i][0];
        if (src.y >= ceiling) { continue; }
        let shape = camera.wings[i][1];
        let delta = point - src.xyz;
        let age = -dot(delta.xz, shape.xy) / src.w;
        if (age <= 0. || age >= 1.) { continue; }
        let side = vec2f(-shape.y, shape.x);
        let across = dot(delta.xz, side) / (shape.z * (0.6 + 0.4 * age));
        let vertical = delta.y / (1.5 * shape.z);
        let envelope = 1. - across * across - vertical * vertical;
        if (envelope <= 0. || sheltered(src.xyz, receiver, 128u + i)) { continue; }
        let pulse = shape.w * 4. * age * (1. - age) * envelope * envelope;
        flow += vec3f((shape.xy * 0.48 + side * across) * pulse, 0.);
    }
    var live = masks.x;
    while (live != 0u) {
        let i = countTrailingZeros(live);
        live &= live - 1u;
        flow += pressure_at(point, receiver, camera.wakes[i], 0., ceiling, i);
    }
    if (all(masks.yzw == vec3u(0u))) { return flow; }
    for (var j = 0u; j < 3u; j++) {
        var mask = masks[j+1u];
        let weight = camera.wash_weights[j];
        if (mask == 0u || weight <= 0.) { continue; }
        let age = (f32(j) + camera.wash_weights.w) / 3.;
        while (mask != 0u) {
            let i = countTrailingZeros(mask);
            mask &= mask - 1u;
            flow += pressure_at(point, receiver, camera.wash[j][i], age, ceiling, 32u * (j+1u) + i) * weight * persistence;
        }
    }
    return flow;
}

// Foliage at the same position experiences the same passing gust. The
// crown lags the ground. Both freeze with the shared terrain clock.
fn foliage_phase(ground: vec2f) -> f32 {
    return -0.075 * dot(ground, camera.foliage_wind.xy);
}

fn foliage_gust(phase: f32, crown: f32) -> f32 {
    return sin(phase + camera.time * 1.75
        + 0.84 * sin(phase * 0.37 - camera.time * 0.73) - crown * 0.42);
}
