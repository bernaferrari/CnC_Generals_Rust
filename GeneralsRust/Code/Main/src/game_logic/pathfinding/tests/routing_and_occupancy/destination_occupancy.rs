use super::*;
use crate::game_logic::pathfinding::DestinationRules;

/// hq-dypfr: adjustToPossibleDestination walks near a blocked seed dest.
#[test]
fn adjust_to_possible_destination_walks_near_blocked_goal() {
    let mut g = open_grid(8, 8);
    g.set_cell_type(GridPos::new(6, 4), PathfindCellType::Impassable);
    g.rebuild_path_zones();
    let start = g.grid_to_world(
        GridPos::new(1, 4),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let mut dest = g.grid_to_world(
        GridPos::new(6, 4),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert!(
        super::super::adjust_fixture(&g,
            start,
            &mut dest,
            SURFACE_GROUND,
            false,
            0.0,
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0)
        ),
        "must find a same-zone cell near the impassable seed"
    );
    assert_ne!(g.world_to_grid(dest), GridPos::new(6, 4));
    assert!(g.quick_path_exists(start, dest));
}

/// hq-dypfr: C++ worldToCell outside bounds fails adjustToPossibleDestination.
#[test]
fn adjust_to_possible_destination_out_of_bounds_fails() {
    let g = open_grid(8, 8);
    let start = g.grid_to_world(
        GridPos::new(1, 1),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let mut dest = Vec3::new(50_000.0, 0.0, 50_000.0);
    assert!(!super::super::adjust_fixture(&g,
        start,
        &mut dest,
        SURFACE_GROUND,
        false,
        0.0,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0)
    ));
}

#[test]
fn simultaneous_orders_reach_both_columns_and_preserve_dispatch_order() {
    let mut sys = PathfindingSystem::new(100.0, 100.0);
    let mk = |id: u32| PendingHostPath {
        unit_id: ObjectId(id),
        start: Vec3::ZERO,
        destination: Vec3::new(id as f32, 0.0, 0.0),
        waypoints: Vec::new(),
        aircraft: false,
        surfaces: SURFACE_GROUND,
        is_crusher: false,
        ignore_obstacle: None,
        adjust_destinations: true,
        follow_path_appends: Vec::new(),
    };
    for group in [1..=1050, 1051..=1200] {
        for id in group {
            assert!(sys.queue_path(mk(id)));
        }
    }
    // Retargeting someone in either column keeps their place in the queue.
    for id in [42, 512, 1122] {
        assert!(sys.queue_path(mk(id)));
    }
    assert_eq!(sys.pending_path_count(), 1200);
    let drained = sys.take_pending_paths();
    assert!(drained.iter().map(|p| p.unit_id).eq((1..=1200).map(ObjectId)));
    assert_eq!(sys.pending_path_count(), 0);
}

/// hq-p1pwi: moveAllies leaves packing/unpacking units planted.
#[test]
fn move_allies_skips_deploy_style_busy() {
    use crate::game_logic::host_deploy_style::{HostDeployStyleData, HostDeployStyleState};
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let sys = PathfindingSystem::new(200.0, 200.0);
    let mut objects = HostObjectStore::new();
    let mut mover_t = ThingTemplate::new("Ranger");
    mover_t.add_kind_of(KindOf::Infantry);
    let mut mover = Object::new(mover_t, ObjectId(1), Team::USA);
    mover.set_position(Vec3::new(10.0, 0.0, 10.0));
    objects.admit(mover.id, mover);

    let mut idle_t = ThingTemplate::new("Humvee");
    idle_t.add_kind_of(KindOf::Vehicle);
    let mut idle = Object::new(idle_t, ObjectId(2), Team::USA);
    idle.set_position(Vec3::new(50.0, 0.0, 10.0));
    objects.admit(idle.id, idle);

    let mut busy_t = ThingTemplate::new("NukeCannon");
    busy_t.add_kind_of(KindOf::Vehicle);
    let mut busy = Object::new(busy_t, ObjectId(3), Team::USA);
    busy.set_position(Vec3::new(60.0, 0.0, 10.0));
    let mut style = HostDeployStyleData::default();
    style.state = HostDeployStyleState::Deploying;
    busy.squad.deploy_style = Some(style);
    objects.admit(busy.id, busy);

    let path = vec![
        Vec3::new(10.0, 0.0, 10.0),
        Vec3::new(50.0, 0.0, 10.0),
        Vec3::new(60.0, 0.0, 10.0),
    ];
    let nudged = sys.allies_to_nudge_off_path(ObjectId(1), &path, objects.read());
    assert!(
        nudged.contains(&ObjectId(2)),
        "idle ally on the path must scoot"
    );
    assert!(
        !nudged.contains(&ObjectId(3)),
        "packing unit must stay planted"
    );
}

/// hq-8cfgs: 4-corner CLEAR / pinch CLIFF / dest layer / walk-on-wall A*.
#[test]
fn layer_wall_classify_and_search() {
    let mut g = open_grid(16, 16);
    g.set_wall_height(12.0);
    // Fat enough that cell (8,8) and its 3x3 are 4-corner CLEAR (no pinch).
    g.add_wall_piece(1, Vec3::new(85.0, 0.0, 85.0), 0.0, 40.0, 40.0);
    g.allocate_and_classify_wall_layer();
    assert!(g.wall_piece_count() == 1);
    let center = GridPos::new(8, 8);
    assert_eq!(
        g.layer_cell_type(LAYER_WALL_ID, center),
        Some(PathfindCellType::Clear),
        "interior 4-corner cell must be CLEAR on LAYER_WALL"
    );
    // Cell (4,8) is [40,50]×[80,90]: two corners on the 40-radius deck.
    assert_eq!(
        g.layer_cell_type(LAYER_WALL_ID, GridPos::new(4, 8)),
        Some(PathfindCellType::BridgeImpassable),
        "1–3 corner cells are BRIDGE_IMPASSABLE (AIPathfind.cpp:3794-3796)"
    );
    g.clear_static_blocks();
    assert_eq!(
        g.layer_cell_type(LAYER_WALL_ID, center),
        Some(PathfindCellType::Clear),
        "terrain rebuild must reclassify remaining wall pieces"
    );
    let on_wall = Vec3::new(85.0, 12.0, 85.0);
    assert!(g.is_point_on_wall(on_wall));
    assert_eq!(
        g.layer_for_destination(
            on_wall,
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0)
        ),
        PathfindLayerEnum::Wall,
        "dest at wall height on a CLEAR cell is LAYER_WALL"
    );
    let on_ground = Vec3::new(85.0, 0.0, 85.0);
    assert_ne!(
        g.layer_for_destination(
            on_ground,
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0)
        ),
        PathfindLayerEnum::Wall,
        "ground-height click on the footprint stays off LAYER_WALL"
    );
    g.remove_wall_piece(1);
    assert_eq!(g.wall_piece_count(), 0);
    assert!(
        g.layer_cell_type(LAYER_WALL_ID, center).is_none(),
        "removing the last piece drops LAYER_WALL"
    );
    assert!(!g.is_point_on_wall(on_wall));
}

#[test]
fn infantry_paths_along_classified_wall() {
    let mut sys = PathfindingSystem::new(160.0, 160.0);
    sys.set_wall_height(12.0);
    for x in 4..13 {
        sys.grid
            .set_cell_type(GridPos::new(x, 8), PathfindCellType::Obstacle);
    }
    sys.grid
        .add_wall_piece(7, Vec3::new(85.0, 0.0, 85.0), 0.0, 50.0, 25.0);
    sys.grid.allocate_and_classify_wall_layer();
    let objects = HostObjectStore::new();
    let from = Vec3::new(50.0, 12.0, 85.0);
    let to = Vec3::new(110.0, 12.0, 85.0);
    assert_eq!(
        sys.grid.layer_for_destination(
            from,
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0)
        ),
        PathfindLayerEnum::Wall
    );
    assert_eq!(
        sys.grid.layer_for_destination(
            to,
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0)
        ),
        PathfindLayerEnum::Wall
    );
    let path = sys.find_path(
        from,
        to,
        objects.read(),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert!(
        path.as_ref().map(|p| p.coords().len() >= 2).unwrap_or(false),
        "infantry A* must walk LAYER_WALL over the blocked ground"
    );
}

#[test]
fn wall_reclassification_resets_only_the_classified_layer_claims() {
    let mut grid = open_grid(32, 32);
    let wall = PathfindLayerEnum::Wall;
    let ground = PathfindLayerEnum::Ground;
    let kept_deck = GridPos::new(17, 8);
    grid.add_wall_piece(1, Vec3::new(85.0, 0.0, 85.0), 0.0, 35.0, 35.0);
    grid.add_wall_piece(2, Vec3::new(175.0, 0.0, 85.0), 0.0, 35.0, 35.0);
    grid.allocate_and_classify_wall_layer();
    assert_eq!(grid.path_cell_on_layer(kept_deck, wall), (wall, PathfindCellType::Clear));

    for (layer, unit) in [(wall, 3), (ground, 4)] {
        grid.mark_occupancy(kept_deck, false, unit, layer);
        grid.mark_occupancy(kept_deck, true, unit, layer);
    }
    assert_eq!(grid.raw_occupancy_bits(kept_deck, wall).goal_unit, 3);
    assert_eq!(grid.raw_occupancy_bits(kept_deck, wall).pos_unit, 3);

    grid.remove_wall_piece(1);

    assert_eq!(grid.path_cell_on_layer(kept_deck, wall), (wall, PathfindCellType::Clear));
    let wall_claims = grid.raw_occupancy_bits(kept_deck, wall);
    let ground_claims = grid.raw_occupancy_bits(kept_deck, ground);
    assert_eq!((wall_claims.pos_unit, wall_claims.goal_unit), (0, 0));
    assert_eq!((ground_claims.pos_unit, ground_claims.goal_unit), (4, 4));
    assert!(!grid.occupant_slots.contains_key(&3));
    assert!(grid.occupant_slots.contains_key(&4));
}

/// hq-1bkmw: infantry occupancy is getRadiusAndCenter (1 cell), not 3×3.
#[test]
fn infantry_occupancy_is_single_cell() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut g = open_grid(16, 16);
    let mut objects = HostObjectStore::new();
    let mut tmpl = ThingTemplate::new("Ranger");
    tmpl.add_kind_of(KindOf::Infantry);
    sphere(&mut tmpl, 5.0);
    let mut inf = Object::new(tmpl, ObjectId(1), Team::USA);
    inf.set_position(Vec3::new(55.0, 0.0, 55.0));
    inf.owner_player_id = Some(0);
    inf.display.selection_radius = 5.0;
    stamp_position(&mut g, &inf);
    objects.admit(inf.id, inf);
    g.update_dynamic_obstacles(
        objects.read(),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let center = g.world_to_grid(Vec3::new(55.0, 0.0, 55.0));
    assert!(g.is_blocked(center), "infantry center cell must occupy");
    assert!(
        !g.is_blocked(GridPos::new(center.x + 1, center.y)),
        "r=5 infantry must not stamp a 3x3 Chebyshev"
    );
    assert!(
        !g.is_blocked(GridPos::new(center.x, center.y + 1)),
        "r=5 infantry must not stamp a 3x3 Chebyshev"
    );
}

/// hq-7q7d9: landing dest rejects Obstacle and scans aircraft radius.
#[test]
fn landing_dest_rejects_obstacle_and_uses_radius() {
    let mut g = open_grid(16, 16);
    let obstacle = GridPos::new(5, 5);
    g.set_cell_type(obstacle, PathfindCellType::Obstacle);
    let land = g
        .adjust_to_landing_destination(obstacle, 400, PathfindLayerEnum::Ground)
        .expect("spiral off obstacle");
    assert_ne!(land, obstacle);
    assert_ne!(g.cell_type(land), PathfindCellType::Obstacle);

    let rail = GridPos::new(8, 8);
    g.set_cell_type(rail, PathfindCellType::BridgeImpassable);
    let land_rail = g
        .adjust_to_landing_destination(rail, 400, PathfindLayerEnum::Ground)
        .expect("spiral off bridge rail");
    assert_ne!(g.cell_type(land_rail), PathfindCellType::BridgeImpassable);

    let mut g2 = open_grid(16, 16);
    g2.set_cell_type(GridPos::new(6, 5), PathfindCellType::Obstacle);
    let dest = GridPos::new(5, 5);
    assert_eq!(
        g2.adjust_to_landing_destination_for(dest, 400, PathfindLayerEnum::Ground, 0, true),
        Some(dest),
        "radius 0 may land on a clear center"
    );
    let wide = g2
        .adjust_to_landing_destination_for(dest, 400, PathfindLayerEnum::Ground, 1, true)
        .expect("spiral off radius-1 obstacle");
    assert_ne!(
        wide, dest,
        "radius 1 footprint must refuse neighbor Obstacle"
    );
}

#[test]
fn landing_checks_ground_goals_without_the_previous_routes_ignore() {
    let mut system = PathfindingSystem::new(160.0, 160.0);
    let requested = GridPos::new(5, 5);
    let reserved_by = ObjectId(17);
    system.grid.mark_occupancy(requested, true, reserved_by.0, PathfindLayerEnum::Ground);
    system.set_ignore_obstacle(Some(reserved_by));
    let available = |id| system.grid.check_for_landing(
        requested, PathfindLayerEnum::Ground, 0, true, |goal| goal == id,
    );
    assert!(available(reserved_by));
    assert!(!available(ObjectId(18)));

    assert_eq!(
        system.grid.adjust_to_landing_destination(requested, 400, PathfindLayerEnum::Ground),
        Some(GridPos::new(6, 5)),
        "the NULL receiver refuses every ground reservation"
    );
}

#[test]
fn landing_search_can_reenter_the_grid_and_uses_the_selected_cells_height() {
    let system = PathfindingSystem::new(160.0, 160.0);
    let ground = PathfindingGround::Flat(7.0);
    let requested = Vec3::new(-15.0, 80.0, 25.0);
    let on_map = Vec3::new(15.0, 20.0, 25.0);
    let just_outside = Vec3::new(-0.25, 20.0, 25.0);
    assert_eq!(
        system.adjust_to_landing_destination(on_map, requested, &ground),
        Vec3::new(5.0, 7.0, 25.0),
        "the first inward candidate is the center of grid cell (0, 2)"
    );
    assert_eq!(
        system.adjust_to_landing_destination(just_outside, requested, &ground),
        requested,
        "only an already off-map aircraft keeps its off-map scripted target"
    );
}

/// hq-lhwsl: yield A* walks off the avoided path, not a 20wu shove.
#[test]
fn get_move_away_from_path_leaves_avoided_route() {
    let mut sys = PathfindingSystem::new(200.0, 200.0);
    let from = Vec3::new(50.0, 0.0, 50.0);
    let avoided = vec![
        Vec3::new(10.0, 0.0, 50.0),
        Vec3::new(50.0, 0.0, 50.0),
        Vec3::new(150.0, 0.0, 50.0),
    ];
    let mut fixture = super::super::super::standalone_path_fixture();
    fixture.get_mut(&ObjectId(1)).unwrap().set_position(from);
    let path = sys
        .get_move_away_from_path(
            &avoided,
            None,
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
            fixture.read(),
            ObjectId(1),
            ObjectId(1),
        )
        .expect("yield path");
    assert!(path.len() >= 2);
    let dest = *path.last().unwrap();
    assert!(
        (dest.x - from.x).abs() > 1.0 || (dest.z - from.z).abs() > 1.0,
        "must leave the start cell, dest={dest:?}"
    );
    assert!(
        (dest.z - 50.0).abs() > 5.0 || dest.x < 20.0 || dest.x > 140.0,
        "dest must not sit on the avoided corridor, dest={dest:?}"
    );
}

/// hq-fyn6i: moveAllies uses ALLIES / ignoreObstacle / mover radius.
#[test]
fn move_allies_uses_allies_radius_and_ignore() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut sys = PathfindingSystem::new(200.0, 200.0);
    let mut masks = [0u16; 16];
    masks[0] = 1u16 << 0 | 1u16 << 1;
    masks[1] = 1u16 << 0 | 1u16 << 1;
    sys.set_player_ally_masks(masks);

    let mut objects = HostObjectStore::new();
    let mut mover_t = ThingTemplate::new("Overlord");
    mover_t.add_kind_of(KindOf::Vehicle);
    sphere(&mut mover_t, 25.0);
    let mut mover = Object::new(mover_t, ObjectId(1), Team::USA);
    mover.set_position(Vec3::new(10.0, 0.0, 10.0));
    mover.display.selection_radius = 25.0;
    mover.owner_player_id = Some(0);
    objects.admit(mover.id, mover);

    let mut ally_t = ThingTemplate::new("Battlemaster");
    ally_t.add_kind_of(KindOf::Vehicle);
    let mut ally = Object::new(ally_t, ObjectId(2), Team::China);
    ally.set_position(Vec3::new(70.0, 0.0, 10.0));
    ally.owner_player_id = Some(1);
    objects.admit(ally.id, ally);

    let mut ignored_t = ThingTemplate::new("Dozer");
    ignored_t.add_kind_of(KindOf::Vehicle);
    ignored_t.add_kind_of(KindOf::Dozer);
    let mut ignored = Object::new(ignored_t, ObjectId(3), Team::USA);
    ignored.set_position(Vec3::new(80.0, 0.0, 10.0));
    ignored.owner_player_id = Some(0);
    objects.admit(ignored.id, ignored);

    let mut off_t = ThingTemplate::new("Humvee");
    off_t.add_kind_of(KindOf::Vehicle);
    let mut off = Object::new(off_t, ObjectId(4), Team::USA);
    off.set_position(Vec3::new(70.0, 0.0, 40.0));
    off.owner_player_id = Some(0);
    objects.admit(off.id, off);

    let path = vec![Vec3::new(10.0, 0.0, 10.0), Vec3::new(80.0, 0.0, 10.0)];
    sys.set_ignore_obstacle(Some(ObjectId(3)));
    let nudged = sys.allies_to_nudge_off_path(ObjectId(1), &path, objects.read());
    assert!(
        nudged.contains(&ObjectId(2)),
        "allied other-player unit on the Overlord radius must scoot"
    );
    assert!(
        !nudged.contains(&ObjectId(3)),
        "ignoreObstacle must stay planted"
    );
    assert!(
        !nudged.contains(&ObjectId(4)),
        "unit off the mover footprint must not fidget"
    );
}

/// hq-8lb00: oriented box, not a clamped selection-radius square.
#[test]
fn structure_box_footprint_is_not_clamped_square() {
    use crate::game_logic::{
        HostGeometryInfo, HostGeometryType, KindOf, Object, ObjectId, Team, ThingTemplate,
    };
    let mut sys = PathfindingSystem::new(200.0, 200.0);
    let mut objects = HostObjectStore::new();
    let mut tmpl = ThingTemplate::new("LongThinFactory");
    tmpl.add_kind_of(KindOf::Structure);
    tmpl.geometry.geometry_info = HostGeometryInfo {
        geom_type: HostGeometryType::Box,
        is_small: false,
        height: 20.0,
        major_radius: 40.0,
        minor_radius: 8.0,
        authored: true,
    };
    let mut factory = Object::new(tmpl, ObjectId(1), Team::USA);
    factory.set_position(Vec3::new(80.0, 0.0, 80.0));
    factory.set_orientation(0.0);
    objects.admit(factory.id, factory);
    sys.apply_structure_static_blocks(
        objects.read(),
        0.0,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let center = sys.grid.world_to_grid(Vec3::new(80.0, 0.0, 80.0));
    assert!(sys.grid.is_static_blocked(center), "box center must stamp");
    let along_major = sys.grid.world_to_grid(Vec3::new(110.0, 0.0, 80.0));
    assert!(
        sys.grid.is_static_blocked(along_major),
        "long major axis must stamp past a 4-cell clamp"
    );
    let off_minor = sys.grid.world_to_grid(Vec3::new(80.0, 0.0, 110.0));
    assert!(
        !sys.grid.is_static_blocked(off_minor),
        "thin minor axis must not become a square"
    );
}

/// hq-hjx23: C++ pinch pass after structure stamp.
#[test]
fn structure_placement_runs_pinch_pass() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut sys = PathfindingSystem::new(200.0, 200.0);
    let mut objects = HostObjectStore::new();
    let mut tmpl = ThingTemplate::new("AmericaWarFactory");
    tmpl.add_kind_of(KindOf::Structure);
    let mut factory = Object::new(tmpl, ObjectId(2), Team::USA);
    factory.set_position(Vec3::new(80.0, 0.0, 80.0));
    factory.display.selection_radius = 15.0;
    objects.admit(factory.id, factory);
    sys.apply_structure_static_blocks(
        objects.read(),
        0.0,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let center = sys.grid.world_to_grid(Vec3::new(80.0, 0.0, 80.0));
    assert!(sys.grid.is_static_blocked(center));
    let mut found_pinched = false;
    for dy in -4..=4 {
        for dx in -4..=4 {
            if dx == 0 && dy == 0 {
                continue;
            }
            let n = GridPos::new(center.x + dx, center.y + dy);
            if sys.grid.is_valid_pos(n)
                && sys.grid.cell_type(n) == PathfindCellType::Clear
                && sys.grid.is_pinched(n)
            {
                found_pinched = true;
            }
        }
    }
    assert!(
        found_pinched,
        "C++ MARK_BORDER_PINCHED must mark obstacle-adjacent Clear cells"
    );
}

/// hq-nkgtf: adjustDestination must not snap into a disconnected pocket.
#[test]
fn adjust_destination_rejects_disconnected_pocket() {
    let mut g = open_grid(16, 16);
    for y in 0..16 {
        g.set_cell_type(GridPos::new(8, y), PathfindCellType::Water);
    }
    g.rebuild_path_zones();
    let from = GridPos::new(2, 8);
    let dest = GridPos::new(12, 8);
    assert_ne!(g.path_zone(from), g.path_zone(dest));
    let from_world = g.grid_to_world(from, &PathfindingGround::Flat(0.0));
    g.query_from = Some(from_world);
    g.query_orig_dest = Some(from_world);
    let snapped = g.adjust_destination_ex(
        dest,
        DestinationRules {
            surfaces: SURFACE_GROUND,
            is_crusher: false,
            seeker_player: None,
            crusher_level: 0,
        },
        64,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    if let Some(cell) = snapped {
        assert_eq!(
            g.path_zone(cell),
            g.path_zone(from),
            "must not accept the far-bank pocket cell {cell:?}"
        );
    }
    assert_ne!(snapped, Some(dest), "disconnected dest must not be kept");
}
