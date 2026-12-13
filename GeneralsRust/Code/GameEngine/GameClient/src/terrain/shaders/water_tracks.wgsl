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
    return vec4<f32>(in.color * tex.rgb * shade, clamp(tex.a * in.alpha, 0.0, 1.0));
}
