// Particle Multiply Blending Fragment Shader
// For darkening effects like shadows and scorch marks

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) tex_coord: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) alpha: f32,
    @location(3) world_position: vec3<f32>,
    @location(7) scatter_pos: vec3f,
};

@group(1) @binding(0)
var particle_texture: texture_2d<f32>;

@group(1) @binding(1)
var particle_sampler: sampler;

@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
    // Sample texture
    let tex_color = textureSample(particle_texture, particle_sampler, input.tex_coord);

    // Combine with particle color
    var final_color = tex_color * input.color;

    // Apply alpha
    final_color.a *= input.alpha;

    // For multiply blending, we darken the output
    // The blend state will multiply this with the framebuffer
    // Lerp between white (no darkening) and the color based on alpha
    final_color = vec4<f32>(
        mix(vec3<f32>(1.0, 1.0, 1.0), final_color.rgb, final_color.a),
        final_color.a,
    );
    final_color.a = 1.0; // Multiply blending doesn't use alpha channel

    return final_color;
}

@fragment
fn fs_soot(input: VertexOutput) -> @location(0) vec4f {
    let p = input.tex_coord - 0.5;
    let phase = input.world_position;
    let curl = sin(p.y*17.0 + phase.z*7.0 + phase.x*6.28);
    let interior = 1.0 - smoothstep(0.02,0.24,dot(p,p));
    let uv = input.tex_coord + vec2f(-p.y,p.x)*(0.18*interior*curl);
    let tex = textureSample(particle_texture,particle_sampler,uv);
    let radiance = incident(input.scatter_pos);
    let depth = input.alpha * tex.a * input.color.a * (1.0 + 0.13 * interior * curl);
    // A multiply pass can only absorb light. Let warm channels through
    // near a flame, without adding a second glow over the scene.
    let transmission = mix(tex.rgb * input.color.rgb, vec3f(1.), radiance * 0.68);
    return vec4f(mix(vec3f(1.), transmission, smoke_coverage(depth)), 1.);
}
