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

@group(2) @binding(0)
var<uniform> uv_transform: UVTransformUniform;

@group(2) @binding(1)
var<storage, read> instances: array<mat4x4<f32>>;

struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) tex_coords0: vec2<f32>,
    @location(3) tex_coords1: vec2<f32>,
    @location(4) tex_coords2: vec2<f32>,
    @location(5) tex_coords3: vec2<f32>,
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

@vertex
fn vs_main(
    vertex: VertexInput,
    @builtin(vertex_index) vertex_index: u32,
    @builtin(instance_index) instance: u32,
) -> VertexOutput {
    var out: VertexOutput;

    // Indirect instanced draws carry two header matrices per instance in the
    // dense GPU-culled span; ordinary draws keep the uniform transform.
    var world_matrix = model.model;
    var normal_matrix = model.normal_matrix;
    out.visibility = vec3f(1.0, model.visibility_alpha, model.is_explored);
    if uv_transform.mapper_meta.w == 2u {
        let record = uv_transform.mapper_meta.z + instance * 2u;
        world_matrix = instances[record];
        normal_matrix = instances[record + 1u];
        out.visibility = vec3f(normal_matrix[0].w, normal_matrix[1].w, normal_matrix[2].w);
    }

    // Transform position to world space
    let world_pos = world_matrix * vec4<f32>(vertex.position, 1.0);
    out.world_position = world_pos.xyz;

    // Transform to clip space
    out.clip_position = camera.view_proj * world_pos;

    // Transform normal to world space
    out.world_normal = normalize((normal_matrix * vec4<f32>(vertex.normal, 0.0)).xyz);

    // Pass through texture coordinates with optional UV mapping
    out.tex_coords0 = apply_uv_mapper(vertex.tex_coords0, 0u);
    out.tex_coords1 = apply_uv_mapper(vertex.tex_coords1, 1u);
    out.tex_coords2 = apply_uv_mapper(vertex.tex_coords2, 2u);
    out.tex_coords3 = apply_uv_mapper(vertex.tex_coords3, 3u);

    // Calculate fog factor if fog is enabled
    if lighting.fog_params.z > 0.0 {
        let fog_start = lighting.fog_params.x;
        let fog_end = lighting.fog_params.y;
        let view_distance = length(camera.eye_position.xyz - world_pos.xyz);
        out.fog_factor = clamp((fog_end - view_distance) / (fog_end - fog_start), 0.0, 1.0);
    } else {
        out.fog_factor = 1.0;
    }

    let diffuse_color = read_diffuse_color(vertex_index);
    let illum_color = read_illumination_color(vertex_index);
    out.vertex_diffuse = diffuse_color;
    out.vertex_illumination = illum_color;

    return out;
}

const MODULATE_EMISSION = false;

/// Apply fog-of-war visibility effects to a color
/// Returns color with visibility alpha applied and explored territory darkening
fn apply_fow_effects(color: vec4<f32>, visibility_alpha: f32, is_explored: f32) -> vec4<f32> {
    var result = color;

    // If explored but not currently visible, darken and desaturate
    if is_explored > 0.5 && visibility_alpha < 0.5 {
        // Desaturate: convert to grayscale
        let gray = dot(result.rgb, vec3<f32>(0.299, 0.587, 0.114));
        result = vec4<f32>(mix(result.rgb, vec3<f32>(gray), 0.7), result.a);

        // Darken: reduce brightness
        result = vec4<f32>(result.rgb * 0.5, result.a);
    }

    // Apply visibility alpha (fade in/out effect)
    result.a = result.a * visibility_alpha;

    return result;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let base_normal = safe_normalize(in.world_normal);
    let view_dir = safe_normalize(camera.eye_position.xyz - in.world_position);

    let layers = compute_material_layers(in, base_normal, view_dir);
    let normal = surface_normal(in.world_position, base_normal, layers.diffuse);

    let overrides = model.material_overrides;
    let alpha_override = overrides.x * in.visibility.x;
    let pass_alpha_override = overrides.y;
    let emissive_scale = overrides.z;
    let blend_mode = overrides.w;

    var color_rgb = shade_surface(in.world_position, normal, view_dir, layers,
                                  1.0, emissive_scale);
    if blend_mode == 2.0 {
        color_rgb = color_rgb * alpha_override;
    }
    color_rgb = clamp(color_rgb, vec3<f32>(0.0, 0.0, 0.0), vec3<f32>(1.0, 1.0, 1.0));

    let alpha_scale = clamp(alpha_override * pass_alpha_override, 0.0, 1.0);
    let final_alpha = clamp(layers.alpha * alpha_scale, 0.0, 1.0);
    // W3D cutouts can write opaque depth with blending disabled. The
    // pipeline zeros the reference for materials without ALPHATEST.
    if final_alpha < (96.0 / 255.0) * alpha_override {
        discard;
    }
    var object_color = vec4<f32>(color_rgb, final_alpha);

    if lighting.fog_params.z > 0.0 {
        object_color = vec4<f32>(
            mix(lighting.fog_color.xyz, object_color.rgb, in.fog_factor),
            object_color.a
        );
    }

    // Apply fog-of-war visibility effects
    object_color = apply_fow_effects(object_color, in.visibility.y, in.visibility.z);

    return object_color;
}

