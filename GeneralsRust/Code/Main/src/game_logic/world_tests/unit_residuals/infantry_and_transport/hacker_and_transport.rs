use super::*;

#[test]
fn hacker_disable_building_uses_typed_persistent_channel_and_packs_on_relation_loss() {
    use crate::game_logic::{HackerDisableBuildingMetadata, HackerDisableChannelPhase, Player};

    let mut game_logic = GameLogic::new();
    // Commands must carry the exact controlling player; keeping both players
    // non-local isolates target visibility from this source-owned authority
    // regression.
    game_logic.add_player(Player::new(0, Team::USA, "USA", false));
    game_logic.add_player(Player::new(1, Team::GLA, "GLA", false));
    ensure_test_structure_template(&mut game_logic);

    let mut hacker_tpl = crate::game_logic::ThingTemplate::new("TypedHackerDisableSource");
    hacker_tpl
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(100.0);
    hacker_tpl.set_locomotor_name(crate::game_logic::BASIC_HUMAN_LOCOMOTOR);
    hacker_tpl.powers.hacker_disable_building = Some(HackerDisableBuildingMetadata {
        special_power_template: "SpecialAbilityHackerDisableBuilding".to_string(),
        update_module_starts_attack: true,
        starts_paused: false,
        scripted_special_power_only: false,
        reload_time_frames: 0,
        required_science: None,
        shared_n_sync: false,
        start_ability_range: 150.0,
        ability_abort_range: 10_000_000.0,
        approach_requires_los: true,
        unpack_time_ms: 7_300,
        preparation_time_ms: 3_000,
        persistent_prep_time_ms: 333,
        effect_duration_ms: 2_000,
        pack_time_ms: 5_133,
        pack_unpack_variation_factor: 0.0,
        persistence_requires_recharge: false,
    });
    game_logic
        .definitions.templates
        .insert("TypedHackerDisableSource".to_string(), hacker_tpl);
    game_logic.admit_default_locomotors_if_unadmitted();

    let hacker_id = game_logic
        .create_object_for_player("TypedHackerDisableSource", 0, Vec3::new(200.0, 0.0, 0.0))
        .expect("typed hacker");
    let target_id = game_logic
        .create_object_for_player("TestBuilding", 1, Vec3::ZERO)
        .expect("enemy building");
    let initial_health = game_logic
        .host_object(target_id)
        .expect("building")
        .active_body_ledger.health
        .current;

    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::HackerDisableBuilding { target_id },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![hacker_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    let issued = game_logic
        .host_object(hacker_id)
        .expect("hacker after issue");
    assert_eq!(issued.ai_state(), AIState::SpecialAbility);
    assert_eq!(issued.targeting.target, Some(target_id));
    assert_eq!(
        issued
            .abilities.interactions.hacker_disable_channel
            .expect("approach channel")
            .phase,
        HackerDisableChannelPhase::Approaching
    );
    assert!(
        !game_logic
            .host_object(target_id)
            .expect("building")
            .is_hacked_disabled(),
        "click must not apply a remote/instant disable"
    );

    // Out of the parsed StartAbilityRange, the physical path remains live.
    game_logic
        .update_ai(&[hacker_id, target_id], 1.0 / 60.0)
        .expect("receiving AI operation succeeds");
    assert_eq!(
        game_logic
            .host_object(hacker_id)
            .and_then(|source| source.abilities.interactions.hacker_disable_channel)
            .expect("approach remains live")
            .phase,
        HackerDisableChannelPhase::Approaching
    );

    // Enter range: the channel exposes its authored 7300 ms unpack before
    // initial 3000 ms preparation.  The test directly moves the source only
    // to isolate SpecialAbilityUpdate timing from pathfinding geometry.
    game_logic.set_fixture_object_position(hacker_id, Vec3::new(10.0, 0.0, 0.0));
    game_logic
        .update_ai(&[hacker_id, target_id], 1.0 / 60.0)
        .expect("receiving AI operation succeeds");
    // C++ NeedToFace before unpack: the armed ANGLE goal integrates through
    // the locomotor pass (AIUpdate + doLocomotor run in the same frame).
    for _ in 0..90 {
        game_logic.update_movement_for_test(&[hacker_id, target_id], 1.0 / 30.0);
        game_logic
            .update_ai(&[hacker_id, target_id], 1.0 / 30.0)
            .expect("receiving AI operation succeeds");
        if game_logic
            .host_object(hacker_id)
            .and_then(|source| source.abilities.interactions.hacker_disable_channel)
            .is_some_and(|channel| channel.phase == HackerDisableChannelPhase::Unpacking)
        {
            break;
        }
    }
    assert_eq!(
        game_logic
            .host_object(hacker_id)
            .and_then(|source| source.abilities.interactions.hacker_disable_channel)
            .expect("unpack channel")
            .phase,
        HackerDisableChannelPhase::Unpacking
    );
    game_logic
        .update_ai(&[hacker_id, target_id], 7.3)
        .expect("receiving AI operation succeeds");
    let preparing = game_logic
        .host_object(hacker_id)
        .and_then(|source| source.abilities.interactions.hacker_disable_channel)
        .expect("initial preparation");
    assert_eq!(preparing.phase, HackerDisableChannelPhase::Preparing);
    assert!(
        (preparing.remaining_seconds - 3.0).abs() < 0.001,
        "initial PreparationTime must be retained, got {}",
        preparing.remaining_seconds
    );
    assert!(
        game_logic
            .host_object(hacker_id)
            .expect("hacker")
            .status
            .using_ability,
        "only preparation holds IS_USING_ABILITY"
    );

    game_logic
        .update_ai(&[hacker_id, target_id], 3.0)
        .expect("receiving AI operation succeeds");
    let first = game_logic
        .host_object(hacker_id)
        .and_then(|source| source.abilities.interactions.hacker_disable_channel)
        .expect("persistent preparation after first trigger");
    assert_eq!(first.phase, HackerDisableChannelPhase::Preparing);
    assert!(
        (first.remaining_seconds - 0.333).abs() < 0.001,
        "persistent trigger must use PersistentPrepTime, got {}",
        first.remaining_seconds
    );
    let building_after_first = game_logic
        .host_object(target_id)
        .expect("building after trigger");
    assert_eq!(building_after_first.active_body_ledger.health.current, initial_health);
    assert_eq!(building_after_first.team, Team::GLA);
    assert!(building_after_first.is_hacked_disabled());
    assert_eq!(game_logic.hacker_disable_building_count(), 1);

    // C++ allows the same already-disabled building to remain a target and
    // refreshes its effect on the next persistent trigger.
    game_logic.timing.frame = 1;
    game_logic
        .update_ai(&[hacker_id, target_id], 0.333)
        .expect("receiving AI operation succeeds");
    assert_eq!(game_logic.hacker_disable_building_count(), 2);
    assert!(
        game_logic
            .host_object(target_id)
            .expect("building after refresh")
            .is_hacked_disabled(),
        "already-disabled target stays legal for the persistent channel"
    );

    // Changing the exact ownership relationship cancels the effect only
    // through authored PackTime; it does not run a final hidden trigger.
    game_logic
        .get_player_mut(0)
        .expect("source player")
        .alliance_team = 7;
    game_logic
        .get_player_mut(1)
        .expect("target player")
        .alliance_team = 7;
    game_logic
        .update_ai(&[hacker_id, target_id], 1.0 / 30.0)
        .expect("receiving AI operation succeeds");
    assert_eq!(
        game_logic
            .host_object(hacker_id)
            .and_then(|source| source.abilities.interactions.hacker_disable_channel)
            .expect("packing channel")
            .phase,
        HackerDisableChannelPhase::Packing
    );
    assert!(
        !game_logic
            .host_object(hacker_id)
            .expect("hacker packing")
            .status
            .using_ability
    );
    game_logic
        .update_ai(&[hacker_id, target_id], 5.2)
        .expect("receiving AI operation succeeds");
    let finished = game_logic.host_object(hacker_id).expect("finished hacker");
    assert!(finished.abilities.interactions.hacker_disable_channel.is_none());
    assert_eq!(finished.ai_state(), AIState::Idle);
    assert_eq!(finished.targeting.target, None);
}

#[test]
fn hacker_disable_building_queues_pack_unpack_prep_audio() {
    use crate::game_logic::host_hacker_disable::{
        HACKER_DISABLE_PACK_SOUND, HACKER_DISABLE_PREP_SOUND_LOOP, HACKER_DISABLE_UNPACK_SOUND,
    };
    use crate::game_logic::{HackerDisableBuildingMetadata, HackerDisableChannelPhase, Player};

    let mut game_logic = GameLogic::new();
    game_logic.add_player(Player::new(0, Team::USA, "USA", false));
    game_logic.add_player(Player::new(1, Team::GLA, "GLA", false));
    ensure_test_structure_template(&mut game_logic);

    let mut hacker_tpl = crate::game_logic::ThingTemplate::new("TypedHackerDisableAudio");
    hacker_tpl
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(100.0);
    hacker_tpl.set_locomotor_name(crate::game_logic::BASIC_HUMAN_LOCOMOTOR);
    hacker_tpl.powers.hacker_disable_building = Some(HackerDisableBuildingMetadata {
        special_power_template: "SpecialAbilityHackerDisableBuilding".to_string(),
        update_module_starts_attack: true,
        starts_paused: false,
        scripted_special_power_only: false,
        reload_time_frames: 0,
        required_science: None,
        shared_n_sync: false,
        start_ability_range: 150.0,
        ability_abort_range: 10_000_000.0,
        approach_requires_los: true,
        unpack_time_ms: 1_000,
        preparation_time_ms: 1_000,
        persistent_prep_time_ms: 333,
        effect_duration_ms: 2_000,
        pack_time_ms: 1_000,
        pack_unpack_variation_factor: 0.0,
        persistence_requires_recharge: false,
    });
    game_logic
        .definitions.templates
        .insert("TypedHackerDisableAudio".to_string(), hacker_tpl);
    game_logic.admit_default_locomotors_if_unadmitted();

    let hacker_id = game_logic
        .create_object_for_player("TypedHackerDisableAudio", 0, Vec3::new(10.0, 0.0, 0.0))
        .expect("typed hacker");
    let target_id = game_logic
        .create_object_for_player("TestBuilding", 1, Vec3::ZERO)
        .expect("enemy building");

    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::HackerDisableBuilding { target_id },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![hacker_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    game_logic.queued_audio_events.clear();
    game_logic
        .update_ai(&[hacker_id, target_id], 1.0 / 60.0)
        .expect("receiving AI operation succeeds");
    // NeedToFace arms an ANGLE goal that integrates through the locomotor
    // pass; run both passes until the facing turn completes.
    for _ in 0..90 {
        game_logic.update_movement_for_test(&[hacker_id, target_id], 1.0 / 30.0);
        game_logic
            .update_ai(&[hacker_id, target_id], 1.0 / 30.0)
            .expect("receiving AI operation succeeds");
        if game_logic
            .host_object(hacker_id)
            .and_then(|source| source.abilities.interactions.hacker_disable_channel)
            .is_some_and(|channel| channel.phase == HackerDisableChannelPhase::Unpacking)
        {
            break;
        }
    }
    assert_eq!(
        game_logic
            .host_object(hacker_id)
            .and_then(|source| source.abilities.interactions.hacker_disable_channel)
            .expect("unpack channel")
            .phase,
        HackerDisableChannelPhase::Unpacking
    );
    assert!(
        game_logic.queued_audio_events.iter().any(|e| {
            e.event_type == HACKER_DISABLE_UNPACK_SOUND && e.object_id == Some(hacker_id)
        }),
        "startUnpacking must queue HackerUnpack: {:?}",
        game_logic.queued_audio_events
    );

    game_logic.queued_audio_events.clear();
    game_logic
        .update_ai(&[hacker_id, target_id], 1.0)
        .expect("receiving AI operation succeeds");
    assert_eq!(
        game_logic
            .host_object(hacker_id)
            .and_then(|source| source.abilities.interactions.hacker_disable_channel)
            .expect("prep channel")
            .phase,
        HackerDisableChannelPhase::Preparing
    );
    assert!(
        game_logic.queued_audio_events.iter().any(|e| {
            e.event_type == HACKER_DISABLE_PREP_SOUND_LOOP
                && e.object_id == Some(hacker_id)
                && e.is_looping
                && !e.stop
        }),
        "startPreparation must queue HackerPrepLoop: {:?}",
        game_logic.queued_audio_events
    );

    game_logic
        .get_player_mut(0)
        .expect("source player")
        .alliance_team = 7;
    game_logic
        .get_player_mut(1)
        .expect("target player")
        .alliance_team = 7;
    game_logic.queued_audio_events.clear();
    game_logic
        .update_ai(&[hacker_id, target_id], 1.0 / 30.0)
        .expect("receiving AI operation succeeds");
    assert_eq!(
        game_logic
            .host_object(hacker_id)
            .and_then(|source| source.abilities.interactions.hacker_disable_channel)
            .expect("packing channel")
            .phase,
        HackerDisableChannelPhase::Packing
    );
    assert!(
        game_logic.queued_audio_events.iter().any(|e| {
            e.event_type == HACKER_DISABLE_PREP_SOUND_LOOP
                && e.object_id == Some(hacker_id)
                && e.stop
        }),
        "endPreparation must stop HackerPrepLoop: {:?}",
        game_logic.queued_audio_events
    );
    assert!(
        game_logic.queued_audio_events.iter().any(|e| {
            e.event_type == HACKER_DISABLE_PACK_SOUND && e.object_id == Some(hacker_id)
        }),
        "startPacking must queue HackerPack: {:?}",
        game_logic.queued_audio_events
    );
}

#[test]
fn hacker_disable_building_rejects_hacker_basename_without_typed_metadata() {
    use crate::game_logic::Player;

    let mut game_logic = GameLogic::new();
    game_logic.add_player(Player::new(0, Team::USA, "USA", false));
    game_logic.add_player(Player::new(1, Team::GLA, "GLA", false));
    ensure_test_structure_template(&mut game_logic);
    let mut lookalike = crate::game_logic::ThingTemplate::new("ChinaInfantryHacker");
    lookalike
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(100.0);
    game_logic
        .definitions.templates
        .insert("ChinaInfantryHacker".to_string(), lookalike);
    let hacker_id = game_logic
        .create_object_for_player("ChinaInfantryHacker", 0, Vec3::new(10.0, 0.0, 0.0))
        .expect("lookalike");
    let target_id = game_logic
        .create_object_for_player("TestBuilding", 1, Vec3::ZERO)
        .expect("target");

    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::HackerDisableBuilding { target_id },
        player_id: 0,
        command_id: 2,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![hacker_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    let source = game_logic.host_object(hacker_id).expect("lookalike source");
    assert!(source.abilities.interactions.hacker_disable_channel.is_none());
    assert_ne!(source.ai_state(), AIState::SpecialAbility);
    assert!(
        !game_logic
            .host_object(target_id)
            .expect("target")
            .is_hacked_disabled()
    );
}

#[test]
fn troop_crawler_capacity_detect_and_payload() {
    use crate::game_logic::host_troop_crawler::{
        TROOP_CRAWLER_ASSAULT_RANGE, TROOP_CRAWLER_DETECTION_RANGE,
        TROOP_CRAWLER_INITIAL_PAYLOAD_COUNT, TROOP_CRAWLER_TRANSPORT_SLOTS,
        is_troop_crawler_template,
    };

    let mut game_logic = GameLogic::new();
    let crawler_id = create_test_troop_crawler(&mut game_logic, Vec3::new(0.0, 0.0, 0.0));
    let crawler = game_logic.host_object(crawler_id).expect("crawler");
    assert!(is_troop_crawler_template(&crawler.identity.template_name));
    assert!(crawler.is_troop_crawler_style_container());
    assert!(crawler.can_contain());
    assert_eq!(crawler.transport_capacity(), TROOP_CRAWLER_TRANSPORT_SLOTS);
    assert!(!crawler.transit.passengers.passengers_allowed_to_fire);
    assert!(crawler.sensors.detector.enabled, "troop crawler detector residual");
    assert!(
        (crawler.sensors.detector.range - TROOP_CRAWLER_DETECTION_RANGE).abs() < 0.1,
        "detection range residual 175, got {}",
        crawler.sensors.detector.range
    );
    let prim = crawler
        .armament.weapon
        .as_ref()
        .expect("TroopCrawlerAssault residual");
    assert!(
        (prim.range - TROOP_CRAWLER_ASSAULT_RANGE).abs() < 0.1,
        "assault weapon range residual 175, got {}",
        prim.range
    );
    assert!(prim.damage < 0.001, "DEPLOY residual damage negligible");
    assert!(
        crawler.transport_count() == TROOP_CRAWLER_INITIAL_PAYLOAD_COUNT
            || game_logic.troop_crawler_initial_payloads()
                == TROOP_CRAWLER_INITIAL_PAYLOAD_COUNT as u32,
        "InitialPayload residual docks 8 Redguards (count={}, docks={})",
        crawler.transport_count(),
        game_logic.troop_crawler_initial_payloads()
    );
}

#[test]
fn troop_crawler_detect_stealth_in_range() {
    use crate::game_logic::host_troop_crawler::TROOP_CRAWLER_DETECTION_RANGE;

    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);
    game_logic.definitions.templates.get_mut("TestInfantry").unwrap().stealth.stealth_update =
        Some(crate::game_logic::object::StealthUpdateData {
            innate_stealth: false,
            granted_by_special_power: true,
            ..Default::default()
        });
    let crawler_id = create_test_troop_crawler(&mut game_logic, Vec3::new(0.0, 0.0, 0.0));
    let _ = crawler_id;

    let stealth_id = game_logic
        .create_object(
            "TestInfantry",
            Team::GLA,
            Vec3::new(TROOP_CRAWLER_DETECTION_RANGE * 0.5, 0.0, 0.0),
        )
        .expect("stealthed enemy");
    {
        let frame = game_logic.timing.frame;
        let e = game_logic.host_object_mut(stealth_id).unwrap();
        e.apply_grant_stealth(frame);
        e.set_status_detected(false);
    }

    // C++ StealthDetectorUpdate scans on its authored DetectionRate cadence
    // (crawler next-scan ~frame 6 at creation); one tick is not a scan.
    for f in 1..60u32 {
        game_logic.timing.frame = f;
        game_logic.update_stealth_and_detection().unwrap();
        if game_logic
            .host_object(stealth_id)
            .is_some_and(|e| e.status.detected)
        {
            break;
        }
    }
    {
        let e = game_logic.host_object(stealth_id).expect("enemy");
        assert!(
            e.status.detected,
            "troop crawler detector residual must reveal stealthed enemy in range"
        );
    }
    // Fail-closed: beyond 175 not detected.
    let far_id = game_logic
        .create_object(
            "TestInfantry",
            Team::GLA,
            Vec3::new(TROOP_CRAWLER_DETECTION_RANGE + 50.0, 0.0, 0.0),
        )
        .expect("far stealthed");
    {
        let frame = game_logic.timing.frame;
        let e = game_logic.host_object_mut(far_id).unwrap();
        e.apply_grant_stealth(frame);
        e.set_status_detected(false);
    }
    // Advance past another full DetectionRate cadence; the out-of-range enemy
    // must still never be detected (C++ StealthDetectorUpdate.cpp:179-180
    // FROM_CENTER_2D range gate).
    for f in 60..120u32 {
        game_logic.timing.frame = f;
        game_logic.update_stealth_and_detection().unwrap();
    }
    {
        let e = game_logic.host_object(far_id).expect("far");
        assert!(e.status.stealthed);
        assert!(
            !e.status.detected,
            "fail-closed: enemy outside VisionRange 175 residual must not be detected"
        );
    }
}

#[test]
fn troop_crawler_transport_load_unload() {
    use crate::command_system::{CommandType, GameCommand};
    use crate::game_logic::host_troop_crawler::TROOP_CRAWLER_TRANSPORT_SLOTS;

    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);
    ensure_test_player_for_team(&mut game_logic, Team::China);
    let crawler_id = create_test_troop_crawler(&mut game_logic, Vec3::new(0.0, 0.0, 0.0));

    // Evacuate InitialPayload residual Redguards to free slots.
    {
        let occupants = game_logic
            .host_object(crawler_id)
            .map(|o| o.contained_units())
            .unwrap_or_default();
        if !occupants.is_empty() {
            game_logic.queue_command(GameCommand {
                command_type: CommandType::Evacuate,
                player_id: 1,
                command_id: 1,
                timestamp: std::time::SystemTime::now(),
                selected_units: vec![crawler_id],
                modifier_keys: crate::command_system::ModifierKeys::default(),
            });
            game_logic.process_commands();
        }
    }
    // C++ TransportContain files riders out one per exit-door window
    // (TransportContain.cpp exit-busy + AIExitState poll); the evac
    // streams over frames. Drain the stream before asserting.
    for _ in 0..120 {
        let count = game_logic
            .host_object(crawler_id)
            .map(|c| c.transport_count())
            .unwrap_or(0);
        if count == 0 {
            break;
        }
        game_logic.timing.frame += 1;
        game_logic.drain_pending_transport_exits_for_test();
        let riders = game_logic.host_object(crawler_id).unwrap().contained_units();
        game_logic.update_ai(&riders, 1.0 / 30.0).expect("rider AI_EXIT update");
    }
    {
        let crawler = game_logic.host_object(crawler_id).expect("crawler");
        assert_eq!(
            crawler.transport_count(),
            0,
            "evacuate must free Troop Crawler residual slots"
        );
    }

    let unit_a = game_logic
        .create_object("TestInfantry", Team::China, Vec3::new(1.0, 0.0, 0.0))
        .expect("unit a");
    let unit_b = game_logic
        .create_object("TestInfantry", Team::China, Vec3::new(2.0, 0.0, 0.0))
        .expect("unit b");

    for unit_id in [unit_a, unit_b] {
        let frame = game_logic.timing.frame;
        {
            let unit = game_logic.host_object_mut(unit_id).expect("unit mut");
            crate::fixture_content::arm_with_stats(
                unit,
                crate::game_logic::Weapon {
                    damage: 15.0,
                    range: 80.0,
                    reload_time: 0.5,
                    ..Default::default()
                },
            );
            unit.armament.weapon.as_mut().unwrap().last_fire_time = -10.0;
            unit.targeting.target = Some(crawler_id);
            unit.set_ai_state(
                AIState::Entering,
                frame,
                &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            );
        }
        game_logic
            .update_ai(&[unit_id, crawler_id], 1.0 / 30.0)
            .expect("receiving AI operation succeeds");
    }

    let crawler = game_logic.host_object(crawler_id).expect("crawler loaded");
    assert!(
        crawler.contained_units().contains(&unit_a) && crawler.contained_units().contains(&unit_b),
        "both infantry must load into Troop Crawler residual"
    );
    assert_eq!(crawler.transport_count(), 2);
    assert_eq!(game_logic.troop_crawler_loads(), 2);
    assert!(crawler.transport_capacity() >= TROOP_CRAWLER_TRANSPORT_SLOTS);

    // Unload residual.
    game_logic.queue_command(GameCommand {
        command_type: CommandType::Evacuate,
        player_id: 1,
        command_id: 2,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![crawler_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    // Same exit-door stream for the 2-rider unload.
    for _ in 0..120 {
        let count = game_logic
            .host_object(crawler_id)
            .map(|c| c.transport_count())
            .unwrap_or(0);
        if count == 0 {
            break;
        }
        game_logic.timing.frame += 1;
        game_logic.drain_pending_transport_exits_for_test();
        let riders = game_logic.host_object(crawler_id).unwrap().contained_units();
        game_logic.update_ai(&riders, 1.0 / 30.0).expect("rider AI_EXIT update");
    }

    for unit_id in [unit_a, unit_b] {
        let unit = game_logic.host_object(unit_id).expect("free unit");
        assert!(unit.transit.contained_by.is_none());
        assert!(unit.can_move());
        // C++ OpenContain::exitObjectViaDoor → aiFollowPath: an exiting rider
        // walks out (Moving); Idle only after the walk completes.
        assert!(matches!(unit.ai_state(), AIState::Idle | AIState::Moving));
    }
    {
        let crawler = game_logic.host_object(crawler_id).expect("empty");
        assert_eq!(crawler.transport_count(), 0);
    }
    assert!(
        game_logic.troop_crawler_unloads() >= 2,
        "unload residual honesty counter"
    );
    assert!(
        game_logic.troop_crawler_loads() >= 2,
        "load residual counter"
    );
}
