// Half-resolution volumetric smoke support: checkerboard depth downsample
// and the depth-aware bilateral composite back onto the full-res target.

@vertex
fn vs_fullscreen(@builtin(vertex_index) idx: u32) -> @builtin(position) vec4f {
    // Single fullscreen triangle: (-1,-1), (3,-1), (-1,3).
    let xy = vec2f(f32((idx << 1u) & 2u), f32(idx & 2u));
    return vec4f(xy * 2.0 - 1.0, 0.0, 1.0);
}

@group(0) @binding(0) var ds_full_depth: texture_depth_2d;

// Standard-Z checkerboard min/max: odd output texels keep the nearest
// (max) depth of the 2x2 full-res footprint, even texels the farthest
// (min), so neither the volumetric nor the composite pass systematically
// favors foreground or background.
@fragment
fn fs_downsample_depth(@builtin(position) pos: vec4f) -> @builtin(frag_depth) f32 {
    let full_dims = vec2i(textureDimensions(ds_full_depth));
    let base = vec2i(pos.xy) * 2;
    let d00 = textureLoad(ds_full_depth, clamp(base, vec2i(0), full_dims - 1), 0);
    let d10 = textureLoad(ds_full_depth, clamp(base + vec2i(1, 0), vec2i(0), full_dims - 1), 0);
    let d01 = textureLoad(ds_full_depth, clamp(base + vec2i(0, 1), vec2i(0), full_dims - 1), 0);
    let d11 = textureLoad(ds_full_depth, clamp(base + vec2i(1, 1), vec2i(0), full_dims - 1), 0);
    let odd = ((u32(pos.x) + u32(pos.y)) & 1u) != 0u;
    return select(min(min(d00, d10), min(d01, d11)), max(max(d00, d10), max(d01, d11)), odd);
}

@group(0) @binding(0) var half_color: texture_2d<f32>;
@group(0) @binding(1) var half_depth: texture_depth_2d;
// The composite pass uses its own group layout, so the full-resolution
// depth binding may reuse slot 2 here without disturbing the downsample
// binding above.
@group(0) @binding(2) var comp_full_depth: texture_depth_2d;

// Weighted bilateral upsample of the half-res premultiplied volumetric
// target. Depth-distant neighbors lose weight quadratically, so smoke
// cannot bleed across foreground silhouettes.
@fragment
fn fs_composite(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let full_d = textureLoad(comp_full_depth, vec2i(pos.xy), 0);
    let full_dims = vec2f(textureDimensions(comp_full_depth));
    let half_dims = vec2f(textureDimensions(half_color));
    let hc = pos.xy * (half_dims / full_dims) - 0.5;
    let base = vec2i(floor(hc));
    let f = fract(hc);
    let b = vec4f(
        (1.0 - f.x) * (1.0 - f.y),
        f.x * (1.0 - f.y),
        (1.0 - f.x) * f.y,
        f.x * f.y,
    );
    let offsets = array<vec2i, 4>(vec2i(0, 0), vec2i(1, 0), vec2i(0, 1), vec2i(1, 1));
    var sum_col = vec4f(0.0);
    var sum_w = 0.0;
    let limit = vec2i(half_dims) - 1;
    for (var i = 0; i < 4; i++) {
        let c = clamp(base + offsets[i], vec2i(0), limit);
        let hd = textureLoad(half_depth, c, 0);
        let dz = abs(full_d - hd);
        let w = b[i] / (1e-5 + dz * dz * 1.0e7);
        sum_col += w * textureLoad(half_color, c, 0);
        sum_w += w;
    }
    let out = sum_col / max(sum_w, 1e-8);
    // Fully transmitting empty volume contributes nothing; skip the write.
    if out.a >= 0.9999 && dot(out.rgb, out.rgb) <= 1e-8 {
        discard;
    }
    return out;
}
