#[test]
fn attack_team_reacquires_after_victim_dies() {
    // C++ AIGroup::groupAttackTeam → aiAttackTeam (AIGroup.cpp:2179-2193).
    use super::super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate, Weapon};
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
    for name in ["AT2_U", "AT2_E"] {
        let mut tpl = ThingTemplate::new(name);
        tpl.add_kind_of(KindOf::Vehicle);
        tpl.add_kind_of(KindOf::Selectable);
        tpl.add_kind_of(KindOf::Attackable);
        tpl.set_health(200.0);
        logic.definitions.templates.insert(name.to_string(), tpl);
    }
    let u = logic
        .create_object_for_player("AT2_U", 0, Vec3::ZERO)
        .unwrap();
    let near = logic
        .create_object_for_player("AT2_E", 1, Vec3::new(20.0, 0.0, 0.0))
        .unwrap();
    let far = logic
        .create_object_for_player("AT2_E", 1, Vec3::new(80.0, 0.0, 0.0))
        .unwrap();
    {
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
        assert!(exec.execute_attack_team(&[u], 0, 7) == CommandResult::Success);
    }
    assert_eq!(logic.host_object(u).unwrap().targeting.target, Some(near));
    assert_eq!(logic.host_object(u).unwrap().armament.firing.max_shots_to_fire, 7);
    logic.host_object_mut(near).unwrap().active_body_ledger.health.current = 0.0;
    logic.tick_attack_team_persist(&[u]);
    assert_eq!(
        logic.host_object(u).unwrap().targeting.target,
        Some(far),
        "attack-team must re-acquire the next living team member"
    );
}

#[test]
fn attack_squad_normal_victim_selection_uses_receiving_object_map_status() {
    use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate};
    use glam::Vec3;

    fn session(width: f32) -> (GameLogic, crate::game_logic::ObjectId, crate::game_logic::ObjectId, crate::game_logic::ObjectId) {
        let mut world = GameLogic::new();
        world.override_world_size(400.0, 400.0);
        world.add_player(Player::new(1, Team::USA, "SquadOwner", true));
        world.add_player(Player::new(2, Team::GLA, "SquadEnemy", false));
        for name in ["SquadSource", "SquadVictim"] {
            let mut template = ThingTemplate::new(name);
            template.add_kind_of(KindOf::Vehicle).add_kind_of(KindOf::Attackable).set_health(100.0);
            world.definitions.templates.insert(name.into(), template);
        }
        let source = world.create_object_for_player("SquadSource", 1, Vec3::new(90.0, 0.0, 50.0)).unwrap();
        let on_map = world.create_object_for_player("SquadVictim", 2, Vec3::new(75.0, 0.0, 50.0)).unwrap();
        let outside = world.create_object_for_player("SquadVictim", 2, Vec3::new(101.0, 0.0, 50.0)).unwrap();
        for id in [on_map, outside] {
            world.host_object_mut(id).unwrap().identity.team_instance_name = "ExactVictimSquad".into();
        }
        world.override_world_size(width, width);
        (world, source, on_map, outside)
    }

    let (first, source, on_map, outside) = session(200.0);
    let (second, source2, on_map2, outside2) = session(400.0);
    assert_eq!((source, on_map, outside), (source2, on_map2, outside2));
    assert_eq!(first.choose_attack_team_victim_with_policy(source, "ExactVictimSquad", false, true), Some(on_map));
    assert_eq!(second.choose_attack_team_victim_with_policy(source, "ExactVictimSquad", false, true), Some(outside));
}

#[test]
fn attack_team_sleep_ai_picks_no_victim() {
    use super::super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::host_strategy_center::HostAiAttitude;
    use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate, Weapon};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(1, Team::USA, "USA AI", false));
    for name in ["ATS_U", "ATS_E"] {
        let mut tpl = ThingTemplate::new(name);
        tpl.add_kind_of(KindOf::Vehicle);
        tpl.add_kind_of(KindOf::Selectable);
        tpl.add_kind_of(KindOf::Attackable);
        tpl.set_health(200.0);
        logic.definitions.templates.insert(name.to_string(), tpl);
    }
    let u = logic.create_object("ATS_U", Team::USA, Vec3::ZERO).unwrap();
    let _e = logic
        .create_object("ATS_E", Team::GLA, Vec3::new(20.0, 0.0, 0.0))
        .unwrap();
    {
        let o = logic.host_object_mut(u).unwrap();
        o.owner_player_id = Some(1);
        o.set_ai_attitude(HostAiAttitude::Sleep);
        crate::fixture_content::arm_slot_with_stats(
            o,
            0,
            Weapon {
                damage: 10.0,
                range: 200.0,
                ..Weapon::default()
            },
        );
    }
    assert_eq!(
        logic.choose_attack_team_victim(u, "teamGLA", false),
        None,
        "leftover choose_victim Sleep returns none"
    );
    {
        let mut exec = CommandExecutor::new(&mut logic, 1);
        assert!(
            exec.execute_attack_team(&[u], 0, -1) == CommandResult::Success);
    }
    assert_eq!(logic.host_object(u).unwrap().targeting.target,
        None,
        "Sleep AI must not acquire an attack-team victim"
    );
}

#[test]
fn attack_team_passive_ai_uses_last_attacker() {
    use super::super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::host_strategy_center::HostAiAttitude;
    use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate, Weapon};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(1, Team::USA, "USA AI", false));
    for name in ["ATP_U", "ATP_E"] {
        let mut tpl = ThingTemplate::new(name);
        tpl.add_kind_of(KindOf::Vehicle);
        tpl.add_kind_of(KindOf::Selectable);
        tpl.add_kind_of(KindOf::Attackable);
        tpl.set_health(200.0);
        logic.definitions.templates.insert(name.to_string(), tpl);
    }
    let u = logic.create_object("ATP_U", Team::USA, Vec3::ZERO).unwrap();
    let near = logic
        .create_object("ATP_E", Team::GLA, Vec3::new(15.0, 0.0, 0.0))
        .unwrap();
    let far = logic
        .create_object("ATP_E", Team::GLA, Vec3::new(80.0, 0.0, 0.0))
        .unwrap();
    {
        let o = logic.host_object_mut(u).unwrap();
        o.owner_player_id = Some(1);
        o.set_ai_attitude(HostAiAttitude::Passive);
        o.condition.damage.last_damage_source = Some(far);
        crate::fixture_content::arm_slot_with_stats(
            o,
            0,
            Weapon {
                damage: 10.0,
                range: 200.0,
                ..Weapon::default()
            },
        );
    }
    assert_eq!(
        logic.choose_attack_team_victim(u, "teamGLA", false),
        Some(far),
        "leftover choose_victim Passive uses last attacker, not nearest"
    );
    {
        let mut exec = CommandExecutor::new(&mut logic, 1);
        assert!(
            exec.execute_attack_team(&[u], 0, -1) == CommandResult::Success);
    }
    assert_eq!(logic.host_object(u).unwrap().targeting.target, Some(far));
    let _ = near;
}

#[test]
fn attack_team_persist_never_bleeds_into_same_faction_team() {
    // C++ retains the exact Team* in AIAttackSquadState. Killing the current
    // victim must not widen a named squad to every object of its faction.
    use crate::game_logic::{AIState, GameLogic, KindOf, Team, ThingTemplate, Weapon};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    for name in ["ATN_U", "ATN_E"] {
        let mut tpl = ThingTemplate::new(name);
        tpl.add_kind_of(KindOf::Vehicle);
        tpl.add_kind_of(KindOf::Selectable);
        tpl.add_kind_of(KindOf::Attackable);
        tpl.set_health(200.0);
        logic.definitions.templates.insert(name.to_string(), tpl);
    }
    let attacker = logic.create_object("ATN_U", Team::USA, Vec3::ZERO).unwrap();
    let first = logic
        .create_object("ATN_E", Team::GLA, Vec3::new(20.0, 0.0, 0.0))
        .unwrap();
    let outsider = logic
        .create_object("ATN_E", Team::GLA, Vec3::new(25.0, 0.0, 0.0))
        .unwrap();
    let replacement = logic
        .create_object("ATN_E", Team::GLA, Vec3::new(80.0, 0.0, 0.0))
        .unwrap();
    logic.host_object_mut(first).unwrap().identity.team_instance_name = "GLA_TargetSquad".into();
    logic
        .host_object_mut(replacement)
        .unwrap()
        .identity.team_instance_name = "GLA_TargetSquad".into();
    logic.host_object_mut(outsider).unwrap().identity.team_instance_name = "GLA_OtherSquad".into();
    let frame = logic.timing.frame;
    {
        let unit = logic.host_object_mut(attacker).unwrap();
        crate::fixture_content::arm_slot_with_stats(
            unit,
            0,
            Weapon {
                damage: 10.0,
                range: 200.0,
                ..Weapon::default()
            },
        );
        unit.targeting.target = Some(first);
        unit.set_ai_state(
            AIState::Attacking,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        unit.orders.attack_priority_set = Some("AIGroup.AttackTeam.GLA_TargetSquad".into());
        unit.set_auto_acquire_when_idle(true);
    }

    logic.host_object_mut(first).unwrap().active_body_ledger.health.current = 0.0;
    logic.tick_attack_team_persist(&[attacker]);

    let unit = logic.host_object(attacker).unwrap();
    assert_eq!(unit.targeting.target, Some(replacement));
    assert_ne!(unit.targeting.target, Some(outsider));
    assert_eq!(
        unit.orders.attack_priority_set.as_deref(),
        Some("AIGroup.AttackTeam.GLA_TargetSquad")
    );
}
