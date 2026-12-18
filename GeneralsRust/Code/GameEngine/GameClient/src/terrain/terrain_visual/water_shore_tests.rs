//! Enhanced shallow-water optics: depth colour, clear shallows, shoreline
//! foam and refraction validate in every water module and stay behind the
//! surface-detail bit, so Classic water shades exactly as before.

const STANDING: &str = concat!(
    include_str!("../../shaders/surface_lights.wgsl"),
    include_str!("../shaders/terrain_camera.wgsl"),
    include_str!("../shaders/surface_flow.wgsl"),
    include_str!("../shaders/water_swell.wgsl"),
    include_str!("../shaders/water_shore.wgsl"),
    include_str!("../../shaders/ground_memory.wgsl"),
    include_str!("../shaders/water_churn.wgsl"),
    include_str!("../shaders/water.wgsl"),
);
const SHROUDED_TRACKS: &str = concat!(
    include_str!("../shaders/projected_shroud_sample.wgsl"),
    include_str!("../../shaders/surface_lights.wgsl"),
    include_str!("../shaders/terrain_camera.wgsl"),
    include_str!("../shaders/surface_flow.wgsl"),
    include_str!("../shaders/water_swell.wgsl"),
    include_str!("../shaders/water_shore.wgsl"),
    include_str!("../shaders/water_churn_none.wgsl"),
    include_str!("../shaders/water.wgsl"),
    include_str!("../shaders/water_tracks.wgsl"),
);
const RIVER: &str = concat!(
    include_str!("../shaders/projected_shroud_sample.wgsl"),
    include_str!("../../shaders/surface_lights.wgsl"),
    include_str!("../shaders/terrain_camera.wgsl"),
    include_str!("../shaders/surface_flow.wgsl"),
    include_str!("../shaders/water_swell.wgsl"),
    include_str!("../shaders/water_shore.wgsl"),
    include_str!("../../shaders/ground_memory.wgsl"),
    include_str!("../shaders/water_churn.wgsl"),
    include_str!("../shaders/water_river.wgsl"),
);
const SEA: &str = concat!(
    include_str!("../../shaders/surface_lights.wgsl"),
    include_str!("../shaders/terrain_camera.wgsl"),
    include_str!("../shaders/surface_flow.wgsl"),
    include_str!("../shaders/water_swell.wgsl"),
    include_str!("../shaders/water_shore.wgsl"),
    include_str!("../../shaders/ground_memory.wgsl"),
    include_str!("../shaders/water_sea.wgsl"),
);

const SHORE_FUNCTIONS: &[&str] = &[
    "water_depth_colour(",
    "water_depth_clarity(",
    "water_shore_foam(",
    "water_refracted_depth(",
    "water_refraction_offset(",
    "water_caustics(",
];

fn validate(label: &str, source: &str) {
    let module = naga::front::wgsl::parse_str(source).unwrap_or_else(|e| panic!("{label}: {e}"));
    naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
        .validate(&module)
        .unwrap_or_else(|e| panic!("{label}: {e:?}"));
}

#[test]
fn every_water_module_with_shore_optics_validates() {
    validate("standing water", STANDING);
    validate("shrouded water tracks", SHROUDED_TRACKS);
    validate("river and trapezoid", RIVER);
    validate("sea", SEA);
}

#[test]
fn production_water_modules_include_the_shore_optics() {
    let sources = [
        include_str!("impl_pipelines.rs"),
        include_str!("shroud_gpu.rs"),
        include_str!("river_gpu.rs"),
    ];
    let mut modules = 0;
    for source in sources {
        for (i, _) in source.match_indices("include_str!(\"../shaders/water_swell.wgsl\"),") {
            let next = source[i..].lines().nth(1).unwrap_or_default();
            assert!(next.contains("water_shore.wgsl"), "shore optics follow the swell: {next}");
            modules += 1;
        }
    }
    assert_eq!(modules, 4, "standing, shrouded tracks, river and sea");
}

/// Headers of every block enclosing byte `at`, innermost first.
fn enclosing_headers(source: &str, at: usize) -> Vec<&str> {
    let mut depth = 0i32;
    let mut headers = Vec::new();
    for (i, c) in source[..at].char_indices().rev() {
        match c {
            '}' => depth += 1,
            '{' if depth > 0 => depth -= 1,
            '{' => {
                let line_start = source[..i].rfind('\n').map_or(0, |n| n + 1);
                headers.push(source[line_start..=i].trim());
            }
            _ => {}
        }
    }
    headers
}

fn assert_enhanced_only(label: &str, source: &str) {
    let mut calls = 0;
    for name in SHORE_FUNCTIONS {
        for (i, _) in source.match_indices(name) {
            let line_start = source[..i].rfind('\n').map_or(0, |n| n + 1);
            if source[line_start..i].trim_start().starts_with("fn ") {
                continue;
            }
            calls += 1;
            let headers = enclosing_headers(source, i);
            assert!(
                headers.iter().any(|h| h.contains("enhanced") || h.contains("& 4) != 0")),
                "{label}: {name} must be gated on Enhanced surface detail, got {headers:?}"
            );
        }
    }
    assert!(calls > 0, "{label} uses the shore optics");
}

#[test]
fn classic_water_never_reaches_the_shore_optics() {
    assert_enhanced_only("standing", include_str!("../shaders/water.wgsl"));
    assert_enhanced_only("river", include_str!("../shaders/water_river.wgsl"));
    assert_enhanced_only("sea", include_str!("../shaders/water_sea.wgsl"));
    // The shared library itself only defines functions.
    let shore = include_str!("../shaders/water_shore.wgsl");
    assert!(!shore.contains("@fragment") && !shore.contains("@group"));
}

#[test]
fn classic_sea_alpha_keeps_the_cpp_product() {
    let sea = include_str!("../shaders/water_sea.wgsl");
    assert!(sea.contains("var alpha = saturate(base.a * in.alpha);"));
    let water = include_str!("../shaders/water.wgsl");
    assert!(water.contains("let alpha = clamp(tex.a * in.alpha, 0.0, 1.0);"));
}

/// CPU mirrors of the shore optics. Keep in step with water_shore.wgsl.
fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn depth_clarity(opacity: f32, depth: f32) -> f32 {
    if depth < 0.0 {
        return opacity;
    }
    let clear = 1.0 - smoothstep(0.4, 4.5, depth);
    opacity * (1.0 - 0.38 * clear * smoothstep(0.0, 0.4, depth))
}

#[test]
fn shallows_are_clearer_than_deep_water_and_the_rim_is_untouched() {
    let shader = include_str!("../shaders/water_shore.wgsl");
    assert!(shader.contains("let clear = 1.0 - smoothstep(0.4, 4.5, depth);"));
    assert!(shader.contains("return opacity * (1.0 - 0.38 * clear * smoothstep(0.0, 0.4, depth));"));
    assert_eq!(depth_clarity(0.8, -1.0), 0.8, "unsampled planes keep their opacity");
    assert_eq!(depth_clarity(0.8, 0.0), 0.8, "the dry rim is not thinned");
    assert_eq!(depth_clarity(0.8, 9.0), 0.8, "deep water is not thinned");
    let shallow = depth_clarity(0.8, 1.2);
    assert!(shallow < 0.65 && shallow > 0.45, "{shallow}");
    let mut last = depth_clarity(0.8, 1.0);
    for step in 1..40 {
        let next = depth_clarity(0.8, 1.0 + step as f32 * 0.1);
        assert!(next >= last - 1e-6, "opacity grows with the column");
        last = next;
    }
}

/// Largest column the surf band can reach: base run-up, full swell surge
/// and fully stirred water, plus the receding line's tail.
fn foam_reach(surge: f32, stir: f32) -> f32 {
    0.7 + 1.0 * surge + 1.8 * stir
}

#[test]
fn shoreline_foam_hugs_the_waterline_and_widens_with_wakes() {
    let shader = include_str!("../shaders/water_shore.wgsl");
    assert!(shader.contains("let reach = 0.7 + 1.0 * surge + 1.8 * stir;"));
    assert!(shader.contains("if (depth > reach + 0.6) { return 0.0; }"));
    assert!(shader.contains("let wet = smoothstep(0.0, 0.2, depth);"), "bare dry rim");
    // Calm surf stays within a couple of units of the beach; a passing wake
    // or a blast pushes it out but never into open water.
    assert!(foam_reach(0.0, 0.0) + 0.6 < 1.5);
    assert!(foam_reach(1.0, 0.0) + 0.6 < 2.5);
    assert!(foam_reach(1.0, 1.0) + 0.6 <= 4.1);
    assert!(foam_reach(0.5, 1.0) > foam_reach(0.5, 0.0) + 1.5);
    // Every pass whitens with the same night-dimmed foam and adds coverage
    // only in proportion to the painted water so dry texels stay clear.
    for (label, source) in [
        ("standing", include_str!("../shaders/water.wgsl")),
        ("sea", include_str!("../shaders/water_sea.wgsl")),
        ("river", include_str!("../shaders/water_river.wgsl")),
    ] {
        assert_eq!(source.matches("water_shore_foam(").count(), 1, "{label}");
        assert!(source.contains("0.5 * shore * saturate("), "{label}");
        assert!(source.contains("churn + 0.6 * flow.z"), "{label}: wakes stir the surf");
    }
}

/// CPU mirror of the world-space depth gradient water_refracted_depth
/// recovers from screen derivatives.
fn depth_gradient(px: [f32; 2], py: [f32; 2], dx: f32, dy: f32) -> [f32; 2] {
    let det = px[0] * py[1] - px[1] * py[0];
    if det.abs() <= 1e-6 {
        return [0.0; 2];
    }
    [(dx * py[1] - dy * px[1]) / det, (px[0] * dy - py[0] * dx) / det]
}

#[test]
fn refraction_bends_the_column_along_the_seabed_slope() {
    let shader = include_str!("../shaders/water_shore.wgsl");
    assert!(shader.contains("gradient = vec2f(dx * py.y - dy * px.y, px.x * dy - py.x * dx) / det;"));
    assert!(shader.contains("return slope * 0.25 * clamp(depth, 0.0, 12.0);"));
    // A bed shelving at 0.3 along x and -0.1 along z, seen through a
    // rotated and sheared screen footprint, is recovered exactly.
    let grad = [0.3f32, -0.1];
    let px = [0.8f32, 0.35];
    let py = [-0.2f32, 1.1];
    let dx = grad[0] * px[0] + grad[1] * px[1];
    let dy = grad[0] * py[0] + grad[1] * py[1];
    let solved = depth_gradient(px, py, dx, dy);
    assert!((solved[0] - grad[0]).abs() < 1e-5 && (solved[1] - grad[1]).abs() < 1e-5, "{solved:?}");
    // A degenerate footprint (edge-on) leaves the column unbent.
    assert_eq!(depth_gradient([1.0, 0.0], [2.0, 0.0], 0.4, 0.8), [0.0; 2]);
    // The trapezoid pass reads the true bed at the bent point instead.
    let river = include_str!("../shaders/water_river.wgsl");
    assert!(river.contains("bent = water_column(in.world_position + vec3f(offset.x, 0., offset.y)).z;"));
    // Coverage at the rim keeps the exact, unbent column.
    assert!(river.contains("coverage = river.shore.y * smoothstep(0., river.shore.x, depth);"));
}

#[test]
fn buoyancy_is_enhanced_only_settles_when_grounded_and_honours_reduced_motion() {
    use super::TerrainVisualImpl;
    use crate::terrain::HeightMap;
    use glam::Vec3;
    let mut visual = TerrainVisualImpl::new();
    // Flat bed at height zero; a hull afloat ten units above it.
    visual.height_map = Some(HeightMap::new(32, 32, 255.0, 10.0));
    let afloat = Vec3::new(120.0, 10.0, 130.0);
    visual.set_surface_detail(false, false);
    assert!(visual.float_pose(afloat, 0.5, 25.0, 0.0).is_none(), "Classic keeps FloatUpdate");
    visual.set_surface_detail(true, false);
    visual.time = 3.0;
    let riding = visual.float_pose(afloat, 0.5, 25.0, 0.0).expect("Enhanced floats");
    assert!(riding.pitch != 0.0 || riding.roll != 0.0 || riding.heave != 0.0);
    visual.time = 5.5;
    assert_ne!(visual.float_pose(afloat, 0.5, 25.0, 0.0), Some(riding), "rides the moving swell");
    // A wreck resting on the bed settles flat.
    let grounded = visual.float_pose(Vec3::new(120.0, 0.1, 130.0), 0.5, 25.0, 1.0).unwrap();
    assert_eq!(grounded, crate::terrain::water_buoyancy::FloatPose::default());
    // Reduced motion freezes the swell clock, matching the water shader.
    visual.set_surface_detail(true, true);
    visual.time = 3.0;
    let still = visual.float_pose(afloat, 0.5, 25.0, 0.0);
    visual.time = 9.0;
    assert_eq!(visual.float_pose(afloat, 0.5, 25.0, 0.0), still);
    assert!(visual.float_pose(Vec3::NAN, 0.5, 25.0, 0.0).is_none());
}

#[test]
fn sinking_hull_air_reaches_the_water_shader_only_with_surface_detail() {
    let swell = include_str!("../shaders/water_swell.wgsl");
    // Classic leaves every slot empty and the loop ends at the first one.
    assert!(swell.contains("if (site.w <= 0.0) { break; }"));
    assert!(swell.contains("foam += sink_air(p, detail, motion);"));
    assert!(include_str!("../shaders/terrain_camera.wgsl").contains("sink_rings: array<vec4f, 16>,"));
    let site = |x: f32, release: f32| [[x, 2.0, 5.0, 8.0], [3.0, release, 1.5, 0.0]];
    let mut visual = super::TerrainVisualImpl::new();
    visual.admit_sink_rings([site(1.0, 0.8)]);
    assert_eq!(visual.sink_ring_uniforms(), [[0.0; 4]; 16], "Classic");
    visual.set_surface_detail(true, false);
    // Spent and non-finite sites are dropped; at most eight are kept.
    let sources = (0..12).map(|i| site(i as f32, 0.5)).chain([site(f32::NAN, 1.0), site(99.0, 0.0)]);
    visual.admit_sink_rings([site(-1.0, 0.0)].into_iter().chain(sources));
    let rings = visual.sink_ring_uniforms();
    assert_eq!(rings[0], [0.0, 2.0, 5.0, 8.0]);
    assert_eq!(rings[14][0], 7.0);
    visual.set_surface_detail(false, false);
    assert_eq!(visual.sink_ring_uniforms(), [[0.0; 4]; 16]);
}
