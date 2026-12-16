// World Y is up. Positive sources blow down, negative sources displace
// material beside a moving hull. Keep this profile in sync with SurfaceAirflow.
fn pressure_at(p: vec3f, src: vec4f, age: f32, ceiling: f32) -> vec3f {
    if (src.w > 0. && src.y >= ceiling) { return vec3f(0.); }
    let radius = abs(src.w);
    let gap = src.y - p.y;
    let offset = (p.xz - src.xz) / (radius * (1.0 + 0.62 * age));
    let envelope = saturate(1.0 - dot(offset, offset));
    let rotor = saturate(gap / 8.0) * saturate(1.0 - 0.30 * gap / radius);
    let hull = saturate(1.0 - 1.8 * abs(gap) / radius);
    let power = select(hull, rotor, src.w > 0.0) * envelope * envelope;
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
    if (all(masks == vec4u(0u))) { return flow; }
    let ceiling = wind_ceiling(receiver);
    var live = masks.x;
    while (live != 0u) {
        let i = countTrailingZeros(live);
        live &= live - 1u;
        flow += pressure_at(point, camera.wakes[i], 0., ceiling);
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
            flow += pressure_at(point, camera.wash[j][i], age, ceiling) * weight * persistence;
        }
    }
    return flow;
}
