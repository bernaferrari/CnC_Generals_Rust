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

// World Y is up. Positive sources blow down, negative sources displace
// material beside a moving hull. Keep this profile in sync with SurfaceAirflow.
fn pressure_at(p: vec3f, src: vec4f, age: f32) -> vec3f {
    let radius = abs(src.w);
    let gap = src.y - p.y;
    let offset = (p.xz - src.xz) / (radius * (1.0 + 0.62 * age));
    let envelope = saturate(1.0 - dot(offset, offset));
    let rotor = saturate(gap / 8.0) * saturate(1.0 - 0.30 * gap / radius);
    let hull = saturate(1.0 - 1.8 * abs(gap) / radius);
    let power = select(hull, rotor, src.w > 0.0) * envelope * envelope;
    return vec3f(offset * 3.0, 1.0) * power;
}

// A wake stays where it was deposited as the source moves on.
fn surface_flow(point: vec3f, persistence: f32) -> vec3f {
    var flow = vec3f(0.);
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
            flow += pressure_at(point, src, age) * weight * persistence;
        }
    }
    return flow;
}
