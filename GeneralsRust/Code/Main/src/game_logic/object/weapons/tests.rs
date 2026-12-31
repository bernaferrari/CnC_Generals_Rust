use super::*;

fn weapon(damage: f32) -> Weapon {
    Weapon {
        damage,
        range: 200.0,
        last_fire_time: -10.0,
        ..Weapon::default()
    }
}

#[test]
fn auto_chooser_never_promotes_a_tertiary_weapon() {
    let mut attacker = Object::new(
        ThingTemplate::new("ThreeSlotAttacker"),
        ObjectId(1),
        Team::USA,
    );
    crate::fixture_content::arm_slot_with_stats(
        &mut attacker,
        0,
        weapon(5.0),
    );
    crate::fixture_content::arm_slot_with_stats(
        &mut attacker,
        2,
        weapon(999.0),
    );
    let mut target = Object::new(ThingTemplate::new("Target"), ObjectId(2), Team::GLA);
    target.set_position(glam::Vec3::new(50.0, 0.0, 0.0));

    assert_eq!(attacker.select_combat_weapon_slot(&target, 1.0), Some(0));

    attacker.armament.weapon = None;
    assert_eq!(
        attacker.select_combat_weapon_slot(&target, 1.0),
        None,
        "a tertiary-only unit needs an explicit player slot selection"
    );

    attacker.set_active_weapon_slot(2);
    assert_eq!(attacker.select_combat_weapon_slot(&target, 1.0), Some(2));
}

#[test]
fn unknown_weapon_slot_fails_closed() {
    let mut object = Object::new(
        ThingTemplate::new("ThreeSlotAttacker"),
        ObjectId(1),
        Team::USA,
    );
    crate::fixture_content::arm_slot_with_stats(
        &mut object,
        0,
        weapon(5.0),
    );
    assert!(object.armament.slot(99).is_none());
    assert!(object.armament.slot_mut(99).is_none());
    assert!(!object.set_weapon_lock(99, WeaponLockType::LockedPermanently));
}

#[test]
fn preferred_against_primary_infantry_beats_higher_damage_secondary() {
    // C++ WeaponSet.cpp:869-877 — Comanche cannon vs Hellfire: PRIMARY
    // PreferredAgainst INFANTRY wins even when secondary damage is larger.
    let mut attacker = Object::new(
        {
            let mut t = ThingTemplate::new("AmericaVehicleComanche");
            t.weapons.preferred_against[0] = vec![KindOf::Infantry];
            t
        },
        ObjectId(1),
        Team::USA,
    );
    crate::fixture_content::arm_slot_with_stats(
        &mut attacker,
        0,
        weapon(10.0),
    );
    crate::fixture_content::arm_slot_with_stats(
        &mut attacker,
        1,
        weapon(100.0),
    );
    let mut target = Object::new(
        {
            let mut t = ThingTemplate::new("Infantry");
            t.add_kind_of(KindOf::Infantry);
            t
        },
        ObjectId(2),
        Team::GLA,
    );
    target.set_position(glam::Vec3::new(50.0, 0.0, 0.0));
    assert_eq!(attacker.select_combat_weapon_slot(&target, 1.0), Some(0));
}

#[test]
fn preferred_against_secondary_infantry_beats_higher_damage_primary() {
    // C++ SCUD toxin: PreferredAgainst SECONDARY INFANTRY.
    let mut attacker = Object::new(
        {
            let mut t = ThingTemplate::new("GLAVehicleSCUDLauncher");
            t.weapons.preferred_against[1] = vec![KindOf::Infantry];
            t
        },
        ObjectId(1),
        Team::GLA,
    );
    crate::fixture_content::arm_slot_with_stats(
        &mut attacker,
        0,
        weapon(300.0),
    );
    crate::fixture_content::arm_slot_with_stats(
        &mut attacker,
        1,
        weapon(50.0),
    );
    let mut target = Object::new(
        {
            let mut t = ThingTemplate::new("Infantry");
            t.add_kind_of(KindOf::Infantry);
            t
        },
        ObjectId(2),
        Team::USA,
    );
    target.set_position(glam::Vec3::new(50.0, 0.0, 0.0));
    assert_eq!(attacker.select_combat_weapon_slot(&target, 1.0), Some(1));
}

#[test]
fn share_weapon_reload_time_syncs_sibling_last_fire() {
    // C++ Weapon.cpp:2655-2665 ShareWeaponReloadTime copies next-shot frame.
    let mut attacker = Object::new(
        {
            let mut t = ThingTemplate::new("SharedReload");
            t.weapons.share_weapon_reload_time = true;
            t
        },
        ObjectId(1),
        Team::USA,
    );
    attacker.armament.weapon = Some(Weapon {
        last_fire_time: 4.0,
        ..weapon(10.0)
    });
    attacker.armament.secondary_weapon = Some(Box::new(Weapon {
        last_fire_time: 0.0,
        ..weapon(10.0)
    }));
    attacker.sync_shared_weapon_reload();
    assert_eq!(attacker.armament.weapon.as_ref().unwrap().last_fire_time, 4.0);
    assert_eq!(
        attacker.armament.secondary_weapon.as_deref().unwrap().last_fire_time,
        4.0
    );
}

#[test]
fn share_weapon_reload_time_copies_firing_slot_next_shot() {
    // C++ Weapon.cpp:2655-2665: siblings wait the firing slot delay,
    // not their own DelayBetweenShots / ClipReloadTime.
    let mut attacker = Object::new(
        {
            let mut t = ThingTemplate::new("AmericaVehicleComanche");
            t.weapons.share_weapon_reload_time = true;
            t
        },
        ObjectId(1),
        Team::USA,
    );
    attacker.armament.weapon = Some(Weapon {
        last_fire_time: 4.0,
        reload_time: 0.2,
        ..weapon(10.0)
    });
    attacker.armament.secondary_weapon = Some(Box::new(Weapon {
        last_fire_time: 0.0,
        reload_time: 3.0,
        ..weapon(10.0)
    }));
    attacker.sync_shared_weapon_reload();
    let gun = attacker.armament.weapon.as_ref().unwrap();
    let pods = attacker.armament.secondary_weapon.as_deref().unwrap();
    let gun_ready = gun.last_fire_time + 0.2;
    let pods_ready = pods.last_fire_time + 3.0;
    assert!(
        (gun_ready - pods_ready).abs() < 1e-4,
        "{gun_ready} vs {pods_ready}"
    );
    assert!((gun.last_fire_time - 4.0).abs() < 1e-4);
}

#[test]
fn auto_choose_none_secondary_is_not_picked_while_primary_reloads() {
    // Retail GLAInfantry.ini Jarmen Kell WeaponSet: AutoChooseSources = SECONDARY NONE.
    let mut jarmen = ThingTemplate::new("GLAInfantryJarmenKell");
    let mut set = crate::assets::WeaponSetDefinition::default();
    set.attributes
        .insert("AutoChooseSources".to_string(), "SECONDARY NONE".to_string());
    jarmen.apply_weapon_set_definition(&set);
    let mut attacker = Object::new(jarmen, ObjectId(1), Team::GLA);
    assert!(
        !attacker.thing.template.slot_allows_auto_choose(1),
        "Jarmen secondary is AutoChooseSources NONE"
    );
    crate::fixture_content::arm_slot_with_stats(
        &mut attacker,
        0,
        Weapon {
            last_fire_time: 1.0,
            reload_time: 1.0,
            ..weapon(10.0)
        },
    );
    crate::fixture_content::arm_slot_with_stats(
        &mut attacker,
        1,
        Weapon {
            last_fire_time: -10.0,
            reload_time: 0.0,
            damage: 100.0,
            range: 200.0,
            ..Weapon::default()
        },
    );
    let mut target = Object::new(ThingTemplate::new("Tank"), ObjectId(2), Team::USA);
    target.set_position(glam::Vec3::new(50.0, 0.0, 0.0));
    assert_eq!(
        attacker.select_combat_weapon_slot(&target, 1.1),
        Some(0),
        "leftover backup keeps reloading PRIMARY; AutoChoose NONE must not snipe"
    );
}

#[test]
fn share_weapon_reload_marks_sibling_reloading_clip() {
    let mut attacker = Object::new(
        {
            let mut t = ThingTemplate::new("AmericaVehicleComanche");
            t.weapons.share_weapon_reload_time = true;
            t
        },
        ObjectId(1),
        Team::USA,
    );
    attacker.armament.weapon = Some(Weapon {
        last_fire_time: 4.0,
        clip_size: 12,
        ammo: Some(0),
        clip_reload_time: 2.0,
        reloading_clip: true,
        ..weapon(10.0)
    });
    attacker.armament.secondary_weapon = Some(Box::new(Weapon {
        last_fire_time: 0.0,
        clip_size: 8,
        ammo: Some(8),
        clip_reload_time: 10.0,
        ..weapon(40.0)
    }));
    attacker.sync_shared_weapon_reload();
    assert!(
        attacker.armament.secondary_weapon.as_deref().unwrap().reloading_clip,
        "C++ setStatus(RELOADING_CLIP) on every sibling"
    );
    assert_eq!(attacker.armament.secondary_weapon.as_deref().unwrap().ammo, Some(8));
    attacker.armament.firing.active_weapon_slot = 1;
    attacker.refresh_weapon_fire_status(4.5);
    assert!(
        attacker.armament.secondary_weapon.as_deref().unwrap().reloading_clip,
        "sibling ReloadingClip must survive getStatus refresh"
    );
    assert_eq!(attacker.armament.firing.weapon_fire_status, WeaponFireStatus::ReloadingClip);
}

#[test]
fn clip_reload_elapse_refills_and_clears_reloading() {
    let mut attacker = Object::new(ThingTemplate::new("ClipWait"), ObjectId(1), Team::USA);
    attacker.armament.weapon = Some(Weapon {
        last_fire_time: 1.0,
        clip_size: 4,
        ammo: Some(0),
        clip_reload_time: 1.0,
        reloading_clip: true,
        reload_time: 0.2,
        ..weapon(10.0)
    });
    attacker.refresh_weapon_fire_status(1.5);
    assert_eq!(attacker.armament.firing.weapon_fire_status, WeaponFireStatus::ReloadingClip);
    assert_eq!(attacker.armament.weapon.as_ref().unwrap().ammo, Some(0));
    attacker.refresh_weapon_fire_status(2.05);
    assert_eq!(attacker.armament.weapon.as_ref().unwrap().ammo, Some(4));
    assert!(!attacker.armament.weapon.as_ref().unwrap().reloading_clip);
    assert_eq!(attacker.armament.firing.weapon_fire_status, WeaponFireStatus::ReadyToFire);
}

#[test]
fn clip_reload_time_zero_is_ready_same_frame() {
    let mut attacker = Object::new(ThingTemplate::new("InstantClip"), ObjectId(1), Team::USA);
    attacker.armament.weapon = Some(Weapon {
        last_fire_time: 1.0,
        clip_size: 2,
        ammo: Some(0),
        clip_reload_time: 0.0,
        reloading_clip: true,
        reload_time: 1.0,
        ..weapon(10.0)
    });
    attacker.refresh_weapon_fire_status(1.0);
    assert_eq!(attacker.armament.weapon.as_ref().unwrap().ammo, Some(2));
    assert!(!attacker.armament.weapon.as_ref().unwrap().reloading_clip);
    assert_eq!(attacker.armament.firing.weapon_fire_status, WeaponFireStatus::ReadyToFire);
}

#[test]
fn rof_bonus_change_restarts_in_progress_reload() {
    let mut attacker = Object::new(ThingTemplate::new("RofWait"), ObjectId(1), Team::USA);
    attacker.armament.weapon = Some(Weapon {
        last_fire_time: 1.0,
        reload_time: 1.0,
        last_bonus_rof: 1.0,
        ..weapon(10.0)
    });
    attacker.armament.upgrades.weapon_bonus_veteran = true;
    let mut veteran = generals_sim::weapon::WeaponBonus::new();
    veteran.set_field(generals_sim::weapon::WeaponBonusField::RateOfFire, 1.2);
    let mut bonus_set = generals_sim::weapon::WeaponBonusSet::new();
    bonus_set.set_bonus(
        generals_sim::weapon::WeaponBonusConditionType::Veteran,
        veteran,
    );
    attacker.refresh_weapon_fire_status_with_optional_solo_set(1.5, Some(&bonus_set), None);
    let last = attacker.armament.weapon.as_ref().unwrap().last_fire_time;
    assert!(
        (last - 1.5).abs() < 1e-4,
        "C++ onWeaponBonusChange restarts the wait from now, last={last}"
    );
}

#[test]
fn weaponset_change_unlocks_unless_shared_across_sets() {
    let mut attacker = Object::new(
        ThingTemplate::new("AmericaVehicleHumvee"),
        ObjectId(1),
        Team::USA,
    );
    attacker.armament.weapon = Some(weapon(10.0));
    attacker.armament.secondary_weapon = Some(Box::new(weapon(30.0)));
    assert!(attacker.set_weapon_lock(1, WeaponLockType::LockedPermanently));
    attacker.apply_veterancy_bonuses(
        crate::game_logic::VeterancyLevel::Rookie,
        crate::game_logic::VeterancyLevel::Veteran,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        &mut crate::game_logic::VeterancyFeedback::standalone(),
    );
    assert!(!attacker.is_weapon_locked());
    assert_eq!(attacker.armament.firing.active_weapon_slot, 0);

    attacker.thing.template.weapons.weapon_lock_shared_across_sets = true;
    assert!(attacker.set_weapon_lock(1, WeaponLockType::LockedPermanently));
    attacker.apply_veterancy_bonuses(
        crate::game_logic::VeterancyLevel::Veteran,
        crate::game_logic::VeterancyLevel::Elite,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        &mut crate::game_logic::VeterancyFeedback::standalone(),
    );
    assert!(attacker.is_weapon_locked());
    assert_eq!(attacker.armament.firing.weapon_lock_slot, 1);
}

#[test]
fn stop_attack_preserves_firing_tracker_count_and_victim() {
    let mut attacker = Object::new(
        ThingTemplate::new("TrackerStopAttacker"),
        ObjectId(1),
        Team::USA,
    );
    let victim = ObjectId(2);
    attacker.armament.firing.consecutive_shot_target = Some(victim);
    attacker.armament.firing.consecutive_shots_at_target = 4;
    attacker.armament.discharge.continuous_fire_level = 1;
    attacker.armament.discharge.continuous_fire_coast_until_frame = 100;
    attacker.targeting.target = Some(victim);

    attacker.stop_attack(&mut crate::game_logic::ObjectAudio::record(&mut Vec::new()));

    // AIAttackState::onExit clears the AI victim/status, not FiringTracker
    // (AIStates.cpp:5668-5691). The tracker victim/count restart only in
    // coolDown (FiringTracker.cpp:319-321).
    assert_eq!(attacker.targeting.target, None);
    assert_eq!(attacker.armament.firing.consecutive_shot_target, Some(victim));
    assert_eq!(attacker.armament.firing.consecutive_shots_at_target, 4);
    assert_eq!(attacker.armament.discharge.continuous_fire_level, 1);
    assert_eq!(attacker.armament.discharge.continuous_fire_coast_until_frame, 100);
}

#[test]
fn retarget_inside_continuous_fire_coast_keeps_consecutive_shots() {
    let mut attacker = Object::new(
        ThingTemplate::new("ChinaGattlingTank"),
        ObjectId(1),
        Team::China,
    );
    // Explicit admitted GattlingTankGun thresholds; a bare object template
    // without Weapon.ini cannot imply a continuous-fire state machine.
    attacker.armament.discharge.continuous_fire_one_shots = 2;
    attacker.armament.discharge.continuous_fire_two_shots = 6;
    attacker.armament.firing.consecutive_shot_target = Some(ObjectId(2));
    attacker.armament.firing.consecutive_shots_at_target = 5;
    attacker.armament.discharge.continuous_fire_coast_until_frame = u32::MAX;
    attacker.record_shot_at_target(Some(ObjectId(3)), 10, 10);
    assert_eq!(attacker.armament.firing.consecutive_shots_at_target, 6);
    assert_eq!(attacker.armament.firing.consecutive_shot_target, Some(ObjectId(3)));
    assert_eq!(
        attacker.armament.discharge.continuous_fire_level, 1,
        "six shots cross One2 into MEAN, not strictly beyond Two6"
    );

    attacker.armament.discharge.continuous_fire_coast_until_frame = 0;
    attacker.record_shot_at_target(Some(ObjectId(4)), 10, 10);
    // C++ FiringTracker::shotFired (:111-131) + coolDown (:319-321):
    // block 1 crossed '> ContinuousFireOne=2' into MEAN; this retargeted
    // shot restarts at 1 < ContinuousFireOne, so it coolDown()s — the
    // demoting shot leaves no count and no victim.
    assert_eq!(attacker.armament.firing.consecutive_shots_at_target, 0);
    assert_eq!(attacker.armament.firing.consecutive_shot_target, None);
}

#[test]
fn choose_best_skips_zero_damage_unless_unresistable() {
    let mut attacker = Object::new(ThingTemplate::new("ZeroDmgChooser"), ObjectId(1), Team::USA);
    crate::fixture_content::arm_slot_with_stats(
        &mut attacker,
        0,
        weapon(0.0),
    );
    crate::fixture_content::arm_slot_with_stats(
        &mut attacker,
        1,
        weapon(10.0),
    );
    let mut target = Object::new(ThingTemplate::new("Target"), ObjectId(2), Team::GLA);
    target.set_position(glam::Vec3::new(50.0, 0.0, 0.0));
    assert_eq!(
        attacker.select_combat_weapon_slot(&target, 1.0),
        Some(1),
        "zero-damage PRIMARY is eliminated so SECONDARY wins"
    );

    const UNRES: &str = "__RustChooseBestZeroUnresistable";
    let _ = gamelogic::weapon::with_weapon_store_mut(|store| {
        let mut template = generals_sim::weapon::WeaponDefinition::new(UNRES.to_string());
        template.primary_damage = 0.0;
        template.damage_type = generals_sim::damage::DamageType::Unresistable;
        template.attack_range = 200.0;
        store.add_weapon_template(template);
    });
    attacker.thing.template.set_primary_weapon_name(UNRES);
    // The authored rule's DamageType rides with the fixture rule too.
    let backup = attacker.armament.slot(1).cloned();
    crate::fixture_content::arm_with_slot_stats_and_fields(
        &mut attacker,
        [Some(weapon(0.0)), backup, None],
        [&["DamageType = UNRESISTABLE"], &[], &[]],
    );
    assert_eq!(
        attacker.select_combat_weapon_slot(&target, 1.0),
        Some(0),
        "DAMAGE_UNRESISTABLE may keep a zero-damage slot"
    );
}

#[test]
fn choose_best_turret_aim_demotes_ready_slot() {
    let mut attacker = Object::new(ThingTemplate::new("TurretChooser"), ObjectId(1), Team::USA);
    crate::fixture_content::arm_slot_with_stats(
        &mut attacker,
        0,
        weapon(100.0),
    );
    crate::fixture_content::arm_slot_with_stats(
        &mut attacker,
        1,
        weapon(10.0),
    );
    attacker.turrets.turret_ai.turret_enabled = true;
    attacker.turrets.turret_ai.turret_substate = TurretSubState::Aim;
    attacker.turrets.turret_ai.turret_target_id = Some(ObjectId(2));
    let mut target = Object::new(ThingTemplate::new("Target"), ObjectId(2), Team::GLA);
    target.set_position(glam::Vec3::new(50.0, 0.0, 0.0));
    assert!(attacker.is_weapon_slot_on_turret_and_aiming_at_target(0, &target));
    assert!(!attacker.is_weapon_slot_on_turret_and_aiming_at_target(1, &target));
    assert_eq!(
        attacker.select_combat_weapon_slot(&target, 1.0),
        Some(1),
        "aiming turret PRIMARY is demoted so hull SECONDARY can fire"
    );
}

#[test]
fn choose_best_skips_slot_outside_target_pitch() {
    const LOFT: &str = "__RustChooseBestLoftLimited";
    gamelogic::initialize_weapon_store().expect("actual pitch catalog initialization");
    gamelogic::weapon::with_weapon_store_mut(|store| {
        let mut template = generals_sim::weapon::WeaponDefinition::new(LOFT.to_string());
        template.primary_damage = 100.0;
        template.attack_range = 200.0;
        template.min_target_pitch = (-15f32).to_radians();
        template.max_target_pitch = 15f32.to_radians();
        store.add_weapon_template(template);
    })
    .expect("register actual authored PRIMARY pitch limits");
    let mut t = ThingTemplate::new("PitchChooser");
    t.set_primary_weapon_name(LOFT);
    let mut attacker = Object::new(t, ObjectId(1), Team::USA);
    attacker.armament.weapon = Some(weapon(100.0));
    attacker.armament.secondary_weapon = Some(Box::new(weapon(10.0)));
    let mut target = Object::new(ThingTemplate::new("HighTarget"), ObjectId(2), Team::GLA);
    target.set_position(glam::Vec3::new(10.0, 50.0, 0.0));
    assert_eq!(attacker.authored_weapon_name_for_slot(0), Some(LOFT));
    assert_eq!(attacker.authored_weapon_name_for_slot(1), None);
    assert!(!attacker.is_slot_within_target_pitch(0, &target));
    assert_eq!(
        attacker.select_combat_weapon_slot(&target, 1.0),
        Some(1),
        "loft-failing PRIMARY is eliminated so SECONDARY wins"
    );
}

#[test]
fn choose_best_backup_picks_unready_valid_slot() {
    let mut attacker = Object::new(ThingTemplate::new("BackupChooser"), ObjectId(1), Team::USA);
    crate::fixture_content::arm_slot_with_stats(
        &mut attacker,
        0,
        Weapon {
            last_fire_time: 1.0,
            reload_time: 1.0,
            // Fired at frame 30; the authored 30-frame delay reopens at 60.
            next_fire_frame: 60,
            ..weapon(10.0)
        },
    );
    crate::fixture_content::arm_slot_with_stats(
        &mut attacker,
        1,
        Weapon {
            last_fire_time: 1.0,
            reload_time: 1.0,
            // Fired at frame 30; the authored 30-frame delay reopens at 60.
            next_fire_frame: 60,
            ..weapon(40.0)
        },
    );
    let mut target = Object::new(ThingTemplate::new("Target"), ObjectId(2), Team::GLA);
    target.set_position(glam::Vec3::new(50.0, 0.0, 0.0));
    assert_eq!(
        attacker.select_combat_weapon_slot(&target, 1.1),
        Some(1),
        "when every auto-choose slot is mid-reload leftover keeps the best backup"
    );
}

#[test]
fn choose_best_skips_empty_no_auto_reload_slot() {
    // C++ WeaponSet.cpp:834-836: OUT_OF_AMMO && !getAutoReloadsClip()
    // continues past the slot; leftover weapon_set.rs:732-737 ports it.
    // An empty no-auto-reload PRIMARY must not win leftover backup.
    const EMPTY: &str = "__RustChooseBestEmptyNoReload";
    let _ = gamelogic::weapon::with_weapon_store_mut(|store| {
        let mut template = generals_sim::weapon::WeaponDefinition::new(EMPTY.to_string());
        template.primary_damage = 100.0;
        template.attack_range = 200.0;
        template.reload_type = generals_sim::weapon::WeaponReloadType::NoReload;
        store.add_weapon_template(template);
    });
    let mut t = ThingTemplate::new("EmptyNoReloadChooser");
    t.set_primary_weapon_name(EMPTY);
    let mut attacker = Object::new(t, ObjectId(1), Team::USA);
    crate::fixture_content::arm_with_slot_stats_and_fields(
        &mut attacker,
        [
            Some(Weapon {
                ammo: Some(0),
                clip_size: 1,
                last_fire_time: 1.0,
                reload_time: 1.0,
                ..weapon(100.0)
            }),
            Some(Weapon {
                last_fire_time: 1.0,
                reload_time: 1.0,
                ..weapon(10.0)
            }),
            None,
        ],
        [&["AutoReloadsClip = No"], &[], &[]],
    );
    let mut target = Object::new(ThingTemplate::new("Target"), ObjectId(2), Team::GLA);
    target.set_position(glam::Vec3::new(50.0, 0.0, 0.0));
    assert_eq!(
        attacker.select_combat_weapon_slot(&target, 1.1),
        Some(1),
        "empty no-auto-reload PRIMARY is skipped so leftover backup keeps SECONDARY"
    );
}

#[test]
fn choose_best_temp_lock_keeps_unready_slot() {
    // C++ WeaponSet.cpp:782-783: isCurWeaponLocked → keep current slot.
    // Reloading FireWeapon/flashbang/snipe must not fall through to PRIMARY.
    let mut attacker = Object::new(
        ThingTemplate::new("AmericaInfantryRanger"),
        ObjectId(1),
        Team::USA,
    );
    crate::fixture_content::arm_slot_with_stats(
        &mut attacker,
        0,
        Weapon {
            last_fire_time: -10.0,
            reload_time: 0.0,
            ..weapon(5.0)
        },
    );
    crate::fixture_content::arm_slot_with_stats(
        &mut attacker,
        1,
        Weapon {
            last_fire_time: 1.0,
            reload_time: 1.0,
            ammo: Some(0),
            clip_size: 1,
            ..weapon(35.0)
        },
    );
    assert!(attacker.set_weapon_lock(1, WeaponLockType::LockedTemporarily));
    let mut target = Object::new(
        {
            let mut t = ThingTemplate::new("Infantry");
            t.add_kind_of(KindOf::Infantry);
            t
        },
        ObjectId(2),
        Team::GLA,
    );
    target.set_position(glam::Vec3::new(50.0, 0.0, 0.0));
    assert_eq!(
        attacker.select_combat_weapon_slot(&target, 1.1),
        Some(1),
        "temp-locked reloading SECONDARY must wait, not auto-choose PRIMARY"
    );
}

#[test]
fn choose_best_ground_resets_primary_unless_locked() {
    let mut attacker = Object::new(
        ThingTemplate::new("AmericaVehicleHumvee"),
        ObjectId(1),
        Team::USA,
    );
    crate::fixture_content::arm_slot_with_stats(
        &mut attacker,
        0,
        weapon(10.0),
    );
    crate::fixture_content::arm_slot_with_stats(
        &mut attacker,
        1,
        weapon(30.0),
    );
    attacker.set_active_weapon_slot(1);
    assert_eq!(attacker.choose_best_ground_slot(), 0);
    attacker.leftover_choose_best_reset_primary_for_ground();
    assert_eq!(attacker.armament.firing.active_weapon_slot, 0);

    assert!(attacker.set_weapon_lock(1, WeaponLockType::LockedTemporarily));
    assert_eq!(attacker.choose_best_ground_slot(), 1);
    attacker.leftover_choose_best_reset_primary_for_ground();
    assert_eq!(attacker.armament.firing.active_weapon_slot, 1);
    assert_eq!(attacker.armament.firing.weapon_lock_slot, 1);
}

#[path = "clip_pitch_contract_tests.rs"]
mod clip_pitch_contract_tests;

#[test]
fn weapon_slot_picks_controlling_turret_primary_then_alt() {
    // C++ AIUpdate.cpp:756-770 getWhichTurretForWeaponSlot: first TurretAI whose
    // TurretAI::isWeaponSlotOnTurret(wslot) holds wins (MAIN before ALT).
    use crate::game_logic::object::turret_runtime::HostTurretExtra;
    let mut obj = Object::new(ThingTemplate::new("DualTurret"), ObjectId(1), Team::USA);
    obj.turrets.turret_runtime.has_authored_turret = true;
    obj.turrets.turret_runtime.controlled_weapon_slots = 0b001; // PRIMARY
    assert_eq!(obj.which_turret_for_weapon_slot(0), TurretType::Primary);
    assert_eq!(obj.which_turret_for_weapon_slot(1), TurretType::Invalid);
    assert!(!obj.is_weapon_slot_on_turret(1));

    let mut alt = HostTurretExtra::default();
    alt.has_authored_turret = true;
    alt.controlled_weapon_slots = 0b110; // SECONDARY | TERTIARY
    obj.turrets.alt_turret_runtime = Some(Box::new(alt));
    assert_eq!(obj.which_turret_for_weapon_slot(0), TurretType::Primary);
    assert_eq!(obj.which_turret_for_weapon_slot(1), TurretType::Secondary);
    assert_eq!(obj.which_turret_for_weapon_slot(2), TurretType::Secondary);
    assert!(obj.is_weapon_slot_on_turret(1), "alt turret controls slot 1");

    // Overlap: MAIN wins (loop order i=0 first).
    obj.turrets.turret_runtime.controlled_weapon_slots = 0b011;
    assert_eq!(obj.which_turret_for_weapon_slot(1), TurretType::Primary);
    assert_eq!(obj.which_turret_for_weapon_slot(7), TurretType::Invalid);
}

#[test]
fn avenger_air_preference_keys_on_authored_secondary_not_template_name() {
    use crate::game_logic::host_avenger::{AVENGER_AIR_LASER_DUMMY, is_avenger_template};
    let air = |d: f32| Weapon {
        can_target_air: true,
        ..weapon(d)
    };
    let mut aircraft_template = ThingTemplate::new("Target");
    aircraft_template
        .add_kind_of(KindOf::Aircraft)
        .add_kind_of(KindOf::Vehicle);
    let mut aircraft = Object::new(aircraft_template, ObjectId(2), Team::GLA);
    aircraft.status.airborne_target = true;
    aircraft.set_position(glam::Vec3::new(50.0, 0.0, 0.0));

    // Clone with the authored Avenger WeaponSet but a non-Avenger name.
    let name = "AmericaVehicleCloneAirDefense";
    assert!(!is_avenger_template(name));
    let mut tpl = ThingTemplate::new(name);
    tpl.set_secondary_weapon_name(AVENGER_AIR_LASER_DUMMY);
    let mut clone = Object::new(tpl, ObjectId(1), Team::USA);
    // Both slots in one WeaponSet: arming slot 0 alone would re-author the
    // template's SECONDARY name away before slot 1 binds it.
    crate::fixture_content::arm_with_slot_stats(
        &mut clone,
        [Some(air(50.0)), Some(air(5.0)), None],
    );
    assert_eq!(
        clone.select_combat_weapon_slot(&aircraft, 1.0),
        Some(1),
        "authored AvengerAirLaserDummy SECONDARY must win vs air"
    );

    // Avenger-named template without the authored air laser gets no peel.
    let mut named = Object::new(ThingTemplate::new("AmericaTankAvenger"), ObjectId(3), Team::USA);
    crate::fixture_content::arm_slot_with_stats(
        &mut named,
        0,
        air(50.0),
    );
    crate::fixture_content::arm_slot_with_stats(
        &mut named,
        1,
        air(5.0),
    );
    assert_eq!(named.select_combat_weapon_slot(&aircraft, 1.0), Some(0));
}

#[test]
fn weapon_status_replaces_only_the_phase_and_survives_model_refresh() {
    use crate::game_logic::WeaponFireStatus::*;
    use crate::game_logic::host_enum_table_residual::WeaponPhaseMasks;

    let mut obj = Object::new(ThingTemplate::new("WeaponPhases"), ObjectId(1), Team::USA);
    let all = WeaponPhaseMasks::ALL.combined();
    obj.status.attacking = true;
    for slot in [0, 1, 2, 255] {
        obj.armament.firing.active_weapon_slot = slot;
        let masks = WeaponPhaseMasks::for_slot(slot);
        for (status, firing, expected) in [
            (PreAttack, true, masks.preattack),
            (BetweenFiringShots, true, masks.between),
            (ReloadingClip, false, masks.reloading),
            (ReadyToFire, true, masks.firing),
            (ReadyToFire, false, 0),
            (OutOfAmmo, false, 0),
            (OutOfAmmo, true, masks.firing),
        ] {
            obj.armament.firing.weapon_fire_status = status;
            obj.status.weapon.firing = firing;
            obj.model_condition_bits = u128::MAX;
            obj.sync_weapon_model_conditions_from_status();
            assert_eq!(obj.model_condition_bits, !all | expected);
            obj.refresh_model_condition_bits();
            assert_eq!(obj.model_condition_bits & all, expected);
        }
    }
}
