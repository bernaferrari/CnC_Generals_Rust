use super::*;

#[test]
fn retail_eject_pilot_metadata_drives_death_and_hijacker_interface() {
    use crate::game_logic::host_usa_pilot::{
        EJECT_PILOT_TEMPLATE, significantly_above_terrain_threshold,
    };
    use crate::game_logic::{
        EjectPilotCreationList, EjectPilotDeathTypes, EjectPilotExemptStatus,
        EjectPilotVeterancyLevels, VeterancyLevel,
    };

    // This checkout ships no retail BIG/INI data (windows_game/
    // extracted_big_files_v2 does not exist), so author the exact retail
    // INIZH blocks inline instead of reading them: the Humvee/Raptor
    // `Behavior = EjectPilotDie` module (C++ EjectPilotDie.cpp — module
    // presence is the getEjectPilotDieInterface hijacker authority; the
    // module's own InvulnerableTime default stays 0 while OCL_EjectPilot*
    // carries the real 2000 ms grant) and the AmericaInfantryPilot Object.
    let mut humvee_template = ThingTemplate::new("AmericaVehicleHumvee");
    humvee_template
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .set_health(200.0);
    author_eject_pilot_die_module(
        &mut humvee_template,
        EjectPilotDeathTypes::All,
        EjectPilotVeterancyLevels::All,
        EjectPilotExemptStatus::None,
    );
    let mut raptor_template = ThingTemplate::new("AmericaJetRaptor");
    raptor_template
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Aircraft)
        .add_kind_of(KindOf::Selectable)
        .set_health(200.0);
    author_eject_pilot_die_module(
        &mut raptor_template,
        EjectPilotDeathTypes::All,
        EjectPilotVeterancyLevels::All,
        EjectPilotExemptStatus::None,
    );
    let mut pilot_template = ThingTemplate::new(EJECT_PILOT_TEMPLATE);
    pilot_template
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);

    let humvee_metadata = humvee_template
        .destruction.eject_pilot_die
        .expect("retail Humvee EjectPilotDie metadata");
    assert_eq!(
        humvee_metadata.ground_creation_list,
        Some(EjectPilotCreationList::OnGround)
    );
    assert_eq!(
        humvee_metadata.air_creation_list,
        Some(EjectPilotCreationList::ViaParachute)
    );
    assert_eq!(
        humvee_metadata.invulnerable_time_ms,
        Some(0),
        "module default stays distinct from the selected OCL's 2000 ms grant"
    );
    assert!(raptor_template.destruction.eject_pilot_die.is_some());

    let mut game_logic = GameLogic::new();
    register_retail_eject_pilot_ocls(&mut game_logic);
    let mut source = String::new();
    for (name, kinds, health, eject) in [
        ("AmericaVehicleHumvee", "VEHICLE SELECTABLE", 200, true),
        ("AmericaJetRaptor", "VEHICLE AIRCRAFT SELECTABLE", 200, true),
        (EJECT_PILOT_TEMPLATE, "INFANTRY SELECTABLE", 100, false),
        ("AmericaVehicleHumveeNameOnly", "VEHICLE", 200, false),
    ] {
        source.push_str(&format!("Object {name}\nKindOf = {kinds}\nBody = ActiveBody BodyTag\nMaxHealth = {health}\nInitialHealth = {health}\nEnd\n"));
        if eject {
            source.push_str("Behavior = EjectPilotDie EjectTag\nGroundCreationList = OCL_EjectPilotOnGround\nAirCreationList = OCL_EjectPilotViaParachute\nEnd\n");
        }
        if name == "AmericaVehicleHumvee" {
            source.push_str("UnitSpecificSounds\nVoiceEject = HumveeVoiceEject\nSoundEject = HumveeSoundEject\nEnd\n");
        }
        if name == EJECT_PILOT_TEMPLATE {
            source.push_str("IsTrainable = Yes\nExperienceRequired = 0 10 20 1000\n");
        }
        source.push_str("End\n");
    }
    source.push_str("Object AmericaParachute\nKindOf = PARACHUTE\nBehavior = ParachuteContain ChuteTag\nAllowInsideKindOf = INFANTRY\nEnd\nEnd\n");
    source.push_str("Object ParserShapedUnknownEject\nKindOf = VEHICLE\nBody = ActiveBody UnknownBody\nMaxHealth = 200\nInitialHealth = 200\nEnd\nBehavior = EjectPilotDie ModuleTag_01\nGroundCreationList = OCL_NotSupportedByHost\nEnd\nEnd\n");
    game_logic
        .admit_receiving_module_content(
            crate::assets::ReceivingObjectContent::from_sources([(
                "eject-pilot-fixtures.ini".into(),
                source,
            )])
            .unwrap(),
        )
        .unwrap();
    game_logic.add_player(Player::new(0, Team::USA, "USA 0", true));

    // A real parsed ground module exposes the hijacker interface before its
    // death OCL runs, then the selected OCL gives the pilot its parsed 60f
    // invulnerability (not the module's default 0 ms).
    let humvee_id = game_logic
        .create_object_for_player("AmericaVehicleHumvee", 0, Vec3::new(50.0, 0.0, 50.0))
        .expect("retail Humvee");
    assert!(game_logic.vehicle_supports_hijacker_ride(humvee_id));
    {
        let humvee = game_logic
            .host_object_mut(humvee_id)
            .expect("Humvee object");
        humvee.veterancy.experience.level = VeterancyLevel::Veteran;
        humvee.status.destroyed = true;
    }
    let _ = game_logic.mark_object_for_destruction(humvee_id, Some(Team::GLA));
    assert!(
        game_logic.queued_audio_events.iter().any(|e| {
            e.event_type == "HumveeVoiceEject"
                && e.position == Some(Vec3::new(50.0, 0.0, 50.0))
                && e.player_index == Some(0)
                && e.object_id.is_none()
        }),
        "VoiceEject must resolve from the dying vehicle: {:?}",
        game_logic.queued_audio_events
    );
    assert!(
        game_logic.queued_audio_events.iter().any(|e| {
            e.event_type == "HumveeSoundEject"
                && e.position == Some(Vec3::new(50.0, 0.0, 50.0))
                && e.object_id.is_none()
        }),
        "SoundEject must resolve from the dying vehicle: {:?}",
        game_logic.queued_audio_events
    );
    assert!(
        game_logic
            .queued_audio_events
            .iter()
            .all(|e| e.event_type != "VoiceEject" && e.event_type != "SoundEject"),
        "must not queue VoiceEject/SoundEject slot tokens: {:?}",
        game_logic.queued_audio_events
    );
    game_logic.process_destroy_list();

    let pilot_id = game_logic
        .objects
        .registered()
        .find(|(_, object)| {
            object.is_alive()
                && object.identity.template_name == EJECT_PILOT_TEMPLATE
                && object.owner_player_id == Some(0)
        })
        .map(|(id, _)| *id)
        .expect("retail ground OCL must create an owned pilot");
    let pilot = game_logic.host_object(pilot_id).expect("ejected pilot");
    assert_eq!(pilot.veterancy.experience.level, VeterancyLevel::Veteran);
    assert_eq!(
        pilot.status.eject_invulnerable_until_frame,
        game_logic.timing.frame + 60,
        "retail OCL_EjectPilotOnGround InvulnerableTime=2000 ms is parsed as 60 frames"
    );
    assert!(!pilot.is_parachuting());

    // Aircraft may carry this module too.  C++ selects the air list solely
    // by significant height, so this cannot retain the old vehicle-only
    // eligibility guard.
    let raptor_id = game_logic
        .create_object_for_player(
            "AmericaJetRaptor",
            0,
            Vec3::new(100.0, significantly_above_terrain_threshold() + 40.0, 0.0),
        )
        .expect("retail Raptor");
    assert!(game_logic.vehicle_supports_hijacker_ride(raptor_id));
    {
        let raptor = game_logic
            .host_object_mut(raptor_id)
            .expect("Raptor object");
        raptor.veterancy.experience.level = VeterancyLevel::Veteran;
    }
    game_logic
        .apply_owned_kill_with_effects(
            raptor_id,
            crate::game_logic::combat::DamageType::Unresistable,
            crate::game_logic::host_usa_pilot::HostDeathType::Normal,
            &mut crate::game_logic::ScriptPresentationEffects {
                pristine_bones: Some(&NoPristineBones),
                ..Default::default()
            },
        )
        .unwrap();
    game_logic.process_destroy_list();
    assert!(
        game_logic.objects.registered_values().any(|object| {
            object.is_alive()
                && object.identity.template_name == EJECT_PILOT_TEMPLATE
                && object.owner_player_id == Some(0)
                && object.is_parachuting()
                && object.transit.contained_by.is_some_and(|id| {
                    game_logic.objects[&id].identity.template_name == "AmericaParachute"
                })
        }),
        "retail aircraft EjectPilotDie must select OCL_EjectPilotViaParachute"
    );

    // A name-only impostor gets neither the interface nor a death spawn.
    let name_only_id = game_logic
        .create_object_for_player(
            "AmericaVehicleHumveeNameOnly",
            0,
            Vec3::new(150.0, 0.0, 0.0),
        )
        .expect("name-only vehicle");
    assert!(!game_logic.vehicle_supports_hijacker_ride(name_only_id));
    let ejections_before_name_only = game_logic.usa_pilot_registry().ejections;
    game_logic
        .host_object_mut(name_only_id)
        .expect("name-only object")
        .status
        .destroyed = true;
    let _ = game_logic.mark_object_for_destruction(name_only_id, Some(Team::GLA));
    game_logic.process_destroy_list();
    assert_eq!(
        game_logic.usa_pilot_registry().ejections,
        ejections_before_name_only,
        "a matching basename is not an EjectPilotDie module"
    );

    // The interface does not depend on whether the selected OCL is supported.
    // Parse an otherwise retail-shaped module with an unknown list: it remains
    // hijack-visible, but its physical death outcome must fail closed.
    let unknown_source = r#"
Object ParserShapedUnknownEject
  KindOf = VEHICLE
  Behavior = EjectPilotDie ModuleTag_01
    GroundCreationList = OCL_NotSupportedByHost
  End
End
"#;
    let mut unknown_parser = crate::assets::IniParser::new();
    unknown_parser
        .parse_ini_content(unknown_source, "unknown_eject.ini")
        .expect("parse unknown EjectPilotDie fixture");
    let unknown_template = GameLogic::build_template_from_object_definition(
        "ParserShapedUnknownEject",
        unknown_parser
            .get_definition("ParserShapedUnknownEject")
            .expect("unknown EjectPilotDie definition"),
        None,
    );
    assert!(unknown_template.destruction.eject_pilot_die.is_some());
    assert!(
        game_logic
            .definitions.templates
            .get("ParserShapedUnknownEject")
            .unwrap()
            .destruction.eject_pilot_die
            .is_some()
    );
    let unknown_id = game_logic
        .create_object_for_player("ParserShapedUnknownEject", 0, Vec3::new(200.0, 0.0, 0.0))
        .expect("unknown module vehicle");
    assert!(
        game_logic.vehicle_supports_hijacker_ride(unknown_id),
        "module presence, not OCL support, is C++ targetCanEject authority"
    );
    let ejections_before_unknown = game_logic.usa_pilot_registry().ejections;
    game_logic
        .host_object_mut(unknown_id)
        .expect("unknown module object")
        .status
        .destroyed = true;
    let _ = game_logic.mark_object_for_destruction(unknown_id, Some(Team::GLA));
    game_logic.process_destroy_list();
    assert_eq!(
        game_logic.usa_pilot_registry().ejections,
        ejections_before_unknown,
        "unknown selected OCL must not synthesize an ejection"
    );
}

#[test]
fn eject_pilot_veterancy_levels_all_minus_regular() {
    use crate::game_logic::VeterancyLevel;
    use crate::game_logic::host_usa_pilot::EJECT_PILOT_TEMPLATE;

    let mut game_logic = GameLogic::new();
    // C++ EjectPilotDie: authored module + OCL_EjectPilot* lists + live owner
    // player (RequiresLivePlayer = Yes); DieMux VeterancyLevels = ALL -REGULAR.
    ensure_eject_pilot_fixture(&mut game_logic);

    let mut humvee_tpl = ThingTemplate::new("AmericaVehicleHumvee");
    humvee_tpl
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(200.0);
    author_eject_pilot_die_module(
        &mut humvee_tpl,
        EjectPilotDeathTypes::All,
        EjectPilotVeterancyLevels::AllExceptRegular,
        EjectPilotExemptStatus::None,
    );
    game_logic
        .definitions.templates
        .insert("AmericaVehicleHumvee".to_string(), humvee_tpl);

    // Rookie / REGULAR residual → no eject.
    let rookie_id = game_logic
        .create_object(
            "AmericaVehicleHumvee",
            Team::USA,
            Vec3::new(10.0, 0.0, 10.0),
        )
        .expect("rookie humvee");
    {
        let (h, health_events) = game_logic
            .host_object_and_health_events_mut(rookie_id)
            .expect("rookie");
        h.veterancy.experience.level = VeterancyLevel::Rookie;
        let _ = h.take_damage(h.active_body_ledger.max_health * 2.0, 0, health_events);
        h.status.destroyed = true;
    }
    let _ = game_logic.mark_object_for_destruction(rookie_id, Some(Team::GLA));
    game_logic.process_destroy_list();

    assert_eq!(
        game_logic.usa_pilot_registry().eject_veterancy_blocks,
        1,
        "REGULAR gate residual must record a block"
    );
    assert_eq!(
        game_logic.usa_pilot_registry().ejections,
        0,
        "Rookie vehicle must not eject pilot"
    );
    assert_eq!(
        game_logic
            .objects
            .registered_values()
            .filter(|o| o.is_alive() && o.identity.template_name == EJECT_PILOT_TEMPLATE)
            .count(),
        0,
        "no pilot spawn for REGULAR residual"
    );

    // Veteran residual → eject.
    let vet_id = game_logic
        .create_object(
            "AmericaVehicleHumvee",
            Team::USA,
            Vec3::new(80.0, 0.0, 80.0),
        )
        .expect("vet humvee");
    {
        let (h, health_events) = game_logic
            .host_object_and_health_events_mut(vet_id)
            .expect("vet");
        h.veterancy.experience.level = VeterancyLevel::Veteran;
        let _ = h.take_damage(h.active_body_ledger.max_health * 2.0, 0, health_events);
        h.status.destroyed = true;
    }
    let _ = game_logic.mark_object_for_destruction(vet_id, Some(Team::GLA));
    game_logic.process_destroy_list();
    assert_eq!(
        game_logic.usa_pilot_registry().ejections,
        1,
        "Veteran vehicle must eject pilot residual"
    );

    // Elite residual → eject.
    let elite_id = game_logic
        .create_object(
            "AmericaVehicleHumvee",
            Team::USA,
            Vec3::new(160.0, 0.0, 160.0),
        )
        .expect("elite humvee");
    {
        let (h, health_events) = game_logic
            .host_object_and_health_events_mut(elite_id)
            .expect("elite");
        h.veterancy.experience.level = VeterancyLevel::Elite;
        let _ = h.take_damage(h.active_body_ledger.max_health * 2.0, 0, health_events);
        h.status.destroyed = true;
    }
    let _ = game_logic.mark_object_for_destruction(elite_id, Some(Team::GLA));
    game_logic.process_destroy_list();
    assert_eq!(
        game_logic.usa_pilot_registry().ejections,
        2,
        "Elite vehicle must eject pilot residual"
    );
}

#[test]
fn eject_pilot_die_mux_death_types_and_hijacked() {
    use crate::game_logic::VeterancyLevel;
    use crate::game_logic::host_usa_pilot::{EJECT_PILOT_TEMPLATE, HostDeathType};

    let mut game_logic = GameLogic::new();
    // C++ EjectPilotDie: authored module + OCL lists + live owner player;
    // DieMux DeathTypes = ALL_EXCEPT_CRUSHED_SPLATTED, ExemptStatus = HIJACKED.
    ensure_eject_pilot_fixture(&mut game_logic);

    let mut humvee_tpl = ThingTemplate::new("AmericaVehicleHumvee");
    humvee_tpl
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(200.0);
    author_eject_pilot_die_module(
        &mut humvee_tpl,
        EjectPilotDeathTypes::AllExceptCrushedAndSplatted,
        EjectPilotVeterancyLevels::All,
        EjectPilotExemptStatus::Hijacked,
    );
    game_logic
        .definitions.templates
        .insert("AmericaVehicleHumvee".to_string(), humvee_tpl);

    // CRUSHED death residual → no eject.
    let crushed_id = game_logic
        .create_object(
            "AmericaVehicleHumvee",
            Team::USA,
            Vec3::new(10.0, 0.0, 10.0),
        )
        .expect("crushed humvee");
    {
        let (h, health_events) = game_logic
            .host_object_and_health_events_mut(crushed_id)
            .expect("crushed");
        h.veterancy.experience.level = VeterancyLevel::Veteran;
        let _ = h.take_damage(h.active_body_ledger.max_health * 2.0, 0, health_events);
        // take_damage sets death_type from damage class — restore DieMux residual.
        h.status.death_type = HostDeathType::Crushed;
        h.status.destroyed = true;
    }
    let _ = game_logic.mark_object_for_destruction(crushed_id, Some(Team::GLA));
    game_logic.process_destroy_list();

    assert_eq!(
        game_logic.usa_pilot_registry().eject_death_type_blocks,
        1,
        "DeathTypes CRUSHED residual must record a block"
    );
    assert_eq!(
        game_logic.usa_pilot_registry().ejections,
        0,
        "CRUSHED death must not eject pilot"
    );
    assert_eq!(
        game_logic
            .objects
            .registered_values()
            .filter(|o| o.is_alive() && o.identity.template_name == EJECT_PILOT_TEMPLATE)
            .count(),
        0,
        "no pilot spawn on crushed residual"
    );

    // SPLATTED death residual → no eject.
    let splat_id = game_logic
        .create_object(
            "AmericaVehicleHumvee",
            Team::USA,
            Vec3::new(80.0, 0.0, 80.0),
        )
        .expect("splat humvee");
    {
        let (h, health_events) = game_logic
            .host_object_and_health_events_mut(splat_id)
            .expect("splat");
        h.veterancy.experience.level = VeterancyLevel::Veteran;
        let _ = h.take_damage(h.active_body_ledger.max_health * 2.0, 0, health_events);
        h.status.death_type = HostDeathType::Splatted;
        h.status.destroyed = true;
    }
    let _ = game_logic.mark_object_for_destruction(splat_id, Some(Team::GLA));
    game_logic.process_destroy_list();
    assert_eq!(
        game_logic.usa_pilot_registry().eject_death_type_blocks,
        2,
        "SPLATTED death must also record death-type block"
    );
    assert_eq!(
        game_logic.usa_pilot_registry().ejections,
        0,
        "SPLATTED death must not eject pilot"
    );

    // HIJACKED residual → no eject.
    let hijack_id = game_logic
        .create_object(
            "AmericaVehicleHumvee",
            Team::USA,
            Vec3::new(160.0, 0.0, 160.0),
        )
        .expect("hijacked humvee");
    let frame = game_logic.timing.frame;
    {
        let (h, health_events, partition) = game_logic
            .host_object_health_partition_mut(hijack_id)
            .expect("hijacked");
        h.veterancy.experience.level = VeterancyLevel::Veteran;
        h.apply_hijacked_from_with_partition_owner(
            None,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            partition,
        );
        let _ = h.take_damage(h.active_body_ledger.max_health * 2.0, 0, health_events);
        // Preserve HIJACKED after damage.
        h.set_status_hijacked(true);
        h.status.destroyed = true;
    }
    let _ = game_logic.mark_object_for_destruction(hijack_id, Some(Team::GLA));
    game_logic.process_destroy_list();
    assert_eq!(
        game_logic.usa_pilot_registry().eject_hijacked_blocks,
        1,
        "ExemptStatus HIJACKED residual must record a block"
    );
    assert_eq!(
        game_logic.usa_pilot_registry().ejections,
        0,
        "HIJACKED vehicle must not eject pilot"
    );

    // Normal combat death residual still ejects.
    let normal_id = game_logic
        .create_object(
            "AmericaVehicleHumvee",
            Team::USA,
            Vec3::new(240.0, 0.0, 240.0),
        )
        .expect("normal humvee");
    {
        let (h, health_events) = game_logic
            .host_object_and_health_events_mut(normal_id)
            .expect("normal");
        h.veterancy.experience.level = VeterancyLevel::Veteran;
        h.status.death_type = HostDeathType::Normal;
        let _ = h.take_damage(h.active_body_ledger.max_health * 2.0, 0, health_events);
        h.status.destroyed = true;
    }
    let _ = game_logic.mark_object_for_destruction(normal_id, Some(Team::GLA));
    game_logic.process_destroy_list();
    assert_eq!(
        game_logic.usa_pilot_registry().ejections,
        1,
        "Normal combat death must still eject pilot residual"
    );
    assert!(
        game_logic
            .objects
            .registered_values()
            .any(|o| o.is_alive() && o.identity.template_name == EJECT_PILOT_TEMPLATE),
        "normal death residual must spawn pilot"
    );
}

#[test]
fn pilot_find_vehicle_collide_module_would_like() {
    let _env_guard = host_state_test_env_lock();
    use crate::game_logic::host_usa_pilot::{
        PILOT_FIND_VEHICLE_SCAN_FRAMES, significantly_above_terrain_threshold,
    };

    let (mut world, pilot) = pilot_find_vehicle_test_world(false);
    let heroic = world
        .create_object_for_player("TestTank", 0, Vec3::new(0.0, 0.0, 12.0))
        .unwrap();
    world.host_object_mut(heroic).unwrap().veterancy.experience.level = VeterancyLevel::Heroic;
    let elevated = world
        .create_object_for_player(
            "TestTank",
            0,
            Vec3::new(0.0, significantly_above_terrain_threshold() + 10.0, 16.0),
        )
        .unwrap();
    let eligible = world
        .create_object_for_player("TestTank", 0, Vec3::new(20.0, 0.0, 0.0))
        .unwrap();
    world
        .update_owned_partition_with_effects(&mut Default::default())
        .unwrap();

    world.timing.frame = PILOT_FIND_VEHICLE_SCAN_FRAMES;
    world
        .update_ai(&[pilot, heroic, elevated, eligible], 1.0 / 30.0)
        .unwrap();
    assert_eq!(world.usa_pilot_registry().find_vehicle_collide_rejects, 2);
    assert_eq!(
        world.host_object(pilot).unwrap().ai_state(),
        AIState::Entering
    );
    assert_eq!(world.host_object(pilot).unwrap().targeting.target, Some(eligible));

    drive_pilot_to_vehicle(&mut world, pilot, eligible);
    assert_eq!(
        world.host_object(eligible).unwrap().veterancy.experience.level,
        VeterancyLevel::Veteran
    );
    assert_eq!(
        world.host_object(heroic).unwrap().veterancy.experience.level,
        VeterancyLevel::Heroic
    );
    assert_eq!(
        world.host_object(elevated).unwrap().veterancy.experience.level,
        VeterancyLevel::Rookie
    );
}

#[test]
fn eject_pilot_invulnerable_time() {
    use crate::game_logic::VeterancyLevel;
    use crate::game_logic::host_usa_pilot::{
        EJECT_PILOT_INVULNERABLE_FRAMES, EJECT_PILOT_TEMPLATE,
    };

    let mut game_logic = GameLogic::new();
    // C++ EjectPilotDie: authored module + OCL lists + live owner player;
    // DieMux VeterancyLevels = ALL -REGULAR (Veteran passes the gate).
    ensure_eject_pilot_fixture(&mut game_logic);

    let mut humvee_tpl = ThingTemplate::new("AmericaVehicleHumvee");
    humvee_tpl
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(200.0);
    author_eject_pilot_die_module(
        &mut humvee_tpl,
        EjectPilotDeathTypes::All,
        EjectPilotVeterancyLevels::AllExceptRegular,
        EjectPilotExemptStatus::None,
    );
    game_logic
        .definitions.templates
        .insert("AmericaVehicleHumvee".to_string(), humvee_tpl);

    let humvee_id = game_logic
        .create_object(
            "AmericaVehicleHumvee",
            Team::USA,
            Vec3::new(50.0, 0.0, 50.0),
        )
        .expect("humvee");

    {
        let (h, health_events) = game_logic
            .host_object_and_health_events_mut(humvee_id)
            .expect("humvee");
        // VeterancyLevels = ALL -REGULAR residual required for eject path.
        h.veterancy.experience.level = VeterancyLevel::Veteran;
        let _ = h.take_damage(h.active_body_ledger.max_health * 2.0, 0, health_events);
        h.status.destroyed = true;
    }
    let _ = game_logic.mark_object_for_destruction(humvee_id, Some(Team::GLA));
    game_logic.process_destroy_list();

    let pilot_id = game_logic
        .objects
        .registered()
        .find(|(_, o)| o.is_alive() && o.identity.template_name == EJECT_PILOT_TEMPLATE)
        .map(|(id, _)| *id)
        .expect("ejected pilot");

    {
        let pilot = game_logic.host_object(pilot_id).expect("pilot");
        assert!(
            pilot.is_eject_invulnerable(),
            "pilot must be invulnerable immediately after eject"
        );
        assert_eq!(
            pilot.status.eject_invulnerable_until_frame,
            game_logic.timing.frame + EJECT_PILOT_INVULNERABLE_FRAMES,
            "InvulnerableTime residual until-frame must match 60 frames"
        );
    }

    let hp_before = game_logic.host_object(pilot_id).unwrap().active_body_ledger.health.current;
    let (destroyed, blocked) = game_logic.apply_host_damage(pilot_id, 50.0).unwrap();
    assert!(!destroyed, "invulnerable pilot must not die");
    assert!(blocked, "InvulnerableTime must block damage");
    let hp_mid = game_logic.host_object(pilot_id).unwrap().active_body_ledger.health.current;
    assert!(
        (hp_mid - hp_before).abs() < 0.001,
        "HP must be unchanged during InvulnerableTime, got {hp_mid} vs {hp_before}"
    );

    // C++ GenericObjectCreationNugget gives the spawned pilot a deadline.
    // Drive the receiving world across that deadline.
    let expire = game_logic.timing.frame + EJECT_PILOT_INVULNERABLE_FRAMES;
    game_logic.timing.frame = expire;
    game_logic.update_ai(&[pilot_id], 1.0 / 30.0).unwrap();
    assert!(
        !game_logic
            .host_object(pilot_id)
            .unwrap()
            .is_eject_invulnerable(),
        "InvulnerableTime must expire after 60 frames"
    );

    let (destroyed2, blocked2) = game_logic.apply_host_damage(pilot_id, 25.0).unwrap();
    assert!(!blocked2, "post-expiry damage must not be blocked");
    assert!(!destroyed2);
    let hp_after = game_logic.host_object(pilot_id).unwrap().active_body_ledger.health.current;
    assert!(
        hp_after < hp_mid - 0.5,
        "post-expiry pilot must take damage"
    );
}

#[test]
fn actual_eject_uses_receiving_per_unit_sounds_without_same_name_peer_or_silent_fallback() {
    fn world(cue: Option<&str>, position: Vec3) -> (GameLogic, ObjectId) {
        let sounds = cue
            .map(|cue| {
                format!(
                    "UnitSpecificSounds\nVoiceEject = {cue}Voice\nSoundEject = {cue}Sound\nEnd\n"
                )
            })
            .unwrap_or_default();
        let text = format!(
            "Object ReceivingEjectCarrier\nKindOf = VEHICLE SELECTABLE\nBody = ActiveBody BodyTag\nMaxHealth = 200\nInitialHealth = 200\nEnd\nBehavior = EjectPilotDie EjectTag\nGroundCreationList = OCL_EjectPilotOnGround\nAirCreationList = OCL_EjectPilotViaParachute\nEnd\n{sounds}End\nObject AmericaInfantryPilot\nKindOf = INFANTRY SELECTABLE\nBody = ActiveBody PilotBody\nMaxHealth = 100\nInitialHealth = 100\nEnd\nEnd\n"
        );
        let mut world = GameLogic::new();
        world
            .admit_receiving_module_content(
                crate::assets::ReceivingObjectContent::from_sources([(
                    "receiving-eject-audio.ini".into(),
                    text,
                )])
                .unwrap(),
            )
            .unwrap();
        world.add_player(Player::new(0, Team::USA, "EjectOwner", true));
        let id = world
            .create_object_for_player("ReceivingEjectCarrier", 0, position)
            .unwrap();
        world.host_object_mut(id).unwrap().veterancy.experience.level =
            crate::game_logic::VeterancyLevel::Veteran;
        (world, id)
    }
    fn eject(world: &mut GameLogic, id: ObjectId) {
        world.host_object_mut(id).unwrap().status.destroyed = true;
        let _ = world.mark_object_for_destruction(id, Some(Team::GLA));
        assert_eq!(
            world.usa_pilot_registry().ejections,
            1,
            "the actual owned EjectPilotDie route must create its pilot, even for silent content"
        );
    }
    let (mut owner, id) = world(Some("OwnerEject"), Vec3::new(50., 0., 50.));
    let (mut peer, peer_id) = world(Some("PeerEject"), Vec3::new(70., 0., 70.));
    let (mut silent, silent_id) = world(None, Vec3::new(90., 0., 90.));
    for world in [&mut owner, &mut peer, &mut silent] {
        register_retail_eject_pilot_ocls(world);
    }
    assert_eq!(id, peer_id);
    assert_eq!(id, silent_id);
    eject(&mut owner, id);
    for (slot, player) in [("OwnerEjectVoice", Some(0)), ("OwnerEjectSound", None)] {
        let event = owner
            .queued_audio_events
            .iter()
            .find(|event| event.event_type == slot)
            .unwrap();
        assert_eq!(event.position, Some(Vec3::new(50., 0., 50.)));
        assert_eq!(event.object_id, None);
        assert_eq!(event.player_index, player);
    }
    assert!(peer.queued_audio_events.is_empty());
    assert_eq!(peer.usa_pilot_registry().ejections, 0);
    eject(&mut peer, peer_id);
    assert!(
        peer.queued_audio_events
            .iter()
            .any(|event| event.event_type == "PeerEjectVoice")
    );
    assert!(
        peer.queued_audio_events
            .iter()
            .any(|event| event.event_type == "PeerEjectSound")
    );
    assert!(
        !peer
            .queued_audio_events
            .iter()
            .any(|event| event.event_type.starts_with("OwnerEject"))
    );
    eject(&mut silent, silent_id);
    assert!(
        silent.queued_audio_events.is_empty(),
        "missing authored slots stay silent despite same-template peers"
    );
    assert!(
        !owner
            .queued_audio_events
            .iter()
            .any(|event| event.event_type.starts_with("PeerEject"))
    );
}
