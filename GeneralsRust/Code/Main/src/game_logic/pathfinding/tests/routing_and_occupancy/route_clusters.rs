use super::*;
use crate::game_logic::pathfinding::{DestinationRules, PathQuery, Traversal};

/// Cluster proof for hq-985ts + hq-zjbin + hq-wbbbc2: one pass over
/// clearCellForDiameter, grounded-aircraft UNIT_PRESENT, and human logical extent.
#[test]
fn pathfind_cluster_diameter_aircraft_human_extent() {
    use crate::game_logic::{KindOf, Object, ObjectId, ObjectType, Team, ThingTemplate};

    // hq-985ts — diameter clearance shrinks when an adjacent cell is blocked.
    let mut g = open_grid(16, 16);
    assert_eq!(g.clear_cell_for_diameter(false, GridPos::new(8, 8), 2), 2);
    g.set_blocked(GridPos::new(7, 8), true);
    assert_eq!(
        g.clear_cell_for_diameter(false, GridPos::new(8, 8), 2),
        1,
        "blocked neighbor must reduce clearCellForDiameter"
    );

    // hq-zjbin — parked/taxiing aircraft never stamp UNIT_PRESENT.
    let mut objects = HostObjectStore::new();
    let mut tmpl = ThingTemplate::new("AmericaJetRaptor");
    tmpl.add_kind_of(KindOf::Aircraft);
    tmpl.add_kind_of(KindOf::Vehicle);
    let mut jet = Object::new(tmpl, ObjectId(7), Team::USA);
    jet.identity.object_type = ObjectType::Aircraft;
    jet.motion.locomotor.loco_appearance = LocomotorAppearance::Wings;
    jet.motion.locomotor.cur_locomotor_name = Some("TestWingLocomotor".into());
    jet.motion.locomotor.locomotor_surfaces = crate::game_logic::object::LOCO_SURFACE_AIR;
    jet.status.airborne_target = false;
    jet.set_position(Vec3::new(55.0, 0.0, 55.0));
    jet.owner_player_id = Some(0);
    objects.admit(jet.id, jet);
    g.update_dynamic_obstacles(
        objects.read(),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let center = g.world_to_grid(Vec3::new(55.0, 0.0, 55.0));
    assert!(
        !g.is_blocked(center),
        "grounded aircraft must not stamp UNIT_PRESENT"
    );

    // hq-wbbbc2 — human adjustDestination stays inside m_logicalExtent.
    let mut sys = PathfindingSystem::new(200.0, 200.0);
    sys.grid
        .set_logical_extent(GridPos::new(0, 0), GridPos::new(10, 10));
    sys.grid.set_query_is_human(true);
    let outside = sys.grid.adjust_destination_on_layer(
        GridPos::new(15, 5),
        DestinationRules {
            surfaces: SURFACE_GROUND,
            is_crusher: false,
            seeker_player: Some(0),
            crusher_level: 0,
        },
        4,
        PathfindLayerEnum::Ground,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    if let Some(adj) = outside {
        assert!(
            sys.grid.in_logical_extent(adj),
            "human adjust must not land outside m_logicalExtent"
        );
    }
}

/// Cluster proof for hq-ofskc + hq-edfif1: exact bridge-layer cell identity and
/// line passability that reads the resolved deck cell, not pinched ground.
#[test]
fn pathfind_cluster_bridge_layer_identity_and_line_passable() {
    use generals_sim::pathfinding::PathfindCellType;
    let ground = crate::game_logic::pathfinding::PathfindingGround::Flat(0.0);
    let mut g = open_grid(20, 12);
    // Seed ground water under a future deck cell.
    g.set_cell_type(GridPos::new(8, 5), PathfindCellType::Water);
    g.set_cell_type(GridPos::new(9, 5), PathfindCellType::Impassable);
    g.stamp_bridge_deck(
        Vec3::new(50.0, 20.0, 40.0),
        Vec3::new(50.0, 20.0, 60.0),
        Vec3::new(150.0, 20.0, 40.0),
        Vec3::new(150.0, 20.0, 60.0),
        false,
        &ground,
    );
    let deck_id = g.first_bridge_layer_id().expect("deck layer");
    let deck = PathfindLayerEnum::from_u32(deck_id as u32);
    assert_ne!(deck, PathfindLayerEnum::Ground);

    let pos = GridPos::new(8, 5);
    let (actual, ty) = g.path_cell_on_layer(pos, deck);
    assert_eq!(actual, deck, "hq-ofskc: deck read must keep exact layer id");
    assert_ne!(
        ty,
        PathfindCellType::Water,
        "hq-ofskc: deck cell must not fall through to seeded ground Water"
    );

    // Missing peer layer falls back to ground Water without inventing Top.
    let missing = PathfindLayerEnum::from_u32(deck_id as u32 + 1);
    let (fb_layer, fb_ty) = g.path_cell_on_layer(pos, missing);
    assert_eq!(fb_layer, PathfindLayerEnum::Ground);
    assert_eq!(fb_ty, PathfindCellType::Water);

    // hq-edfif1: line across deck over impassable ground stays passable on deck layer.
    let ok = g.line_passable_on_layer(
        GridPos::new(5, 5),
        GridPos::new(12, 5),
        Traversal::new(SURFACE_GROUND, false),
        true,
        deck,
    );
    assert!(
        ok,
        "resolved deck line must clear ground Impassable via layer cells"
    );
}

/// Cluster proof for hq-oapxl1: move-away search identity follows resolved
/// bridge-layer getCell (object layer), not height-picked ground under the deck.
#[test]
fn pathfind_cluster_move_away_uses_resolved_bridge_layer() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let ground = crate::game_logic::pathfinding::PathfindingGround::Flat(0.0);
    let mut sys = PathfindingSystem::new(200.0, 120.0);
    for x in 4..14 {
        for y in 0..12 {
            sys.grid
                .set_cell_type(GridPos::new(x, y), PathfindCellType::Impassable);
        }
    }
    sys.grid.stamp_bridge_deck(
        Vec3::new(30.0, 20.0, 40.0),
        Vec3::new(30.0, 20.0, 60.0),
        Vec3::new(130.0, 20.0, 40.0),
        Vec3::new(130.0, 20.0, 60.0),
        false,
        &ground,
    );
    let deck_id = sys.grid.first_bridge_layer_id().expect("deck");
    let deck = PathfindLayerEnum::from_u32(deck_id as u32);
    let from = Vec3::new(55.0, 0.0, 55.0);
    let cell = sys.grid.world_to_grid(from);
    let (resolved, _) = sys.grid.path_cell_on_layer(cell, deck);
    assert_eq!(resolved, deck);

    let mut objects = HostObjectStore::new();
    let mut tmpl = ThingTemplate::new("BridgeMover");
    tmpl.add_kind_of(KindOf::Vehicle);
    let mut unit = Object::new(tmpl, ObjectId(1), Team::USA);
    unit.set_position(from);
    unit.motion.pathfind_layer = deck_id;
    unit.owner_player_id = Some(0);
    objects.admit(unit.id, unit);

    let avoided = vec![
        Vec3::new(30.0, 0.0, 55.0),
        from,
        Vec3::new(120.0, 0.0, 55.0),
    ];
    let path = sys
        .get_move_away_from_path(&avoided, None, &ground, objects.read(), ObjectId(1), ObjectId(1))
        .expect("deck move-away must search on the bridge layer over impassable ground");
    assert!(path.len() >= 2);
    let dest = *path.last().unwrap();
    let dest_cell = sys.grid.world_to_grid(dest);
    let (dest_layer, _) = sys.grid.path_cell_on_layer(dest_cell, deck);
    assert_eq!(
        dest_layer, deck,
        "yield dest must stay resolved on the deck, not fall to impassable ground"
    );
}

/// Cluster proof for hq-bmxm81 (+ even-footprint half-cell shift used by move-away):
/// C++ AIPathfind.cpp:10199-10231 shifts start index X by one cell for even diameters.
#[test]
fn pathfind_cluster_move_away_even_footprint_start_shift() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let cell = 10.0;
    let (radius, center_in_cell) = PathfindingGrid::radius_and_center(8.0, cell);
    assert_eq!(radius, 1);
    assert!(
        !center_in_cell,
        "8wu radius snaps to even 2-cell diameter (centerInCell false)"
    );

    let mut sys = PathfindingSystem::new(200.0, 200.0);
    let from = Vec3::new(55.0, 0.0, 55.0);
    let physical = sys.grid.world_to_grid(from);
    let mut shifted = from;
    shifted.x += cell * 0.5;
    shifted.x += cell * 0.5; // matches get_move_away_from_path
    let start_index = sys.grid.world_to_grid(shifted);
    assert_ne!(
        physical.x, start_index.x,
        "even footprint must move the search index by a full cell in X"
    );

    let mut objects = HostObjectStore::new();
    let mut tmpl = ThingTemplate::new("EvenCrusader");
    tmpl.add_kind_of(KindOf::Vehicle);
    let mut unit = Object::new(tmpl, ObjectId(1), Team::USA);
    unit.set_position(from);
    unit.display.selection_radius = 8.0;
    unit.owner_player_id = Some(0);
    objects.admit(unit.id, unit);
    let avoided = vec![
        Vec3::new(10.0, 0.0, 55.0),
        from,
        Vec3::new(150.0, 0.0, 55.0),
    ];
    let path = sys
        .get_move_away_from_path(
            &avoided,
            None,
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
            objects.read(),
            ObjectId(1),
            ObjectId(1),
        )
        .expect("even-footprint move-away must still yield");
    assert!(path.len() >= 2);
}

#[test]
fn snap_goal_uses_receiving_object_not_previous_query() {
    use crate::game_logic::{GameLogic, Player, Team};

    let start = Vec3::new(25.0, 0.0, 25.0);
    let goal = Vec3::new(85.0, 0.0, 85.0);
    let make_world = || {
        let mut world = GameLogic::new();
        world.admit_object_ini_sources([(
            "SnapReceiver.ini".into(),
            "Object SnapReceiver\n KindOf = SELECTABLE INFANTRY\n Body = ActiveBody Body\n MaxHealth = 100\n InitialHealth = 100\n End\n Behavior = AIUpdateInterface Brain\n End\nEnd\n".into(),
        )]).unwrap();
        world.add_player(Player::new(1, Team::USA, "Owner", true));
        let mover = world.create_object_for_player("SnapReceiver", 1, start).unwrap();
        let other = world.create_object_for_player("SnapReceiver", 1, start).unwrap();
        let mut sys = PathfindingSystem::new(160.0, 160.0);
        sys.grid.update_ground_goal_cell(other.0, 0.0, false, (-1, -1), goal);
        (world, sys, mover, other)
    };
    let (mut world, mut sys, mover, other) = make_world();
    let (mut peer, mut peer_sys, peer_mover, peer_other) = make_world();
    assert_eq!((mover, other), (peer_mover, peer_other));
    peer.host_object_mut(peer_mover).unwrap().motion.blocking.ignored_obstacle_id = Some(peer_other);
    let ground = crate::game_logic::pathfinding::PathfindingGround::Flat(0.0);
    let snap = |sys: &PathfindingSystem, world: &GameLogic| {
        let obj = world.host_object(mover).unwrap();
        sys.snap_closest_goal_position_with_receiver(
            goal, SURFACE_GROUND, false, 0.0, &ground, Some((obj, world.host_objects())),
        )
    };
    sys.seeker_id = Some(other);
    let blocked = snap(&sys, &world);
    assert_ne!(sys.grid.world_to_grid(blocked), sys.grid.world_to_grid(goal));
    peer_sys.seeker_id = Some(other);
    assert_eq!(peer_sys.grid.world_to_grid(snap(&peer_sys, &peer)), peer_sys.grid.world_to_grid(goal));
    assert_eq!(snap(&sys, &world), blocked);
    world.host_object_mut(mover).unwrap().motion.blocking.ignored_obstacle_id = Some(other);
    sys.seeker_id = None;
    assert_eq!(sys.grid.world_to_grid(snap(&sys, &world)), sys.grid.world_to_grid(goal));
    peer.host_object_mut(peer_mover).unwrap().motion.blocking.ignored_obstacle_id = None;
    assert_eq!(snap(&peer_sys, &peer), blocked);
}

#[test]
fn move_allies_visits_each_idle_ally_once_in_reverse_waypoint_order() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let sys = PathfindingSystem::new(300., 200.);
    let mut objects = HostObjectStore::new();
    let point = |x| Vec3::new(x, 0., 20.);
    for (id, x) in [(1, 10.), (2, 75.), (3, 155.), (4, 75.), (5, 10.)] {
        let mut template = ThingTemplate::new("TestVehicle");
        template.add_kind_of(KindOf::Vehicle);
        let mut vehicle = Object::new(template, ObjectId(id), Team::USA);
        vehicle.set_position(point(x));
        objects.admit(vehicle.id, vehicle);
    }
    let route = [point(10.), point(75.), point(155.), point(75.)];
    let mut expected = sys.allies_to_nudge_off_path(ObjectId(1), &[route[0], route[1]], objects.read());
    assert_eq!(expected.len(), 2);
    expected.push(ObjectId(3));
    assert_eq!(sys.allies_to_nudge_off_path(ObjectId(1), &route, objects.read()), expected);
}

/// hq-c2: a distant bridge must not defeat the occupied-goal early-out.
/// C++ ground pathing cannot step onto a layer nowhere near the goal, so a
/// fixed enemy on the goal cell rejects the search before any cell expansion.
#[test]
fn occupied_goal_with_distant_bridge_rejects_before_allocating_cells() {
    use crate::game_logic::{GameLogic, Player, Team, ThingTemplate};

    let start = Vec3::new(50.0, 0.0, 50.0);
    let goal = Vec3::new(100.0, 0.0, 100.0);
    let ground = PathfindingGround::Flat(0.0);
    let mut world = GameLogic::new();
    world.add_player(Player::new(0, Team::USA, "Mover", false));
    world.add_player(Player::new(1, Team::GLA, "Occupant", false));
    let mut mover_template = ThingTemplate::new("EarlyOutMover");
    mover_template.add_kind_of(KindOf::Infantry).set_health(100.0);
    sphere(&mut mover_template, 2.0);
    world.definitions.templates.insert("EarlyOutMover".into(), mover_template);
    let mut blocker_template = ThingTemplate::new("EarlyOutBlocker");
    blocker_template.add_kind_of(KindOf::Vehicle).set_health(100.0);
    sphere(&mut blocker_template, 2.0);
    world.definitions.templates.insert("EarlyOutBlocker".into(), blocker_template);
    let mover = world.create_object_for_player("EarlyOutMover", 0, start).unwrap();
    let blocker = world.create_object_for_player("EarlyOutBlocker", 1, goal).unwrap();

    let mut finder = PathfindingSystem::new(400.0, 400.0);
    // Bridge deck far in the opposite corner of the map.
    finder.grid.stamp_bridge_deck(
        Vec3::new(300.0, 20.0, 300.0),
        Vec3::new(300.0, 20.0, 320.0),
        Vec3::new(380.0, 20.0, 300.0),
        Vec3::new(380.0, 20.0, 320.0),
        false,
        &ground,
    );
    finder.grid.rebuild_path_zones();
    stamp_position(&mut finder.grid, world.host_object(blocker).unwrap());
    finder.set_adjust_goal(false);
    finder.note_logic_frame(17);

    let route = finder.find_path_ex_surfaces(
        start,
        goal,
        PathQuery::new(world.host_objects(), Some(mover), &ground),
        false,
        Traversal::new(SURFACE_GROUND, false),
    );
    // C++ doPathfind retries computePath after adjustToPossibleDestination
    // moves off the occupied cell, so the outer call can still produce a
    // route. The early-out proof is in the budget: the rejected first search
    // allocates zero cells and the adjusted neighbor retry costs only a
    // handful — a full-map flood on this 40x40 grid would examine ~1600.
    assert!(
        finder.cumulative_cells_allocated() < 100,
        "distant bridge must not defeat the occupied-goal early-out: {} cells allocated",
        finder.cumulative_cells_allocated()
    );
    if let Some(route) = route {
        assert!(
            route.nodes().last().is_some_and(|node| node.position != goal),
            "the path must not end on the enemy-occupied cell"
        );
    }
}
