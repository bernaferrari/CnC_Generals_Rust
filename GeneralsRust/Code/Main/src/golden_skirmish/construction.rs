//! Search for a legal pad around the existing base, in a stable order.

use super::{GameLogic, Team, Vec3};

pub(super) fn find_legal_build_site_near(
    logic: &GameLogic,
    base: Vec3,
    template_name: &str,
    builder: Option<crate::game_logic::ObjectId>,
) -> Vec3 {
    use crate::game_logic::host_production_buildable_command_residual::LBC_OK;
    // C++ checks the pad at the template's PlacementViewAngle (retail USA
    // structures -45 deg), so a 110x90 Barracks box rotated next to the
    // 120x140 Command Center and its 25-wide factory exit overlaps every pad
    // within ~145 wu (true LBC_OBJECTS_IN_THE_WAY). Walk out far enough to
    // reach genuinely clear ground; every pad still goes through the real LBC.
    // Check candidates as they are needed. Keep ring and cardinal order
    // stable so the first legal pad and the diagnostic fallback stay repeatable.
    let rings = (1..=18).flat_map(|ring| {
        let d = 25.0 + ring as f32 * 15.0;
        (0..16).map(move |i| {
            let a = (i as f32) * std::f32::consts::TAU / 16.0;
            Vec3::new(a.cos() * d, 0.0, a.sin() * d)
        })
    });
    let cardinals = [40.0, 55.0, 70.0, 90.0, 110.0].into_iter().flat_map(|d| {
        [
            Vec3::new(d, 0.0, 0.0),
            Vec3::new(-d, 0.0, 0.0),
            Vec3::new(0.0, 0.0, d),
            Vec3::new(0.0, 0.0, -d),
        ]
    });
    let mut best_fallback = clamp_build_site(logic, base + Vec3::new(40.0, 0.0, 0.0));
    let mut best_code = u32::MAX;
    for off in rings.chain(cardinals) {
        let site = clamp_build_site(logic, base + off);
        let code = logic.legal_build_code_at_for_builder(Team::USA, site, template_name, builder);
        if code == LBC_OK {
            return site;
        }
        // Prefer lower residual codes for debug fallback (0 best).
        if code < best_code {
            best_code = code;
            best_fallback = site;
        }
    }
    best_fallback
}

pub(super) fn clamp_build_site(logic: &GameLogic, desired: Vec3) -> Vec3 {
    let (min, max) = logic.world_bounds();
    // Margin must meet C++ MinDistFromEdgeOfMapForBuild (30 wu residual)
    // plus a small pad — prior 20 wu left LBC_RESTRICTED_TERRAIN after clamp.
    let margin = crate::game_logic::MIN_DIST_FROM_EDGE_OF_MAP_FOR_BUILD + 5.0;
    let min_x = min.x + margin;
    let max_x = max.x - margin;
    let min_z = min.z + margin;
    let max_z = max.z - margin;
    if max_x <= min_x || max_z <= min_z {
        return desired;
    }
    Vec3::new(
        desired.x.clamp(min_x, max_x),
        desired.y,
        desired.z.clamp(min_z, max_z),
    )
}
