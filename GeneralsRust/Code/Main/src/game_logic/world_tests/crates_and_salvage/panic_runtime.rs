//! Authored TEAM_PANIC state, collision, and save continuation gates.
use super::*;
use crate::game_logic::{AIState, KindOf, Object, ObjectId, Team, ThingTemplate};
use glam::IVec2 as ICoord2D;
use game_engine::map_data::{MapData, MapWaypoint};
use glam::Vec3;

#[path = "panic_instance_tests.rs"]
mod instance_tests;

const PANIC_UNIT: ObjectId = ObjectId(48_101);
const BLOCKER: ObjectId = ObjectId(48_102);
const WAYPOINT_START: u32 = 48_111;
const WAYPOINT_NEXT: u32 = 48_112;
const WAYPOINT_BRANCH: u32 = 48_113;

struct RestoreLogicRng([u32; 6]);

impl Drop for RestoreLogicRng {
    fn drop(&mut self) {
        game_engine::common::random_value::set_game_logic_random_seed_state(self.0);
    }
}

fn panic_map_data() -> MapData {
    // C++ Region3D excludes the exact boundary; ordinary goals are interior.
    let mut data = MapData::new();
    data.width = 128;
    data.height = 128;
    data.heightmap = vec![0; 128 * 128];
    data.boundaries.push(ICoord2D::new(128, 128));
    data
}

fn install_panic_waypoint_path(logic: &GameLogic) {
    install_panic_waypoint_path_with_terminal_x(logic, 200.0)
}

fn install_panic_waypoint_path_with_terminal_x(logic: &GameLogic, terminal_x: f32) {
    let mut data = panic_map_data();
    data.waypoints.push(MapWaypoint {
        id: WAYPOINT_START,
        name: "PanicStart".into(),
        location: glam::Vec3::new(50.0, 100.0, 0.0),
        path_label1: "PanicPath".into(),
        path_label2: String::new(),
        path_label3: String::new(),
        bi_directional: false,
    });
    data.waypoints.push(MapWaypoint {
        id: WAYPOINT_NEXT,
        name: "PanicNext".into(),
        location: glam::Vec3::new(terminal_x, 100.0, 0.0),
        path_label1: "PanicTerminal".into(),
        path_label2: String::new(),
        path_label3: String::new(),
        bi_directional: false,
    });
    data.waypoint_links.push((WAYPOINT_START, WAYPOINT_NEXT));
    let terrain_owner_handle = logic.services.world_services.terrain();
    let mut terrain = terrain_owner_handle.write().expect("owned terrain");
    terrain.map_state_mut().reset();
    terrain.map_state_mut().admit_geometry(data).unwrap();
    drop(terrain);
}

fn install_panic_fork_path(logic: &GameLogic) {
    let mut data = panic_map_data();
    for (id, name, x, label) in [
        (WAYPOINT_START, "PanicStart", 50.0, "PanicPath"),
        (WAYPOINT_NEXT, "PanicBranchA", 200.0, "PanicTerminal"),
        (WAYPOINT_BRANCH, "PanicBranchB", 200.0, "PanicTerminal"),
    ] {
        data.waypoints.push(MapWaypoint {
            id,
            name: name.into(),
            location: glam::Vec3::new(x, 100.0, 0.0),
            path_label1: label.into(),
            path_label2: String::new(),
            path_label3: String::new(),
            bi_directional: false,
        });
    }
    data.waypoint_links.extend([
        (WAYPOINT_START, WAYPOINT_NEXT),
        (WAYPOINT_START, WAYPOINT_BRANCH),
    ]);
    let terrain_owner_handle = logic.services.world_services.terrain();
    let mut terrain = terrain_owner_handle.write().expect("owned terrain");
    terrain.map_state_mut().reset();
    terrain.map_state_mut().admit_geometry(data).unwrap();
    drop(terrain);
}

/// Locomotor.ini rows this fixture's Object authors (one admitted catalog).
fn panic_locomotor_store() -> game_engine::common::ini::ini_locomotor::LocomotorStore {
    let mut locomotors = game_engine::common::ini::ini_locomotor::LocomotorStore::new_owned();
    locomotors
        .apply_source(
            "Locomotor FixturePanicWalk\n Surfaces = GROUND\n Speed = 20\n Acceleration = 60\n TurnRate = 360\n Appearance = TWO_LEGS\nEnd\n\
             Locomotor FixturePanicRun\n Surfaces = GROUND\n Speed = 20\n Acceleration = 60\n TurnRate = 360\n Appearance = TWO_LEGS\nEnd\n",
        )
        .expect("panic locomotors");
    locomotors
}

/// The authored Object a panic world runs. A world restoring a snapshot of it
/// must admit the same content (its module roster is checked on restore).
fn admit_panic_content(logic: &mut GameLogic) {
    // C++ chooseLocomotorSet(SET_PANIC) needs the Object's authored LocomotorSet
    // to carry that row; Locomotor.ini is admitted before Object content.
    let locomotors = panic_locomotor_store();
    logic
        .admit_locomotor_definitions(locomotors)
        .expect("locomotors admitted before Object content");
    crate::fixture_content::admit_fixture_objects(
        logic,
        &[
            crate::fixture_content::FixtureObject::new("PanicRuntimeInfantry")
                .kind_of("INFANTRY CAN_BE_REPULSED")
                .health(100.0)
                .field("Locomotor = SET_NORMAL FixturePanicWalk")
                .field("Locomotor = SET_PANIC FixturePanicRun")
                .module("Behavior = AIUpdateInterface PanicRuntimeAI\nEnd"),
            crate::fixture_content::FixtureObject::new("NormalOnlyPanicInfantry")
                .kind_of("INFANTRY")
                .health(100.0)
                .field("Locomotor = SET_NORMAL FixturePanicWalk")
                .module("Behavior = AIUpdateInterface PanicRuntimeAI\nEnd"),
        ],
    );
}

fn panic_logic() -> GameLogic {
    let mut logic = GameLogic::new();
    // AI_PANIC is an AIUpdateInterface state (AIStateMachine.h:756 AIPanicState).
    // AIUpdateInterface::xfer saves the machine of that authored module, so the
    // Object is admitted content carrying it, not a hand-built template.
    admit_panic_content(&mut logic);
    install_panic_waypoint_path(&logic);
    // The unit is created through the factory so it owns the module roster the
    // snapshot records and a receiving world re-admits (ThingFactory::newObject).
    let next = logic.next_object_id_for_snapshot();
    logic.set_next_object_id_for_restore(PANIC_UNIT);
    let id = logic
        .create_object("PanicRuntimeInfantry", Team::GLA, Vec3::new(0.0, 0.0, 100.0))
        .expect("admitted panic infantry");
    assert_eq!(id, PANIC_UNIT);
    logic.set_next_object_id_for_restore(next);
    let unit = logic.objects.get_mut(&PANIC_UNIT).unwrap();
    unit.movement.max_speed = 20.0;
    unit.sensors.vision.vision_range = 200.0;
    logic
}

fn issue_authored_team_panic(logic: &mut GameLogic) {
    issue_authored_team_panic_for(logic, "PanicPath");
}

fn issue_authored_team_panic_for(logic: &mut GameLogic, path_label: &str) {
    logic.host_script_apply_team_wander_panic("GLA", "panic", Some(path_label));
    logic.apply_host_loco_set_script_requests();
}

fn assert_panic_state(state: &AIState) {
    // Compare the public state name so this OLD test compiles before AIState::Panic exists.
    assert_eq!(
        format!("{state:?}"),
        "Panic",
        "TEAM_PANIC must retain its distinct AI_PANIC state instead of generic Moving"
    );
}

fn assert_panic_arrival_preconditions(unit: &Object) {
    let name = unit
        .motion.locomotor.cur_locomotor_name
        .as_deref()
        .expect("active panic locomotor");
    // Resolve from the catalog this world admitted (the authored rows), never
    // from a process-default catalog that cannot know fixture locomotors.
    let binding = crate::game_logic::locomotor_bootstrap::resolve_host_locomotor_binding_from_store(
        &panic_locomotor_store(),
        name,
    )
    .or_else(|| crate::game_logic::locomotor_bootstrap::fixture_locomotor_binding(name))
    .expect("resolved panic locomotor");
    let last = *unit.movement.path.last().expect("completed panic path");
    let distance = unit.host_locomotor_distance_to_goal(unit.get_position(), last);
    let threshold = unit
        .motion.navigation.close_enough_dist
        .filter(|value| value.is_finite() && *value >= 0.5)
        .unwrap_or(binding.close_enough_dist);
    assert!(
        distance < threshold,
        "panic arrival: distance={distance}, threshold={threshold}, locomotor={name}, path={:?}, position={:?}, index={}, extra={}",
        unit.movement.path,
        unit.get_position(),
        unit.movement.path.cursor_ordinal(&unit.movement.path_cursor),
        unit.motion.navigation.path_extra_distance
    );
    assert!(unit.is_alive());
    assert!(!unit.is_disabled());
    assert!(!unit.motion.navigation.waiting_for_path);
}

fn assert_panic_runtime(unit: &Object, current: u32, prior: Option<u32>) {
    let panic = unit
        .unit_ai_runtime.panic()
        .expect("owned panic continuation");
    assert_eq!(panic.current_waypoint_id, current);
    assert_eq!(panic.prior_waypoint_id, prior);
    assert_eq!(panic.wait_frames, 10 + (unit.id.0 & 7) as i32);
}

#[test]
fn authored_team_panic_enters_distinct_state_and_keeps_ordinary_move_control() {
    let mut logic = panic_logic();
    issue_authored_team_panic(&mut logic);

    let unit = &logic.objects[&PANIC_UNIT];
    assert_panic_state(&unit.ai_state());
    assert!(
        unit.orders.is_panicking,
        "panic model condition remains independent"
    );
    assert!(
        unit.motion.navigation.requested_destination.is_some() || unit.movement.target_position.is_some(),
        "panic state must install the authored waypoint path"
    );
    assert!(
        unit.movement.max_speed > 0.0,
        "panic locomotor selection must remain active"
    );
    if unit.unit_ai_runtime.panic().unwrap().append_goal_position {
        assert!(unit.motion.navigation.allow_invalid_position);
        assert!(
            !unit.adjust_destinations(),
            "C++ FollowWaypointPath disables destination adjustment for an appended off-map goal"
        );
    }
    assert_panic_runtime(unit, WAYPOINT_START, None);

    let ordinary_id = ObjectId(48_103);
    let mut ordinary_template = ThingTemplate::new("OrdinaryMoveControl");
    ordinary_template
        .add_kind_of(KindOf::Infantry)
        .set_health(100.0);
    let mut ordinary = Object::new(ordinary_template, ordinary_id, Team::USA);
    ordinary.movement.max_speed = 10.0;
    logic.objects.insert(ordinary_id, ordinary);
    assert!(logic.unit_command_move_to(ordinary_id, Vec3::new(100.0, 0.0, 0.0)));
    assert_eq!(logic.objects[&ordinary_id].ai_state(), AIState::Moving);
}

#[test]
fn authored_team_panic_keeps_normal_locomotor_when_panic_set_is_absent() {
    let mut logic = panic_logic();
    let id = logic
        .create_object("NormalOnlyPanicInfantry", Team::GLA, Vec3::new(0.0, 0.0, 100.0))
        .expect("normal-only panic infantry");
    let normal = logic.objects[&id].motion.locomotor.cur_locomotor_name.clone().expect("normal locomotor");
    issue_authored_team_panic(&mut logic);

    let unit = &logic.objects[&id];
    assert_panic_state(&unit.ai_state());
    assert_panic_runtime(unit, WAYPOINT_START, None);
    assert_eq!(unit.motion.locomotor.cur_locomotor_name.as_deref(), Some(normal.as_str()));
}

#[test]
fn authored_panic_waypoint_on_wall_keeps_wall_height_and_layer() {
    let mut logic = panic_logic();
    let mut wall_template = ThingTemplate::new("PanicWallPiece");
    wall_template
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::WalkOnTopOfWall)
        .set_health(500.0);
    let mut wall = Object::new(wall_template, ObjectId(48_104), Team::USA);
    wall.display.selection_radius = 50.0;
    wall.set_position(Vec3::new(50.0, 0.0, 100.0));
    logic.pathfinding_system.set_wall_height(12.0);
    logic
        .pathfinding_system
        .add_wall_piece_from_object(&wall, 12.0);
    // Native addWallPiece only registers the piece; newMap allocates its deck.
    logic.pathfinding_system.grid.allocate_and_classify_wall_layer();
    assert!(
        logic
            .pathfinding_system
            .is_point_on_wall(Vec3::new(50.0, 0.0, 100.0))
    );

    issue_authored_team_panic(&mut logic);
    let unit = &logic.objects[&PANIC_UNIT];
    assert_panic_state(&unit.ai_state());
    assert_eq!(unit.unit_ai_runtime.panic().unwrap().goal_layer, 15);
    assert_eq!(unit.motion.navigation.requested_destination.unwrap().y, 12.0);
}

#[test]
fn off_map_panic_entry_disables_destination_adjustment_without_waypoint_links() {
    let mut logic = panic_logic();
    install_panic_waypoint_path_with_terminal_x(&logic, 1400.0);
    issue_authored_team_panic_for(&mut logic, "PanicTerminal");

    let unit = &logic.objects[&PANIC_UNIT];
    assert_panic_runtime(unit, WAYPOINT_NEXT, None);
    assert!(
        unit.unit_ai_runtime.panic().unwrap().append_goal_position,
        "the no-link terminal waypoint lies outside this fixture's pathfind extent"
    );
    assert!(unit.motion.navigation.allow_invalid_position);
    assert!(
        !unit.adjust_destinations(),
        "C++ off-map goal handling overrides the no-links destination-adjustment default"
    );
}

#[test]
fn authored_team_panic_bounces_infantry_collision_before_blocked_state() {
    let mut logic = panic_logic();
    if let Some((unit, fixture_partition_unit)) = logic.host_object_and_partition_mut(PANIC_UNIT) {
        unit.motion.locomotor.cur_locomotor_name = Some("BasicHumanLocomotor".into());
        unit.motion.locomotor.locomotor_surfaces = crate::game_logic::object::LOCO_SURFACE_GROUND;
        unit.movement.velocity = Vec3::new(2.0, 0.0, 0.0);
        unit.set_orientation_with_partition_owner(0.0, fixture_partition_unit);
        unit.display.selection_radius = 5.0;
    }
    issue_authored_team_panic(&mut logic);

    let mut blocker_template = ThingTemplate::new("PanicRuntimeBlocker");
    blocker_template
        .add_kind_of(KindOf::Infantry)
        .set_health(100.0);
    let mut blocker = Object::new(blocker_template, BLOCKER, Team::USA);
    blocker.motion.locomotor.cur_locomotor_name = Some("BasicHumanLocomotor".into());
    blocker.motion.locomotor.locomotor_surfaces = crate::game_logic::object::LOCO_SURFACE_GROUND;
    blocker.set_position(Vec3::new(5.0, 0.0, 100.0));
    blocker.set_orientation(0.0);
    blocker.display.selection_radius = 5.0;
    logic.objects.insert(BLOCKER, blocker);

    assert!(
        crate::game_logic::pathfinding::PathfindingGrid::is_doing_ground_movement_full(
            &logic.objects[&PANIC_UNIT]
        )
    );
    assert!(
        crate::game_logic::pathfinding::PathfindingGrid::is_doing_ground_movement_full(
            &logic.objects[&BLOCKER]
        )
    );
    assert!(logic.try_physics_collide(PANIC_UNIT, BLOCKER, 5.0).unwrap());
    let unit = &logic.objects[&PANIC_UNIT];
    assert_eq!(unit.motion.collision.collision_interaction.last_collidee, Some(BLOCKER));
    assert!(
        !unit.motion.blocking.is_blocked,
        "AI_PANIC collision returns bounce before setting m_isBlocked"
    );
    assert_panic_state(&unit.ai_state());
    assert_panic_runtime(unit, WAYPOINT_START, None);
}

#[test]
fn panic_death_exits_the_continuation_before_save() {
    let mut logic = panic_logic();
    issue_authored_team_panic(&mut logic);
    let unit = logic.objects.get_mut(&PANIC_UNIT).unwrap();
    assert_panic_runtime(unit, WAYPOINT_START, None);
    unit.mark_ai_dead();
    assert!(logic
        .enter_base_ai_dead_owned(PANIC_UNIT, &mut Default::default())
        .unwrap());

    let unit = &logic.objects[&PANIC_UNIT];
    assert_eq!(unit.ai_state(), AIState::Dead);
    assert!(unit.unit_ai_runtime.panic().is_none());
    assert!(!unit.orders.is_panicking);
    let bit = crate::game_logic::host_enum_table_residual::panicking_model_bit();
    assert_eq!(unit.model_condition_bits & (1u128 << bit), 0);
    crate::save_load::snapshot::SnapshotBuilder::new()
        .create_world_snapshot(&logic)
        .expect("capture retained corpse after AI_PANIC exit");
}

#[test]
fn panic_state_and_waypoint_path_survive_world_snapshot_roundtrip() {
    let mut source = panic_logic();
    issue_authored_team_panic(&mut source);
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder
        .create_world_snapshot(&source)
        .expect("capture panicking world");
    let encoded = generals_save::codec::encode(&snapshot).expect("encode panic snapshot");
    let decoded: crate::save_load::snapshot::WorldSnapshot =
        generals_save::codec::decode_exact(&encoded).expect("decode panic snapshot");
    let decode_again = || {
        generals_save::codec::decode_exact::<crate::save_load::snapshot::WorldSnapshot>(&encoded)
            .expect("decode panic snapshot for corrupted-input control")
    };

    let path_before = source.objects[&PANIC_UNIT].movement.path.clone();
    let mut restored = GameLogic::new();
    install_panic_waypoint_path(&restored);
    admit_panic_content(&mut restored);
    builder
        .restore_from_snapshot(&decoded, &mut restored)
        .expect("restore panic snapshot");

    let restored_unit = &restored.objects[&PANIC_UNIT];
    assert_panic_state(&restored_unit.ai_state());
    assert_panic_runtime(restored_unit, WAYPOINT_START, None);
    assert_eq!(
        restored_unit.movement.path, path_before,
        "restored panic continuation must retain the canonical movement path"
    );
    assert_eq!(
        restored_unit.unit_ai_runtime.panic(), source.objects[&PANIC_UNIT].unit_ai_runtime.panic(),
        "waypoint IDs, group offset, and panic timer survive module snapshot restore"
    );
    let source_unit = &source.objects[&PANIC_UNIT];
    assert_eq!(
        restored_unit.motion.navigation.requested_destination,
        source_unit.motion.navigation.requested_destination
    );
    assert_eq!(
        restored_unit.motion.navigation.path_goal_position,
        source_unit.motion.navigation.path_goal_position
    );
    assert_eq!(restored_unit.motion.navigation.waiting_for_path, source_unit.motion.navigation.waiting_for_path);
    assert_eq!(restored_unit.motion.navigation.path_timestamp, source_unit.motion.navigation.path_timestamp);
    assert_eq!(
        restored_unit.motion.locomotor.wander_width_factor,
        source_unit.motion.locomotor.wander_width_factor
    );
    assert_eq!(
        restored_unit.adjust_destinations(),
        source_unit.adjust_destinations()
    );
    assert_eq!(
        restored_unit.motion.navigation.path_extra_distance,
        source_unit.motion.navigation.path_extra_distance
    );
    assert_eq!(restored_unit.motion.blocking.retry_path, source_unit.motion.blocking.retry_path);
    assert_eq!(
        restored_unit.motion.blocking.try_one_more_repath,
        source_unit.motion.blocking.try_one_more_repath
    );
    assert_eq!(
        restored_unit.motion.blocking.is_blocked_and_stuck,
        source_unit.motion.blocking.is_blocked_and_stuck
    );
    assert_eq!(
        restored_unit.motion.blocking.num_frames_blocked,
        source_unit.motion.blocking.num_frames_blocked
    );
    assert!(restored_unit.orders.is_panicking);

    let mut missing = decode_again();
    let modules = &mut missing.objects.get_mut(&PANIC_UNIT).expect("saved actor").modules;
    assert!(modules.panic.take().is_some());
    let mut missing_world = GameLogic::new();
    install_panic_waypoint_path(&missing_world);
    admit_panic_content(&mut missing_world);
    assert!(
        builder
            .restore_from_snapshot(&missing, &mut missing_world)
            .is_err()
    );

    let mut missing_waypoint = decode_again();
    if let Some(state) = missing_waypoint
        .objects
        .get_mut(&PANIC_UNIT)
        .and_then(|object| object.modules.panic.as_mut())
    {
        state.panic.current_waypoint_id = u32::MAX;
    }
    let mut missing_waypoint_world = GameLogic::new();
    install_panic_waypoint_path(&missing_waypoint_world);
    admit_panic_content(&mut missing_waypoint_world);
    assert!(
        builder
            .restore_from_snapshot(&missing_waypoint, &mut missing_waypoint_world)
            .is_err()
    );
}

#[test]
fn panic_follows_multiple_waypoints_and_finishes_after_real_locomotor_arrivals() {
    let mut logic = panic_logic();
    issue_authored_team_panic(&mut logic);

    let mut observed_next_waypoint = false;
    let mut moved_frames = 0;
    let mut previous_position = logic.objects[&PANIC_UNIT].get_position();
    for _ in 0..900 {
        logic.update_with_dt_budget(1.0 / 30.0, 1);
        let unit = &logic.objects[&PANIC_UNIT];
        let position = unit.get_position();
        if position.distance_squared(previous_position) > 1.0e-8 {
            moved_frames += 1;
        }
        previous_position = position;
        observed_next_waypoint |= unit
            .unit_ai_runtime.panic()
            .is_some_and(|panic| panic.current_waypoint_id == WAYPOINT_NEXT);
        if unit
            .unit_ai_runtime.panic()
            .is_some_and(|panic| panic.append_goal_position)
        {
            assert!(unit.motion.navigation.allow_invalid_position);
            assert!(
                !unit.adjust_destinations(),
                "the next off-map waypoint also disables destination adjustment"
            );
        }
        if unit.ai_state() == AIState::Idle {
            break;
        }
    }

    let unit = &logic.objects[&PANIC_UNIT];
    assert!(
        observed_next_waypoint,
        "the first completed path selects its linked waypoint"
    );
    assert!(
        moved_frames > 1,
        "the route was traversed across multiple simulation frames"
    );
    assert_eq!(
        unit.ai_state(),
        AIState::Idle,
        "the terminal path returns to Idle"
    );
    assert_eq!(
        unit.motion.navigation.completed_waypoint_labels,
        vec!["PanicTerminal", "", ""]
    );
    assert!(
        unit.movement.target_position.is_none() && !unit.status.moving,
        "terminal InternalMove cleanup stops movement"
    );
    assert!(unit.movement.path.is_empty());
    assert_eq!(unit.movement.path.cursor_ordinal(&unit.movement.path_cursor), 0);
    assert!(unit.motion.navigation.path_goal_position.is_some());
    assert_eq!(unit.motion.navigation.path_goal_position, unit.motion.navigation.requested_destination);
    assert_eq!(unit.motion.navigation.queue_for_path_frame, 0);
    assert_eq!(unit.motion.blocking.ignored_obstacle_id, None);
    assert!(!unit.motion.navigation.waiting_for_path);
    assert!(!unit.orders.is_panicking);
    let panicking_bit = crate::game_logic::host_enum_table_residual::panicking_model_bit();
    assert_eq!(unit.model_condition_bits & (1u128 << panicking_bit), 0);
}

#[test]
fn ordinary_move_command_interrupts_panic_and_retires_its_continuation() {
    let mut logic = panic_logic();
    issue_authored_team_panic(&mut logic);
    assert_panic_state(&logic.objects[&PANIC_UNIT].ai_state());

    assert!(logic.unit_command_move_to(PANIC_UNIT, Vec3::new(300.0, 0.0, 0.0)));
    let unit = &logic.objects[&PANIC_UNIT];
    assert_eq!(unit.ai_state(), AIState::Moving);
    assert!(unit.unit_ai_runtime.panic().is_none());
    assert!(!unit.orders.is_panicking);
}

#[test]
fn panic_failure_does_not_advance_the_waypoint_and_terminal_uses_terminal_labels() {
    let mut logic = panic_logic();
    issue_authored_team_panic(&mut logic);

    // AIInternalMoveToState::update reports FAILURE for a route that cannot
    // be recomputed; AIPanicState::update preserves its state and does not
    // advance the waypoint in that case.
    {
        let unit = logic.objects.get_mut(&PANIC_UNIT).unwrap();
        unit.movement.clear_path();
        unit.movement.target_position = None;
        unit.set_status_moving(false);
        unit.motion.navigation.waiting_for_path = false;
        unit.motion.blocking.retry_path = true;
    }
    logic
        .tick_host_panic_states(&[PANIC_UNIT])
        .expect("valid panic fixture");
    assert_panic_state(&logic.objects[&PANIC_UNIT].ai_state());
    assert_panic_runtime(&logic.objects[&PANIC_UNIT], WAYPOINT_START, None);

    // Give the terminal InternalMove update a completed one-node path at the
    // current position. retry_path remains true: it is not a success gate.
    let unit = logic.objects.get_mut(&PANIC_UNIT).unwrap();
    unit.unit_ai_runtime.panic_mut().unwrap().current_waypoint_id = WAYPOINT_NEXT;
    let current = unit.get_position();
    unit.movement.set_path_coords(vec![current]);
    unit.movement.path_cursor = unit.movement.path.cursor_at_ordinal(0);
    unit.movement.target_position = None;
    unit.motion.navigation.waiting_for_path = false;
    unit.motion.blocking.retry_path = true;
    unit.motion.navigation.path_goal_position = Some(current);
    unit.motion.navigation.requested_destination = Some(current);
    unit.motion.navigation.queue_for_path_frame = 7;
    unit.motion.blocking.ignored_obstacle_id = Some(ObjectId(999_999));
    unit.motion.blocking.try_one_more_repath = true;
    assert_panic_arrival_preconditions(unit);
    let rng_before = game_engine::common::random_value::get_game_logic_random_seed_state();
    let _restore_rng = RestoreLogicRng(rng_before);
    logic
        .tick_host_panic_states(&[PANIC_UNIT])
        .expect("valid panic fixture");

    let unit = &logic.objects[&PANIC_UNIT];
    assert_eq!(unit.ai_state(), AIState::Idle);
    assert_eq!(
        unit.motion.navigation.completed_waypoint_labels,
        vec!["PanicTerminal", "", ""]
    );
    assert!(unit.movement.path.is_empty());
    assert_eq!(unit.movement.path.cursor_ordinal(&unit.movement.path_cursor), 0);
    assert_eq!(unit.movement.target_position, None);
    assert_eq!(unit.motion.navigation.path_goal_position, Some(current));
    assert_eq!(unit.motion.navigation.requested_destination, Some(current));
    assert_eq!(unit.motion.navigation.queue_for_path_frame, 0);
    assert_eq!(unit.motion.blocking.ignored_obstacle_id, None);
    assert!(!unit.motion.navigation.waiting_for_path);
    assert!(unit.motion.blocking.retry_path);
    assert!(unit.motion.blocking.try_one_more_repath);
    assert_eq!(
        game_engine::common::random_value::get_game_logic_random_seed_state(),
        rng_before,
        "RandomValue(0, -1) wraps to delta zero and consumes no draw"
    );
}

#[test]
fn panic_arrival_uses_selected_locomotor_close_enough_distance() {
    let mut logic = panic_logic();
    install_panic_fork_path(&logic);
    issue_authored_team_panic(&mut logic);

    let unit = logic.objects.get_mut(&PANIC_UNIT).unwrap();
    unit.motion.locomotor.cur_locomotor_name = Some("BasicHumanLocomotor".into());
    unit.motion.navigation.close_enough_dist = None;
    let binding = crate::game_logic::locomotor_bootstrap::fixture_locomotor_binding(
        "BasicHumanLocomotor",
    )
    .expect("authored test locomotor binding");
    assert!(binding.close_enough_dist < 2.0);
    unit.motion.navigation.path_extra_distance = 0.0;
    unit.unit_ai_runtime.panic_mut().unwrap().timer = 5;
    unit.unit_ai_runtime.panic_mut().unwrap().append_goal_position = false;
    let destination = unit.get_position() + Vec3::new(binding.close_enough_dist + 0.25, 0.0, 0.0);
    unit.movement.set_path_coords(vec![destination]);
    unit.movement.path_cursor = unit.movement.path.cursor_at_ordinal(0);
    unit.movement.target_position = None;
    unit.motion.navigation.waiting_for_path = false;
    unit.motion.blocking.is_blocked_and_stuck = false;
    unit.motion.blocking.num_frames_blocked = 0;

    let rng_before = game_engine::common::random_value::get_game_logic_random_seed_state();
    let _restore_rng = RestoreLogicRng(rng_before);
    logic
        .tick_host_panic_states(&[PANIC_UNIT])
        .expect("valid panic fixture");

    assert_panic_runtime(&logic.objects[&PANIC_UNIT], WAYPOINT_START, None);
    assert_eq!(
        logic.objects[&PANIC_UNIT]
            .unit_ai_runtime.panic()
            .unwrap()
            .timer,
        4,
        "an arrival outside the selected locomotor's threshold does not advance, but AIPanic still ticks its timer"
    );
}

#[test]
fn blocked_panic_repath_runs_before_arrival_and_timer_processing() {
    let mut logic = panic_logic();
    install_panic_fork_path(&logic);
    issue_authored_team_panic(&mut logic);
    let terminal = *logic.objects[&PANIC_UNIT]
        .movement
        .path
        .last()
        .expect("authored panic route");
    {
        let (unit, fixture_partition_unit) =
            logic.host_object_and_partition_mut(PANIC_UNIT).unwrap();
        unit.motion.locomotor.cur_locomotor_name = Some("BasicHumanLocomotor".into());
        // Require a real route recompute instead of the host's zero-hop
        // shortcut, while remaining inside the selected locomotor's threshold.
        unit.set_position_with_partition_owner(
            terminal - Vec3::new(0.5, 0.0, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_unit,
        );
        unit.movement.path_cursor = unit.movement.path.cursor_at_ordinal(unit.movement.path.len() - 1);
        unit.set_locomotor_goal_position_on_path();
        unit.movement.target_position = None;
        unit.motion.navigation.waiting_for_path = false;
        unit.motion.blocking.is_blocked_and_stuck = true;
        unit.motion.blocking.num_frames_blocked = 2 * 30 + 1;
        unit.unit_ai_runtime.panic_mut().unwrap().timer = 5;
        unit.unit_ai_runtime.panic_mut().unwrap().append_goal_position = false;
        assert_panic_arrival_preconditions(unit);
    }

    let rng_before = game_engine::common::random_value::get_game_logic_random_seed_state();
    let _restore_rng = RestoreLogicRng(rng_before);
    logic
        .tick_host_panic_states(&[PANIC_UNIT])
        .expect("valid panic fixture");

    let unit = &logic.objects[&PANIC_UNIT];
    assert_eq!(
        unit.unit_ai_runtime.panic().unwrap().timer,
        4,
        "the AIPanic timer still runs after InternalMoveTo's blocked repath"
    );
    assert_ne!(
        unit.unit_ai_runtime.panic().unwrap().current_waypoint_id,
        WAYPOINT_START,
        "a successful blocked recompute is followed by the canonical arrival check"
    );
}

#[test]
fn panic_waypoint_choice_and_next_rng_survive_save_load_continuation() {
    let mut source = panic_logic();
    install_panic_fork_path(&source);
    issue_authored_team_panic(&mut source);
    {
        let (unit, fixture_partition_unit) =
            source.host_object_and_partition_mut(PANIC_UNIT).unwrap();
        let last = *unit.movement.path.last().expect("authored fork path");
        unit.set_position_with_partition_owner(
            last,
            0,
            &mut Default::default(),
            fixture_partition_unit,
        );
    }

    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder
        .create_world_snapshot(&source)
        .expect("capture forked panic path");
    let encoded = generals_save::codec::encode(&snapshot).expect("encode panic path");
    let decoded: crate::save_load::snapshot::WorldSnapshot =
        generals_save::codec::decode_exact(&encoded).expect("decode panic path");
    let mut restored = GameLogic::new();
    install_panic_fork_path(&restored);
    admit_panic_content(&mut restored);
    builder
        .restore_from_snapshot(&decoded, &mut restored)
        .expect("restore forked panic path");

    source.update_with_dt_budget(2.0 / 30.0, 2);
    restored.update_with_dt_budget(2.0 / 30.0, 2);
    let source_unit = &source.objects[&PANIC_UNIT];
    let restored_unit = &restored.objects[&PANIC_UNIT];
    assert_eq!(
        source_unit
            .unit_ai_runtime.panic()
            .unwrap()
            .current_waypoint_id,
        restored_unit
            .unit_ai_runtime.panic()
            .unwrap()
            .current_waypoint_id,
        "the two-link choice after load uses the saved world's next RNG draw"
    );
    assert_eq!(
        source.timing.logic_random.seed_words(),
        restored.timing.logic_random.seed_words(),
        "the continuation consumes the same owned RNG sequence after restore"
    );
}
