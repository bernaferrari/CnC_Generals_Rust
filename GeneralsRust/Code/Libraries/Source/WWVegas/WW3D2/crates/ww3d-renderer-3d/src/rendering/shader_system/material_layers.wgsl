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
    );
    // Most draws have no textures or one ordinary diffuse stage.
    // The slow path keeps original stage order and authored blend hints.
    var has_diffuse = false;

    if FIELD_SKIN || (mask == 1u && decode_hint(hints, 0u) == 0u && (cube_mask & 1u) == 0u) {
        let coords = tex_coords_for_stage(input, 0u);
        var texel = textureSample(t_stage0_2d, s_stage0, coords);
        if stage_alpha_binary(alpha_bits, 0u) {
            texel.a = select(0.0, 1.0, texel.a > 0.5);
        }
        layers.diffuse = texel.rgb;
        layers.alpha = texel.a;
        has_diffuse = true;
    } else if mask != 0u {
        for (var stage: u32 = 0u; stage < 8u; stage = stage + 1u) {
            if (mask & (1u << stage)) == 0u {
                continue;
            }

            let hint = decode_hint(hints, stage);

            if hint == 2u {
                let reflection_dir = reflect(-view_dir, normal);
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
    }

    var vertex_diffuse = vec4<f32>(1.0, 1.0, 1.0, 1.0);
    if (cube_mask & (1u << 8u)) != 0u {
        vertex_diffuse = input.vertex_diffuse;
    }

    var vertex_illumination = vec4<f32>(0.0, 0.0, 0.0, 0.0);
    if (cube_mask & (1u << 9u)) != 0u {
        vertex_illumination = input.vertex_illumination;
    }

    if MODULATE_EMISSION {
        // Fixed-function lamps must go dark at the black edge of their
        // sprite. Emissive texture stages already supplied their own mask.
        layers.emissive += layers.diffuse * (model.material_emissive.xyz + vertex_illumination.rgb);
    } else {
        layers.emissive = layers.emissive + model.material_emissive.xyz + vertex_illumination.rgb;
    }
    layers.diffuse = layers.diffuse * model.material_diffuse.xyz * vertex_diffuse.rgb;
    layers.alpha = clamp(layers.alpha * model.material_diffuse.w * vertex_diffuse.a, 0.0, 1.0);
    layers.specular_weight = clamp(layers.specular_weight, 0.0, 1.0);
    return layers;
}
