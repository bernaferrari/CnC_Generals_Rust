// W3DWaterTracks.cpp::flush modulates the wake itself in texture stage 1.
// The foam texture and animation still determine source coverage. Multiplying
// the destination instead darkens the beach even where the wave is invisible.
@group(2) @binding(0) var wake_shroud_texture: texture_2d<f32>;
@group(2) @binding(1) var wake_shroud_sampler: sampler;
@group(2) @binding(2) var<uniform> wake_shroud: ShroudParams;

@fragment
fn fs_track(in: VertexOutput) -> @location(0) vec4<f32> {
    let foam = wake_color(in);
    let shade = sample_projected_shroud(
        wake_shroud_texture, wake_shroud_sampler, wake_shroud, in.world_position.xz,
    );
    return vec4f(foam.rgb * shade, foam.a);
}
