// W3DWaterTracks.cpp::flush modulates the wake itself in texture stage 1.
// The foam texture and animation still determine source coverage. Multiplying
// the destination instead darkens the beach even where the wave is invisible.
@group(2) @binding(0) var wake_shroud_texture: texture_2d<f32>;
@group(2) @binding(1) var wake_shroud_sampler: sampler;
@group(2) @binding(2) var<uniform> wake_shroud: ShroudParams;

@fragment
fn fs_track(in: VertexOutput) -> @location(0) vec4<f32> {
    let tex = textureSample(water_texture, water_sampler, in.tex_coords);
    let shade = sample_projected_shroud(
        wake_shroud_texture, wake_shroud_sampler, wake_shroud, in.world_position.xz,
    );
    var coverage = tex.a;
    if ((i32(camera.position.w) & 4) != 0) {
        let t = select(0.0, camera.time, (i32(camera.position.w) & 8) != 0);
        let swell = water_swell(in.world_position.xz * 3.1, t);
        let p = in.world_position.xz * 1.45 + swell.xy * 9.0;
        let lace = sin(p.x + 2.2 * sin(p.y)) * cos(1.72 * p.y - p.x);
        let resolve = 1.0 - smoothstep(0.5, 2.5, length(fwidth(p)));
        // Modulate foam density along long strips without spilling into
        // transparent texels or exposing the ends of adjacent strips.
        coverage *= 0.72 + 0.33 * swell.z;
        coverage += 0.84 * lace * resolve * coverage * (1.0 - coverage);
    }
    return vec4<f32>(in.color * tex.rgb * shade, clamp(coverage * in.alpha, 0.0, 1.0));
}
