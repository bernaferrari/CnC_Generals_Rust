use super::*;

#[test]
fn airfield_runway_reservation_limits_parallel_takeoff() {
    use crate::game_logic::host_dock_contain_exit_heal::{
        PARKING_PLACE_AIRFIELD_HAS_RUNWAYS, PARKING_PLACE_AIRFIELD_NUM_COLS, airfield_runway_count,
    };
    assert!(PARKING_PLACE_AIRFIELD_HAS_RUNWAYS);
    assert_eq!(
        airfield_runway_count(true, PARKING_PLACE_AIRFIELD_NUM_COLS),
        2
    );
    fn runway_world() -> GameLogic {
        let mut logic = GameLogic::new();
        // The receiving archive requires the same authored parking and AI modules.
        let content = crate::assets::ReceivingObjectContent::from_sources([(
            "runway-reservations.ini".into(),
            r#"
Object RunwayAF
  KindOf = STRUCTURE FS_AIRFIELD
  Body = ActiveBody ModuleTag_Body
    MaxHealth = 1000
    InitialHealth = 1000
  End
  Behavior = ParkingPlaceBehavior ModuleTag_Parking
    HealAmountPerSecond = 10
    NumRows = 2
    NumCols = 2
    HasRunways = Yes
    ApproachHeight = 50
    ParkInHangars = Yes
  End
End
Object RunwayJet
  KindOf = VEHICLE AIRCRAFT
  Body = ActiveBody ModuleTag_Body
    MaxHealth = 100
    InitialHealth = 100
  End
  Behavior = JetAIUpdate ModuleTag_AI
    NeedsRunway = Yes
  End
End
"#
            .into(),
        )])
        .unwrap();
        logic.admit_receiving_module_content(content).unwrap();
        logic.definitions.templates.get_mut("RunwayJet").unwrap().weapons.primary_weapon_name =
            Some("AmericaJetRaptorRocketPods".into());

        logic
    }
    let mut logic = runway_world();
    let af = logic
        .create_object("RunwayAF", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("af");
    let mut jets = Vec::new();
    for i in 0..3 {
        let j = logic
            .create_object(
                "RunwayJet",
                Team::USA,
                glam::Vec3::new(i as f32 * 5.0, 0.0, 0.0),
            )
            .expect("jet");
        if let Some((o, fixture_partition_o)) = logic.host_object_and_partition_mut(j) {
            o.identity.object_type = ObjectType::Aircraft;
            o.set_ai_state(
                AIState::Docked,
                0,
                &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            );
            o.set_contained_by_with_partition_owner(Some(af), true, fixture_partition_o);
            o.status.airborne_target = false;
        }
        if let Some(a) = logic.objects.get_mut(&af) {
            // direct hangar roster
            let mut list = a.contained_units();
            if !list.contains(&j) {
                // push via building garrison or occupants
                if let Some(b) = a.work.building_data.as_mut() {
                    b.garrisoned_units.push(j);
                } else {
                    a.transit.occupants.push(j);
                }
            }
            let _ = list;
        }
        jets.push(j);
    }
    // Two runways: first two takeoffs succeed, third waits.
    assert!(logic.try_runway_takeoff_from_airfield(jets[0]));
    assert!(logic.try_runway_takeoff_from_airfield(jets[1]));
    assert_eq!(logic.airfield_runway_reserved_count(af), 2);
    assert!(
        !logic.try_runway_takeoff_from_airfield(jets[2]),
        "third jet must wait for a free runway"
    );
    assert!(
        logic
            .objects
            .get(&jets[2])
            .map(|o| o.ai_state() == AIState::Docked || o.transit.contained_by == Some(af))
            .unwrap_or(false),
        "waiting jet stays docked"
    );
    // First two have left the hangar (taxi or takeoff). Afterburners stay off until runway head.
    for &j in &jets[..2] {
        let o = logic.objects.get(&j).unwrap();
        assert!(o.transit.contained_by.is_none());
        assert!(
            o.aircraft.jet_ai.taxi_to_takeoff || o.aircraft.jet_ai.takeoff_in_progress || o.status.airborne_target,
            "sortied jet must have left the stall"
        );
        assert!(
            !o.aircraft.jet_ai.afterburners_on || o.aircraft.jet_ai.takeoff_in_progress,
            "afterburners only at PauseBeforeTakeoff"
        );
    }
    let queued_column = logic.logistics.airfields.runways.slots(af).iter()
        .position(|slot| slot.next_takeoff == Some(jets[2]))
        .expect("third jet holds a takeoff queue place");
    let queued = logic.logistics.airfields.runways.slots(af)[queued_column];
    let builder = crate::save_load::SnapshotBuilder::new();
    let archive = builder.create_world_snapshot(&logic).unwrap().to_bytes().unwrap();
    let saved = crate::save_load::snapshot::WorldSnapshot::from_bytes(&archive).unwrap();
    let mut restored = runway_world();
    builder.restore_from_snapshot(&saved, &mut restored).unwrap();
    assert_eq!(restored.logistics.airfields.runways.slots(af), logic.logistics.airfields.runways.slots(af));
    restored.transfer_runway_reservation_to_next_in_line(queued.occupant.unwrap());
    let promoted = restored.logistics.airfields.runways.slots(af)[queued_column];
    assert_eq!(promoted.occupant, Some(jets[2]));
    assert_eq!(promoted.next_takeoff, None);
    assert!(promoted.was_in_line);
    assert_eq!(logic.logistics.airfields.runways.slots(af)[queued_column], queued);

    // Move first jet clear and tick → frees a runway for third.
    // C++ ParkingPlaceBehavior releases a runway only once the holder is
    // airborne beyond the clear distance.
    if let Some((o, fixture_partition_o)) = logic.host_object_and_partition_mut(jets[0]) {
        o.set_position_with_partition_owner(
            glam::Vec3::new(500.0, 50.0, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_o,
        );
        o.status.airborne_target = true;
    }
    logic.tick_airfield_runway_clear();
    // C++ releases the cleared holder; the slot may already be handed to the
    // next-in-line jet (ParkingPlaceBehavior m_nextInLineForTakeoff), so the
    // behavioral check is that jets[0] no longer holds a runway.
    let held: std::collections::HashSet<ObjectId> = logic
        .logistics.airfields.runways
        .slots(af)
        .iter()
        .filter_map(|slot| slot.occupant)
        .collect();
    assert!(
        !held.contains(&jets[0]),
        "cleared jet must release its runway"
    );
    assert!(logic.try_runway_takeoff_from_airfield(jets[2]));
    assert!(
        logic
            .objects
            .get(&jets[2])
            .is_some_and(|o| o.transit.contained_by.is_none())
    );
}

#[test]
fn airfield_runway_blocks_rtb_landing_when_busy() {
    let mut logic = GameLogic::new();
    // C++ reserveRunway only serves aircraft holding a ParkingPlace stall
    // (ParkingPlaceBehavior.cpp:453-472 "only planes with reserved spaces can
    // reserve runways"), so the fixture authors the retail module + players.
    use crate::game_logic::{ParkingPlaceMetadata, Player};
    logic.add_player(Player::new(0, Team::USA, "P0", true));
    {
        let mut af_t = ThingTemplate::new("LandAF");
        af_t.add_kind_of(KindOf::Structure);
        af_t.add_kind_of(KindOf::FSAirfield);
        af_t.docking.parking_place = Some(ParkingPlaceMetadata {
            num_rows: 2,
            num_cols: 2,
            approach_height: 50.0,
            landing_deck_height_offset: 0.0,
            has_runways: true,
            park_in_hangars: true,
            heal_amount_per_second: 10.0,
        });
        logic.definitions.templates.insert("LandAF".into(), af_t);
        let mut jt = ThingTemplate::new("LandJet");
        jt.add_kind_of(KindOf::Aircraft);
        jt.add_kind_of(KindOf::Attackable);
        jt.weapons.primary_weapon_name = Some("AmericaJetRaptorRocketPods".into());
        logic.definitions.templates.insert("LandJet".into(), jt);
    }
    let af = logic
        .create_object("LandAF", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("af");
    // Fill both runways with phantom airborne holders (takeoff residual).
    let h1 = logic
        .create_object("LandJet", Team::USA, glam::Vec3::new(10.0, 50.0, 0.0))
        .expect("h1");
    let h2 = logic
        .create_object("LandJet", Team::USA, glam::Vec3::new(20.0, 50.0, 0.0))
        .expect("h2");
    for &h in &[h1, h2] {
        if let Some((o, fixture_partition_o)) = logic.host_object_and_partition_mut(h) {
            o.identity.object_type = ObjectType::Aircraft;
            o.status.airborne_target = true;
            // C++: "only planes with reserved spaces can reserve runways"
            // (ParkingPlaceBehavior.cpp:468-472) — holders dock in a stall.
            o.set_contained_by_with_partition_owner(Some(af), true, fixture_partition_o);
        }
        assert!(logic.reserve_airfield_runway(af, h).is_some());
    }
    assert_eq!(logic.airfield_runway_reserved_count(af), 2);

    // RTB jet near airfield with empty clip.
    let jet = logic
        .create_object("LandJet", Team::USA, glam::Vec3::new(30.0, 50.0, 0.0))
        .expect("jet");
    if let Some(o) = logic.objects.get_mut(&jet) {
        o.identity.object_type = ObjectType::Aircraft;
        o.status.airborne_target = true;
        crate::fixture_content::arm_with_stats_and_fields(
            o,
            crate::game_logic::Weapon {
                damage: 10.0,
                range: 100.0,
                reload_time: 1.0,
                clip_size: 1,
                ..Default::default()
            },
            &["AutoReloadsClip = RETURN_TO_BASE"],
        );
        o.armament.weapon.as_mut().unwrap().ammo = Some(0);
    }
    // While runways busy, RTB is accepted (LANDING_AWAIT_CLEARANCE keeps the
    // stall) but the jet must not dock.
    let _ = logic.try_return_to_base_rearm(jet);
    assert!(
        logic
            .objects
            .get(&jet)
            .map(|j| j.transit.contained_by.is_none())
            .unwrap_or(false),
        "busy runways must block RTB dock"
    );
    // Free a runway → landing may proceed (if jet still needs RTB).
    logic.release_airfield_runway_for_jet(h1);
    if logic
        .objects
        .get(&jet)
        .map(|j| j.needs_return_to_base_rearm())
        .unwrap_or(false)
    {
        let af_pos = logic.objects.get(&af).unwrap().get_position();
        if let Some((j, fixture_partition_j)) = logic.host_object_and_partition_mut(jet) {
            j.status.airborne_target = false;
            j.aircraft.jet_ai.rtb_landing_phase = crate::game_logic::object::JET_RTB_PHASE_TAXI;
            j.set_position_with_partition_owner(
                af_pos,
                0,
                &mut Default::default(),
                fixture_partition_j,
            );
            // Final approach complete: taxi ends inside the reserved stall.
            j.set_contained_by_with_partition_owner(Some(af), true, fixture_partition_j);
        }
        assert!(logic.try_return_to_base_rearm(jet));
        let j = logic.objects.get(&jet).unwrap();
        assert_eq!(j.transit.contained_by, Some(af));
        assert_eq!(j.ai_state(), AIState::Docked);
        // Landing runway released after dock.
        assert!(
            logic
                .logistics.airfields.runways
                .slots(af)
                .iter()
                .all(|slot| slot.occupant != Some(jet))
        );
    }
}

#[test]
fn airfield_takeoff_releases_parking_slot() {
    use crate::game_logic::host_dock_contain_exit_heal::PARKING_PLACE_AIRFIELD_APPROACH_HEIGHT;
    use crate::game_logic::{KindOf, ParkingPlaceMetadata, Player, Team, ThingTemplate, Weapon};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    // C++ findSuitableAirfield ally check resolves ownerless objects through
    // the unique team player.
    logic.add_player(Player::new(0, Team::USA, "P0", true));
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
    jet_tmpl
        .add_kind_of(KindOf::Aircraft)
        .add_kind_of(KindOf::Attackable)
        .set_health(100.0);
    logic.definitions.templates.insert("AmericaJetRaptor".into(), jet_tmpl);

    let af_id = logic
        .create_object("AmericaAirfield", Team::USA, Vec3::ZERO)
        .unwrap();
    let jet_id = logic
        .create_object("AmericaJetRaptor", Team::USA, Vec3::new(40.0, 0.0, 0.0))
        .unwrap();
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
    }
    assert!(logic.try_return_to_base_rearm(jet_id));
    {
        // C++ JetAIUpdate lands over updates: finish the approach in-stall.
        let (jet, fixture_partition_jet) = logic.host_object_and_partition_mut(jet_id).unwrap();
        jet.status.airborne_target = false;
        jet.aircraft.jet_ai.rtb_landing_phase = crate::game_logic::object::JET_RTB_PHASE_TAXI;
        jet.set_contained_by_with_partition_owner(Some(af_id), true, fixture_partition_jet);
    }
    assert!(logic.try_return_to_base_rearm(jet_id));
    assert_eq!(logic.airfield_parked_count(af_id), 1);

    // C++ JetTakeoffOrLandingState onExit (897-900): uncontain, keep stall
    // when KeepsParkingSpaceWhenAirborne (default true, JetAIUpdate.cpp:1630).
    let stall_before = logic.aircraft_parking_stall(jet_id);
    {
        let jet = logic.objects.get_mut(&jet_id).unwrap();
        jet.attack_target_with_operation(
            ObjectId(777),
            &mut logic.events.attack_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            0,
            &mut crate::game_logic::ScriptPresentationEffects::default()
                .reborrow_for_world(&mut logic.partition_manager, &logic.host_trigger_world, &logic.team_factory),
        );
    }
    assert!(logic.release_jet_from_airfield_parking(jet_id));
    {
        let jet = logic.objects.get(&jet_id).unwrap();
        assert!(jet.transit.contained_by.is_none());
        assert_ne!(jet.ai_state(), AIState::Docked);
        assert!(jet.status.airborne_target);
        assert!(jet.get_position().y >= PARKING_PLACE_AIRFIELD_APPROACH_HEIGHT - 1e-3);
        assert_eq!(jet.targeting.target, Some(ObjectId(777)));
        assert_eq!(logic.aircraft_parking_stall(jet_id), stall_before);
    }
    assert_eq!(logic.airfield_parked_count(af_id), 0);
    let jet2 = logic
        .create_object("AmericaJetRaptor", Team::USA, Vec3::new(30.0, 0.0, 0.0))
        .unwrap();
    {
        let j = logic.objects.get_mut(&jet2).unwrap();
        crate::fixture_content::arm_with_stats_and_fields(
            j,
            crate::game_logic::Weapon {
                damage: 10.0,
                range: 100.0,
                reload_time: 0.0,
                clip_size: 2,
                ..Default::default()
            },
            &["AutoReloadsClip = RETURN_TO_BASE"],
        );
        j.armament.weapon.as_mut().unwrap().last_fire_time = -100.0;
        j.armament.weapon.as_mut().unwrap().ammo = Some(0);
    }
    assert!(logic.try_return_to_base_rearm(jet2));
}

#[test]
fn helipad_takeoff_is_two_point_climb_not_altitude_pop() {
    use crate::game_logic::game_logic::world_tick::heli_motion_tests::{
        authored_match, isolated_at,
    };

    isolated_at(
        module_path!(),
        "helipad_takeoff_is_two_point_climb_not_altitude_pop",
        || {
            let (mut logic, pad_id, heli_id) = authored_match();
            let parking = logic.logistics.airfields.helipad_motion.motion(heli_id).unwrap().points()[1];
            logic.logistics.airfields.helipad_motion.remove(heli_id);
            {
                let (heli, fixture_partition_heli) =
                    logic.host_object_and_partition_mut(heli_id).unwrap();
                heli.set_position_with_partition_owner(
                    parking,
                    0,
                    &mut Default::default(),
                    fixture_partition_heli,
                );
                heli.set_contained_by_with_partition_owner(
                    Some(pad_id),
                    true,
                    fixture_partition_heli,
                );
                heli.set_ai_state(
                    AIState::Docked,
                    0,
                    &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
                );
                heli.status.airborne_target = false;
                heli.aircraft.flights.return_to_base_requested = false;
                heli.movement.clear_path();
                heli.movement.target_position = None;
                heli.set_locomotor_goal_none();
                heli.set_precise_z_and_ultra_accurate(false);
            }
            let pad_y = parking.y;
            assert!(logic.try_runway_takeoff_from_airfield(heli_id));
            {
                let heli = logic.objects.get(&heli_id).unwrap();
                assert!(heli.transit.contained_by.is_none());
                assert!(heli.status.airborne_target);
                assert!(
                    (heli.get_position().y - pad_y).abs() < 1e-3,
                    "helipad takeoff must not pop Y in one frame, y={} pad={}",
                    heli.get_position().y,
                    pad_y
                );
                assert!(
                    logic.logistics.airfields.helipad_motion.motion(heli_id).is_some(),
                    "two-point HeliTakeoff state must be armed"
                );
            }
            let approach = pad_y + 37.0 + 4.0;
            // The AI state no longer supplies a second integration. Exercise
            // actual logic frames, including the authored Hover locomotor.
            for _ in 0..1200 {
                logic.update_with_dt(LOGIC_FRAME_TIMESTEP);
                let y = logic.objects.get(&heli_id).unwrap().get_position().y;
                if (y - approach).abs() <= 3.0
                    && logic.logistics.airfields.helipad_motion.motion(heli_id).is_none()
                {
                    break;
                }
            }
            let heli = logic.objects.get(&heli_id).unwrap();
            assert!(
                (heli.get_position().y - approach).abs() <= 3.0,
                "heli must finish at parking + approachHeight + deck, y={} want {}",
                heli.get_position().y,
                approach
            );
            assert!(logic.logistics.airfields.helipad_motion.motion(heli_id).is_none());
            assert!(heli.status.airborne_target);
        },
    );
}

#[test]
fn repaired_helipad_aircraft_auto_takeoff() {
    let mut logic = GameLogic::new();
    let (_pad_id, heli_id) = dock_helipad_comanche(&mut logic);
    {
        let heli = logic.objects.get_mut(&heli_id).unwrap();
        heli.active_body_ledger.health.current = heli.active_body_ledger.health.maximum;
        heli.targeting.target = None;
        heli.set_ai_state(
            AIState::Docked,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    let pad_y = logic.objects.get(&heli_id).unwrap().get_position().y;
    let _ = logic.tick_airfield_parking_heal();
    {
        let heli = logic.objects.get(&heli_id).unwrap();
        assert!(
            heli.transit.contained_by.is_none(),
            "full-health parked Comanche must lift off"
        );
        assert!(heli.status.airborne_target);
        assert!(
            (heli.get_position().y - pad_y).abs() < 1e-3,
            "auto-takeoff must use two-point climb, not pop"
        );
        assert!(logic.logistics.airfields.helipad_motion.motion(heli_id).is_some());
    }
}

#[test]
fn helipad_landing_uses_two_point_descent_not_pad_snap() {
    use crate::game_logic::{KindOf, Player, Team, ThingTemplate, Weapon};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut pad_tmpl = ThingTemplate::new("AmericaHelipad");
    pad_tmpl
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSAirfield)
        .set_health(1000.0);
    pad_tmpl.docking.parking_place = Some(helipad_parking_place());
    logic.definitions.templates.insert("AmericaHelipad".into(), pad_tmpl);
    let mut heli_tmpl = ThingTemplate::new("AmericaVehicleComanche");
    heli_tmpl
        .add_kind_of(KindOf::Aircraft)
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::ProducedAtHelipad)
        .set_health(220.0);
    // C++ JetAIUpdate RTB rearm requires a ReturnToBase reload-type weapon
    // (WeaponTemplate::m_reloadType; retail jet missiles set ReloadType).
    heli_tmpl.weapons.primary_weapon_name = Some("HostTestRaptorJetMissileWeapon".into());
    logic
        .definitions.templates
        .insert("AmericaVehicleComanche".into(), heli_tmpl);
    // C++ findSuitableAirfield ally check runs through player relationships;
    // ownerless objects resolve through the unique team player.
    logic.add_player(Player::new(0, Team::USA, "P0", true));

    let pad_id = logic
        .create_object("AmericaHelipad", Team::USA, Vec3::ZERO)
        .expect("helipad");
    let heli_id = logic
        .create_object(
            "AmericaVehicleComanche",
            Team::USA,
            Vec3::new(80.0, 50.0, 0.0),
        )
        .expect("comanche");
    {
        let heli = logic.objects.get_mut(&heli_id).unwrap();
        crate::fixture_content::arm_with_stats_and_fields(
            heli,
            crate::game_logic::Weapon {
                damage: 10.0,
                range: 100.0,
                reload_time: 0.0,
                clip_size: 4,
                ..Default::default()
            },
            &["AutoReloadsClip = RETURN_TO_BASE"],
        );
        heli.armament.weapon.as_mut().unwrap().last_fire_time = -100.0;
        heli.armament.weapon.as_mut().unwrap().ammo = Some(0);
        heli.status.airborne_target = true;
        heli.work.producer_id = Some(pad_id);
        heli.movement.max_speed = 30.0;
    }
    assert!(logic.try_return_to_base_rearm(heli_id));
    {
        let heli = logic.objects.get(&heli_id).unwrap();
        assert!(
            heli.transit.contained_by.is_none(),
            "far helipad landing must not snap-dock"
        );
        assert!(logic.logistics.airfields.helipad_motion.motion(heli_id).is_some());
        let y = heli.get_position().y;
        assert!(y > 10.0, "descent must start from current altitude, y={y}");
    }
}
