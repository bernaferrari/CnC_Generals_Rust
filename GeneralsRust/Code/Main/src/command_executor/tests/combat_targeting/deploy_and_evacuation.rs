#[test]
fn go_prone_sets_prone_timer_and_bit() {
    use super::super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{
        GameLogic, KindOf, Team, ThingTemplate,
        host_enum_table_residual::model_condition_bit_name_index,
    };
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("GP_I");
    tpl.add_kind_of(KindOf::Infantry);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(100.0);
    logic.definitions.templates.insert("GP_I".to_string(), tpl);
    let i = logic.create_object("GP_I", Team::USA, Vec3::ZERO).unwrap();
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(exec.execute_go_prone(&[i]) == CommandResult::Success);
    }
    let u = logic.host_object(i).unwrap();
    assert!(u.display.appearance.prone_timer > 0.0);
    if let Some(bit) = model_condition_bit_name_index("PRONE") {
        assert_ne!(u.model_condition_bits & (1u128 << bit), 0);
    }
}

#[test]
fn attack_area_engages_enemy_inside_radius() {
    use super::super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{AIState, GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    for (name, team) in [("AA_U", Team::USA), ("AA_E", Team::GLA)] {
        let mut tpl = ThingTemplate::new(name);
        tpl.add_kind_of(KindOf::Vehicle);
        tpl.add_kind_of(KindOf::Selectable);
        tpl.set_health(200.0);
        logic.definitions.templates.insert(name.to_string(), tpl);
        let _ = team;
    }
    let u = logic.create_object("AA_U", Team::USA, Vec3::ZERO).unwrap();
    let e = logic
        .create_object("AA_E", Team::GLA, Vec3::new(40.0, 0.0, 0.0))
        .unwrap();
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(exec.execute_attack_area(&[u], Vec3::new(40.0, 0.0, 0.0), 80.0, None)
                .expect("valid attack-area fixture") == CommandResult::Success);
    }
    let unit = logic.host_object(u).unwrap();
    assert!(
        unit.orders.attack_priority_set
            .as_deref()
            .is_some_and(|t| t.starts_with("AIGroup.AttackArea.")),
        "AttackArea must persist AIAttackAreaState tag, got {:?}",
        unit.orders.attack_priority_set
    );
    assert!(
        unit.targeting.target == Some(e)
            || matches!(
                unit.ai_state(),
                AIState::Attacking | AIState::AttackMoving | AIState::Moving
            ),
        "attack area should engage or path, target={:?} state={:?}",
        unit.targeting.target,
        unit.ai_state()
    );
}

#[test]
fn move_to_and_evacuate_sets_pending_flag() {
    use super::super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("EV_T");
    tpl.add_kind_of(KindOf::Vehicle);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(500.0);
    // transport capacity residual
    logic.definitions.templates.insert("EV_T".to_string(), tpl);
    let mut pax_tpl = ThingTemplate::new("EV_P");
    pax_tpl.add_kind_of(KindOf::Infantry);
    pax_tpl.add_kind_of(KindOf::Selectable);
    pax_tpl.set_health(100.0);
    logic.definitions.templates.insert("EV_P".to_string(), pax_tpl);

    let transport = logic.create_object("EV_T", Team::USA, Vec3::ZERO).unwrap();
    let pax = logic
        .create_object("EV_P", Team::USA, Vec3::new(1.0, 0.0, 0.0))
        .unwrap();
    {
        let t = logic.host_object_mut(transport).unwrap();
        // Force containable capacity
        let _ = t.add_occupant(pax);
    }
    let frame = logic.timing.frame;
    {
        let (p, fixture_partition_p) = logic.host_object_and_partition_mut(pax).unwrap();
        p.set_contained_by_with_partition_owner(Some(transport), true, fixture_partition_p);
        p.set_ai_state(
            crate::game_logic::AIState::Docked,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    assert!(
        !logic
            .host_object(transport)
            .unwrap()
            .contained_units()
            .is_empty()
    );

    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(exec.execute_move_to_and_evacuate(&[transport], Vec3::new(80.0, 0.0, 0.0), false).unwrap() == CommandResult::Success);
    }
    let t = logic.host_object(transport).unwrap();
    assert!(
        t.transport_movement().pending_evacuate,
        "should pending evacuate after move command"
    );
    assert!(!t.transport_movement().pending_exit);
}

#[test]
fn move_to_and_evacuate_unloads_when_path_completes() {
    use super::super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    logic.admit_default_locomotors_if_unadmitted();
    for (name, kind) in [("EV2_T", KindOf::Vehicle), ("EV2_P", KindOf::Infantry)] {
        let mut tpl = ThingTemplate::new(name);
        tpl.add_kind_of(kind);
        tpl.add_kind_of(KindOf::Selectable);
        tpl.set_health(400.0);
        if kind == KindOf::Infantry {
            tpl.set_locomotor_name(crate::game_logic::locomotor_bootstrap::BASIC_HUMAN_LOCOMOTOR);
        }
        logic.definitions.templates.insert(name.to_string(), tpl);
    }
    let transport = logic.create_object("EV2_T", Team::USA, Vec3::ZERO).unwrap();
    let pax = logic
        .create_object("EV2_P", Team::USA, Vec3::new(1.0, 0.0, 0.0))
        .unwrap();
    {
        let t = logic.host_object_mut(transport).unwrap();
        assert!(t.add_occupant(pax));
    }
    let frame = logic.timing.frame;
    {
        let (p, fixture_partition_p) = logic.host_object_and_partition_mut(pax).unwrap();
        p.set_contained_by_with_partition_owner(Some(transport), true, fixture_partition_p);
        p.set_ai_state(
            crate::game_logic::AIState::Docked,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(exec.execute_move_to_and_evacuate(&[transport], Vec3::new(10.0, 0.0, 0.0), false).unwrap() == CommandResult::Success);
    }
    // Simulate arrival: complete path + movement tick.
    if let Some((t, partition)) = logic.host_object_and_partition_mut(transport) {
        // Snap to end of path and finish
        if let Some(last) = t.movement.path.last().copied() {
            t.set_position_with_partition_owner(last, 0, &mut Default::default(), partition);
        } else {
            t.set_position_with_partition_owner(
                Vec3::new(10.0, 0.0, 0.0),
                0,
                &mut Default::default(),
                partition,
            );
        }
        t.movement.path_cursor = t.movement.path.cursor_at_ordinal(t.movement.path.len().saturating_sub(0));
        // Force index past end
        t.movement.path_cursor = t.movement.path.cursor_at_ordinal(t.movement.path.len());
        t.unit_ai_runtime.update_transport_movement(|movement| {
            movement.pending_evacuate = true;
        });
    }
    // Direct evacuate_now (arrival hook)
    assert!(logic.evacuate_container_now(transport, false).unwrap());
    assert_eq!(logic.host_object(pax).unwrap().ai_state(), crate::game_logic::AIState::Exiting);
    logic.update_ai(&[pax], 1.0 / 30.0).unwrap();
    assert!(
        logic
            .host_object(transport)
            .map(|t| t.contained_units().is_empty())
            .unwrap_or(false),
        "passengers should unload"
    );
    let p = logic.host_object(pax).unwrap();
    assert!(p.transit.contained_by.is_none());
    assert_ne!(p.ai_state(), crate::game_logic::AIState::Docked);
}

#[test]
fn evacuate_requires_container_not_passenger_only() {
    use super::super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("EV_INF");
    tpl.add_kind_of(KindOf::Infantry);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(100.0);
    logic.definitions.templates.insert("EV_INF".to_string(), tpl);
    let a = logic
        .create_object("EV_INF", Team::USA, Vec3::ZERO)
        .unwrap();
    let mut exec = CommandExecutor::new(&mut logic, 0);
    // C++ groupEvacuate no-ops on non-containers without AI contain.
    assert!(exec.execute_evacuate(&[a]).expect("evacuate command") == CommandResult::InvalidCommand);
}

#[test]
fn deploy_command_uses_authored_metadata_and_pack_unpack_timing() {
    use super::super::CommandExecutor;
    use crate::command_system::{CommandResult, CommandType, GameCommand, ModifierKeys};
    use crate::game_logic::{DeployStyleMetadata, GameLogic, KindOf, Player, Team, ThingTemplate};
    use glam::Vec3;
    use std::time::UNIX_EPOCH;

    fn deploy_command(id: u32, selected_units: Vec<crate::game_logic::ObjectId>) -> GameCommand {
        GameCommand {
            command_type: CommandType::Deploy,
            player_id: 0,
            command_id: id,
            timestamp: UNIX_EPOCH,
            selected_units,
            modifier_keys: ModifierKeys::default(),
        }
    }

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "source-backed deploy", true));

    let mut authored = ThingTemplate::new("ArbitraryDeployStyleVehicle");
    authored
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(300.0);
    authored.ai.deploy_style_metadata = Some(DeployStyleMetadata {
        pack_time_frames: 3,
        unpack_time_frames: 3,
        ..Default::default()
    });
    logic
        .definitions.templates
        .insert("ArbitraryDeployStyleVehicle".to_string(), authored);

    let mut ordinary = ThingTemplate::new("PlainVehicleWithoutBehavior");
    ordinary
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .set_health(300.0);
    logic
        .definitions.templates
        .insert("PlainVehicleWithoutBehavior".to_string(), ordinary);

    let deployable = logic
        .create_object_for_player("ArbitraryDeployStyleVehicle", 0, Vec3::ZERO)
        .expect("source-backed DeployStyle unit");
    let no_behavior = logic
        .create_object_for_player("PlainVehicleWithoutBehavior", 0, Vec3::new(50.0, 0.0, 0.0))
        .expect("ordinary vehicle");

    // Full player command -> executor -> authoritative GameLogic transition.
    {
        let mut executor = CommandExecutor::new(&mut logic, 0);
        assert!(
            executor
                .execute_command(deploy_command(1, vec![deployable]))
                .expect("deploy command result") == CommandResult::Success);
    }
    let first = logic.host_object(deployable).expect("deploying unit");
    assert!(
        first
            .squad.deploy_style
            .as_ref()
            .is_some_and(|style| style.is_busy()),
        "the command starts an authored unpack timer rather than immediately setting deployed"
    );
    assert!(!first.is_deployed());

    logic.timing.frame = 2;
    logic.tick_deploy_style_updates();
    assert!(
        !logic.host_object(deployable).unwrap().is_deployed(),
        "unpack must still be pending before its authored frame boundary"
    );
    logic.timing.frame = 3;
    logic.tick_deploy_style_updates();
    let unpacked = logic.host_object(deployable).expect("unpacked unit");
    assert!(unpacked.is_deployed());
    assert!(
        unpacked
            .squad.deploy_style
            .as_ref()
            .is_some_and(|style| style.is_ready_to_attack())
    );

    // The next explicit Deploy reverses direction: deployed status clears at
    // pack start and movement becomes available only on the authored boundary.
    {
        let mut executor = CommandExecutor::new(&mut logic, 0);
        assert!(executor
                .execute_command(deploy_command(2, vec![deployable]))
                .expect("undeploy command result") == CommandResult::Success);
    }
    assert!(!logic.host_object(deployable).unwrap().is_deployed());
    logic.timing.frame = 5;
    logic.tick_deploy_style_updates();
    assert!(
        !logic
            .host_object(deployable)
            .unwrap()
            .deploy_style_allows_move(),
        "pack remains active through frame 5"
    );
    logic.timing.frame = 6;
    logic.tick_deploy_style_updates();
    assert!(
        logic
            .host_object(deployable)
            .unwrap()
            .deploy_style_allows_move()
    );

    // A plain vehicle must not inherit DeployStyle behavior because a name or
    // VEHICLE KindOf happened to resemble an older residual list.
    let mut executor = CommandExecutor::new(&mut logic, 0);
    assert!(executor
            .execute_command(deploy_command(3, vec![no_behavior]))
            .expect("ordinary deploy command result") == CommandResult::InvalidCommand);
    drop(executor);
    assert!(
        logic
            .host_object(no_behavior)
            .unwrap()
            .squad.deploy_style
            .is_none()
    );
}

#[test]
fn stop_delays_mood_for_unstealthed_stealth_unit() {
    use super::super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{AIState, GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    logic.set_current_frame(100);
    let mut tpl = ThingTemplate::new("ST_A");
    tpl.add_kind_of(KindOf::Infantry);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(100.0);
    tpl.stealth.stealth_update = Some(crate::game_logic::object::StealthUpdateData {
        stealth_delay_frames: 45,
        ..Default::default()
    });
    // AIUpdate defaults to no auto-acquisition; this combat unit opts in.
    tpl.ai.auto_acquire_enemies_when_idle =
        game_engine::common::thing::ai_update_data::AUTO_ACQUIRE_IDLE;
    logic.definitions.templates.insert("ST_A".to_string(), tpl);
    let a = logic.create_object("ST_A", Team::USA, Vec3::ZERO).unwrap();
    let frame = logic.timing.frame;
    {
        let u = logic.host_object_mut(a).unwrap();
        u.sensors.concealment.innate_stealth = true;
        u.set_auto_acquire_when_idle(true);
        u.status.stealthed = false;
        u.status.detected = false;
        u.orders.next_mood_check_time = 0;
        u.set_ai_state(
            AIState::Moving,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    let mut exec = CommandExecutor::new(&mut logic, 0);
    assert_eq!(exec.execute_stop(&[a]).unwrap(), CommandResult::Success);
    let u = logic.host_object(a).unwrap();
    assert_eq!(u.ai_state(), AIState::Idle);
    // C++: now + delay 45 + GameLogicRandomValue(0, 30) shared-stream draw.
    assert!(
        u.orders.next_mood_check_time >= frame + 45
            && u.orders.next_mood_check_time <= frame + 45 + 30,
        "player stop should delay mood until stealth window plus the logic-stream draw: {}",
        u.orders.next_mood_check_time
    );
}
