// W3DTreeBuffer detailAlphaShader: tree atlas then projected terrain shroud.
struct TreeVertex {
    @location(0) position: vec3<f32>,
    @location(1) color: vec3<f32>,
    @location(2) tex_coords: vec2<f32>,
    @location(3) fall: vec2f,
    @location(4) sway_index: f32,
    @location(5) darkening: f32,
    @location(6) base_z: f32,
    @location(7) scorch: f32,
}

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) color: vec3<f32>,
    @location(1) tex_coords: vec2<f32>,
    @location(2) world_xz: vec2<f32>,
    @location(4) scorch: f32,
    @location(3) fall: vec2f,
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
            let phase = foliage_phase(vertex.position.xz);
            let gust = foliage_gust(phase, crown);
            let flutter = sin(5.7 * camera.time + phase * 3.0 + height_above_base * 0.72);
            let limb = vec3f(-wave.z, 0.0, wave.x);
            position += crown * height_above_base * (wave * (0.19 * gust) + limb * (0.08 * flutter));
            leaf_light += (1. - vertex.fall.x) * 0.05 * crown * flutter * saturate(length(wave) * 12.0);
        }
        if (crown > 0.0) {
            var bend = vec2f(0.0);
            var mask = surface_mask(vertex.position);
            while (mask != 0u) {
                let i = countTrailingZeros(mask);
                mask &= mask - 1u;
                let pulse = camera.pulses.lights[i].center_inv_range.xzyw;
                let delta = (vertex.position - pulse.xyz) * pulse.w;
                let rgb = camera.pulses.lights[i].rgb.rgb;
                let falloff = saturate(1. - dot(delta, delta));
                flash += max(rgb, vec3f(0.)) * (falloff * falloff * crown);
                bend += delta.xz * saturate(1.0 - length(delta)) * saturate(max(rgb.r, rgb.g)) * 0.24;
            }
            if ((mode & 8u) != 0u) {
                // Canopies recover faster than water. The pressure peak
                // pushes leaves down even directly under the rotor axis.
                let flow = surface_flow(vertex.position, vertex.position, 0.38);
                let response = flow / (1.0 + 0.55 * flow.z);
                bend += response.xy * 0.115;
                let flex = crown * height_above_base;
                position.y -= flex * 0.052 * response.z;
                position += vec3f(bend.x, 0.0, bend.y) * flex;
            }
        }
        // Optical depth increases below the outer tips. Keep the same
        // branch coordinates while the crown rotates into ground contact.
        let exposure = smoothstep(0.10, 0.94, vertex.fall.y);
        let standing = mix(0.77, 1.12, exposure);
        let grounded = mix(0.67, 1.02, smoothstep(0., 2.8, height_above_base));
        leaf_light *= mix(standing, grounded, vertex.fall.x);
    }
    // Grounded branches stop moving with the breeze but still receive light.
    out.fall = vertex.fall;
    out.scorch = vertex.scorch;
    position = mix(position, vertex.position, vertex.fall.x);
    out.clip_position = camera.view_proj * vec4<f32>(position, 1.0);
    out.color = painted_sun(vertex.color) * (vertex.darkening * leaf_light);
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
    var albedo = tex.rgb;
    if ((u32(camera.position.w) & 4u) != 0u) {
        // Thin, backlit leaf edges transmit more gold than the cool,
        // occluded interior. Leave snow, bare branches and bark neutral.
        let green = smoothstep(0.008, 0.105, tex.g - max(tex.r, tex.b));
        let leaf = green * smoothstep(0.12, 0.38, in.fall.y);
        let fringe = 1. - smoothstep(0.38, 0.92, tex.a);
        let sun = saturate(in.fall.y * 0.72 + fringe * 0.46);
        let tint = mix(vec3f(0.81, 0.94, 1.09), vec3f(1.17, 1.08, 0.91), sun);
        albedo *= mix(vec3f(1.), tint, leaf);
    }
    if (in.fall.x > 0.) {
        // Anchor the fracture and bark to the mesh, so they follow the log
        // through a bounce. Keep the atlas alpha and snowy branch tips.
        let along = in.fall.y;
        let grain = sin(dot(in.tex_coords, vec2f(973., 431.)) + along * 13.);
        let split = 0.042 + 0.015 * grain + 0.009 * sin(31. * grain);
        let wood = 1. - smoothstep(split - 0.009, split + 0.009, along);
        let bark = vec3f(0.39, 0.285, 0.205) * (0.63 + 0.68 * albedo.g + 0.10 * grain);
        let heartwood = vec3f(0.84, 0.63, 0.39) * (0.92 + 0.08 * grain);
        let stem = mix(bark, heartwood, wood);
        let foliage = albedo * mix(vec3f(0.68, 0.60, 0.49), vec3f(0.94, 0.92, 0.89),
            smoothstep(0.20, 0.83, along));
        let resting = mix(stem, foliage, smoothstep(0.14, 0.32, along));
        albedo = mix(albedo, resting, in.fall.x);
    }
    // The sign carries live combustion. Magnitude is permanent damage.
    let scorch = abs(in.scorch);
    var glow = vec3f(0.);
    if (scorch > 0.) {
        // Use the mesh UVs so singed tips stay attached through the fall.
        let grain = sin(dot(in.tex_coords, vec2f(389., 523.)) + 24. * in.fall.y);
        let tip = smoothstep(0.12, 0.55, in.fall.y);
        let damage = saturate(scorch * (1.12 + 0.26 * grain + 0.3 * tip));
        let ash = dot(albedo, vec3f(0.24, 0.62, 0.14));
        let dry = vec3f(0.98, 0.55, 0.21) * ash;
        let coal = vec3f(0.25, 0.21, 0.18) * ash
            + vec3f(0.105, 0.076, 0.057) * (0.79 + 0.39 * grain);
        albedo = mix(albedo, dry, smoothstep(0., 0.38, damage));
        albedo = mix(albedo, coal, smoothstep(0.24, 0.92, damage));
        // Thin the feathered edges first. Preserve the woody centre.
        // Retain patches of blackened inner twigs as the finer tips disappear.
        let consumed = smoothstep(1.12, 1.64, scorch + grain * 0.09);
        if (tex.a < 0.376 + tip * damage * damage * 0.18 + consumed * 0.69) { discard; }
        if (in.scorch < 0.) {
            // Embers stay in the bark grain. Cool the extremities first
            // as the fire retreats into the heavier wood near the stem.
            let pulse = sin(camera.time * 6.8 + dot(in.world_xz, vec2f(0.37, 0.51)));
            let seam = smoothstep(0.42, 0.98, grain + 0.19 * pulse);
            let bed = (0.07 + 0.43 * seam) * (0.78 + 0.22 * pulse);
            glow = vec3f(1., 0.215, 0.035) * bed * (1. - consumed) * smoothstep(0.02, 0.32, damage);
        }
    }
    return vec4<f32>((albedo * in.color + glow) * fog_light, tex.a);
}
