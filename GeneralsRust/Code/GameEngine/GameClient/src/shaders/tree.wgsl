// W3DTreeBuffer detailAlphaShader: tree atlas then projected terrain shroud.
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
}

struct TreeVertex {
    @location(0) position: vec3<f32>,
    @location(1) color: vec3<f32>,
    @location(2) tex_coords: vec2<f32>,
    @location(4) sway_index: f32,
    @location(5) darkening: f32,
    @location(6) base_z: f32,
}

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) color: vec3<f32>,
    @location(1) tex_coords: vec2<f32>,
    @location(2) world_xz: vec2<f32>,
}

@group(0) @binding(0)
var<uniform> camera: Camera;

@group(1) @binding(0)
var tree_atlas: texture_2d<f32>;
@group(1) @binding(1)
var tree_sampler: sampler;
@group(2) @binding(0)
var shroud_texture: texture_2d<f32>;
@group(2) @binding(1)
var shroud_sampler: sampler;
@group(2) @binding(2)
var<uniform> shroud: ShroudParams;

struct TreeSway {
    factors: array<vec4<f32>, 10>,
}

@group(3) @binding(0)
var<uniform> tree_sway: TreeSway;

@vertex
fn vs_main(vertex: TreeVertex) -> VertexOutput {
    var out: VertexOutput;
    let sway_index = u32(vertex.sway_index);
    var wave = vec3<f32>(0.0);
    if (sway_index > 0u && sway_index <= 10u) {
        let native_wave = tree_sway.factors[sway_index - 1u].xyz;
        wave = vec3<f32>(native_wave.x, native_wave.z, native_wave.y);
    }
    let height_above_base = vertex.position.y - vertex.base_z;
    var position = vertex.position + height_above_base * wave;
    var leaf_light = 1.0;
    var flash = vec3f(0.);
    let mode = u32(camera.position.w);
    if ((mode & 4u) != 0u) {
        let crown = smoothstep(1.2, 10.0, height_above_base);
        // Follow the script breeze. A stationary tree never invents wind.
        if ((mode & 8u) != 0u) {
            let phase = dot(vertex.position.xz, vec2f(0.062, 0.043));
            let gust = sin(phase + camera.time * 1.75
                + 0.84 * sin(phase * 0.37 - camera.time * 0.73) - crown * 0.42);
            let flutter = sin(5.7 * camera.time + phase * 3.0 + height_above_base * 0.72);
            let limb = vec3f(-wave.z, 0.0, wave.x);
            position += crown * height_above_base * (wave * (0.19 * gust) + limb * (0.08 * flutter));
            leaf_light += 0.05 * crown * flutter * saturate(length(wave) * 12.0);
        }
        if (crown > 0.0) {
            var bend = vec2f(0.0);
            for (var i = 0u; i < 4u; i++) {
                let pulse = camera.pulses[i][0];
                if (pulse.w == 0.0) { break; }
                let delta = (vertex.position - pulse.xyz) * pulse.w;
                let rgb = camera.pulses[i][1].rgb;
                let falloff = saturate(1. - dot(delta, delta));
                flash += max(rgb, vec3f(0.)) * (falloff * falloff * crown);
                bend += delta.xz * saturate(1.0 - length(delta)) * saturate(max(rgb.r, rgb.g)) * 0.24;
            }
            if ((mode & 8u) != 0u) {
                for (var i = 0u; i < 4u; i++) {
                    let src = camera.wakes[i];
                    if (src.w == 0.0) { break; }
                    let delta = (vertex.position - src.xyz) / abs(src.w);
                    let height = select(abs(delta.y) * 0.6, abs(delta.y) * 0.27, src.w > 0.0);
                    bend += delta.xz * saturate(1.0 - length(vec3f(delta.xz, height))) * 0.21;
                }
                position += vec3f(bend.x, 0.0, bend.y) * (height_above_base * crown);
            }
        }
        leaf_light *= mix(0.92, 1.04, crown);
    }
    out.clip_position = camera.view_proj * vec4<f32>(position, 1.0);
    out.color = vertex.color * (vertex.darkening * leaf_light);
    if ((mode & 16u) != 0u) {
        let canopy = smoothstep(1.2, 10.0, height_above_base);
        out.color *= mix(vec3f(0.94, 0.98, 1.03), vec3f(0.99, 1.10, 1.24), canopy);
    }
    out.color += max(vec3f(0.), 1. - out.color) * (0.54 * flash / (1. + flash));
    out.tex_coords = vertex.tex_coords;
    // Original Trees.vso uses the unswayed v0 for its stage-1 projection.
    out.world_xz = vertex.position.xz;
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let tex = textureSample(tree_atlas, tree_sampler, in.tex_coords);
    let fog_light = sample_projected_shroud(shroud_texture, shroud_sampler, shroud, in.world_xz);
    // WW3D ShaderClass uses D3DCMP_GREATEREQUAL with reference 0x60.
    if (tex.a < 96.0 / 255.0) {
        discard;
    }
    return vec4<f32>(tex.rgb * in.color * fog_light, tex.a);
}
