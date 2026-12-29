#[test]
fn add_waypoint_uses_group_destinations() {
    use super::super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    for name in ["WP_A", "WP_B"] {
        let mut tpl = ThingTemplate::new(name);
        tpl.add_kind_of(KindOf::Vehicle);
        tpl.add_kind_of(KindOf::Selectable);
        tpl.set_health(100.0);
        logic.definitions.templates.insert(name.to_string(), tpl);
    }
    let a = logic
        .create_object("WP_A", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let b = logic
        .create_object("WP_B", Team::USA, Vec3::new(40.0, 0.0, 0.0))
        .unwrap();
    for id in [a, b] {
        logic.host_object_mut(id).unwrap().display.selection_radius = 10.0;
    }
    let click = Vec3::new(100.0, 0.0, 50.0);
    let mut exec = CommandExecutor::new(&mut logic, 0);
    assert!(
        exec.execute_add_waypoint(&[a, b], click) == CommandResult::Success);
    // Paths should not be identical stacked goals for multi-select.
    let pa = logic.host_object(a).unwrap().movement.path.clone();
    let pb = logic.host_object(b).unwrap().movement.path.clone();
    assert!(!pa.is_empty() && !pb.is_empty());
    let ga = *pa.last().unwrap();
    let gb = *pb.last().unwrap();
    assert!(
        (ga - gb).length() > 5.0,
        "waypoint goals must spread like group move, ga={ga:?} gb={gb:?}"
    );
}

#[test]
fn selected_add_waypoint_keeps_braking_on_the_active_authored_leg() {
    use super::super::CommandExecutor;
    use crate::command_system::{CommandResult, CommandType, GameCommand, ModifierKeys};
    use crate::fixture_content::{FixtureObject, admit_fixture_objects};
    use crate::game_logic::{GameLogic, ObjectId, Player, Team};
    use glam::Vec3;

    let start = Vec3::new(75.0, 0.0, 75.0);
    let first = Vec3::new(165.0, 0.0, 75.0);
    let second = Vec3::new(255.0, 0.0, 75.0);
    let make_world = || {
        let mut world = GameLogic::new();
        admit_fixture_objects(
            &mut world,
            &[FixtureObject::new("FollowPathRanger")
                .kind_of("INFANTRY SELECTABLE")
                .health(100.0)
                .field("Geometry = CYLINDER")
                .field("GeometryMajorRadius = 3")
                .field("GeometryHeight = 10")
                .walker()],
        );
        world.add_player(Player::new(1, Team::USA, "Waypoint Owner", true));
        world.override_world_size(600.0, 600.0);
        world.pathfinding_system.map_ready = true;
        let id = world
            .create_object_for_player("FollowPathRanger", 1, start)
            .unwrap();
        (world, id)
    };
    let issue = |world: &mut GameLogic, id: ObjectId, command_id, destination| {
        assert_eq!(
            CommandExecutor::new(world, 1)
                .execute_command(GameCommand {
                    command_type: CommandType::AddWaypoint { destination },
                    player_id: 1,
                    command_id,
                    timestamp: std::time::UNIX_EPOCH,
                    selected_units: vec![id],
                    modifier_keys: ModifierKeys::default(),
                })
                .unwrap(),
            CommandResult::Success
        );
    };

    let (mut world, id) = make_world();
    let (mut peer, peer_id) = make_world();
    let first_cell = world.pathfinding_system.grid.world_to_grid(first);
    let second_cell = world.pathfinding_system.grid.world_to_grid(second);
    assert_eq!(id, peer_id);
    for receiver in [&mut world, &mut peer] {
        issue(receiver, id, 1, first);
        receiver.tick_logic_frame(1.0 / 30.0, None, Some(1));
        let actor = receiver.host_object(id).unwrap();
        assert!(actor.has_ai_update_interface() && actor.is_effectively_moving());
        assert_eq!(actor.motion.navigation.path_extra_distance, 0.0);
        assert_eq!(receiver.pathfinding_ground_goal(first_cell), Some(id));
    }
    let active_goal = world.host_object(id).unwrap().movement.target_position;
    assert!(active_goal.is_some());

    issue(&mut world, id, 2, second);

    let actor = world.host_object(id).unwrap();
    assert_eq!(actor.movement.target_position, active_goal);
    // AI_FOLLOW_PATH only appends this order. It next changes braking
    // look-ahead when the active move-to leg returns to AIFollowPathState.
    assert_eq!(actor.motion.navigation.path_extra_distance, 0.0);
    assert_eq!(peer.host_object(peer_id).unwrap().motion.navigation.path_extra_distance, 0.0);
    assert_eq!(peer.pathfinding_ground_goal(first_cell), Some(peer_id));
    assert_eq!(peer.pathfinding_ground_goal(second_cell), None);

    issue(&mut world, id, 3, Vec3::new(175.0, 0.0, 175.0));
    let original = world.host_object(id).unwrap();
    let authored = original.capture_base_ai_continuation().goals.path().to_vec();
    assert_eq!(authored.len(), 3);
    assert_eq!(original.unit_ai_runtime.follow_path_index(), Some(0));
    assert_eq!(original.motion.navigation.path_extra_distance, 0.0);

    let dir = tempfile::TempDir::new().unwrap();
    let mut manager = crate::save_load::SaveFileManager::with_save_directory(dir.path());
    manager.init().unwrap();
    manager.quick_save(&world).unwrap();
    let crate::save_load::DecodedGameSave { snapshot, .. } =
        manager.load_game_snapshot("quicksave").unwrap();
    let (mut restored, restored_id) = make_world();
    assert_eq!(restored_id, id);
    manager
        .restore_game_snapshot(&snapshot, &mut restored)
        .unwrap();
    let loaded = restored.host_object(id).unwrap();
    assert_eq!(loaded.capture_base_ai_continuation().goals.path(), authored);
    assert_eq!(loaded.unit_ai_runtime.follow_path_index(), Some(0));
    assert_eq!(loaded.motion.navigation.path_extra_distance, 0.0);

    let delta = authored[2] - authored[1];
    let second_leg_lookahead = delta.x.hypot(delta.z);
    for _ in 0..300 {
        world.tick_logic_frame(1.0 / 30.0, None, Some(1));
        restored.tick_logic_frame(1.0 / 30.0, None, Some(1));
        let source = world.host_object(id).unwrap();
        let loaded = restored.host_object(id).unwrap();
        let index = source.unit_ai_runtime.follow_path_index();
        assert_eq!(loaded.unit_ai_runtime.follow_path_index(), index);
        assert_eq!(loaded.get_position(), source.get_position());
        assert_eq!(loaded.motion.navigation.path_extra_distance, source.motion.navigation.path_extra_distance);
        if index == Some(1) {
            assert!((source.get_position() - authored[0]).length() < 10.0);
            assert_eq!(source.motion.navigation.path_extra_distance, second_leg_lookahead);
            return;
        }
    }
    panic!("the selected actor never reached the second authored leg");
}

#[test]
fn add_waypoint_skips_immobile_and_still_succeeds() {
    use super::super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut mobile = ThingTemplate::new("WP_MOB");
    mobile
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    logic.definitions.templates.insert("WP_MOB".into(), mobile);
    let mut stuck = ThingTemplate::new("WP_STUCK");
    stuck
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Immobile)
        .set_health(100.0);
    logic.definitions.templates.insert("WP_STUCK".into(), stuck);
    let a = logic
        .create_object("WP_MOB", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let b = logic
        .create_object("WP_STUCK", Team::USA, Vec3::new(20.0, 0.0, 0.0))
        .unwrap();
    let click = Vec3::new(80.0, 0.0, 0.0);
    let mut exec = CommandExecutor::new(&mut logic, 0);
    assert!(exec.execute_add_waypoint(&[a, b], click) == CommandResult::Success);
    assert!(
        !logic.host_object(a).unwrap().movement.path.is_empty(),
        "mobile member must still receive the waypoint"
    );
    assert!(
        logic.host_object(b).unwrap().movement.path.is_empty(),
        "immobile member is skipped, not a group abort"
    );
}

#[test]
fn add_waypoint_clamps_to_map_extent() {
    use super::super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("WP_CLAMP");
    tpl.add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    logic.definitions.templates.insert("WP_CLAMP".into(), tpl);
    let a = logic
        .create_object("WP_CLAMP", Team::USA, Vec3::ZERO)
        .unwrap();
    let mut exec = CommandExecutor::new(&mut logic, 0);
    assert!(exec.execute_add_waypoint(&[a], Vec3::new(400.0, 0.0, 0.0)) == CommandResult::Success);
    let goal = *logic
        .host_object(a)
        .unwrap()
        .movement
        .path
        .last()
        .expect("clamped waypoint");
    let (_min, max) = logic.world_bounds();
    let margin = 4.0 * crate::game_logic::PATHFIND_CELL_SIZE_F_RESIDUAL;
    assert!(
        goal.x <= max.x - margin + 0.1,
        "AddWaypoint must clampWaypointPosition, goal={goal:?} max={max:?}"
    );
}

#[test]
fn add_waypoint_plays_voice_move_when_idle() {
    use super::super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::audio_dispatch_impl::{
        UnitVoiceSlot, clear_test_template_voices, set_test_template_voice,
    };
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    clear_test_template_voices();
    set_test_template_voice("WP_VOICE", UnitVoiceSlot::Move, "TestWaypointVoiceMove");
    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("WP_VOICE");
    tpl.add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    logic.definitions.templates.insert("WP_VOICE".into(), tpl);
    let a = logic
        .create_object("WP_VOICE", Team::USA, Vec3::ZERO)
        .unwrap();
    logic.queued_audio_events.clear();
    logic.queue_input_move_voice(&[a], true, None, false);
    assert!(
        logic
            .queued_audio_events
            .iter()
            .any(|e| e.event_type == "TestWaypointVoiceMove"),
        "idle admitted AddWaypoint input must play VoiceMove: {:?}",
        logic
            .queued_audio_events
            .iter()
            .map(|e| e.event_type.clone())
            .collect::<Vec<_>>()
    );
    logic.queued_audio_events.clear();
    let mut exec = CommandExecutor::new(&mut logic, 0);
    assert!(exec.execute_add_waypoint(&[a], Vec3::new(80.0, 0.0, 0.0)) == CommandResult::Success);
    assert!(
        logic.queued_audio_events.is_empty(),
        "deferred AddWaypoint execution must not produce input VoiceMove feedback"
    );
    logic.queue_input_move_voice(&[a], true, None, false);
    assert!(
        logic
            .queued_audio_events
            .iter()
            .all(|e| e.event_type != "TestWaypointVoiceMove"),
        "already-moving AddWaypoint must not replay VoiceMove"
    );
    clear_test_template_voices();
}

#[test]
fn add_waypoint_breaks_off_attack() {
    use super::super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{AIState, GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    for name in ["WP_ATK", "WP_VIC"] {
        let mut tpl = ThingTemplate::new(name);
        tpl.add_kind_of(KindOf::Vehicle)
            .add_kind_of(KindOf::Selectable)
            .set_health(100.0);
        logic.definitions.templates.insert(name.to_string(), tpl);
    }
    let a = logic
        .create_object("WP_ATK", Team::USA, Vec3::ZERO)
        .unwrap();
    let v = logic
        .create_object("WP_VIC", Team::GLA, Vec3::new(30.0, 0.0, 0.0))
        .unwrap();
    let frame = logic.timing.frame;
    {
        let (u, attack_events) = logic.host_object_and_attack_events_mut(a).unwrap();
        u.set_target(
            Some(v),
            frame,
            attack_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        u.set_guard_target(
            Some(v),
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    let mut exec = CommandExecutor::new(&mut logic, 0);
    assert!(exec.execute_add_waypoint(&[a], Vec3::new(90.0, 0.0, 0.0)) == CommandResult::Success);
    let u = logic.host_object(a).unwrap();
    assert!(
        u.targeting.target.is_none(),
        "queued waypoint must drop attack target"
    );
    assert!(
        u.active_guard_target().is_none(),
        "queued waypoint must drop guard"
    );
    assert_eq!(u.ai_state(), AIState::Moving);
    assert!(!u.status.attacking);
}

#[test]
fn move_delays_mood_for_unstealthed_stealth_unit() {
    use super::super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    logic.set_current_frame(50);
    let mut tpl = ThingTemplate::new("MV_ST");
    tpl.add_kind_of(KindOf::Infantry);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(100.0);
    tpl.stealth.stealth_update = Some(crate::game_logic::object::StealthUpdateData {
        stealth_delay_frames: 30,
        ..Default::default()
    });
    // AIUpdate defaults to no auto-acquisition; this combat unit opts in.
    tpl.ai.auto_acquire_enemies_when_idle =
        game_engine::common::thing::ai_update_data::AUTO_ACQUIRE_IDLE;
    logic.definitions.templates.insert("MV_ST".to_string(), tpl);
    let a = logic.create_object("MV_ST", Team::USA, Vec3::ZERO).unwrap();
    {
        let u = logic.host_object_mut(a).unwrap();
        u.sensors.concealment.innate_stealth = true;
        u.set_auto_acquire_when_idle(true);
        u.status.stealthed = false;
        u.status.detected = false;
        u.orders.next_mood_check_time = 0;
    }
    let mut exec = CommandExecutor::new(&mut logic, 0);
    assert!(
        exec.execute_move(&[a], Vec3::new(50.0, 0.0, 0.0)).unwrap() == CommandResult::Success);
    let u = logic.host_object(a).unwrap();
    // C++: now(50) + delay 30 + GameLogicRandomValue(0, 30) shared-stream draw.
    assert!(u.orders.next_mood_check_time >= 80 && u.orders.next_mood_check_time <= 110);
}
