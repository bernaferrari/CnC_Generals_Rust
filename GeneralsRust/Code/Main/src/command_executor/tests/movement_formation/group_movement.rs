use super::*;

#[test]
fn exact_waypoint_path_sets_exact_flag_and_path() {
    use super::super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("EX_V");
    tpl.add_kind_of(KindOf::Vehicle);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(100.0);
    logic.definitions.templates.insert("EX_V".to_string(), tpl);
    let id = logic.create_object("EX_V", Team::USA, Vec3::ZERO).unwrap();
    let wps = vec![
        Vec3::new(10.0, 0.0, 0.0),
        Vec3::new(20.0, 0.0, 5.0),
        Vec3::new(40.0, 0.0, 0.0),
    ];
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(
            exec.execute_follow_waypoint_path(&[id], &wps, true, false).unwrap() == CommandResult::Success);
    }
    let u = logic.host_object(id).unwrap();
    assert!(u.motion.navigation.is_exact_path, "exact follow must stamp is_exact_path");
    assert!(
        u.movement.path.len() >= 2,
        "exact path keeps waypoints: {:?}",
        u.movement.path
    );
    // Intermediate point should be present (exact, not collapsed).
    let has_mid = u
        .movement
        .path
        .iter()
        .any(|p| (p.x - 20.0).abs() < 1.0 && (p.z - 5.0).abs() < 1.0);
    assert!(
        has_mid,
        "exact path retains mid waypoint {:?}",
        u.movement.path
    );
}

#[test]
fn group_speed_ignores_really_damaged_and_picks_leader() {
    use super::super::CommandExecutor;
    use generals_sim::object::BodyDamageType;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("GS_V");
    tpl.add_kind_of(KindOf::Vehicle);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(100.0);
    logic.definitions.templates.insert("GS_V".to_string(), tpl);
    let healthy = logic
        .create_object("GS_V", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let damaged = logic
        .create_object("GS_V", Team::USA, Vec3::new(30.0, 0.0, 0.0))
        .unwrap();
    let slow_healthy = logic
        .create_object("GS_V", Team::USA, Vec3::new(10.0, 0.0, 0.0))
        .unwrap();
    {
        let h = logic.host_object_mut(healthy).unwrap();
        h.movement.max_speed = 40.0;
        h.movement.max_speed_damaged = 20.0;
        assert_eq!(h.active_body_ledger.body_damage_state, BodyDamageType::Pristine);
    }
    {
        let d = logic.host_object_mut(damaged).unwrap();
        d.movement.max_speed = 40.0;
        d.movement.max_speed_damaged = 5.0;
        // C++ ActiveBody::internalChangeHealth updates the canonical damage
        // state. Refreshing presentation bits is not a health operation.
        d.internal_change_health(-90.0);
        assert_eq!(d.active_body_ledger.body_damage_state, BodyDamageType::ReallyDamaged);
    }
    {
        let s = logic.host_object_mut(slow_healthy).unwrap();
        s.movement.max_speed = 20.0;
        s.movement.max_speed_damaged = 10.0;
        assert_eq!(s.active_body_ledger.body_damage_state, BodyDamageType::Pristine);
        // SAME_CURRENTHEALTH does not recalculate C++ m_curDamageState.
        // A ratio-derived cache would wrongly exclude this healthy leader.
        s.set_body_max_health_with_mode(
            1000.0,
            crate::game_logic::object::MaxHealthChange::KeepCurrent,
        );
        assert_eq!(s.active_body_ledger.health.current, 100.0);
        assert_eq!(s.active_body_ledger.body_damage_state, BodyDamageType::Pristine);
    }
    let exec = CommandExecutor::new(&mut logic, 0);
    let spd = exec.group_speed(&[healthy, damaged, slow_healthy]);
    assert!(
        (spd - 20.0).abs() < 0.01,
        "group speed should be slowest healthy (20), not crippled 5; got {spd}"
    );
    let leader = exec
        .group_leader_id(&[healthy, damaged, slow_healthy])
        .expect("leader");
    assert_eq!(leader, slow_healthy);
}

#[test]
fn effective_max_speed_uses_damaged_locomotor() {
    use generals_sim::object::BodyDamageType;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("ES_V");
    tpl.add_kind_of(KindOf::Vehicle);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(100.0);
    logic.definitions.templates.insert("ES_V".to_string(), tpl);
    let id = logic.create_object("ES_V", Team::USA, Vec3::ZERO).unwrap();
    {
        let o = logic.host_object_mut(id).unwrap();
        o.movement.max_speed = 30.0;
        o.movement.max_speed_damaged = 12.0;

        assert_eq!(o.active_body_ledger.body_damage_state, BodyDamageType::Pristine);
        assert!((o.effective_max_speed() - 30.0).abs() < 0.01);
        o.internal_change_health(-90.0);
        assert_eq!(o.active_body_ledger.previous_health, 100.0);
        assert_eq!(o.active_body_ledger.health.current, 10.0);
        assert_eq!(o.active_body_ledger.body_damage_state, BodyDamageType::ReallyDamaged);
        assert!(
            (o.effective_max_speed() - 12.0).abs() < 0.01,
            "really damaged uses max_speed_damaged"
        );
    }
}

#[test]
fn group_all_ids_and_attitude() {
    use super::super::CommandExecutor;
    use crate::game_logic::host_strategy_center::HostAiAttitude;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("GID_V");
    tpl.add_kind_of(KindOf::Vehicle);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(100.0);
    logic.definitions.templates.insert("GID_V".to_string(), tpl);
    let a = logic.create_object("GID_V", Team::USA, Vec3::ZERO).unwrap();
    let b = logic
        .create_object("GID_V", Team::USA, Vec3::new(10.0, 0.0, 0.0))
        .unwrap();
    // Kill b
    logic.host_object_mut(b).unwrap().active_body_ledger.health.current = 0.0;
    let exec = CommandExecutor::new(&mut logic, 0);
    assert_eq!(exec.group_all_ids(&[a, b]), vec![a]);
    assert_eq!(exec.group_count(&[a, b]), 1);
    // C++ getAttitude always Passive.
    assert_eq!(exec.group_attitude(&[a]), HostAiAttitude::Passive);
}

#[test]
fn attack_move_sets_max_shots_and_path_flag() {
    use super::super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{AIState, GameLogic, KindOf, Team, ThingTemplate, Weapon};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("AM_V");
    tpl.add_kind_of(KindOf::Vehicle);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(200.0);
    logic.definitions.templates.insert("AM_V".to_string(), tpl);
    let id = logic.create_object("AM_V", Team::USA, Vec3::ZERO).unwrap();
    {
        let o = logic.host_object_mut(id).unwrap();
        crate::fixture_content::arm_slot_with_stats(
            o,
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
        assert!(
            exec.execute_attack_move(&[id], Vec3::new(200.0, 0.0, 0.0), 5).unwrap() == CommandResult::Success);
    }
    let u = logic.host_object(id).unwrap();
    assert_eq!(u.ai_state(), AIState::AttackMoving);
    assert!(!u.motion.navigation.is_attack_path);
    assert_eq!(u.armament.firing.max_shots_to_fire, 5);
    assert!(u.auto_acquire_when_idle());
}

#[test]
fn group_geometry_and_formation_move() {
    use super::super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("GG_V");
    tpl.add_kind_of(KindOf::Vehicle);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(200.0);
    logic.definitions.templates.insert("GG_V".to_string(), tpl);
    let a = logic
        .create_object("GG_V", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let b = logic
        .create_object("GG_V", Team::USA, Vec3::new(40.0, 0.0, 0.0))
        .unwrap();
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert_eq!(exec.group_count(&[a, b]), 2);
        let (min, max, center) = exec.group_min_max_and_center(&[a, b]).unwrap();
        assert!((center.x - 20.0).abs() < 0.1);
        assert!((max.x - min.x - 40.0).abs() < 0.1);
        assert!(exec.group_speed(&[a, b]) >= 0.0);
        assert!(
            exec.execute_create_formation(&[a, b]) == CommandResult::Success);
        // Keep both +/-20 formation offsets inside the map extent.
        let dest = Vec3::new(150.0, 0.0, 0.0);
        assert!(exec.compute_ground_path_should_group(&[a, b], dest));
        assert!(exec.execute_move_formation_to_position(&[a, b], dest).unwrap() == CommandResult::Success);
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
    assert!(
        (ga.x - gb.x).abs() > 20.0,
        "formation move keeps offset ga={ga:?} gb={gb:?}"
    );
}

#[test]
fn follow_path_alias_paths_units() {
    use super::super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("FP_V");
    tpl.add_kind_of(KindOf::Vehicle);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(100.0);
    logic.definitions.templates.insert("FP_V".to_string(), tpl);
    let id = logic.create_object("FP_V", Team::USA, Vec3::ZERO).unwrap();
    let path = vec![Vec3::new(10.0, 0.0, 0.0), Vec3::new(50.0, 0.0, 0.0)];
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(exec.execute_follow_path(&[id], &path)
                .expect("follow path command") == CommandResult::Success);
    }
    let u = logic.host_object(id).unwrap();
    assert!(!u.movement.path.is_empty() || u.movement.target_position.is_some());
}

#[test]
fn group_ownership_filter_and_center() {
    use super::super::CommandExecutor;
    use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    logic.add_player(Player::new(1, Team::GLA, "GLA", false));
    for (name, team) in [("OF_U", Team::USA), ("OF_E", Team::GLA)] {
        let mut tpl = ThingTemplate::new(name);
        tpl.add_kind_of(KindOf::Vehicle);
        tpl.add_kind_of(KindOf::Selectable);
        tpl.set_health(100.0);
        logic.definitions.templates.insert(name.to_string(), tpl);
        let _ = team;
    }
    let u = logic
        .create_object("OF_U", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let e = logic
        .create_object("OF_E", Team::GLA, Vec3::new(40.0, 0.0, 0.0))
        .unwrap();
    let exec = CommandExecutor::new(&mut logic, 0);
    assert!(exec.is_member(&[u, e], u));
    assert!(!exec.is_member(&[u], e));
    assert!(exec.contains_any_objects_not_owned_by_player(&[u, e], 0));
    let (kept, empty) = exec.remove_any_objects_not_owned_by_player(&[u, e], 0);
    assert_eq!(kept, vec![u]);
    assert!(!empty);
    let c = exec.group_center(&[u, e]).unwrap();
    assert!((c.x - 20.0).abs() < 0.1, "center x={}", c.x);
}

#[test]
fn special_power_at_location_wrapper() {
    use super::super::CommandExecutor;
    use crate::command_system::{CommandResult, SpecialPowerType};
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    // SpySatellite residual inits the process-global shroud grid; drop it so
    // later tests see the fail-open uninitialized-grid path.
    let _shroud_isolation = crate::fow_rendering::shroud_test_isolation_lock();
    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("SP_L");
    tpl.add_kind_of(KindOf::Structure);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(500.0);
    logic.definitions.templates.insert("SP_L".to_string(), tpl);
    let id = logic.create_object("SP_L", Team::USA, Vec3::ZERO).unwrap();
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        // May succeed or invalid depending on power readiness residual — must not panic.
        let _ = exec.execute_special_power_at_location(
            &[id],
            &SpecialPowerType::SpySatellite,
            Vec3::new(100.0, 0.0, 50.0),
        );
        let _ = exec.execute_special_power_at_object(&[id], &SpecialPowerType::SpySatellite, id);
    }
}

#[test]
fn guard_area_stamps_radius() {
    use super::super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, GuardMode, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("GA_V");
    tpl.add_kind_of(KindOf::Vehicle);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(200.0);
    logic.definitions.templates.insert("GA_V".to_string(), tpl);
    let id = logic.create_object("GA_V", Team::USA, Vec3::ZERO).unwrap();
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(
            exec.execute_guard_area(
                &[id],
                Vec3::new(30.0, 0.0, 0.0),
                150.0,
                GuardMode::Normal,
                None
            ) == CommandResult::Success);
    }
    let u = logic.host_object(id).unwrap();
    assert!((u.orders.guard_radius - 150.0).abs() < 0.1, "r={}", u.orders.guard_radius);
}

#[test]
fn group_idle_busy_dead_queries() {
    use super::super::CommandExecutor;
    use crate::game_logic::{AIState, GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("GQ_V");
    tpl.add_kind_of(KindOf::Vehicle);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(100.0);
    logic.definitions.templates.insert("GQ_V".to_string(), tpl);
    let a = logic.create_object("GQ_V", Team::USA, Vec3::ZERO).unwrap();
    let b = logic
        .create_object("GQ_V", Team::USA, Vec3::new(10.0, 0.0, 0.0))
        .unwrap();
    {
        let exec = CommandExecutor::new(&mut logic, 0);
        assert!(exec.group_is_idle(&[a, b]));
        assert!(!exec.group_is_busy(&[a, b]));
        assert!(!exec.group_is_ai_dead(&[a, b]));
    }
    let frame = logic.timing.frame;
    logic.host_object_mut(a).unwrap().set_ai_state(
        AIState::Moving,
        frame,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    {
        let exec = CommandExecutor::new(&mut logic, 0);
        assert!(!exec.group_is_idle(&[a, b]));
        // busy requires ALL living busy
        assert!(!exec.group_is_busy(&[a, b]));
    }
    logic.host_object_mut(b).unwrap().set_ai_state(
        AIState::Moving,
        frame,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    {
        let exec = CommandExecutor::new(&mut logic, 0);
        assert!(exec.group_is_busy(&[a, b]));
    }
    logic.host_object_mut(a).unwrap().active_body_ledger.health.current = 0.0;
    logic.host_object_mut(b).unwrap().active_body_ledger.health.current = 0.0;
    // mark dead properly if needed
    for id in [a, b] {
        if let Some(o) = logic.host_object_mut(id) {
            o.status.destroyed = true;
        }
    }
    {
        let exec = CommandExecutor::new(&mut logic, 0);
        assert!(exec.group_is_ai_dead(&[a, b]));
    }
}

#[test]
fn attack_follow_waypoint_uses_move_path_until_combat_acquisition() {
    use super::super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{AIState, GameLogic, KindOf, Team, ThingTemplate, Weapon};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("AF_V");
    tpl.add_kind_of(KindOf::Vehicle);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.add_kind_of(KindOf::Attackable);
    tpl.set_health(200.0);
    logic.definitions.templates.insert("AF_V".to_string(), tpl);
    let id = logic.create_object("AF_V", Team::USA, Vec3::ZERO).unwrap();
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
    let wps = vec![Vec3::new(20.0, 0.0, 0.0), Vec3::new(60.0, 0.0, 0.0)];
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(exec.execute_attack_follow_waypoint_path(&[id], &wps, true, false).unwrap() == CommandResult::Success);
    }
    let u = logic.host_object(id).unwrap();
    // AIStates.cpp:4402-4407 enters ordinary FollowWaypointPath; its
    // AIUpdate::requestPath clears m_isAttackPath (AIUpdate.cpp:472).
    // Combat acquisition later requests a victim-specific attack path.
    assert!(
        !u.motion.navigation.is_attack_path,
        "following is not a victim-specific attack path"
    );
    assert_eq!(u.ai_state(), AIState::AttackMoving);
    assert!(
        !u.movement.path.is_empty(),
        "attack-follow installs a route"
    );
    assert_eq!(u.motion.navigation.attack_move_retry_count, 5);
    assert_eq!(u.motion.navigation.attack_move_sleep_until, 0);
}
