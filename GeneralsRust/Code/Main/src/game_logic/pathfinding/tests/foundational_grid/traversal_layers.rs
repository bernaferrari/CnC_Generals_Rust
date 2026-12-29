use super::*;
use crate::game_logic::pathfinding::DestinationRules;

#[test]
fn cliff_pinch_converts_clear_neighbors() {
    let mut g = open_grid(8, 8);
    g.set_cell_type(GridPos::new(4, 4), PathfindCellType::Cliff);
    g.pinch_tighten_cliffs();
    assert_eq!(g.cell_type(GridPos::new(4, 5)), PathfindCellType::Cliff);
    assert!(
        g.is_pinched(GridPos::new(4, 6))
            || g.cell_type(GridPos::new(4, 5)) == PathfindCellType::Cliff
    );
}

#[test]
fn terrain_zones_split_on_water() {
    let mut g = open_grid(8, 8);
    for y in 0..8 {
        g.set_cell_type(GridPos::new(4, y), PathfindCellType::Water);
    }
    g.rebuild_path_zones();
    let a = g.terrain_zone(GridPos::new(1, 4));
    let b = g.terrain_zone(GridPos::new(6, 4));
    assert_ne!(a, 0);
    assert_ne!(b, 0);
    assert_ne!(a, b, "water must split terrain zones");
    let from = g.grid_to_world(
        GridPos::new(1, 4),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let to = g.grid_to_world(
        GridPos::new(6, 4),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert!(!g.quick_path_exists_for_ui(from, to, SURFACE_GROUND));
}

#[test]
fn ui_reachability_distinguishes_uninitialized_zones_from_restricted_terrain() {
    let mut grid = open_grid(5, 1);
    let start = Vec3::new(5., 0., 5.);
    let middle = Vec3::new(25., 0., 5.);
    let goal = Vec3::new(45., 0., 5.);
    assert!(grid.quick_path_exists_for_ui(start, goal, SURFACE_GROUND), "uninitialized");
    for (kind, surface) in [
        (PathfindCellType::Water, SURFACE_WATER),
        (PathfindCellType::Rubble, SURFACE_RUBBLE),
        (PathfindCellType::Cliff, SURFACE_CLIFF),
    ] {
        grid.set_cell_type(GridPos::new(2, 0), kind);
        grid.rebuild_path_zones();
        assert!(!grid.quick_path_exists_for_ui(start, middle, SURFACE_GROUND), "{kind:?}");
        assert!(!grid.quick_path_exists_for_ui(start, goal, SURFACE_GROUND), "{kind:?}");
        let mask = SURFACE_GROUND | surface;
        assert!(grid.quick_path_exists_for_ui(start, goal, mask));
        assert_eq!(
            grid.quick_path_exists_for_ui(start, middle, mask),
            kind != PathfindCellType::Cliff,
            "C++ rejects cliff goals even for cliff-capable locomotors"
        );
    }
    grid.set_cell_type(GridPos::new(2, 0), PathfindCellType::Impassable);
    grid.rebuild_path_zones();
    assert!(!grid.quick_path_exists_for_ui(start, middle, SURFACE_GROUND));
}

#[test]
fn ui_reachability_folds_structures_on_both_sides_of_a_surface_transition() {
    let mut grid = open_grid(5, 1);
    let start = Vec3::new(5., 0., 5.);
    let goal = Vec3::new(45., 0., 5.);
    // With the obstacle first, the water group's lowest ID is the middle
    // ground cell. With it last, the goal must resolve to that cell first.
    for (obstacle, water) in [(1, 3), (3, 1)] {
        grid.set_cell_type(GridPos::new(obstacle, 0), PathfindCellType::Obstacle);
        grid.set_cell_type(GridPos::new(water, 0), PathfindCellType::Water);
        grid.rebuild_path_zones();
        let mask = SURFACE_GROUND | SURFACE_WATER;
        assert!(!grid.quick_path_exists_for_ui(start, goal, SURFACE_GROUND));
        assert!(grid.quick_path_exists_for_ui(start, goal, mask));
        assert!(!grid.quick_path_exists_for(start, goal, mask));
    }
}

#[test]
fn terrain_zones_ignore_structure_obstacles() {
    let mut g = open_grid(8, 8);
    for y in 0..8 {
        g.set_cell_type(GridPos::new(4, y), PathfindCellType::Obstacle);
    }
    g.rebuild_path_zones();
    let from = g.grid_to_world(
        GridPos::new(1, 4),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let to = g.grid_to_world(
        GridPos::new(6, 4),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert!(g.quick_path_exists_for_ui(from, to, SURFACE_GROUND));
}

#[test]
fn bridge_deck_classifies_layer_not_flatten() {
    // C++ PathfindLayer: deck CLEAR on its layer, river under stays Water,
    // sides BRIDGE_IMPASSABLE, destroy closes the layer only.
    let mut g = open_grid(12, 12);
    for y in 4..=6 {
        for x in 3..8 {
            g.set_cell_type(GridPos::new(x, y), PathfindCellType::Water);
        }
    }
    let from_l = Vec3::new(20.0, 20.0, 40.0);
    let from_r = Vec3::new(20.0, 20.0, 60.0);
    let to_l = Vec3::new(90.0, 20.0, 40.0);
    let to_r = Vec3::new(90.0, 20.0, 60.0);
    g.stamp_bridge_deck(
        from_l,
        from_r,
        to_l,
        to_r,
        false,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let layer = g.first_bridge_layer_id().expect("bridge layer");
    let deck = GridPos::new(5, 5);
    assert_eq!(
        g.cell_type(deck),
        PathfindCellType::Water,
        "must not flatten deck onto ground"
    );
    assert_eq!(
        g.layer_cell_type(layer, deck),
        Some(PathfindCellType::Clear)
    );
    let side = GridPos::new(5, 3);
    assert_eq!(
        g.layer_cell_type(layer, side),
        Some(PathfindCellType::BridgeImpassable)
    );
    g.stamp_bridge_deck(
        from_l,
        from_r,
        to_l,
        to_r,
        true,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert_eq!(
        g.cell_type(deck),
        PathfindCellType::Water,
        "destroyed deck must not slab the river"
    );
    assert_eq!(
        g.layer_cell_type(layer, deck),
        Some(PathfindCellType::BridgeImpassable)
    );
    assert_eq!(g.ground_connect_layer(deck), 0);
}

#[test]
fn low_overpass_stamps_ground_bridge_impassable() {
    let mut g = open_grid(12, 12);
    g.stamp_bridge_deck(
        Vec3::new(20.0, 0.0, 40.0),
        Vec3::new(20.0, 0.0, 60.0),
        Vec3::new(90.0, 0.0, 40.0),
        Vec3::new(90.0, 0.0, 60.0),
        false,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert_eq!(
        g.cell_type(GridPos::new(5, 5)),
        PathfindCellType::BridgeImpassable
    );
    assert!(g.is_static_blocked(GridPos::new(5, 5)));
}

#[test]
fn long_chassis_reaches_a_low_bridge_from_either_bank_without_clipping_its_rails() {
    use crate::game_logic::{HostGeometryType, KindOf, LocomotorAppearance, Object, ObjectId, Team, ThingTemplate};
    use generals_sim::world_rules::MotionRules;
    let mut grid = open_grid(30, 20);
    let stamp = |grid: &mut PathfindingGrid, height, destroyed| {
        grid.stamp_bridge_deck(
            Vec3::new(100., height, 60.), Vec3::new(100., height, 140.),
            Vec3::new(200., height, 60.), Vec3::new(200., height, 140.),
            destroyed, &PathfindingGround::Flat(0.),
        );
    };
    stamp(&mut grid, 3., false);
    let layer = grid.first_bridge_layer_id().unwrap();
    let ground = PathfindLayerEnum::Ground as u8;
    let mut template = ThingTemplate::new("BridgeDozer");
    template.add_kind_of(KindOf::Vehicle).set_health(100.);
    template.geometry.geometry_info.authored = true;
    template.geometry.geometry_info.geom_type = HostGeometryType::Box;
    template.geometry.geometry_info.major_radius = 17.;
    template.geometry.geometry_info.minor_radius = 10.;
    let mut mover = Object::new(template, ObjectId(85), Team::USA);
    mover.motion.locomotor.loco_appearance = LocomotorAppearance::Treads;
    mover.motion.pathfind_layer = ground;
    let march = |grid: &PathfindingGrid, mover: &Object, a, b| {
        grid.march_contact(mover, a, b, MotionRules::Enhanced)
    };
    for (bank, sign) in [(100_f32, 1_f32), (200., -1.)] {
        let at = |distance: f32| Vec3::new(bank + sign * distance, 0., 100.);
        let nose = grid.world_to_grid(at(5.));
        assert_eq!(grid.cell_type(nose), PathfindCellType::BridgeImpassable);
        assert_eq!(grid.layer_cell_type(layer, nose), Some(PathfindCellType::Clear));
        assert_eq!(grid.ground_connect_layer(grid.world_to_grid(at(-5.))), layer);
        mover.set_position(at(-18.));
        mover.set_orientation(if sign > 0. { 0. } else { std::f32::consts::PI });
        mover.movement.path = PathRoute::from_layered(
            vec![at(-45.), at(-5.), at(25.).with_y(3.)], vec![ground, ground, layer],
        );
        mover.movement.path_cursor = mover.movement.path.cursor_at_ordinal(1);
        // The nose crosses the stamp two units before center admission.
        assert!(!grid.object_interacts_with_bridge_layer(at(-18.), 10., ground, layer));
        assert!(march(&grid, &mover, at(-18.), at(-16.)).is_none());
        assert!(march(&grid, &mover, at(-16.), at(-14.)).is_none());
        assert!(grid.object_interacts_with_bridge_layer(at(-14.), 10., ground, layer));
        mover.movement.path_cursor.advance(&mover.movement.path);
        assert!(march(&grid, &mover, at(-18.), at(-16.)).is_none());

        let mut broken = grid.clone();
        stamp(&mut broken, 3., true);
        assert!(march(&broken, &mover, at(-18.), at(-16.)).is_some());
        let mut blocked = grid.clone();
        blocked.set_cell_type(nose, PathfindCellType::Obstacle);
        assert!(march(&blocked, &mover, at(-18.), at(-16.)).is_some());
        mover.movement.clear_path();
        assert!(march(&grid, &mover, at(-18.), at(-16.)).is_some());
    }

    // A route naming a bridge never grants access through its side wall.
    let from = Vec3::new(150., 0., 32.);
    let to = from + Vec3::Z * 2.;
    mover.set_position(from);
    mover.set_orientation(-std::f32::consts::FRAC_PI_2);
    mover.movement.path = PathRoute::from_layered(
        vec![from, Vec3::new(150., 3., 100.)], vec![ground, layer],
    );
    mover.movement.path_cursor = mover.movement.path.cursor_at_ordinal(1);
    assert!(march(&grid, &mover, from, to).is_some());
    let mut high = open_grid(30, 20);
    stamp(&mut high, 30., false);
    mover.movement.clear_path();
    assert!(march(&high, &mover, from, from + Vec3::Z * 130.).is_none());
}

#[test]
fn classified_bridge_layer_hops_across_river() {
    let mut sys = PathfindingSystem::new(120.0, 120.0);
    for y in 0..12 {
        for x in 3..8 {
            sys.grid
                .set_cell_type(GridPos::new(x, y), PathfindCellType::Water);
        }
    }
    sys.grid.stamp_bridge_deck(
        Vec3::new(20.0, 20.0, 40.0),
        Vec3::new(20.0, 20.0, 60.0),
        Vec3::new(90.0, 20.0, 40.0),
        Vec3::new(90.0, 20.0, 60.0),
        false,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let objects = HostObjectStore::new();
    let from = sys.grid.grid_to_world(
        GridPos::new(1, 5),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let to = sys.grid.grid_to_world(
        GridPos::new(10, 5),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let path = sys.find_path(
        from,
        to,
        objects.read(),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert!(
        path.as_ref().map(|p| p.coords().len() >= 2).unwrap_or(false),
        "crate A* must hop the classified deck across water"
    );
}

#[test]
fn path_zone_spans_keep_row_major_ids_across_split_runs() {
    let mut grid = open_grid(5, 3);
    for (x, y) in [(2, 0), (0, 1), (2, 1), (3, 1), (3, 2)] {
        grid.set_cell_type(GridPos::new(x, y), PathfindCellType::Water);
    }
    grid.rebuild_path_zones();
    assert_eq!(grid.path_zones, [1, 1, 2, 3, 3, 4, 1, 2, 2, 3, 1, 1, 1, 2, 3]);
}

/// hq-z66hi: rally/dozer zone gate must honor bridge connectLayer.
#[test]
fn connect_layer_merges_zones_across_river() {
    let mut g = open_grid(12, 12);
    for y in 0..12 {
        for x in 3..8 {
            g.set_cell_type(GridPos::new(x, y), PathfindCellType::Water);
        }
    }
    g.stamp_bridge_deck(
        Vec3::new(20.0, 20.0, 40.0),
        Vec3::new(20.0, 20.0, 60.0),
        Vec3::new(90.0, 20.0, 40.0),
        Vec3::new(90.0, 20.0, 60.0),
        false,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    g.rebuild_path_zones();
    let from = g.grid_to_world(
        GridPos::new(1, 5),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let to = g.grid_to_world(
        GridPos::new(10, 5),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert!(
        g.quick_path_exists(from, to),
        "clientSafeQuickDoesPathExist must join banks via connectLayer"
    );
    assert!(
        g.quick_path_exists_for_ui(from, to, SURFACE_GROUND),
        "ForUI effectiveTerrainZone still applies hierarchical bridge merge"
    );
    g.stamp_bridge_deck(
        Vec3::new(20.0, 20.0, 40.0),
        Vec3::new(20.0, 20.0, 60.0),
        Vec3::new(90.0, 20.0, 40.0),
        Vec3::new(90.0, 20.0, 60.0),
        true,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    g.rebuild_path_zones();
    assert!(
        !g.quick_path_exists(from, to),
        "destroyed deck must drop ground connect and split banks"
    );
}

/// hq-nya50: findBrokenBridge returns the destroyed span that joins the banks.
#[test]
fn find_broken_bridge_returns_destroyed_connecting_span() {
    let mut g = open_grid(12, 12);
    for y in 0..12 {
        for x in 3..8 {
            g.set_cell_type(GridPos::new(x, y), PathfindCellType::Water);
        }
    }
    let from_l = Vec3::new(20.0, 20.0, 40.0);
    let from_r = Vec3::new(20.0, 20.0, 60.0);
    let to_l = Vec3::new(90.0, 20.0, 40.0);
    let to_r = Vec3::new(90.0, 20.0, 60.0);
    g.stamp_bridge_deck(
        from_l,
        from_r,
        to_l,
        to_r,
        false,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    g.bind_bridge_layer_object_id(from_l, from_r, to_l, to_r, 42);
    g.rebuild_path_zones();
    let from = g.grid_to_world(
        GridPos::new(1, 5),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let to = g.grid_to_world(
        GridPos::new(10, 5),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert!(g.find_broken_bridge(from, to).is_none());

    g.stamp_bridge_deck(
        from_l,
        from_r,
        to_l,
        to_r,
        true,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    g.bind_bridge_layer_object_id(from_l, from_r, to_l, to_r, 42);
    g.rebuild_path_zones();
    assert_eq!(
        g.find_broken_bridge(from, to),
        Some(ObjectId(42)),
        "destroyed layer that connects the two banks must return the span id"
    );
    assert!(
        g.find_broken_bridge(from, from).is_none(),
        "same-zone hop must not pick a bridge"
    );
}

/// hq-54w0z: dest on a deck stays on the deck (not snapped to the riverbank).
#[test]
fn adjust_destination_keeps_bridge_deck() {
    let mut g = open_grid(12, 12);
    for y in 4..=6 {
        for x in 3..8 {
            g.set_cell_type(GridPos::new(x, y), PathfindCellType::Water);
        }
    }
    g.stamp_bridge_deck(
        Vec3::new(20.0, 20.0, 40.0),
        Vec3::new(20.0, 20.0, 60.0),
        Vec3::new(90.0, 20.0, 40.0),
        Vec3::new(90.0, 20.0, 60.0),
        false,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let dest = GridPos::new(5, 5);
    let world = g.grid_to_world(
        dest,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let on_deck = Vec3::new(world.x, 20.0, world.z);
    let layer = g.layer_for_destination(
        on_deck,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert_ne!(
        layer,
        PathfindLayerEnum::Ground,
        "deck click must pick the span"
    );
    let snapped = g
        .adjust_destination_on_layer(
            dest,
            DestinationRules { surfaces: SURFACE_GROUND, is_crusher: false, seeker_player: None, crusher_level: 0 },
            400,
            layer,
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
        )
        .expect("deck dest");
    assert_eq!(snapped, dest, "must not spiral off the Clear deck cell");
    let bank = g.adjust_destination_ex(
        dest,
        DestinationRules {
            surfaces: SURFACE_GROUND,
            is_crusher: false,
            seeker_player: None,
            crusher_level: 0,
        },
        400,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert_ne!(
        bank,
        Some(dest),
        "ground-only adjust still refuses Water under the span"
    );
}

/// hq-tg3cs: deck traffic must not stamp the roadbed under the span.
#[test]
fn deck_occupancy_does_not_block_roadbed() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut g = open_grid(12, 12);
    g.stamp_bridge_deck(
        Vec3::new(20.0, 20.0, 40.0),
        Vec3::new(20.0, 20.0, 60.0),
        Vec3::new(90.0, 20.0, 40.0),
        Vec3::new(90.0, 20.0, 60.0),
        false,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let deck = GridPos::new(5, 5);
    let world = g.grid_to_world(
        deck,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let layer = g.layer_for_destination(
        Vec3::new(world.x, 20.0, world.z),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert_ne!(layer, PathfindLayerEnum::Ground);

    let mut objects = HostObjectStore::new();
    let mut deck_t = ThingTemplate::new("Humvee");
    deck_t.add_kind_of(KindOf::Vehicle);
    let mut on_deck = Object::new(deck_t, ObjectId(10), Team::USA);
    on_deck.set_position(Vec3::new(world.x, 20.0, world.z));
    // C++ Object::setLayer places the deck unit on the bridge layer.
    on_deck.motion.pathfind_layer = layer as u8;
    on_deck.display.selection_radius = 1.0;
    on_deck.owner_player_id = Some(1);
    objects.admit(on_deck.id, on_deck);
    g.update_dynamic_obstacles_after_creation_events(
        objects.read(),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );

    assert!(
        !g.is_blocked(deck),
        "mid-span deck unit must not set ground dynamic_bits"
    );
    // A player-0 searcher in the far corner observes the enemy occupants.
    let mut seeker = Object::new(ThingTemplate::new("Searcher"), ObjectId(50), Team::USA);
    seeker.owner_player_id = Some(0);
    seeker.set_position(Vec3::new(115.0, 0.0, 115.0));
    objects.admit(seeker.id, seeker);
    g.bind_query_occupants(objects.read(), Some(ObjectId(50)));
    g.query_layer = PathfindLayerEnum::Ground as u8;
    assert_eq!(
        g.occupancy_extra_cost(deck, false),
        0,
        "roadbed under the span must ignore deck occupancy"
    );
    g.query_layer = layer as u8;
    assert_eq!(
        g.occupancy_extra_cost(deck, false),
        u32::MAX / 8,
        "same XZ on the deck still occupies the layer"
    );

    let mut ground_t = ThingTemplate::new("Battlemaster");
    ground_t.add_kind_of(KindOf::Vehicle);
    let mut on_ground = Object::new(ground_t, ObjectId(11), Team::China);
    on_ground.set_position(Vec3::new(world.x, 0.0, world.z));
    on_ground.display.selection_radius = 1.0;
    on_ground.owner_player_id = Some(2);
    objects.admit(on_ground.id, on_ground);
    g.update_dynamic_obstacles_after_creation_events(
        objects.read(),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );

    g.bind_query_occupants(objects.read(), Some(ObjectId(50)));
    g.query_layer = PathfindLayerEnum::Ground as u8;
    assert_eq!(
        g.occupancy_extra_cost(deck, false),
        u32::MAX / 8,
        "ground unit still occupies the roadbed"
    );
    g.query_layer = layer as u8;
    assert_eq!(
        g.occupancy_extra_cost(deck, false),
        u32::MAX / 8,
        "deck unit still occupies the layer after ground stamp"
    );
}
