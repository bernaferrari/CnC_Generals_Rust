// Live water overlay. Group 0 is the same camera uniform as terrain
// (view_proj first). Group 1 is a single standing-water albedo if the
// pipeline created it; the host binds TWWater01 or a teal 1x1 fallback.
// Do not declare bindings 1-7 on group 0 — those are never created.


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
var water_texture: texture_2d<f32>;
@group(1) @binding(1)
var water_sampler: sampler;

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

// C++ flat/trapezoid water pixel shader (setupFlatWaterShader /
// m_trapezoidWaterPixelShader, W3DWater.cpp): color = vertex diffuse * texture
// RGB (plus sparkle*noise in the trapezoid shader, handled by water_river.wgsl);
// alpha = vertex diffuse alpha * texture alpha. No fresnel, no alpha floor —
// WaterTransparency opacity comes from the ini waterDiffuse alpha byte.
@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    // C++ trapezoid pixel shader `mul r0, v0, t0`: vertex diffuse modulates
    // the sampled water texture in rgb AND alpha. No shader-side fallback
    // colour — a missing texture is a host binding decision, never a palette.
    let flags = i32(camera.position.w);
    if ((flags & 4) != 0) {
        let t = select(0.0, camera.time, (flags & 8) != 0);
        let sea = water_swell(in.world_position.xz, t);
        let col = flash_column(in.world_position, in.depth);
        let flow = water_flow(in.world_position, col.x, sea);
        // Ripples run out from water churned by blasts, rotors and hulls.
        let p = in.world_position.xz;
        let churn = water_churn(p);
        let rings = vec2f(sin(dot(p, vec2f(0.37, 0.29)) - camera.time * 4.7),
                          sin(dot(p, vec2f(-0.23, 0.44)) - camera.time * 3.9));
        let swell = vec3f(sea.xy - 0.047 * flow.xy + 0.03 * churn * rings, sea.z);
        let tex = sea_albedo(water_texture, water_sampler, in.tex_coords, in.world_position.xz, swell);
        var surface = wind_sea(in.world_position.xz, t, swell, flow);
        surface.slope += 0.6 * churn * rings;
        // Shade the bed column the wave-bent view ray actually reaches.
        let bent = water_refracted_depth(col.x, in.world_position, surface.slope);
        var rgb = light_wind_sea(in.color * tex.rgb, in.color, camera.position.xyz - in.world_position,
                             surface, bent, (flags & 16) != 0);
        rgb = water_depth_colour(rgb, in.color, bent, (flags & 16) != 0);
        rgb += in.color * vec3f(0.80, 0.97, 0.90)
             * (0.17 * water_caustics(p, t, bent, surface.slope) * select(1.0, 0.2, (flags & 16) != 0));
        let foam = smoothstep(0.2, 0.85, churn) * (0.6 + 0.4 * rings.x);
        rgb = mix(rgb, in.color * vec3f(0.86, 0.93, 0.96), 0.4 * foam);
        rgb = surface_response(rgb, in.world_position, surface.detail, col.x);
        // Soft surf along the waterline, stirred by wakes and churned water.
        let shore = water_shore_foam(p, t, col.x, swell, saturate(churn + 0.6 * flow.z), surface.detail);
        rgb = mix(rgb, in.color * vec3f(0.84, 0.94, 0.97) * select(1.0, 0.28, (flags & 16) != 0), 0.7 * shore);
        var opacity = water_depth_clarity(sea_opacity(in.alpha, tex.a, col.x), col.x);
        opacity += (1.0 - opacity) * 0.5 * shore * saturate(tex.a);
        return vec4f(flash_water(rgb, col), opacity * col.z);
    }
    let tex = textureSample(water_texture, water_sampler, in.tex_coords);
    let rgb = in.color * tex.rgb;
    let alpha = clamp(tex.a * in.alpha, 0.0, 1.0);
    return vec4<f32>(rgb, alpha);
}

// C++ BaseHeightMap.cpp:2456 (`renderShoreLines`): writes ONLY to destination
// alpha (`D3DCOLORWRITEENABLE_ALPHA`) so shoreline tiles never paint blue RGB
// squares onto dry beach sand.
@fragment
fn fs_shoreline_alpha(in: VertexOutput) -> @location(0) vec4<f32> {
    return vec4<f32>(0.0, 0.0, 0.0, clamp(in.alpha, 0.0, 1.0));
}

// The opening scene draws surf without a shroud. Both paths must use the
// wake mask directly. Sampling it as sea albedo paints the whole rectangle.
fn wake_color(in: VertexOutput) -> vec4f {
    let tex = textureSample(water_texture, water_sampler, in.tex_coords);
    var coverage = tex.a;
    if ((i32(camera.position.w) & 4) != 0) {
        let t = select(0.0, camera.time, (i32(camera.position.w) & 8) != 0);
        let swell = water_swell(in.world_position.xz * 3.1, t);
        let p = in.world_position.xz;
        let drift = p + 4.0 * swell.xy - t * vec2f(0.73, 0.39);
        let gaps = sea_facets(p * 0.043 + swell.yx * 0.42);
        let cells = sea_facets(drift * 0.31 + gaps * 0.62);
        let fine = sea_facets(drift * 1.18 + cells * 0.54);
        let resolve = 1.0 - smoothstep(0.32, 1.16, length(fwidth(drift)));
        let lace = cells.x + 0.57 * fine.y * resolve;
        let wash = smoothstep(-0.62, 0.55, gaps.x + 0.4 * cells.y);
        coverage -= 0.64 * (1.0 - wash) * coverage * (1.0 - coverage);
        coverage += 1.25 * lace * coverage * (1.0 - coverage);
    }
    return vec4<f32>(in.color * tex.rgb, clamp(coverage * in.alpha, 0.0, 1.0));
}

@fragment
fn fs_wake(in: VertexOutput) -> @location(0) vec4f {
    return wake_color(in);
}
