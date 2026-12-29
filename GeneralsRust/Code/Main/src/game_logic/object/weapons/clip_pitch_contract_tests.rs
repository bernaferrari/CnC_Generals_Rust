//! C++ Weapon.cpp:1880-1894,2736-2752: clip completion preserves its
//! next-shot deadline; WeaponSet.cpp:809-843 tests each actual slot.
use super::*;

fn waiting_clip(clip: f32, between: f32) -> Object {
    let mut attacker = Object::new(
        ThingTemplate::new("ClipDeadlineControl"),
        ObjectId(1),
        Team::USA,
    );
    attacker.armament.firing.last_fire_frame = 77;
    crate::fixture_content::arm_slot_with_stats(
        &mut attacker,
        0,
        Weapon {
            damage: 10.0,
            range: 200.0,
            last_fire_time: 1.0,
            clip_size: 2,
            // reloadWithBonus refilled the clip when the reload began.
            ammo: Some(2),
            clip_reload_time: clip,
            reloading_clip: true,
            reload_time: between,
            // The authored frame scheduler owns readiness: the clip deadline
            // is the fire frame (30) plus ClipReloadTime floored to frames.
            next_fire_frame: 30 + (clip * 30.0).floor() as u32,
            frame_clock_status: WeaponFireStatus::ReloadingClip,
            ..Weapon::default()
        },
    );
    attacker
}

/// Seconds-clock Weapon payload: the nested serde Weapon omits the authored
/// frame scheduler (next_fire_frame/status), which C++ Weapon::xfer keeps, so
/// the payload round-trip below can only witness the residual seconds clock.
fn waiting_clip_seconds_payload(clip: f32, between: f32) -> Object {
    let mut attacker = Object::new(
        ThingTemplate::new("ClipDeadlineControl"),
        ObjectId(1),
        Team::USA,
    );
    attacker.armament.firing.last_fire_frame = 77;
    attacker.armament.weapon = Some(Weapon {
        damage: 10.0,
        range: 200.0,
        last_fire_time: 1.0,
        clip_size: 2,
        ammo: Some(0),
        clip_reload_time: clip,
        reloading_clip: true,
        reload_time: between,
        ..Weapon::default()
    });
    attacker
}

#[test]
fn shorter_clip_deadline_stays_ready_across_refresh_and_actual_object_acceptance() {
    let mut _attack_output = crate::game_logic::host_attack_log::AttackEvents::default();

    let mut attacker = waiting_clip(0.25, 1.0);
    attacker.refresh_weapon_fire_status(1.2);
    assert_eq!(attacker.armament.firing.weapon_fire_status, WeaponFireStatus::ReloadingClip);
    assert_eq!(attacker.armament.weapon.as_ref().unwrap().ammo, Some(2));
    assert!(!attacker.can_fire_slot(0, 1.2));

    attacker.refresh_weapon_fire_status(1.25);
    assert_eq!(attacker.armament.weapon.as_ref().unwrap().ammo, Some(2));
    assert!(!attacker.armament.weapon.as_ref().unwrap().reloading_clip);
    assert_eq!(attacker.armament.firing.weapon_fire_status, WeaponFireStatus::ReadyToFire);
    assert!(attacker.can_fire_slot(0, 1.25));
    assert_eq!(
        attacker.armament.firing.last_fire_frame, 77,
        "refresh is not an accepted shot"
    );
    attacker.refresh_weapon_fire_status(1.25);
    attacker.refresh_weapon_fire_status(1.3);
    assert_eq!(attacker.armament.firing.weapon_fire_status, WeaponFireStatus::ReadyToFire);
    assert!(attacker.can_fire_slot(0, 1.3));

    // Actual Object acceptance owns its real queue. This primitive control
    // does not claim a roster tick, victim materialization, or world save.
    let mut combat = crate::game_logic::combat::CombatSystem::new();
    assert!(attacker.fire_at(
        ObjectId(2),
        1.3,
        88,
        &mut combat,
        &mut _attack_output,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new())
    ));
    assert_eq!(attacker.armament.firing.last_fire_frame, 88);
    assert_eq!(attacker.armament.weapon.as_ref().unwrap().ammo, Some(1));
    assert_eq!(attacker.armament.weapon.as_ref().unwrap().last_fire_time, 1.3);
    attacker.refresh_weapon_fire_status(1.4);
    assert_eq!(
        attacker.armament.firing.weapon_fire_status,
        WeaponFireStatus::BetweenFiringShots
    );
    assert!(!attacker.can_fire_slot(0, 1.4));
    // The accepted shot was frame 88; its 1.0s DelayBetweenShots is 30 frames,
    // so the frame scheduler reopens at frame 118 (3.93s on the seconds clock).
    attacker.refresh_weapon_fire_status(118.0 / 30.0);
    assert_eq!(attacker.armament.firing.weapon_fire_status, WeaponFireStatus::ReadyToFire);
    assert_eq!(attacker.armament.weapon.as_ref().unwrap().ammo, Some(1));
}

#[test]
fn delayed_clip_poll_retains_original_deadline_in_existing_weapon_payload() {
    let mut attacker = waiting_clip_seconds_payload(1.0, 2.0);
    attacker.refresh_weapon_fire_status(4.0);
    assert_eq!(attacker.armament.firing.weapon_fire_status, WeaponFireStatus::ReadyToFire);
    assert_eq!(attacker.armament.weapon.as_ref().unwrap().ammo, Some(2));
    assert!(!attacker.armament.weapon.as_ref().unwrap().reloading_clip);
    assert_eq!(attacker.armament.firing.last_fire_frame, 77);
    assert!(
        attacker.can_fire_slot(0, 2.0),
        "the deadline was 2.0, not the later polling time"
    );

    // Exercise the existing Weapon serde payload actually used by host saves.
    // This is not a SaveFileManager framing or whole-world restore claim.
    let bytes = generals_save::codec::encode(attacker.armament.weapon.as_ref().unwrap()).unwrap();
    let restored: Weapon = generals_save::codec::decode_exact(&bytes).unwrap();
    assert_eq!(generals_save::codec::encode(&restored).unwrap(), bytes);
    attacker.armament.weapon = Some(restored);
    attacker.refresh_weapon_fire_status(4.0);
    assert_eq!(attacker.armament.firing.weapon_fire_status, WeaponFireStatus::ReadyToFire);
    assert!(attacker.can_fire_slot(0, 2.0));
    assert_eq!(attacker.armament.weapon.as_ref().unwrap().ammo, Some(2));
}

#[test]
fn actual_secondary_pitch_definition_is_independent_of_limited_primary() {
    const PRIMARY: &str = "__RustPitchOwnedPrimary";
    const SECONDARY: &str = "__RustPitchOwnedSecondary";
    gamelogic::initialize_weapon_store().expect("actual pitch catalog initialization");
    gamelogic::weapon::with_weapon_store_mut(|store| {
        let mut primary = generals_sim::weapon::WeaponDefinition::new(PRIMARY.to_owned());
        primary.primary_damage = 100.0;
        primary.attack_range = 200.0;
        primary.min_target_pitch = (-15f32).to_radians();
        primary.max_target_pitch = 15f32.to_radians();
        store.add_weapon_template(primary);
        let mut secondary = generals_sim::weapon::WeaponDefinition::new(SECONDARY.to_owned());
        secondary.primary_damage = 10.0;
        secondary.attack_range = 200.0;
        secondary.min_target_pitch = (-90f32).to_radians();
        secondary.max_target_pitch = 90f32.to_radians();
        store.add_weapon_template(secondary);
    })
    .expect("register both actual slot definitions");
    let mut rules = ThingTemplate::new("ExactPitchControl");
    rules.set_primary_weapon_name(PRIMARY);
    rules.weapons.secondary_weapon_name = Some(SECONDARY.to_owned());
    let mut attacker = Object::new(rules, ObjectId(1), Team::USA);
    attacker.armament.weapon = Some(weapon(100.0));
    attacker.armament.secondary_weapon = Some(Box::new(weapon(10.0)));
    let mut target = Object::new(
        ThingTemplate::new("HighPitchTarget"),
        ObjectId(2),
        Team::GLA,
    );
    target.set_position(glam::Vec3::new(10.0, 50.0, 0.0));
    assert!(!attacker.is_slot_within_target_pitch(0, &target));
    assert!(attacker.is_slot_within_target_pitch(1, &target));
    assert_eq!(attacker.select_combat_weapon_slot(&target, 1.0), Some(1));
    assert_eq!(
        attacker.armament.firing.active_weapon_slot, 0,
        "selection query does not switch slot"
    );
}

/// C++ Weapon.cpp:2757 `isWithinTargetPitch`: `isContactWeapon() ||
/// !isPitchLimited()` → true before any DZ/geometry check. Contact is the
/// authored-range rule (Weapon.cpp:531), not a name heuristic.
#[test]
fn contact_range_pitch_limited_weapon_bypasses_target_pitch_like_cpp() {
    const CONTACT: &str = "__RustPitchLimitedTouch";
    let _serial = crate::game_logic::combat::tests::combat_test_guard();
    if gamelogic::system::engine_stores::try_active_services().is_none() {
        gamelogic::system::engine_stores::install_services(
            gamelogic::system::engine_stores::new_world_services(),
        );
    }
    gamelogic::initialize_weapon_store().expect("pitch catalog initialization");
    gamelogic::weapon::with_weapon_store_mut(|store| {
        let mut t = generals_sim::weapon::WeaponDefinition::new(CONTACT.to_owned());
        t.primary_damage = 10.0;
        t.attack_range = 5.0;
        t.min_target_pitch = (-15f32).to_radians();
        t.max_target_pitch = 15f32.to_radians();
        store.add_weapon_template(t);
    })
    .expect("register contact pitch-limited weapon");
    let mut rules = ThingTemplate::new("ContactPitchControl");
    rules.set_primary_weapon_name(CONTACT);
    let mut attacker = Object::new(rules, ObjectId(1), Team::USA);
    attacker.armament.weapon = Some(weapon(10.0));
    let mut target = Object::new(ThingTemplate::new("TallVictim"), ObjectId(2), Team::GLA);
    target.set_position(glam::Vec3::new(2.0, 50.0, 0.0));
    assert!(attacker.is_slot_within_target_pitch(0, &target));
    assert!(attacker.is_any_within_target_pitch_for_slots(&target, &[0]));
}
