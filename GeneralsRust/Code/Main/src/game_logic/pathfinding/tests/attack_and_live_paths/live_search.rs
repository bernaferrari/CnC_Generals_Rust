use super::*;
use crate::game_logic::pathfinding::{PathQuery, Traversal};

/// hq-hlj28: processPathfindQueue stops at PATHFIND_CELLS_PER_FRAME.
#[test]
fn process_pathfind_queue_stops_at_cell_budget() {
    let mut sys = PathfindingSystem::new(200.0, 200.0);
    sys.set_pathfind_cells_per_frame(1);
    let mk = |id: u32, z: f32| PendingHostPath {
        unit_id: ObjectId(id),
        start: Vec3::new(10.0, 0.0, z),
        destination: Vec3::new(80.0, 0.0, z),
        waypoints: Vec::new(),
        aircraft: false,
        surfaces: SURFACE_GROUND,
        is_crusher: false,
        ignore_obstacle: None,
        adjust_destinations: true,
        follow_path_appends: Vec::new(),
    };
    assert!(sys.queue_path(mk(1, 10.0)));
    assert!(sys.queue_path(mk(2, 30.0)));
    assert!(sys.queue_path(mk(3, 50.0)));
    assert_eq!(sys.pending_path_count(), 3);
    let mut objects = HostObjectStore::new();
    for id in 1..=3 {
        let mut template = crate::game_logic::ThingTemplate::new("QueuedRanger");
        template.add_kind_of(crate::game_logic::KindOf::Infantry);
        let mut actor = crate::game_logic::Object::new(template, ObjectId(id), crate::game_logic::Team::USA);
        actor.set_position(Vec3::new(10.0, 0.0, 10.0 + 20.0 * (id - 1) as f32));
        objects.admit(actor.id, actor);
    }
    sys.begin_pathfind_queue_frame();
    let mut processed = 0usize;
    while sys.pathfind_budget_remaining() {
        let Some(req) = sys.pop_pending_path() else {
            break;
        };
        let _ = sys.find_path_ex(
            Vec3::new(10.0, 0.0, 10.0 + 20.0 * (req.unit_id.0 - 1) as f32),
            Vec3::new(80.0, 0.0, 10.0 + 20.0 * (req.unit_id.0 - 1) as f32),
            objects.read(),
            false,
            Some(req.unit_id),
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
        );
        processed += 1;
        if processed > 8 {
            break;
        }
    }
    assert_eq!(
        processed, 1,
        "budget 1 cell must stop after the first search"
    );
    assert_eq!(
        sys.pending_path_count(),
        2,
        "later waiters stay queued for a later frame"
    );
}

/// hq-xa155: ignoreObstacle footprint cells reach crate A*.
#[test]
fn ignore_obstacle_walks_through_owned_footprint() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut sys = PathfindingSystem::new(120.0, 80.0);
    for y in 0..8 {
        sys.grid.set_cell_obstacle_owned(
            GridPos::new(5, y),
            false,
            false,
            9,
            Some(0),
            Some(Team::USA),
        );
    }
    let mut tmpl = ThingTemplate::new("Ranger");
    tmpl.add_kind_of(KindOf::Infantry);
    let mut unit = Object::new(tmpl, ObjectId(1), Team::USA);
    let start = Vec3::new(20.0, 0.0, 35.0);
    let goal = Vec3::new(90.0, 0.0, 35.0);
    unit.set_position(start);
    unit.owner_player_id = Some(0);
    let mut objects = HostObjectStore::new();
    objects.admit(unit.id, unit);

    let blocked = sys.find_path_ex_surfaces(
        start,
        goal,
        PathQuery::new(objects.read(), Some(ObjectId(1)), &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0)),
        false,
        Traversal::new(SURFACE_GROUND, false),
    );
    assert!(
        blocked.is_none()
            || blocked
                .as_ref()
                .is_some_and(|p| { !p.coords().iter().any(|wp| sys.grid.world_to_grid(*wp).x == 5) }),
        "without ignore, factory footprint stays a wall"
    );
    let crosses_owned_footprint = |grid: &PathfindingGrid, path: &[Vec3]| {
        path.windows(2).any(|segment| {
            let from = segment[0];
            let to = segment[1];
            let dx = to.x - from.x;
            let dz = to.z - from.z;
            let distance = (dx * dx + dz * dz).sqrt();
            let steps = (distance / 2.5).ceil().max(1.0) as i32;
            (0..=steps).any(|step| {
                let t = step as f32 / steps as f32;
                let cell = grid.world_to_grid(Vec3::new(from.x + dx * t, 0.0, from.z + dz * t));
                cell.x == 5 && (0..8).contains(&cell.y)
            })
        })
    };
    assert!(
        !blocked
            .as_ref()
            .is_some_and(|path| crosses_owned_footprint(&sys.grid, &path.coords())),
        "without ignore, no optimized segment may cut through the owned footprint: {blocked:?}"
    );

    sys.set_ignore_obstacle(Some(ObjectId(9)));
    let through = sys
        .find_path_ex_surfaces(
            start,
            goal,
            PathQuery::new(objects.read(), Some(ObjectId(1)), &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0)),
            false,
            Traversal::new(SURFACE_GROUND, false),
        )
        .expect("ignoreObstacle must walk the ignored footprint").coords();
    assert!(
        crosses_owned_footprint(&sys.grid, &through),
        "an optimized segment must cross the ignored CELL_OBSTACLE footprint, path={through:?}"
    );
    sys.set_ignore_obstacle(None);
}

/// C++ processPathfindQueue calls doPathfind, which reads getIgnoredObstacleID
/// live. An id written after queueForPath must win over the enqueue snapshot.
#[test]
fn queued_search_uses_ignore_written_after_enqueue() {
    use crate::game_logic::{GameLogic, KindOf, ObjectId, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut mover_t = ThingTemplate::new("LiveIgnoreRanger");
    mover_t.add_kind_of(KindOf::Infantry);
    logic.definitions.templates.insert("LiveIgnoreRanger".into(), mover_t);
    let mut wall_t = ThingTemplate::new("LiveIgnoreWall");
    wall_t.add_kind_of(KindOf::Structure);
    logic.definitions.templates.insert("LiveIgnoreWall".into(), wall_t);
    let from = Vec3::new(10.0, 0.0, 10.0);
    let goal = Vec3::new(160.0, 0.0, 10.0);
    let wall = logic
        .create_object("LiveIgnoreWall", Team::USA, goal)
        .expect("wall");
    let mover = logic
        .create_object("LiveIgnoreRanger", Team::USA, from)
        .expect("mover");
    if let Some(unit) = logic.host_object_mut(mover) {
        unit.movement.max_speed = 20.0;
    }
    let wall_x = {
        let grid = &logic.pathfinding_system.grid;
        let start_cell = grid.world_to_grid(from);
        let goal_cell = grid.world_to_grid(goal);
        (start_cell.x + goal_cell.x) / 2
    };
    let height = logic.pathfinding_system.grid.height();
    for y in 0..height {
        logic.pathfinding_system.grid.set_cell_obstacle_owned(
            GridPos::new(wall_x, y),
            false,
            false,
            wall.0,
            None,
            None,
        );
    }
    let decoy = ObjectId(wall.0.wrapping_add(1000));
    logic.force_map_loaded_for_path_test(true);
    assert!(logic.assign_unit_path_ignoring(mover, goal, &[], Some(decoy)));
    let queued: Vec<_> = logic
        .snapshot_pending_host_paths()
        .into_iter()
        .map(|req| req.ignore_obstacle)
        .collect();
    assert_eq!(
        queued,
        vec![Some(decoy)],
        "the queued view reflects the current actor"
    );
    if let Some(unit) = logic.host_object_mut(mover) {
        unit.motion.blocking.ignored_obstacle_id = Some(wall);
    }
    let _ = logic.process_pathfind_queue();
    let path = logic
        .host_object(mover)
        .expect("mover")
        .movement
        .path
        .clone();
    let xs: Vec<i32> = path
        .iter()
        .map(|wp| logic.pathfinding_system.grid.world_to_grid(*wp).x)
        .collect();
    let crosses = xs.windows(2).any(|w| {
        let lo = w[0].min(w[1]);
        let hi = w[0].max(w[1]);
        lo <= wall_x && wall_x <= hi
    });
    assert!(
        crosses,
        "search must use the ignore written after enqueue, xs={xs:?} wall={wall_x}"
    );
}

/// hq-gsdys: seeker flags come from the mover, not nearest living object.
#[test]
fn find_path_ex_surfaces_uses_mover_not_nearest() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut sys = PathfindingSystem::new(200.0, 200.0);
    let mut objects = HostObjectStore::new();
    let mut dozer_t = ThingTemplate::new("AmericaDozer");
    dozer_t.add_kind_of(KindOf::Dozer);
    dozer_t.add_kind_of(KindOf::Vehicle);
    let mut dozer = Object::new(dozer_t, ObjectId(1), Team::USA);
    dozer.set_position(Vec3::new(20.0, 0.0, 20.0));
    dozer.owner_player_id = Some(0);
    objects.admit(dozer.id, dozer);
    let mut inf_t = ThingTemplate::new("Ranger");
    inf_t.add_kind_of(KindOf::Infantry);
    let mut inf = Object::new(inf_t, ObjectId(2), Team::USA);
    inf.set_position(Vec3::new(80.0, 0.0, 20.0));
    inf.owner_player_id = Some(0);
    objects.admit(inf.id, inf);

    let hop = Vec3::new(90.0, 0.0, 20.0);
    let goal = Vec3::new(150.0, 0.0, 20.0);
    let _ = sys.find_path_ex_surfaces(
        hop,
        goal,
        PathQuery::new(objects.read(), Some(ObjectId(1)), &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0)),
        false,
        Traversal::new(SURFACE_GROUND, false),
    );
    assert_eq!(sys.seeker_id, Some(ObjectId(1)));
    assert!(sys.seeker_is_dozer, "mover dozer must keep dozerHack");
    assert!(
        !sys.seeker_is_infantry,
        "nearest infantry must not steal seeker"
    );

    let _ = sys.find_path_ex_surfaces(
        hop,
        goal,
        PathQuery::new(objects.read(), None, &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0)),
        false,
        Traversal::new(SURFACE_GROUND, false),
    );
    assert_eq!(sys.seeker_id, None, "no mover → no nearest-object steal");
    assert!(!sys.seeker_is_dozer);
    assert!(!sys.seeker_is_infantry);
}

/// hq-0h1vk / hq-hlj28: crate search accounts cells for the queue budget.
#[test]
fn find_path_via_crate_notes_cells_allocated() {
    let mut sys = PathfindingSystem::new(200.0, 200.0);
    let objects = HostObjectStore::new();
    let _ = sys.find_path_ex(
        Vec3::new(10.0, 0.0, 10.0),
        Vec3::new(80.0, 0.0, 10.0),
        objects.read(),
        false,
        None,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert!(
        sys.cumulative_cells_allocated() > 0,
        "crate A* must add m_cumulativeCellsAllocated"
    );
}

/// hq-xl5vj: BLAST_CRATER skips the airborne height gate and never unstamps.
#[test]
fn blast_crater_stamps_above_terrain_and_survives_remove() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut sys = PathfindingSystem::new(200.0, 200.0);
    let mut objects = HostObjectStore::new();
    let mut crater_t = ThingTemplate::new("ScriptedBlastCrater");
    crater_t.add_kind_of(KindOf::Structure);
    crater_t.add_kind_of(KindOf::BlastCrater);
    let mut crater = Object::new(crater_t, ObjectId(7), Team::Neutral);
    crater.set_position(Vec3::new(80.0, 50.0, 80.0));
    crater.display.selection_radius = 20.0;
    objects.admit(crater.id, crater);
    sys.apply_structure_static_blocks(
        objects.read(),
        0.0,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let cell = sys.grid.world_to_grid(Vec3::new(80.0, 50.0, 80.0));
    assert!(
        sys.grid.is_static_blocked(cell),
        "C++ height gate excepts KINDOF_BLAST_CRATER"
    );

    let mut floating_t = ThingTemplate::new("HoverPad");
    floating_t.add_kind_of(KindOf::Structure);
    let mut floating = Object::new(floating_t, ObjectId(8), Team::USA);
    floating.set_position(Vec3::new(40.0, 50.0, 40.0));
    floating.display.selection_radius = 20.0;
    objects.admit(floating.id, floating);
    sys.apply_structure_static_blocks(
        objects.read(),
        0.0,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let air_cell = sys.grid.world_to_grid(Vec3::new(40.0, 50.0, 40.0));
    assert!(
        !sys.grid.is_static_blocked(air_cell),
        "non-crater airborne structure still skips classify"
    );

    objects.clear();
    sys.grid.clear_static_blocks();
    sys.apply_structure_static_blocks(
        objects.read(),
        0.0,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert!(
        sys.grid.is_static_blocked(cell),
        "C++ never removes BLAST_CRATER footprints"
    );
}

/// hq-zqfpa: getAircraftPath first node is dest altitude; detours keep offset Y.
#[test]
fn aircraft_path_first_node_uses_dest_altitude() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut sys = PathfindingSystem::new(200.0, 200.0);
    let objects = HostObjectStore::new();
    let start = Vec3::new(10.0, 20.0, 10.0);
    let goal = Vec3::new(80.0, 50.0, 90.0);
    let path = sys
        .find_path_ex(
            start,
            goal,
            objects.read(),
            true,
            None,
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
        )
        .expect("aircraft two-node path").coords();
    assert_eq!(path.len(), 2);
    assert!(
        (path[0].x - start.x).abs() < 0.01 && (path[0].z - start.z).abs() < 0.01,
        "first node keeps unit XY"
    );
    assert!(
        (path[0].y - goal.y).abs() < 0.01,
        "C++ pos.z = to->z: first node is dest altitude, got {}",
        path[0].y
    );
    assert!((path[1].y - goal.y).abs() < 0.01);

    let mut objects = HostObjectStore::new();
    let mut jet_t = ThingTemplate::new("Raptor");
    jet_t.add_kind_of(KindOf::Aircraft);
    let mut jet = Object::new(jet_t, ObjectId(1), Team::USA);
    jet.set_position(start);
    jet.motion.locomotor.loco_appearance = LocomotorAppearance::Wings;
    objects.admit(jet.id, jet);
    let mut bldg_t = ThingTemplate::new("CommandCenter");
    bldg_t.add_kind_of(KindOf::Structure);
    bldg_t.add_kind_of(KindOf::AircraftPathAround);
    let mut bldg = Object::new(bldg_t, ObjectId(2), Team::USA);
    bldg.set_position(Vec3::new(45.0, 0.0, 50.0));
    bldg.display.selection_radius = 30.0;
    objects.admit(bldg.id, bldg);
    let detoured = sys
        .find_path_ex(
            start,
            goal,
            objects.read(),
            true,
            Some(ObjectId(1)),
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
        )
        .expect("wings path").coords();
    assert!(
        (detoured[0].y - goal.y).abs() < 0.01,
        "first node stays dest altitude after detour, got {}",
        detoured[0].y
    );
    if detoured.len() > 2 {
        let mid_ys: Vec<f32> = detoured[1..detoured.len() - 1]
            .iter()
            .map(|p| p.y)
            .collect();
        assert!(
            mid_ys.iter().any(|y| (*y - start.y).abs() > 0.01),
            "detour nodes must not be flattened to start Y, mids={mid_ys:?}"
        );
    }
}

/// hq-wuufk: C++ adjustCoordToCell — infantry cell center, vehicle +0.05 inset.
#[test]
fn adjust_coord_to_cell_centers_infantry_insets_vehicles() {
    let g = open_grid(16, 16);
    let cell = GridPos::new(3, 4);
    let origin = g.grid_to_world(
        cell,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let size = g.grid_size();
    let center = g.adjust_coord_to_cell(
        cell,
        true,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let inset = g.adjust_coord_to_cell(
        cell,
        false,
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    assert!(
        (center.x - (origin.x + size * 0.5)).abs() < 0.001
            && (center.z - (origin.z + size * 0.5)).abs() < 0.001,
        "infantry must plant on cell center, got {center:?} origin={origin:?}"
    );
    assert!(
        (inset.x - (origin.x + size * 0.05)).abs() < 0.001
            && (inset.z - (origin.z + size * 0.05)).abs() < 0.001,
        "vehicle must use C++ (cell+0.05)*size, got {inset:?} origin={origin:?}"
    );
    assert!(
        (inset.x - origin.x).abs() > 0.2,
        "vehicle inset must not be the cell-origin corner"
    );
}

/// hq-wuufk: even-diameter dest near a cell boundary seeds the next cell.
#[test]
fn vehicle_adjust_destination_seeds_half_cell() {
    let g = open_grid(20, 20);
    let (_, center) = PathfindingGrid::radius_and_center(8.0, 10.0);
    assert!(
        !center,
        "selection_radius 8 must be even-diameter / !center"
    );
    let dest = Vec3::new(19.9, 0.0, 5.0);
    assert_eq!(
        g.world_to_grid(dest),
        GridPos::new(1, 0),
        "truncate-toward-zero stays in cell 1"
    );
    // C++ updatePos/updateGoal !centerInCell applies
    // REAL_TO_INT_FLOOR(0.5 + coord/CELL) on BOTH axes (AIPathfind.cpp:9748-9753);
    // REAL_TO_INT_FLOOR is a true floor (Lib/BaseType.h:195-226). z=5.0 →
    // floor(0.5 + 0.5) = 1, so the seed advances on y as well as x.
    assert_eq!(
        g.cell_for_unit_position(dest, false),
        GridPos::new(2, 1),
        "C++ half-cell seed must advance past the far cell edge"
    );
    assert_eq!(
        g.cell_for_unit_position(dest, true),
        GridPos::new(1, 0),
        "infantry / centerInCell still truncates"
    );
}

/// hq-wuufk: live crate path emits adjustCoordToCell, not cell origins.
#[test]
fn crate_path_uses_adjust_coord_to_cell_not_corners() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut sys = PathfindingSystem::new(200.0, 200.0);
    let size = sys.grid.grid_size();
    let start = Vec3::new(20.0, 0.0, 20.0);
    let goal = Vec3::new(80.0, 0.0, 20.0);

    let mut inf_objects = HostObjectStore::new();
    let mut inf_t = ThingTemplate::new("Ranger");
    inf_t.add_kind_of(KindOf::Infantry);
    let mut inf = Object::new(inf_t, ObjectId(1), Team::USA);
    inf.set_position(start);
    inf.display.selection_radius = 1.0;
    inf_objects.admit(inf.id, inf);
    let inf_path = sys
        .find_path_ex(
            start,
            goal,
            inf_objects.read(),
            false,
            Some(ObjectId(1)),
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
        )
        .expect("infantry path").coords();
    assert!(inf_path.len() >= 2);
    assert!(
        (inf_path[0].x - start.x).abs() < 0.01 && (inf_path[0].z - start.z).abs() < 0.01,
        "first node stays unit feet"
    );
    for p in &inf_path[1..] {
        let cell = sys.grid.world_to_grid(*p);
        let origin = sys.grid.grid_to_world(
            cell,
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
        );
        assert!(
            (p.x - origin.x - size * 0.5).abs() < 0.25
                && (p.z - origin.z - size * 0.5).abs() < 0.25,
            "infantry waypoint {p:?} must be cell center, origin={origin:?}"
        );
    }

    let mut veh_objects = HostObjectStore::new();
    let mut veh_t = ThingTemplate::new("CrusaderTank");
    veh_t.add_kind_of(KindOf::Vehicle);
    veh_t.geometry.geometry_info.geom_type = crate::game_logic::HostGeometryType::Sphere;
    veh_t.geometry.geometry_info.major_radius = 8.0;
    veh_t.geometry.geometry_info.authored = true;
    let mut veh = Object::new(veh_t, ObjectId(2), Team::USA);
    veh.set_position(start);
    veh.display.selection_radius = 8.0;
    veh_objects.admit(veh.id, veh);
    let veh_path = sys
        .find_path_ex(
            start,
            goal,
            veh_objects.read(),
            false,
            Some(ObjectId(2)),
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
        )
        .expect("vehicle path").coords();
    assert!(veh_path.len() >= 2);
    for p in &veh_path[1..] {
        let cell = sys.grid.world_to_grid(*p);
        let origin = sys.grid.grid_to_world(
            cell,
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
        );
        assert!(
            (p.x - origin.x - size * 0.05).abs() < 0.25
                && (p.z - origin.z - size * 0.05).abs() < 0.25,
            "vehicle waypoint {p:?} must be C++ +0.05 inset, origin={origin:?}"
        );
        assert!(
            (p.x - origin.x).abs() > 0.2 || (p.z - origin.z).abs() > 0.2,
            "vehicle must not walk the cell-origin corner, p={p:?} origin={origin:?}"
        );
    }
}

/// hq-9hwau: patchPath skips occupied suffix nodes (parked allies).
#[test]
fn patch_path_skips_occupied_ally_waypoints() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut sys = PathfindingSystem::new(200.0, 200.0);
    let from = sys.grid.grid_to_world(
        GridPos::new(1, 4),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let mid = sys.grid.grid_to_world(
        GridPos::new(8, 4),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let dest = sys.grid.grid_to_world(
        GridPos::new(16, 4),
        &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
    );
    let mut objects = HostObjectStore::new();
    let mut seeker_t = ThingTemplate::new("Ranger");
    seeker_t.add_kind_of(KindOf::Infantry);
    let mut seeker = Object::new(seeker_t, ObjectId(1), Team::USA);
    seeker.set_position(from);
    seeker.owner_player_id = Some(0);
    objects.admit(seeker.id, seeker);
    let mut parked_t = ThingTemplate::new("Humvee");
    parked_t.add_kind_of(KindOf::Vehicle);
    sphere(&mut parked_t, 4.0);
    let mut parked = Object::new(parked_t, ObjectId(9), Team::USA);
    parked.set_position(dest);
    parked.owner_player_id = Some(0);
    parked.motion.collision.crushable_level = 1;
    parked.display.selection_radius = 4.0;
    let parked_cell = stamp_fixed(&mut sys.grid, &parked, (-1, -1));
    objects.admit(parked.id, parked);
    assert!(
        sys.patch_path(
            from,
            &PathRoute::from_layered(vec![from, mid, dest], vec![PathfindLayerEnum::Ground as u8; 3]),
            Traversal::new(SURFACE_GROUND, false),
            PathQuery::new(objects.read(), Some(ObjectId(1)), &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0)),
        )
        .is_none(),
        "C++ returns null when the last node itself is occupied"
    );

    objects.get_mut(&ObjectId(9)).unwrap().set_position(mid);
    stamp_fixed(&mut sys.grid, objects.get(&ObjectId(9)).unwrap(), parked_cell);
    let patched = sys
        .patch_path(
            from,
            &PathRoute::from_layered(vec![from, mid, dest], vec![PathfindLayerEnum::Ground as u8; 3]),
            Traversal::new(SURFACE_GROUND, false),
            PathQuery::new(objects.read(), Some(ObjectId(1)), &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0)),
        )
        .expect("must splice onto a still-clear dest suffix").coords();
    let last_cell = sys.grid.world_to_grid(*patched.last().unwrap());
    let dest_cell = sys.grid.world_to_grid(dest);
    assert_eq!(last_cell, dest_cell, "suffix must still reach dest");
}

#[test]
fn assign_unit_path_non_final_line_passable_is_two_node() {
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut tmpl = ThingTemplate::new("Ranger");
    tmpl.add_kind_of(KindOf::Infantry);
    logic.definitions.templates.insert("Ranger".into(), tmpl);
    let start = Vec3::new(10.0, 0.0, 10.0);
    let dest = Vec3::new(80.0, 0.0, 10.0);
    let id = logic
        .create_object("Ranger", Team::USA, start)
        .expect("ranger");
    if let Some(u) = logic.host_object_mut(id) {
        u.movement.max_speed = 20.0;
        u.motion.navigation.is_safe_path = true;
        u.motion.locomotor.locomotor_surfaces = SURFACE_GROUND;
    }
    logic.force_map_loaded_for_path_test(true);
    assert!(logic.assign_unit_path_for_test(id, dest, &[]));
    let unit = logic.host_object(id).expect("unit");
    assert_eq!(
        unit.movement.path.len(),
        2,
        "leftover computeQuickPath is two-node start+dest"
    );
    assert!((unit.movement.path[0].x - start.x).abs() < 0.01);
    assert!((unit.movement.path[1].x - dest.x).abs() < 0.01);
}

#[test]
fn assign_unit_path_off_map_start_is_two_node() {
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    if let Ok(mut terrain) = gamelogic::system::engine_stores::active_services().terrain().clone().write() {
        terrain.map_state_mut().reset();
    }
    let mut logic = GameLogic::new();
    let mut tmpl = ThingTemplate::new("Ranger");
    tmpl.add_kind_of(KindOf::Infantry);
    logic.definitions.templates.insert("Ranger".into(), tmpl);
    // GameLogic::new world is -256..256. Start and dest are off that region.
    let start = Vec3::new(-300.0, 0.0, -300.0);
    let dest = Vec3::new(-280.0, 0.0, -280.0);
    let id = logic
        .create_object("Ranger", Team::USA, start)
        .expect("ranger");
    if let Some(u) = logic.host_object_mut(id) {
        u.movement.max_speed = 20.0;
        u.motion.locomotor.locomotor_surfaces = SURFACE_GROUND;
    }
    logic.force_map_loaded_for_path_test(true);
    assert!(
        logic.assign_unit_path_for_test(id, dest, &[]),
        "off-map start+dest must leftover-install computeQuickPath, not fail A*"
    );
    let unit = logic.host_object(id).expect("unit");
    assert_eq!(
        unit.movement.path.len(),
        2,
        "off-map computeQuickPath is two-node start+dest"
    );
    assert!((unit.movement.path[0].x - start.x).abs() < 0.01);
    assert!((unit.movement.path[1].x - dest.x).abs() < 0.01);
}

/// C++ `Object::getRelationship` -> `Team::getRelationship` consults the
/// player's per-team override before the player relation (Player.cpp
/// getRelationship(const Team*)), and checkForMovement asks it for every
/// occupant (AIPathfind.cpp:5037). A script team override reaches the very
/// next occupancy check in the overriding world only.
#[test]
fn team_relationship_override_reaches_occupancy_checks_per_world() {
    use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate};
    let build = || {
        let mut world = GameLogic::new();
        world.add_player(Player::new(0, Team::USA, "Seeker", true));
        world.add_player(Player::new(1, Team::GLA, "Occupant", false));
        let mut template = ThingTemplate::new("OverrideActor");
        template.add_kind_of(KindOf::Vehicle).set_health(100.0);
        world.definitions.templates.insert("OverrideActor".into(), template);
        let seeker = world
            .create_object_for_player("OverrideActor", 0, Vec3::new(95.0, 0.0, 95.0))
            .unwrap();
        let occupant = world
            .create_object_for_player("OverrideActor", 1, Vec3::new(55.0, 0.0, 55.0))
            .unwrap();
        for id in [seeker, occupant] {
            let actor = world.host_object_mut(id).unwrap();
            actor.motion.collision.crushable_level = 255;
            actor.motion.collision.crusher_level = 0;
        }
        world.host_object_mut(seeker).unwrap().identity.team_instance_id = None;
        world.host_object_mut(occupant).unwrap().identity.team_instance_id = Some(77);
        let mut grid = PathfindingGrid::new(100.0, 100.0, 10.0);
        let position = Vec3::new(55.0, 0.0, 55.0);
        grid.update_ground_goal_cell(occupant.0, 1.0, false, (-1, -1), position);
        let footprint = grid.path_position_footprint(world.host_object(occupant).unwrap());
        grid.update_path_position_cell(&footprint, (-1, -1), position);
        (world, grid, seeker)
    };
    let (mut overriding, mut overriding_grid, seeker) = build();
    let (peer, mut peer_grid, peer_seeker) = build();
    let cell = GridPos::new(5, 5);
    let cost = |grid: &mut PathfindingGrid, world: &GameLogic, seeker| {
        grid.bind_query_occupants(world.host_objects(), Some(seeker));
        grid.occupancy_extra_cost(cell, false)
    };
    assert_eq!(cost(&mut overriding_grid, &overriding, seeker), u32::MAX / 8);
    overriding
        .get_player_mut(0)
        .unwrap()
        .set_team_relationship_override(77, game_engine::common::game_common::Relationship::Allies);
    assert_eq!(
        cost(&mut overriding_grid, &overriding, seeker),
        3 * 14,
        "the overridden team is an allied fixed occupant"
    );
    assert_eq!(
        cost(&mut peer_grid, &peer, peer_seeker),
        u32::MAX / 8,
        "the same-ID peer world keeps its relationship"
    );
}
