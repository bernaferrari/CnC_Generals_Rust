// C++ W3DWater.cpp:1799-1860 (`drawSea`):
// Stage 0 samples the 32-frame animated bump texture (`m_pBumpTexture[m_iBumpFrame]`)
// and standing water albedo modulated with vertex diffuse (`D3DTOP_MODULATE`).
// Stage 1 samples the bump-perturbed reflection texture using screen-space
// projected coordinates (`CV_TEXPROJ_0`, W3DWater.cpp:1854-1859) so there are
// zero seams across the tiled water patches.


struct SeaParams {
    bump_frame: u32,
    bump_scale: f32,
    reflection_strength: f32,
    _pad: f32,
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
    @location(4) proj_clip: vec4<f32>,
    @location(5) fog_factor: f32,
    @location(6) depth: f32,
}

@group(0) @binding(0)
var<uniform> camera: Camera;

@group(1) @binding(0)
var water_texture: texture_2d<f32>;
@group(1) @binding(1)
var water_sampler: sampler;
@group(1) @binding(2)
var bump_texture: texture_2d_array<f32>;
@group(1) @binding(3)
var reflection_texture: texture_2d<f32>;
@group(1) @binding(4)
var reflection_sampler: sampler;
@group(1) @binding(5)
var<uniform> sea: SeaParams;
@group(1) @binding(6)
var mirror_texture: texture_2d<f32>;

@vertex
fn vs_main(vertex: WaterVertex) -> VertexOutput {
    var out: VertexOutput;
    let clip = camera.view_proj * vec4<f32>(vertex.position, 1.0);
    out.world_position = vertex.position;
    out.clip_position = clip;
    out.proj_clip = clip;
    out.color = painted_sun(vertex.color);
    out.tex_coords = vertex.tex_coords;
    out.alpha = vertex.alpha;
    out.depth = vertex.depth;
    out.fog_factor = 0.0;
    let fog_span = camera.fog_range.y - camera.fog_range.x;
    if (fog_span > 0.0) {
        let fog_distance = distance(camera.position.xyz, vertex.position);
        out.fog_factor = clamp((fog_distance - camera.fog_range.x) / fog_span, 0.0, 1.0);
    }
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let frame_a = i32(sea.bump_frame % 32u);
    let frame_b = i32((sea.bump_frame + 11u) % 32u);

    // Continuous world-space UVs eliminate per-patch tile borders completely.
    // Two incommensurate scrolling ripple layers break up grid repetition while
    // staying driven by the 32-frame animated bump array.
    let drift_a = vec2<f32>(camera.time * 0.014, camera.time * 0.009);
    let drift_b = vec2<f32>(-camera.time * 0.010, camera.time * 0.015);
    let flags = i32(camera.position.w);
    let enhanced = (flags & 4) != 0;
    var swell = vec3f(0.0);
    var flow = vec3f(0.);
    var bump_uv_a = in.world_position.xz * 0.0115 + drift_a;
    var bump_uv_b = in.world_position.xz * 0.0067 + drift_b;
    var col = vec4f(in.depth, 0., 1., 0.);
    if (enhanced) {
        col = flash_column(in.world_position, in.depth);
        swell = water_swell(in.world_position.xz, select(0.0, camera.time, (flags & 8) != 0));
        flow = water_flow(in.world_position, col.x, swell);
        swell = vec3f(swell.xy - 0.047 * flow.xy, swell.z);
        bump_uv_a += swell.xy;
        bump_uv_b -= swell.yx;
    }
    let bump_a = textureSample(bump_texture, water_sampler, bump_uv_a, frame_a);
    let bump_b = textureSample(bump_texture, water_sampler, bump_uv_b, frame_b);
    let bump_rg = mix(bump_a.rg, bump_b.rg, select(0.45, swell.z, enhanced));
    let bump_h = mix(bump_a.b, bump_b.b, 0.45);
    var duv = (bump_rg * 2.0 - vec2<f32>(1.0, 1.0)) * sea.bump_scale;

    var surface: WindSea;
    // Churned water remembered by the shared ground memory: blasts, rotor
    // downwash and passing hulls leave a choppy, foaming patch that settles.
    var churn = 0.0;
    var shore = 0.0;
    if (enhanced) {
        surface = wind_sea(in.world_position.xz, select(0.0, camera.time, (flags & 8) != 0), swell, flow);
        duv -= surface.slope * 0.041;
        if (ground_memory_params.size.x > 0.0) {
            churn = ground_memory_at(in.world_position.xz).b;
            let p = in.world_position.xz;
            let chop = vec2f(sin(dot(p, vec2f(0.41, 0.23)) - camera.time * 5.3),
                             sin(dot(p, vec2f(-0.19, 0.47)) - camera.time * 4.1));
            duv += chop * (0.09 * churn);
        }
    }

    // Stage 0: seamless world-space standing water albedo + gentle ripple relief
    // modulated by baked terrain-light vertex diffuse.
    let albedo_uv = in.world_position.xz * 0.0085 + drift_a * 0.35 + duv * 0.55;
    var base: vec4f;
    if (enhanced) {
        base = sea_albedo(water_texture, water_sampler, albedo_uv, in.world_position.xz, swell);
    } else {
        base = textureSample(water_texture, water_sampler, albedo_uv);
    }
    let bump_luma = mix(0.92, 1.08, bump_h);
    let stage0 = in.color * base.rgb * bump_luma;

    // Stage 1: C++ CV_TEXPROJ_0 screen-space projected reflection perturbed by
    // the animated wave normal (seamless across the whole water surface).
    let inv_w = 1.0 / max(abs(in.proj_clip.w), 1e-4);
    let ndc = in.proj_clip.xy * inv_w;
    let proj_uv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
    // Ease distortion towards the screen boundary instead of stretching a
    // fixed strip of reflected scenery as the camera pans along a shoreline.
    let margin = min(proj_uv, vec2<f32>(1.0) - proj_uv);
    let ripple = duv * 1.15 * smoothstep(vec2<f32>(0.0), vec2<f32>(0.08), margin);
    let refl_uv = saturate(proj_uv + ripple);
    let sky = textureSample(reflection_texture, reflection_sampler, refl_uv);
    // The mirror pass negates clip Y to preserve the material winding.
    // Undo that flip after perturbation. The transparent clear exposes sky.
    let mirror_uv = vec2<f32>(refl_uv.x, 1.0 - refl_uv.y);
    let edge = smoothstep(0.0, 0.04, min(margin.x, margin.y));
    let mirror = textureSample(mirror_texture, reflection_sampler, mirror_uv) * edge;
    let refl = mirror + sky * (1.0 - mirror.a);

    // Subtle grazing-angle Fresnel weighting + soft wave specular glint.
    let view_dir = normalize(camera.position.xyz - in.world_position);
    let wave_normal = normalize(vec3<f32>(duv.x * 4.0, 1.0, duv.y * 4.0));
    let ndotv = clamp(dot(wave_normal, view_dir), 0.0, 1.0);
    let fresnel = mix(0.28, 0.78, pow(1.0 - ndotv, 3.0));
    let sun_dir = normalize(vec3<f32>(0.45, 0.78, 0.42));
    let half_vec = normalize(sun_dir + view_dir);
    // Break the broad reflection into small glints where crossing waves
    // steepen. Fade the narrow lobe once a pixel spans several bump texels.
    let crossing = bump_a.rg - bump_b.rg;
    let facet = normalize(wave_normal + vec3f(crossing.x, 0.0, crossing.y) * 0.24);
    let footprint = fwidth(bump_uv_a) * vec2f(textureDimensions(bump_texture));
    let detail = 1.0 - smoothstep(1.0, 4.0, max(footprint.x, footprint.y));
    let broad = pow(saturate(dot(wave_normal, half_vec)), 48.0);
    let glint = pow(saturate(dot(facet, half_vec)), 180.0);
    let spec = 0.18 * broad + 0.38 * glint * detail;
    let crest = smoothstep(0.12, 0.48, dot(crossing, crossing)) * detail;

    let refl_blend = clamp(sea.reflection_strength * (0.65 + fresnel), 0.0, 0.85);
    var rgb = mix(stage0, mix(stage0 * refl.rgb * 1.35, refl.rgb, 0.42), refl_blend)
        + refl.rgb * spec
        + in.color * (vec3f(0.06, 0.105, 0.12) * crest * bump_h);

    if (enhanced) {
        // Shade the bed column the wave-bent view ray actually reaches.
        let bent = water_refracted_depth(col.x, in.world_position, surface.slope);
        let lit = light_wind_sea(stage0, in.color, camera.position.xyz - in.world_position,
                                 surface, bent, (flags & 16) != 0);
        rgb += (lit - stage0) * (1.0 - refl_blend * 0.72);
        rgb = water_depth_colour(rgb, in.color, bent, (flags & 16) != 0);
        let caustic = water_caustics(in.world_position.xz, select(0.0, camera.time, (flags & 8) != 0),
                                     bent, surface.slope);
        rgb += in.color * vec3f(0.80, 0.97, 0.90) * (0.17 * caustic * select(1.0, 0.2, (flags & 16) != 0));
        let breaking = smoothstep(0.24, 0.58, length(crossing)) * crest * detail;
        rgb = mix(rgb, in.color * vec3f(0.84, 0.96, 1.0), (0.12 + 0.43 * swell.z) * breaking);
        rgb = surface_response(rgb, in.world_position, surface.detail, col.x);
        // Soft surf along the waterline, stirred by wakes and churned water.
        shore = water_shore_foam(in.world_position.xz, select(0.0, camera.time, (flags & 8) != 0),
                                 col.x, swell, saturate(churn + 0.6 * flow.z), surface.detail);
        rgb = mix(rgb, in.color * vec3f(0.84, 0.94, 0.97) * select(1.0, 0.28, (flags & 16) != 0), 0.7 * shore);
        let foam = smoothstep(0.15, 0.8, churn) * (0.55 + 0.45 * bump_h);
        rgb = mix(rgb, in.color * vec3f(0.86, 0.93, 0.96), 0.5 * foam);
        rgb = flash_water(rgb, col);
    }
    let fog_span = camera.fog_range.y - camera.fog_range.x;
    if (fog_span > 0.0) {
        rgb = mix(rgb, camera.fog_color.rgb, in.fog_factor);
    }
    var alpha = saturate(base.a * in.alpha);
    if (enhanced) {
        alpha = water_depth_clarity(sea_opacity(in.alpha, base.a, col.x), col.x);
        alpha += (1.0 - alpha) * 0.5 * shore * saturate(base.a);
        alpha *= col.z;
    }
    return vec4<f32>(rgb, alpha);
}
