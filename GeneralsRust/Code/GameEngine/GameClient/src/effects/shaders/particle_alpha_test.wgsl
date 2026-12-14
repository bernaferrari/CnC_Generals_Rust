// Particle Alpha Test Fragment Shader
// For particles that need binary transparency (no blending)

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) tex_coord: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) alpha: f32,
    @location(3) world_position: vec3<f32>,
};

@group(1) @binding(0)
var particle_texture: texture_2d<f32>;

@group(1) @binding(1)
var particle_sampler: sampler;

// Alpha test threshold (matches C++ DEFAULT_ALPHA_TEST_THRESHOLD)
const ALPHA_THRESHOLD: f32 = 0.5;

@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
    // Sample texture
    let tex_color = textureSample(particle_texture, particle_sampler, input.tex_coord);

    // Combine with particle color
    var final_color = tex_color * input.color;

    // Apply alpha
    final_color.a *= input.alpha;

    // Alpha test - discard if below threshold
    if (final_color.a < ALPHA_THRESHOLD) {
        discard;
    }

    // Force alpha to 1.0 for opaque rendering
    final_color.a = 1.0;

    return final_color;
}

// Keep the binary coverage test and depth writes intact. Directional relief
// follows the sprite's own alpha contours rather than a screen-space outline.
@fragment
fn fs_cutout(input: VertexOutput) -> @location(0) vec4f {
    let tex = textureSample(particle_texture, particle_sampler, input.tex_coord);
    let slope = clamp(dpdx(tex.a) - dpdy(tex.a), -0.5, 0.5);
    let turn = cos(input.world_position.x*6.28 + input.world_position.z*6.0);
    if (tex.a * input.color.a * input.alpha < ALPHA_THRESHOLD) { discard; }
    // Sun-facing chips catch a brief glint as the sprite tumbles.
    let facet = smoothstep(0.62, 1.0, turn) * max(slope, 0.0);
    let light = vec3f(0.98 + 0.15*turn + 0.39*slope) + vec3f(0.54,0.42,0.29)*facet;
    return vec4f(tex.rgb * input.color.rgb * light, 1.0);
}
