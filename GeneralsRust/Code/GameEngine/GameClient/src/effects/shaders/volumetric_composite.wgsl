// Half-resolution volumetric depth downsample and depth-aware bilateral
// upsample + Beer-Lambert optical thickness composite.
//
// Entry points share non-overlapping bindings so a single shader module backs
// both passes (each pipeline layout exposes only the bindings its entry reads):
//   @binding(0) half_color   (fs_composite)
//   @binding(1) half_depth   (fs_composite)
//   @binding(2) opaque_depth (fs_downsample_depth, fs_composite)
//   @binding(3) params       (fs_downsample_depth, fs_composite)

struct VolumetricParams {
    // xy = full-res dimensions, zw = half-res dimensions (ceil(full / 2)).
    sizes: vec4u,
    // x = Beer-Lambert density scale (1.0 = exact combined optical depth)
    // y = exponential highlight rolloff knee
    // z = subtle dense-smoke self-shadowing strength
    // w = reserved
    curve: vec4f,
    // rgb = representative active flash tint, w = scatter gain (0 when unlit)
    fire_glow: vec4f,
    // x = relative inverse-depth smoothstep min, y = max,
    // z = full-res pixels per texel, w = 1 when marched gas is present
    depth_edge: vec4f,
    rows: array<vec4u, 8>,
};

@group(0) @binding(0) var half_color: texture_2d<f32>;
@group(0) @binding(1) var half_depth: texture_depth_2d;
@group(0) @binding(2) var opaque_depth: texture_depth_2d;
@group(0) @binding(3) var<uniform> params: VolumetricParams;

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

// Downsample the full-res depth footprint of one texel to its closest depth (standard Z:
// near = 0, far = 1). Using min depth lets the half-res volumetric pass reject
// smoke occluded by foreground geometry and guarantees no mixed edge texel ever
// stores background smoke behind a foreground silhouette.
@fragment
fn fs_downsample_depth(@builtin(position) pos: vec4f) -> @builtin(frag_depth) f32 {
    let max_coord = vec2i(params.sizes.xy) - vec2i(1);
    let scale = i32(params.depth_edge.z);
    let base = vec2i(pos.xy) * scale;
    var closest = 1.0;
    for (var y = 0; y < scale; y++) {
        for (var x = 0; x < scale; x++) {
            closest = min(closest, textureLoad(opaque_depth, min(base + vec2i(x, y), max_coord), 0));
        }
    }
    return closest;
}

// Relative inverse-depth difference mirrors view-depth ratio across perspective
// zooms and handles orthographic/identity test projections uniformly.
fn same_surface(full_depth: f32, sample_depth: f32, edge_min: f32, edge_max: f32) -> f32 {
    let inv_full = 1.0 - full_depth;
    let inv_sample = 1.0 - sample_depth;
    let rel = abs(inv_full - inv_sample) / max(max(inv_full, inv_sample), 1e-6);
    return 1.0 - smoothstep(edge_min, edge_max, rel);
}

fn bilateral_sample(pos: vec2f) -> vec4f {
    let full_size = vec2f(params.sizes.xy);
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

    let c00 = textureLoad(half_color, p00, 0);
    let c10 = textureLoad(half_color, p10, 0);
    let c01 = textureLoad(half_color, p01, 0);
    let c11 = textureLoad(half_color, p11, 0);

    // Fast exit for clear sky/terrain pixels with zero volumetric contribution.
    let csum = c00 + c10 + c01 + c11;
    if max(max(csum.r, csum.g), max(csum.b, csum.a)) <= 1e-4 {
        return vec4f(0.0);
    }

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
        return mix(mix(c00, c10, wx.y), mix(c01, c11, wx.y), wy.y);
    }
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
    var sum = vec4f(0.0);
    var total = 0.0;
    for (var y = 0; y < 4; y++) {
        for (var x = 0; x < 4; x++) {
            let p = clamp(vec2i(mid) + vec2i(x, y) - vec2i(1), vec2i(0), half_max);
            let inv = 1.0 - textureLoad(half_depth, p, 0);
            let rel = abs(inv_full - inv) / max(max(inv_full, inv), 1e-6);
            // The floor matters only where no texel shares this surface. There a
            // plain average keeps edges from showing through thick gas.
            let w = wx[x] * wy[y] * (1.004 - smoothstep(params.depth_edge.x, params.depth_edge.y, rel));
            sum += textureLoad(half_color, p, 0) * w;
            total += w;
        }
    }
    return sum / total;
}

// Composite premultiplied half-res volumetric accumulation into the full-res
// scene using blend (One, OneMinusSrcAlpha). Overlapping plumes combine via
// Beer-Lambert optical thickness, subtle dense-core self-shadowing, shared
// flash rim-scattering, and a hue-preserving highlight rolloff.
@fragment
fn fs_composite(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    var raw: vec4f;
    if params.depth_edge.w > 0.5 {
        raw = gas_sample(pos.xy);
    } else {
        raw = bilateral_sample(pos.xy);
    }
    let raw_rgb = max(raw.rgb, vec3f(0.0));
    let a_safe = clamp(raw.a, 0.0, 0.9999);
    if a_safe <= 1e-4 && max(raw_rgb.r, max(raw_rgb.g, raw_rgb.b)) <= 1e-4 {
        discard;
    }

    // Recover combined optical depth from premultiplied transmittance:
    //   1 - A = prod(1 - a_i) = exp(-sum(tau_i))
    let optical_depth = -log(max(1.0 - a_safe, 1e-4));
    let coverage = 1.0 - exp(-optical_depth * max(params.curve.x, 0.01));

    // Scale premultiplied scattering by the adjusted Beer-Lambert curve while
    // leaving pure additive glows (alpha ~ 0) untouched.
    let cov_scale = mix(1.0, coverage / max(a_safe, 1e-4), smoothstep(0.0, 0.02, a_safe));
    var rgb = raw_rgb * cov_scale;

    // Dense, cooler overlapping smoke interiors gain subtle optical-depth
    // cohesion while thin wisps and incandescent fire cores stay unattenuated.
    let mean_luma = dot(rgb / max(coverage, 1e-4), vec3f(0.299, 0.587, 0.114));
    let smoke_mask = smoothstep(0.02, 0.15, coverage) * (1.0 - smoothstep(0.65, 1.15, mean_luma));
    let core_depth = smoothstep(0.8, 3.0, optical_depth);
    rgb *= 1.0 - params.curve.z * smoke_mask * core_depth;

    // Shared flash rim-scattering peaks along translucent overlapping edges.
    let rim_scatter = coverage * (1.0 - 0.65 * coverage) * smoke_mask;
    rgb += params.fire_glow.rgb * (params.fire_glow.w * rim_scatter);

    // Hue-preserving exponential shoulder (mirrors light_rolloff.wgsl) so
    // overlapping HDR fire/soil/glow layers never clip harshly to white.
    let knee = clamp(params.curve.y, 0.5, 0.99);
    let peak = max(rgb.r, max(rgb.g, rgb.b));
    if peak > knee {
        let span = max(1.0 - knee, 1e-4);
        let rolled = knee + span * (1.0 - exp(-(peak - knee) / span));
        rgb *= rolled / peak;
    }

    return vec4f(rgb, coverage);
}
