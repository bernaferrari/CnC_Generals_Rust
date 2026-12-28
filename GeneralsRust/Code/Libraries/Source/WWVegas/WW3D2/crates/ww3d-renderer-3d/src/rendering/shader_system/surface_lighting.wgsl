// Shared by rigid, translucent and skinned W3D meshes. Material pass order,
// team colors, coverage, emissive layers, fog and projected shroud stay intact.
// Special effects contain discard instructions that can prevent tile
// GPUs from rejecting hidden fragments before evaluating lighting.
override FIELD_SKIN: bool = false;

fn enhanced_surface() -> bool {
    return camera.eye_position.w > 1.5 && (model.texture_stage_mask.w & (1u << 10u)) != 0u;
}

// Same daylight as the painted ground: keep each light's strength, pull its
// map-specific tint toward a warm sun or a clear sky. Night is left alone.
fn painted_tint(light: vec3f, target_hue: vec3f) -> vec3f {
    if camera.eye_position.w > 2.5 { return light; }
    return mix(light, target_hue * dot(light, vec3f(0.30, 0.55, 0.15)), 0.65);
}

// Project a small albedo gradient onto the receiving tangent plane. No extra
// texture reads. Limit steep gradients at painted markings and grazing angles.
fn surface_normal(position: vec3f, normal: vec3f, albedo: vec3f) -> vec3f {
    if !enhanced_surface() || model.texture_stage_mask.x == 0u
        || (model.texture_stage_mask.w & (1u << 13u)) != 0u { return normal; }
    let dx = dpdx(position);
    let dy = dpdy(position);
    let height = dot(albedo, vec3f(0.25,0.55,0.20));
    let gradient = vec2f(dpdx(height), dpdy(height));
    let tx = cross(dy, normal);
    let ty = cross(normal, dx);
    let det = dot(dx, tx);
    let span = max(length(dx),length(dy));
    let resolve = 1.0 - smoothstep(0.28, 1.25, span);
    let relief = (tx*gradient.x + ty*gradient.y) * sign(det);
    let damage = f32((model.texture_stage_mask.w >> 11u) & 3u) / 3.0;
    // A sharp change at a painted stripe or UV seam isn't a height step.
    let edge = smoothstep(0.09, 0.32, max(abs(gradient.x), abs(gradient.y)));
    let amount = (0.095 + 0.05 * damage) * resolve * (1.0 - 0.85 * edge)
        / max(max(abs(det),length(relief)*0.62), 0.00001);
    return safe_normalize(normal - amount*relief);
}

// Continuous across UV islands. Oblique coordinates keep detail on both
// the top and the sides, without another texture or a screen-space pass.
fn stone_grain(p: vec2f) -> f32 {
    let cell = floor(p);
    let f = fract(p);
    let t = f*f*(3. - 2.*f);
    var h = fract(dot(cell, vec2f(0.1031, 0.11369)) + vec4f(0., 0.1031, 0.11369, 0.21679));
    h = h * (h + 33.33);
    h = fract(2.*h*h);
    let rows = mix(h.xz, h.yw, t.x);
    return mix(rows.x, rows.y, t.y) - 0.5;
}

// The top byte of a heap's finish says how black it was left.
fn burnt_ground(finish: u32) -> vec3f {
    return mix(vec3f(1.), vec3f(0.17, 0.18, 0.21), smoothstep(0.72, 0.84, f32(finish >> 24u) / 255.));
}

fn stone_finish(p: vec3f, n: vec3f, source: vec3f) -> vec3f {
    let uv = p.xz + p.y * vec2f(0.63, -1.17);
    let chips = stone_grain(uv * 0.73);
    let strata = stone_grain(vec2f(p.x * 0.16 - p.z * 0.09, p.y * 0.56) + 0.42 * chips);
    let footprint = max(length(dpdx(p)), length(dpdy(p)));
    let grain = stone_grain(uv * 3.17) * (1. - smoothstep(0.10, 0.39, footprint));
    let mask = model.texture_stage_mask.w;
    let grey = (mask & (1u << 15u)) != 0u;
    let snowy = (mask & (1u << 14u)) != 0u;
    let dust = smoothstep(0.16, 0.96, n.y + 0.28 * chips);
    let mineral = select(vec3f(0.48, 0.41, 0.32), vec3f(0.31, 0.30, 0.28), grey);
    let veins = 1. - smoothstep(0.01, 0.075, abs(strata + 0.18 * chips));
    let fleck = 0.44 * chips + 0.49 * strata + 0.45 * grain + 0.12 * veins;
    let base = mix(mineral, source, 0.085) * (0.89 + 0.17*dust + fleck);
    let cover = select(0., smoothstep(0.34, 0.80, n.y + 0.35 * chips), snowy);
    let above_base = p.y - model.model[3].y;
    let dry = smoothstep(-0.25, 3.4, above_base + 0.7 * chips);
    let stone = mix(base, vec3f(0.81,0.84,0.87) + grain * 0.12, cover) * (0.62 + 0.38 * dry);
    if !grey { return stone; }

    // Depth-tested water uses seabed opacity. Let it show through the
    // submerged skirt instead of drawing a solid polygon under the swell.
    let h = p.y - bitcast<f32>(model.texture_stage_uv_map.w);
    if h >= 2.5 { return stone; }
    let wash = stone_grain(p.xz * 0.24) + 0.45 * chips;
    let edge = h + 0.23 * wash;
    if edge < -0.08 { discard; }
    // Wet stone retains its mineral grain. The water surface owns the
    // moving froth, so there is no painted stripe tracing every mesh edge.
    let wet = 1. - smoothstep(0., 1.8 + 0.75 * wash, edge);
    let stain = vec3f(0.61, 0.68, 0.70) + 0.09 * strata;
    return stone * mix(vec3f(1.), stain, wet);
}

struct Raised { paint: vec3f, glow: vec3f };

// A building goes up the way real ones do: a steel frame stands first, then
// wall panels are hung on it one by one, their seams still hot from the
// torch. It is cut out of the finished model, so it fits every building.
// `reached` is the height the work has got to.
fn raise_building(p: vec3f, n: vec3f, reached: f32, source: vec3f) -> Raised {
    let side = select(model.model[0].xyz, model.model[1].xyz, abs(model.model[0].y) > 0.7 * length(model.model[0].xyz));
    let along = normalize(side.xz + vec2f(1e-5, 0.));
    let ground = vec2f(dot(p.xz, along), dot(p.xz, vec2f(-along.y, along.x)));
    let facing = vec2f(dot(n.xz, along), dot(n.xz, vec2f(-along.y, along.x)));
    let roof = abs(n.y) > 0.72;
    var uv = vec2f(select(ground.x, ground.y, abs(facing.x) > abs(facing.y)), p.y);
    if roof { uv = ground; }
    // Every site has its own habits: panel size, steel, sheathing, and which
    // end of the building goes first.
    let habit = model.texture_stage_uv_map.z >> 16u;
    let steel_top = model.model[3].y + f32((model.texture_stage_uv_map.z >> 8u) & 255u);
    let pick = vec4f(vec4u(habit, habit >> 4u, habit >> 8u, habit >> 12u) & vec4u(15u)) / 16.;
    var size = vec2f(7.5, 6.);
    if pick.x > 0.36 { size = vec2f(11., 5.); }
    if pick.x > 0.70 { size = vec2f(5.5, 8.5); }
    let way = vec2f(cos(pick.y * 6.2832), sin(pick.y * 6.2832));
    let front = reached - 7. - 7. * sin(dot(p.xz - model.model[3].xz, way) * 0.05);
    let cell = floor(uv / size);
    let f = fract(uv / size);
    let wide = max(length(dpdx(p)), length(dpdy(p)));
    let face = select(select(1.7, 5.3, abs(facing.x) > abs(facing.y)), 9.1, roof);
    let h = fract(sin(dot(cell + face, vec2f(12.9898, 78.233))) * 43758.5453);
    let edge = min(f, 1. - f) * size;
    // Slabs are poured first, not framed.
    let slab = roof && p.y < model.model[3].y + 2.5;
    let hung = front - select(cell.y * size.y + 3., p.y, roof) - 9. * h + select(0., 7., slab);
    var out: Raised;
    if hung > 0. {
        let seam = 1. - smoothstep(0.08, 0.50 + wide, min(edge.x, edge.y));
        // Bare metal until someone paints it.
        var sheet = vec3f(0.50, 0.50, 0.48);
        if pick.z > 0.30 { sheet = vec3f(0.56, 0.53, 0.47); }
        if pick.z > 0.55 { sheet = vec3f(0.30, 0.42, 0.36); }
        if pick.z > 0.78 { sheet = vec3f(0.55, 0.42, 0.26); }
        let bare = sheet * (0.82 + 0.30 * h) * (1. - 0.45 * seam);
        out.paint = mix(bare, source, smoothstep(2., 9., hung));
        out.glow = seam * exp2(-1.3 * hung) * vec3f(2.6, 1.15, 0.34);
        return out;
    }
    if slab { discard; }
    // The whole frame stands before the first wall does.
    if p.y > steel_top { discard; }
    let bar = max(0.42, 0.75 * wide);
    let brace = abs(select(f.x - f.y, f.x + f.y - 1., fract(h * 7.) > 0.5)) * 4.7;
    if edge.x > bar && edge.y > 0.85 * bar && (h < 0.45 || brace > 0.7 * bar) { discard; }
    var steel = vec3f(0.50, 0.19, 0.10);
    if pick.w > 0.42 { steel = vec3f(0.40, 0.42, 0.44); }
    if pick.w > 0.74 { steel = vec3f(0.24, 0.30, 0.36); }
    out.paint = steel * (0.80 + 0.35 * h);
    out.glow = vec3f(0.);
    return out;
}

/// Bullet holes and cracks on the sides that were shot at, soot where it burned.
fn wall_marks(position: vec3f, normal: vec3f, uv: vec2f, soot: f32, source: vec3f) -> vec3f {
    let sides = unpack4x8unorm(model.texture_stage_uv_map.y);
    let n = normal;
    let shot = max(n.x, 0.) * sides.x + max(-n.x, 0.) * sides.y + max(n.z, 0.) * sides.z + max(-n.z, 0.) * sides.w
        + 0.2 * abs(n.y) * max(max(sides.x, sides.y), max(sides.z, sides.w));
    var paint = source;
    // Bursts sit in clusters.
    let burst = shot * smoothstep(-0.45, 0.35, stone_grain(uv * 0.09 + 4.7) + 0.5 * shot);
    for (var k = 0; k < 2; k++) {
        let q = uv * (0.40 + 0.31 * f32(k)) + 17.3 * f32(k);
        let cell = floor(q);
        let h = fract(sin(vec3f(dot(cell, vec2f(127.1, 311.7)), dot(cell, vec2f(269.5, 183.3)), dot(cell, vec2f(419.2, 371.9)))) * 43758.5453);
        let far = distance(fract(q), 0.28 + 0.44 * h.xy) / (0.09 + 0.12 * h.z);
        let there = step(fract(h.z * 7.31), burst * 0.95);
        let hole = 1. - smoothstep(0.55, 1., far);
        let chipped = 1. - smoothstep(1., 1.9, far);
        paint = mix(paint, vec3f(0.60, 0.56, 0.49), 0.55 * chipped * there);
        paint = mix(paint, source * 0.16, hole * there);
    }
    let vein = abs(stone_grain(uv * 0.17 + 3.1) + 0.30 * stone_grain(uv * 0.83));
    paint *= 1. - 0.62 * smoothstep(0.30, 0.85, shot) * (1. - smoothstep(0.006, 0.030, vein));
    // Smoke draws up the wall in streaks.
    let streak = smoothstep(0.55, -0.35, stone_grain(vec2f(uv.x * 0.21, uv.y * 0.045)) + 0.25 * stone_grain(uv * 0.5) + 0.75 - 1.5 * soot);
    return paint * (1. - 0.80 * streak * smoothstep(0., 0.25, soot));
}

fn shade_surface(position: vec3f, normal: vec3f, view_dir: vec3f,
                 surface: MaterialLayers, shadow: f32, emissive_scale: f32) -> vec3f {
    var layers = surface;
    // Gravel is keyed by a colour nothing is painted in (ruins/shatter.rs).
    let filling = !FIELD_SKIN && (model.texture_stage_uv_map.z & 255u) == 3u
        && layers.diffuse.g < 0.2 * layers.diffuse.r && layers.diffuse.b > 0.9 * layers.diffuse.r;
    if filling { layers.diffuse = vec3f(0.455, 0.435, 0.408); }
    let enhanced = enhanced_surface();
    let damage = select(0.0, f32((model.texture_stage_mask.w >> 11u) & 3u) / 3.0, enhanced);
    let specular_tint = model.material_specular.xyz * (1.0 - 0.72 * damage);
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
    // Old painted meshes frequently have a material exponent and tint
    // without a separate gloss map. Respect black masks and matte passes.
    let gloss = smoothstep(3., 58., shininess) * (1. - damage);
    // Use the diffuse value only as a fallback for unmasked paint. Rubber
    // and gaps in the bodywork often share a material with polished trim.
    var fallback = 0.;
    if enhanced && layers.specular_texture_count == 0u && layers.env_stage_mask == 0u {
        fallback = gloss * mix(0.055, 0.32, smoothstep(0.035, 0.34, luminance(layers.diffuse)));
    }
    let specular_strength = max(layers.specular_weight, fallback) * shiny_factor;
    let specular_scale = specular_strength * fresnel_term;

    let light_count = u32(clamp(lighting.light_meta.x, 0.0, f32(MAX_LIGHTS)));
    var diffuse_sum = vec3<f32>(0.0, 0.0, 0.0);
    var local_diffuse = vec3f(0.0);
    var specular_sum = vec3<f32>(0.0, 0.0, 0.0);

    var clearcoat = vec3f(0.0);
    for (var i: u32 = 0u; i < light_count; i = i + 1u) {
        let light = lighting.lights[i];
        var attenuation = 1.0;
        var light_dir = vec3<f32>(0.0, 0.0, 0.0);

        if light.direction.w == LIGHT_TYPE_DIRECTIONAL {
            light_dir = safe_normalize(-light.direction.xyz);
        } else {
            let to_light = light.position_range.xyz - position;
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

            if enhanced {
                // Ease the last part of a point light's radius to avoid a
                // hard circle moving across walls and large vehicle panels.
                attenuation *= 1.0 - smoothstep(0.70, 1.0, distance / light.position_range.w);
            }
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

        var light_color = light.color.xyz;
        var facing = n_dot_l;
        if enhanced && light.direction.w == LIGHT_TYPE_DIRECTIONAL {
            light_color = painted_tint(light_color, vec3f(1.04, 1.01, 0.93));
            // Two readable planes, sun and shade, with a short soft edge. A
            // little of the original slope stays so curved hulls keep volume.
            facing = smoothstep(0.02, 0.34, n_dot_l) * (0.72 + 0.28 * n_dot_l);
        }
        let incident = light_color * facing * attenuation;
        if enhanced && light.direction.w != LIGHT_TYPE_DIRECTIONAL {
            local_diffuse += incident;
        } else {
            diffuse_sum += incident;
        }

        if specular_strength <= 0.0 { continue; }
        let half_vec_input = light_dir + view_dir;
        let half_len_sq = dot(half_vec_input, half_vec_input);
        if half_len_sq > 0.0 {
            let half_vec = half_vec_input * inverseSqrt(half_len_sq);
            let nh = max(dot(normal, half_vec), 0.0);
            let spec_factor = pow(nh, shininess);
            if enhanced {
                // A wider shoulder around painted metal, restricted to
                // the asset's specular mask. Avoid boosting matte surfaces.
                let shoulder = pow(nh, mix(4., 44., gloss));
                clearcoat += light_color * (shoulder * attenuation * n_dot_l);
            }
            if spec_factor > 0.0 {
                specular_sum = specular_sum + light_color * spec_factor * attenuation;
            }
        }
    }

    let specular = specular_sum * specular_tint * specular_scale;

    let environment_rgb = layers.environment;
    let env_specular = specular_strength * fresnel_term;
    let env_contrib = environment_rgb * (specular_tint * env_specular);

    var emissive = layers.emissive * emissive_scale;
    if !FIELD_SKIN && camera.eye_position.w > 1.5 && (model.texture_stage_uv_map.z & 255u) == 1u {
        // A warm work light on the rising floor. Its height comes from the
        // drawable, so all submeshes pause and resume together.
        let dy = position.y - bitcast<f32>(model.texture_stage_uv_map.y);
        let band = exp2(-dy*dy*0.72) + 0.26*exp2(-dy*dy*0.055);
        emissive += band * vec3f(0.32,0.18,0.054) * (0.4 + 0.6*layers.diffuse);
    }
    var paint = layers.diffuse;
    if !FIELD_SKIN && (model.texture_stage_uv_map.z & 255u) == 2u {
        let raised = raise_building(position, normal, bitcast<f32>(model.texture_stage_uv_map.y), paint);
        paint = raised.paint;
        emissive = emissive * 0.2 + raised.glow;
    }
    let marked = !FIELD_SKIN && (model.texture_stage_uv_map.z & 255u) == 8u;
    if !FIELD_SKIN && ((model.texture_stage_uv_map.z & 255u) == 3u || marked) {
        let whole = paint;
        // Rubble: plaster dust on what faces up, soot in patches, and embers
        // in the deepest of them that cool as the walls settle.
        let own_ground = unpack4x8unorm(model.texture_stage_uv_map.y);
        let heat = select(own_ground.a, 0., marked);
        // Lay the pattern flat on each face, never dragged down its side.
        let facing = abs(normal);
        var uv = position.xz;
        if facing.y < max(facing.x, facing.z) {
            uv = select(position.xy, position.zy, facing.x > facing.z) + 31.7;
        }
        let broad = stone_grain(uv * 0.13);
        let fine = stone_grain(uv * 0.71);
        let grit = stone_grain(uv * 2.6) + 0.6 * stone_grain(uv * 6.1);
        let dust = smoothstep(-0.35, 0.75, normal.y + 0.7 * fine + 0.4 * broad + 0.3 * grit);
        let soot = smoothstep(-0.08, 0.34, broad + 0.35 * fine + 0.12 * grit);
        // Slabs keep a hint of their paint under dust, grit and stains.
        // Every slab broke from another place, so no two faces match.
        let face = floor(normal * 5. + 0.5);
        let own = fract(sin(dot(face, vec3f(12.99, 78.23, 37.72))) * 43758.5);
        let specks = stone_grain(uv * 11.) + stone_grain(uv * 19.);
        let bare = vec3f(0.47, 0.42, 0.355) * (0.70 + 0.46 * own) * (0.94 + 0.22 * fine + 0.34 * grit + 0.26 * specks);
        paint = mix(paint * (0.80 + 0.3 * fine + 0.3 * grit), bare, 0.22 + 0.44 * dust);
        // Rifles leave it pale and dusty. A warhead leaves it black.
        let seared = select(f32(model.texture_stage_uv_map.z >> 24u) / 255., 0.4, marked);
        paint *= 1. - (0.25 + 0.65 * seared) * soot * (0.6 + 0.4 * own);
        paint = mix(paint, vec3f(0.10, 0.092, 0.085) * (0.8 + 0.5 * grit), 0.75 * smoothstep(0.45, 1., seared + 0.25 * broad));
        // Gravel is stone by stone. It has no faces to crack.
        if filling { paint *= 0.88 + 0.75 * stone_grain(position.xz * 0.93 + 11.) + 0.4 * stone_grain(position.xz * 2.1); }
        // Hairline cracks run across the larger faces.
        paint *= 1. - select(0.55, 0., filling) * (1. - smoothstep(0.0, 0.035, abs(stone_grain(uv * 0.34 + 7.) + 0.35 * fine)));
        // Little light gets in between the slabs or down to the ground.
        let high = saturate((position.y - model.model[3].y) * 0.09);
        paint *= mix(0.62, 1., high) * mix(0.50, 1., smoothstep(-0.7, 0.3, normal.y));
        if !marked {
            // The ground it fell on runs in over its foot in long tongues
            // and dusts whatever faces the sky, most of all low down.
            // Moonlight reaches flat ground better than walls, and is less blue there.
            let sky = lighting.ambient_color.xyz;
            let moonlit = select(0., smoothstep(1.15, 1.9, sky.b / max(sky.r, 0.01)), camera.eye_position.w > 2.5);
            paint *= mix(vec3f(1.), vec3f(1.12, 1., 0.78), moonlit);
            // Snow turns to slush in patches against the warm stone.
            let slush = smoothstep(0.42, 0.58, own_ground.b) * smoothstep(-0.12, 0.30, broad + 0.6 * fine);
            // Where a warhead went off, the ground round the heap is burnt as well.
            let soil = own_ground.rgb * burnt_ground(model.texture_stage_uv_map.z) * mix(vec3f(1.), vec3f(1.32, 1.21, 1.05), moonlit)
                * mix(vec3f(1.), vec3f(0.56, 0.54, 0.52), slush) * (1. + 0.16 * fine + 0.20 * grit);
            let above = position.y - model.model[3].y;
            let tongue = 2.4 * stone_grain(position.xz * 0.052 + 3.) + 2.2 * stone_grain(position.xz * 0.17) + 0.9 * fine;
            let lies = smoothstep(0.05, 0.60, normal.y + 0.35 * grit);
            let sifted = (0.16 + 0.42 * exp(-0.22 * max(above, 0.))) * lies * smoothstep(-0.45, 0.35, broad + 0.6 * fine + 0.3 * grit);
            // Slabs only lie in it. The filling between them is half earth.
            let depth = select(0.3 + 0.35 * tongue, 1.5 + tongue, filling);
            let drift = (1. - smoothstep(0., select(0.9, 2.6, filling), above - depth)) * select(0.72, 0.97, filling);
            paint = mix(paint, soil * mix(0.62, 1., lies), max(drift * mix(0.45, 1., lies), sifted));
            // What is left of the floor is under it altogether.
            paint = mix(paint, soil, 1. - smoothstep(0.2, 1.1, above - 0.25 * tongue));
            if filling && above > -1.2 {
                // It thins out to pebbles of concrete, never to an edge.
                let pebble = stone_grain(position.xz * 0.93 + 11.) + 0.5 * stone_grain(position.xz * 2.1);
                let left = 0.62 * above + 0.34 * tongue + 0.18;
                if left < 0.75 * (0.5 - pebble) { discard; }
                let bared = smoothstep(0.12, 0.34, pebble) * (1. - smoothstep(0.3, 1.6, above));
                paint = mix(paint, bare * mix(0.80, 1.1, moonlit), 0.6 * bared);
                // Every stone has a bright side and a shadow behind it.
                let behind = position.xz + vec2f(0.34, 0.26);
                let relief = mix(0.45, 1.5, smoothstep(0.4, 3., above));
                paint *= clamp(1. + relief * (pebble - stone_grain(behind * 0.93 + 11.) - 0.5 * stone_grain(behind * 2.1)), 0.45, 1.35);
            }
        }
        let ember = smoothstep(0.26, 0.48, broad + 0.3 * fine) * smoothstep(-0.1, 0.4, fine);
        if marked {
            // It still stands: its own paint, as far as the hits have left it.
            let worn = f32((model.texture_stage_uv_map.z >> 16u) & 255u) / 255.;
            paint = wall_marks(position, normal, uv, f32((model.texture_stage_uv_map.z >> 8u) & 255u) / 255., mix(whole, paint, worn));
        } else {
            emissive = emissive * 0.1 + ember * heat * heat * vec3f(2.3, 0.62, 0.11);
        }
    }
    // Weathered debris loses its paint, then breaks up in contiguous
    // patches, high edges first. Anchor the grain to the model so the
    // boundary is stable when the camera pans or a wreck is pushed.
    let finish = model.texture_stage_uv_map.z & 255u;
    if !FIELD_SKIN && (finish == 6u || (finish == 3u && ((model.texture_stage_uv_map.z >> 8u) & 65535u) > 0u)) {
        let age = select(bitcast<f32>(model.texture_stage_uv_map.y),
                         f32((model.texture_stage_uv_map.z >> 8u) & 65535u) / 65535., finish == 3u);
        let offset = position - model.model[3].xyz;
        let local = offset * mat3x3f(model.model[0].xyz, model.model[1].xyz, model.model[2].xyz);
        let q = (local.xz + local.y * vec2f(0.63, -1.17)) * select(0.45, 0.19, finish == 3u);
        let grain = stone_grain(q) + 0.36 * stone_grain(3.1 * q);
        let height = saturate(offset.y * select(0.18, 0.06, finish == 3u));
        let edge = 0.71 + 0.43 * grain - 0.24 * height - 1.04 * age;
        // Heaps settle into the ground whole. They only lose their colours.
        if edge <= 0. && finish != 3u { discard; }
        var ash = vec3f(0.17, 0.155, 0.138) * (1. + 0.48 * grain + 0.25 * saturate(normal.y));
        var cover = smoothstep(0., 0.46, age) * (1. - smoothstep(0., 0.62, edge));
        if finish == 3u {
            // Heaps crumble into the ground they lie on, stone by stone:
            // its colour, and still the light and dark of every piece.
            let ground = unpack4x8unorm(model.texture_stage_uv_map.y).rgb * burnt_ground(model.texture_stage_uv_map.z);
            let shade = dot(paint, vec3f(0.30, 0.59, 0.11)) / max(dot(ground, vec3f(0.30, 0.59, 0.11)), 0.03);
            ash = mix(ash * 1.7, ground * 0.9, 0.72) * clamp(0.45 + 0.6 * shade, 0.5, 1.25);
            cover *= 0.85;
        }
        paint = mix(paint, ash, cover);
        emissive *= 1. - age;
    }
    if !FIELD_SKIN && (model.texture_stage_uv_map.z & 255u) == 4u {
        // A man of ash: grey crust over cracks that still glow. Past a
        // quarter he comes apart from the head down, flake by flake.
        let gone = saturate((bitcast<f32>(model.texture_stage_uv_map.y) - 0.25) / 0.6);
        let fresh = 1. - saturate(bitcast<f32>(model.texture_stage_uv_map.y) / 0.25);
        let q = position.xz * 1.7 + position.y * vec2f(1.07, -1.99);
        let flake = stone_grain(q) + 0.6 * stone_grain(q * 2.3);
        let left = 1. - gone * 1.7 + 0.5 * flake - 0.05 * (position.y - model.model[3].y);
        if gone > 0. && left < 0.15 { discard; }
        paint = vec3f(0.085, 0.083, 0.082) * (1. + 0.9 * flake + 0.5 * saturate(normal.y));
        let crack = 1. - smoothstep(0.02, 0.13, abs(flake));
        emissive = vec3f(2.2, 0.55, 0.09) * (crack * fresh * fresh * 0.22 + select(0., 1. - smoothstep(0.15, 0.32, left), gone > 0.));
    }
    if !FIELD_SKIN && (model.texture_stage_uv_map.z & 255u) == 5u {
        // A plan, not a building: no team colours, so that red always and
        // only means that nothing can stand here. Light of its own, so that it
        // reads the same on snow, on sand and at night.
        let blocked = bitcast<f32>(model.texture_stage_uv_map.y);
        let shade = 0.34 + 0.80 * max(paint.r, max(paint.g, paint.b));
        // A drawing on squared paper, with the edges inked in.
        let cells = abs(fract(vec3f(position.x, position.y - model.model[3].y, position.z) / 6.) - 0.5);
        let ruled = 1. - smoothstep(0.035, 0.085, 0.5 - max(cells.x * step(abs(normal.x), 0.7), max(cells.y * step(abs(normal.y), 0.7), cells.z * step(abs(normal.z), 0.7))));
        let facing_us = abs(dot(normal, view_dir));
        let inked = smoothstep(0.55, 0.05, facing_us);
        let tint = mix(vec3f(0.18, 0.60, 0.95), vec3f(0.98, 0.17, 0.10), blocked);
        let light = mix(vec3f(0.55, 0.88, 1.), vec3f(1., 0.50, 0.38), blocked);
        paint = tint * shade;
        emissive = tint * 0.34 * shade + light * (0.34 * ruled + 0.55 * inked);
    }
    if !FIELD_SKIN && (model.texture_stage_uv_map.z & 255u) == 7u {
        // Finished: a gleam runs up the fresh walls once.
        let above = position.y - bitcast<f32>(model.texture_stage_uv_map.y);
        let strength = f32((model.texture_stage_uv_map.z >> 8u) & 255u) / 255.;
        let band = exp(-above * above * 0.05) + 0.35 * exp(-max(-above, 0.) * 0.10) * step(above, 0.);
        emissive += vec3f(1.0, 0.86, 0.58) * (band * strength * (0.30 + 0.70 * layers.diffuse));
    }
    if !FIELD_SKIN && camera.eye_position.w > 1.5 && (model.texture_stage_mask.w & (1u << 13u)) != 0u {
        paint = stone_finish(position, normal, paint);
    }
    // VertexMaterialClass::UseLighting off means prelit vertex colors.
    if (model.texture_stage_mask.w & (1u << 10u)) == 0u {
        return paint + env_contrib + emissive;
    }
    var ambient = lighting.ambient_color.xyz;
    var reflected = env_contrib;
    if enhanced {
        // Cool skylight on roofs and warm ground bounce under overhangs.
        // Both draw from the map's ambient light, including at night.
        let sky = saturate(0.5 + 0.5*normal.y);
        let hemi = mix(vec3f(0.94,0.87,0.80), vec3f(1.05,1.11,1.18), sky);
        ambient *= hemi;
        // Open shade is filled by the sky, and silhouettes catch it.
        ambient = painted_tint(ambient, vec3f(0.97, 1.01, 1.06));
        ambient *= mix(vec3f(1.05, 1.03, 1.00), vec3f(1.14, 1.19, 1.24), sky);
        let rim = smoothstep(0.46, 0.80, 1.0 - cos_theta) * smoothstep(-0.25, 0.55, normal.y);
        reflected += rim * (0.16 + 0.42 * layers.diffuse) * lighting.ambient_color.xyz
            * vec3f(0.92, 1.04, 1.12) * (1.0 - 0.6 * damage);
        if (model.texture_stage_mask.w & (1u << 13u)) != 0u {
            ambient *= 1. + 0.38 * (1. - sky);
        }
        if camera.eye_position.w > 2.5 {
            // Keep lamps and local fire warm. Only the indirect term and
            // silhouettes borrow the night sky's cooler hue.
            let moon = saturate(dot(normal, vec3f(-0.48, 0.80, 0.36)));
            ambient *= mix(vec3f(0.91, 0.99, 1.06), vec3f(0.98, 1.11, 1.28), moon);
            reflected += ambient * layers.diffuse * vec3f(0.12, 0.31, 0.55) * fresnel;
        } else {
            // A little diffuse bounce under awnings and on back faces.
            // Scale with map ambient so unlit interiors can stay dark.
            let shade = 1.0 - smoothstep(0.04, 0.38, luminance(diffuse_sum));
            ambient += vec3f(0.16, 0.13, 0.10) * luminance(ambient) * shade * (1.0 - 0.7*sky);
        }
        diffuse_sum += local_light_rolloff(local_diffuse);
        if damage > 0.0 {
            // Use the authored burn pattern as a cavity mask. It follows
            // falling debris and animated parts without world-space swimming.
            let value = dot(paint, vec3f(0.25, 0.55, 0.20));
            let soot = 1.0 - smoothstep(0.04, 0.52, value);
            let ash = smoothstep(0.25, 0.77, value) * sky;
            paint = mix(paint, vec3f(value), damage * (0.18 + 0.22 * soot));
            paint *= 1.0 + damage * (0.13 * ash - 0.34 * soot);
            // Keep breakup fixed to the model as debris moves. Concentrate
            // powder on upward-facing rubble, with soot on sheltered faces.
            let local = (position - model.model[3].xyz) * mat3x3f(
                model.model[0].xyz, model.model[1].xyz, model.model[2].xyz);
            let grit = stone_grain(local.xz * 0.91 + local.y * vec2f(0.57, -0.36));
            // Snow variants carry their own damage state. Keep roof thaw
            // local to bright upward faces, independent of heat a floor below.
            if (model.texture_stage_mask.w & 65536u) != 0u {
                let snow = smoothstep(0.42, 0.78, min(paint.r, min(paint.g, paint.b)))
                    * smoothstep(0.34, 0.88, normal.y);
                let melt = smoothstep(0.12, 0.93, damage + 0.48 * (grit - 0.5));
                paint *= mix(vec3f(1.), vec3f(0.47, 0.54, 0.61), snow * melt);
            }
            let deposit = smoothstep(0.56, 0.98, sky + grit * 0.32) * damage * damage;
            paint = mix(paint, vec3f(0.33, 0.29, 0.25) * (0.86 + grit), deposit * 0.34);
        }
        // Reduce indirect fill in painted recesses and recover broad sky
        // reflections on polished panels. Leave emissive windows untouched.
        let tone = dot(paint, vec3f(0.25, 0.55, 0.20));
        let recess = (1. - smoothstep(0.04, 0.42, tone)) * (1. - sky * 0.65);
        ambient *= 1. - 0.21 * recess;
        // Let polished trim keep its sky reflection, while matte paint
        // and rubber pick up a wider, dimmer highlight. Keep black masks.
        let polished = gloss * smoothstep(0.08, 0.64, specular_strength);
        let dust = sky * sky * (1. - polished) * (1. - damage);
        let sheen = specular_tint * specular_strength * (1. - 0.48 * recess)
            * (1. - 0.35 * dust);
        paint += vec3f(0.023, 0.017, 0.011) * dust * recess;
        reflected += sheen * clearcoat * (0.16 * shadow);
        let ray = reflect(-view_dir,normal);
        let width = mix(0.56, 0.07, polished);
        let horizon = smoothstep(-width, width, ray.y);
        let sky_color = mix(vec3f(0.58,0.46,0.37), vec3f(0.66,0.83,1.0), horizon);
        reflected += sheen * ambient * sky_color * (0.10 + 0.11*polished + 0.58*fresnel + 0.22*gloss*horizon);
        // A subtle grazing response on painted edges. Tint with the original
        // diffuse color so faction paint stays identifiable.
        reflected += layers.diffuse * ambient * ((0.12 + 0.19 * gloss) * fresnel);
    }
    var lit = paint * (ambient + diffuse_sum * shadow) + specular * shadow + reflected;
    if enhanced {
        // Authored emissive layers are added afterwards and stay untouched.
        lit = highlight_rolloff(lit);
    }
    if enhanced && lighting.fog_params.z <= 0.0 {
        let haze = 0.125 * smoothstep(360.0, 940.0, distance(camera.eye_position.xyz, position));
        lit = mix(lit, lighting.ambient_color.xyz * vec3f(0.62,0.72,0.86), haze);
    }
    return lit + emissive;
}
