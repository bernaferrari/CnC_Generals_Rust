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
    @builtin(position) clip_position: vec4<f32>,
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
    let a = textureLoad(bed_height, lo, 0).x;
    let b = textureLoad(bed_height, vec2i(hi.x, lo.y), 0).x;
    let c = textureLoad(bed_height, hi, 0).x;
    let d = textureLoad(bed_height, vec2i(lo.x, hi.y), 0).x;
    let h = a * (1. - max(f.x, f.y)) + c * min(f.x, f.y)
          + select(b, d, f.y > f.x) * abs(f.x - f.y);
    // Keep exact triangular depth for coverage. Blend the two edge slopes
    // for wave response so the grid diagonal does not become a foam line.
    let slope = vec2f(mix(b - a, c - d, f.y), mix(d - a, c - b, f.x));
    return vec3f(slope * (river.bed.x * river.bed.w), max(0., p.y - (river.bed.z + h * river.bed.w)));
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
    out.color = painted_sun(vertex.color);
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
    if ((flags & 4) != 0) {
        let time = select(0.0, camera.time, (flags & 8) != 0);
        let p = in.world_position.xz;
        churn = water_churn(p);
        rings = vec2f(sin(dot(p, vec2f(0.37, 0.29)) - time * 4.7),
                      sin(dot(p, vec2f(-0.23, 0.44)) - time * 3.9));
        swell = water_swell(in.world_position.xz, time);
        var depth = in.depth;
        var coverage = in.alpha;
        var bank = vec2f(0.);
        if (river.is_trapezoid > 0.5 && river.bed.x > 0. && river.shore.x > 0.) {
            let column = water_column(in.world_position);
            depth = column.z;
            bank = column.xy;
            coverage = river.shore.y * smoothstep(0., river.shore.x, depth);
        }
        col = flash_column(in.world_position, depth);
        depth = col.x;
        let flow = water_flow(in.world_position, depth, swell);
        swell = vec3f(swell.xy - 0.047 * flow.xy + 0.03 * churn * rings, swell.z);
        if (river.is_trapezoid > 0.5) {
            var surface = wind_sea(in.world_position.xz, time, swell, flow);
            surface.slope += 0.6 * churn * rings;
            let water = sea_albedo(river_texture, river_sampler, in.tex_coords, in.world_position.xz, swell);
            // Shade the bed column the wave-bent view ray actually reaches.
            // With the bed bound, look it up; otherwise bend the column.
            var bent = water_refracted_depth(depth, in.world_position, surface.slope);
            if (river.bed.x > 0. && river.shore.x > 0.) {
                let offset = water_refraction_offset(surface.slope, depth);
                bent = water_column(in.world_position + vec3f(offset.x, 0., offset.y)).z;
                if (col.w > 0.) { bent = max(0., bent - col.w); }
            }
            let lit = light_wind_sea(in.color * water.rgb, in.color,
                camera.position.xyz - in.world_position, surface, bent, (flags & 16) != 0);
            var tinted = water_depth_colour(lit, in.color, bent, (flags & 16) != 0);
            tinted += in.color * vec3f(0.80, 0.97, 0.90)
                * (0.17 * water_caustics(in.world_position.xz, time, bent, surface.slope) * select(1., 0.2, (flags & 16) != 0));
            var rgb = surface_response(tinted, in.world_position, surface.detail, depth);
            var opacity = water_depth_clarity(sea_opacity(coverage, water.a, depth), depth);
            // A steep bank turns the incoming crest into short, broken wash.
            // Depth / rise approximates horizontal distance to the waterline.
            let rise = length(bank);
            let steep = smoothstep(0.24, 0.85, rise);
            let distance = depth / max(rise, 0.24);
            let run = 3.5 + 1.6 * surface.crest + 1.3 * surface.detail;
            let shoal = steep * (1. - smoothstep(0., max(1., run + 3.), distance));
            let facing = dot(bank, surface.slope) / max(rise, 0.24);
            let froth = smoothstep(-0.28, 0.75, surface.crest + surface.detail + facing);
            let wash = shoal * (0.13 + 0.68 * froth) * smoothstep(0., 0.9, depth);
            let foam = in.color * vec3f(0.78, 0.92, 0.93) * select(1., 0.28, (flags & 16) != 0);
            rgb = mix(rgb, foam, wash);
            opacity += (1. - opacity) * wash * saturate(water.a);
            // Gentle beaches get the soft surf band the steep banks break into.
            let shore = (1. - steep) * water_shore_foam(in.world_position.xz, time, depth, swell,
                saturate(churn + 0.6 * flow.z), surface.detail);
            rgb = mix(rgb, foam, 0.7 * shore);
            opacity += (1. - opacity) * 0.5 * shore * saturate(water.a);
            // Blasts, downwash and hulls remembered in the shared ground
            // memory leave a broken foam patch after the initial ring passes.
            let churned = smoothstep(0.15, 0.8, churn) * (0.55 + 0.45 * surface.detail);
            let blast_foam = in.color * vec3f(0.86, 0.94, 0.96)
                * select(1., 0.28, (flags & 16) != 0);
            rgb = mix(rgb, blast_foam, 0.42 * churned);
            opacity += (1. - opacity) * 0.22 * churned * saturate(water.a);
            return vec4f(flash_water(rgb, col), opacity * col.z);
        }
        uv += swell.xy;
        weight = swell.z;
        wave_uv_b -= swell.yx;
    }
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
    // Attenuate sparkle highlight to a clean sun-glint without harsh white streaks.
    let sparkle = t1.rgb * t2.rgb * 0.35;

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

    if ((i32(camera.position.w) & 4) != 0) {
        rgb = surface_response(rgb, in.world_position, t2.r - 0.5, col.x);
        let facets = dot(t1.rgb * t2.rgb, vec3f(0.3333));
        let glint = smoothstep(0.37, 0.72, facets);
        rgb += in.color * (0.21 * glint + 0.23 * fringe * smoothstep(0.4, 0.72, t2.r));
        let churned = smoothstep(0.15, 0.8, churn) * (0.45 + 0.55 * facets);
        let foam = in.color * vec3f(0.84, 0.93, 0.95) * select(1., 0.28, (flags & 16) != 0);
        rgb = mix(rgb, foam, 0.32 * churned);
        alpha += (1. - alpha) * 0.16 * churned;
        rgb = flash_water(rgb, col);
        alpha *= col.z;
    }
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
