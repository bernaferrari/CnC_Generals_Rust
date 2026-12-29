//! Actual installed Object weapon state; no fixture registry or shared clock.
use super::*;

fn passenger() -> Object {
    let mut object = Object::new(
        ThingTemplate::new("PassiveReceiptPassenger"),
        ObjectId(17),
        Team::USA,
    );
    object.restore_ai_state(AIState::Idle);
    object.transit.contained_by = Some(ObjectId(91));
    crate::fixture_content::arm_slot_with_stats(
        &mut object,
        0,
        Weapon {
            damage: 5.0,
            last_fire_time: -10.0,
            ..Weapon::default()
        },
    );
    crate::fixture_content::arm_slot_with_stats(
        &mut object,
        1,
        Weapon {
            damage: 37.0,
            last_fire_time: -10.0,
            ammo: Some(2),
            clip_size: 2,
            projectile_speed: 9.0,
            ..Weapon::default()
        },
    );
    object
}

#[test]
fn passive_exact_slot_returns_only_its_shot_and_preserves_contained_ai_and_peer() {
    let mut source = passenger();
    let peer = passenger();
    assert!(source.set_weapon_barrel_count_for_slot(1, 3));
    let barrel_before = source.weapon_barrel_cursor_for_snapshot(1);
    let mut combat = crate::game_logic::combat::CombatSystem::new();
    let mut attacks = crate::game_logic::host_attack_log::AttackEvents::default();
    let mut prior = passenger();
    assert!(prior.fire_at(
        ObjectId(3),
        1.0,
        30,
        &mut combat,
        &mut attacks,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new())
    ));
    let count = crate::game_logic::combat::pending_projectile_queue_len_for_test(&combat);
    let origin = Vec3::new(13.0, 47.0, 29.0);
    let (slot, shot) = source
        .prepare_passive_weapon_shot(
            1,
            ObjectId(7),
            1.0,
            false,
            30,
            origin,
            &mut combat.fire_sound_loop_events,
            &mut attacks,
            None,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        )
        .unwrap();
    assert_eq!(slot, 1);
    assert_eq!(shot.shooter_id, source.id);
    assert_eq!(shot.shooter_pos, origin);
    assert_eq!(shot.target_id, Some(ObjectId(7)));
    assert_eq!(shot.damage, 37.0);
    // WeaponSpeed 9 is authored per second; the shot carries the C++ per-logic-frame
    // velocity (INI::parseVelocityReal divides by LOGICFRAMES_PER_SECOND).
    assert!((shot.speed - 9.0 / 30.0).abs() < 1.0e-6, "shot.speed {}", shot.speed);
    assert_eq!(source.armament.secondary_weapon.as_deref().unwrap().ammo, Some(1));
    assert_eq!(source.armament.weapon.as_ref().unwrap().last_fire_time, -10.0);
    assert_eq!(source.ai_state(), AIState::Idle);
    assert_eq!(source.transit.contained_by, Some(ObjectId(91)));
    assert_eq!(peer.armament.secondary_weapon.as_deref().unwrap().ammo, Some(2));
    assert_eq!(
        crate::game_logic::combat::pending_projectile_queue_len_for_test(&combat),
        count
    );
    // Durable owner commit is deliberately not performed by the Object phase.
    assert_eq!(source.weapon_barrel_cursor_for_snapshot(1), barrel_before);
}

#[test]
fn passive_windup_and_rejection_keep_ammo_and_never_enter_attack_state() {
    let mut source = passenger();
    source.armament.secondary_weapon.as_deref_mut().unwrap().pre_attack_delay = 0.5;
    let mut sounds = crate::game_logic::host_fire_sound_loop_log::FireSoundLoopEvents::default();
    let mut attacks = crate::game_logic::host_attack_log::AttackEvents::default();
    let origin = Vec3::new(13.0, 47.0, 29.0);
    assert!(
        source
            .prepare_passive_weapon_shot(
                1,
                ObjectId(7),
                1.0,
                false,
                30,
                origin,
                &mut sounds,
                &mut attacks,
                None,
                &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            )
            .is_none()
    );
    assert_eq!(source.armament.secondary_weapon.as_deref().unwrap().ammo, Some(2));
    assert_eq!(source.ai_state(), AIState::Idle);
    assert!(
        source
            .prepare_passive_weapon_shot(
                1,
                ObjectId(7),
                1.5,
                false,
                45,
                origin,
                &mut sounds,
                &mut attacks,
                None,
                &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            )
            .is_some()
    );
    assert_eq!(source.armament.secondary_weapon.as_deref().unwrap().ammo, Some(1));
    assert_eq!(source.ai_state(), AIState::Idle);
    source.status.weapon.jammed = true;
    assert!(
        source
            .prepare_passive_weapon_shot(
                1,
                ObjectId(7),
                5.0,
                false,
                150,
                origin,
                &mut sounds,
                &mut attacks,
                None,
                &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            )
            .is_none()
    );
    assert_eq!(source.armament.secondary_weapon.as_deref().unwrap().ammo, Some(1));
    source.status.weapon.jammed = false;
    assert!(
        source
            .prepare_passive_weapon_shot(
                2,
                ObjectId(7),
                5.0,
                false,
                150,
                origin,
                &mut sounds,
                &mut attacks,
                None,
                &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            )
            .is_none()
    );
}

#[test]
fn invalid_passive_slot_or_rate_leaves_the_pending_shot_and_clock_intact() {
    let mut source = passenger();
    let random = game_engine::common::random_value::SessionRandom::default();
    let solo = generals_sim::weapon::WeaponBonusSet::new();
    let mut attacks = crate::game_logic::host_attack_log::AttackEvents::default();
    let mut sounds = crate::game_logic::host_fire_sound_loop_log::FireSoundLoopEvents::default();
    let mut prepare = |shooter: &mut Object, slot, rate, victim| {
        shooter.prepare_passive_shot(
            PassiveShot {
                slot,
                origin: Vec3::ZERO,
                damage_bonus: 2.0,
                pre_attack_bonus: 1.0,
                rates: [1.0, rate, 1.0],
                allow_held: true,
            },
            ShotVictim::Object(victim),
            false,
            ShotContext {
                current_time: 1.0,
                logic_frame: 30,
                sound_events: &mut sounds,
                attack_events: &mut attacks,
                content: None,
                audio: &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
                effects: &mut Default::default(),
                commit: ShotCommit::AfterDelivery {
                    solo_set: &solo,
                    random: &random,
                    projectile_team_id: None,
                },
            },
        )
    };
    let (_, shot) = prepare(&mut source, 1, 2.0, ObjectId(7)).unwrap();
    assert_eq!(shot.damage, 74.0);
    let seed = random.seed_words();
    for (slot, rate) in [
        (3, 1.0),
        (u8::MAX, 1.0),
        (1, 0.0),
        (1, f32::NAN),
        (1, f32::INFINITY),
    ] {
        assert!(prepare(&mut source, slot, rate, ObjectId(8)).is_none());
        assert_eq!(source.targeting.target, Some(ObjectId(7)));
        assert_eq!(source.armament.slot(1).unwrap().ammo, Some(2));
        assert_eq!(random.seed_words(), seed);
    }
    attacks.complete_boundary();
    assert_eq!(attacks.take_completed().len(), 1);
    let (slot, target, _) = source
        .commit_deferred_weapon_fire_after_effects(Some(&solo), Some(&random), None)
        .unwrap();
    assert_eq!((slot, target), (1, Some(ObjectId(7))));
    assert_eq!(source.armament.slot(1).unwrap().ammo, Some(1));
}

#[test]
fn invalid_bonus_change_keeps_an_authored_reload_deadline_without_rolling_rng() {
    let mut source = passenger();
    let random = game_engine::common::random_value::SessionRandom::default();
    let seed = random.seed_words();
    let weapon = source.armament.slot_mut(1).unwrap();
    weapon.next_fire_frame = 120;
    weapon.reload_started_frame = 27;
    weapon.frame_clock_active = true;
    weapon.frame_clock_status = WeaponFireStatus::ReloadingClip;
    weapon.last_bonus_rof = 1.25;
    source.on_owned_weapon_bonus_change(30, &[1.0, 0.0, 1.0], &random);
    let weapon = source.armament.slot(1).unwrap();
    assert_eq!(weapon.next_fire_frame, 120);
    assert_eq!(weapon.reload_started_frame, 27);
    assert_eq!(weapon.last_bonus_rof, 1.25);
    assert_eq!(random.seed_words(), seed);
}
