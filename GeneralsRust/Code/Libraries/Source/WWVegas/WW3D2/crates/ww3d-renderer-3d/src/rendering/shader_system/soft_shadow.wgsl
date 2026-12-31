// Enhanced soft edges for the stencil shadow volumes.
//
// Sample the two aspects of the scene attachment directly. The horizontal
// filter averages the same nonzero stencil samples as a bilinear mask.
struct Params {
    color: vec4f, // shadow tint
    blur: vec4f,  // x = tap spacing, y = attachment pixels per mask texel
    rect: vec4f, // inclusive minimum, exclusive maximum in full pixels
};
@group(0) @binding(4) var stencil: texture_2d<u32>;
@group(0) @binding(0) var depth: texture_depth_2d;
@group(0) @binding(1) var source: texture_2d<f32>;
@group(0) @binding(2) var linear_sampler: sampler;
@group(0) @binding(3) var<uniform> params: Params;

@vertex
fn triangle(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    let xy = array<vec2f,3>(vec2f(-1,-1),vec2f(3,-1),vec2f(-1,3));
    return vec4f(xy[i],0,1);
}

// Each tap straddles two rows. Clamp to the attachment first, then
// treat samples outside the caster rectangle as unshadowed.
fn column(x: i32, y: vec2i, width: i32) -> f32 {
    let col = clamp(x, 0, width - 1);
    let rect = vec4i(params.rect);
    if col < rect.x || col >= rect.z { return 0.; }
    let visible = (y >= vec2i(rect.y)) & (y < vec2i(rect.w));
    let counts = vec2u(textureLoad(stencil, vec2i(col, y.x), 0).r,
                       textureLoad(stencil, vec2i(col, y.y), 0).r);
    let coverage = select(vec2f(0.), vec2f(0.5), visible & (counts != vec2u(0)));
    return coverage.x + coverage.y;
}

// Relative inverse-depth difference equals the relative view-depth
// difference, so the edge stop is independent of near/far planes and zoom.
fn same_surface(a: f32, b: f32) -> f32 {
    return 1.0 - smoothstep(0.015, 0.05, abs(a-b)/max(max(a,b),1e-6));
}
// Nine-tap Gaussian (sigma ~2) in five bilinear reads.
const OFFSETS = array<f32,2>(1.3846154, 3.2307692);
const WEIGHTS = array<f32,2>(0.31621622, 0.07027027);
const CENTER = 0.22702703;

fn inverse_depth(full: vec2f) -> f32 {
    let size = vec2i(textureDimensions(depth));
    return 1.0 - textureLoad(depth, clamp(vec2i(floor(full)), vec2i(0), size - 1), 0);
}
// Full-resolution coverage to half resolution, horizontally. A half-res
// pixel covers a 2x2 block; bilinear reads at the block corner average it.
@fragment
fn blur_x(@builtin(position) p: vec4f) -> @location(0) vec4f {
    let full = vec2i(textureDimensions(stencil));
    let at = 2.0 * p.xy;
    let center_depth = inverse_depth(at - 0.5);
    let d = 2.0 * params.blur.x;
    let rows = min(vec2i(i32(at.y) - 1, i32(at.y)), vec2i(full.y - 1));
    let center = 0.5 * (column(i32(at.x) - 1, rows, full.x) + column(i32(at.x), rows, full.x));
    let x = floor(vec4f(at.x) + vec4f(-OFFSETS[0], OFFSETS[0], -OFFSETS[1], OFFSETS[1]) * d) + 0.5;
    var taps: vec4f;
    for (var i = 0; i < 4; i++) {
        taps[i] = column(i32(x[i]), rows, full.x);
    }
    if all(taps == vec4f(center)) { return vec4f(center, center_depth, 0., 0.); }
    var sum = center * CENTER;
    var total = CENTER;
    for (var i = 0; i < 4; i++) {
        let w = WEIGHTS[i / 2] * same_surface(center_depth, inverse_depth(vec2f(x[i], at.y - 0.5)));
        sum += taps[i] * w;
        total += w;
    }
    return vec4f(sum / total, center_depth, 0.0, 0.0);
}
// Half resolution, vertically. G carries each texel's inverse depth.
@fragment
fn blur_y(@builtin(position) p: vec4f) -> @location(0) vec4f {
    let size = vec2f(textureDimensions(source));
    let center = textureLoad(source, vec2i(p.xy), 0).rg;
    let d = params.blur.x / size.y;
    let uv = p.xy / size;
    // Read all four neighbors before weighting. Most of the screen has
    // uniform coverage, including the solid cores of large shadows.
    let a = textureSampleLevel(source, linear_sampler, uv - vec2f(0., OFFSETS[0] * d), 0.).rg;
    let b = textureSampleLevel(source, linear_sampler, uv + vec2f(0., OFFSETS[0] * d), 0.).rg;
    let c = textureSampleLevel(source, linear_sampler, uv - vec2f(0., OFFSETS[1] * d), 0.).rg;
    let e = textureSampleLevel(source, linear_sampler, uv + vec2f(0., OFFSETS[1] * d), 0.).rg;
    let coverage = vec4f(a.r, b.r, c.r, e.r);
    if all(coverage == vec4f(center.r)) { return vec4f(center.r, 0., 0., 0.); }
    let depths = vec4f(a.g, b.g, c.g, e.g);
    var sum = center.r * CENTER;
    var total = CENTER;
    for (var i = 0; i < 4; i++) {
        let w = WEIGHTS[i / 2] * same_surface(center.g, depths[i]);
        sum += coverage[i] * w;
        total += w;
    }
    return vec4f(sum / total, 0., 0., 0.);
}

// Multiplied into the scene (src = dst colour, dst = zero), like the hard fill.
@fragment
fn composite(@builtin(position) p: vec4f) -> @location(0) vec4f {
    let extent = params.blur.y * vec2f(textureDimensions(source));
    let m = textureSampleLevel(source, linear_sampler, p.xy / extent, 0.0).r;
    if m <= 0.0 { discard; }
    return vec4f(mix(vec3f(1.0), params.color.rgb, m), 1.0);
}
