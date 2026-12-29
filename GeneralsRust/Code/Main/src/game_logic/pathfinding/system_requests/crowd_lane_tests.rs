use super::*;
use crate::game_logic::pathfinding::LineProbe;
use generals_sim::world_rules::MotionRules;

fn around_wall(rules: MotionRules, kind: KindOf, safe: bool) -> PathRoute {
    let mut system = PathfindingSystem::new(240., 240.);
    system.grid.courtesy = rules.enhanced();
    system.seeker_is_infantry = kind == KindOf::Infantry;
    system
        .grid
        .set_cell_obstacle(GridPos::new(6, 6), false, false);
    let cells: Vec<_> = (2..=10)
        .map(|x| GridPos::new(x, 2))
        .chain((3..=10).map(|y| GridPos::new(10, y)))
        .collect();
    let mut template = ThingTemplate::new("CrowdMember");
    template.add_kind_of(kind).set_health(100.);
    let mut mover = Object::new(template, ObjectId(1), Team::USA);
    mover.motion.navigation.is_safe_path = safe;
    let route = system
        .crowd_route_to_world(
            &cells,
            &mover,
            RouteRequest {
                from_pos: Vec3::new(25., 0., 25.),
                surfaces: SURFACE_GROUND,
                is_crusher: false,
                crusher_level: 0,
                start_layer: PathfindLayerEnum::Ground,
                dest_layer: PathfindLayerEnum::Ground,
            },
            &PathfindingGround::Flat(0.),
            None,
            &FootprintSampleCache::new(),
        )
        .unwrap();
    assert!(route.len() > 2, "the wall must force a bend");
    route
}

// Once the corner is clear, look a few steps up the outgoing leg.
fn lead(route: &PathRoute, bend: usize, rules: MotionRules) -> Vec3 {
    let from = route[bend].lerp(route[bend - 1], 0.1);
    PathfindingSystem::compute_point_on_route_for(
        from,
        route,
        bend - 1,
        None,
        LineProbe { surfaces: SURFACE_GROUND, is_crusher: false, ignore_obstacle: None, receiver: None },
        rules,
    )
    .0
}

#[test]
fn walkers_round_generated_lane_bends_but_keep_the_next_player_waypoint() {
    let rules = MotionRules::Enhanced;
    let mut route = around_wall(rules, KindOf::Infantry, false);
    for bend in 1..route.len() - 1 {
        let aim = lead(&route, bend, rules);
        assert!((aim - route[bend]).dot(route[bend + 1] - route[bend]) > 0.);
    }
    let waypoint = route.len() - 1;
    let post = route[waypoint];
    let end = post + Vec3::X * 60.;
    route.append_route(PathRoute::from_layered(
        vec![post, end],
        vec![PathfindLayerEnum::Ground as u8; 2],
    ));
    assert_eq!(lead(&route, waypoint, rules), post);
    assert_eq!(route.last(), Some(&end));
}

#[test]
fn classic_walkers_safe_moves_and_vehicles_keep_their_lane_anchors() {
    for (rules, kind, safe) in [
        (MotionRules::Classic, KindOf::Infantry, false),
        (MotionRules::Enhanced, KindOf::Infantry, true),
        (MotionRules::Enhanced, KindOf::Vehicle, false),
    ] {
        let route = around_wall(rules, kind, safe);
        assert_eq!(lead(&route, 1, rules), route[1]);
    }
}
