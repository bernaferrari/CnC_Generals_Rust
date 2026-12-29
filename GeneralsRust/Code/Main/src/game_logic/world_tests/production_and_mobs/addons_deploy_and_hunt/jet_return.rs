use super::*;

#[test]
fn jet_out_of_ammo_paths_to_distant_airfield_then_rearms() {
    use crate::game_logic::{KindOf, ParkingPlaceMetadata, Team, ThingTemplate, Weapon};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    logic.override_world_size(4400.0, 512.0);
    ensure_test_player_for_team(&mut logic, Team::USA);
    let mut af_tmpl = ThingTemplate::new("AmericaAirfield");
    af_tmpl
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSAirfield)
        .add_kind_of(KindOf::Attackable)
        .set_health(1000.0);
    af_tmpl.docking.parking_place = Some(ParkingPlaceMetadata {
        num_rows: 2,
        num_cols: 2,
        approach_height: 50.0,
        landing_deck_height_offset: 0.0,
        has_runways: true,
        park_in_hangars: true,
        heal_amount_per_second: 10.0,
    });
    logic.definitions.templates.insert("AmericaAirfield".into(), af_tmpl);

    let mut jet_tmpl = ThingTemplate::new("AmericaJetRaptor");
    jet_tmpl.weapons.primary_weapon_name = Some("HostTestRaptorJetMissileWeapon".into());
    jet_tmpl
        .add_kind_of(KindOf::Aircraft)
        .add_kind_of(KindOf::Attackable)
        .set_health(100.0);
    logic.definitions.templates.insert("AmericaJetRaptor".into(), jet_tmpl);

    let af_id = logic
        .create_object("AmericaAirfield", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("af");
    let jet_id = logic
        .create_object("AmericaJetRaptor", Team::USA, Vec3::new(2000.0, 0.0, 40.0))
        .expect("jet");

    {
        let jet = logic.objects.get_mut(&jet_id).unwrap();
        crate::fixture_content::arm_with_stats_and_fields(
            jet,
            crate::game_logic::Weapon {
                damage: 50.0,
                range: 200.0,
                reload_time: 0.0,
                clip_size: 4,
                can_target_air: true,
                can_target_ground: true,
                ..Default::default()
            },
            &["AutoReloadsClip = RETURN_TO_BASE"],
        );
        jet.armament.weapon.as_mut().unwrap().last_fire_time = -100.0;
        jet.armament.weapon.as_mut().unwrap().ammo = Some(0);
        jet.status.airborne_target = true;
    }
    assert!(
        logic
            .objects
            .get(&jet_id)
            .unwrap()
            .needs_return_to_base_rearm()
    );

    assert!(!logic.host_object(jet_id).unwrap().status.off_map);
    assert!(!logic.host_object(af_id).unwrap().status.off_map);
    // Distant: path toward airfield (not docked yet).
    assert!(logic.try_return_to_base_rearm(jet_id));
    {
        let jet = logic.objects.get(&jet_id).unwrap();
        assert_ne!(jet.transit.contained_by, Some(af_id), "still en route");
        assert!(
            jet.movement.target_position.is_some()
                || !jet.movement.path.is_empty()
                || matches!(jet.ai_state(), AIState::Moving),
            "should path toward airfield"
        );
        // Ammo still empty until dock.
        assert_eq!(jet.armament.weapon.as_ref().unwrap().ammo, Some(0));
    }

    // C++ lands on the runway then taxis; dock only once grounded at the pad.
    {
        let (jet, fixture_partition_jet) = logic.host_object_and_partition_mut(jet_id).unwrap();
        jet.set_position_with_partition_owner(
            Vec3::new(0.0, 0.0, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_jet,
        );
        jet.status.airborne_target = false;
        jet.aircraft.jet_ai.rtb_landing_phase = crate::game_logic::object::JET_RTB_PHASE_TAXI;
        if let Some(w) = jet.armament.weapon.as_mut() {
            w.ammo = Some(0);
        }
    }
    assert!(logic.try_return_to_base_rearm(jet_id));
    {
        let jet = logic.objects.get(&jet_id).unwrap();
        assert_eq!(jet.transit.contained_by, Some(af_id));
        assert_eq!(jet.armament.weapon.as_ref().unwrap().ammo, Some(0));
        assert!(jet.needs_return_to_base_rearm());
    }
    logic.timing.frame = logic.timing.frame.saturating_add(1);
    assert!(logic.try_return_to_base_rearm(jet_id));
    {
        let jet = logic.objects.get(&jet_id).unwrap();
        assert_eq!(jet.armament.weapon.as_ref().unwrap().ammo, Some(4));
        assert!(!jet.needs_return_to_base_rearm());
    }
}

#[test]
fn jet_airfield_rearm_waits_clip_reload_frames() {
    use crate::game_logic::host_raptor::{RAPTOR_CLIP_RELOAD_FRAMES, RAPTOR_CLIP_SIZE};
    use crate::game_logic::{KindOf, ParkingPlaceMetadata, Team, ThingTemplate, Weapon};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    let mut af_tmpl = ThingTemplate::new("AmericaAirfield");
    af_tmpl
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSAirfield)
        .set_health(1000.0);
    af_tmpl.docking.parking_place = Some(ParkingPlaceMetadata {
        num_rows: 2,
        num_cols: 2,
        approach_height: 50.0,
        landing_deck_height_offset: 0.0,
        has_runways: true,
        park_in_hangars: true,
        heal_amount_per_second: 10.0,
    });
    logic.definitions.templates.insert("AmericaAirfield".into(), af_tmpl);
    let mut jet_tmpl = ThingTemplate::new("AmericaJetRaptor");
    jet_tmpl.weapons.primary_weapon_name = Some("HostTestRaptorJetMissileWeapon".into());
    jet_tmpl.add_kind_of(KindOf::Aircraft).set_health(100.0);
    logic.definitions.templates.insert("AmericaJetRaptor".into(), jet_tmpl);

    let af_id = logic
        .create_object("AmericaAirfield", Team::USA, Vec3::ZERO)
        .unwrap();
    let jet_id = logic
        .create_object("AmericaJetRaptor", Team::USA, Vec3::new(40.0, 40.0, 0.0))
        .unwrap();
    {
        let (jet, fixture_partition_jet) = logic.host_object_and_partition_mut(jet_id).unwrap();
        crate::fixture_content::arm_with_stats_and_fields(
            jet,
            crate::game_logic::Weapon {
                damage: 50.0,
                range: 200.0,
                reload_time: 0.0,
                clip_size: RAPTOR_CLIP_SIZE,
                // Retail ClipReload 8000ms → 240 frames @ 30 FPS.
            clip_reload_time: (RAPTOR_CLIP_RELOAD_FRAMES as f32) / 30.0,
                can_target_air: true,
                can_target_ground: true,
                ..Default::default()
            },
            &["AutoReloadsClip = RETURN_TO_BASE"],
        );
        jet.armament.weapon.as_mut().unwrap().last_fire_time = -100.0;
        jet.armament.weapon.as_mut().unwrap().ammo = Some(0);
        jet.status.airborne_target = false;
        jet.aircraft.jet_ai.rtb_landing_phase = crate::game_logic::object::JET_RTB_PHASE_TAXI;
        jet.set_position_with_partition_owner(
            Vec3::ZERO,
            0,
            &mut Default::default(),
            fixture_partition_jet,
        );
    }

    logic.timing.frame = 10;
    assert!(logic.try_return_to_base_rearm(jet_id));
    {
        let jet = logic.objects.get(&jet_id).unwrap();
        assert_eq!(jet.transit.contained_by, Some(af_id), "must dock immediately");
        assert_eq!(
            jet.armament.weapon.as_ref().unwrap().ammo,
            Some(0),
            "ammo still empty during ClipReload"
        );
        assert_eq!(
            jet.airfield_rearm_ready_frame(),
            Some(10 + RAPTOR_CLIP_RELOAD_FRAMES)
        );
        assert!(jet.needs_return_to_base_rearm());
    }

    // Mid-reload: C++ setClipPercentFull((reloadTime-(done-now))/reloadTime).
    logic.timing.frame = 10 + RAPTOR_CLIP_RELOAD_FRAMES - 1;
    assert!(logic.try_return_to_base_rearm(jet_id));
    assert_eq!(
        logic
            .objects
            .get(&jet_id)
            .unwrap()
            .armament.weapon
            .as_ref()
            .unwrap()
            .ammo,
        Some(3)
    );

    // ClipReload elapsed → full rearm.
    logic.timing.frame = 10 + RAPTOR_CLIP_RELOAD_FRAMES;
    assert!(logic.try_return_to_base_rearm(jet_id));
    {
        let jet = logic.objects.get(&jet_id).unwrap();
        assert_eq!(jet.armament.weapon.as_ref().unwrap().ammo, Some(RAPTOR_CLIP_SIZE));
        assert!(jet.airfield_rearm_ready_frame().is_none());
        assert!(!jet.needs_return_to_base_rearm());
    }
}

#[test]
fn empty_jet_circles_last_airfield_instead_of_bleeding_in_place() {
    use crate::game_logic::{Team, Weapon};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    // C++ airfields always author ParkingPlaceBehavior; JetAI RTB reservation
    // additionally needs the exact-controller owner pair (airfield.rs:1262).
    ensure_test_player_for_team(&mut logic, Team::USA);
    logic.admit_object_ini_sources([(
        "raptor-fuel.ini".into(),
        r#"
Object AmericaAirfield
  KindOf = STRUCTURE FS_AIRFIELD
  Body = ActiveBody Body
    MaxHealth = 1000
    InitialHealth = 1000
  End
  Behavior = ParkingPlaceBehavior Parking
    NumRows = 2
    NumCols = 2
    ApproachHeight = 50
    HasRunways = Yes
    ParkInHangars = Yes
    HealAmountPerSecond = 10
  End
End
Object AmericaJetRaptor
  KindOf = VEHICLE AIRCRAFT
  UnitSpecificSounds
    VoiceLowFuel = RaptorVoiceLowFuel
  End
  Body = ActiveBody Body
    MaxHealth = 100
    InitialHealth = 100
  End
  Behavior = JetAIUpdate JetAI
    OutOfAmmoDamagePerSecond = 10%
  End
  WeaponSet
    Conditions = None
    Weapon = PRIMARY HostTestRaptorJetMissileWeapon
  End
End
"#
        .into(),
    )])
    .unwrap();

    let af_id = logic
        .create_object("AmericaAirfield", Team::USA, Vec3::ZERO)
        .expect("af");
    let jet_id = logic
        .create_object("AmericaJetRaptor", Team::USA, Vec3::new(2000.0, 50.0, 0.0))
        .expect("jet");
    {
        let jet = logic.objects.get_mut(&jet_id).unwrap();
        jet.work.producer_id = Some(af_id);
        jet.status.airborne_target = true;
        crate::fixture_content::arm_with_stats_and_fields(
            jet,
            crate::game_logic::Weapon {
                damage: 50.0,
                range: 200.0,
                reload_time: 0.0,
                clip_size: 4,
                can_target_air: true,
                can_target_ground: true,
                ..Default::default()
            },
            &["AutoReloadsClip = RETURN_TO_BASE"],
        );
        jet.armament.weapon.as_mut().unwrap().last_fire_time = -100.0;
        jet.armament.weapon.as_mut().unwrap().ammo = Some(0);
    }

    logic
        .tick_out_of_ammo_jet_damage()
        .expect("receiving AI operation succeeds");
    let hp_after_first = logic.objects.get(&jet_id).unwrap().active_body_ledger.health.current;
    assert!(
        (hp_after_first - 100.0).abs() < 1e-3,
        "must not bleed while a live airfield exists or while flying home"
    );

    logic.destroy_object(af_id).unwrap();
    // C++ GameLogic deletes the destroyed airfield at the end of that frame, so
    // getPP(producerID) is NULL on the jet's next update (JetAIUpdate.cpp:1509).
    logic.process_destroy_list();
    if let Some(af) = logic.objects.get_mut(&af_id) {
        af.status.destroyed = true;
        af.active_body_ledger.health.current = 0.0;
    }
    let hp_before = logic.objects.get(&jet_id).unwrap().active_body_ledger.health.current;
    logic
        .tick_out_of_ammo_jet_damage()
        .expect("receiving AI operation succeeds");
    {
        let jet = logic.objects.get(&jet_id).unwrap();
        assert!(
            (jet.active_body_ledger.health.current - hp_before).abs() < 1e-3,
            "must not bleed in place after airfield dies"
        );
        assert!(
            !jet.jet_circling_dead_airfield(),
            "still returning to last airfield"
        );
        let goal = jet.jet_producer_location_vec().expect("remembered wreck");
        assert!(goal.x.abs() < 1.0 && goal.z.abs() < 1.0);
    }

    {
        let (jet, fixture_partition_jet) = logic.host_object_and_partition_mut(jet_id).unwrap();
        jet.set_position_with_partition_owner(
            Vec3::new(5.0, 50.0, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_jet,
        );
        // Arriving over the wreck completes the move: the return path is done
        // (the circling state only begins once the jet's own move has finished).
        jet.movement.clear_path();
        jet.movement.target_position = None;
        jet.motion.navigation.waiting_for_path = false;
    }
    logic.queued_audio_events.clear();
    logic
        .tick_out_of_ammo_jet_damage()
        .expect("receiving AI operation succeeds");
    {
        let jet = logic.objects.get(&jet_id).unwrap();
        assert!(jet.jet_circling_dead_airfield());
        assert!(
            jet.active_body_ledger.health.current < hp_before - 1e-4,
            "OutOfAmmoDamage only after circling the wreck"
        );
    }
    let events: Vec<&str> = logic
        .queued_audio_events
        .iter()
        .map(|e| e.event_type.as_str())
        .collect();
    assert_eq!(
        events,
        vec!["RaptorVoiceLowFuel"],
        "circling enter plays authored PerUnitSound VoiceLowFuel at the jet"
    );
    assert!(
        !events
            .iter()
            .any(|e| *e == "VoiceLowFuel" || *e == "AmericaJetRaptorVoiceLowFuel"),
        "must not queue slot token or invented concat"
    );
}
