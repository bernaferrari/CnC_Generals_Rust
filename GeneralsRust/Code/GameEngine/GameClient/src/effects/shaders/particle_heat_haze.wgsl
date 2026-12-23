struct Uniforms {
    view_matrix: mat4x4<f32>,
    projection_matrix: mat4x4<f32>,
    camera_position: vec3<f32>,
    time: f32,
    screen_size: vec2<f32>,
    particle_count: u32,
    source_z_up: u32,
};

@group(0) @binding(0)
var<uniform> uniforms: Uniforms;

@group(1) @binding(0)
var scene_texture: texture_2d<f32>;

@group(1) @binding(1)
var scene_sampler: sampler;

struct VsIn {
    @location(0) view_pos: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) opacity: f32,
};

struct VsOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) opacity: f32,
    @location(2) local: vec2f,
};

@vertex
fn vs_main(input: VsIn, @builtin(vertex_index) index: u32) -> VsOut {
    var out: VsOut;
    out.position = uniforms.projection_matrix * vec4<f32>(input.view_pos, 1.0);
    out.uv = input.uv;
    out.opacity = input.opacity;
    // W3DSmudge submits a fan of four corners followed by its displaced center.
    let offsets = array<vec2f,5>(vec2f(-1.,1.),vec2f(-1.,-1.),vec2f(1.,-1.),vec2f(1.,1.),vec2f(0.));
    out.local = offsets[index % 5u];
    return out;
}

@fragment
fn fs_main(input: VsOut) -> @location(0) vec4<f32> {
    let color = textureSample(scene_texture, scene_sampler, input.uv);
    return vec4<f32>(color.rgb, input.opacity);
}

// Smooth the diagonal seams in the original four-triangle distortion.
// Use the existing animated displacement as the phase, keeping pauses still.
@fragment
fn fs_detail(input: VsOut) -> @location(0) vec4f {
    let size = vec2f(textureDimensions(scene_texture));
    let center = input.position.xy/size;
    let delta = (input.uv - center)*size;
    let p = input.local;
    let texel = length(fwidth(p));
    if input.opacity > 1. {
        // Two sets of slanted ripples climb at different speeds. The bend is
        // the slope of their product, a few pixels at most, and dies at the rim.
        let reach = 1. - smoothstep(0.25, 1., dot(p, p));
        let t = input.uv.x;
        let a = vec2f(p.x * 9. + 1.7 * sin(p.y * 5. + input.uv.y), p.y * 13. - t * 1.9);
        let b = vec2f(p.x * 17. - 1.3 * sin(p.y * 8. - t), p.y * 21. - t * 3.1 + input.uv.y);
        let bend = vec2f(cos(a.x) * sin(a.y) + 0.6 * cos(b.x) * sin(b.y),
                         0.6 * sin(a.x) * cos(a.y) + 0.4 * sin(b.x) * cos(b.y));
        let pixels = 1. / max(texel, 0.0001);
        let shift = bend * (reach * (input.opacity - 1.) * 0.0065 * pixels);
        return vec4f(textureSampleLevel(scene_texture, scene_sampler, center + shift / size, 0.).rgb, reach);
    }
    let resolve = 1.0 - smoothstep(0.14,0.65,texel);
    let curl = sin(p.y*8.0 + 0.41*delta.x)*cos(p.x*5.0 - 0.28*delta.y);
    let falloff = 1.0 - smoothstep(0.0,1.0,dot(p,p));
    let eddy = vec2f(-delta.y,delta.x) * (0.26*curl*resolve);
    let uv = center + (delta + eddy) * (falloff/size);
    let color = textureSampleLevel(scene_texture,scene_sampler,uv,0.);
    return vec4f(color.rgb,input.opacity*falloff);
}
