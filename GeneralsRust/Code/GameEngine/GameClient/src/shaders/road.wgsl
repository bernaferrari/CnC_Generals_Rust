// Tracks and scorch overlays use only the camera and artwork groups.
fn surface_corners(i: vec2f) -> vec4f {
    return procedural_corners(dot(i, vec2f(1.0, 113.0)));
}

// Road overlay shader (W3DRoadBuffer.cpp RoadType::applyTexture + GRADIENT_MODULATE).
// Live terrain path records these draws through `record_road_draws`.
// Bind group 0 = camera. Bind group 1 = road albedo + repeat sampler.


struct RoadVertex {
    @location(0) position: vec3<f32>,
    @location(1) color: vec3<f32>,
    @location(2) tex_coords: vec2<f32>,
    @location(3) road_width: f32,
    @location(4) packed_diffuse: u32,
}

struct TankTrackVertex {
    @location(0) position: vec3<f32>,
    @location(1) diffuse: u32,
    @location(2) tex_coords: vec2<f32>,
}

struct VertexOutput {
    @invariant @builtin(position) clip_position: vec4<f32>,
    @location(0) color: vec3<f32>,
    @location(1) tex_coords: vec2<f32>,
    @location(2) road_width: f32,
    @location(3) world: vec3f,
}


@group(1) @binding(0)
var road_texture: texture_2d<f32>;
@group(1) @binding(1)
var road_sampler: sampler;

@vertex
fn vs_main(vertex: RoadVertex) -> VertexOutput {
    var out: VertexOutput;
    out.clip_position = camera.view_proj * vec4<f32>(vertex.position, 1.0);
    out.world = vertex.position;
    out.color = painted_sun(vertex.color);
    out.tex_coords = vertex.tex_coords;
    out.road_width = vertex.road_width;
    return out;
}

@vertex
fn vs_tank_track(vertex: TankTrackVertex) -> VertexOutput {
    let diffuse = vertex.diffuse;
    return VertexOutput(
        camera.view_proj * vec4<f32>(vertex.position.xzy, 1.0),
        vec3<f32>(f32((diffuse >> 16u) & 255u), f32((diffuse >> 8u) & 255u), f32(diffuse & 255u)) / 255.0,
        vertex.tex_coords,
        f32(diffuse >> 24u) / 255.0,
        vertex.position.xzy,
    );
}

fn fs_main_color(in: VertexOutput) -> vec4f {
    // C++ SC_ALPHA_DETAIL GRADIENT_MODULATE: vertex lighting * texture.
    // Overlay VB already stores W3DRoadBuffer do_road_dynamic_light in color;
    // road_width remains the edge/coverage alpha (0..1).
    // Unlit bake (diffuse=0) or a missing/black albedo would otherwise draw
    // pitch-black strips. Floor lighting and substitute gravel if the sample
    // has no chroma/luma (INI miss / 2x2 black).
    let tex = textureSample(road_texture, road_sampler, in.tex_coords);
    let tex_luma = dot(tex.rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
    let gravel = vec3<f32>(0.47, 0.43, 0.37);
    let albedo = select(tex.rgb, gravel, tex_luma < 0.04);
    let lit = max(in.color, vec3<f32>(0.35));
    let alpha = clamp(in.road_width, 0.0, 1.0) * tex.a;
    return vec4<f32>(lit * albedo, alpha);
}

fn fs_texture_diffuse_color(in: VertexOutput) -> vec4f {
    // Authored roads, scorches, bibs and tracks modulate texture by diffuse
    // and coverage. Missing bib art keeps the stand-in tint and alpha.
    let tex = textureSample(road_texture, road_sampler, in.tex_coords);
    return tex * vec4<f32>(in.color, in.road_width);
}

// Recover the actual draped triangle normal without enlarging the mesh.
fn overlay_light(world: vec3f, albedo: vec3f, lit: vec3f) -> vec3f {
    let face = cross(dpdx(world), dpdy(world));
    let up = select(face, -face, face.y < 0.);
    return ground_light(world, up * inverseSqrt(max(dot(up, up), 1e-16)), albedo, lit);
}

// A road is driven in, not printed. The authored strip says where the lanes
// run and what they are made of; ruts, stones and frayed verges come from the
// ground itself, so they stay sharp at any zoom and never repeat.
fn worked_road(in: VertexOutput) -> vec4f {
    // Bridge decks carry no ground of their own.
    if ground_memory_params.size.x <= 0. || ground_memory_params.relief_size.x < 0. { return fs_texture_diffuse_color(in); }
    let p = in.world.xz;
    let scale = length(fwidth(p));
    let near = 1. - smoothstep(0.5, 1.7, scale);
    let bend = vec2f(surface_noise(p * 0.071), surface_noise(p * 0.071 + 37.));
    let small = surface_noise(p * 0.31 + 5.);
    // Steer the lanes a little off the ruler.
    let warp = 0.016 * bend + 0.006 * small;
    let source = textureSample(road_texture, road_sampler, in.tex_coords + warp);
    let straight = textureSample(road_texture, road_sampler, in.tex_coords);
    let tex = vec4f(source.rgb, mix(straight.a, source.a, 0.8));
    let value = dot(tex.rgb, vec3f(0.2126, 0.7152, 0.0722));
    let earth = smoothstep(0.05, 0.16, tex.r - tex.b);
    // Wheel ruts are the dark lines of the strip. Light their walls.
    let sun = ground_memory_params.light.xz;
    let gx = dpdx(in.world);
    let gy = dpdy(in.world);
    let det = gx.x * gy.z - gx.z * gy.x;
    let inv = 1. / select(det, 1e-6, abs(det) < 1e-6);
    let step = sun * 0.9;
    let a = (step.x * gy.z - step.y * gy.x) * inv;
    let b = (step.y * gx.x - step.x * gx.z) * inv;
    let ahead = textureSample(road_texture, road_sampler,
        in.tex_coords + warp + dpdx(in.tex_coords) * a + dpdy(in.tex_coords) * b);
    let wall = clamp((value - dot(ahead.rgb, vec3f(0.2126, 0.7152, 0.0722))) * 1.5, -0.13, 0.13);
    let pale = mix(vec3f(value), tex.rgb, 0.78) * 1.13;
    let worn = mix(vec3f(value), tex.rgb, 0.55) * vec3f(1.06, 1.0, 0.93);
    let banks = smoothstep(-0.24, 0.30, bend.x + 0.5 * small);
    var base = mix(tex.rgb, mix(worn * 0.86, pale, banks), 0.75 * earth);
    base *= 1. + wall * near * (0.35 + 0.65 * earth);
    // Clods and gravel thrown clear of the lanes, thickest along the verge.
    if near > 0. && earth > 0.1 {
        let verge = 1. - smoothstep(0.35, 0.95, tex.a * in.road_width);
        let share = (0.10 + 0.34 * verge + 0.20 * saturate(value - 0.42) + 0.22 * bend.y) * earth;
        let big = pebbles(p * 0.21, sun, share * 0.8, scale * 0.21);
        let fine = pebbles(p * 0.5 + 13., sun, share * 1.5, scale * 0.5);
        let grit = max(big.x, fine.x * (1. - smoothstep(0.6, 1.6, scale))) * near;
        let lit = select(fine.y, big.y, big.x >= fine.x);
        base *= 1. - 0.38 * max(big.z, fine.z) * near;
        base = mix(base, mix(vec3f(value), base, 0.45) * lit * 1.12, 0.85 * grit);
    }
    // The verge frays: earth breaks away in tongues, paving in chips.
    let coverage = tex.a * clamp(in.road_width, 0., 1.);
    let fray = (0.75 * small + 0.55 * surface_noise(p * 0.83)) * mix(0.35, 0.8, earth);
    let edge = coverage * (1. - coverage) * 4.;
    let alpha = saturate(coverage + fray * edge);
    return vec4f(in.color * base, alpha);
}

// Fixed world coordinates keep the aggregate continuous across road bends.
fn road_detail(color: vec4f, world: vec3f) -> vec4f {
    let p = world.xz;
    let scale = length(fwidth(p));
    let grit = surface_noise(p * 2.1) * (1.0 - smoothstep(0.18, 0.52, scale));
    let wear = surface_noise(p * 0.28) * (1.0 - smoothstep(0.6, 2.0, scale));
    var tint = vec3f(1.0);
    if ((u32(camera.position.w) & 16u) != 0u) {
        let dim = 1.0 - smoothstep(0.22, 0.72, max(color.r, color.g));
        tint += vec3f(-0.035, 0.045, 0.13) * dim;
    }
    var base = color.rgb * tint;
    var sheen = 0.0;
    var glow = vec3f(0.);
    if (ground_memory_params.size.x > 0.0) {
        var surface = ground_memory_at(p);
        // The same torn outline as the soil beside the road.
        let burnt = max(surface.a, surface.r);
        if burnt > 0.01 {
            let push = vec2f(surface_noise(p * 0.058 + 17.), surface_noise(p * 0.052 + 61.)) + 0.55 * surface_noise(p * 0.11 + 3.);
            surface = mix(surface, ground_memory_at(p + 46. * push), smoothstep(0.01, 0.12, burnt));
        }
        let coverage = clamp(1.0 + 0.48 * wear + 0.22 * grit, 0.45, 1.55);
        let damp = clamp(surface.g * coverage, 0.0, 1.0);
        let dirt = smoothstep(0.04, 0.75, surface.b * coverage) * (0.28 + 0.52 * damp);
        let charred = smoothstep(0.03, 0.85, surface.a * coverage);
        let soil = vec3f(0.50, 0.35, 0.21) * (0.18 + dot(base, vec3f(0.33)));
        base = mix(base, soil, dirt) * (1.0 - 0.33 * damp) * (1.0 - 0.72 * charred);
        let view = normalize(camera.position.xyz - world);
        if ground_memory_params.light.w > 0. {
            let stained = contaminate(base, dot(color.rgb, vec3f(0.30, 0.56, 0.14)), p, danger_at(p), scale);
            base = stained.albedo;
            glow = stained.glow;
        }
        sheen = damp * damp * (1.0 - abs(view.y)) * (0.11 - 0.06 * dirt);
    }
    let lit = base * (1.0 + 0.17 * grit + 0.085 * wear) + vec3f(0.74, 0.85, 1.0) * sheen;
    return vec4f(overlay_light(world, base, lit) + glow, color.a);
}

struct ScorchOutput {
    @invariant @builtin(position) clip_position: vec4f,
    @location(0) color: vec3f,
    @location(1) tex_coords: vec2f,
    @location(2) local: vec2f,
    @location(3) world: vec3f,
    @location(4) @interpolate(flat) cell_gain: vec3f,
    @location(5) unrotated: vec2f,
    @location(6) @interpolate(flat) material: u32,
}

fn scorch_vertex(vertex: RoadVertex) -> ScorchOutput {
    let key = vertex.packed_diffuse;
    let tile = key & 15u;
    let center = vec2f(f32(tile % 3u), f32(tile / 3u)) * 1.5 + 0.5;
    let angle = f32((key >> 4u) & 255u) * 0.024543693;
    let spin = vec2f(cos(angle), sin(angle));
    let stretch = 1.0 + 0.62 * f32((key >> 12u) & 255u) / 255.0;
    let gain = 0.45 + 0.43 * f32((key >> 20u) & 511u) / 511.0;
    let delta = vertex.tex_coords * 4.0 - center;
    let local = vec2f(dot(delta, spin), dot(delta, vec2f(-spin.y, spin.x)) * stretch);
    return ScorchOutput(camera.view_proj * vec4f(vertex.position, 1.0), vertex.color,
        vertex.tex_coords, local, vertex.position, vec3f(center, gain), delta, key >> 29u);
}

@vertex
fn vs_scorch(vertex: RoadVertex) -> ScorchOutput {
    return scorch_vertex(vertex);
}

// The same terrain triangles interpolate the exact world coordinates and
// footprint both on the ground and in this mark's private texture.
@vertex
fn vs_imprint(vertex: RoadVertex) -> ScorchOutput {
    var out = scorch_vertex(vertex);
    out.clip_position = vec4f(out.unrotated * vec2f(2., -2.), 0., 1.);
    return out;
}

@fragment
fn fs_scorch(in: ScorchOutput) -> @location(0) vec4f {
    let mark = impact_material(in);
    return vec4f(overlay_light(in.world, mark.rgb, mark.rgb * in.color), mark.a);
}

@fragment
fn fs_imprint(in: ScorchOutput) -> @location(0) vec4f {
    return impact_material(in);
}

// The bake blends over transparent black. Undo premultiplication only
// after filtering so even the outermost texels pick up no dark fringe.
@fragment
fn fs_lit_imprint(in: ScorchOutput) -> @location(0) vec4f {
    let uv = in.unrotated + 0.5;
    let mark = textureSample(road_texture, road_sampler, clamp(uv, vec2f(0.), vec2f(1.)));
    let pigment = mark.rgb / max(mark.a, 1. / 255.);
    return vec4f(overlay_light(in.world, pigment, pigment * in.color), mark.a);
}

fn impact_material(in: ScorchOutput) -> vec4f {
    // The mesh extends to whole terrain cells. Never sample another decal
    // from the atlas when a small impact straddles a grid boundary.
    let p = in.local;
    let scale = length(fwidth(in.world.xz));
    let ash = surface_noise(in.world.xz * 1.3) * (1.0 - smoothstep(0.24, 0.8, scale));
    let fracture = surface_noise(in.world.xz * 0.47);
    // Low-frequency lobes break up the silhouette even at tactical zoom.
    // Keep this variation in impact space, fine erosion in terrain space.
    let lobe = surface_noise(p * 4.3 + in.cell_gain.z * vec2f(89.7, 37.3));
    let flank = smoothstep(-0.22, 0.36, p.x + lobe * 0.31);
    let warp = vec2f(fracture, surface_noise(in.world.xz * 0.21 + 9.2)) * 0.12;
    let radial = length(p + warp);
    let erosion = smoothstep(0.06, 0.29, radial) *
        (0.19 * lobe + 0.07 * fracture + 0.045 * ash + 0.065 * flank);
    let r = radial + erosion + 0.016 * ash;
    let uv = (in.cell_gain.xy + clamp(p + warp, vec2f(-0.49), vec2f(0.49))) * 0.25;
    var soot = textureSample(road_texture, road_sampler, uv);
    // An oblique strike throws more soil to one side. Use the per-mark
    // spin for the ejecta, but light every lip from the same world side.
    let seed = in.cell_gain.z;
    let dir = p / max(length(p), 0.001);
    let spray = surface_noise(dir * 5.7 + seed * 63.0 + radial * 2.3);
    let reach = 0.15 + 0.16 * seed + 0.085 * spray + 0.044 * dir.x;
    // Fold a second off-centre pocket into selected strikes. Break the
    // downwind rim with short fans of ejecta rather than a circular stamp.
    let pocket = 1. - smoothstep(0.015, 0.14, length(p - vec2f(0.16, lobe * 0.19) + warp));
    let split = smoothstep(0.53, 0.84, seed) * pocket;
    let bowl = max(split, 1.0 - smoothstep(0.025, reach, r));
    let lip = 1.0 - smoothstep(0.006, 0.069, abs(r - reach));
    let debris = smoothstep(0.08, 0.47, fracture + 0.7 * ash + spray);
    let edge = 1.0 - smoothstep(0.32, 0.49, length(p));
    // Persistent rubble shares the parent mark's terrain mesh, lifetime
    // and eviction budget. Recover its world radius from the local UV scale.
    let du = dpdx(in.unrotated);
    let dv = dpdy(in.unrotated);
    let dx = dpdx(in.world.xz);
    let dy = dpdy(in.world.xz);
    let area = abs(dx.x * dy.y - dx.y * dy.x);
    let radius = 0.5 * sqrt(area / max(1e-10, abs(du.x * dv.y - du.y * dv.x)));
    // A tile of the atlas stretched over a wide crater shows its texels. The
    // terrain below remembers the burn itself, so wide marks only add soot.
    let wide = smoothstep(20., 48., radius);
    let drift = surface_noise(vec2f(dot(in.world.xz, vec2f(0.083, 0.061)), dot(in.world.xz, vec2f(-0.061, 0.083))));
    let clouds = 1. - smoothstep(0.16, 0.50, radial + 0.20 * drift + 0.10 * fracture + 0.05 * ash);
    soot = mix(soot, vec4f(vec3f(0.115, 0.108, 0.100) * (1. + 0.6 * fracture + 0.5 * ash), clouds), wide);
    var concrete_crack = 0.0;
    if in.material == 5u {
        let angle = atan2(p.y, p.x);
        let crack_width = 8.0 / max(radius, 8.0);
        let twist = surface_noise(dir * (1.5 + radial * 4.5) + vec2f(seed * 19.1, seed * 7.3))
            * (0.12 + radial * 0.25);
        let primary_phase = abs(fract(angle * 0.9549297 + twist) - 0.5) * 2.0;
        let primary_line = 1.0 - smoothstep(
            0.018 * crack_width,
            (0.09 + radial * 0.035) * crack_width,
            primary_phase
        );
        let branch_twist = surface_noise(dir * (2.5 + radial * 6.0) + vec2f(seed * 31.7, seed * 13.9))
            * (0.08 + radial * 0.18);
        let branch_phase = abs(fract(angle * 1.5915494 + branch_twist + 0.27) - 0.5) * 2.0;
        let branch_width = smoothstep(
            0.012 * crack_width,
            (0.06 + radial * 0.025) * crack_width,
            branch_phase
        );
        let branch_line = (1.0 - branch_width) * smoothstep(0.10, 0.20, radial) * 0.62;
        let ring_wobble = surface_noise(dir * 3.7 + vec2f(seed * 5.1, seed * 11.9)) * 0.04;
        let ring_center = 0.17 + seed * 0.09;
        let ring_width = smoothstep(
            0.006 * crack_width,
            0.024 * crack_width,
            abs(radial + ring_wobble - ring_center)
        );
        let ring_line = (1.0 - ring_width) * smoothstep(0.07, 0.13, radial)
            * (1.0 - smoothstep(0.32, 0.43, radial)) * 0.52;
        let crack_ridge = max(primary_line, max(branch_line, ring_line));
        let crack_reach = smoothstep(0.035, 0.12, radial) * (1.0 - smoothstep(0.28, 0.45, radial))
            * smoothstep(3.0, 7.0, radius);
        concrete_crack = crack_ridge * crack_reach * edge;
    }
    // Loose sand exposes grains along the same patches across neighbouring
    // marks. Keep the broken center readable without printing the whole
    // atlas silhouette on every small impact.
    let sand = in.material == 2u;
    let turf = in.material == 1u;
    let snow = in.material == 3u;
    let packing = smoothstep(-0.28, 0.31, surface_noise(in.world.xz * 0.073)
        + 0.42 * fracture + 0.22 * ash);
    let residue = select(1., mix(0.24, 0.94, packing), sand);
    let soot_mask = (select(0.30, 0.07, sand) * soot.a + 0.67 * bowl + 0.14 * split)
        * saturate(0.75 + 0.36 * lobe + 0.21 * ash - 0.23 * flank) * residue;
    let tear = smoothstep(0.02, 0.38, surface_noise(vec2f(p.x * 17.0 + seed * 29.0, p.y * 5.3))
        + 0.5 * fracture + 0.15 * ash);
    let torn = select(1.0, 0.72 + 0.56 * tear, turf);
    let soil = (lip * (0.24 + 0.60 * debris) * (1. - split)
        + 0.43 * debris * smoothstep(reach, 0.43, r) * (0.35 + flank)) * torn;
    let shade = dot(in.unrotated / max(length(in.unrotated), 0.001), vec2f(-0.6, 0.8));
    // Torn sod, loose sand, snow crust and chipped rock expose different rims.
    var rim = vec3f(0.43, 0.34, 0.245);
    var scatter_gain = 1.;
    switch in.material {
        case 1u: { rim = mix(vec3f(0.27, 0.16, 0.08), vec3f(0.28, 0.38, 0.12), debris); scatter_gain = 1.12; }
        case 2u: { rim = vec3f(0.76, 0.62, 0.42); scatter_gain = 1.0; }
        case 3u: { rim = vec3f(0.79, 0.83, 0.89); scatter_gain = 0.68; }
        case 4u: { rim = vec3f(0.44, 0.43, 0.41); scatter_gain = 1.2; }
        case 5u: { rim = vec3f(0.58, 0.56, 0.52); scatter_gain = 0.95; }
        default: {}
    }
    let mineral_base = rim * (0.87 + 0.41 * shade + 0.28 * fracture);
    let turf_soil = vec3f(0.52, 0.27, 0.11) * (0.82 + 0.38 * shade + 0.22 * fracture);
    var mineral = mineral_base;
    if turf {
        mineral = mix(mineral_base, turf_soil, 0.90);
    }
    if snow {
        let crust_light = 0.82 + 0.32 * shade + 0.20 * fracture;
        let compression = lip * (0.55 + 0.45 * debris) * (1.0 - split);
        let powder = vec3f(0.94, 0.96, 1.0) * crust_light;
        let compressed = vec3f(0.50, 0.62, 0.76) * crust_light;
        mineral = mix(powder, compressed, compression);
    }
    let wall = bowl * (1. - bowl) * (1. - shade);
    let carbon = soot.rgb * (0.75 - 0.36 * bowl) + vec3f(0.094, 0.069, 0.049)
        + wall * vec3f(0.32, 0.24, 0.16);
    let amount = max(0.001, soot_mask + soil);
    let loose = sand || snow;
    let grains = select(0.28, 0.46 - 0.21 * packing, sand);
    let loose_exposure = select(0.0, grains * (1.0 - bowl), loose);
    let turf_exposure = select(0.0,
        (0.36 + 0.56 * packing) * (0.35 + 0.65 * bowl) * (0.72 + 0.56 * tear), turf);
    let snow_exposure = select(0.0,
        (0.42 + 0.42 * packing) * (0.18 + 0.82 * bowl), snow);
    let snow_earth = vec3f(0.48, 0.27, 0.12) * (0.78 + 0.32 * shade + 0.18 * fracture);
    var exposure = max(loose_exposure, turf_exposure);
    var exposure_fill = mineral;
    if snow {
        exposure = saturate(loose_exposure + snow_exposure);
        exposure_fill = (mineral * loose_exposure + snow_earth * snow_exposure)
            / max(0.001, loose_exposure + snow_exposure);
    }
    let charred = mix(carbon, exposure_fill, saturate(exposure));
    let color = (charred * soot_mask + mineral * soil) / amount;
    let scatter = smoothstep(9., 23., radius) * (1. - smoothstep(0.46, 1.4, scale))
        * smoothstep(0.13, 0.24, radial) * smoothstep(-0.25, 0.30, spray + fracture);
    // Optical coverage approaches saturation gradually in dense patches.
    var opacity = 1.0 - exp2(-1.5 * max(0.0, amount * edge * seed));
    // Large disturbances in yielding ground expose a shaded inner
    // wall and a broken, sunlit lip. Small burns retain the soot profile.
    let yield_factor = select(0., select(0.6, 1., in.material == 2u), in.material <= 3u);
    let excavation = yield_factor * smoothstep(5., 17., radius) * edge;
    let inner = smoothstep(0.01, 0.13, bowl) * (1. - smoothstep(0.2, 0.76, bowl));
    let bank = lip * (0.46 + 0.54 * debris) * (1. - split)
        * select(1., 0.55 + 0.45 * packing, sand);
    let exposed = select(rim * (0.78 + 0.52 * shade + 0.27 * fracture), mineral, turf || snow);
    var result = mix(color, exposed, excavation * bank * 0.82);
    result *= 1. - excavation * (0.32 * bowl + 0.41 * inner * max(shade, 0.));
    opacity += (1. - opacity) * excavation * (0.31 * bank + 0.22 * inner);
    if turf {
        // Broken sod occludes the bright canopy entirely where soil is
        // exposed. Keep islands of intact grass between the torn clumps.
        let clod = surface_noise(in.world.xz * 2.3 + 0.42 * fracture);
        let rupture = smoothstep(0.36, 0.61, 0.47 * tear + 0.40 * packing + 0.32 * bowl
            + 0.34 * fracture + 0.52 * clod);
        let stripped = edge * rupture;
        opacity += (1. - opacity) * stripped;
        result = mix(result, turf_soil * (0.55 + 0.37 * debris), stripped * 0.75);
    }
    if snow {
        // Only the deepest cut breaks through to soil. Keep the compacted
        // walls and loose rim pale even on a blue, shaded snow bank.
        let cut = excavation * (1. - smoothstep(0.062, 0.132, r));
        result = mix(result, snow_earth * 0.66, cut);
        opacity += (1. - opacity) * max(0.45 * snow_exposure * edge, cut);
    }
    opacity *= 1. - 0.58 * wide;
    if concrete_crack > 0.001 {
        let crack_core = smoothstep(0.55, 0.95, concrete_crack);
        let crack_halo = smoothstep(0.16, 0.48, concrete_crack) * (1.0 - crack_core);
        result = mix(result, rim * 0.76, crack_halo * 0.32);
        result = mix(result, vec3f(0.045, 0.043, 0.040), crack_core * 0.68);
        opacity = saturate(opacity + concrete_crack * 0.28);
    }
    if scatter > 0.001 {
        var grid_scale = select(0.39, 0.68, sand);
        if turf { grid_scale = 0.44; }
        if snow { grid_scale = 0.50; }
        let grid = in.world.xz * grid_scale + seed * 43.;
        let cell = floor(grid);
        let jitter = vec2f(surface_noise(cell), surface_noise(cell.yx + 17.));
        let q = fract(grid) - 0.5 - jitter * 0.44;
        let side = dot(q, vec2f(-0.6, 0.8));
        var size = select(0.13 + 0.12 * jitter.x, 0.11 + 0.045 * jitter.x, sand);
        if turf { size = 0.12 + 0.065 * jitter.x; }
        if snow { size = 0.11 + 0.065 * jitter.x; }
        let width = 0.026 + 0.12 * scale;
        let chip_shape = max(abs(q.x), abs(q.y)) + abs(side) * 0.32;
        let clump_shape = length(q * vec2f(1.08, 0.92)) + 0.08 * surface_noise(cell * 3.1);
        var shape = select(chip_shape, clump_shape, sand);
        var ejecta = select(1., 0.45 + 0.55 * flank, sand);
        var shadow_gain = select(0.65, 0.0, sand);
        var stone = rim * select(0.82 + 0.36 * sign(side) + jitter.y * 0.43,
            1.06 + 0.12 * sign(side) + jitter.y * 0.10, sand);
        var shaded_ground = select(vec3f(0.06), rim * vec3f(0.88, 0.84, 0.78), sand);
        if turf {
            let axis = vec2f(cos(jitter.x * 6.2831853), sin(jitter.x * 6.2831853));
            let along = dot(q, axis);
            let across = dot(q, vec2f(-axis.y, axis.x));
            shape = abs(along) * 0.58 + abs(across) * 1.72
                + 0.10 * surface_noise(cell * 5.7);
            ejecta = 0.60 + 0.40 * flank;
            shadow_gain = 0.38;
            let sod_mix = saturate(0.48 + 0.36 * jitter.y + 0.16 * sign(side));
            stone = mix(vec3f(0.44, 0.26, 0.115), vec3f(0.36, 0.49, 0.14), sod_mix)
                * (0.78 + 0.24 * shade + 0.18 * jitter.x);
            shaded_ground = vec3f(0.11, 0.065, 0.032);
        }
        if snow {
            shape = length(q * vec2f(1.18, 0.88)) + 0.12 * surface_noise(cell * 4.3);
            ejecta = 0.65 + 0.35 * flank;
            shadow_gain = 0.30;
            let powder_mix = saturate(0.48 + 0.34 * jitter.y + 0.18 * sign(side));
            stone = mix(vec3f(0.55, 0.66, 0.78), vec3f(0.94, 0.96, 1.0), powder_mix)
                * (0.82 + 0.18 * shade + 0.10 * jitter.x);
            shaded_ground = vec3f(0.35, 0.44, 0.54);
        }
        let chip = 1. - smoothstep(size - width, size + width, shape);
        let shadow = 1. - smoothstep(size, size + width, length(q + vec2f(-0.050, 0.064)));
        let cover = saturate(scatter_gain * ejecta * edge * scatter
            * max(chip, shadow * shadow_gain));
        let combined = cover + opacity * (1. - cover);
        result = mix(result, mix(shaded_ground, stone, chip), cover / max(0.001, combined));
        opacity = combined;
    }
    return vec4f(result, opacity);
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    return fs_main_color(in);
}

// W3DBridgeBuffer's SC_ALPHA_DETAIL uses the WW3D alpha reference 0x60.
// Reject cutouts before the depth write so water shows through railings.
@fragment
fn fs_bridge(in: VertexOutput) -> @location(0) vec4f {
    let texel = fs_texture_diffuse_color(in);
    let shaded = road_detail(texel, in.world);
    if (texel.a < 96.0 / 255.0) { discard; }
    return apply_placement(shaded, in.world.xz);
}

@fragment
fn fs_main_placement(in: VertexOutput) -> @location(0) vec4<f32> {
    return apply_placement(road_detail(fs_main_color(in), in.world), in.world.xz);
}

@fragment
fn fs_texture_diffuse(in: VertexOutput) -> @location(0) vec4<f32> {
    return fs_texture_diffuse_color(in);
}

@fragment
fn fs_texture_diffuse_placement(in: VertexOutput) -> @location(0) vec4<f32> {
    return apply_placement(road_detail(worked_road(in), in.world), in.world.xz);
}

// Preserve the original track sequence, UV direction and clock-driven fade.
// Vary contact in world space so the tread stays planted as the camera pans.
@fragment
fn fs_track(in: VertexOutput) -> @location(0) vec4f {
    let mark = fs_texture_diffuse_color(in);
    let span = length(fwidth(in.world.xz));
    let soil = surface_noise(in.world.xz*1.7) * (1.0 - smoothstep(0.24,0.82,span));
    let across = abs(fract(in.tex_coords.x) - 0.5);
    let shoulder = smoothstep(0.27,0.5,across);
    let pressure = (1.0 - 0.16*shoulder) * (1.0 + soil*0.36);
    let lit = overlay_light(in.world, mark.rgb, mark.rgb * (0.96 + 0.13 * soil));
    return vec4f(lit, saturate(mark.a * pressure));
}

// Resolve individual crystal arms only when the projected flake is large
// enough. Preserve the image's total coverage at normal camera distances.
@fragment
fn fs_snow(in: VertexOutput) -> @location(0) vec4f {
    let flake = fs_texture_diffuse_color(in);
    let p = in.tex_coords - 0.5;
    let pixel = max(0.001,length(fwidth(p)));
    let resolve = 1.0 - smoothstep(0.064,0.24,pixel);
    let q = abs(p);
    let arm = min(q.y,abs(dot(q,vec2f(0.8660254,-0.5))));
    let crystal = 1.0 - smoothstep(0.015,0.025 + pixel,arm);
    let edge = smoothstep(0.17,0.50,length(p));
    let detail = (1.0 - crystal)*edge*resolve;
    return vec4f(flake.rgb*(1.0 + 0.12*crystal*resolve),flake.a*(1.0 - 0.58*detail));
}
