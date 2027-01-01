// Reduced-resolution volumetric depth downsample and depth-aware bilateral
// upsample + Beer-Lambert optical thickness composite.
//
// Entry points share non-overlapping bindings so a single shader module backs
// both passes (each pipeline layout exposes only the bindings its entry reads):
//   @binding(0) half_color   (fs_composite)
//   @binding(1) half_depth   (fs_composite)
//   @binding(2) opaque_depth (fs_downsample_depth, fs_composite)
//   @binding(3) params       (fs_downsample_depth, fs_composite)
//   @binding(4) linear       (fs_composite)
//   @binding(5) nearest      (fs_composite, depth gathers)

struct CloudShadow {
    center_strength: vec4f,
    inverse_reach: vec4f,
    rect: vec4f,
}

struct VolumetricParams {
    // xy = full-res dimensions, zw = volume grid dimensions.
    sizes: vec4u,
    // x = relative inverse-depth smoothstep min, y = max, z = pixel stride, w = marched medium
    depth_edge: vec4f,
    rows: array<vec4u, 8>,
    inverse_clip: mat4x4f,
    sun: vec4f,
    shadows: array<CloudShadow, 24>,
};

@group(0) @binding(0) var half_color: texture_2d<f32>;
@group(0) @binding(1) var half_depth: texture_depth_2d;
@group(0) @binding(2) var opaque_depth: texture_depth_2d;
@group(0) @binding(3) var<uniform> params: VolumetricParams;
@group(0) @binding(4) var linear: sampler;
// WebGPU does not accept a filtering sampler with a depth texture.
@group(0) @binding(5) var nearest: sampler;

// Emit one strip of occupied tiles per contiguous run. Matching normalized
// boundaries cover even odd-sized targets without seams or duplicate blending.
@vertex
fn vs_covered(@builtin(vertex_index) index: u32, @builtin(instance_index) tile: u32)
    -> @builtin(position) vec4f {
    let x = tile % 32u;
    let y = tile / 32u;
    let row = params.rows[y / 4u][y % 4u];
    let starts = row & ~(row << 1u);
    if (starts & (1u << x)) == 0u {
        return vec4f(2., 2., 0., 1.);
    }
    let width = countTrailingZeros(~(row >> x));
    let corners = array<vec2u, 6>(
        vec2u(0, 0), vec2u(1, 0), vec2u(0, 1),
        vec2u(0, 1), vec2u(1, 0), vec2u(1, 1),
    );
    let p = vec2u(x, y) + corners[index] * vec2u(width, 1);
    return vec4f(vec2f(p) * (2. / 32.) - 1., 0., 1.);
}

// Downsample the full-res depth footprint to its closest depth (standard Z:
// near = 0, far = 1). Using min depth lets the reduced-res volumetric pass reject
// smoke occluded by foreground geometry and guarantees no mixed edge texel ever
// stores background smoke behind a foreground silhouette.
//
// Marched gas takes the closest and the farthest in turn, like the squares of
// a chessboard. Ground seen between leaves, rails or window ledges is never the
// closest thing in its block, so with one kind alone it had no sample of its
// own and showed as dark specks in the smoke.
@fragment
fn fs_downsample_depth(@builtin(position) pos: vec4f) -> @builtin(frag_depth) f32 {
    let max_coord = vec2i(params.sizes.xy) - vec2i(1);
    let stride = i32(params.depth_edge.z);
    let base = vec2i(pos.xy) * stride;
    let d00 = textureLoad(opaque_depth, clamp(base, vec2i(0), max_coord), 0);
    let d10 = textureLoad(opaque_depth, clamp(base + vec2i(1, 0), vec2i(0), max_coord), 0);
    let d01 = textureLoad(opaque_depth, clamp(base + vec2i(0, 1), vec2i(0), max_coord), 0);
    let d11 = textureLoad(opaque_depth, clamp(base + vec2i(1, 1), vec2i(0), max_coord), 0);
    let closest = min(min(d00, d10), min(d01, d11));
    let cell = vec2i(pos.xy);
    let behind = params.depth_edge.w > 0.5 && ((cell.x + cell.y) & 1) == 1;
    let farthest = max(max(d00, d10), max(d01, d11));
    if stride == 2 { return select(closest, farthest, behind); }
    // Include the entire third row and column. A thin foreground unit
    // anywhere in the footprint must block light from behind it.
    let d20 = textureLoad(opaque_depth, min(base + vec2i(2, 0), max_coord), 0);
    let d21 = textureLoad(opaque_depth, min(base + vec2i(2, 1), max_coord), 0);
    let d02 = textureLoad(opaque_depth, min(base + vec2i(0, 2), max_coord), 0);
    let d12 = textureLoad(opaque_depth, min(base + vec2i(1, 2), max_coord), 0);
    let d22 = textureLoad(opaque_depth, min(base + vec2i(2, 2), max_coord), 0);
    return select(
        min(min(closest, d22), min(min(d20, d21), min(d02, d12))),
        max(max(farthest, d22), max(max(d20, d21), max(d02, d12))),
        behind,
    );
}

struct ShadowSample {
    @builtin(position) position: vec4f,
    @location(0) @interpolate(flat) center: vec4f,
    @location(1) @interpolate(flat) inverse_reach: vec4f,
}

@vertex
fn vs_shadow(@builtin(vertex_index) index: u32, @builtin(instance_index) instance: u32) -> ShadowSample {
    let cloud = params.shadows[instance];
    let uv = array<vec2f, 6>(vec2f(0,0),vec2f(1,0),vec2f(0,1),vec2f(0,1),vec2f(1,0),vec2f(1,1));
    let xy = mix(cloud.rect.xy, cloud.rect.zw, uv[index]);
    return ShadowSample(vec4f(xy, 0., 1.), cloud.center_strength, cloud.inverse_reach);
}

// Reuse the closest opaque surface in the existing reduced-resolution pass.
// Trace from that actual receiver toward the sun. A roof above a plume
// cannot be darkened by it, even if both occupy the same screen pixels.
@fragment
fn fs_shadow(input: ShadowSample) -> @location(0) vec4f {
    let z = textureLoad(opaque_depth, vec2i(input.position.xy), 0);
    if z >= 1. { discard; }
    let ndc = (input.position.xy / vec2f(params.sizes.zw) - 0.5) * vec2f(2., -2.);
    let world = params.inverse_clip * vec4f(ndc, z, 1.);
    if world.w <= 0. { discard; }
    let q = (world.xyz / world.w - input.center.xyz) * input.inverse_reach.xyz;
    let axis = params.sun.xyz * input.inverse_reach.xyz;
    let t = -dot(q, axis) / max(1e-12, dot(axis, axis));
    let closest = q + t * axis;
    let r2 = dot(closest, closest);
    let fade = 1. - smoothstep(0.42, 1., t * input.inverse_reach.w);
    let cover = (1. - smoothstep(0., 1., r2)) * smoothstep(0., 0.6, t * length(axis));
    let opacity = cover * fade * input.center.w;
    return vec4f(vec3f(0.09, 0.105, 0.13) * opacity, opacity);
}

fn bilateral_sample(pos: vec2f) -> vec4f {
    let full_size = vec2f(params.sizes.xy);
    // Empty space between lobes has no radiance or opacity in any
    // contributing tap. Avoid reading five depth samples there.
    let filtered = textureSampleLevel(half_color, linear, pos / full_size, 0.);
    if all(filtered == vec4f(0.)) { return filtered; }
    let half_size = vec2f(params.sizes.zw);
    let full_max = vec2i(params.sizes.xy) - vec2i(1);
    let half_max = vec2i(params.sizes.zw) - vec2i(1);

    let half_coord = (pos / full_size) * half_size - vec2f(0.5);
    let base = vec2i(floor(half_coord));
    let uv_frac = half_coord - vec2f(base);
    let wx = vec2f(1.0 - uv_frac.x, uv_frac.x);
    let wy = vec2f(1.0 - uv_frac.y, uv_frac.y);

    let p00 = clamp(base, vec2i(0), half_max);
    let p10 = clamp(base + vec2i(1, 0), vec2i(0), half_max);
    let p01 = clamp(base + vec2i(0, 1), vec2i(0), half_max);
    let p11 = clamp(base + vec2i(1, 1), vec2i(0), half_max);

    let full_depth = textureLoad(opaque_depth, clamp(vec2i(pos), vec2i(0), full_max), 0);
    let d00 = textureLoad(half_depth, p00, 0);
    let d10 = textureLoad(half_depth, p10, 0);
    let d01 = textureLoad(half_depth, p01, 0);
    let d11 = textureLoad(half_depth, p11, 0);

    let edge_min = params.depth_edge.x;
    let edge_max = params.depth_edge.y;
    let inv_full = 1.0 - full_depth;
    let dvec = vec4f(1.0 - d00, 1.0 - d10, 1.0 - d01, 1.0 - d11);
    let rel = abs(vec4f(inv_full) - dvec) / max(max(vec4f(inv_full), dvec), vec4f(1e-6));
    if all(rel <= vec4f(edge_min)) {
        // A smooth surface needs a single filtered fetch. Only silhouettes
        // pay for four explicit colour taps and depth-weighted reconstruction.
        return filtered;
    }
    let c00 = textureLoad(half_color, p00, 0);
    let c10 = textureLoad(half_color, p10, 0);
    let c01 = textureLoad(half_color, p01, 0);
    let c11 = textureLoad(half_color, p11, 0);
    let w00 = (wx.x * wy.x) * (1.0 - smoothstep(edge_min, edge_max, rel.x));
    let w10 = (wx.y * wy.x) * (1.0 - smoothstep(edge_min, edge_max, rel.y));
    let w01 = (wx.x * wy.y) * (1.0 - smoothstep(edge_min, edge_max, rel.z));
    let w11 = (wx.y * wy.y) * (1.0 - smoothstep(edge_min, edge_max, rel.w));
    let w_sum = w00 + w10 + w01 + w11;

    if w_sum > 1e-4 {
        return (c00 * w00 + c10 * w10 + c01 * w01 + c11 * w11) / w_sum;
    }

    // All four neighbors crossed a depth edge: pick the closest depth match,
    // refusing any background tap strictly farther than a foreground pixel so
    // background smoke never bleeds across foreground unit/building silhouettes.
    var tap_colors = array<vec4f, 4>(c00, c10, c01, c11);
    var tap_depths = array<f32, 4>(d00, d10, d01, d11);
    var best_idx = 0;
    var best_diff = 1e9;
    for (var i = 0; i < 4; i++) {
        let diff = abs((1.0 - tap_depths[i]) - inv_full);
        if diff < best_diff {
            best_diff = diff;
            best_idx = i;
        }
    }
    if tap_depths[best_idx] > full_depth + 1e-4 && best_diff > edge_max {
        return vec4f(0.0);
    }
    return tap_colors[best_idx];
}

// Upsample for marched gas: a 3x3 box, blended linearly between texels. The ray
// offsets average out exactly over 3x3 texels, so no dots are left.
fn gas_sample(pos: vec2f) -> vec4f {
    let half_max = vec2i(params.sizes.zw) - vec2i(1);
    let coord = pos / params.depth_edge.z - vec2f(0.5);
    let mid = floor(coord);
    let f = coord - mid;
    let wx = vec4f(1.0 - f.x, 1.0, 1.0, f.x) / 3.0;
    let wy = vec4f(1.0 - f.y, 1.0, 1.0, f.y) / 3.0;
    let inv_full = 1.0 - textureLoad(opaque_depth, vec2i(pos), 0);
    // Four gathers cover the full 4x4 footprint. On continuous surfaces
    // every bilateral multiplier is identical and cancels in the division.
    // Combine adjacent weights with hardware bilinear filtering there.
    let texel = 1.0 / vec2f(params.sizes.zw);
    let d0 = textureGather(half_depth, nearest, mid * texel);
    let d1 = textureGather(half_depth, nearest, (mid + vec2f(2., 0.)) * texel);
    let d2 = textureGather(half_depth, nearest, (mid + vec2f(0., 2.)) * texel);
    let d3 = textureGather(half_depth, nearest, (mid + vec2f(2.)) * texel);
    let lo = 1.0 - max(max(d0, d1), max(d2, d3));
    let hi = 1.0 - min(min(d0, d1), min(d2, d3));
    let tolerance = params.depth_edge.x;
    if all(vec4f(inv_full) - lo <= vec4f(tolerance * max(inv_full, 1e-6)))
        && all(hi - inv_full <= tolerance * max(hi, vec4f(1e-6))) {
        let left = 2.0 - f;
        let right = 1.0 + f;
        let a = (mid - 0.5 + 1.0 / left) * texel;
        let b = (mid + 1.5 + f / right) * texel;
        let top = textureSampleLevel(half_color, linear, a, 0.) * left.x
                + textureSampleLevel(half_color, linear, vec2f(b.x, a.y), 0.) * right.x;
        let bottom = textureSampleLevel(half_color, linear, vec2f(a.x, b.y), 0.) * left.x
                   + textureSampleLevel(half_color, linear, b, 0.) * right.x;
        return (top * left.y + bottom * right.y) / 9.0;
    }
    // Gather order is lower left, lower right, upper right, upper left.
    let depths = array<vec4f, 4>(vec4f(d0.wz, d1.wz), vec4f(d0.xy, d1.xy),
                                 vec4f(d2.wz, d3.wz), vec4f(d2.xy, d3.xy));
    var sum = vec4f(0.0);
    var total = 0.0;
    for (var y = 0; y < 4; y++) {
        // All four bilateral factors are independent. Keep row-major
        // accumulation and all sixteen taps at depth discontinuities.
        let inv = 1. - depths[y];
        let rel = abs(inv_full - inv) / max(max(vec4f(inv_full), inv), vec4f(1e-6));
        let w = wx * wy[y] * (1.004 - smoothstep(vec4f(tolerance), vec4f(params.depth_edge.y), rel));
        let py = clamp(i32(mid.y) + y - 1, 0, half_max.y);
        let px = clamp(vec4i(i32(mid.x)) + vec4i(-1, 0, 1, 2), vec4i(0), vec4i(half_max.x));
        sum += textureLoad(half_color, vec2i(px.x, py), 0) * w.x;
        sum += textureLoad(half_color, vec2i(px.y, py), 0) * w.y;
        sum += textureLoad(half_color, vec2i(px.z, py), 0) * w.z;
        sum += textureLoad(half_color, vec2i(px.w, py), 0) * w.w;
        total = total + w.x + w.y + w.z + w.w;
    }
    return sum / total;
}

// Premultiplied blending already integrates transmittance across the
// column. Light was evaluated at the material, including local pulses.
// A flash outside the cloud must never tint this entire attachment.
@fragment
fn fs_composite(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    var raw: vec4f;
    if params.depth_edge.w > 0.5 {
        raw = gas_sample(pos.xy);
    } else {
        raw = bilateral_sample(pos.xy);
    }
    var rgb = max(raw.rgb, vec3f(0.));
    let coverage = saturate(raw.a);
    if coverage <= 1e-4 && max(rgb.r, max(rgb.g, rgb.b)) <= 1e-4 { discard; }

    // Dense soot self-shadows. Optical depths 0.8 and 3.0 correspond
    // to coverages 0.551 and 0.950, avoiding a log/exp round trip.
    if coverage > 0.55 {
        let luma = dot(rgb, vec3f(0.299, 0.587, 0.114)) / coverage;
        let soot = 1. - smoothstep(0.65, 1.15, luma);
        rgb *= 1. - 0.12 * soot * smoothstep(0.551, 0.950, coverage);
    }
    let knee = 0.85;
    let peak = max(rgb.r, max(rgb.g, rgb.b));
    if peak > knee {
        let span = max(1.0 - knee, 1e-4);
        let rolled = knee + span * (1.0 - exp(-(peak - knee) / span));
        rgb *= rolled / peak;
    }

    return vec4f(rgb, coverage);
}
