use super::*;

#[test]
fn jet_stop_idle_timer_sneaky_and_lockon() {
    let mut _attack_output = crate::game_logic::host_attack_log::AttackEvents::default();

    use crate::game_logic::object::{
        HostJetPendingResume, JetAiTickAction, STEALTH_FIGHTER_LOCKON_TIME_FRAMES,
    };
    use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate};
    use glam::Vec3;

    // Authored Aurora JetAI fields (AmericaAir.ini) — not template-name invent.
    let mut world = GameLogic::new();
    world.add_player(Player::new(0, Team::USA, "USA", true));
    let aurora_ini = "Object AmericaJetAurora
KindOf = AIRCRAFT CAN_ATTACK SELECTABLE
Body = ActiveBody Body
MaxHealth = 80
InitialHealth = 80
End
Behavior = JetAIUpdate JetAI
    SneakyOffsetWhenAttacking = -20.0
    AttackLocomotorType = SET_SUPERSONIC
    AttackLocomotorPersistTime = 100
    AttackersMissPersistTime = 2000
    ReturnForAmmoLocomotorType = SET_SLUGGISH
    ReturnToBaseIdleTime = 10000
End
Locomotor = SET_NORMAL AuroraJetLocomotor
Locomotor = SET_SUPERSONIC AuroraJetSupersonicLocomotor
Locomotor = SET_SLUGGISH AuroraJetSluggishLocomotor
Locomotor = SET_TAXIING BasicJetTaxiLocomotor
End
";
    world
        .admit_receiving_module_content(
            crate::assets::ReceivingObjectContent::from_sources([(
                "aurora-jet-ai.ini".into(),
                aurora_ini.into(),
            )])
            .unwrap(),
        )
        .unwrap();
    assert!(world.ensure_host_spawn_template("AmericaJetAurora"));
    let mut aurora_t = world
        .definitions.templates
        .get("AmericaJetAurora")
        .cloned()
        .expect("aurora template");
    aurora_t.add_kind_of(KindOf::Aircraft);
    let mut aurora = Object::new(aurora_t, ObjectId(1), Team::USA);
    aurora.set_position(Vec3::new(0.0, 50.0, 0.0));
    aurora.status.airborne_target = true;
    aurora.set_ai_state(
        AIState::Idle,
        world.timing.frame,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    aurora.status.attacking = true;
    let persist = aurora.tick_jet_ai_update(10);
    assert_eq!(persist, JetAiTickAction::None);
    aurora.status.attacking = false;
    aurora.set_ai_state(
        AIState::Idle,
        10,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    let _ = aurora.tick_jet_ai_update(11);
    assert_eq!(
        aurora.aircraft.jet_ai.return_to_base_frame,
        11 + crate::game_logic::host_aurora_bomb::AURORA_JET_RETURN_TO_BASE_IDLE_FRAMES
    );
    aurora.aircraft.jet_ai.return_to_base_frame = 12;
    assert_eq!(aurora.tick_jet_ai_update(12), JetAiTickAction::ReturnToBase);
    aurora.notify_jet_victim_is_dead(40);
    assert_eq!(aurora.aircraft.jet_ai.return_to_base_frame, 40);

    aurora.status.attacking = true;
    let _ = aurora.tick_jet_ai_update(50);
    let off = aurora.get_sneaky_targeting_offset(50).expect("sneaky");
    assert!((off.length() - 20.0).abs() < 0.01);
    assert_eq!(
        aurora.motion.locomotor.cur_locomotor_set.as_deref(),
        Some("SET_SUPERSONIC")
    );
    assert!(
        generals_sim::combat::countermeasures::victim_locomotor_is_supersonic(
            aurora.get_cur_locomotor_set_token()
        )
    );
    assert!(
        aurora.movement.max_speed > 200.0,
        "SET_SUPERSONIC must dash faster than cruise, got {}",
        aurora.movement.max_speed
    );

    aurora.status.attacking = false;
    let persist_frames = aurora.jet_attack_loco_persist_frames();
    let _ = aurora.tick_jet_ai_update(50 + persist_frames);
    assert_eq!(aurora.aircraft.jet_ai.attack_loco_expire_frame, 0);
    assert_eq!(
        aurora.motion.locomotor.cur_locomotor_set.as_deref(),
        Some("SET_NORMAL")
    );
    aurora.status.attacking = true;
    let _ = aurora.tick_jet_ai_update(50);

    // JetAIUpdateModuleData::m_lockonTime defaults to 0 (JetAIUpdate.cpp:1640);
    // only an authored `LockonTime` arms addTargeter, so the Stealth Fighter is
    // INI-admitted like every C++ object.
    let mut sf = Object::new(
        authored_lockon_stealth_fighter_template(),
        ObjectId(2),
        Team::USA,
    );
    sf.set_position(Vec3::new(10.0, 40.0, 0.0));
    sf.add_jet_targeter(ObjectId(9), true, 100);
    assert!(sf.is_temporarily_preventing_aim_success(100));
    assert!(!sf.is_temporarily_preventing_aim_success(100 + STEALTH_FIGHTER_LOCKON_TIME_FRAMES));
    let _ = sf.tick_jet_ai_update(101);
    assert!(sf.aircraft.jet_ai.lockon_pos.is_some());

    let mut raptor_t = ThingTemplate::new("AmericaJetRaptor");
    raptor_t.add_kind_of(KindOf::Aircraft);
    raptor_t.weapons.primary_weapon_name = Some("HostTestRaptorJetMissileWeapon".into());
    let mut raptor = Object::new(raptor_t, ObjectId(3), Team::USA);
    raptor.status.airborne_target = true;
    raptor.set_ai_state(
        AIState::GuardingArea,
        0,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    raptor.mark_jet_command_for_reload_interrupt(true);
    crate::fixture_content::arm_with_stats_and_fields(
        &mut raptor,
        crate::game_logic::Weapon {
            ammo: Some(0),
            clip_size: 2,
            ..crate::game_logic::Weapon::default()
        },
        &["AutoReloadsClip = RETURN_TO_BASE"],
    );

    assert!(raptor.needs_return_to_base_rearm());
    assert!(raptor.jet_empty_clip_should_auto_rtb(3));
    assert_eq!(raptor.tick_jet_ai_update(3), JetAiTickAction::ReturnToBase);
    assert!(raptor.aircraft.jet_ai.has_pending_command);
    assert_eq!(
        raptor.aircraft.jet_ai.pending_resume,
        HostJetPendingResume::GuardArea
    );

    raptor.set_ai_state(
        AIState::Attacking,
        3,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    raptor.targeting.target = Some(ObjectId(9));
    raptor.aircraft.jet_ai.allow_interrupt_for_reload = false;
    raptor.aircraft.jet_ai.has_pending_command = false;
    assert!(!raptor.jet_empty_clip_should_auto_rtb(3));
    raptor.begin_guard_retaliate(
        ObjectId(9),
        Some(Vec3::ZERO),
        None,
        3,
        &mut _attack_output,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    assert!(
        raptor.aircraft.jet_ai.allow_interrupt_for_reload,
        "C++ GUARD_RETALIATE sets ALLOW_INTERRUPT_AND_RESUME_OF_CUR_STATE_FOR_RELOAD"
    );
    assert_eq!(raptor.tick_jet_ai_update(4), JetAiTickAction::ReturnToBase);
}

#[test]
fn jet_takeoff_pause_afterburner_and_lift_ramp() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "jet_takeoff_pause_afterburner_and_lift_ramp",
        || {
            use crate::game_logic::{KindOf, Team, ThingTemplate};
            use glam::Vec3;
            // The ramp requires authored flight lift; a minimal name-only catalog
            // seed promises speed, not the complete retail Locomotor definition.
            use crate::game_logic::host_upgrade_module::{
                AuthoredLocomotorSet, HostLocomotorSetKind,
            };
            use game_engine::common::ini::ini_locomotor::parse_locomotor_template_definition;
            // This jet's own catalog: retail fallback plus the authored lift pair.
            let mut catalog = crate::game_logic::locomotor_bootstrap::fixture_locomotor_store();
            for (name, surfaces, speed, lift) in [
                ("FixtureRaptorFlight", "AIR", "175", "120"),
                ("FixtureRaptorTaxi", "GROUND", "50", "0"),
            ] {
                let properties = [
                    ("Surfaces", surfaces),
                    ("Speed", speed),
                    ("Lift", lift),
                    ("LiftDamaged", "80"),
                ]
                .into_iter()
                .map(|(key, value)| (key.to_string(), value.to_string()))
                .collect();
                let definition = parse_locomotor_template_definition(name, &properties).unwrap();
                catalog.add_template(definition).unwrap();
            }
            let mut t = ThingTemplate::new("AmericaJetRaptor");
            t.add_kind_of(KindOf::Aircraft);
            t.locomotion.authored_locomotor_sets = Some(vec![
                AuthoredLocomotorSet {
                    kind: HostLocomotorSetKind::Normal,
                    members: vec!["FixtureRaptorFlight".into()],
                },
                AuthoredLocomotorSet {
                    kind: HostLocomotorSetKind::Taxiing,
                    members: vec!["FixtureRaptorTaxi".into()],
                },
            ]);
            let mut jet = Object::new(t, ObjectId(4), Team::USA);
            let flight_binding =
                crate::game_logic::locomotor_bootstrap::resolve_host_locomotor_binding_from_store(
                    &catalog,
                    "FixtureRaptorFlight",
                )
                .expect("authored Raptor flight locomotor");
            assert!((flight_binding.max_lift - 120.0 / 900.0).abs() < 1e-6);
            jet.set_position(Vec3::new(0.0, 0.0, 0.0));
            jet.apply_taxiing_locomotor_set_for_surfaces_in(0, Some(&catalog));
            assert_eq!(jet.motion.locomotor.cur_locomotor_set.as_deref(), Some("SET_TAXIING"));
            // Retail Locomotor.ini: BasicJetTaxiLocomotor Speed = 50 dist/sec.
            assert!((jet.movement.max_speed - 50.0).abs() < 0.05);

            jet.begin_jet_runway_takeoff_in(
                0,
                Vec3::new(100.0, 0.0, 0.0),
                100.0,
                false,
                Some(&catalog),
            );
            assert!(jet.aircraft.jet_ai.afterburners_on);
            assert!(jet.aircraft.jet_ai.takeoff_in_progress);
            assert_eq!(jet.motion.locomotor.max_lift, 0.0);
            assert!(
                !jet.aircraft.jet_ai.allow_air_loco,
                "pause still uses the taxi locomotor"
            );
            assert!(!jet.jet_should_transfer_runway(0));
            assert!(jet.jet_should_transfer_runway(1));
            let _ = jet.tick_jet_takeoff_lift_in(1, Some(&catalog));
            jet.set_position(Vec3::new(50.0, 0.0, 0.0));
            let pause_until = jet.aircraft.jet_ai.takeoff_pause_until;
            let _ = jet.tick_jet_takeoff_lift_in(pause_until, Some(&catalog));
            assert_eq!(
                jet.aircraft.jet_ai.takeoff_max_lift, flight_binding.max_lift,
                "C++ captures flight lift when the pause ends and NORMAL is selected"
            );
            assert!(
                jet.motion.locomotor.max_lift > 0.0 && jet.motion.locomotor.max_lift < flight_binding.max_lift,
                "lift={}",
                jet.motion.locomotor.max_lift
            );
            assert_eq!(jet.motion.locomotor.max_lift, flight_binding.max_lift * 0.25);
        },
    );
}

#[test]
fn jet_takeoff_recaptures_damage_conditioned_flight_lift_each_episode() {
    use generals_sim::object::BodyDamageType;
    use glam::Vec3;
    let mut template = ThingTemplate::new("AmericaJetRaptor");
    template.add_kind_of(KindOf::Aircraft);
    let mut jet = Object::new(template, ObjectId(944103), Team::USA);
    let flight_binding =
        crate::game_logic::locomotor_bootstrap::fixture_locomotor_binding("RaptorJetLocomotor")
            .unwrap();
    for (now, damage, expected_lift) in [
        (0, BodyDamageType::Pristine, flight_binding.max_lift),
        (
            100,
            BodyDamageType::ReallyDamaged,
            flight_binding.max_lift_damaged,
        ),
    ] {
        jet.active_body_ledger.body_damage_state = damage;
        jet.set_position(Vec3::ZERO);
        jet.begin_jet_runway_takeoff(now, Vec3::new(100.0, 0.0, 0.0), 100.0, false);
        assert_eq!(
            jet.aircraft.jet_ai.takeoff_max_lift, 0.0,
            "no stale previous episode cap"
        );
        let deadline = jet.aircraft.jet_ai.takeoff_pause_until;
        let _ = jet.tick_jet_ai_update(deadline - 1);
        assert!(!jet.aircraft.jet_ai.allow_air_loco);
        assert_eq!(jet.motion.locomotor.max_lift, 0.0);
        jet.set_position(Vec3::new(50.0, 0.0, 0.0));
        let _ = jet.tick_jet_ai_update(deadline);
        assert!(jet.aircraft.jet_ai.allow_air_loco);
        assert_eq!(jet.aircraft.jet_ai.takeoff_max_lift, expected_lift);
        assert_eq!(jet.motion.locomotor.max_lift, expected_lift * 0.25);
        jet.finish_jet_takeoff();
        assert_eq!(
            jet.max_lift_per_tick_squared(),
            expected_lift,
            "source damage-conditioned template remains effective after cap release"
        );
        assert_eq!(
            jet.motion.locomotor.max_lift,
            crate::game_logic::locomotor_bootstrap::DEFAULT_HOST_LIFT_CAP
        );
    }
}

#[test]
fn jet_lockon_rearms_after_targeter_removed() {
    use crate::game_logic::object::STEALTH_FIGHTER_LOCKON_TIME_FRAMES;
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut sf_t = ThingTemplate::new("AmericaJetStealthFighter");
    sf_t.add_kind_of(KindOf::Aircraft)
        .set_primary_weapon_name("StealthJetMissileWeapon");
    let mut sf = Object::new(sf_t, ObjectId(2), Team::USA);
    sf.add_jet_targeter(ObjectId(9), true, 100);
    assert!(sf.is_temporarily_preventing_aim_success(100));
    assert!(!sf.is_temporarily_preventing_aim_success(100 + STEALTH_FIGHTER_LOCKON_TIME_FRAMES));
    sf.add_jet_targeter(ObjectId(9), false, 200);
    assert!(sf.aircraft.jet_ai.targeted_by.is_empty());
    assert_eq!(sf.aircraft.jet_ai.untargetable_expire_frame, 0);
    sf.add_jet_targeter(ObjectId(11), true, 200);
    assert!(
        sf.is_temporarily_preventing_aim_success(200),
        "new targeting episode must re-arm LockonTime"
    );
    assert!(!sf.is_temporarily_preventing_aim_success(200 + STEALTH_FIGHTER_LOCKON_TIME_FRAMES));
}

#[test]
fn jet_taxi_to_takeoff_does_not_enable_afterburners() {
    use crate::game_logic::host_enum_table_residual::{
        jetafterburner_model_bit, jetexhaust_model_bit,
    };
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    use glam::Vec3;
    let mut t = ThingTemplate::new("AmericaJetRaptor");
    t.add_kind_of(KindOf::Aircraft);
    let mut jet = Object::new(t, ObjectId(5), Team::USA);
    jet.apply_taxiing_locomotor_set();
    jet.movement.velocity = Vec3::new(8.0, 0.0, 0.0);
    jet.arm_jet_taxi_to_takeoff(
        Vec3::new(40.0, 0.0, 0.0),
        Vec3::new(120.0, 0.0, 0.0),
        80.0,
        false,
    );
    let _ = jet.tick_jet_ai_update(1);
    assert!(!jet.aircraft.jet_ai.afterburners_on);
    assert!(jet.aircraft.jet_ai.taxi_to_takeoff);
    let ab = 1u128 << jetafterburner_model_bit();
    let ex = 1u128 << jetexhaust_model_bit();
    assert_eq!(
        jet.model_condition_bits & ab,
        0,
        "no takeoff afterburner on taxi"
    );
    assert_eq!(
        jet.model_condition_bits & ex,
        0,
        "no JETEXHAUST on ground taxi"
    );
    assert!(!jet.jet_reached_runway_head());
    jet.set_position(Vec3::new(40.0, 0.0, 0.0));
    assert!(jet.jet_reached_runway_head());
    jet.begin_jet_runway_takeoff(10, Vec3::new(120.0, 0.0, 0.0), 80.0, false);
    assert!(jet.aircraft.jet_ai.afterburners_on);
    jet.finish_jet_takeoff();
    assert!(!jet.aircraft.jet_ai.afterburners_on);
}

#[test]
fn jet_taxi_takeoff_sets_precise_z_and_ultra_accurate() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    use glam::Vec3;
    let mut t = ThingTemplate::new("AmericaJetRaptor");
    t.add_kind_of(KindOf::Aircraft);
    let mut jet = Object::new(t, ObjectId(15), Team::USA);
    jet.arm_jet_taxi_to_takeoff(
        Vec3::new(40.0, 0.0, 0.0),
        Vec3::new(120.0, 0.0, 0.0),
        80.0,
        false,
    );
    assert!(jet.motion.locomotor.precise_z_pos, "JetTaxi PRECISE_Z_POS");
    assert!(jet.motion.locomotor.ultra_accurate, "JetTaxi ULTRA_ACCURATE");
    assert!(jet.motion.navigation.allow_invalid_position, "JetTaxi ALLOW_INVALID_POSITION");
    jet.begin_jet_runway_takeoff(10, Vec3::new(120.0, 50.0, 0.0), 80.0, false);
    assert!(jet.motion.locomotor.precise_z_pos, "JetTakeoff PRECISE_Z_POS");
    assert!(jet.motion.locomotor.ultra_accurate, "JetTakeoff ULTRA_ACCURATE");
    jet.finish_jet_takeoff();
    assert!(!jet.motion.locomotor.precise_z_pos, "takeoff onExit clears PRECISE_Z_POS");
    assert!(!jet.motion.locomotor.ultra_accurate, "takeoff onExit clears ULTRA_ACCURATE");
    assert!(
        !jet.motion.navigation.allow_invalid_position,
        "takeoff onExit clears ALLOW_INVALID_POSITION"
    );
}

#[test]
fn jet_exhaust_only_in_forward_flight() {
    use crate::game_logic::host_enum_table_residual::jetexhaust_model_bit;
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    use glam::Vec3;
    let mut t = ThingTemplate::new("AmericaJetRaptor");
    t.add_kind_of(KindOf::Aircraft);
    let mut jet = Object::new(t, ObjectId(6), Team::USA);
    let ex = 1u128 << jetexhaust_model_bit();
    jet.apply_airborne_locomotor_set();
    jet.status.airborne_target = true;
    jet.movement.velocity = Vec3::ZERO;
    let _ = jet.tick_jet_ai_update(1);
    assert_eq!(jet.model_condition_bits & ex, 0, "hover has no exhaust");
    jet.movement.velocity = Vec3::new(40.0, 0.0, 0.0);
    let _ = jet.tick_jet_ai_update(2);
    assert_ne!(
        jet.model_condition_bits & ex,
        0,
        "forward flight shows exhaust"
    );
}

#[test]
fn jet_stop_and_enter_airfield_land() {
    use crate::game_logic::{GameLogic, Team};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    // C++ loads Object INI before NewGame: the airfield authors its
    // ParkingPlaceBehavior and the Raptor its JetAIUpdate.
    logic
        .admit_receiving_module_content(
            crate::assets::ReceivingObjectContent::from_sources([(
                "jet-stop-airfield.ini".into(),
                r#"
Object AmericaAirfield
  KindOf = STRUCTURE FS_AIRFIELD
  Body = ActiveBody BodyTag
    MaxHealth = 1000
    InitialHealth = 1000
  End
  Behavior = ParkingPlaceBehavior ParkingTag
    NumRows = 2
    NumCols = 2
    ApproachHeight = 50.0
    LandingDeckHeightOffset = 0.0
    HasRunways = Yes
    ParkInHangars = No
    HealAmountPerSecond = 10.0
  End
End
Object AmericaJetRaptor
  KindOf = AIRCRAFT
  Body = ActiveBody BodyTag
    MaxHealth = 80
    InitialHealth = 80
  End
  Behavior = JetAIUpdate AiTag
    NeedsRunway = Yes
  End
End
"#
                .into(),
            )])
            .unwrap(),
        )
        .unwrap();
    let af = logic
        .create_object("AmericaAirfield", Team::USA, Vec3::ZERO)
        .expect("af");
    let jet = logic
        .create_object("AmericaJetRaptor", Team::USA, Vec3::new(80.0, 40.0, 0.0))
        .expect("jet");
    let frame = logic.timing.frame;
    {
        let j = logic.objects.get_mut(&jet).unwrap();
        j.status.airborne_target = true;
        j.owner_player_id = Some(0);
        j.work.producer_id = Some(af);
        j.set_ai_state(
            AIState::Attacking,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        j.targeting.target = Some(ObjectId(99));
    }
    assert!(logic
        .unit_command_stop(jet)
        .expect("checked Stop operation"));
    let j = logic.objects.get(&jet).unwrap();
    assert!(
        j.aircraft.flights.return_to_base_requested || j.transit.contained_by == Some(af) || j.ai_state() == AIState::Moving
    );

    let jet2 = logic
        .create_object("AmericaJetRaptor", Team::USA, Vec3::new(10.0, 40.0, 0.0))
        .expect("jet2");
    {
        let j = logic.objects.get_mut(&jet2).unwrap();
        j.status.airborne_target = true;
        j.active_body_ledger.health.current = 20.0;
        j.owner_player_id = Some(0);
    }
    assert!(logic.do_jet_landing_command(jet2, af));
}

#[test]
fn jet_hangar_taxi_then_afterburner_at_runway_head_and_rtb_approach() {
    use crate::game_logic::object::JET_AFTERBURNER_SOUND_STOP;
    use crate::game_logic::{GameLogic, KindOf, ParkingPlaceMetadata, Team, ThingTemplate};
    use glam::Vec3;
    const AFTERBURNER_EVENT: &str = "RaptorAfterburner";
    let mut logic = GameLogic::new();
    logic
        .admit_receiving_module_content(
            crate::assets::ReceivingObjectContent::from_sources([(
                "runway-afterburner-owner.ini".into(),
                format!(
                    r#"
Object AmericaAirfield
  KindOf = STRUCTURE FS_AIRFIELD
  Body = ActiveBody BodyTag
    MaxHealth = 1000
    InitialHealth = 1000
  End
End
Object AmericaJetRaptor
  KindOf = AIRCRAFT
  UnitSpecificSounds
    Afterburner = {AFTERBURNER_EVENT}
  End
  Body = ActiveBody BodyTag
    MaxHealth = 80
    InitialHealth = 80
  End
End
"#
                ),
            )])
            .unwrap(),
        )
        .unwrap();
    // Ownerless legacy objects need a unique alive player per team for the
    // (None, None) relationship branch to read Allies (same-team USA).
    if logic.get_player(0).is_none() {
        logic.add_player(crate::game_logic::Player::new(
            0,
            Team::USA,
            "TestPlayer",
            true,
        ));
    }
    logic
        .definitions.templates
        .get_mut("AmericaAirfield")
        .unwrap()
        .docking.parking_place = Some(ParkingPlaceMetadata {
        num_rows: 2,
        num_cols: 2,
        approach_height: 50.0,
        landing_deck_height_offset: 0.0,
        has_runways: true,
        park_in_hangars: false,
        heal_amount_per_second: 10.0,
    });
    let af = logic
        .create_object("AmericaAirfield", Team::USA, Vec3::ZERO)
        .expect("af");
    let jet = logic
        .create_object("AmericaJetRaptor", Team::USA, Vec3::new(5.0, 0.0, 0.0))
        .expect("jet");
    {
        let (j, partition) = logic.host_object_and_partition_mut(jet).unwrap();
        j.status.airborne_target = false;
        j.aircraft.jet_ai.rtb_landing_phase = crate::game_logic::object::JET_RTB_PHASE_TAXI;
        j.set_position_with_partition_owner(Vec3::ZERO, 0, &mut Default::default(), partition);
    }
    assert!(logic.try_return_to_base_rearm(jet));
    {
        let (j, partition) = logic.host_object_and_partition_mut(jet).unwrap();
        assert_eq!(j.transit.contained_by, Some(af));
        let p = j.get_position();
        j.set_position_with_partition_owner(
            Vec3::new(p.x - 50.0, p.y, p.z),
            0,
            &mut Default::default(),
            partition,
        );
    }
    assert!(logic.try_runway_takeoff_from_airfield(jet));
    {
        let j = logic.objects.get(&jet).unwrap();
        assert!(j.transit.contained_by.is_none());
        assert!(j.aircraft.jet_ai.taxi_to_takeoff || j.aircraft.jet_ai.takeoff_in_progress);
        assert!(
            !j.aircraft.jet_ai.afterburners_on,
            "afterburners stay off during hangar/parking taxi"
        );
        assert!(
            !logic
                .queued_audio_events
                .iter()
                .any(|e| e.event_type == AFTERBURNER_EVENT || e.event_type == "Afterburner"),
            "Afterburner sound must not start at taxi-out"
        );
        assert!(
            j.movement.path.len() >= 2,
            "taxi must include hangar/parking intermediate, not just runway end"
        );
    }
    let start = logic
        .objects
        .get(&jet)
        .and_then(|j| j.aircraft.jet_ai.takeoff_runway_start)
        .map(|p| Vec3::new(p[0], p[1], p[2]))
        .expect("runway start");
    logic.set_fixture_object_position(jet, start);
    logic
        .tick_jet_ai_update_all()
        .expect("receiving AI operation succeeds");
    {
        let j = logic.objects.get(&jet).unwrap();
        assert!(
            j.aircraft.jet_ai.afterburners_on,
            "afterburners at runway-head pause"
        );
        assert!(j.aircraft.jet_ai.takeoff_in_progress);
    }
    assert!(
        logic
            .queued_audio_events
            .iter()
            .any(|e| e.event_type == AFTERBURNER_EVENT && e.is_looping && !e.stop),
        "Afterburner must queue the per-unit event, not the slot token"
    );
    assert!(
        !logic
            .queued_audio_events
            .iter()
            .any(|e| e.event_type == "Afterburner"),
        "must not queue the Afterburner slot token"
    );
    if let Some(j) = logic.objects.get_mut(&jet) {
        j.finish_jet_takeoff();
    }
    logic
        .tick_jet_ai_update_all()
        .expect("receiving AI operation succeeds");
    assert!(
        logic
            .queued_audio_events
            .iter()
            .any(|e| e.event_type == JET_AFTERBURNER_SOUND_STOP || e.stop),
        "Afterburner sound must stop when afterburners clear"
    );

    let inbound = logic
        .create_object("AmericaJetRaptor", Team::USA, Vec3::new(2000.0, 40.0, 0.0))
        .expect("inbound");
    if let Some(j) = logic.objects.get_mut(&inbound) {
        j.status.airborne_target = true;
        crate::fixture_content::arm_slot_with_stats(
            j,
            0,
            crate::game_logic::Weapon {
                ammo: Some(0),
                clip_size: 2,
                ..crate::game_logic::Weapon::default()
            },
        );
    }
    // C++ findSuitableAirfield filters the replacement search by map status.
    // The explicit doLandingCommand reserves the named field and sets it as
    // producer before entering RETURNING_FOR_LANDING.
    assert!(logic.host_object(inbound).unwrap().status.off_map);
    assert!(!logic.host_object(af).unwrap().status.off_map);
    logic.objects.get_mut(&inbound).unwrap().aircraft.flights.return_to_base_requested = true;
    assert!(!logic.try_return_to_base_rearm(inbound));
    assert_eq!(logic.host_object(inbound).unwrap().work.producer_id, None);
    assert!(logic.do_jet_landing_command(inbound, af));
    assert_eq!(logic.host_object(inbound).unwrap().work.producer_id, Some(af));
    {
        let j = logic.objects.get(&inbound).unwrap();
        assert!(j.transit.contained_by.is_none(), "distant RTB must not snap-dock");
        let dest = j
            .movement
            .target_position
            .or_else(|| j.movement.path.last().copied())
            .expect("approach dest");
        assert!(
            dest.length() > 20.0,
            "RTB flies to runway approach, not airfield center ({dest:?})"
        );
        assert!(j.jet_allows_air_loco() || j.aircraft.jet_ai.allow_air_loco);
    }
}

fn authored_lockon_stealth_fighter_template() -> crate::game_logic::ThingTemplate {
    let content = crate::assets::ReceivingObjectContent::from_sources([(
        "authored_lockon_jet.ini".into(),
        r#"
Object AuthoredLockonJet
  KindOf = VEHICLE AIRCRAFT
  Body = ActiveBody ModuleTag_Body
    MaxHealth = 100
    InitialHealth = 100
  End
  Behavior = JetAIUpdate ModuleTag_AI
    LockonTime = 1500
    LockonCursor = LockonCursor
  End
End
"#
        .into(),
    )])
    .expect("authored lockon jet");
    let mut world = crate::game_logic::GameLogic::new();
    world
        .admit_receiving_module_content(content)
        .expect("receiving lockon jet");
    world.definitions.templates["AuthoredLockonJet"].clone()
}

/// C++ JetAIUpdateModuleData::m_lockonTime defaults to 0
/// (JetAIUpdate.cpp:1640); only authored `LockonTime` arms lockon.
#[test]
fn jet_lockon_time_comes_from_authored_jet_ai_not_template_name() {
    use crate::game_logic::object::STEALTH_FIGHTER_LOCKON_TIME_FRAMES;
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let authored = Object::new(
        authored_lockon_stealth_fighter_template(),
        ObjectId(1),
        Team::USA,
    );
    assert_eq!(
        authored.jet_lockon_time_frames(),
        STEALTH_FIGHTER_LOCKON_TIME_FRAMES
    );
    assert_eq!(
        authored.jet_lockon_cursor_name().as_deref(),
        Some("LockonCursor")
    );

    let mut named_t = ThingTemplate::new("AmericaJetStealthFighter");
    named_t.add_kind_of(KindOf::Aircraft);
    let named = Object::new(named_t, ObjectId(2), Team::USA);
    assert_eq!(named.jet_lockon_time_frames(), 0, "no name-sniff lockon");
    assert!(named.jet_lockon_cursor_name().is_none());
}
