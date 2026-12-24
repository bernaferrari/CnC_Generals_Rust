//! Enhanced shallow-water optics: depth colour, clear shallows, shoreline
//! foam and refraction validate in every water module and stay behind the
//! surface-detail bit, so Classic water shades exactly as before.

const STANDING: &str = concat!(
    include_str!("../../shaders/surface_lights.wgsl"),
    include_str!("../shaders/terrain_camera.wgsl"),
    include_str!("../shaders/surface_flow.wgsl"),
    include_str!("../shaders/water_swell.wgsl"),
    include_str!("../shaders/water_shore.wgsl"),
    include_str!("../shaders/water_surface.wgsl"),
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
    include_str!("../shaders/water_surface.wgsl"),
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
    include_str!("../shaders/water_surface.wgsl"),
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
    include_str!("../shaders/water_surface.wgsl"),
    include_str!("../../shaders/ground_memory.wgsl"),
    include_str!("../shaders/water_sea.wgsl"),
);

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
    // One surface whitens every kind of water, and wakes stir all of them.
    assert_eq!(include_str!("../shaders/water_surface.wgsl").matches("water_shore_foam(").count(), 1);
    for (label, source) in [
        ("standing", include_str!("../shaders/water.wgsl")),
        ("sea", include_str!("../shaders/water_sea.wgsl")),
        ("river", include_str!("../shaders/water_river.wgsl")),
    ] {
        assert_eq!(source.matches("living_water(").count(), 1, "{label}");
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
