// C++ ST_SHROUD_TEXTURE / setShroudTex analog.
// Extra multiplicative pass: dest * projected dest-texture (world XZ).
// Water uses ZFUNC LESSEQUAL because the water pass does not write Z.

struct Camera {
    view_proj: mat4x4<f32>,
    view: mat4x4<f32>,
    proj: mat4x4<f32>,
    position: vec3<f32>,
}

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) world_position: vec3<f32>,
}

@group(0) @binding(0)
var<uniform> camera: Camera;

@group(1) @binding(0)
var shroud_texture: texture_2d<f32>;
@group(1) @binding(1)
var shroud_sampler: sampler;
@group(1) @binding(2)
var<uniform> shroud: ShroudParams;

@vertex
fn vs_main(@location(0) position: vec3<f32>) -> VertexOutput {
    var out: VertexOutput;
    out.world_position = position;
    out.clip_position = camera.view_proj * vec4<f32>(position, 1.0);
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let visibility = sample_projected_shroud(shroud_texture, shroud_sampler, shroud, in.world_position.xz);
    let relief = shroud.tint.w > 0.5 && all(shroud.tint.rgb == vec3f(1.));
    let reflected = select(vec3f(0.), vec3f(0.095, 0.145, 0.20), relief);
    return vec4f(max(visibility, reflected), 1.);
}

// Terrain presentation only. Object visibility and targeting read the original
// shroud. Keep the contour in world space so camera motion cannot move it.
@fragment
fn fs_ground(in: VertexOutput) -> @location(0) vec4f {
    let p = in.world_position;
    let normal = cross(dpdx(p), dpdy(p));
    let up = abs(normal.y) * inverseSqrt(max(dot(normal, normal), 1e-14));
    let cliff = 1.0 - smoothstep(0.52, 0.96, up);
    let center = sample_projected_shroud(shroud_texture, shroud_sampler, shroud, p.xz);
    // Explicit map tints already encode the desired ground lighting. Keep
    // their authored border, clear cells and interpolation identical to objects.
    if any(shroud.tint.rgb != vec3f(1.0)) {
        return vec4f(center, 1.);
    }
    let step = shroud.cell_size * mix(0.88, 0.30, cliff);
    let dx = vec2f(step, 0.);
    let dz = dx.yx;
    let sides = (sample_projected_shroud(shroud_texture, shroud_sampler, shroud, p.xz + dx)
        + sample_projected_shroud(shroud_texture, shroud_sampler, shroud, p.xz - dx)
        + sample_projected_shroud(shroud_texture, shroud_sampler, shroud, p.xz + dz)
        + sample_projected_shroud(shroud_texture, shroud_sampler, shroud, p.xz - dz)) * 0.25;
    let filtered = mix(center, sides, 0.62);
    // The old edge penalty could darken a clear patch as a unit approached.
    // Keep the filter monotone: brighter neighbours can only add light.
    // Tighten only the transition at steep faces. Flat clear and explored
    // plateaus keep their authored brightness, including custom map tints.
    let phase = dot(p, vec3f(0.046, 0.075, 0.033));
    let detail = sin(phase) * sin(dot(p.xz, vec2f(0.021, -0.061)));
    let edge = min(1., length(sides - center) * 3.5);
    let authored = filtered * (1.0 - edge * (0.16 + 0.50 * cliff + 0.12 * detail));
    // Enhanced: a second, wider diagonal ring turns the sight boundary into a
    // gradual dusk of about four cells instead of two. Uniform plateaus keep
    // their exact level, and steep faces still pull back toward the centre.
    let wide_step = shroud.cell_size * mix(1.55, 0.50, cliff);
    let ring = (sample_projected_shroud(shroud_texture, shroud_sampler, shroud, p.xz + vec2f(wide_step, wide_step))
        + sample_projected_shroud(shroud_texture, shroud_sampler, shroud, p.xz + vec2f(-wide_step, wide_step))
        + sample_projected_shroud(shroud_texture, shroud_sampler, shroud, p.xz + vec2f(wide_step, -wide_step))
        + sample_projected_shroud(shroud_texture, shroud_sampler, shroud, p.xz - vec2f(wide_step, wide_step))) * 0.25;
    let dusk = center * 0.24 + sides * 0.38 + ring * 0.38;
    let visibility = select(authored, mix(dusk, center, 0.42 * cliff), shroud.enhanced > 0.5);
    // A trace of cool reflected light lets the ground read in deep shadow.
    // A dim, cool chart for open matches. Only the terrain receives this
    // floor. Object shaders continue to use the unmodified shroud mask.
    let ambient = mix(vec3f(0.043, 0.060, 0.082), vec3f(0.145, 0.175, 0.215), shroud.tint.w);
    let floor = ambient * (1.0 - 0.32 * cliff + 0.09 * detail);
    return vec4f(max(visibility, floor), 1.);
}
