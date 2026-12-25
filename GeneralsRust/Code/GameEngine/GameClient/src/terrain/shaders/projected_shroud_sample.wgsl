struct ShroudParams {
    origin: vec2<f32>,
    cell_size: f32,
    enabled: f32,
    tex_size: vec2<f32>,
    enhanced: f32,
    _pad: f32,
    tint: vec4<f32>,
}

fn tinted_shroud_texel(
    mask: texture_2d<f32>, tint: vec3<f32>, position: vec2<i32>, last: vec2<i32>,
) -> vec3<f32> {
    let level = textureLoad(mask, clamp(position, vec2<i32>(0), last), 0).r;
    // W3DShroud makes fully clear texels white and tints the others before filtering.
    return select(level * tint, vec3<f32>(1.0), level == 1.0);
}

// Cubic B-spline reconstruction. Pair adjacent weights so the GPU performs
// a 4x4 positive filter with four bilinear samples, shared by every surface.
// Unlike bilinear interpolation the slope is continuous across cell seams.
fn fog_visibility(mask: texture_2d<f32>, s: sampler, uv: vec2f, size: vec2f) -> f32 {
    let p = uv * size - 0.5;
    let f = fract(p);
    let g = 1.0 - f;
    let a = g * g * g * (1.0 / 6.0);
    let d = f * f * f * (1.0 / 6.0);
    let low = a + (4.0 - 6.0 * f * f + 3.0 * f * f * f) * (1.0 / 6.0);
    let high = 1.0 - low;
    let base = floor(p) + 0.5;
    let lo = (base - a / low) / size;
    let hi = (base + 1.0 + d / high) / size;
    let top = mix(textureSampleLevel(mask, s, lo, 0.).r,
                  textureSampleLevel(mask, s, vec2f(hi.x, lo.y), 0.).r, high.x);
    let bottom = mix(textureSampleLevel(mask, s, vec2f(lo.x, hi.y), 0.).r,
                     textureSampleLevel(mask, s, hi, 0.).r, high.x);
    return mix(top, bottom, high.y);
}

fn sample_projected_shroud(
    mask: texture_2d<f32>, mask_sampler: sampler, shroud: ShroudParams, world_xz: vec2<f32>,
) -> vec3<f32> {
    if (shroud.enabled < 0.5 || shroud.cell_size <= 0.0001 || shroud.tex_size.x < 1.0) {
        return vec3<f32>(1.0);
    }
    let uv = (world_xz - shroud.origin) / (shroud.cell_size * shroud.tex_size);
    let tint = shroud.tint.rgb;
    if shroud.enhanced > 0.5 {
        let level = fog_visibility(mask, mask_sampler, uv, shroud.tex_size);
        // A tinted map must not snap from fully tinted to white on the
        // last byte of a reveal. Keep the authored color in deep shadow.
        let color = mix(tint, vec3f(1.), smoothstep(0.55, 1., level));
        let lift = select(0., 0.84, shroud.tint.w > 0.5 && all(tint == vec3f(1.)));
        return color * (level + lift * level * (1. - level));
    }
    if all(tint == vec3<f32>(1.0)) {
        return vec3f(textureSampleLevel(mask, mask_sampler, uv, 0.).r);
    }

    let texel = uv * shroud.tex_size - vec2<f32>(0.5);
    let base = vec2<i32>(floor(texel));
    let weight = fract(texel);
    let last = vec2<i32>(shroud.tex_size) - vec2<i32>(1);
    let top = mix(tinted_shroud_texel(mask, tint, base, last), tinted_shroud_texel(mask, tint, base + vec2<i32>(1, 0), last), weight.x);
    let bottom = mix(tinted_shroud_texel(mask, tint, base + vec2<i32>(0, 1), last), tinted_shroud_texel(mask, tint, base + vec2<i32>(1, 1), last), weight.x);
    return mix(top, bottom, weight.y);
}
