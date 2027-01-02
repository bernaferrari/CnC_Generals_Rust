use super::*;

#[test]
fn presentation_freezes_detector_stealth_timing() {
    use crate::fixture_content::FixtureObject;
    use crate::game_logic::Team;
    let mut logic = hud_skirmish(
        "PresDetStealth",
        &[FixtureObject::new("PresDS").kind_of("SELECTABLE").health(100.0)],
    );
    let id = logic
        .create_object("PresDS", Team::USA, glam::Vec3::new(7.0, 0.0, 7.0))
        .expect("id");
    {
        let obj = logic.host_object_mut(id).expect("obj");
        obj.sensors.detector.enabled = true;
        obj.sensors.detector.range = 250.0;
        obj.sensors.detector.rate_frames = 15;
        obj.sensors.concealment.innate_stealth = true;
        obj.armament.bonuses.frenzy_until_frame = 120;
        obj.armament.firing.consecutive_shots_at_target = 9;
        obj.armament.discharge.continuous_fire_coast_until_frame = 40;
        obj.armament.upgrades.battle_plan_sight_scalar_applied = 1.25;
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert_eq!(frame.innate_stealth_object_count(), 1);
    assert_eq!(frame.timed_detector_object_count(), 1);
    let ro = frame.objects.iter().find(|o| o.id == id).expect("ro");
    assert!((ro.stealth.detection_range - 250.0).abs() < 0.01);
    assert_eq!(ro.stealth.detection_rate_frames, 15);
    assert!(ro.stealth.innate_stealth);
    assert_eq!(ro.weapon.bonuses.frenzy_until_frame, 120);
    assert_eq!(ro.weapon.bonuses.continuous_fire_consecutive, 9);
    assert_eq!(ro.weapon.bonuses.continuous_fire_coast_until_frame, 40);
    assert!((ro.vision.battle_plan_sight_scalar_applied - 1.25).abs() < 0.01);
}

#[test]
fn presentation_freezes_transport_kind_damage() {
    use crate::fixture_content::FixtureObject;
    use crate::game_logic::Team;
    let mut logic = hud_skirmish(
        "PresTransportKind",
        &[FixtureObject::new("PresTK").kind_of("VEHICLE SELECTABLE").health(100.0).module("Behavior = OverlordContain Cargo\n Slots = 1\n AllowInsideKindOf = PORTABLE_STRUCTURE\nEnd"),
            FixtureObject::new("PresentationPortableBunker")
                .kind_of("PORTABLE_STRUCTURE")
                .health(100.0)
                .module("Behavior = TransportContain Crew\n Slots = 4\n AllowInsideKindOf = INFANTRY\nEnd")],
    );
    let id = logic
        .create_object("PresTK", Team::USA, glam::Vec3::new(6.0, 0.0, 6.0))
        .expect("id");
    let src_id = logic
        .create_object("PresTK", Team::GLA, glam::Vec3::new(8.0, 0.0, 6.0))
        .expect("src");
    let payload = logic.create_object("PresentationPortableBunker", Team::USA, glam::Vec3::ZERO).unwrap();
    logic.attach_overlord_portable_occupant(id, payload);
    {
        let obj = logic.host_object_mut(id).expect("obj");
        obj.transit.passengers.is_humvee_transport = true;
        obj.transit.passengers.is_listening_outpost_transport = true;
        obj.transit.passengers.is_troop_crawler_transport = true;
        obj.transit.passengers.is_helix_transport = true;
        obj.life.demise.demo_suicided_detonating = true;
        obj.turrets.turret_ai.turret_holding = true;
        obj.condition.damage.last_damage_source = Some(src_id);
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert_eq!(frame.humvee_transport_object_count(), 1);
    let ro = frame.objects.iter().find(|o| o.id == id).expect("ro");
    assert!(ro.transport.is_humvee_transport && ro.transport.is_helix_transport);
    assert_eq!(ro.transport.overlord_bunker_capacity, 4);
    assert!(ro.explosives.demo_suicided_detonating && ro.weapon.turret.holding);
    assert_eq!(ro.damage.last_damage_source_host, src_id.0);
}

#[test]
fn presentation_freezes_continuous_fire_and_camo() {
    use crate::fixture_content::FixtureObject;
    use crate::game_logic::Team;
    let mut logic = hud_skirmish(
        "PresHiveCamo",
        &[FixtureObject::new("PresHC").kind_of("SELECTABLE").health(100.0)],
    );
    let id = logic
        .create_object("PresHC", Team::GLA, glam::Vec3::new(5.0, 0.0, 5.0))
        .expect("id");
    {
        let (obj, partition) = logic.host_object_and_partition_mut(id).unwrap();
        obj.armament.discharge.continuous_fire_level = 2;
        obj.condition.damage.faerie_fire_until_frame = 77;
        obj.orders.ai_attitude = 1;
        obj.display.appearance.camo_friendly_opacity = 0.55;
        obj.set_vision_spied_by_player_with_partition_owner(1, true, partition);
        obj.set_vision_spied_by_player_with_partition_owner(2, true, partition);
        obj.display.appearance.cheer_timer = 1.25;
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert_eq!(frame.continuous_fire_object_count(), 1);
    let ro = frame.objects.iter().find(|o| o.id == id).expect("ro");
    assert_eq!(ro.weapon.bonuses.continuous_fire_level, 2);
    assert_eq!(ro.weapon.bonuses.faerie_fire_until_frame, 77);
    assert_eq!(ro.orders.ai_attitude, 1);
    assert!((ro.stealth.camo_friendly_opacity - 0.55).abs() < 0.01);
    assert_eq!(ro.vision.vision_spied_mask, 0b110);
    assert!((ro.indicators.cheer_timer - 1.25).abs() < 0.01);
}

#[test]
fn presentation_freezes_battle_plan_weapon_bonus() {
    use crate::fixture_content::FixtureObject;
    use crate::game_logic::Team;
    let mut logic = hud_skirmish(
        "PresBattlePlan",
        &[FixtureObject::new("PresBP").kind_of("SELECTABLE").health(100.0)],
    );
    let id = logic
        .create_object("PresBP", Team::USA, glam::Vec3::new(4.0, 0.0, 4.0))
        .expect("id");
    {
        let obj = logic.host_object_mut(id).expect("obj");
        obj.armament.bonuses.battle_plan_bombardment = true;
        obj.armament.bonuses.battle_plan_hold_the_line = true;
        obj.armament.bonuses.battle_plan_search_and_destroy = true;
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert_eq!(frame.battle_plan_bonus_object_count(), 1);
    let ro = frame.objects.iter().find(|o| o.id == id).expect("ro");
    assert!(ro.weapon.bonuses.battle_plan_bombardment);
    assert!(ro.weapon.bonuses.battle_plan_hold_the_line);
    assert!(ro.weapon.bonuses.battle_plan_search_and_destroy);
}

#[test]
fn a_row_names_the_overriding_command_set() {
    use crate::fixture_content::FixtureObject;
    use crate::game_logic::Team;
    let mut logic = hud_skirmish(
        "CbCmdSetPres",
        &[FixtureObject::new("CbCS").kind_of("SELECTABLE STRUCTURE").health(100.0)],
    );
    let id = logic
        .create_object("CbCS", Team::USA, glam::Vec3::new(3.0, 0.0, 3.0))
        .expect("id");
    {
        let obj = logic.host_object_mut(id).expect("obj");
        obj.status.selected = true;
        obj.orders.command_set_override = Some("CommandSetAmericaDozer".into());
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let row = frame.objects.by_id(id).unwrap();
    assert_eq!(row.commands.effective_set_name(), "CommandSetAmericaDozer");
}

#[test]
fn presentation_freezes_command_set_detector() {
    use crate::fixture_content::FixtureObject;
    use crate::game_logic::Team;
    let mut logic = hud_skirmish(
        "PresCmdDet",
        &[FixtureObject::new("PresCD").kind_of("SELECTABLE").health(100.0)],
    );
    let id = logic
        .create_object("PresCD", Team::USA, glam::Vec3::new(2.0, 0.0, 2.0))
        .expect("id");
    {
        let obj = logic.host_object_mut(id).expect("obj");
        obj.orders.command_set_override = Some("Command_AmericaDozer".into());
        obj.sensors.detector.enabled = true;
        obj.armament.firing.active_weapon_slot = 1;
        obj.work.production.overcharge_enabled = true;
        obj.display.appearance.show_health_bar = false;
        obj.orders.guard_radius = 175.0;
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert_eq!(frame.detector_object_count(), 1);
    assert_eq!(frame.command_set_override_object_count(), 1);
    let ro = frame.objects.iter().find(|o| o.id == id).expect("ro");
    assert_eq!(ro.commands.command_set_override, "Command_AmericaDozer");
    assert!(ro.stealth.is_detector);
    assert_eq!(ro.weapon.active_weapon_slot, 1);
    assert!(ro.power.overcharge_enabled);
    assert!(!ro.indicators.show_health_bar);
    assert!((ro.orders.guard_radius - 175.0).abs() < 0.01);
}

#[test]
fn presentation_freezes_turret_and_weapon_bonus() {
    use crate::fixture_content::FixtureObject;
    use crate::game_logic::Team;
    let mut logic = hud_skirmish(
        "PresTurretBonus",
        &[FixtureObject::new("PresTB").kind_of("SELECTABLE").health(100.0)],
    );
    let id = logic
        .create_object("PresTB", Team::USA, glam::Vec3::new(1.0, 0.0, 1.0))
        .expect("id");
    {
        let obj = logic.host_object_mut(id).expect("obj");
        obj.turrets.turret_ai.turret_angle_deg = 33.0;
        obj.turrets.turret_ai.turret_pitch_deg = 12.0;
        obj.turrets.turret_ai.turret_idle_scanning = true;
        obj.armament.bonuses.enthusiastic = true;
        obj.armament.bonuses.horde = true;
        obj.armament.bonuses.frenzy = true;
        obj.armament.bonuses.frenzy_level = 2;
        obj.armament.bonuses.nationalism = true;
        obj.armament.bonuses.subliminal = true;
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert_eq!(frame.turret_idle_scan_count(), 1);
    assert_eq!(frame.horde_bonus_object_count(), 1);
    let ro = frame.objects.iter().find(|o| o.id == id).expect("ro");
    assert!((ro.weapon.turret.angle_deg - 33.0).abs() < 0.01);
    assert!((ro.weapon.turret.pitch_deg - 12.0).abs() < 0.01);
    assert!(ro.weapon.turret.idle_scanning);
    assert!(ro.weapon.bonuses.enthusiastic && ro.weapon.bonuses.horde);
    assert_eq!(ro.weapon.bonuses.frenzy_level, 2);
}

#[test]
fn upgrade_complete_freezes_into_presentation_events() {
    let mut logic = crate::game_logic::GameLogic::new();
    // Direct registry complete without full research path.
    let _ = logic
        .host_upgrades_mut()
        .record_complete("CaptureBuilding", 0, 1, 3);
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(
        frame.events.iter().any(|e| {
            matches!(
                e,
                PresentationEvent::UpgradeComplete {
                    name,
                    player_id: 0,
                    units_affected: 3,
                    ..
                } if name.to_ascii_lowercase().contains("capture")
            )
        }),
        "expected UpgradeComplete: {:?}",
        frame.events
    );
}

#[test]
fn script_and_radar_delivery_reset_with_the_hud_world() {
    let mut world = crate::game_logic::GameLogic::new();
    world.push_script_ui_message("Hold the line");
    let mut frame = PresentationFrame::try_publish(&mut world, 0, None, false).unwrap();
    frame.events.push(PresentationEvent::RadarMessage {
        team: crate::game_logic::Team::Neutral,
        text: "Incoming".into(),
        args: Vec::new(),
        position: glam::Vec3::ZERO,
        kind: 1,
    });
    let mut hud = crate::ui::GameHUD::new();
    hud.prepare_presentation_world(1);
    frame.apply_to_game_hud(&mut hud);
    frame.apply_to_game_hud(&mut hud);
    assert_eq!(hud.message_count_for_test(), 2);
    hud.prepare_presentation_world(2);
    frame.apply_to_game_hud(&mut hud);
    assert_eq!(hud.message_count_for_test(), 4);
}

#[test]
fn radar_delivery_is_once_per_hud_world_and_logic_frame() {
    let mut logic = crate::game_logic::GameLogic::new();
    let mut frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    frame.events = vec![PresentationEvent::RadarMessage {
        team: crate::game_logic::Team::Neutral,
        text: "test radar".into(),
        args: Vec::new(),
        position: glam::Vec3::ZERO,
        kind: 1,
    }];
    let mut first = crate::ui::GameHUD::new();
    let mut second = crate::ui::GameHUD::new();
    first.prepare_presentation_world(1);
    second.prepare_presentation_world(2);
    frame.apply_events_to_game_hud(&mut first);
    frame.apply_events_to_game_hud(&mut second);
    assert_eq!(first.message_count_for_test(), 1);
    assert_eq!(second.message_count_for_test(), 1);
    frame.apply_events_to_game_hud(&mut first);
    frame.apply_events_to_game_hud(&mut second);
    assert_eq!(first.message_count_for_test(), 1);
    assert_eq!(second.message_count_for_test(), 1);

    // Restoring/replacing a world may reuse the old logic-frame number.
    first.prepare_presentation_world(3);
    frame.apply_events_to_game_hud(&mut first);
    frame.apply_events_to_game_hud(&mut second);
    assert_eq!(first.message_count_for_test(), 2);
    assert_eq!(second.message_count_for_test(), 1);
}

#[test]
fn apply_events_routes_upgrade_and_owner_to_hud() {
    let mut logic = crate::game_logic::GameLogic::new();
    let _ = logic
        .host_upgrades_mut()
        .record_complete("CaptureBuilding", 0, 1, 1);
    logic.events.ownership_events.record(
        crate::game_logic::ObjectId(3),
        crate::game_logic::Team::GLA,
        None,
    );
    logic.events.ownership_events.complete_boundary();
    let mut frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let mut hud = crate::ui::GameHUD::new();
    let before = hud.message_count_for_test();
    frame.apply_events_to_game_hud(&mut hud);
    assert_eq!(
        hud.message_count_for_test(),
        before,
        "upgrade/owner must not print overlay text (C++ audio/radar only)"
    );

    frame.events.push(PresentationEvent::RadarMessage {
        team: crate::game_logic::Team::Neutral,
        text: "RADAR:UnitUnderAttack".into(),
        args: Vec::new(),
        position: glam::Vec3::ZERO,
        kind: 1,
    });
    let mut radar_hud = crate::ui::GameHUD::new();
    frame.apply_events_to_game_hud(&mut radar_hud);
    let after_radar = radar_hud.message_count_for_test();
    assert!(after_radar > 0, "RadarMessage must still reach the HUD");
    frame.apply_events_to_game_hud(&mut radar_hud);
    assert_eq!(
        radar_hud.message_count_for_test(),
        after_radar,
        "same freeze must not re-push radar every apply"
    );
}

#[test]
fn apply_events_queues_authored_fire_audio_without_inventing_attack_or_death_sounds() {
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    let mut template = ThingTemplate::new("PresentationAudioSource");
    template.set_health(100.0);
    template.add_kind_of(KindOf::Vehicle);
    logic.definitions.templates.insert(template.name.clone(), template);
    let frozen_position = glam::Vec3::new(23.0, 7.0, 41.0);
    let source = logic
        .create_object("PresentationAudioSource", Team::USA, frozen_position)
        .expect("owned audio source");
    let mut frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();

    // These pre-existing residual drains are outside this fixture's frozen
    // events. Clear their per-thread test leftovers before asserting exact
    // projection counts; neither one carries attack/death sound policy.

    frame.events = vec![
        PresentationEvent::AttackTargeted {
            attacker: source,
            target: Some(ObjectId(2)),
        },
        PresentationEvent::ObjectDestroyed {
            id: ObjectId(2),
            team: Team::GLA,
        },
    ];

    // C++ CommandXlat.cpp:495-510 selects authored VoiceAttack/VoiceAttackAir
    // on an order. ActiveBody.cpp:297-315 invokes authored DamageFX, and
    // FXList.cpp:74-99 plays its Sound nuggets. Neither observation invents
    // a generic attack or death sound in this presentation event projection.
    assert!(frame.collect_audio_events().is_empty());
    assert_eq!(frame.apply_events_to_audio(&mut logic), 0);
    assert!(logic.queued_audio_events.is_empty());

    // C++ FiringTracker.cpp:138-155 attaches the weapon's concrete FireSound
    // to its object; loop refresh is a distinct event from an attack order.
    const AUTHORED_FIRE_SOUND: &str = "PresentationFixtureAuthoredFireLoop";
    frame.events.push(PresentationEvent::WeaponFireLoopStarted {
        unit: source,
        sound: AUTHORED_FIRE_SOUND.into(),
    });
    logic.set_fixture_object_position(source, glam::Vec3::new(91.0, 2.0, 13.0));

    assert_eq!(frame.apply_events_to_audio(&mut logic), 1);
    assert_eq!(logic.queued_audio_events.len(), 1);
    let queued = &logic.queued_audio_events[0];
    assert_eq!(queued.event_type, AUTHORED_FIRE_SOUND);
    assert_eq!(queued.object_id, Some(source));
    assert_eq!(queued.position, Some(frozen_position));
    assert!(queued.is_looping);
    assert!(!queued.stop);
}

#[test]
fn heal_applied_freezes_from_last_drain() {
    let mut logic = crate::game_logic::GameLogic::new();
    logic.feedback.health_events.clear_heal();
    let target = super::super::admit_health_fixture_objects(&mut logic, 3);
    let body_frame = logic.timing.frame;
    let (object, events) = logic.host_object_and_health_events_mut(target).unwrap();
    object.active_body_ledger.health.current = 40.0;
    object.heal(48.0, events, body_frame);
    assert_eq!(object.active_body_ledger.health.current, 88.0);
    let _ = logic.feedback.health_events.drain_heal();
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(
        frame.events.iter().any(|e| {
            matches!(
                e,
                PresentationEvent::HealApplied { target, health }
                if target.0 == 3 && (*health - 88.0).abs() < 0.01
            )
        }),
        "expected HealApplied: {:?}",
        frame.events
    );
}

#[test]
fn economy_changed_freezes_from_last_drain() {
    let mut logic = crate::game_logic::GameLogic::new();
    logic.events.economy_events.record(0, 12345, 7);
    logic.events.economy_events.complete_boundary();
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(
        frame.events.iter().any(|e| {
            matches!(
                e,
                PresentationEvent::EconomyChanged {
                    player_id: 0,
                    supplies: 12345,
                    power_available: 7
                }
            )
        }),
        "expected EconomyChanged: {:?}",
        frame.events
    );
}

#[test]
fn supply_and_model_keys_freeze_from_host() {
    use crate::game_logic::{
        KindOf, Resources, Team, ThingTemplate,
        buildings::{BuildingData, BuildingType},
    };
    let mut logic = crate::game_logic::GameLogic::new();
    let mut ts = ThingTemplate::new("SupplyCenter");
    ts.set_health(1000.0);
    ts.add_kind_of(KindOf::Structure);
    ts.set_model("SCModel");
    logic.definitions.templates.insert("SupplyCenter".into(), ts);
    let mut tw = ThingTemplate::new("AmericaDozer");
    tw.set_health(200.0);
    tw.add_kind_of(KindOf::Vehicle);
    tw.add_kind_of(KindOf::Worker);
    tw.set_model("DozerModel");
    logic.definitions.templates.insert("AmericaDozer".into(), tw);
    let sc = logic
        .create_object("SupplyCenter", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let dz = logic
        .create_object("AmericaDozer", Team::USA, glam::Vec3::new(20.0, 0.0, 0.0))
        .unwrap();
    if let Some(o) = logic.host_object_mut(sc) {
        o.status.under_construction = false;
        o.work.construction.percent = 1.0;
        o.work.building_data = Some(Box::new(BuildingData::new(BuildingType::SupplyCenter)));
        o.work.stored_resources = Resources {
            supplies: 1500,
            power: 0,
        };
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let s = frame.objects.iter().find(|o| o.id == sc).unwrap();
    assert_eq!(s.supply.stored_supplies, 1500);
    assert_eq!(s.visual.model_key.as_deref(), Some("SCModel"));
    let d = frame.objects.iter().find(|o| o.id == dz).unwrap();
    assert_eq!(d.visual.model_key.as_deref(), Some("DozerModel"));
    assert_eq!(frame.supply_storage_structures().len(), 1);
    assert_eq!(frame.friendly_workers(Team::USA).len(), 1);
    let keys = frame.unique_model_keys();
    assert!(keys.iter().any(|k| k == "SCModel"));
    assert!(keys.iter().any(|k| k == "DozerModel"));
    assert_eq!(keys.len(), 2);
}

#[test]
fn building_type_freeze_from_host() {
    use crate::game_logic::{
        KindOf, Team, ThingTemplate,
        buildings::{BuildingData, BuildingType},
    };
    let mut logic = crate::game_logic::GameLogic::new();
    let mut tb = ThingTemplate::new("WarFact");
    tb.set_health(1000.0);
    tb.add_kind_of(KindOf::Structure);
    logic.definitions.templates.insert("WarFact".into(), tb);
    let mut tc = ThingTemplate::new("CC");
    tc.set_health(2000.0);
    tc.add_kind_of(KindOf::Structure);
    logic.definitions.templates.insert("CC".into(), tc);
    let wf = logic
        .create_object("WarFact", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let cc = logic
        .create_object("CC", Team::USA, glam::Vec3::new(30.0, 0.0, 0.0))
        .unwrap();
    if let Some(o) = logic.host_object_mut(wf) {
        o.status.under_construction = false;
        o.work.construction.percent = 1.0;
        o.work.building_data = Some(Box::new(BuildingData::new(BuildingType::WarFactory)));
    }
    if let Some(o) = logic.host_object_mut(cc) {
        o.status.under_construction = false;
        o.work.construction.percent = 1.0;
        o.work.building_data = Some(Box::new(BuildingData::new(BuildingType::CommandCenter)));
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let w = frame.objects.iter().find(|o| o.id == wf).unwrap();
    assert_eq!(w.production.building_type, Some(PresentationBuildingType::WarFactory));
    assert!(w.production.can_produce);
    assert!(w.production.building_type.unwrap().is_unit_producer());
    let c = frame.objects.iter().find(|o| o.id == cc).unwrap();
    assert_eq!(
        c.production.building_type,
        Some(PresentationBuildingType::CommandCenter)
    );
    assert!(c.production.can_produce);
    assert!(!c.production.building_type.unwrap().is_unit_producer());
    // Prefer war factory over command center for unit production.
    assert_eq!(frame.first_constructed_producer_id(Team::USA), Some(wf));
    assert_eq!(frame.unit_producer_structures().len(), 1);
}

#[test]
fn mobile_and_producer_freeze_from_host() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = crate::game_logic::GameLogic::new();
    let mut tu = ThingTemplate::new("Humvee");
    tu.set_health(200.0);
    tu.add_kind_of(KindOf::Vehicle);
    tu.add_kind_of(KindOf::Selectable);
    logic.definitions.templates.insert("Humvee".into(), tu);
    let mut tb = ThingTemplate::new("Barracks");
    tb.set_health(800.0);
    tb.add_kind_of(KindOf::Structure);
    tb.add_kind_of(KindOf::Selectable);
    logic.definitions.templates.insert("Barracks".into(), tb);
    let mut tw = ThingTemplate::new("Wall");
    tw.set_health(100.0);
    tw.add_kind_of(KindOf::Structure);
    logic.definitions.templates.insert("Wall".into(), tw);
    let u = logic
        .create_object("Humvee", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let b = logic
        .create_object("Barracks", Team::USA, glam::Vec3::new(10.0, 0.0, 0.0))
        .unwrap();
    let w = logic
        .create_object("Wall", Team::USA, glam::Vec3::new(20.0, 0.0, 0.0))
        .unwrap();
    if let Some(o) = logic.host_object_mut(b) {
        o.status.under_construction = false;
        o.work.construction.percent = 1.0;
        if o.work.building_data.is_none() {
            o.work.building_data = Some(Box::new(crate::game_logic::BuildingData::new(
                crate::game_logic::BuildingType::Barracks,
            )));
        }
    }
    if let Some(o) = logic.host_object_mut(w) {
        o.status.under_construction = false;
        o.work.construction.percent = 1.0;
        o.work.building_data = None;
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let hu = frame.objects.iter().find(|o| o.id == u).unwrap();
    assert!(hu.is_mobile);
    assert!(!hu.production.can_produce);
    let hb = frame.objects.iter().find(|o| o.id == b).unwrap();
    assert!(!hb.is_mobile);
    assert!(hb.production.can_produce);
    let hw = frame.objects.iter().find(|o| o.id == w).unwrap();
    assert!(hw.is_structure);
    assert!(!hw.production.can_produce);
    assert_eq!(frame.first_mobile_friendly_id(Team::USA), Some(u));
    assert_eq!(frame.first_constructed_producer_id(Team::USA), Some(b));
    assert_eq!(frame.friendly_roster(Team::USA).mobile, 1);
}

#[test]
fn script_notifications_survive_same_tick_republication_and_query_overlap() {
    let mut world = GameLogic::new();
    let mut hud = crate::ui::GameHUD::new();
    hud.prepare_presentation_world(1);
    let empty = PresentationFrame::try_publish(&mut world, 0, None, false).unwrap();
    empty.apply_events_to_game_hud(&mut hud);

    // ScriptActions.cpp:2523 posts every DISPLAY_TEXT, even identical labels.
    world.push_script_ui_message("Hold");
    let query = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
    query.apply_events_to_game_hud(&mut hud);
    assert_eq!(hud.message_count_for_test(), 1);
    world.push_script_ui_message("Hold");
    let first = PresentationFrame::try_publish(&mut world, 0, None, false).unwrap();
    first.apply_events_to_game_hud(&mut hud);
    first.clone().apply_events_to_game_hud(&mut hud);
    assert_eq!(hud.message_count_for_test(), 2);

    world.push_script_ui_message("Hold");
    let second = PresentationFrame::try_publish(&mut world, 0, None, false).unwrap();
    assert_eq!(second.frame, empty.frame);
    second.apply_events_to_game_hud(&mut hud);
    query.apply_events_to_game_hud(&mut hud);
    first.apply_events_to_game_hud(&mut hud);
    assert_eq!(hud.message_count_for_test(), 3);
    let mut peer = crate::ui::GameHUD::new();
    second.apply_events_to_game_hud(&mut peer);
    assert_eq!(peer.message_count_for_test(), 1);

    hud.prepare_presentation_world(2);
    first.apply_events_to_game_hud(&mut hud);
    assert_eq!(hud.message_count_for_test(), 5);
}

#[test]
fn script_notifications_keep_archive_compatibility_and_reset_with_the_match() {
    let mut world = GameLogic::new();
    world.push_script_ui_message("Before save");
    let frame = PresentationFrame::try_publish(&mut world, 0, None, false).unwrap();
    let encoded = generals_save::codec::encode(&frame).unwrap();
    let restored: PresentationFrame = generals_save::codec::decode_exact(&encoded).unwrap();
    assert_eq!(restored.messages.new_script_messages, ["Before save"]);
    let mut hud = crate::ui::GameHUD::new();
    hud.prepare_presentation_world(1);
    restored.apply_events_to_game_hud(&mut hud);
    restored.apply_events_to_game_hud(&mut hud);
    assert_eq!(hud.message_count_for_test(), 1);

    world.reset();
    hud.prepare_presentation_world(2);
    world.push_script_ui_message("After reset");
    let next = PresentationFrame::try_publish(&mut world, 0, None, false).unwrap();
    assert_eq!(next.messages.new_script_messages, ["After reset"]);
    next.apply_events_to_game_hud(&mut hud);
    assert_eq!(hud.message_count_for_test(), 2);
}

#[test]
fn selection_ids_follow_drawable_flags_when_the_player_list_is_empty() {
    use crate::game_logic::Object;

    let mut world = GameLogic::new();
    let mut template = ThingTemplate::new("Ranger");
    template.set_health(100.0);
    template.add_kind_of(KindOf::Selectable);
    let id = ObjectId(42);
    world.add_object(Object::new(template, id, Team::USA));
    let mut frame = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
    frame.objects[0].selected = true;
    frame.objects[0].selection.unselectable = false;
    frame.selected.clear();
    let mut ui = crate::ui::GameUIState::default();
    let mut hud = crate::ui::GameHUD::new();
    frame.apply_to_ui_state(&mut ui);
    frame.apply_to_game_hud_with_selection(&mut hud, ui.selected_unit_infos.clone());
    assert_eq!(ui.selection_panel.primary_object_id, Some(id));
    assert_eq!(hud.selected_unit_ids(), &[id]);
    assert_eq!(ui.selected_units, hud.selected_unit_ids());

    frame.selected = vec![ObjectId(999), id, id];
    frame.apply_to_ui_state(&mut ui);
    assert_eq!(ui.selected_units, frame.selected);
}

#[test]
fn radar_publication_transfers_each_alert_once_across_queries_ticks_and_worlds() {
    let mut world = GameLogic::new();
    let mut peer = GameLogic::new();
    let mut hud = crate::ui::GameHUD::new();
    hud.prepare_presentation_world(1);
    peer.queue_radar_message("peer");
    world.queue_radar_message("alert");
    let hints = PresentationFrame::try_preview_for_hints(&mut world, 0).unwrap();
    assert!(hints.events.is_empty());
    assert_eq!(world.radar_notification_snapshot().len(), 1);
    let query = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
    query.apply_events_to_game_hud(&mut hud);
    assert_eq!(hud.message_count_for_test(), 1);
    assert_eq!(world.radar_notification_snapshot().len(), 1);

    world.queue_radar_message("alert");
    let first = PresentationFrame::try_publish(&mut world, 0, None, false).unwrap();
    assert!(world.radar_notification_snapshot().is_empty());
    assert_eq!(peer.radar_notification_snapshot()[0].text, "peer");
    first.apply_events_to_game_hud(&mut hud);
    assert_eq!(hud.message_count_for_test(), 2);
    let mut late = crate::ui::GameHUD::new();
    first.apply_events_to_game_hud(&mut late);
    assert_eq!(late.message_count_for_test(), 2);

    world.queue_radar_message("alert");
    let second = PresentationFrame::try_publish(&mut world, 0, None, false).unwrap();
    assert_eq!(second.frame, first.frame);
    for frame in [&second, &first, &query, &second] {
        frame.apply_events_to_game_hud(&mut hud);
    }
    assert_eq!(hud.message_count_for_test(), 3);
    world.update_with_dt(generals_sim::time::LOGIC_FRAME_TIMESTEP);
    let next = PresentationFrame::try_publish(&mut world, 0, None, false).unwrap();
    assert_ne!(next.frame, first.frame);
    assert!(!next.events.iter().any(|e| matches!(e, PresentationEvent::RadarMessage { .. })));
    next.apply_events_to_game_hud(&mut hud);
    assert_eq!(hud.message_count_for_test(), 3);

    hud.prepare_presentation_world(2);
    let received = PresentationFrame::try_publish(&mut peer, 0, None, false).unwrap();
    received.apply_events_to_game_hud(&mut hud);
    assert_eq!(hud.message_count_for_test(), 4);
    let bytes = generals_save::codec::encode(&first).unwrap();
    let archived: PresentationFrame = generals_save::codec::decode_exact(&bytes).unwrap();
    hud.prepare_presentation_world(3);
    archived.apply_events_to_game_hud(&mut hud);
    archived.apply_events_to_game_hud(&mut hud);
    assert_eq!(hud.message_count_for_test(), 6);
}

#[test]
fn beacon_publication_keeps_all_visible_placements_once() {
    let mut world = GameLogic::new();
    let placements = vec![glam::Vec3::X; 35];
    for &position in &placements {
        world.note_beacon_placed(position);
    }
    let query = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
    assert_eq!(query.messages.new_beacons, placements);
    let first = PresentationFrame::try_publish(&mut world, 0, None, false).unwrap();
    assert_eq!(first.messages.new_beacons, placements);
    assert!(world.recent_beacons().is_empty());
    let next = PresentationFrame::try_publish(&mut world, 0, None, false).unwrap();
    assert!(next.messages.new_beacons.is_empty());
}
