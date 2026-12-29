use super::*;

/// C++ AIAttackState::onEnter (AIStates.cpp:5477-5479): sleep mood returns
/// STATE_SUCCESS without attacking, not failure.
#[test]
fn attack_state_enter_succeeds_without_attacking_when_sleep_mood() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    let mut logic = GameLogic::new();
    // AIUpdate.cpp:4287-4325: only an AI controlling player carries mood bits.
    logic.add_player(crate::game_logic::Player::new(1, Team::USA, "SleepAI", false));
    let mut at = ThingTemplate::new("SleepA");
    at.add_kind_of(KindOf::Infantry);
    let aid = ObjectId(2412);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.owner_player_id = Some(1);
        o.set_ai_attitude_i8(-2);
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 50.0,
                damage: 10.0,
                can_target_ground: true,
                ..Default::default()
            },
        );
        o
    });
    let mut vt = ThingTemplate::new("SleepV");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(2413);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o
    });
    assert_eq!(
        logic.attack_state_enter(aid, vid),
        AttackMachineResult::Success
    );
    assert_eq!(logic.objects[&aid].targeting.target, None, "sleep mood never targets");
}

#[test]
fn able_to_attack_possible_in_range_enemy() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("AtaA");
    at.add_kind_of(KindOf::Infantry);
    let aid = ObjectId(2301);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.set_position(Vec3::ZERO);
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 100.0,
                damage: 10.0,
                ..Default::default()
            },
        );
        o
    });
    let mut vt = ThingTemplate::new("AtaV");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(2302);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.set_position(Vec3::new(20.0, 0.0, 0.0));
        o
    });
    let r = logic.get_able_to_attack_specific_object(aid, vid, AbleToAttackType::NewTarget, false);
    assert_eq!(r, CanAttackResult::Possible);
}

#[test]
fn jarmen_rifle_mode_has_no_vehicle_attack_cursor() {
    use crate::game_logic::{
        AbleToAttackType, CanAttackResult, KindOf, Object, ObjectId, Team, ThingTemplate, Weapon,
    };
    use crate::fixture_content::FixtureWeapon;
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut jt = ThingTemplate::new("GLAInfantryJarmenKell");
    jt.add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Hero)
        .add_kind_of(KindOf::Attackable)
        .set_primary_weapon_name("GLAJarmenKellRifle")
        .set_secondary_weapon_name("GLAJarmenKellVehiclePilotSniperRifle");
    let jid = ObjectId(2321);
    logic.objects.insert(jid, {
        let mut o = Object::new(jt, jid, Team::GLA);
        o.set_position(Vec3::ZERO);
        // Retail Jarmen Kell: SNIPER rifle PRIMARY, KILL_PILOT SECONDARY.
        crate::fixture_content::arm(
            &mut o,
            &[
                FixtureWeapon::new("GLAJarmenKellRifle")
                    .damage(180.0)
                    .range(225.0)
                    .damage_type("SNIPER"),
                FixtureWeapon::new("GLAJarmenKellVehiclePilotSniperRifle")
                    .damage(1.0)
                    .range(225.0)
                    .damage_type("KILL_PILOT"),
            ],
        );
        o.armament.firing.active_weapon_slot = 0;
        o
    });
    let mut tank_t = ThingTemplate::new("GLATankScorpion");
    tank_t
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Attackable)
        .set_health(400.0);
    let tid = ObjectId(2322);
    logic.objects.insert(tid, {
        let mut o = Object::new(tank_t, tid, Team::USA);
        o.set_position(Vec3::new(40.0, 0.0, 0.0));
        o
    });
    let r = logic.get_able_to_use_weapon_against_target(
        jid,
        Some(tid),
        None,
        AbleToAttackType::NewTarget,
    );
    assert_eq!(
        r,
        CanAttackResult::InvalidShot,
        "rifle-mode Jarmen must not get a tank cursor via KILLPILOT"
    );

    logic.objects.get_mut(&jid).unwrap().armament.firing.weapon_lock_type =
        crate::game_logic::WeaponLockType::LockedPermanently;
    logic.objects.get_mut(&jid).unwrap().armament.firing.weapon_lock_slot = 1;
    let r_snipe = logic.get_able_to_use_weapon_against_target(
        jid,
        Some(tid),
        None,
        AbleToAttackType::NewTarget,
    );
    assert!(
        matches!(
            r_snipe,
            CanAttackResult::Possible | CanAttackResult::PossibleAfterMoving
        ),
        "snipe-mode lock must still allow the vehicle cursor, got {r_snipe:?}"
    );
}

#[test]
fn player_attack_command_uses_weaponset_target_legality_before_stamping_target() {
    use crate::game_logic::{
        KindOf, Object, ObjectId, Team, ThingTemplate, Weapon, WeaponLockType,
    };
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let attacker_id = ObjectId(2310);
    let mut attacker_template = ThingTemplate::new("PlayerAttackMaskSource");
    attacker_template.add_kind_of(KindOf::Infantry);
    logic.objects.insert(attacker_id, {
        let mut attacker = Object::new(attacker_template, attacker_id, Team::USA);
        attacker.set_position(Vec3::ZERO);
        crate::fixture_content::arm_with_stats(
            &mut attacker,
            crate::game_logic::Weapon {
                range: 100.0,
                damage: 10.0,
                can_target_ground: true,
                can_target_air: false,
                ..Default::default()
            },
        );
        attacker
    });

    let target_id = ObjectId(2311);
    let mut target_template = ThingTemplate::new("PlayerAttackMaskTarget");
    target_template
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Unattackable);
    logic.objects.insert(target_id, {
        let mut target = Object::new(target_template, target_id, Team::GLA);
        target.set_position(Vec3::new(10.0, 0.0, 0.0));
        target
    });

    // The command boundary, not just AI target acquisition, must reject a
    // target C++ marks UNATTACKABLE. Force attack cannot override it either.
    assert!(
        !logic
            .unit_command_attack(attacker_id, target_id)
            .expect("valid attack command fixture")
    );
    assert!(
        !logic
            .unit_command_force_attack(attacker_id, target_id)
            .unwrap()
    );
    assert_eq!(logic.objects[&attacker_id].targeting.target, None);

    let target = logic.objects.get_mut(&target_id).unwrap();
    target.template_mut().kind_of.remove(&KindOf::Unattackable);
    target.template_mut().add_kind_of(KindOf::Projectile);

    // A hand-authored ground-only weapon is not silently promoted to
    // AntiProjectile by the command route.
    assert!(
        !logic
            .unit_command_attack(attacker_id, target_id)
            .expect("valid attack command fixture")
    );
    assert_eq!(logic.objects[&attacker_id].targeting.target, None);

    let target = logic.objects.get_mut(&target_id).unwrap();
    target.template_mut().kind_of.remove(&KindOf::Projectile);
    assert!(
        logic
            .unit_command_attack(attacker_id, target_id)
            .expect("valid attack command fixture")
    );
    assert_eq!(logic.objects[&attacker_id].targeting.target, Some(target_id));

    // Literal C++ chain for a locked mismatched slot: admission aggregates
    // the set-wide anti-mask (m_totalAntiMask, WeaponSet.cpp:670) and
    // estimates damage with no per-slot anti-mask gate (:698-712), so even a
    // locked air-only PRIMARY is admitted against a ground target. The
    // per-slot gate exists only in chooseBestWeaponForTarget (:839), which
    // returns TRUE by fiat when a weapon is locked (:782-783). No firing-path
    // anti-mask check exists anywhere in C++: weapon locks trust INI authors
    // not to author mismatched configurations.
    let attacker = logic.objects.get_mut(&attacker_id).unwrap();
    attacker.clear_target(&mut crate::game_logic::ObjectAudio::record(&mut Vec::new()));
    // Re-author the set: air-only PRIMARY, ground SECONDARY.
    crate::fixture_content::arm_with_slot_stats(
        attacker,
        [
            Some(Weapon {
                range: 100.0,
                damage: 10.0,
                can_target_ground: false,
                can_target_air: true,
                ..Default::default()
            }),
            Some(Weapon {
                range: 100.0,
                damage: 10.0,
                can_target_ground: true,
                can_target_air: false,
                ..Default::default()
            }),
            None,
        ],
    );
    assert!(attacker.set_weapon_lock(0, WeaponLockType::LockedPermanently));
    let _ = attacker;
    // Per the literal C++ chain documented above, the locked mismatched
    // attack is ADMITTED at the command boundary and the target is stamped.
    assert!(
        logic
            .unit_command_attack(attacker_id, target_id)
            .expect("valid attack command fixture")
    );
    assert_eq!(logic.objects[&attacker_id].targeting.target, Some(target_id));
    logic
        .objects
        .get_mut(&attacker_id)
        .unwrap()
        .clear_target(&mut crate::game_logic::ObjectAudio::record(&mut Vec::new()));
    logic
        .objects
        .get_mut(&attacker_id)
        .unwrap()
        .release_weapon_lock(WeaponLockType::LockedPermanently);
    assert!(
        logic
            .unit_command_attack(attacker_id, target_id)
            .expect("valid attack command fixture")
    );
}

#[test]
fn host_direct_attack_authority_does_not_bypass_weaponset_target_legality() {
    use crate::game_logic::{KindOf, Object, ObjectId, Player, Team, ThingTemplate, Weapon};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "Local", true));

    let attacker_id = ObjectId(2330);
    let mut attacker_template = ThingTemplate::new("HostAttackMaskSource");
    attacker_template.add_kind_of(KindOf::Infantry);
    logic.objects.insert(attacker_id, {
        let mut object = Object::new(attacker_template, attacker_id, Team::USA);
        object.set_position(Vec3::ZERO);
        // C++ commands only reach units whose controlling player issued them
        // (command_attack filters selection by owner_player_id).
        object.owner_player_id = Some(0);
        crate::fixture_content::arm_with_stats(
            &mut object,
            crate::game_logic::Weapon {
                range: 100.0,
                damage: 10.0,
                can_target_ground: true,
                ..Default::default()
            },
        );
        object
    });

    let target_id = ObjectId(2331);
    let mut target_template = ThingTemplate::new("HostAttackMaskTarget");
    target_template
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Unattackable);
    logic.objects.insert(target_id, {
        let mut object = Object::new(target_template, target_id, Team::GLA);
        object.set_position(Vec3::new(10.0, 0.0, 0.0));
        object
    });
    logic
        .roster.players
        .get_mut(&0)
        .expect("local player")
        .selected_objects
        .push(attacker_id);

    // `host_command_attack` reaches this `command_attack` authority, rather
    // than the unit-command helper.  It must still reject the C++ victim
    // override before setting any target/path state.
    logic.command_attack(0, target_id);
    assert_eq!(logic.objects[&attacker_id].targeting.target, None);

    logic
        .objects
        .get_mut(&target_id)
        .expect("target")
        .template_mut()
        .kind_of
        .remove(&KindOf::Unattackable);
    logic.command_attack(0, target_id);
    assert_eq!(logic.objects[&attacker_id].targeting.target, Some(target_id));
}

#[test]
fn able_to_attack_after_moving_when_oor() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("AtaA2");
    at.add_kind_of(KindOf::Vehicle);
    let aid = ObjectId(2303);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.set_position(Vec3::ZERO);
        o.movement.max_speed = 10.0;
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 30.0,
                damage: 10.0,
                can_target_ground: true,
                can_target_air: true,
                ..Default::default()
            },
        );
        o
    });
    let mut vt = ThingTemplate::new("AtaV2");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(2304);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.set_position(Vec3::new(200.0, 0.0, 0.0));
        o
    });
    let r = logic.get_able_to_attack_specific_object(aid, vid, AbleToAttackType::NewTarget, false);
    assert_eq!(r, CanAttackResult::PossibleAfterMoving);
}

#[test]
fn able_to_attack_rejects_self() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("AtaA3");
    at.add_kind_of(KindOf::Infantry);
    let aid = ObjectId(2305);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 50.0,
                ..Default::default()
            },
        );
        o
    });
    let r = logic.get_able_to_attack_specific_object(aid, aid, AbleToAttackType::NewTarget, false);
    assert_eq!(r, CanAttackResult::NotPossible);
}

#[test]
fn able_to_attack_stealth_blocks_unless_force() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("AtaA4");
    at.add_kind_of(KindOf::Infantry);
    let aid = ObjectId(2306);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.set_position(glam::Vec3::ZERO);
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 50.0,
                damage: 10.0,
                can_target_ground: true,
                can_target_air: true,
                ..Default::default()
            },
        );
        o
    });
    let mut vt = ThingTemplate::new("AtaV4");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(2307);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.set_position(glam::Vec3::new(10.0, 0.0, 0.0));
        o.set_status_stealthed(true);
        o.set_status_detected(false);
        o
    });
    assert_eq!(
        logic.get_able_to_attack_specific_object(aid, vid, AbleToAttackType::NewTarget, false),
        CanAttackResult::NotPossible
    );
    // Force + same owner not required — force still blocked by stealth unless
    // IGNORING_STEALTH or disguised. C++ force alone does not ignore stealth
    // for normal units.
    assert_eq!(
        logic.get_able_to_attack_specific_object(aid, vid, AbleToAttackType::NewTargetForced, true),
        CanAttackResult::NotPossible
    );
    logic.objects.get_mut(&aid).unwrap().status.weapon.ignoring_stealth = true;
    assert_eq!(
        logic.get_able_to_attack_specific_object(aid, vid, AbleToAttackType::NewTarget, false),
        CanAttackResult::Possible
    );
}

#[test]
fn able_to_attack_uses_disguised_target_apparent_team_before_real_owner() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let attacker_id = ObjectId(2314);
    let mut attacker_template = ThingTemplate::new("DisguiseTargetAttacker");
    attacker_template.add_kind_of(KindOf::Infantry);
    logic.objects.insert(attacker_id, {
        let mut attacker = Object::new(attacker_template, attacker_id, Team::USA);
        attacker.set_position(Vec3::ZERO);
        crate::fixture_content::arm_with_stats(
            &mut attacker,
            crate::game_logic::Weapon {
                range: 100.0,
                damage: 10.0,
                can_target_ground: true,
                ..Default::default()
            },
        );
        attacker
    });

    let victim_id = ObjectId(2315);
    let mut victim_template = ThingTemplate::new("DisguisedBombTruck");
    victim_template
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Disguiser);
    logic.objects.insert(victim_id, {
        let mut victim = Object::new(victim_template, victim_id, Team::GLA);
        victim.set_position(Vec3::new(10.0, 0.0, 0.0));
        victim.set_status_stealthed(true);
        victim.set_status_detected(false);
        victim.set_status_disguised(true);
        victim.sensors.disguise.shown_team = Some(Team::USA);
        victim
    });

    // C++ WeaponSet uses the disguised controller while the truck is hidden.
    // An ordinary USA order must not target something presented as USA merely
    // because its underlying owner remains GLA.
    assert_eq!(
        logic.get_able_to_attack_specific_object(
            attacker_id,
            victim_id,
            AbleToAttackType::NewTarget,
            true,
        ),
        CanAttackResult::NotPossible
    );

    // The explicit C++ force-attack disguise exception still permits the
    // order, just as force fire can reveal a bomb truck.
    assert_eq!(
        logic.get_able_to_attack_specific_object(
            attacker_id,
            victim_id,
            AbleToAttackType::NewTargetForced,
            true,
        ),
        CanAttackResult::Possible
    );
}

#[test]
fn cannot_possibly_attack_same_team() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("CpA");
    at.add_kind_of(KindOf::Infantry);
    let aid = ObjectId(2203);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 50.0,
                ..Default::default()
            },
        );
        o
    });
    let mut vt = ThingTemplate::new("CpV");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(2204);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::USA);
        o
    });
    // C++ WeaponSet.cpp getAbleToAttackSpecificObject: the non-enemy
    // rejection is explicitly player-command-only — "If scripts or AI order
    // attacks, they don't care about relationships (and fixes broken
    // scripts)". A player-ordered attack on an ally is NOT_POSSIBLE...
    assert!(matches!(
        logic.get_able_to_attack_specific_object(
            aid,
            vid,
            crate::game_logic::AbleToAttackType::NewTarget,
            true,
        ),
        crate::game_logic::CanAttackResult::NotPossible
    ));
    // ...but the AI-command admission of the same ally victim is deliberate
    // C++ leniency. Enemy-only filtering lives in target selection
    // (PartitionFilterLiveMapEnemies / find_closest_enemy), not admission.
    assert!(matches!(
        logic.get_able_to_attack_specific_object(
            aid,
            vid,
            crate::game_logic::AbleToAttackType::NewTarget,
            false,
        ),
        crate::game_logic::CanAttackResult::Possible
            | crate::game_logic::CanAttackResult::PossibleAfterMoving
    ));
    // Forced attacks are admitted for both command sources.
    assert!(!logic.cannot_possibly_attack_object(aid, vid, true)); // force
}

#[test]
fn cannot_possibly_attack_stealthed_undetected() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("StA");
    at.add_kind_of(KindOf::Infantry);
    let aid = ObjectId(2205);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 50.0,
                ..Default::default()
            },
        );
        o
    });
    let mut vt = ThingTemplate::new("StV");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(2206);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.set_status_stealthed(true);
        o.set_status_detected(false);
        o
    });
    assert!(logic.cannot_possibly_attack_object(aid, vid, false));
    logic
        .objects
        .get_mut(&vid)
        .unwrap()
        .set_status_detected(true);
    assert!(!logic.cannot_possibly_attack_object(aid, vid, false));
}
