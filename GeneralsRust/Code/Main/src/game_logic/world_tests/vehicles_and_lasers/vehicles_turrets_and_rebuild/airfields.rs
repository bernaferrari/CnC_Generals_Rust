use super::*;

#[test]
fn helipad_heals_landed_helo_without_stall() {
    use crate::game_logic::{KindOf, ParkingPlaceMetadata, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut pad_tmpl = ThingTemplate::new("HealHelipad");
    pad_tmpl
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSAirfield)
        .set_health(1000.0);
    pad_tmpl.docking.parking_place = Some(ParkingPlaceMetadata {
        num_rows: 1,
        num_cols: 1,
        approach_height: 37.0,
        landing_deck_height_offset: 4.0,
        has_runways: false,
        park_in_hangars: false,
        heal_amount_per_second: 10.0,
    });
    logic.definitions.templates.insert("HealHelipad".into(), pad_tmpl);
    let mut heli_tmpl = ThingTemplate::new("AmericaVehicleComanche");
    heli_tmpl
        .add_kind_of(KindOf::Aircraft)
        .add_kind_of(KindOf::Vehicle)
        // The Comanche is produced at a helipad (retail KindOf), which is what
        // makes the pad heal it without a hangar stall.
        .add_kind_of(KindOf::ProducedAtHelipad)
        .set_health(220.0);
    logic
        .definitions.templates
        .insert("AmericaVehicleComanche".into(), heli_tmpl);

    let pad = logic
        .create_object("HealHelipad", Team::USA, Vec3::ZERO)
        .unwrap();
    let heli = logic
        .create_object(
            "AmericaVehicleComanche",
            Team::USA,
            Vec3::new(0.0, 4.0, 0.0),
        )
        .unwrap();
    {
        let frame = logic.timing.frame;
        let (h, fixture_partition_h) = logic.host_object_and_partition_mut(heli).unwrap();
        h.set_contained_by_with_partition_owner(Some(pad), true, fixture_partition_h);
        h.set_ai_state(
            AIState::Docked,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        h.status.airborne_target = false;
        h.work.producer_id = Some(pad);
        h.active_body_ledger.health.current = 100.0;
        h.targeting.target = Some(ObjectId(99));
    }
    let hp_before = logic.objects.get(&heli).unwrap().active_body_ledger.health.current;
    let _ = logic.tick_airfield_parking_heal();
    for _ in 0..6 {
        logic.timing.frame = logic.timing.frame.saturating_add(1);
        let _ = logic.tick_airfield_parking_heal();
    }
    let hp_after = logic.objects.get(&heli).unwrap().active_body_ledger.health.current;
    assert!(
        hp_after > hp_before + 1.0,
        "landed helo must heal without a hangar stall ({hp_before} -> {hp_after})"
    );
}

#[test]
fn taxiing_jet_heals_from_reserved_stall() {
    use crate::game_logic::buildings::BuildingType;
    use crate::game_logic::{KindOf, ParkingPlaceMetadata, Team, ThingTemplate, Weapon};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    let mut af_tmpl = ThingTemplate::new("TaxiHealAirfield");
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
    logic.definitions.templates.insert("TaxiHealAirfield".into(), af_tmpl);
    let mut jet_tmpl = ThingTemplate::new("TaxiHealRaptor");
    jet_tmpl.weapons.primary_weapon_name = Some("HostTestRaptorJetMissileWeapon".into());
    jet_tmpl.add_kind_of(KindOf::Aircraft).set_health(100.0);
    logic.definitions.templates.insert("TaxiHealRaptor".into(), jet_tmpl);

    let af = logic
        .create_object("TaxiHealAirfield", Team::USA, Vec3::ZERO)
        .unwrap();
    if let Some(o) = logic.host_object_mut(af) {
        o.work.building_data = Some(Box::new(crate::game_logic::BuildingData::new(BuildingType::Airfield)));
    }
    let jet_id = logic
        .create_object("TaxiHealRaptor", Team::USA, Vec3::new(10.0, 0.0, 0.0))
        .unwrap();
    if let Some(jet) = logic.objects.get_mut(&jet_id) {
        crate::fixture_content::arm_with_stats_and_fields(
            jet,
            crate::game_logic::Weapon {
                damage: 10.0,
                range: 100.0,
                reload_time: 0.0,
                clip_size: 2,
                ..Default::default()
            },
            &["AutoReloadsClip = RETURN_TO_BASE"],
        );
        jet.armament.weapon.as_mut().unwrap().last_fire_time = -100.0;
        jet.armament.weapon.as_mut().unwrap().ammo = Some(0);
    }
    assert!(logic.try_return_to_base_rearm(jet_id));
    {
        let (jet, fixture_partition_jet) = logic.host_object_and_partition_mut(jet_id).unwrap();
        jet.set_contained_by_with_partition_owner(None, true, fixture_partition_jet);
        jet.status.airborne_target = false;
        jet.aircraft.jet_ai.takeoff_in_progress = true;
        jet.active_body_ledger.health.current = 40.0;
    }
    let hp_before = logic.objects.get(&jet_id).unwrap().active_body_ledger.health.current;
    let _ = logic.tick_airfield_parking_heal();
    for _ in 0..6 {
        logic.timing.frame = logic.timing.frame.saturating_add(1);
        let _ = logic.tick_airfield_parking_heal();
    }
    let hp_after = logic.objects.get(&jet_id).unwrap().active_body_ledger.health.current;
    assert!(
        hp_after > hp_before + 1.0,
        "taxiing jet must heal from reserved stall (JetAIUpdate.cpp:1834-1852) ({hp_before} -> {hp_after})"
    );
}

#[test]
fn chinook_landed_heals_without_stall() {
    use generals_sim::chinook::{ChinookAi, ChinookFlightStatus};
    use crate::game_logic::{KindOf, ParkingPlaceMetadata, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut pad_tmpl = ThingTemplate::new("ChinookHealPad");
    pad_tmpl
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSAirfield)
        .set_health(1000.0);
    pad_tmpl.docking.parking_place = Some(ParkingPlaceMetadata {
        num_rows: 1,
        num_cols: 1,
        approach_height: 37.0,
        landing_deck_height_offset: 4.0,
        has_runways: false,
        park_in_hangars: false,
        heal_amount_per_second: 10.0,
    });
    logic.definitions.templates.insert("ChinookHealPad".into(), pad_tmpl);
    let mut chinook_tmpl = ThingTemplate::new("AmericaVehicleChinook");
    chinook_tmpl
        .add_kind_of(KindOf::Aircraft)
        .add_kind_of(KindOf::Vehicle)
        .set_health(220.0);
    logic
        .definitions.templates
        .insert("AmericaVehicleChinook".into(), chinook_tmpl);

    let pad = logic
        .create_object("ChinookHealPad", Team::USA, Vec3::ZERO)
        .unwrap();
    let chinook = logic
        .create_object("AmericaVehicleChinook", Team::USA, Vec3::new(0.0, 4.0, 0.0))
        .unwrap();
    {
        let h = logic.objects.get_mut(&chinook).unwrap();
        let mut ai = ChinookAi::new_vanilla([0.0, 4.0, 0.0]);
        ai.flight_status = ChinookFlightStatus::Landed;
        ai.airfield_id = Some(pad.0);
        h.aircraft.chinook_ai = Some(Box::new(ai));
        h.status.airborne_target = false;
        h.active_body_ledger.health.current = 100.0;
    }
    let hp_before = logic.objects.get(&chinook).unwrap().active_body_ledger.health.current;
    let _ = logic.tick_airfield_parking_heal();
    for _ in 0..6 {
        logic.timing.frame = logic.timing.frame.saturating_add(1);
        let _ = logic.tick_airfield_parking_heal();
    }
    let hp_after = logic.objects.get(&chinook).unwrap().active_body_ledger.health.current;
    assert!(
        hp_after > hp_before + 1.0,
        "CHINOOK_LANDED must heal without a hangar stall (ChinookAIUpdate.cpp:1055) ({hp_before} -> {hp_after})"
    );
}

#[test]
fn queued_jet_reserves_exit_stall() {
    use crate::game_logic::buildings::BuildingType;
    use crate::game_logic::{KindOf, ParkingPlaceMetadata, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    let mut af_t = ThingTemplate::new("ExitReserveAirfield");
    af_t.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSAirfield)
        .set_health(2000.0);
    af_t.docking.parking_place = Some(ParkingPlaceMetadata {
        num_rows: 2,
        num_cols: 2,
        approach_height: 50.0,
        landing_deck_height_offset: 0.0,
        has_runways: true,
        park_in_hangars: true,
        heal_amount_per_second: 10.0,
    });
    logic.definitions.templates.insert("ExitReserveAirfield".into(), af_t);
    let mut jet_t = ThingTemplate::new("ExitReserveRaptor");
    jet_t.weapons.primary_weapon_name = Some("HostTestRaptorJetMissileWeapon".into());
    jet_t
        .add_kind_of(KindOf::Aircraft)
        .set_health(200.0)
        .set_cost(100, 0);
    logic.definitions.templates.insert("ExitReserveRaptor".into(), jet_t);

    let af = logic
        .create_object("ExitReserveAirfield", Team::USA, Vec3::ZERO)
        .unwrap();
    if let Some(o) = logic.host_object_mut(af) {
        o.work.building_data = Some(Box::new(crate::game_logic::BuildingData::new(BuildingType::Airfield)));
    }
    assert!(logic.enqueue_production(af, "ExitReserveRaptor".into()));
    assert!(
        logic
            .logistics.airfields.parking
            .stalls(af)
            .is_some_and(|spaces| {
                spaces
                    .iter()
                    .any(|space| space.reserved_for_exit && space.object_id.is_none())
            }),
        "enqueue must set reservedForExit without objectInSpace (ParkingPlaceBehavior.cpp:695-715)"
    );
    for i in 0..3 {
        let j = logic
            .create_object(
                "ExitReserveRaptor",
                Team::USA,
                Vec3::new(20.0 + i as f32, 0.0, 0.0),
            )
            .unwrap();
        if let Some(jet) = logic.objects.get_mut(&j) {
            crate::fixture_content::arm_with_stats_and_fields(
                jet,
                crate::game_logic::Weapon {
                    damage: 10.0,
                    range: 100.0,
                    reload_time: 0.0,
                    last_fire_time: -100.0,
                    ammo: Some(0),
                    clip_size: 2,
                    ..crate::game_logic::Weapon::default()
                },
                &["AutoReloadsClip = RETURN_TO_BASE"],
            );
        }
        assert!(logic.try_return_to_base_rearm(j), "dock {i}");
    }
    let inbound = logic
        .create_object("ExitReserveRaptor", Team::USA, Vec3::new(80.0, 40.0, 0.0))
        .unwrap();
    if let Some(jet) = logic.objects.get_mut(&inbound) {
        crate::fixture_content::arm_with_stats_and_fields(
            jet,
            crate::game_logic::Weapon {
                damage: 10.0,
                range: 100.0,
                reload_time: 0.0,
                last_fire_time: -100.0,
                ammo: Some(0),
                clip_size: 2,
                ..crate::game_logic::Weapon::default()
            },
            &["AutoReloadsClip = RETURN_TO_BASE"],
        );
    }
    assert!(
        !logic.try_return_to_base_rearm(inbound),
        "returning jet must not steal reservedForExit stall"
    );
}

#[test]
fn runway_reserve_requires_jet_stall() {
    use crate::game_logic::buildings::BuildingType;
    use crate::game_logic::{KindOf, ParkingPlaceMetadata, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut af_tmpl = ThingTemplate::new("RunwayStallAirfield");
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
    logic
        .definitions.templates
        .insert("RunwayStallAirfield".into(), af_tmpl);
    let mut jet_tmpl = ThingTemplate::new("RunwayStallRaptor");
    jet_tmpl.add_kind_of(KindOf::Aircraft).set_health(100.0);
    logic.definitions.templates.insert("RunwayStallRaptor".into(), jet_tmpl);

    let af = logic
        .create_object("RunwayStallAirfield", Team::USA, Vec3::ZERO)
        .unwrap();
    if let Some(o) = logic.host_object_mut(af) {
        o.work.building_data = Some(Box::new(crate::game_logic::BuildingData::new(BuildingType::Airfield)));
    }
    let jet = logic
        .create_object("RunwayStallRaptor", Team::USA, Vec3::new(10.0, 0.0, 0.0))
        .unwrap();
    assert!(
        logic.reserve_airfield_runway(af, jet).is_none(),
        "C++ reserveRunway fails without a parking stall"
    );
}
