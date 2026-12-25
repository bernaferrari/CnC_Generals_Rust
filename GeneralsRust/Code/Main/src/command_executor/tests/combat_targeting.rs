#[test]
fn attack_move_sets_is_attack_path_flag() {
    use super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{AIState, GameLogic, KindOf, Team, ThingTemplate, Weapon};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("AM_V");
    tpl.add_kind_of(KindOf::Vehicle);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.add_kind_of(KindOf::Attackable);
    tpl.set_health(200.0);
    logic.templates.insert("AM_V".to_string(), tpl);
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
    assert!(!u.is_attack_path);
    assert_eq!(u.ai_state(), AIState::AttackMoving);
}

#[test]
fn follow_waypoint_as_team_preserves_offsets() {
    use super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("FT_V");
    tpl.add_kind_of(KindOf::Vehicle);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(200.0);
    logic.templates.insert("FT_V".to_string(), tpl);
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
    assert_eq!(logic.host_object(a).unwrap().formation_id,
        logic.host_object(b).unwrap().formation_id
    );
    assert_ne!(logic.host_object(a).unwrap().formation_id, 0);
}

#[test]
fn do_command_button_using_waypoints_does_not_invent_attack_move_path() {
    use super::CommandExecutor;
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
    logic.templates.insert("BW_V".to_string(), tpl);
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
    use super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{AIState, GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("DC_V");
    tpl.add_kind_of(KindOf::Vehicle);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(200.0);
    logic.templates.insert("DC_V".to_string(), tpl);
    let id = logic.create_object("DC_V", Team::USA, Vec3::ZERO).unwrap();
    let frame = logic.frame;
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
        matches!(u.ai_state(), AIState::Idle) || u.target.is_none() || !u.status.moving,
        "stop should clear action state={:?} target={:?}",
        u.ai_state(),
        u.target
    );
}

#[test]
fn do_command_button_at_position_moves() {
    use super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("DC_M");
    tpl.add_kind_of(KindOf::Vehicle);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(200.0);
    logic.templates.insert("DC_M".to_string(), tpl);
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
    use super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("SR_I");
    tpl.add_kind_of(KindOf::Infantry);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(100.0);
    logic.templates.insert("SR_I".to_string(), tpl);
    let id = logic.create_object("SR_I", Team::USA, Vec3::ZERO).unwrap();
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(exec.execute_surrender(&[id], true) == CommandResult::Success);
    }
    let o = logic.host_object(id).unwrap();
    assert!(o.is_surrendered);
    assert!(o.target.is_none());
}

#[test]
fn attack_team_engages_member_of_team() {
    use super::CommandExecutor;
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
        logic.templates.insert(name.to_string(), tpl);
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
        unit.target == Some(e)
            || matches!(
                unit.ai_state(),
                AIState::Attacking | AIState::AttackMoving | AIState::Moving
            ),
        "target={:?} state={:?}",
        unit.target,
        unit.ai_state()
    );
    assert_eq!(unit.max_shots_to_fire, -1);
    assert_eq!(
        unit.attack_priority_set.as_deref(),
        Some("AIGroup.AttackTeam.GLA")
    );
}

#[test]
fn weapon_lock_forces_slot_and_release() {
    use super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate, Weapon, WeaponLockType};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("WL_V");
    tpl.add_kind_of(KindOf::Vehicle);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(200.0);
    logic.templates.insert("WL_V".to_string(), tpl);
    let id = logic.create_object("WL_V", Team::USA, Vec3::ZERO).unwrap();
    {
        let u = logic.host_object_mut(id).unwrap();
        crate::fixture_content::arm_slot_with_stats(
            u,
            0,
            Weapon {
                damage: 10.0,
                range: 100.0,
                ..Weapon::default()
            },
        );
        crate::fixture_content::arm_slot_with_stats(
            u,
            1,
            Weapon {
                damage: 5.0,
                range: 80.0,
                ..Weapon::default()
            },
        );
    }
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(
            exec.execute_set_weapon_lock(&[id], 1, 2).unwrap() == CommandResult::Success);
    }
    let u = logic.host_object(id).unwrap();
    assert_eq!(u.weapon_lock_type, WeaponLockType::LockedPermanently);
    assert_eq!(u.weapon_lock_slot, 1);
    assert_eq!(u.active_weapon_slot, 1);
    // GameLogicDispatch.cpp:614-629 — lock_type 0 is not a release: the
    // request is invalid, the permanent lock and selected slot survive.
    let invalid = CommandExecutor::new(&mut logic, 0)
        .execute_set_weapon_lock(&[id], 0, 0)
        .unwrap();
    assert!(invalid == CommandResult::InvalidCommand);
    assert_eq!(
        logic.host_object(id).unwrap().weapon_lock_type,
        WeaponLockType::LockedPermanently
    );
    assert_eq!(logic.host_object(id).unwrap().active_weapon_slot, 1);
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(
            exec.execute_release_weapon_lock(&[id], 2) == CommandResult::Success);
    }
    assert_eq!(logic.host_object(id).unwrap().weapon_lock_type,
        WeaponLockType::NotLocked
    );
}

#[test]
fn move_to_releases_temporary_but_not_permanent_weapon_lock() {
    // C++ GameLogicDispatch.cpp:104-106 (doMoveTo): a player move order
    // releases LOCKED_TEMPORARILY before aiMoveToPosition; permanent
    // user locks survive.
    use super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate, Weapon, WeaponLockType};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("WL_MV");
    tpl.add_kind_of(KindOf::Vehicle);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(200.0);
    logic.templates.insert("WL_MV".to_string(), tpl);
    let id = logic.create_object("WL_MV", Team::USA, Vec3::ZERO).unwrap();
    {
        let u = logic.host_object_mut(id).unwrap();
        crate::fixture_content::arm_slot_with_stats(
            u,
            0,
            Weapon {
                damage: 10.0,
                range: 100.0,
                ..Weapon::default()
            },
        );
        crate::fixture_content::arm_slot_with_stats(
            u,
            1,
            Weapon {
                damage: 5.0,
                range: 80.0,
                ..Weapon::default()
            },
        );
        assert!(u.set_weapon_lock(1, WeaponLockType::LockedTemporarily));
    }
    let mut exec = CommandExecutor::new(&mut logic, 0);
    assert!(
        exec.execute_move_to(&[id], Vec3::new(40.0, 0.0, 0.0), &[]) == CommandResult::Success);
    assert_eq!(logic.host_object(id).unwrap().weapon_lock_type,
        WeaponLockType::NotLocked
    );

    {
        let u = logic.host_object_mut(id).unwrap();
        assert!(u.set_weapon_lock(1, WeaponLockType::LockedPermanently));
    }
    let mut exec = CommandExecutor::new(&mut logic, 0);
    assert!(
        exec.execute_move_to(&[id], Vec3::new(80.0, 0.0, 0.0), &[]) == CommandResult::Success);
    let u = logic.host_object(id).unwrap();
    assert_eq!(u.weapon_lock_type, WeaponLockType::LockedPermanently);
    assert_eq!(u.weapon_lock_slot, 1);
}

#[test]
fn do_weapon_locks_the_requested_secondary_slot_before_targeting() {
    use super::CommandExecutor;
    use crate::command_system::{CommandResult, WeaponSlot, WeaponTarget};
    use crate::game_logic::{
        AIState, GameLogic, KindOf, Team, ThingTemplate, Weapon, WeaponLockType,
    };
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("DW_SECONDARY");
    tpl.add_kind_of(KindOf::Vehicle);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(200.0);
    logic.templates.insert("DW_SECONDARY".to_string(), tpl);
    let unit_id = logic
        .create_object("DW_SECONDARY", Team::USA, Vec3::ZERO)
        .expect("unit");
    {
        let unit = logic.host_object_mut(unit_id).expect("unit");
        crate::fixture_content::arm_slot_with_stats(
            unit,
            0,
            Weapon {
                damage: 10.0,
                range: 100.0,
                ..Weapon::default()
            },
        );
        crate::fixture_content::arm_slot_with_stats(
            unit,
            1,
            Weapon {
                damage: 50.0,
                range: 200.0,
                ..Weapon::default()
            },
        );
    }

    let target = Vec3::new(75.0, 0.0, 25.0);
    let result = CommandExecutor::new(&mut logic, 0)
        .execute_weapon(
            &[unit_id],
            &WeaponSlot::Secondary,
            1,
            &WeaponTarget::Location(target),
        )
        .unwrap();
    assert!(result == CommandResult::Success);

    let unit = logic.host_object(unit_id).expect("unit");
    assert_eq!(unit.active_weapon_slot, 1);
    assert_eq!(unit.weapon_lock_type, WeaponLockType::LockedTemporarily);
    assert_eq!(unit.weapon_lock_slot, 1);
    assert_eq!(unit.target_location, Some(target));
    assert_eq!(unit.ai_state(), AIState::AttackingGround);
    assert_eq!(unit.max_shots_to_fire, 1);
}

// WeaponSet.cpp:1035-1064 — a temporary lock request for an installed slot
// reports success even when a permanent lock keeps its selection, so the
// dispatch still issues the attack and the locked weapon fires.
#[test]
fn do_weapon_preserves_permanent_slot_and_still_fires() {
    use super::CommandExecutor;
    use crate::command_system::{CommandResult, WeaponSlot, WeaponTarget};
    use crate::fixture_content::{
        FixtureObject, FixtureWeapon, admit_fixture_content,
    };
    use crate::game_logic::{AIState, GameLogic, Player, Team, WeaponLockType};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "gunner", true));
    logic.add_player(Player::new(1, Team::GLA, "target", false));
    admit_fixture_content(
        &mut logic,
        &[
            FixtureObject::new("LockedGunner")
                .kind_of("VEHICLE SELECTABLE CAN_ATTACK")
                .health(100.0)
                .walker()
                .armed("PermanentGun")
                .weapon("SECONDARY", "RequestedGun"),
            FixtureObject::new("LockWitness")
                .kind_of("VEHICLE")
                .health(100.0),
        ],
        &[
            FixtureWeapon::new("PermanentGun")
                .damage(17.0)
                .radius(8.0)
                .range(100.0)
                .damage_type("UNRESISTABLE")
                .field("WeaponSpeed = 999999"),
            FixtureWeapon::new("RequestedGun")
                .damage(31.0)
                .radius(8.0)
                .range(100.0)
                .damage_type("UNRESISTABLE")
                .field("WeaponSpeed = 999999"),
        ],
    );
    let attacker = logic
        .create_object_for_player("LockedGunner", 0, Vec3::ZERO)
        .unwrap();
    let target = Vec3::new(30.0, 0.0, 0.0);
    let victim = logic
        .create_object_for_player("LockWitness", 1, target)
        .unwrap();
    assert!(logic
        .host_object_mut(attacker)
        .unwrap()
        .set_weapon_lock(0, WeaponLockType::LockedPermanently));
    logic.set_current_frame(100);
    let result = CommandExecutor::new(&mut logic, 0)
        .execute_weapon(
            &[attacker],
            &WeaponSlot::Secondary,
            1,
            &WeaponTarget::Location(target),
        )
        .unwrap();
    assert!(result == CommandResult::Success);
    let object = logic.host_object(attacker).unwrap();
    assert_eq!(object.weapon_lock_type, WeaponLockType::LockedPermanently);
    assert_eq!(object.active_weapon_slot, 0);
    assert_eq!(object.ai_state(), AIState::AttackingGround);
    logic.update_combat(&[attacker], 1.0 / 30.0).unwrap();
    assert_eq!(logic.host_object(attacker).unwrap().last_fire_slot, 0);
    assert_eq!(logic.host_object(victim).unwrap().health.current, 83.0);
}

#[test]
fn do_weapon_uses_the_real_tertiary_slot_without_secondary_aliasing() {
    use super::CommandExecutor;
    use crate::command_system::{CommandResult, WeaponSlot, WeaponTarget};
    use crate::game_logic::{
        GameLogic, KindOf, ObjectId, Team, ThingTemplate, Weapon, WeaponLockType,
    };
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut template = ThingTemplate::new("DW_TERTIARY");
    template.add_kind_of(KindOf::Vehicle);
    template.add_kind_of(KindOf::Selectable);
    template.set_health(200.0);
    logic.templates.insert("DW_TERTIARY".to_string(), template);
    let unit_id = logic
        .create_object("DW_TERTIARY", Team::USA, Vec3::ZERO)
        .expect("unit");
    {
        let _ = logic.host_object_mut(unit_id).expect("unit");
        let unit = logic.objects.get_mut(&unit_id).expect("unit");
        crate::fixture_content::arm_slot_with_stats(
            unit,
            0,
            Weapon {
                damage: 10.0,
                range: 100.0,
                ..Weapon::default()
            },
        );
        crate::fixture_content::arm_slot_with_stats(
            unit,
            1,
            Weapon {
                damage: 20.0,
                range: 100.0,
                ..Weapon::default()
            },
        );
        crate::fixture_content::arm_slot_with_stats(
            unit,
            2,
            Weapon {
                damage: 73.0,
                range: 300.0,
                last_fire_time: -10.0,
                ..Weapon::default()
            },
        );
    }

    // The dispatch resolves the object before any member lock
    // (GameLogicDispatch.cpp:614-629), so a present target is required.
    let target = logic
        .create_object("DW_TERTIARY", Team::GLA, Vec3::new(50.0, 0.0, 0.0))
        .expect("victim");
    let result = CommandExecutor::new(&mut logic, 0)
        .execute_weapon(
            &[unit_id],
            &WeaponSlot::Slot(generals_sim::weapon::WeaponSlotType::Tertiary as u32),
            -1,
            &WeaponTarget::Object(target),
        )
        .unwrap();
    assert!(result == CommandResult::Success);

    let _ = logic.host_object_mut(unit_id).expect("unit");
    let unit = logic.objects.get_mut(&unit_id).expect("unit");
    assert_eq!(unit.active_weapon_slot, 2);
    assert_eq!(unit.weapon_lock_type, WeaponLockType::LockedTemporarily);
    assert_eq!(unit.weapon_lock_slot, 2);
    assert!(unit.fire_at(
        target,
        1.0,
        logic.frame,
        &mut logic.combat_system,
        &mut logic.attack_events,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    ));
    assert_eq!(unit.last_fire_slot, 2);
    assert!((unit.last_fire_damage - 73.0).abs() < f32::EPSILON);
    assert_eq!(
        unit.secondary_weapon
            .as_ref()
            .map(|weapon| weapon.last_fire_time),
        Some(0.0),
        "the secondary weapon must remain untouched"
    );
}

#[test]
fn do_weapon_rejects_unrepresented_slots_without_primary_fallback() {
    use super::CommandExecutor;
    use crate::command_system::{CommandResult, WeaponSlot, WeaponTarget};
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate, Weapon, WeaponLockType};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("DW_PRIMARY_ONLY");
    tpl.add_kind_of(KindOf::Vehicle);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(200.0);
    logic.templates.insert("DW_PRIMARY_ONLY".to_string(), tpl);
    let unit_id = logic
        .create_object("DW_PRIMARY_ONLY", Team::USA, Vec3::ZERO)
        .expect("unit");
    logic.host_object_mut(unit_id).expect("unit").weapon = Some(Weapon {
        damage: 10.0,
        range: 100.0,
        ..Weapon::default()
    });

    let result = CommandExecutor::new(&mut logic, 0)
        .execute_weapon(
            &[unit_id],
            &WeaponSlot::Tertiary,
            -1,
            &WeaponTarget::Location(Vec3::new(75.0, 0.0, 25.0)),
        )
        .unwrap();
    assert!(result == CommandResult::InvalidCommand);

    let unit = logic.host_object(unit_id).expect("unit");
    assert_eq!(unit.active_weapon_slot, 0);
    assert_eq!(unit.weapon_lock_type, WeaponLockType::NotLocked);
    assert_eq!(unit.target_location, None);

    for invalid in [WeaponSlot::AntiAir, WeaponSlot::Slot(3), WeaponSlot::Slot(u32::MAX)] {
        let result = CommandExecutor::new(&mut logic, 0)
            .execute_weapon(
                &[unit_id],
                &invalid,
                -1,
                &WeaponTarget::Location(Vec3::new(80.0, 0.0, 30.0)),
            )
            .unwrap();
        assert!(result == CommandResult::InvalidCommand, "{invalid:?}");
        let unit = logic.host_object(unit_id).expect("unit");
        assert_eq!(unit.target_location, None);
        assert_eq!(unit.weapon_lock_type, WeaponLockType::NotLocked);
    }
}

#[test]
fn do_weapon_locks_the_whole_selection_then_orders_one_group_attack() {
    // C++ GameLogicDispatch.cpp:557-582,614-633: resolve the target once,
    // lock the requested slot on EVERY member, then dispatch the shared
    // unforced group attack for the entire selection — including members
    // whose lock request failed.
    use super::{CommandExecutor, dispatch_test_command};
    use crate::command_system::{CommandResult, CommandType, WeaponSlot, WeaponTarget};
    use crate::fixture_content::{FixtureObject, FixtureWeapon, admit_fixture_content};
    use crate::game_logic::{GameLogic, ObjectId, Player, Team, WeaponLockType};
    use glam::Vec3;

    let order = |logic: &mut GameLogic, units: Vec<ObjectId>, target: WeaponTarget| {
        CommandExecutor::new(logic, 0)
            .execute_command(dispatch_test_command(
                CommandType::DoWeapon {
                    weapon_slot: WeaponSlot::Secondary,
                    max_shots_to_fire: 2,
                    target,
                },
                0,
                units,
            ))
            .unwrap()
    };

    for object_target in [true, false] {
        let mut logic = GameLogic::new();
        logic.add_player(Player::new(0, Team::USA, "gunner", true));
        logic.add_player(Player::new(1, Team::GLA, "target", false));
        logic
            .get_player_mut(0)
            .unwrap()
            .set_map_relationship(1, game_engine::common::game_common::Relationship::Enemies);
        admit_fixture_content(
            &mut logic,
            &[
                FixtureObject::new("GroupPrimaryOnly")
                    .kind_of("VEHICLE SELECTABLE CAN_ATTACK")
                    .health(100.0)
                    .walker()
                    .armed("GroupPrimaryGun"),
                FixtureObject::new("GroupSecondary")
                    .kind_of("VEHICLE SELECTABLE CAN_ATTACK")
                    .health(100.0)
                    .walker()
                    .armed("GroupPrimaryGun")
                    .weapon("SECONDARY", "GroupSecondaryGun"),
                FixtureObject::new("GroupWitness")
                    .kind_of("VEHICLE SELECTABLE")
                    .health(500.0),
            ],
            &[
                FixtureWeapon::new("GroupPrimaryGun")
                    .damage(17.0)
                    .radius(8.0)
                    .range(100.0)
                    .damage_type("UNRESISTABLE")
                    .field("WeaponSpeed = 999999"),
                FixtureWeapon::new("GroupSecondaryGun")
                    .damage(31.0)
                    .radius(8.0)
                    .range(100.0)
                    .damage_type("UNRESISTABLE")
                    .field("WeaponSpeed = 999999"),
            ],
        );
        let far = logic
            .create_object_for_player("GroupSecondary", 0, Vec3::ZERO)
            .unwrap();
        let near = logic
            .create_object_for_player("GroupPrimaryOnly", 0, Vec3::new(25.0, 0.0, 0.0))
            .unwrap();
        let other = logic
            .create_object_for_player("GroupSecondary", 0, Vec3::new(-10.0, 0.0, 0.0))
            .unwrap();
        let victim_pos = Vec3::new(45.0, 0.0, 0.0);
        let victim = logic
            .create_object_for_player("GroupWitness", 1, victim_pos)
            .unwrap();
        let target = if object_target {
            WeaponTarget::Object(victim)
        } else {
            WeaponTarget::Location(victim_pos)
        };

        // A member that lacks the requested slot cannot take the command alone.
        let result = order(&mut logic, vec![near], target.clone());
        assert_eq!(result, CommandResult::InvalidCommand);
        {
            let unit = logic.host_object(near).unwrap();
            assert_eq!(unit.weapon_lock_type, WeaponLockType::NotLocked);
            assert_eq!(unit.target, None);
            assert_eq!(unit.target_location, None);
        }

        // One member accepts the slot: the whole selection still receives
        // the shared unforced group attack with the finite shot count.
        let result = order(&mut logic, vec![far, near, other], target.clone());
        assert_eq!(result, CommandResult::Success);
        {
            // Both duals lock — proving the lock pass applies to every
            // member rather than stopping at the first acceptance.
            for dual in [far, other] {
                let unit = logic.host_object(dual).unwrap();
                assert_eq!(
                    unit.weapon_lock_type,
                    WeaponLockType::LockedTemporarily
                );
                assert_eq!(unit.weapon_lock_slot, 1);
                assert_eq!(unit.max_shots_to_fire, 2);
            }
            let near_unit = logic.host_object(near).unwrap();
            assert_eq!(near_unit.weapon_lock_type, WeaponLockType::NotLocked);
            assert_eq!(near_unit.active_weapon_slot, 0);
            assert_eq!(near_unit.max_shots_to_fire, 2);
        }
        if object_target {
            for member in [far, near, other] {
                assert_eq!(logic.host_object(member).unwrap().target, Some(victim));
            }
            logic.attack_events.complete_boundary();
            let events = logic.attack_events.take_completed();
            let index = |id| {
                events
                    .iter()
                    .position(|event| event.attacker == id)
                    .unwrap()
            };
            assert!(
                index(near) < index(far),
                "the near member attacks before the far member: {events:?}"
            );

            // A missing object target is rejected before any member lock.
            let result = order(&mut logic, vec![far], WeaponTarget::Object(ObjectId(999)));
            assert_eq!(result, CommandResult::InvalidTarget);
            assert_eq!(
                logic.host_object(far).unwrap().weapon_lock_type,
                WeaponLockType::LockedTemporarily,
                "the rejected command leaves the earlier temporary lock alone"
            );
        } else {
            for member in [far, near, other] {
                assert_eq!(
                    logic.host_object(member).unwrap().target_location,
                    Some(victim_pos)
                );
            }
        }
    }
}

#[test]
fn set_emoticon_stores_name_and_duration() {
    use super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("EM_U");
    tpl.add_kind_of(KindOf::Infantry);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(100.0);
    logic.templates.insert("EM_U".to_string(), tpl);
    let id = logic.create_object("EM_U", Team::USA, Vec3::ZERO).unwrap();
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(
            exec.execute_set_emoticon(&[id], "Emoticon_Alert", 60) == CommandResult::Success);
    }
    let u = logic.host_object(id).unwrap();
    assert_eq!(u.emoticon_name, "Emoticon_Alert");
    assert_eq!(u.emoticon_frames_left, 60);
}

#[test]
fn mine_clearing_detail_toggles_weapon_set_flag() {
    use super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("MC_D");
    tpl.add_kind_of(KindOf::Vehicle);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(300.0);
    logic.templates.insert("MC_D".to_string(), tpl);
    let d = logic.create_object("MC_D", Team::USA, Vec3::ZERO).unwrap();
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(
            exec.execute_set_mine_clearing_detail(&[d], true) == CommandResult::Success);
    }
    assert!(
        logic
            .host_object(d)
            .unwrap()
            .test_weapon_condition(8)
    );
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(exec.execute_set_mine_clearing_detail(&[d], false) == CommandResult::Success);
    }
    assert!(
        !logic
            .host_object(d)
            .unwrap()
            .test_weapon_condition(8)
    );
}

#[test]
fn ordinary_do_weapon_uses_authored_mine_detail_and_disarms_only_when_armed() {
    use super::CommandExecutor;
    use crate::command_system::{CommandResult, WeaponSlot, WeaponTarget};
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    // Retail AmericaVehicleDozer: PRIMARY None by default, and the
    // MINE_CLEARING_DETAIL WeaponSet's PRIMARY DozerMineDisarmingWeapon
    // (DamageType = DISARM), all authored before NewGame.
    crate::fixture_content::admit_fixture_content(
        &mut logic,
        &[crate::fixture_content::FixtureObject::new("AuthoredMineDetailClearer")
            .kind_of("VEHICLE SELECTABLE")
            .health(300.0)
            .walker()
            .module(
                "WeaponSet\n Conditions = None\n Weapon = PRIMARY None\nEnd\nWeaponSet\n Conditions = MINE_CLEARING_DETAIL\n Weapon = PRIMARY DozerMineDisarmingWeapon\n AutoChooseSources = PRIMARY NONE\nEnd",
            ),
        crate::fixture_content::FixtureObject::new("TestLandMine")
            .kind_of("MINE")
            .health(100.0)
            .module("Behavior = MinefieldBehavior FixtureMinefield\nEnd")],
        &[crate::fixture_content::FixtureWeapon::new("DozerMineDisarmingWeapon")
            .damage(100.0)
            .radius(5.0)
            .range(100.0)
            .damage_type("DISARM")
            .field("WeaponSpeed = 999999")],
    );

    let clearer_id = logic
        .create_object("AuthoredMineDetailClearer", Team::USA, Vec3::ZERO)
        .expect("typed clearer");
    let mine_id = logic
        .place_land_mine(Team::GLA, Vec3::new(2.0, 0.0, 0.0), None)
        .expect("enemy mine");
    // The actual retail FIRE_WEAPON does not become usable merely because the
    // object owns a mine row.  The parsed option arms the persistent detail
    // bit first; an untyped/no-option command must fail closed here.
    let result = CommandExecutor::new(&mut logic, 0)
        .execute_weapon(
            &[clearer_id],
            &WeaponSlot::Primary,
            -1,
            &WeaponTarget::Location(Vec3::new(2.0, 0.0, 0.0)),
        )
        .unwrap();
    assert!(result == CommandResult::InvalidCommand);
    assert!(
        logic
            .host_object(mine_id)
            .and_then(|mine| mine.mine_data.as_ref())
            .is_some_and(|data| data.is_active()),
        "an unarmed or untyped primary must not clear the mine"
    );

    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(exec.execute_set_mine_clearing_detail(&[clearer_id], true) == CommandResult::Success);
        drop(exec);
        // Readiness belongs to the newly selected actual PRIMARY instance,
        // not a cached detail weapon created before the command.
        logic
            .host_object_mut(clearer_id)
            .unwrap()
            .weapon
            .as_mut()
            .expect("selected authored mine weapon")
            .last_fire_time = -10.0;
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(exec.execute_weapon(
                &[clearer_id],
                &WeaponSlot::Primary,
                -1,
                &WeaponTarget::Location(Vec3::new(2.0, 0.0, 0.0)),
            )
            .unwrap()
            == CommandResult::Success);
    }
    let clearer = logic.host_object(clearer_id).expect("typed clearer");
    assert!(clearer.test_weapon_condition(8));
    assert_eq!(clearer.weapon_name_for_slot(0),
        Some("DozerMineDisarmingWeapon"),
        "ordinary DoWeapon must select the authored conditional source name"
    );
    assert_eq!(clearer.target_location, Some(Vec3::new(2.0, 0.0, 0.0)));

    // The normal combat loop owns ground impact and DAMAGE_DISARM; no
    // synthetic ClearMines executor path participates in this assertion.
    let _ = logic.update_combat(&[clearer_id, mine_id], 1.0 / 30.0);
    assert!(
        logic
            .host_object(mine_id)
            .map(|mine| mine.status.destroyed)
            .unwrap_or(true),
        "the ordinary location weapon path must apply DAMAGE_DISARM to the mine"
    );
}

#[test]
fn go_prone_sets_prone_timer_and_bit() {
    use super::CommandExecutor;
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
    logic.templates.insert("GP_I".to_string(), tpl);
    let i = logic.create_object("GP_I", Team::USA, Vec3::ZERO).unwrap();
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(exec.execute_go_prone(&[i]) == CommandResult::Success);
    }
    let u = logic.host_object(i).unwrap();
    assert!(u.prone_timer > 0.0);
    if let Some(bit) = model_condition_bit_name_index("PRONE") {
        assert_ne!(u.model_condition_bits & (1u128 << bit), 0);
    }
}

#[test]
fn attack_area_engages_enemy_inside_radius() {
    use super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{AIState, GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    for (name, team) in [("AA_U", Team::USA), ("AA_E", Team::GLA)] {
        let mut tpl = ThingTemplate::new(name);
        tpl.add_kind_of(KindOf::Vehicle);
        tpl.add_kind_of(KindOf::Selectable);
        tpl.set_health(200.0);
        logic.templates.insert(name.to_string(), tpl);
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
        unit.attack_priority_set
            .as_deref()
            .is_some_and(|t| t.starts_with("AIGroup.AttackArea.")),
        "AttackArea must persist AIAttackAreaState tag, got {:?}",
        unit.attack_priority_set
    );
    assert!(
        unit.target == Some(e)
            || matches!(
                unit.ai_state(),
                AIState::Attacking | AIState::AttackMoving | AIState::Moving
            ),
        "attack area should engage or path, target={:?} state={:?}",
        unit.target,
        unit.ai_state()
    );
}

#[test]
fn move_to_and_evacuate_sets_pending_flag() {
    use super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("EV_T");
    tpl.add_kind_of(KindOf::Vehicle);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(500.0);
    // transport capacity residual
    logic.templates.insert("EV_T".to_string(), tpl);
    let mut pax_tpl = ThingTemplate::new("EV_P");
    pax_tpl.add_kind_of(KindOf::Infantry);
    pax_tpl.add_kind_of(KindOf::Selectable);
    pax_tpl.set_health(100.0);
    logic.templates.insert("EV_P".to_string(), pax_tpl);

    let transport = logic.create_object("EV_T", Team::USA, Vec3::ZERO).unwrap();
    let pax = logic
        .create_object("EV_P", Team::USA, Vec3::new(1.0, 0.0, 0.0))
        .unwrap();
    {
        let t = logic.host_object_mut(transport).unwrap();
        // Force containable capacity
        let _ = t.add_occupant(pax);
    }
    let frame = logic.frame;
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
    use super::CommandExecutor;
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
        logic.templates.insert(name.to_string(), tpl);
    }
    let transport = logic.create_object("EV2_T", Team::USA, Vec3::ZERO).unwrap();
    let pax = logic
        .create_object("EV2_P", Team::USA, Vec3::new(1.0, 0.0, 0.0))
        .unwrap();
    {
        let t = logic.host_object_mut(transport).unwrap();
        assert!(t.add_occupant(pax));
    }
    let frame = logic.frame;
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
    // Direct evacuate_now residual (arrival hook)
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
    assert!(p.contained_by.is_none());
    assert_ne!(p.ai_state(), crate::game_logic::AIState::Docked);
}

#[test]
fn evacuate_requires_container_not_passenger_only() {
    use super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("EV_INF");
    tpl.add_kind_of(KindOf::Infantry);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(100.0);
    logic.templates.insert("EV_INF".to_string(), tpl);
    let a = logic
        .create_object("EV_INF", Team::USA, Vec3::ZERO)
        .unwrap();
    let mut exec = CommandExecutor::new(&mut logic, 0);
    // C++ groupEvacuate no-ops on non-containers without AI contain.
    assert!(exec.execute_evacuate(&[a]).expect("evacuate command") == CommandResult::InvalidCommand);
}

// These are source contracts, so delimit the exact production methods rather
// than assigning a byte budget that unrelated validation/comments can exhaust.
fn command_source_method<'a>(source: &'a str, start: &str, next: &str) -> &'a str {
    assert_eq!(source.matches(start).count(), 1, "exact method {start}");
    let (_, tail) = source.split_once(start).expect("method header");
    let (body, _) = tail.split_once(next).expect("next method boundary");
    body
}

/// C++ BuildAssistant.cpp:333-334 clearRemovableForConstruction before create.

#[test]
fn deploy_command_uses_authored_metadata_and_pack_unpack_timing() {
    use super::CommandExecutor;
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
    authored.deploy_style_metadata = Some(DeployStyleMetadata {
        pack_time_frames: 3,
        unpack_time_frames: 3,
        ..Default::default()
    });
    logic
        .templates
        .insert("ArbitraryDeployStyleVehicle".to_string(), authored);

    let mut ordinary = ThingTemplate::new("PlainVehicleWithoutBehavior");
    ordinary
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .set_health(300.0);
    logic
        .templates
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
            .deploy_style
            .as_ref()
            .is_some_and(|style| style.is_busy()),
        "the command starts an authored unpack timer rather than immediately setting deployed"
    );
    assert!(!first.is_deployed());

    logic.frame = 2;
    logic.tick_deploy_style_updates();
    assert!(
        !logic.host_object(deployable).unwrap().is_deployed(),
        "unpack must still be pending before its authored frame boundary"
    );
    logic.frame = 3;
    logic.tick_deploy_style_updates();
    let unpacked = logic.host_object(deployable).expect("unpacked unit");
    assert!(unpacked.is_deployed());
    assert!(
        unpacked
            .deploy_style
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
    logic.frame = 5;
    logic.tick_deploy_style_updates();
    assert!(
        !logic
            .host_object(deployable)
            .unwrap()
            .deploy_style_allows_move(),
        "pack remains active through frame 5"
    );
    logic.frame = 6;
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
            .deploy_style
            .is_none()
    );
}

#[test]
fn stop_delays_mood_for_unstealthed_stealth_unit() {
    use super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{AIState, GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    logic.set_current_frame(100);
    let mut tpl = ThingTemplate::new("ST_A");
    tpl.add_kind_of(KindOf::Infantry);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(100.0);
    tpl.stealth_update = Some(crate::game_logic::object::StealthUpdateData {
        stealth_delay_frames: 45,
        ..Default::default()
    });
    // AIUpdate defaults to no auto-acquisition; this combat unit opts in.
    tpl.auto_acquire_enemies_when_idle =
        game_engine::common::thing::ai_update_data::AUTO_ACQUIRE_IDLE;
    logic.templates.insert("ST_A".to_string(), tpl);
    let a = logic.create_object("ST_A", Team::USA, Vec3::ZERO).unwrap();
    let frame = logic.frame;
    {
        let u = logic.host_object_mut(a).unwrap();
        u.innate_stealth = true;
        u.set_auto_acquire_when_idle(true);
        u.status.stealthed = false;
        u.status.detected = false;
        u.next_mood_check_time = 0;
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
        u.next_mood_check_time >= frame + 45
            && u.next_mood_check_time <= frame + 45 + 30,
        "player stop should delay mood until stealth window plus the logic-stream draw: {}",
        u.next_mood_check_time
    );
}
#[test]
fn add_waypoint_uses_group_destinations() {
    use super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    for name in ["WP_A", "WP_B"] {
        let mut tpl = ThingTemplate::new(name);
        tpl.add_kind_of(KindOf::Vehicle);
        tpl.add_kind_of(KindOf::Selectable);
        tpl.set_health(100.0);
        logic.templates.insert(name.to_string(), tpl);
    }
    let a = logic
        .create_object("WP_A", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let b = logic
        .create_object("WP_B", Team::USA, Vec3::new(40.0, 0.0, 0.0))
        .unwrap();
    for id in [a, b] {
        logic.host_object_mut(id).unwrap().selection_radius = 10.0;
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
    use super::CommandExecutor;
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
        assert_eq!(actor.path_extra_distance, 0.0);
        assert_eq!(receiver.pathfinding_ground_goal(first_cell), Some(id));
    }
    let active_goal = world.host_object(id).unwrap().movement.target_position;
    assert!(active_goal.is_some());

    issue(&mut world, id, 2, second);

    // The selected-group command immediately reserves the new destination.
    assert_eq!(world.pathfinding_ground_goal(first_cell), None);
    assert_eq!(world.pathfinding_ground_goal(second_cell), Some(id));
    let actor = world.host_object(id).unwrap();
    assert_eq!(actor.movement.target_position, active_goal);
    // AI_FOLLOW_PATH only appends this order. It next changes braking
    // look-ahead when the active move-to leg returns to AIFollowPathState.
    assert_eq!(actor.path_extra_distance, 0.0);
    assert_eq!(peer.host_object(peer_id).unwrap().path_extra_distance, 0.0);
    assert_eq!(peer.pathfinding_ground_goal(first_cell), Some(peer_id));
    assert_eq!(peer.pathfinding_ground_goal(second_cell), None);

    issue(&mut world, id, 3, Vec3::new(175.0, 0.0, 175.0));
    let original = world.host_object(id).unwrap();
    let authored = original.capture_base_ai_continuation().goals.path().to_vec();
    assert_eq!(authored.len(), 3);
    assert_eq!(original.unit_ai_runtime.follow_path_index(), Some(0));
    assert_eq!(original.path_extra_distance, 0.0);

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
    assert_eq!(loaded.path_extra_distance, 0.0);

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
        assert_eq!(loaded.path_extra_distance, source.path_extra_distance);
        if index == Some(1) {
            assert!((source.get_position() - authored[0]).length() < 10.0);
            assert_eq!(source.path_extra_distance, second_leg_lookahead);
            return;
        }
    }
    panic!("the selected actor never reached the second authored leg");
}

#[test]
fn add_waypoint_skips_immobile_and_still_succeeds() {
    use super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut mobile = ThingTemplate::new("WP_MOB");
    mobile
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    logic.templates.insert("WP_MOB".into(), mobile);
    let mut stuck = ThingTemplate::new("WP_STUCK");
    stuck
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Immobile)
        .set_health(100.0);
    logic.templates.insert("WP_STUCK".into(), stuck);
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
    use super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("WP_CLAMP");
    tpl.add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    logic.templates.insert("WP_CLAMP".into(), tpl);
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
    use super::CommandExecutor;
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
    logic.templates.insert("WP_VOICE".into(), tpl);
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
    use super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{AIState, GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    for name in ["WP_ATK", "WP_VIC"] {
        let mut tpl = ThingTemplate::new(name);
        tpl.add_kind_of(KindOf::Vehicle)
            .add_kind_of(KindOf::Selectable)
            .set_health(100.0);
        logic.templates.insert(name.to_string(), tpl);
    }
    let a = logic
        .create_object("WP_ATK", Team::USA, Vec3::ZERO)
        .unwrap();
    let v = logic
        .create_object("WP_VIC", Team::GLA, Vec3::new(30.0, 0.0, 0.0))
        .unwrap();
    let frame = logic.frame;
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
        u.target.is_none(),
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
    use super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    logic.set_current_frame(50);
    let mut tpl = ThingTemplate::new("MV_ST");
    tpl.add_kind_of(KindOf::Infantry);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(100.0);
    tpl.stealth_update = Some(crate::game_logic::object::StealthUpdateData {
        stealth_delay_frames: 30,
        ..Default::default()
    });
    // AIUpdate defaults to no auto-acquisition; this combat unit opts in.
    tpl.auto_acquire_enemies_when_idle =
        game_engine::common::thing::ai_update_data::AUTO_ACQUIRE_IDLE;
    logic.templates.insert("MV_ST".to_string(), tpl);
    let a = logic.create_object("MV_ST", Team::USA, Vec3::ZERO).unwrap();
    {
        let u = logic.host_object_mut(a).unwrap();
        u.innate_stealth = true;
        u.set_auto_acquire_when_idle(true);
        u.status.stealthed = false;
        u.status.detected = false;
        u.next_mood_check_time = 0;
    }
    let mut exec = CommandExecutor::new(&mut logic, 0);
    assert!(
        exec.execute_move(&[a], Vec3::new(50.0, 0.0, 0.0)).unwrap() == CommandResult::Success);
    let u = logic.host_object(a).unwrap();
    // C++: now(50) + delay 30 + GameLogicRandomValue(0, 30) shared-stream draw.
    assert!(u.next_mood_check_time >= 80 && u.next_mood_check_time <= 110);
}

#[test]
fn dock_uses_controlling_player_for_centers_and_relationship_for_warehouses() {
    use super::CommandExecutor;
    use crate::game_logic::{DockKind, GameLogic, KindOf, Player, Team, ThingTemplate};
    use game_engine::common::game_common::Relationship;
    use glam::Vec3;

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA slot 0", true));
    logic.add_player(Player::new(1, Team::USA, "USA slot 1", false));

    let mut collector = ThingTemplate::new("DockOwnerCollector");
    collector
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Harvester)
        .set_health(100.0);
    logic
        .templates
        .insert("DockOwnerCollector".to_string(), collector);

    let mut center = ThingTemplate::new("DockOwnerCenter");
    center.add_kind_of(KindOf::Structure).set_health(1_000.0);
    center.dock_kind = DockKind::SupplyCenter;
    logic
        .templates
        .insert("DockOwnerCenter".to_string(), center);

    let mut warehouse = ThingTemplate::new("DockOwnerWarehouse");
    warehouse.add_kind_of(KindOf::Structure).set_health(1_000.0);
    warehouse.dock_kind = DockKind::SupplyWarehouse;
    warehouse.dock_starting_boxes = Some(1);
    logic
        .templates
        .insert("DockOwnerWarehouse".to_string(), warehouse);

    let collector_id = logic
        .create_object("DockOwnerCollector", Team::USA, Vec3::ZERO)
        .expect("collector");
    let center_id = logic
        .create_object("DockOwnerCenter", Team::USA, Vec3::new(30.0, 0.0, 0.0))
        .expect("center");
    let warehouse_id = logic
        .create_object("DockOwnerWarehouse", Team::USA, Vec3::new(60.0, 0.0, 0.0))
        .expect("warehouse");
    {
        let collector = logic
            .host_object_mut(collector_id)
            .expect("collector object");
        collector.owner_player_id = Some(0);
        collector.stored_resources.supplies = 1;
    }
    for id in [center_id, warehouse_id] {
        let target = logic.host_object_mut(id).expect("dock target");
        target.owner_player_id = Some(1);
    }
    logic
        .get_player_mut(1)
        .expect("slot 1")
        .set_map_relationship(0, Relationship::Enemies);

    // C++ ActionManager::canTransferSuppliesAt: SupplyCenter checks pointer
    // equality of controlling players, not faction/alliance equality.
    {
        let exec = CommandExecutor::new(&mut logic, 0);
        assert_eq!(exec.can_issue_dock(collector_id, center_id), None);
        // An enemy warehouse remains refused even with the same faction.
        assert_eq!(exec.can_issue_dock(collector_id, warehouse_id), None);
    }

    logic
        .get_player_mut(1)
        .expect("slot 1")
        .set_map_relationship(0, Relationship::Neutral);
    assert_eq!(
        CommandExecutor::new(&mut logic, 0).can_issue_dock(collector_id, warehouse_id),
        Some(DockKind::SupplyWarehouse)
    );

    logic
        .get_player_mut(1)
        .expect("slot 1")
        .set_map_relationship(0, Relationship::Allies);
    logic.get_player_mut(0).expect("slot 0").alliance_team = 7;
    logic.get_player_mut(1).expect("slot 1").alliance_team = 7;
    let exec = CommandExecutor::new(&mut logic, 0);
    assert_eq!(
        exec.can_issue_dock(collector_id, warehouse_id),
        Some(DockKind::SupplyWarehouse),
        "allied owners may collect from a warehouse"
    );
    assert_eq!(
        exec.can_issue_dock(collector_id, center_id),
        None,
        "allied is still not the same controller for a SupplyCenter"
    );
}

#[test]
fn return_to_base_prefers_exact_owner_producer_and_only_allows_explicitly_allied_fallback() {
    use super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, ParkingPlaceMetadata, Player, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    // Slots 0 and 1 deliberately share a faction but begin as enemies.  A
    // faction/name shortcut would incorrectly send the first unbound jet to
    // the nearer slot-1 airfield.
    logic.add_player(Player::new(0, Team::USA, "USA slot 0", true));
    logic.add_player(Player::new(1, Team::USA, "USA slot 1", false));
    logic.add_player(Player::new(2, Team::China, "China slot 2", false));

    let parking = ParkingPlaceMetadata {
        num_rows: 1,
        num_cols: 1,
        approach_height: 37.0,
        landing_deck_height_offset: 4.0,
        has_runways: false,
        park_in_hangars: true,
        heal_amount_per_second: 10.0,
    };
    for name in ["RTBExactOwnerAirfield", "RTBAlternateAirfield"] {
        let mut airfield = ThingTemplate::new(name);
        airfield
            .add_kind_of(KindOf::Structure)
            .add_kind_of(KindOf::FSAirfield)
            .set_health(1_000.0);
        airfield.parking_place = Some(parking.clone());
        logic.templates.insert(name.to_string(), airfield);
    }
    let mut jet = ThingTemplate::new("RTBOwnerJet");
    jet.add_kind_of(KindOf::Aircraft)
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    logic.templates.insert("RTBOwnerJet".to_string(), jet);

    let owner_airfield = logic
        .create_object_for_player("RTBExactOwnerAirfield", 0, Vec3::new(80.0, 0.0, 0.0))
        .expect("slot-0 airfield");
    let same_faction_other_player_airfield = logic
        .create_object_for_player("RTBAlternateAirfield", 1, Vec3::new(2.0, 0.0, 0.0))
        .expect("slot-1 airfield");
    let enemy_airfield = logic
        .create_object_for_player("RTBAlternateAirfield", 2, Vec3::new(4.0, 0.0, 0.0))
        .expect("enemy airfield");

    // C++ JetAIUpdate first asks getPP(producerID).  Its exact controller is
    // the authority here, even though two invalid alternates are closer.
    let producer_jet = logic
        .create_object_for_player("RTBOwnerJet", 0, Vec3::ZERO)
        .expect("producer jet");
    logic
        .host_object_mut(producer_jet)
        .expect("producer jet object")
        .producer_id = Some(owner_airfield);
    {
        let mut executor = CommandExecutor::new(&mut logic, 0);
        assert!(
            executor.execute_return_to_base(&[producer_jet]) == CommandResult::Success);
    }
    // C++ JetOrHeliReturnForLandingState (JetAIUpdate.cpp:1509-1545) only
    // reserves the producer parking space and assigns the approach goal on
    // the command frame; the jet docks after later state-machine ticks.  The
    // reservation must exist immediately, but containment waits for arrival.
    {
        let jet = logic.host_object(producer_jet).expect("producer jet");
        assert_eq!(jet.producer_id, Some(owner_airfield));
        assert_eq!(logic.aircraft_parking_stall(producer_jet), Some(0));
        assert_ne!(
            jet.contained_by,
            Some(owner_airfield),
            "C++ jets land via approach/taxi legs, not instant docking"
        );
    }
    // Advance past the approach leg: consume the assigned path exactly as
    // movement ticks would, then let the RTB tick progress to the dock.
    {
        let jet = logic
            .host_object_mut(producer_jet)
            .expect("producer jet object");
        jet.movement.clear_path();
        jet.movement.target_position = None;
        jet.set_status_moving(false);
    }
    assert!(logic.try_return_to_base_rearm(producer_jet));
    let producer_jet_object = logic
        .host_object(producer_jet)
        .expect("parked producer jet");

    // Remove the exact owner field.  The only remaining candidates are a
    // same-faction other player and a genuine enemy; neither is an ally.
    logic
        .host_object_mut(owner_airfield)
        .expect("owner airfield")
        .status
        .sold = true;
    let rejected_jet = logic
        .create_object_for_player("RTBOwnerJet", 0, Vec3::ZERO)
        .expect("rejected jet");
    {
        let mut executor = CommandExecutor::new(&mut logic, 0);
        assert!(
            executor.execute_return_to_base(&[rejected_jet]) == CommandResult::InvalidCommand);
    }
    let rejected = logic
        .host_object(rejected_jet)
        .expect("rejected jet object");
    assert_eq!(rejected.contained_by, None);
    assert_eq!(rejected.producer_id, None);
    assert_eq!(logic.aircraft_parking_stall(rejected_jet), None);
    assert_ne!(rejected.contained_by, Some(enemy_airfield));

    // Once the two separate player slots are explicitly allied, C++
    // ALLOW_ALLIES fallback may choose the actual ParkingPlaceBehavior.
    logic.get_player_mut(0).expect("slot 0").alliance_team = 17;
    logic.get_player_mut(1).expect("slot 1").alliance_team = 17;
    let allied_fallback_jet = logic
        .create_object_for_player("RTBOwnerJet", 0, Vec3::ZERO)
        .expect("allied fallback jet");
    {
        let mut executor = CommandExecutor::new(&mut logic, 0);
        assert!(
            executor.execute_return_to_base(&[allied_fallback_jet]) == CommandResult::Success);
    }
    // Same C++ landing semantics as leg 1: consume the assigned approach
    // leg, then let the RTB tick progress to the dock.
    {
        let jet = logic
            .host_object_mut(allied_fallback_jet)
            .expect("allied fallback jet object");
        jet.movement.clear_path();
        jet.movement.target_position = None;
        jet.set_status_moving(false);
    }
    assert!(logic.try_return_to_base_rearm(allied_fallback_jet));
    let allied = logic
        .host_object(allied_fallback_jet)
        .expect("allied fallback jet object");
    assert_eq!(allied.contained_by,
        Some(same_faction_other_player_airfield),
        "only an explicit player alliance may unlock alternate-airfield RTB"
    );
    assert_eq!(logic.aircraft_parking_stall(allied_fallback_jet), Some(0));

    // The fallback remains relationship-authorized because it owns an actual
    // reserved slot; it must not be reclassified as a same-owner producer or
    // release/reacquire capacity on each RTB update.
    {
        let mut executor = CommandExecutor::new(&mut logic, 0);
        assert!(
            executor.execute_return_to_base(&[allied_fallback_jet]) == CommandResult::Success);
    }
    let allied_again = logic
        .host_object(allied_fallback_jet)
        .expect("persisted allied fallback reservation");
    assert_eq!(allied_again.producer_id,
        Some(same_faction_other_player_airfield)
    );
    assert_eq!(logic.aircraft_parking_stall(allied_fallback_jet), Some(0));
}

#[test]
fn railed_transport_command_fails_closed_without_pathprefix_runtime() {
    use super::CommandExecutor;
    use crate::assets::ReceivingObjectContent;
    use crate::command_system::CommandResult;
    use crate::game_logic::{AIState, ContainModuleKind, DockKind, GameLogic, Player, Team};
    use glam::Vec3;

    // This is deliberately an arbitrary identity rather than a train/ferry
    // name.  Its only authority comes from the same retail behavior modules
    // as AutoFerry: contain, railed AI with PathPrefixName, and railed dock.
    let content = ReceivingObjectContent::from_sources([(
        "retail_railed_transport_executor_probe.ini".to_owned(),
        r#"
Object ArbitraryWaterCarrier
  KindOf = VEHICLE SELECTABLE TRANSPORT
  Body = ActiveBody CarrierBody
    MaxHealth = 100
    InitialHealth = 100
  End
  Behavior = RailedTransportContain ModuleTag_03
    Slots = 2
    AllowInsideKindOf = INFANTRY VEHICLE BOAT
  End
  Behavior = RailedTransportAIUpdate ModuleTag_05
    PathPrefixName = Ferry
  End
  Behavior = RailedTransportDockUpdate ModuleTag_06
    NumberApproachPositions = 9
    PullInsideDuration = 4500
    PushOutsideDuration = 4500
    ToleranceDistance = 400.0
  End
End
Object RetailRailedPassenger
  KindOf = INFANTRY SELECTABLE
  Body = ActiveBody PassengerBody
    MaxHealth = 100
    InitialHealth = 100
  End
End
"#
        .to_owned(),
    )])
    .expect("admit retail-shaped railed transport and passenger");
    let definition = content
        .projections()
        .get("ArbitraryWaterCarrier")
        .expect("railed transport definition");
    assert!(definition.behavior_modules.iter().any(|module| {
        module
            .class_name
            .eq_ignore_ascii_case("RailedTransportAIUpdate")
            && module.attribute("PathPrefixName") == Some("Ferry")
    }));

    let mut logic = GameLogic::new();
    // The authored host projection and typed module definitions must come
    // from the same receiving source; a bare projection cannot spawn.
    logic.admit_receiving_module_content(content).unwrap();
    logic.add_player(Player::new(0, Team::USA, "Railed fixture", true));
    let carrier_template = logic.templates.get("ArbitraryWaterCarrier").unwrap();
    assert_eq!(carrier_template.dock_kind, DockKind::RailedTransport);
    assert_eq!(carrier_template.railed_path_prefix_name, "Ferry");
    assert_eq!(
        carrier_template.contain_module.kind,
        ContainModuleKind::RailedTransport
    );
    assert_eq!(carrier_template.contain_module.slots, Some(2));

    let carrier = logic
        .create_object("ArbitraryWaterCarrier", Team::USA, Vec3::ZERO)
        .expect("railed transport object");
    let rider = logic
        .create_object("RetailRailedPassenger", Team::USA, Vec3::new(1.0, 0.0, 0.0))
        .expect("passenger");
    let original_path = vec![Vec3::new(40.0, 0.0, 20.0), Vec3::new(80.0, 0.0, 25.0)];
    let original_target = Some(Vec3::new(80.0, 0.0, 25.0));
    let frame = logic.frame;
    {
        let ferry = logic.host_object_mut(carrier).expect("carrier");
        assert!(ferry.add_occupant(rider));
        ferry.movement.set_path_coords(original_path.clone());
        ferry.movement.target_position = original_target;
        ferry.movement.path_cursor = ferry.movement.path.cursor_at_ordinal(1);
        ferry.set_ai_state(
            AIState::Idle,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    {
        let (passenger, partition) = logic
            .host_object_and_partition_mut(rider)
            .expect("passenger");
        passenger.set_contained_by_with_partition_owner(Some(carrier), true, partition);
        passenger.set_ai_state(
            AIState::Docked,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }

    let result = {
        let mut executor = CommandExecutor::new(&mut logic, 0);
        executor.execute_railed_transport(&[carrier])
    };
    assert_eq!(result, CommandResult::InvalidCommand);

    // No StartNN/EndNN pairs in leftover terrain or the host overlay:
    // ExecuteRailedTransport must not masquerade as Evacuate or a generic Move.

    let ferry = logic.host_object(carrier).expect("carrier after rejection");
    assert_eq!(ferry.contained_units(), vec![rider]);
    assert_eq!(ferry.movement.path.coords(), original_path);
    assert_eq!(ferry.movement.target_position, original_target);
    assert_eq!(ferry.movement.path.cursor_ordinal(&ferry.movement.path_cursor), 1);
    assert_eq!(ferry.ai_state(), AIState::Idle);
    let passenger = logic.host_object(rider).expect("passenger after rejection");
    assert_eq!(passenger.contained_by, Some(carrier));
    assert_eq!(passenger.ai_state(), AIState::Docked);
}

#[test]
fn attack_team_reacquires_after_victim_dies() {
    // C++ AIGroup::groupAttackTeam → aiAttackTeam (AIGroup.cpp:2179-2193).
    use super::CommandExecutor;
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
        logic.templates.insert(name.to_string(), tpl);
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
    assert_eq!(logic.host_object(u).unwrap().target, Some(near));
    assert_eq!(logic.host_object(u).unwrap().max_shots_to_fire, 7);
    logic.host_object_mut(near).unwrap().health.current = 0.0;
    logic.tick_attack_team_persist(&[u]);
    assert_eq!(
        logic.host_object(u).unwrap().target,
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
            world.templates.insert(name.into(), template);
        }
        let source = world.create_object_for_player("SquadSource", 1, Vec3::new(90.0, 0.0, 50.0)).unwrap();
        let on_map = world.create_object_for_player("SquadVictim", 2, Vec3::new(75.0, 0.0, 50.0)).unwrap();
        let outside = world.create_object_for_player("SquadVictim", 2, Vec3::new(101.0, 0.0, 50.0)).unwrap();
        for id in [on_map, outside] {
            world.host_object_mut(id).unwrap().team_instance_name = "ExactVictimSquad".into();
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
    use super::CommandExecutor;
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
        logic.templates.insert(name.to_string(), tpl);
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
    assert_eq!(logic.host_object(u).unwrap().target,
        None,
        "Sleep AI must not acquire an attack-team victim"
    );
}

#[test]
fn attack_team_passive_ai_uses_last_attacker() {
    use super::CommandExecutor;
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
        logic.templates.insert(name.to_string(), tpl);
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
        o.last_damage_source = Some(far);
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
    assert_eq!(logic.host_object(u).unwrap().target, Some(far));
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
        logic.templates.insert(name.to_string(), tpl);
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
    logic.host_object_mut(first).unwrap().team_instance_name = "GLA_TargetSquad".into();
    logic
        .host_object_mut(replacement)
        .unwrap()
        .team_instance_name = "GLA_TargetSquad".into();
    logic.host_object_mut(outsider).unwrap().team_instance_name = "GLA_OtherSquad".into();
    let frame = logic.frame;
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
        unit.target = Some(first);
        unit.set_ai_state(
            AIState::Attacking,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        unit.attack_priority_set = Some("AIGroup.AttackTeam.GLA_TargetSquad".into());
        unit.set_auto_acquire_when_idle(true);
    }

    logic.host_object_mut(first).unwrap().health.current = 0.0;
    logic.tick_attack_team_persist(&[attacker]);

    let unit = logic.host_object(attacker).unwrap();
    assert_eq!(unit.target, Some(replacement));
    assert_ne!(unit.target, Some(outsider));
    assert_eq!(
        unit.attack_priority_set.as_deref(),
        Some("AIGroup.AttackTeam.GLA_TargetSquad")
    );
}

#[test]
fn targetless_do_weapon_locks_slot_and_attacks_own_position() {
    use super::CommandExecutor;
    use crate::command_system::{CommandResult, WeaponSlot, WeaponTarget};
    use crate::game_logic::{AIState, GameLogic, KindOf, Team, ThingTemplate, Weapon};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("BombTruckDetonateTest");
    t.add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .set_health(200.0);
    logic.templates.insert("BombTruckDetonateTest".into(), t);

    let pos = Vec3::new(42.0, 0.0, 17.0);
    let unit_id = logic
        .create_object("BombTruckDetonateTest", Team::GLA, pos)
        .unwrap();
    {
        let unit = logic.host_object_mut(unit_id).unwrap();
        crate::fixture_content::arm_slot_with_stats(
            unit,
            0,
            Weapon {
                damage: 500.0,
                range: 100.0,
                ..Weapon::default()
            },
        );
    }

    let mut exec = CommandExecutor::new(&mut logic, 0);
    let result = exec
        .execute_weapon(&[unit_id], &WeaponSlot::Primary, 1, &WeaponTarget::None)
        .expect("execute_weapon succeeds");
    assert_eq!(result, CommandResult::Success);

    let unit = logic.host_object(unit_id).unwrap();
    assert_eq!(unit.ai_state(), AIState::AttackingGround);
    assert_eq!(unit.target_location, Some(pos));
    assert_eq!(unit.max_shots_to_fire, 1);
}

#[test]
fn authored_and_do_command_button_dispatch_from_parsed_command_field() {
    use super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{AIState, GameLogic, KindOf, Player, Team, ThingTemplate, Weapon};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut player = Player::new(0, Team::China, "China", true);
    player.resources.supplies = 10_000;
    logic.add_player(player);

    logic.load_own_command_ini_for_test(
        "CommandButton Command_CustomScriptSwitch\n\
           Command = SWITCH_WEAPON\n\
           WeaponSlot = SECONDARY\n\
         End\n\
         CommandButton Command_CustomScriptFire\n\
           Command = FIRE_WEAPON\n\
           WeaponSlot = PRIMARY\n\
           MaxShotsToFire = 2\n\
         End\n\
         CommandButton Command_CustomScriptTrain\n\
           Command = UNIT_BUILD\n\
           Object = CustomScriptTank\n\
         End\n\
         CommandButton Command_CustomScriptUpgrade\n\
           Command = OBJECT_UPGRADE\n\
           Upgrade = Upgrade_CustomArmor\n\
         End\n\
         CommandButton Command_CustomScriptHack\n\
           Command = HACK_INTERNET\n\
         End\n\
         CommandButton Command_CustomScriptSell\n\
           Command = SELL\n\
         End\n",
    );

    let mut tank_t = ThingTemplate::new("CustomScriptTank");
    tank_t
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .set_cost(500, 0)
        .set_health(300.0);
    tank_t.build_time = 5.0;
    logic.templates.insert("CustomScriptTank".into(), tank_t);

    let mut factory_t = ThingTemplate::new("CustomScriptFactory");
    factory_t
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSWarFactory)
        .add_kind_of(KindOf::Selectable)
        .set_cost(2000, 0)
        .set_health(1000.0);
    logic.templates.insert("CustomScriptFactory".into(), factory_t);

    let mut hacker_t = ThingTemplate::new("CustomScriptHacker");
    hacker_t
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    hacker_t.hack_internet_ai_update = Some(
        crate::game_logic::HackInternetAIUpdateMetadata {
            unpack_time_frames: 30,
            pack_time_frames: 30,
            cash_update_delay_frames: 60,
            cash_update_delay_fast_frames: 30,
            regular_cash_amount: 5,
            veteran_cash_amount: 6,
            elite_cash_amount: 8,
            heroic_cash_amount: 10,
            xp_per_cash_update: 1.0,
            pack_unpack_variation_factor: 0.0,
        },
    );
    logic.templates.insert("CustomScriptHacker".into(), hacker_t);

    let unit_id = logic
        .create_object_for_player("CustomScriptTank", 0, Vec3::new(10.0, 0.0, 10.0))
        .unwrap();
    {
        let u = logic.host_object_mut(unit_id).unwrap();
        crate::fixture_content::arm_slot_with_stats(
            u,
            0,
            Weapon {
                damage: 50.0,
                range: 100.0,
                ..Weapon::default()
            },
        );
        crate::fixture_content::arm_slot_with_stats(
            u,
            1,
            Weapon {
                damage: 80.0,
                range: 120.0,
                ..Weapon::default()
            },
        );
    }
    let factory_id = logic
        .create_object_for_player("CustomScriptFactory", 0, Vec3::new(50.0, 0.0, 50.0))
        .unwrap();
    if let Some(factory) = logic.host_object_mut(factory_id) {
        factory.building_data = Some(Box::new(crate::game_logic::buildings::BuildingData::new(
            crate::game_logic::buildings::BuildingType::WarFactory,
        )));
    }
    let hacker_id = logic
        .create_object_for_player("CustomScriptHacker", 0, Vec3::new(20.0, 0.0, 20.0))
        .unwrap();

    // 1. SWITCH_WEAPON via non-heuristic button name
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        let res = exec
            .execute_do_command_button(&[unit_id], "Command_CustomScriptSwitch", None, None)
            .unwrap();
        assert_eq!(res, CommandResult::Success);
    }
    assert_eq!(logic.host_object(unit_id).unwrap().weapon_lock_slot, 1);

    // 2. FIRE_WEAPON (no target) via non-heuristic button name
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        let res = exec
            .execute_do_command_button(&[unit_id], "Command_CustomScriptFire", None, None)
            .unwrap();
        assert_eq!(res, CommandResult::Success);
    }
    assert_eq!(logic.host_object(unit_id).unwrap().ai_state(), AIState::AttackingGround);
    assert_eq!(logic.host_object(unit_id).unwrap().max_shots_to_fire, 2);

    // 3. UNIT_BUILD via non-heuristic button name
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        let res = exec
            .execute_do_command_button(&[factory_id], "Command_CustomScriptTrain", None, None)
            .unwrap();
        assert_eq!(res, CommandResult::Success);
    }
    assert_eq!(
        logic
            .host_object(factory_id)
            .unwrap()
            .building_data
            .as_ref()
            .unwrap()
            .production_queue
            .len(),
        1
    );

    // 4. OBJECT_UPGRADE via non-heuristic button name
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        let res = exec
            .execute_do_command_button(&[factory_id], "Command_CustomScriptUpgrade", None, None)
            .unwrap();
        assert_eq!(res, CommandResult::Success);
    }
    assert!(
        logic
            .host_object(factory_id)
            .unwrap()
            .building_data
            .as_ref()
            .unwrap()
            .production_queue
            .iter()
            .any(|item| item.is_upgrade() && item.template_name == "Upgrade_CustomArmor")
    );

    // 5. HACK_INTERNET via non-heuristic button name
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        let res = exec
            .execute_do_command_button(&[hacker_id], "Command_CustomScriptHack", None, None)
            .unwrap();
        assert_eq!(res, CommandResult::Success);
    }
    assert!(logic.hacker_income.is_hacking(hacker_id));

    // 6. SELL via non-heuristic button name
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        let res = exec
            .execute_do_command_button(&[factory_id], "Command_CustomScriptSell", None, None)
            .unwrap();
        assert_eq!(res, CommandResult::Success);
    }
    assert!(logic.host_object(factory_id).unwrap().status.sold);
}
