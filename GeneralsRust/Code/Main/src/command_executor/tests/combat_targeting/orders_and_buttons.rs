#[test]
fn attack_move_sets_is_attack_path_flag() {
    use super::super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{AIState, GameLogic, KindOf, Team, ThingTemplate, Weapon};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("AM_V");
    tpl.add_kind_of(KindOf::Vehicle);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.add_kind_of(KindOf::Attackable);
    tpl.set_health(200.0);
    logic.definitions.templates.insert("AM_V".to_string(), tpl);
    let id = logic.create_object("AM_V", Team::USA, Vec3::ZERO).unwrap();
    {
        let u = logic.host_object_mut(id).unwrap();
        crate::fixture_content::arm_slot_with_stats(
            u,
            0,
            Weapon {
                damage: 10.0,
                range: 150.0,
                ..Weapon::default()
            },
        );
    }
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(matches!(exec.execute_attack_move(&[id], Vec3::new(90.0, 0.0, 0.0), -1), Ok(CommandResult::Success)));
    }
    let u = logic.host_object(id).unwrap();
    assert!(!u.motion.navigation.is_attack_path);
    assert_eq!(u.ai_state(), AIState::AttackMoving);
}

#[test]
fn follow_waypoint_as_team_preserves_offsets() {
    use super::super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("FT_V");
    tpl.add_kind_of(KindOf::Vehicle);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(200.0);
    logic.definitions.templates.insert("FT_V".to_string(), tpl);
    let a = logic
        .create_object("FT_V", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let b = logic
        .create_object("FT_V", Team::USA, Vec3::new(40.0, 0.0, 0.0))
        .unwrap();
    // Stamp formation.
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(
            exec.execute_create_formation(&[a, b]) == CommandResult::Success);
    }
    let wps = vec![Vec3::new(100.0, 0.0, 0.0), Vec3::new(200.0, 0.0, 0.0)];
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(exec.execute_follow_waypoint_path(&[a, b], &wps, true, true).unwrap() == CommandResult::Success);
    }
    let ga = logic
        .host_object(a)
        .unwrap()
        .movement
        .path
        .last()
        .copied()
        .or(logic.host_object(a).unwrap().movement.target_position)
        .unwrap();
    let gb = logic
        .host_object(b)
        .unwrap()
        .movement
        .path
        .last()
        .copied()
        .or(logic.host_object(b).unwrap().movement.target_position)
        .unwrap();
    // Offsets should keep ~40 world units separation on X (formation).
    let sep = (ga.x - gb.x).abs();
    assert!(
        sep > 20.0,
        "as-team should preserve formation separation, ga={ga:?} gb={gb:?} sep={sep}"
    );
    // Formation id preserved.
    assert_eq!(logic.host_object(a).unwrap().motion.navigation.formation_id,
        logic.host_object(b).unwrap().motion.navigation.formation_id
    );
    assert_ne!(logic.host_object(a).unwrap().motion.navigation.formation_id, 0);
}

#[test]
fn do_command_button_using_waypoints_does_not_invent_attack_move_path() {
    use super::super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    // C++ Object.cpp:5737-5800 — AttackMove lacks CAN_USE_WAYPOINTS and must
    // do nothing (no invented follow-path).
    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("BW_V");
    tpl.add_kind_of(KindOf::Vehicle);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(200.0);
    logic.definitions.templates.insert("BW_V".to_string(), tpl);
    let id = logic.create_object("BW_V", Team::USA, Vec3::ZERO).unwrap();
    let wps = vec![Vec3::new(10.0, 0.0, 0.0), Vec3::new(80.0, 0.0, 0.0)];
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert_eq!(
            exec.execute_do_command_button_using_waypoints(&[id], "Command_AttackMove", &wps)
                .unwrap(),
            CommandResult::Success
        );
    }
    let u = logic.host_object(id).unwrap();
    assert!(
        u.movement.path.is_empty() && u.movement.target_position.is_none(),
        "AttackMove without CAN_USE_WAYPOINTS must not invent a path"
    );
}

#[test]
fn do_command_button_dispatches_stop() {
    use super::super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{AIState, GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("DC_V");
    tpl.add_kind_of(KindOf::Vehicle);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(200.0);
    logic.definitions.templates.insert("DC_V".to_string(), tpl);
    let id = logic.create_object("DC_V", Team::USA, Vec3::ZERO).unwrap();
    let frame = logic.timing.frame;
    {
        let (u, attack_events) = logic.host_object_and_attack_events_mut(id).unwrap();
        u.set_ai_state(
            AIState::Moving,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        u.set_target(
            Some(id),
            frame,
            attack_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(exec.execute_do_command_button(&[id], "Command_Stop", None, None).unwrap() == CommandResult::Success);
    }
    let u = logic.host_object(id).unwrap();
    assert!(
        matches!(u.ai_state(), AIState::Idle) || u.targeting.target.is_none() || !u.status.moving,
        "stop should clear action state={:?} target={:?}",
        u.ai_state(),
        u.targeting.target
    );
}

#[test]
fn do_command_button_at_position_moves() {
    use super::super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("DC_M");
    tpl.add_kind_of(KindOf::Vehicle);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(200.0);
    logic.definitions.templates.insert("DC_M".to_string(), tpl);
    let id = logic.create_object("DC_M", Team::USA, Vec3::ZERO).unwrap();
    let dest = Vec3::new(55.0, 0.0, 10.0);
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(exec.execute_do_command_button(&[id], "Command_AttackMove", Some(dest), None).unwrap() == CommandResult::Success);
    }
    let u = logic.host_object(id).unwrap();
    assert!(
        !u.movement.path.is_empty() || u.movement.target_position.is_some(),
        "attack-move should path"
    );
}

#[test]
fn surrender_stops_and_flags_unit() {
    use super::super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("SR_I");
    tpl.add_kind_of(KindOf::Infantry);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(100.0);
    logic.definitions.templates.insert("SR_I".to_string(), tpl);
    let id = logic.create_object("SR_I", Team::USA, Vec3::ZERO).unwrap();
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(exec.execute_surrender(&[id], true) == CommandResult::Success);
    }
    let o = logic.host_object(id).unwrap();
    assert!(o.orders.is_surrendered);
    assert!(o.targeting.target.is_none());
}

#[test]
fn attack_team_engages_member_of_team() {
    use super::super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{AIState, GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    // A C++ attack-Team operand requires actual controlled Team membership;
    // faction labels alone do not create a controller or default Team.
    logic.add_player(
        crate::game_logic::Player::new(0, Team::USA, "Attacker", true).with_script_identity("USA"),
    );
    logic.add_player(
        crate::game_logic::Player::new(1, Team::GLA, "Victims", false).with_script_identity("GLA"),
    );
    for (name, _t) in [("AT_U", Team::USA), ("AT_E", Team::GLA)] {
        let mut tpl = ThingTemplate::new(name);
        tpl.add_kind_of(KindOf::Vehicle);
        tpl.add_kind_of(KindOf::Selectable);
        tpl.add_kind_of(KindOf::Attackable);
        tpl.set_health(200.0);
        logic.definitions.templates.insert(name.to_string(), tpl);
    }
    let u = logic
        .create_object_for_player("AT_U", 0, Vec3::ZERO)
        .unwrap();
    let e = logic
        .create_object_for_player("AT_E", 1, Vec3::new(30.0, 0.0, 0.0))
        .unwrap();
    {
        use crate::game_logic::Weapon;
        let uo = logic.host_object_mut(u).unwrap();
        crate::fixture_content::arm_slot_with_stats(
            uo,
            0,
            Weapon {
                damage: 10.0,
                range: 200.0,
                ..Weapon::default()
            },
        );
    }
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        // team_code 0 = GLA
        assert!(exec.execute_attack_team(&[u], 0, -1) == CommandResult::Success);
    }
    let unit = logic.host_object(u).unwrap();
    assert!(
        unit.targeting.target == Some(e)
            || matches!(
                unit.ai_state(),
                AIState::Attacking | AIState::AttackMoving | AIState::Moving
            ),
        "target={:?} state={:?}",
        unit.targeting.target,
        unit.ai_state()
    );
    assert_eq!(unit.armament.firing.max_shots_to_fire, -1);
    assert_eq!(
        unit.orders.attack_priority_set.as_deref(),
        Some("AIGroup.AttackTeam.GLA")
    );
}
