#[test]
fn weapon_lock_forces_slot_and_release() {
    use super::super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate, Weapon, WeaponLockType};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("WL_V");
    tpl.add_kind_of(KindOf::Vehicle);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(200.0);
    logic.definitions.templates.insert("WL_V".to_string(), tpl);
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
    assert_eq!(u.armament.firing.weapon_lock_type, WeaponLockType::LockedPermanently);
    assert_eq!(u.armament.firing.weapon_lock_slot, 1);
    assert_eq!(u.armament.firing.active_weapon_slot, 1);
    // GameLogicDispatch.cpp:614-629 — lock_type 0 is not a release: the
    // request is invalid, the permanent lock and selected slot survive.
    let invalid = CommandExecutor::new(&mut logic, 0)
        .execute_set_weapon_lock(&[id], 0, 0)
        .unwrap();
    assert!(invalid == CommandResult::InvalidCommand);
    assert_eq!(
        logic.host_object(id).unwrap().armament.firing.weapon_lock_type,
        WeaponLockType::LockedPermanently
    );
    assert_eq!(logic.host_object(id).unwrap().armament.firing.active_weapon_slot, 1);
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(
            exec.execute_release_weapon_lock(&[id], 2) == CommandResult::Success);
    }
    assert_eq!(logic.host_object(id).unwrap().armament.firing.weapon_lock_type,
        WeaponLockType::NotLocked
    );
}

#[test]
fn move_to_releases_temporary_but_not_permanent_weapon_lock() {
    // C++ GameLogicDispatch.cpp:104-106 (doMoveTo): a player move order
    // releases LOCKED_TEMPORARILY before aiMoveToPosition; permanent
    // user locks survive.
    use super::super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate, Weapon, WeaponLockType};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("WL_MV");
    tpl.add_kind_of(KindOf::Vehicle);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(200.0);
    logic.definitions.templates.insert("WL_MV".to_string(), tpl);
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
    assert_eq!(logic.host_object(id).unwrap().armament.firing.weapon_lock_type,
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
    assert_eq!(u.armament.firing.weapon_lock_type, WeaponLockType::LockedPermanently);
    assert_eq!(u.armament.firing.weapon_lock_slot, 1);
}

#[test]
fn do_weapon_locks_the_requested_secondary_slot_before_targeting() {
    use super::super::CommandExecutor;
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
    logic.definitions.templates.insert("DW_SECONDARY".to_string(), tpl);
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
    assert_eq!(unit.armament.firing.active_weapon_slot, 1);
    assert_eq!(unit.armament.firing.weapon_lock_type, WeaponLockType::LockedTemporarily);
    assert_eq!(unit.armament.firing.weapon_lock_slot, 1);
    assert_eq!(unit.targeting.target_location, Some(target));
    assert_eq!(unit.ai_state(), AIState::AttackingGround);
    assert_eq!(unit.armament.firing.max_shots_to_fire, 1);
}

// WeaponSet.cpp:1035-1064 — a temporary lock request for an installed slot
// reports success even when a permanent lock keeps its selection, so the
// dispatch still issues the attack and the locked weapon fires.
#[test]
fn do_weapon_preserves_permanent_slot_and_still_fires() {
    use super::super::CommandExecutor;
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
    assert_eq!(object.armament.firing.weapon_lock_type, WeaponLockType::LockedPermanently);
    assert_eq!(object.armament.firing.active_weapon_slot, 0);
    assert_eq!(object.ai_state(), AIState::AttackingGround);
    logic.update_combat(&[attacker], 1.0 / 30.0).unwrap();
    assert_eq!(logic.host_object(attacker).unwrap().armament.firing.last_fire_slot, 0);
    assert_eq!(logic.host_object(victim).unwrap().active_body_ledger.health.current, 83.0);
}

#[test]
fn do_weapon_uses_the_real_tertiary_slot_without_secondary_aliasing() {
    use super::super::CommandExecutor;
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
    logic.definitions.templates.insert("DW_TERTIARY".to_string(), template);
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
    assert_eq!(unit.armament.firing.active_weapon_slot, 2);
    assert_eq!(unit.armament.firing.weapon_lock_type, WeaponLockType::LockedTemporarily);
    assert_eq!(unit.armament.firing.weapon_lock_slot, 2);
    assert!(unit.fire_at(
        target,
        1.0,
        logic.timing.frame,
        &mut logic.weapons.combat_system,
        &mut logic.events.attack_events,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    ));
    assert_eq!(unit.armament.firing.last_fire_slot, 2);
    assert!((unit.armament.firing.last_fire_damage - 73.0).abs() < f32::EPSILON);
    assert_eq!(
        unit.armament.secondary_weapon
            .as_ref()
            .map(|weapon| weapon.last_fire_time),
        Some(0.0),
        "the secondary weapon must remain untouched"
    );
}

#[test]
fn do_weapon_rejects_unrepresented_slots_without_primary_fallback() {
    use super::super::CommandExecutor;
    use crate::command_system::{CommandResult, WeaponSlot, WeaponTarget};
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate, Weapon, WeaponLockType};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("DW_PRIMARY_ONLY");
    tpl.add_kind_of(KindOf::Vehicle);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(200.0);
    logic.definitions.templates.insert("DW_PRIMARY_ONLY".to_string(), tpl);
    let unit_id = logic
        .create_object("DW_PRIMARY_ONLY", Team::USA, Vec3::ZERO)
        .expect("unit");
    logic.host_object_mut(unit_id).expect("unit").armament.weapon = Some(Weapon {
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
    assert_eq!(unit.armament.firing.active_weapon_slot, 0);
    assert_eq!(unit.armament.firing.weapon_lock_type, WeaponLockType::NotLocked);
    assert_eq!(unit.targeting.target_location, None);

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
        assert_eq!(unit.targeting.target_location, None);
        assert_eq!(unit.armament.firing.weapon_lock_type, WeaponLockType::NotLocked);
    }
}

#[test]
fn do_weapon_locks_the_whole_selection_then_orders_one_group_attack() {
    // C++ GameLogicDispatch.cpp:557-582,614-633: resolve the target once,
    // lock the requested slot on EVERY member, then dispatch the shared
    // unforced group attack for the entire selection — including members
    // whose lock request failed.
    use super::super::{CommandExecutor, dispatch_test_command};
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
            assert_eq!(unit.armament.firing.weapon_lock_type, WeaponLockType::NotLocked);
            assert_eq!(unit.targeting.target, None);
            assert_eq!(unit.targeting.target_location, None);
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
                    unit.armament.firing.weapon_lock_type,
                    WeaponLockType::LockedTemporarily
                );
                assert_eq!(unit.armament.firing.weapon_lock_slot, 1);
                assert_eq!(unit.armament.firing.max_shots_to_fire, 2);
            }
            let near_unit = logic.host_object(near).unwrap();
            assert_eq!(near_unit.armament.firing.weapon_lock_type, WeaponLockType::NotLocked);
            assert_eq!(near_unit.armament.firing.active_weapon_slot, 0);
            assert_eq!(near_unit.armament.firing.max_shots_to_fire, 2);
        }
        if object_target {
            for member in [far, near, other] {
                assert_eq!(logic.host_object(member).unwrap().targeting.target, Some(victim));
            }
            logic.events.attack_events.complete_boundary();
            let events = logic.events.attack_events.take_completed();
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
                logic.host_object(far).unwrap().armament.firing.weapon_lock_type,
                WeaponLockType::LockedTemporarily,
                "the rejected command leaves the earlier temporary lock alone"
            );
        } else {
            for member in [far, near, other] {
                assert_eq!(
                    logic.host_object(member).unwrap().targeting.target_location,
                    Some(victim_pos)
                );
            }
        }
    }
}

#[test]
fn set_emoticon_stores_name_and_duration() {
    use super::super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("EM_U");
    tpl.add_kind_of(KindOf::Infantry);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(100.0);
    logic.definitions.templates.insert("EM_U".to_string(), tpl);
    let id = logic.create_object("EM_U", Team::USA, Vec3::ZERO).unwrap();
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(
            exec.execute_set_emoticon(&[id], "Emoticon_Alert", 60) == CommandResult::Success);
    }
    let u = logic.host_object(id).unwrap();
    assert_eq!(u.display.appearance.emoticon.name, "Emoticon_Alert");
    assert_eq!(u.display.appearance.emoticon.frames_left, 60);
}

#[test]
fn mine_clearing_detail_toggles_weapon_set_flag() {
    use super::super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("MC_D");
    tpl.add_kind_of(KindOf::Vehicle);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(300.0);
    logic.definitions.templates.insert("MC_D".to_string(), tpl);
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
    use super::super::CommandExecutor;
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
            .and_then(|mine| mine.effects.mine_data.as_ref())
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
            .armament.weapon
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
    assert_eq!(clearer.targeting.target_location, Some(Vec3::new(2.0, 0.0, 0.0)));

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
fn targetless_do_weapon_locks_slot_and_attacks_own_position() {
    use super::super::CommandExecutor;
    use crate::command_system::{CommandResult, WeaponSlot, WeaponTarget};
    use crate::game_logic::{AIState, GameLogic, KindOf, Team, ThingTemplate, Weapon};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("BombTruckDetonateTest");
    t.add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .set_health(200.0);
    logic.definitions.templates.insert("BombTruckDetonateTest".into(), t);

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
    assert_eq!(unit.targeting.target_location, Some(pos));
    assert_eq!(unit.armament.firing.max_shots_to_fire, 1);
}

#[test]
fn authored_and_do_command_button_dispatch_from_parsed_command_field() {
    use super::super::CommandExecutor;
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
    tank_t.construction.build_time = 5.0;
    logic.definitions.templates.insert("CustomScriptTank".into(), tank_t);

    let mut factory_t = ThingTemplate::new("CustomScriptFactory");
    factory_t
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSWarFactory)
        .add_kind_of(KindOf::Selectable)
        .set_cost(2000, 0)
        .set_health(1000.0);
    logic.definitions.templates.insert("CustomScriptFactory".into(), factory_t);

    let mut hacker_t = ThingTemplate::new("CustomScriptHacker");
    hacker_t
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    hacker_t.powers.hack_internet_ai_update = Some(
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
    logic.definitions.templates.insert("CustomScriptHacker".into(), hacker_t);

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
        factory.work.building_data = Some(Box::new(crate::game_logic::buildings::BuildingData::new(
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
    assert_eq!(logic.host_object(unit_id).unwrap().armament.firing.weapon_lock_slot, 1);

    // 2. FIRE_WEAPON (no target) via non-heuristic button name
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        let res = exec
            .execute_do_command_button(&[unit_id], "Command_CustomScriptFire", None, None)
            .unwrap();
        assert_eq!(res, CommandResult::Success);
    }
    assert_eq!(logic.host_object(unit_id).unwrap().ai_state(), AIState::AttackingGround);
    assert_eq!(logic.host_object(unit_id).unwrap().armament.firing.max_shots_to_fire, 2);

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
            .work.building_data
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
            .work.building_data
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
    assert!(logic.economy.income.hacker_income.is_hacking(hacker_id));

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
