// Sunlit soil and the hot, dense base share a moving density field. Each
// puff is a cross section through a rolling lobe, with a short optical path
// at its silhouette. No sampled flame, smoke atlas or screen-space clock.
@fragment
fn fs_soil(input: VertexOutput) -> @location(0) vec4f {
    let p = input.tex_coord - 0.5;
    let phase = input.world_position;
    let heat = saturate(input.color.a);
    let rise = phase.z * 3.7 + 0.24 * (1.0 - heat);
    let q = p * 4.6 + phase.xy * 19.0 - input.sky_dir * rise;
    let roll = vec2f(wisp_noise(q), wisp_noise(q.yx + 5.91));
    let flow = q + 0.88 * roll;
    let fold = wisp_noise(flow * 2.18 - rise * 0.37);
    let grit = wisp_noise(vec2f(flow.x - flow.y, flow.x + flow.y) * 3.45);
    let warped = p + 0.165 * roll;
    let r = length(warped) - 0.21 * fold - 0.079 * grit;
    let thickness = saturate(1.0 - 5.6 * r * r);
    let edge = 1.0 - smoothstep(0.32, 0.495, length(p));
    let density = edge * thickness * thickness * max(0., 0.86 + 1.36 * fold + 0.81 * grit);
    let shadow = wisp_noise(flow * 2.18 + 0.57 * input.sky_dir - rise * 0.37);
    let opacity = smoke_coverage(input.alpha * density * contact(input, input.position.z));
    if opacity == 0. { discard; }
    let daylight = 0.98 - 0.39 * thickness + 0.62 * (fold - shadow) + 0.26 * grit;
    // The same cloud that occludes the ground scatters its flash. Keep
    // dense folds luminous near a source without bleaching unlit sediment.
    let energy = incident(input.scatter_pos);
    let pigment = input.color.rgb * daylight;
    let path = 0.84 + thickness * (0.52 + 0.36 * (fold - shadow));
    let soil = pigment + (1.0 - saturate(pigment)) * saturate(energy * path);
    // Thin edges cool first. Flame breaks up along the very same folds
    // that remain visible once only suspended sediment is left.
    // Dense curls occlude the flash. Thin gaps and the rim of each
    // fold stay hot while the moving mass darkens against the light.
    let cavity = saturate(0.46 + 1.35 * (shadow - fold) + 0.54 * grit);
    let core = heat * thickness * (0.19 + 1.68 * cavity * cavity);
    let fire = mix(vec3f(1.7, 0.47, 0.08), vec3f(2.7, 2.25, 1.44), smoothstep(0.15, 0.82, core));
    return vec4f(mix(soil, fire, smoothstep(0., 0.34, core)), opacity);
}

// One rigid, irregular chip per simulated trajectory. The lit face tracks
// skylight as the chip turns. Filter subpixel silhouettes by projected size.
@fragment
fn fs_grain(input: VertexOutput) -> @location(0) vec4f {
    let p = input.tex_coord - 0.5;
    let seed = input.world_position.xy;
    let grain = wisp_noise(p * 13.0 + seed * 29.0);
    let facet = max(max(abs(p.x), abs(p.y)), abs(p.x + p.y * 0.73) * 0.83);
    let distance = mix(facet, length(p), 0.42 + 0.37 * seed.y) - (0.10 + 0.045 * seed.x + 0.068 * grain);
    let aa = max(0.006, 0.6 * fwidth(distance));
    let coverage = 1.0 - smoothstep(-aa, aa, distance);
    let lit = smoothstep(-0.09, 0.11, dot(p, input.sky_dir) + grain * 0.06);
    let soil = input.color.rgb * (0.34 + 0.39 * lit + 0.21 * grain + 0.16 * seed.y);
    let light = 0.26 * incident(input.scatter_pos);
    // Solid grains use the opaque depth test and the local slope. The soft
    // scene-depth blend for smoke would erase them just before they land.
    let heat = saturate(input.color.a - 1.);
    let axis = vec2f(cos(input.world_position.z), sin(input.world_position.z));
    let back = clamp(-dot(p, axis), 0., 0.31 * heat);
    let radial = p + axis * back;
    let wake = exp2(-220. * dot(radial, radial) - 8. * back);
    let glow = heat * (wake + 0.33 * exp2(-38. * dot(p, p)));
    let alpha = max(coverage, glow) * smoothstep(0., 1., input.clearance) * saturate(input.alpha * 1.65);
    let ember = vec3f(2.4, 0.74 + heat, 0.16 + heat * heat);
    return vec4f(mix(soil + light, ember, saturate(glow * 2.4)), alpha);
}
