use super::*;

#[test]
fn combat_fire_without_kill_still_spawns_muzzle_particle() {
    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);

    let attacker_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("attacker");
    let target_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(10.0, 0.0, 0.0))
        .expect("target");

    {
        let attacker = game_logic
            .host_object_mut(attacker_id)
            .expect("attacker exists");
        // C++ plays a muzzle effect only from an authored FireFX: author one.
        crate::fixture_content::arm_with_slot_stats_and_fields(
            attacker,
            [
                Some(crate::game_logic::Weapon {
                    damage: 1.0,
                    range: 200.0,
                    reload_time: 0.0,
                    projectile_speed: 0.0,
                    ..Default::default()
                }),
                None,
                None,
            ],
            [&["FireFX = FX_FixtureMuzzleFlash"], &[], &[]],
        );
        attacker.attack_target(
            target_id,
            0,
            &mut crate::game_logic::host_attack_log::AttackEvents::default(),
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }

    game_logic.timing.frame = 30;
    let _ = game_logic.update_combat(&[attacker_id, target_id], LOGIC_FRAME_TIMESTEP);

    assert!(
        game_logic.host_object(target_id).is_some(),
        "target should survive low damage"
    );
    assert_eq!(
        game_logic
            .combat_particles()
            .systems_of_kind(CombatParticleKind::WeaponMuzzleFlash)
            .len(),
        1
    );
    let muzzle = game_logic
        .combat_particles()
        .systems_of_kind(CombatParticleKind::WeaponMuzzleFlash)[0];
    assert_eq!(muzzle.template_name, "FX_FixtureMuzzleFlash");
    assert_eq!(muzzle.source_object, Some(attacker_id));
}

#[test]
fn combat_fire_queues_authored_fire_sound_audio_event() {
    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    // C++ FiringTracker::shotFired plays the WeaponTemplate's authored
    // FireSound (FiringTracker.cpp:144-155, Weapon.h:678). Bind a retail
    // weapon name so the store resolves the authored event; the generic
    // arm (no weapon name) must stay silent (AHSV_NoSound,
    // GameAudio.cpp:384-386).
    game_logic
        .definitions.templates
        .get_mut("TestTank")
        .expect("TestTank template")
        .set_primary_weapon_name(crate::game_logic::weapon_bootstrap::TANK_HUNTER_PRIMARY_WEAPON);

    let attacker_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("attacker");
    let target_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(10.0, 0.0, 0.0))
        .expect("target");

    {
        let (attacker, attack_events) = game_logic
            .host_object_and_attack_events_mut(attacker_id)
            .expect("attacker exists");
        attacker.attack_target(
            target_id,
            0,
            attack_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }

    game_logic.timing.frame = 30;
    game_logic.queued_audio_events.clear();
    let _ = game_logic.update_combat(&[attacker_id, target_id], LOGIC_FRAME_TIMESTEP);

    let expected_authored = crate::game_logic::weapon_bootstrap::host_fire_sound_for_weapon_name(
        crate::game_logic::weapon_bootstrap::TANK_HUNTER_PRIMARY_WEAPON,
    );
    assert!(
        !expected_authored.is_empty(),
        "TankHunter store must resolve an authored FireSound"
    );
    let fire_events: Vec<_> = game_logic
        .queued_audio_events
        .iter()
        .filter(|e| e.event_type == expected_authored)
        .collect();
    assert!(
        !fire_events.is_empty(),
        "weapon fire must queue the authored FireSound {expected_authored:?}, got {:?}",
        game_logic
            .queued_audio_events
            .iter()
            .map(|e| e.event_type.as_str())
            .collect::<Vec<_>>()
    );
    let fire = fire_events[0];
    assert_eq!(fire.object_id, Some(attacker_id));
    assert!(
        fire.position.is_some(),
        "weapon fire audio must be positional"
    );
    assert!(
        fire.priority > 0,
        "weapon fire audio priority must be non-zero"
    );
    assert!(
        game_logic
            .queued_audio_events
            .iter()
            .all(|e| e.event_type != "WeaponFire" && e.event_type != "UnitHeal"),
        "invented generic tokens must never be queued, got {:?}",
        game_logic
            .queued_audio_events
            .iter()
            .map(|e| e.event_type.as_str())
            .collect::<Vec<_>>()
    );
}

#[test]
fn combat_fire_without_authored_fire_sound_queues_no_audio_token() {
    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);

    let attacker_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("attacker");
    let target_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(10.0, 0.0, 0.0))
        .expect("target");

    {
        let (attacker, attack_events) = game_logic
            .host_object_and_attack_events_mut(attacker_id)
            .expect("attacker exists");
        crate::fixture_content::arm_with_stats(
            attacker,
            crate::game_logic::Weapon {
                damage: 1.0,
                range: 200.0,
                reload_time: 0.0,
                ..Default::default()
            },
        );
        attacker.attack_target(
            target_id,
            0,
            attack_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }

    game_logic.timing.frame = 30;
    game_logic.queued_audio_events.clear();
    let _ = game_logic.update_combat(&[attacker_id, target_id], LOGIC_FRAME_TIMESTEP);

    // No weapon template name → no authored FireSound → C++ AHSV_NoSound
    // (GameAudio.cpp:384-386): the shot must not queue any audio token.
    assert!(
        game_logic.queued_audio_events.is_empty(),
        "unauthored weapon fire must be silent, got {:?}",
        game_logic
            .queued_audio_events
            .iter()
            .map(|e| e.event_type.as_str())
            .collect::<Vec<_>>()
    );
}

#[test]
fn weapon_discharge_world_tick_combat_preserves_preadvance_barrel_and_freezes_once() {
    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);

    let attacker_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("attacker");
    let target_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(10.0, 0.0, 0.0))
        .expect("target");
    {
        let (attacker, attack_events) = game_logic
            .host_object_and_attack_events_mut(attacker_id)
            .expect("attacker exists");
        crate::fixture_content::arm_with_stats(
            attacker,
            crate::game_logic::Weapon {
                damage: 1.0,
                range: 200.0,
                reload_time: 0.0,
                ..Default::default()
            },
        );
        attacker.attack_target(
            target_id,
            0,
            attack_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        assert!(attacker.set_weapon_barrel_count_for_slot(0, 3));
        attacker.armament.firing.weapon_instances[0].current_barrel = 2;
        attacker.armament.firing.weapon_instances[0].shots_left_on_barrel = 1;
    }

    game_logic.timing.frame = 30;
    let _ = game_logic.update_combat(&[attacker_id, target_id], LOGIC_FRAME_TIMESTEP);

    let attacker = game_logic
        .host_object(attacker_id)
        .expect("attacker remains");
    assert_eq!(
        attacker.weapon_discharge_marker(),
        WeaponDischargeMarker {
            sequence: 1,
            weapon_slot: 0,
            fired_barrel: 2,
            logic_frame: 30,
        }
    );
    assert_eq!(
        attacker
            .weapon_barrel_state_for_slot(0)
            .expect("primary cursor")
            .current_barrel,
        3,
        "C++ retains the raw post-last-shot cursor until the next pre-fire topology guard"
    );

    let frozen =
        crate::presentation_frame::PresentationFrame::try_publish(&mut game_logic, 0, None, false).unwrap();
    assert!(frozen.events.iter().any(|event| matches!(
        event,
        crate::presentation_frame::PresentationEvent::WeaponDischarged {
            source,
            weapon_slot: 0,
            fired_barrel: 2,
            sequence: 1,
            logic_frame: 30,
            ..
        } if *source == attacker_id
    )));
    assert!(
        crate::presentation_frame::PresentationFrame::try_publish(&mut game_logic, 0, None, false).unwrap()
            .events
            .iter()
            .all(|event| !matches!(
                event,
                crate::presentation_frame::PresentationEvent::WeaponDischarged { .. }
            )),
        "the transient accepted-discharge log must freeze once rather than replay"
    );
}

#[test]
fn combat_kill_does_not_queue_invented_unit_die() {
    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);

    let attacker_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("attacker");
    let target_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(10.0, 0.0, 0.0))
        .expect("target");

    {
        let attacker = game_logic
            .host_object_mut(attacker_id)
            .expect("attacker exists");
        arm_attacker_then_attack(attacker, target_id, 9999.0);
    }
    {
        let target = game_logic
            .host_object_mut(target_id)
            .expect("target exists");
        target.active_body_ledger.health.current = 10.0;
        target.active_body_ledger.health.maximum = 10.0;
        target.template_mut().body.armor = 0.0;
    }

    game_logic.timing.frame = 60;
    game_logic.queued_audio_events.clear();
    let _ = game_logic.update_combat(&[attacker_id, target_id], LOGIC_FRAME_TIMESTEP);

    // Kill path: fire audio (if the weapon resolves an authored FireSound)
    // must use the authored token; invented generic tokens are forbidden.
    assert!(
        game_logic
            .queued_audio_events
            .iter()
            .all(|e| e.event_type != "WeaponFire" && e.event_type != "UnitHeal"),
        "kill path must not queue invented WeaponFire/UnitHeal tokens, got {:?}",
        game_logic
            .queued_audio_events
            .iter()
            .map(|e| e.event_type.as_str())
            .collect::<Vec<_>>()
    );

    game_logic.process_destroy_list();

    assert!(
        !game_logic
            .queued_audio_events
            .iter()
            .any(|e| e.event_type == "UnitDie"
                || e.event_type == "WeaponHit"
                || e.event_type.starts_with("UnitDie")),
        "kill must not invent UnitDie/WeaponHit, got {:?}",
        game_logic
            .queued_audio_events
            .iter()
            .map(|e| e.event_type.as_str())
            .collect::<Vec<_>>()
    );
    assert!(
        game_logic.host_object(target_id).is_none(),
        "target must be removed after kill"
    );
}
