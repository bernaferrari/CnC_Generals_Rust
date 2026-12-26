// Metal and adapters with clip distances can clip the receiver before
// shading. The fragment inputs remain identical on the fallback pipeline.
struct ClippedReceiver {
    @invariant @builtin(position) clip_position: vec4f,
    @location(0) uv: vec2f,
    @location(1) lift: f32,
    @location(2) receiver: vec3f,
    @location(3) @interpolate(flat) left: vec4f,
    @location(4) @interpolate(flat) right: vec4f,
    @location(5) @interpolate(flat) hip: vec4f,
    @location(6) @interpolate(flat) head: vec4f,
    @location(7) @interpolate(flat) opacity: f32,
    @builtin(clip_distances) margins: array<f32, 4>,
};

@vertex
fn vs_clipped(@location(0) position: vec3f, @location(1) uv: vec2f,
              @location(2) receiver: vec2f, @location(3) pose: u32, @location(4) opacity: f32) -> ClippedReceiver {
    let v = project_vertex(position, uv, receiver, pose, opacity);
    var margins = vec4f(1.);
    if v.left.w > 0. {
        // Project the joint centres into a basis along the shadow. Bound
        // each capsule by its endpoints plus the maximum radius including
        // blur. The torso is wider than both the legs and the helmet.
        let spine = v.head.xz - v.hip.xz;
        let crown = v.head.xz + spine * 0.16;
        let along = crown - 0.5 * (v.left.xz + v.right.xz);
        let axis = select(vec2f(1., 0.), along * inverseSqrt(max(dot(along, along), 1e-6)), dot(along, along) > 1e-6);
        let basis = mat2x2f(axis, vec2f(-axis.y, axis.x));
        let a = (v.left.xz - v.receiver.xz) * basis;
        let b = (v.right.xz - v.receiver.xz) * basis;
        let c = (v.hip.xz - v.receiver.xz) * basis;
        let d = (crown - v.receiver.xz) * basis;
        let leg = 2.81 * v.left.w;
        let body = 2.81 * max(v.hip.w, v.head.w);
        let lo = min(min(a,b) - leg, min(c,d) - body);
        let hi = max(max(a,b) + leg, max(c,d) + body);
        margins = vec4f(-lo, hi);
    } else if v.left.w == -1. {
        // At the last visible footprint scale the toe reaches at most
        // 0.24 + 0.41 + 0.08 + 1.25 * 0.45 < 1.4 from the centre.
        margins = vec4f(uv, 1. - uv);
    }
    return ClippedReceiver(v.clip_position, uv, v.lift, v.receiver, v.left, v.right,
        v.hip, v.head, v.opacity, array<f32, 4>(margins.x, margins.y, margins.z, margins.w));
}
