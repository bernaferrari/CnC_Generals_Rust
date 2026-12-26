// wgpu analog of C++ setupJbaWaterShader / m_riverWaterPixelShader
// and m_trapezoidWaterPixelShader (W3DWater.cpp).
//
// t0 river/standing albedo, t1 waterSparkles, t2 waterNoise (camera-space
// + riverVOrigin scroll), t3 riverAlphaEdge. Do not implement MD type-2 bump-sea.


struct RiverParams {
    river_v_origin: f32,
    noise_repeat: f32,
    reflection: f32,
    is_trapezoid: f32,
    bed: vec4f,
    shore: vec4f,
}

struct WaterVertex {
    @location(0) position: vec3<f32>,
    @location(1) color: vec3<f32>,
    @location(2) tex_coords: vec2<f32>,
    @location(3) alpha: f32,
    @location(4) packed_c: u32,
    @location(5) depth: f32,
}

struct VertexOutput {
    @invariant @builtin(position) clip_position: vec4<f32>,
    @location(0) world_position: vec3<f32>,
    @location(1) color: vec3<f32>,
    @location(2) tex_coords: vec2<f32>,
    @location(3) alpha: f32,
    @location(4) depth: f32,
}

@group(0) @binding(0)
var<uniform> camera: Camera;

@group(1) @binding(0)
var river_texture: texture_2d<f32>;
@group(1) @binding(1)
var river_sampler: sampler;
@group(1) @binding(2)
var sparkle_texture: texture_2d<f32>;
@group(1) @binding(3)
var noise_texture: texture_2d<f32>;
@group(1) @binding(4)
var alpha_edge_texture: texture_2d<f32>;
@group(1) @binding(5)
var<uniform> river: RiverParams;
@group(1) @binding(6)
var bed_height: texture_2d<f32>;

// Match HeightMap::get_height_at, including its playable border and p0-p2
// diagonal. Interpolate signed height before applying the shoreline ramp.
fn water_column(p: vec3f) -> vec3f {
    let limit = vec2i(textureDimensions(bed_height)) - 1;
    let grid = clamp(p.xz * river.bed.x + river.bed.y, vec2f(0.), vec2f(limit));
    let lo = vec2i(grid);
    let hi = min(lo + 1, limit);
    let f = fract(grid);
    let a = textureLoad(bed_height, lo, 0).xy;
    let b = textureLoad(bed_height, vec2i(hi.x, lo.y), 0).xy;
    let c = textureLoad(bed_height, hi, 0).xy;
    let d = textureLoad(bed_height, vec2i(lo.x, hi.y), 0).xy;
    let h = a.x * (1. - max(f.x, f.y)) + c.x * min(f.x, f.y)
          + select(b.x, d.x, f.y > f.x) * abs(f.x - f.y);
    // The waterline and refraction follow the actual ground triangles.
    // Surf rolls over the bilinear bed, without inheriting their diagonals.
    let bed = mix(mix(a, b, f.x), mix(d, c, f.x), f.y);
    let depth = max(vec2f(0.), p.y - river.bed.z - vec2f(bed.x, h) * river.bed.w);
    return vec3f(depth.x, smoothstep(0.015, 0.12, bed.y), depth.y);
}

@group(3) @binding(0)
var shroud_texture: texture_2d<f32>;
@group(3) @binding(1)
var shroud_sampler: sampler;
@group(3) @binding(2)
var<uniform> shroud: ShroudParams;

@vertex
fn vs_main(vertex: WaterVertex) -> VertexOutput {
    var out: VertexOutput;
    out.world_position = vertex.position;
    out.clip_position = camera.view_proj * vec4<f32>(vertex.position, 1.0);
    out.color = water_diffuse(vertex.color);
    out.tex_coords = vertex.tex_coords;
    out.alpha = vertex.alpha;
    out.depth = vertex.depth;
    return out;
}

// C++ m_riverWaterPixelShader / m_trapezoidWaterPixelShader distilled:
// mul r0, v0, t0            -> base = vertex diffuse * river albedo
// mad r0.rgb, t1, t2, r0    -> sparkle * noise added to RGB
// river only: t3 (alpha edge) tints RGB and scales alpha.
// The V scroll lives in the baked vertex coordinate
// (-m_riverVOrigin + vScale*i + wobble, W3DWater.cpp:2834-2841), NOT here —
// the vertex phase is recomputed every frame from river_v_origin.
fn shade_water(in: VertexOutput) -> vec4<f32> {
    let flags = i32(camera.position.w);
    var uv = in.tex_coords;
    var weight = 0.30;
    var swell = vec3f(0.0);
    var col = vec4f(in.depth, 0., 1., 0.);
    var churn = 0.0;
    var rings = vec2f(0.0);
    var wave_uv_b = in.tex_coords * 0.73 + vec2f(river.river_v_origin * -0.18, river.river_v_origin * 0.22);
    let time = select(0.0, camera.time, (flags & 8) != 0);
    let p = in.world_position.xz;
    churn = water_churn(p);
    rings = vec2f(sin(dot(p, vec2f(0.37, 0.29)) - time * 4.7),
                  sin(dot(p, vec2f(-0.23, 0.44)) - time * 3.9));
    swell = water_swell(in.world_position.xz, time);
    var depth = in.depth;
    var coverage = in.alpha;
    var surf = mesh_surf(depth);
    if (river.is_trapezoid > 0.5 && river.bed.x > 0. && river.shore.x > 0.) {
        let column = water_column(in.world_position);
        depth = column.z;
        surf = column.xy;
        coverage = river.shore.y * smoothstep(0., river.shore.x, depth);
    }
    col = flash_column(in.world_position, depth);
    depth = col.x;
    let flow = water_flow(in.world_position, depth, swell);
    swell = vec3f(swell.xy - 0.047 * flow.xy + 0.03 * churn * rings, swell.z);
    if (river.is_trapezoid > 0.5) {
        var surface = wind_sea(in.world_position.xz, time, swell, flow);
        surface.slope += 0.6 * churn * rings;
        // With the bed bound, look up where the bent view ray lands.
        var bent = water_refracted_depth(depth, in.world_position, surface.slope);
        if (river.bed.x > 0. && river.shore.x > 0.) {
            let offset = water_refraction_offset(surface.slope, depth);
            bent = water_column(in.world_position + vec3f(offset.x, 0., offset.y)).z;
            if (col.w > 0.) { bent = max(0., bent - col.w); }
        }
        let water = living_water(WaterPoint(in.world_position, in.color, depth, bent, surf,
            saturate(churn + 0.6 * flow.z), time), surface);
        return vec4f(flash_water(water.rgb, col), water.a * col.z);
    }
    uv += swell.xy;
    weight = swell.z;
    wave_uv_b -= swell.yx;
    let t0_a = textureSample(river_texture, river_sampler, uv);
    let t0_b = textureSample(river_texture, river_sampler, wave_uv_b);
    let t0 = mix(t0_a, t0_b, weight);

    let t1 = textureSample(sparkle_texture, river_sampler, uv);
    // C++ stage 2: camera-space world XZ * NOISE_REPEAT_FACTOR + m_riverVOrigin
    // (setupJbaWaterShader texture transform, W3DWater.cpp:229-233).
    let noise_uv = in.world_position.xz * river.noise_repeat
        + vec2<f32>(river.river_v_origin, river.river_v_origin);
    let t2 = textureSample(noise_texture, river_sampler, noise_uv - swell.yx);

    var rgb = in.color * t0.rgb;
    var alpha = clamp(t0.a * in.alpha, 0.0, 1.0);
    // Keep the scrolling W3D sparkle texture, but light the facets facing
    // the same sun as the adjacent sea and fade unresolved glints.
    let to_eye = camera.position.xyz - in.world_position;
    let eye = to_eye * inverseSqrt(max(dot(to_eye, to_eye), 1e-4));
    let normal = normalize(vec3f(-swell.x, 1., -swell.y));
    let align = water_sun_alignment(normal, eye);
    let visible = 1. - saturate(length(fwidth(p)) * 0.16);
    let direct = smoothstep(0., 0.22, camera.sun_meadow.y) * select(1., 0.24, (flags & 16) != 0);
    let response = visible * direct * (0.27 + 0.73 * pow(align, 12.));
    let sparkle = t1.rgb * t2.rgb * 0.35 * response;

    var fringe = 0.0;
    if (river.is_trapezoid > 0.5) {
        // trapezoid: mad r0.rgb, t1, t2, r0
        rgb = rgb + sparkle;
    } else {
        // river: add r0.rgb, r0, t3 ; mul r0.a, r0, t3 ; add r0.rgb, r0, t1*t2
        // W3DWater.cpp:201,2843,2861: stage 3 uses u2 across the full width.
        // The albedo uses u1 across half the width and v1 is identical to v2.
        let edge_uv = vec2<f32>(in.tex_coords.x * 2.0, in.tex_coords.y);
        let t3 = textureSample(alpha_edge_texture, river_sampler, edge_uv);
        rgb = rgb + t3.rgb;
        alpha = alpha * t3.a;
        fringe = 4.0 * t3.a * (1.0 - t3.a);
        rgb = rgb + sparkle;
    }

    rgb = surface_response(rgb, in.world_position, t2.r - 0.5, col.x);
    let facets = dot(t1.rgb * t2.rgb, vec3f(0.3333));
    let glint = smoothstep(0.37, 0.72, facets) * response;
    rgb += in.color * (0.21 * glint + 0.23 * fringe * smoothstep(0.4, 0.72, t2.r));
    let churned = smoothstep(0.15, 0.8, churn) * (0.45 + 0.55 * facets);
    let foam = in.color * vec3f(0.84, 0.93, 0.95) * select(1., 0.28, (flags & 16) != 0);
    rgb = mix(rgb, foam, 0.32 * churned);
    alpha += (1. - alpha) * 0.16 * churned;
    rgb = flash_water(rgb, col);
    alpha *= col.z;
    return vec4<f32>(rgb, alpha);
}

@fragment
fn fs_river(in: VertexOutput) -> @location(0) vec4<f32> {
    return shade_water(in);
}

@fragment
fn fs_trapezoid(in: VertexOutput) -> @location(0) vec4<f32> {
    let water = shade_water(in);
    // C++ setupFlatWaterShader applies stage 3 to the source RGB before blending.
    let mask = sample_projected_shroud(shroud_texture, shroud_sampler, shroud, in.world_position.xz);
    return vec4<f32>(water.rgb * mask, water.a);
}
