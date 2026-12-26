struct LightingUniform {
    ambient_color: vec4<f32>,
    fog_color: vec4<f32>,
    fog_params: vec4<f32>,
    light_meta: vec4<f32>,
    lights: array<PackedLight, 8>,
};

struct MaterialLayers {
    diffuse: vec3<f32>,
    alpha: f32,
    emissive: vec3<f32>,
    environment: vec3<f32>,
    specular_weight: f32,
    env_stage_mask: u32,
    specular_texture_sum: f32,
    specular_texture_count: u32,
};

struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) tex_coords0: vec2<f32>,
    @location(3) tex_coords1: vec2<f32>,
    @location(4) tex_coords2: vec2<f32>,
    @location(5) tex_coords3: vec2<f32>,
    @location(6) bone_indices: vec4<u32>,
    @location(7) bone_weights: vec4<f32>,
};

struct VertexOutput {
    @builtin(position) @invariant clip_position: vec4<f32>,
    @location(0) tex_coords0: vec2<f32>,
    @location(1) tex_coords1: vec2<f32>,
    @location(2) tex_coords2: vec2<f32>,
    @location(3) tex_coords3: vec2<f32>,
    @location(4) world_normal: vec3<f32>,
    @location(5) world_position: vec3<f32>,
    @location(6) fog_factor: f32,
    @location(7) vertex_diffuse: vec4<f32>,
    @location(8) vertex_illumination: vec4<f32>,
    @location(9) @interpolate(flat) visibility: vec3<f32>, // opacity, fog alpha, explored
};

@group(2) @binding(0) var<storage, read> bones: array<mat4x4<f32>>;

@group(2) @binding(1) var<uniform> uv_transform: UVTransformUniform;

const MODULATE_EMISSION = false;

@vertex
fn vs_main(
    input: VertexInput,
    @builtin(vertex_index) vertex_index: u32,
    @builtin(instance_index) instance: u32,
) -> VertexOutput {
    return transform_skin(input, vertex_index, instance, false);
}

// One rigid influence, UV0 only, no per-vertex colour arrays. Keep the
// shared transforms and material evaluator but cut interpolants from 26
// scalars to 12, including on tile GPUs that store them before shading.
struct CompactSkin {
    @builtin(position) @invariant clip_position: vec4f,
    @location(0) tex_coords0: vec2f,
    @location(1) world_normal: vec3f,
    @location(2) world_position: vec3f,
    @location(3) fog_factor: f32,
    @location(4) @interpolate(flat) visibility: vec3f,
};

@vertex
fn vs_field(
    @location(0) position: vec3f,
    @location(1) normal: vec3f,
    @location(2) uv: vec2f,
    @location(6) joint: u32,
    @builtin(instance_index) instance: u32,
) -> CompactSkin {
    return compact_vertex(position, normal, uv, vec4u(joint, 0u, 0u, 0u), instance);
}

@vertex
fn vs_compact(
    @location(0) position: vec3f,
    @location(1) normal: vec3f,
    @location(2) uv: vec2f,
    @location(6) indices: vec4u,
    @builtin(instance_index) instance: u32,
) -> CompactSkin {
    return compact_vertex(position, normal, uv, indices, instance);
}

fn compact_vertex(position: vec3f, normal: vec3f, uv: vec2f, indices: vec4u, instance: u32) -> CompactSkin {
    var input: VertexInput;
    input.position = position;
    input.normal = normal;
    input.tex_coords0 = uv;
    input.bone_indices = indices;
    let v = transform_skin(input, 0u, instance, true);
    return CompactSkin(v.clip_position, v.tex_coords0, v.world_normal,
                       v.world_position, v.fog_factor, v.visibility);
}

fn transform_skin(input: VertexInput, vertex_index: u32, instance: u32, compact: bool) -> VertexOutput {
    var output: VertexOutput;

    // Apply skinning transformation
    var skinned_position = vec4<f32>(0.0, 0.0, 0.0, 0.0);
    var skinned_normal = vec4<f32>(0.0, 0.0, 0.0, 0.0);

    // Apply bone transformations with weights
    let storage_len = arrayLength(&bones);
    var palette_len = select(
        storage_len,
        uv_transform.mapper_meta.y,
        uv_transform.mapper_meta.y > 0u,
    );
    var bone_base = uv_transform.mapper_meta.z;
    var world = model.model;
    var normal_transform = model.normal_matrix;
    // Instance headers address a shared pose table in the same storage slice.
    // Zero stride keeps ordinary single-mesh draws on their uniform path.
    output.visibility = vec3f(1.0, model.visibility_alpha, model.is_explored);
    let compute_pose = (uv_transform.mapper_meta.w & 0x80000000u) != 0u;
    let stride = uv_transform.mapper_meta.w & 0x7fffffffu;
    if stride > 2u && storage_len >= 2u {
        let record = min(bone_base + instance * 2u, storage_len - 2u);
        world = bones[record];
        normal_transform = bones[record + 1u];
        let rel_offset = u32(max(normal_transform[3].w, 0.0));
        bone_base = min(bone_base + rel_offset, storage_len - 1u);
        output.visibility = select(vec3f(normal_transform[0].w, normal_transform[1].w, normal_transform[2].w), vec3f(normal_transform[0].w, model.visibility_alpha, model.is_explored), compute_pose);
        palette_len = max(stride - 2u, 1u);
    }
    // Most authored infantry and weapons are bound to one rigid bone.
    if compact || all(input.bone_weights == vec4f(1., 0., 0., 0.)) {
        let index = min(input.bone_indices.x, palette_len - 1u);
        let bone = bones[min(bone_base + index, storage_len - 1u)];
        skinned_position = bone * vec4f(input.position, 1.);
        skinned_normal = bone * vec4f(input.normal, 0.);
    } else {
        for (var i = 0u; i < 4u; i = i + 1u) {
            if input.bone_weights[i] > 0.0 {
                let local_index = min(input.bone_indices[i], palette_len - 1u);
                let bone_index = min(bone_base + local_index, storage_len - 1u);
                let bone_matrix = bones[bone_index];
                skinned_position += bone_matrix * vec4<f32>(input.position, 1.0) * input.bone_weights[i];
                skinned_normal += bone_matrix * vec4<f32>(input.normal, 0.0) * input.bone_weights[i];
            }
        }
    }

    // Apply model transformation
    let world_pos = world * skinned_position;
    output.clip_position = camera.view_proj * world_pos;
    let mapper_type = uv_transform.mapper_meta.x;
    if compact {
        output.tex_coords0 = input.tex_coords0;
        if mapper_type != 0u {
            output.tex_coords0 = apply_uv_mapper(input.tex_coords0, 0u);
        }
    } else if mapper_type == 0u {
        output.tex_coords0 = input.tex_coords0;
        output.tex_coords1 = input.tex_coords1;
        output.tex_coords2 = input.tex_coords2;
        output.tex_coords3 = input.tex_coords3;
    } else {
        let uv_map = model.texture_stage_uv_map.x;
        var stage_bits = model.texture_stage_mask.x & 0xFFu;
        var used_uv = 0u;
        while stage_bits != 0u {
            let stage = countTrailingZeros(stage_bits);
            stage_bits &= stage_bits - 1u;
            used_uv |= 1u << ((uv_map >> (stage * 2u)) & 0x3u);
        }
        if (used_uv & 1u) != 0u {
            output.tex_coords0 = apply_uv_mapper(input.tex_coords0, 0u);
        } else {
            output.tex_coords0 = input.tex_coords0;
        }
        if (used_uv & 2u) != 0u {
            output.tex_coords1 = apply_uv_mapper(input.tex_coords1, 1u);
        } else {
            output.tex_coords1 = input.tex_coords1;
        }
        if (used_uv & 4u) != 0u {
            output.tex_coords2 = apply_uv_mapper(input.tex_coords2, 2u);
        } else {
            output.tex_coords2 = input.tex_coords2;
        }
        if (used_uv & 8u) != 0u {
            output.tex_coords3 = apply_uv_mapper(input.tex_coords3, 3u);
        } else {
            output.tex_coords3 = input.tex_coords3;
        }
    }
    output.world_normal = normalize((normal_transform * skinned_normal).xyz);
    output.world_position = world_pos.xyz;

    // Calculate fog factor if fog is enabled
    if lighting.fog_params.z > 0.0 {
        let fog_start = lighting.fog_params.x;
        let fog_end = lighting.fog_params.y;
        let view_distance = length(camera.eye_position.xyz - world_pos.xyz);
        output.fog_factor = clamp((fog_end - view_distance) / (fog_end - fog_start), 0.0, 1.0);
    } else {
        output.fog_factor = 1.0;
    }

    if compact { return output; }
    let cube_mask = model.texture_stage_mask.w;
    if (cube_mask & (1u << 8u)) != 0u {
        output.vertex_diffuse = read_diffuse_color(vertex_index);
    } else {
        output.vertex_diffuse = vec4<f32>(1.0, 1.0, 1.0, 1.0);
    }
    if (cube_mask & (1u << 9u)) != 0u {
        output.vertex_illumination = read_illumination_color(vertex_index);
    } else {
        output.vertex_illumination = vec4<f32>(0.0, 0.0, 0.0, 0.0);
    }

    return output;
}

/// Apply FOW visibility effects to an object color
fn apply_fow_effects(color: vec4<f32>, visibility_alpha: f32, is_explored: f32) -> vec4<f32> {
    // visibility_alpha: 0.0 = hidden, 1.0 = fully visible
    // is_explored: 1.0 = explored territory (seen before), 0.0 = unexplored
    var result = color;

    // If explored but not currently visible, apply darkening
    if is_explored > 0.5 && visibility_alpha < 0.5 {
        // Darken and desaturate explored territories
        let gray = dot(color.rgb, vec3<f32>(0.299, 0.587, 0.114));
        result = vec4<f32>(mix(vec3<f32>(gray, gray, gray) * 0.5, color.rgb, visibility_alpha), result.a);
    }

    // Apply alpha blending for visibility
    result.a = result.a * visibility_alpha;

    return result;
}

@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
    return shade_skin(input);
}

@fragment
fn fs_compact(v: CompactSkin) -> @location(0) vec4f {
    var input: VertexOutput;
    input.clip_position = v.clip_position;
    input.tex_coords0 = v.tex_coords0;
    input.world_normal = v.world_normal;
    input.world_position = v.world_position;
    input.fog_factor = v.fog_factor;
    input.visibility = v.visibility;
    input.vertex_diffuse = vec4f(1.);
    return shade_skin(input);
}

fn shade_skin(input: VertexOutput) -> vec4f {
    let base_normal = safe_normalize(input.world_normal);
    let view_dir = safe_normalize(camera.eye_position.xyz - input.world_position);

    let layers = compute_material_layers(input, base_normal, view_dir);
    let normal = surface_normal(input.world_position, base_normal, layers.diffuse);

    let overrides = model.material_overrides;
    let alpha_override = overrides.x * input.visibility.x;
    let pass_alpha_override = overrides.y;
    let emissive_scale = overrides.z;
    let blend_mode = overrides.w;

    let alpha_scale = clamp(alpha_override * pass_alpha_override, 0.0, 1.0);
    var color_rgb = shade_surface(input.world_position, normal, view_dir, layers,
                                  1.0, emissive_scale);
    if blend_mode == 2.0 {
        color_rgb = color_rgb * alpha_override;
    }
    color_rgb = clamp(color_rgb, vec3<f32>(0.0, 0.0, 0.0), vec3<f32>(1.0, 1.0, 1.0));
    let final_alpha = clamp(layers.alpha * alpha_scale, 0.0, 1.0);
    // W3D cutouts can write opaque depth with blending disabled. The
    // pipeline zeros the reference for materials without ALPHATEST.
    if final_alpha < (96.0 / 255.0) * alpha_override {
        discard;
    }
    var object_color = vec4<f32>(color_rgb, final_alpha);

    if lighting.fog_params.z > 0.0 {
        object_color = vec4<f32>(
            mix(lighting.fog_color.xyz, object_color.rgb, input.fog_factor),
            object_color.a
        );
    }

    // Apply FOW visibility
    object_color = apply_fow_effects(object_color, input.visibility.y, input.visibility.z);

    return object_color;
}

