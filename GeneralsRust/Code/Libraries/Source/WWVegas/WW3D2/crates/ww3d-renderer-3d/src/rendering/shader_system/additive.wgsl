struct LightingUniform {
    ambient_color: vec4<f32>,
    fog_color: vec4<f32>,
    fog_params: vec4<f32>,
    light_meta: vec4<f32>,
    lights: array<PackedLight, 8>,
    drawable_additive_ambient: vec4<f32>,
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
    texture_modulation: vec3<f32>,
};

@group(2) @binding(0)
var<uniform> uv_transform: UVTransformUniform;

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
};

@vertex
fn vs_main(
    vertex: VertexInput,
    @builtin(vertex_index) vertex_index: u32,
) -> VertexOutput {
    var out: VertexOutput;

    // Transform position to world space
    let world_pos = model.model * vec4<f32>(vertex.position, 1.0);
    out.world_position = world_pos.xyz;

    // Transform to clip space
    out.clip_position = camera.view_proj * world_pos;

    // Transform normal to world space
    out.world_normal = normalize((model.normal_matrix * vec4<f32>(vertex.normal, 0.0)).xyz);

    // Pass through texture coordinates with UV mapping applied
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

fn compute_material_layers(
    input: VertexOutput,
    normal: vec3<f32>,
    view_dir: vec3<f32>,
) -> MaterialLayers {
    let mask = model.texture_stage_mask.x;
    let hints = model.texture_stage_mask.y;
    let alpha_bits = model.texture_stage_mask.z;
    let cube_mask = model.texture_stage_mask.w;

    var layers = MaterialLayers(
        vec3<f32>(1.0, 1.0, 1.0),
        1.0,
        vec3<f32>(0.0, 0.0, 0.0),
        vec3<f32>(0.0, 0.0, 0.0),
        0.0,
        0u,
        0.0,
        0u,
        vec3<f32>(1.0),
    );
    var has_diffuse = false;
    let reflection_dir = reflect(-view_dir, normal);

    for (var stage: u32 = 0u; stage < 8u; stage = stage + 1u) {
        if (mask & (1u << stage)) == 0u {
            continue;
        }

        let hint = decode_hint(hints, stage);

        if hint == 2u {
            let texel = sample_environment_stage(stage, cube_mask, reflection_dir, alpha_bits);
            layers.environment = layers.environment + texel.rgb;
            layers.env_stage_mask = layers.env_stage_mask | (1u << stage);
            layers.specular_weight = max(layers.specular_weight, luminance(texel.rgb));
            continue;
        }

        var texel = sample_stage_with_alpha(mask, alpha_bits, cube_mask, stage, input, normal, view_dir);

        if hint == 1u {
            layers.emissive = layers.emissive + texel.rgb * texel.a;
            continue;
        }
        if hint == 3u {
            let mask_strength = max(max(texel.r, texel.g), texel.b) * texel.a;
            layers.specular_weight = clamp(layers.specular_weight + mask_strength, 0.0, 1.0);
            // Reuse the sample taken before fragment-dependent branches.
            layers.specular_texture_sum += texel.r;
            layers.specular_texture_count += 1u;
            continue;
        }

        if has_diffuse {
            layers.diffuse = layers.diffuse * texel.rgb;
            layers.alpha = layers.alpha * texel.a;
        } else {
            layers.diffuse = texel.rgb;
            layers.alpha = texel.a;
            has_diffuse = true;
        }
    }

    if !has_diffuse {
        layers.diffuse = vec3<f32>(1.0, 1.0, 1.0);
        layers.alpha = 1.0;
    }

    var vertex_diffuse = vec4<f32>(1.0, 1.0, 1.0, 1.0);
    if (cube_mask & (1u << 8u)) != 0u {
        vertex_diffuse = input.vertex_diffuse;
    }

    var vertex_illumination = vec4<f32>(0.0, 0.0, 0.0, 0.0);
    if (cube_mask & (1u << 9u)) != 0u {
        vertex_illumination = input.vertex_illumination;
    }

    layers.texture_modulation = layers.diffuse;
    // Fixed-function lighting precedes texture modulation. A white
    // emissive lamp must still go dark at the black edge of its sprite.
    // Separate emissive texture stages already supplied their own mask.
    layers.emissive += layers.diffuse * (model.material_emissive.xyz + vertex_illumination.rgb);
    layers.diffuse = layers.diffuse * model.material_diffuse.xyz * vertex_diffuse.rgb;
    layers.alpha = clamp(layers.alpha * model.material_diffuse.w * vertex_diffuse.a, 0.0, 1.0);
    layers.specular_weight = clamp(layers.specular_weight, 0.0, 1.0);
    return layers;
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
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let normal = safe_normalize(in.world_normal);
    let view_dir = safe_normalize(camera.eye_position.xyz - in.world_position);

    let layers = compute_material_layers(in, normal, view_dir);

    let overrides = model.material_overrides;
    let alpha_override = overrides.x;
    let pass_alpha_override = overrides.y;
    let emissive_scale = overrides.z;
    let alpha_scale = clamp(alpha_override * pass_alpha_override, 0.0, 1.0);

    let specular_tint = model.material_specular.xyz;
    let shininess = max(model.material_specular.w, 1.0);

    var shiny_factor = 1.0;
    if layers.specular_texture_count > 0u {
        shiny_factor = clamp(
            layers.specular_texture_sum / f32(layers.specular_texture_count),
            0.0,
            1.0,
        );
    }

    let cos_theta = clamp(dot(normal, view_dir), 0.0, 1.0);
    let fresnel = pow(1.0 - cos_theta, 5.0);
    let fresnel_term = mix(0.08, 1.0, fresnel);
    let specular_strength = layers.specular_weight * shiny_factor;
    let specular_scale = specular_strength * fresnel_term;

    let light_count = u32(clamp(lighting.light_meta.x, 0.0, f32(MAX_LIGHTS)));
    var diffuse_sum = vec3<f32>(0.0, 0.0, 0.0);
    var specular_sum = vec3<f32>(0.0, 0.0, 0.0);

    for (var i: u32 = 0u; i < light_count; i = i + 1u) {
        let light = lighting.lights[i];
        var attenuation = 1.0;
        var light_dir = vec3<f32>(0.0, 0.0, 0.0);

        if light.direction.w == LIGHT_TYPE_DIRECTIONAL {
            light_dir = safe_normalize(-light.direction.xyz);
        } else {
            let to_light = light.position_range.xyz - in.world_position;
            let distance = length(to_light);
            if distance <= 0.0001 {
                continue;
            }
            if distance >= light.position_range.w {
                continue;
            }
            light_dir = to_light / distance;
            let denom = light.color.w
                + light.spot_params.z * distance
                + light.spot_params.w * distance * distance;
            if denom <= 0.0 {
                continue;
            }
            attenuation = clamp(1.0 / denom, 0.0, 1.0);

            if light.direction.w == LIGHT_TYPE_SPOT {
                let spot_cos = dot(light_dir, -light.direction.xyz);
                let inner = light.spot_params.x;
                let outer = light.spot_params.y;
                if spot_cos <= outer {
                    continue;
                }
                var spot = 0.0;
                if (spot_cos >= inner) {
                    spot = 1.0;
                } else {
                    spot = clamp((spot_cos - outer) / max(inner - outer, 0.001), 0.0, 1.0);
                }
                attenuation = attenuation * spot;
                if attenuation <= 0.0 {
                    continue;
                }
            }
        }

        let n_dot_l = max(dot(normal, light_dir), 0.0);
        if n_dot_l <= 0.0 {
            continue;
        }

        let lambert = max(n_dot_l, 0.2);
        let light_color = light.color.xyz;
        diffuse_sum = diffuse_sum + light_color * lambert * attenuation;

        let half_vec_input = light_dir + view_dir;
        let half_len_sq = dot(half_vec_input, half_vec_input);
        if half_len_sq > 0.0 {
            let half_vec = half_vec_input * inverseSqrt(half_len_sq);
            let spec_factor = pow(max(dot(normal, half_vec), 0.0), shininess);
            if spec_factor > 0.0 {
                specular_sum = specular_sum + light_color * spec_factor * attenuation;
            }
        }
    }

    let specular = specular_sum * specular_tint * specular_scale;
    var base_contrib = layers.diffuse * diffuse_sum;
    let drawable_ambient = lighting.drawable_additive_ambient.xyz;
    if any(drawable_ambient != vec3<f32>(0.0)) {
        base_contrib += layers.texture_modulation * drawable_ambient;
    }
    let environment_rgb = layers.environment;
    let env_specular = specular_strength * fresnel_term;
    let env_contrib = environment_rgb * (specular_tint * env_specular);
    let emissive = layers.emissive * emissive_scale;

    // cube_mask bit 10: VertexMaterialClass::UseLighting (D3DRS_LIGHTING,
    // vertmaterial.cpp:919). Prelit meshes carry baked vertex colors
    // (lighting OFF, COLOR1 on — meshmdlio.cpp:1801-1808) and render the
    // fixed-function D3DRS_LIGHTING=FALSE output: no dynamic light or
    // specular terms.
    let lighting_enabled = (model.texture_stage_mask.w & (1u << 10u)) != 0u;
    var color_rgb = select(
        layers.diffuse + env_contrib + emissive,
        base_contrib + specular + env_contrib + emissive,
        lighting_enabled
    );
    color_rgb = clamp(color_rgb * alpha_override, vec3<f32>(0.0, 0.0, 0.0), vec3<f32>(1.0, 1.0, 1.0));
    var object_color = vec4<f32>(color_rgb, clamp(layers.alpha * alpha_scale, 0.0, 1.0));

    // Fog affects additive differently - we fade towards black
    if lighting.fog_params.z > 0.0 {
        object_color = vec4<f32>(
            object_color.rgb * in.fog_factor,
            object_color.a
        );
    }

    // Apply FOW visibility (additive blend fades to black)
    object_color = apply_fow_effects(object_color, model.visibility_alpha, model.is_explored);

    return object_color;
}

