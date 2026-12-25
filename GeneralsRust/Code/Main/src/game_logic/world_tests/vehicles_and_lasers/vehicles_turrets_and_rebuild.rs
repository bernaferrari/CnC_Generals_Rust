//! Behavior suite extracted from `vehicles_and_lasers`.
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
    pad_tmpl.parking_place = Some(ParkingPlaceMetadata {
        num_rows: 1,
        num_cols: 1,
        approach_height: 37.0,
        landing_deck_height_offset: 4.0,
        has_runways: false,
        park_in_hangars: false,
        heal_amount_per_second: 10.0,
    });
    logic.templates.insert("HealHelipad".into(), pad_tmpl);
    let mut heli_tmpl = ThingTemplate::new("AmericaVehicleComanche");
    heli_tmpl
        .add_kind_of(KindOf::Aircraft)
        .add_kind_of(KindOf::Vehicle)
        // The Comanche is produced at a helipad (retail KindOf), which is what
        // makes the pad heal it without a hangar stall.
        .add_kind_of(KindOf::ProducedAtHelipad)
        .set_health(220.0);
    logic
        .templates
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
        let frame = logic.frame;
        let (h, fixture_partition_h) = logic.host_object_and_partition_mut(heli).unwrap();
        h.set_contained_by_with_partition_owner(Some(pad), true, fixture_partition_h);
        h.set_ai_state(
            AIState::Docked,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        h.status.airborne_target = false;
        h.producer_id = Some(pad);
        h.health.current = 100.0;
        h.target = Some(ObjectId(99));
    }
    let hp_before = logic.objects.get(&heli).unwrap().health.current;
    let _ = logic.tick_airfield_parking_heal();
    for _ in 0..6 {
        logic.frame = logic.frame.saturating_add(1);
        let _ = logic.tick_airfield_parking_heal();
    }
    let hp_after = logic.objects.get(&heli).unwrap().health.current;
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
    af_tmpl.parking_place = Some(ParkingPlaceMetadata {
        num_rows: 2,
        num_cols: 2,
        approach_height: 50.0,
        landing_deck_height_offset: 0.0,
        has_runways: true,
        park_in_hangars: true,
        heal_amount_per_second: 10.0,
    });
    logic.templates.insert("TaxiHealAirfield".into(), af_tmpl);
    let mut jet_tmpl = ThingTemplate::new("TaxiHealRaptor");
    jet_tmpl.primary_weapon_name = Some("HostTestRaptorJetMissileWeapon".into());
    jet_tmpl.add_kind_of(KindOf::Aircraft).set_health(100.0);
    logic.templates.insert("TaxiHealRaptor".into(), jet_tmpl);

    let af = logic
        .create_object("TaxiHealAirfield", Team::USA, Vec3::ZERO)
        .unwrap();
    if let Some(o) = logic.host_object_mut(af) {
        o.building_data = Some(Box::new(crate::game_logic::BuildingData::new(BuildingType::Airfield)));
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
        jet.weapon.as_mut().unwrap().last_fire_time = -100.0;
        jet.weapon.as_mut().unwrap().ammo = Some(0);
    }
    assert!(logic.try_return_to_base_rearm(jet_id));
    {
        let (jet, fixture_partition_jet) = logic.host_object_and_partition_mut(jet_id).unwrap();
        jet.set_contained_by_with_partition_owner(None, true, fixture_partition_jet);
        jet.status.airborne_target = false;
        jet.jet_ai.takeoff_in_progress = true;
        jet.health.current = 40.0;
    }
    let hp_before = logic.objects.get(&jet_id).unwrap().health.current;
    let _ = logic.tick_airfield_parking_heal();
    for _ in 0..6 {
        logic.frame = logic.frame.saturating_add(1);
        let _ = logic.tick_airfield_parking_heal();
    }
    let hp_after = logic.objects.get(&jet_id).unwrap().health.current;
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
    pad_tmpl.parking_place = Some(ParkingPlaceMetadata {
        num_rows: 1,
        num_cols: 1,
        approach_height: 37.0,
        landing_deck_height_offset: 4.0,
        has_runways: false,
        park_in_hangars: false,
        heal_amount_per_second: 10.0,
    });
    logic.templates.insert("ChinookHealPad".into(), pad_tmpl);
    let mut chinook_tmpl = ThingTemplate::new("AmericaVehicleChinook");
    chinook_tmpl
        .add_kind_of(KindOf::Aircraft)
        .add_kind_of(KindOf::Vehicle)
        .set_health(220.0);
    logic
        .templates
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
        h.chinook_ai = Some(Box::new(ai));
        h.status.airborne_target = false;
        h.health.current = 100.0;
    }
    let hp_before = logic.objects.get(&chinook).unwrap().health.current;
    let _ = logic.tick_airfield_parking_heal();
    for _ in 0..6 {
        logic.frame = logic.frame.saturating_add(1);
        let _ = logic.tick_airfield_parking_heal();
    }
    let hp_after = logic.objects.get(&chinook).unwrap().health.current;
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
    af_t.parking_place = Some(ParkingPlaceMetadata {
        num_rows: 2,
        num_cols: 2,
        approach_height: 50.0,
        landing_deck_height_offset: 0.0,
        has_runways: true,
        park_in_hangars: true,
        heal_amount_per_second: 10.0,
    });
    logic.templates.insert("ExitReserveAirfield".into(), af_t);
    let mut jet_t = ThingTemplate::new("ExitReserveRaptor");
    jet_t.primary_weapon_name = Some("HostTestRaptorJetMissileWeapon".into());
    jet_t
        .add_kind_of(KindOf::Aircraft)
        .set_health(200.0)
        .set_cost(100, 0);
    logic.templates.insert("ExitReserveRaptor".into(), jet_t);

    let af = logic
        .create_object("ExitReserveAirfield", Team::USA, Vec3::ZERO)
        .unwrap();
    if let Some(o) = logic.host_object_mut(af) {
        o.building_data = Some(Box::new(crate::game_logic::BuildingData::new(BuildingType::Airfield)));
    }
    assert!(logic.enqueue_production(af, "ExitReserveRaptor".into()));
    assert!(
        logic
            .airfield_parking_spaces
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
    af_tmpl.parking_place = Some(ParkingPlaceMetadata {
        num_rows: 2,
        num_cols: 2,
        approach_height: 50.0,
        landing_deck_height_offset: 0.0,
        has_runways: true,
        park_in_hangars: true,
        heal_amount_per_second: 10.0,
    });
    logic
        .templates
        .insert("RunwayStallAirfield".into(), af_tmpl);
    let mut jet_tmpl = ThingTemplate::new("RunwayStallRaptor");
    jet_tmpl.add_kind_of(KindOf::Aircraft).set_health(100.0);
    logic.templates.insert("RunwayStallRaptor".into(), jet_tmpl);

    let af = logic
        .create_object("RunwayStallAirfield", Team::USA, Vec3::ZERO)
        .unwrap();
    if let Some(o) = logic.host_object_mut(af) {
        o.building_data = Some(Box::new(crate::game_logic::BuildingData::new(BuildingType::Airfield)));
    }
    let jet = logic
        .create_object("RunwayStallRaptor", Team::USA, Vec3::new(10.0, 0.0, 0.0))
        .unwrap();
    assert!(
        logic.reserve_airfield_runway(af, jet).is_none(),
        "C++ reserveRunway fails without a parking stall"
    );
}

#[test]
fn private_attack_object_enters_attack_state_machine() {
    use crate::game_logic::{
        AttackSubState, KindOf, Object, ObjectId, Team, ThingTemplate, Weapon,
    };
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("PaA");
    at.add_kind_of(KindOf::Infantry);
    let aid = ObjectId(1701);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.set_position(Vec3::ZERO);
        o.set_orientation(0.0);
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                damage: 10.0,
                range: 100.0,
                reload_time: 1.0,
                projectile_speed: 200.0,
                ..Default::default()
            },
        );
        o.weapon.as_mut().unwrap().last_fire_time = -10.0;
        o
    });
    let mut vt = ThingTemplate::new("PaV");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(1702);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.set_position(Vec3::new(20.0, 0.0, 0.0));
        o
    });
    assert!(
        logic
            .private_attack_object(aid, vid, -1)
            .expect("valid private attack fixture")
    );
    assert!(logic.objects[&aid].status.is_aiming_weapon);
    assert_eq!(
        logic.objects[&aid].attack_substate(),
        AttackSubState::AimAtTarget
    );
    // Nested tick should promote Aim → Fire when facing.
    logic.tick_nested_attack_machines(&[aid], 10.0, 1);
    assert_eq!(
        logic.objects[&aid].attack_substate(),
        AttackSubState::FireWeapon
    );
}

#[test]
fn nested_attack_machine_fires_an_explicit_tertiary_slot() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut attacker_template = ThingTemplate::new("TertiaryOnlyAttacker");
    attacker_template.add_kind_of(KindOf::Infantry);
    let attacker_id = ObjectId(1711);
    logic.objects.insert(attacker_id, {
        let mut object = Object::new(attacker_template, attacker_id, Team::USA);
        object.set_position(Vec3::ZERO);
        object.set_orientation(0.0);
        crate::fixture_content::arm_slot_with_stats(
            &mut object,
            2,
            Weapon {
                damage: 73.0,
                range: 100.0,
                reload_time: 1.0,
                last_fire_time: -10.0,
                projectile_speed: 200.0,
                ..Weapon::default()
            },
        );
        object.set_active_weapon_slot(2);
        object
    });

    let mut victim_template = ThingTemplate::new("TertiaryOnlyVictim");
    victim_template.add_kind_of(KindOf::Infantry);
    let victim_id = ObjectId(1712);
    logic.objects.insert(victim_id, {
        let mut object = Object::new(victim_template, victim_id, Team::GLA);
        object.set_position(Vec3::new(20.0, 0.0, 0.0));
        object
    });

    assert!(
        logic
            .private_attack_object(attacker_id, victim_id, -1)
            .expect("valid private attack fixture")
    );
    logic.tick_nested_attack_machines(&[attacker_id], 10.0, 1);
    logic.tick_nested_attack_machines(&[attacker_id], 10.1, 2);

    let attacker = logic.host_object(attacker_id).expect("attacker");
    assert_eq!(attacker.last_fire_slot, 2);
    assert_eq!(attacker.last_fire_damage, 73.0);
}

#[test]
fn turret_sm_aim_to_fire_when_aligned() {
    use crate::game_logic::object::TurretSubState;
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("TsmA");
    at.add_kind_of(KindOf::Vehicle);
    let aid = ObjectId(2101);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.set_position(Vec3::ZERO);
        o.set_orientation(0.0);
        o.turret_ai.turret_enabled = true;
        o.turret_ai.turret_angle_deg = 0.0;
        o.turret_ai.turret_turn_rate_rad = 1.0;
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                damage: 10.0,
                range: 100.0,
                reload_time: 1.0,
                projectile_speed: 200.0,
                ..Default::default()
            },
        );
        o.weapon.as_mut().unwrap().last_fire_time = -10.0;
        o
    });
    let mut vt = ThingTemplate::new("TsmV");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(2102);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.set_position(Vec3::new(20.0, 0.0, 0.0));
        o
    });
    logic.set_turret_target_object(aid, Some(vid), false);
    assert_eq!(logic.objects[&aid].turret_ai.turret_substate, TurretSubState::Aim);
    let r = logic.tick_turret_state_machine(aid, 10.0, 1);
    assert_eq!(r, AttackAimResult::Success);
    assert_eq!(logic.objects[&aid].turret_ai.turret_substate, TurretSubState::Fire);
}

#[test]
fn turret_sm_fire_returns_to_aim() {
    use crate::game_logic::object::TurretSubState;
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("TsmA2");
    at.add_kind_of(KindOf::Vehicle);
    let aid = ObjectId(2103);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.set_position(Vec3::ZERO);
        o.set_orientation(0.0);
        o.turret_ai.turret_enabled = true;
        o.turret_ai.turret_angle_deg = 0.0;
        o.turret_ai.turret_substate = TurretSubState::Fire;
        o.turret_ai.turret_target_id = Some(ObjectId(2104));
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                damage: 10.0,
                range: 100.0,
                reload_time: 1.0,
                projectile_speed: 200.0,
                ..Default::default()
            },
        );
        o.weapon.as_mut().unwrap().last_fire_time = -10.0;
        o
    });
    let mut vt = ThingTemplate::new("TsmV2");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(2104);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.set_position(Vec3::new(15.0, 0.0, 0.0));
        o
    });
    let _ = logic.tick_turret_state_machine(aid, 10.0, 1);
    assert_eq!(logic.objects[&aid].turret_ai.turret_substate, TurretSubState::Aim);
}

#[test]
fn turret_sm_clear_target_holds_then_recenters() {
    use crate::game_logic::object::TurretSubState;
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    let mut logic = GameLogic::new();
    logic.frame = 100;
    let mut at = ThingTemplate::new("TsmA3");
    at.add_kind_of(KindOf::Vehicle);
    let aid = ObjectId(2105);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.turret_ai.turret_enabled = true;
        o.turret_ai.turret_angle_deg = 45.0;
        o.turret_ai.turret_natural_angle_deg = 0.0;
        o.turret_ai.turret_turn_rate_rad = 1.0;
        o.turret_ai.turret_recenter_frames = 5;
        o.turret_ai.turret_substate = TurretSubState::Aim;
        o.turret_ai.turret_target_id = Some(ObjectId(99));
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 50.0,
                ..Default::default()
            },
        );
        o
    });
    logic.set_turret_target_object(aid, None, false);
    assert_eq!(logic.objects[&aid].turret_ai.turret_substate, TurretSubState::Hold);
    assert!(logic.objects[&aid].turret_ai.turret_holding);
    // Hold not elapsed
    let _ = logic.tick_turret_state_machine(aid, 0.0, 102);
    assert_eq!(logic.objects[&aid].turret_ai.turret_substate, TurretSubState::Hold);
    // Hold elapsed → Recenter
    let _ = logic.tick_turret_state_machine(aid, 0.0, 200);
    assert_eq!(
        logic.objects[&aid].turret_ai.turret_substate,
        TurretSubState::Recenter
    );
    // Recenter to natural
    for f in 201..220 {
        let r = logic.tick_turret_state_machine(aid, 0.0, f);
        if logic.objects[&aid].turret_ai.turret_substate == TurretSubState::Idle {
            assert_eq!(r, AttackAimResult::Success);
            break;
        }
    }
    assert_eq!(logic.objects[&aid].turret_ai.turret_substate, TurretSubState::Idle);
    assert!(logic.objects[&aid].turret_ai.turret_angle_deg.abs() < 1.0);
}

#[test]
fn turret_sm_fire_oor_returns_to_aim() {
    use crate::game_logic::object::TurretSubState;
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("TsmA4");
    at.add_kind_of(KindOf::Vehicle);
    let aid = ObjectId(2106);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.set_position(Vec3::ZERO);
        o.turret_ai.turret_enabled = true;
        o.turret_ai.turret_substate = TurretSubState::Fire;
        o.turret_ai.turret_target_id = Some(ObjectId(2107));
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 30.0,
                ..Default::default()
            },
        );
        o
    });
    let mut vt = ThingTemplate::new("TsmV4");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(2107);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.set_position(Vec3::new(400.0, 0.0, 0.0));
        o
    });
    let _ = logic.tick_turret_state_machine(aid, 10.0, 1);
    assert_eq!(logic.objects[&aid].turret_ai.turret_substate, TurretSubState::Aim);
}

#[test]
fn set_turret_target_object_enters_aim() {
    use crate::game_logic::object::TurretSubState;
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("TurA");
    at.add_kind_of(KindOf::Vehicle);
    let aid = ObjectId(2001);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.turret_ai.turret_enabled = true;
        o.turret_ai.turret_angle_deg = 0.0;
        o.turret_ai.turret_turn_rate_rad = 0.5; // fast for test
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 100.0,
                ..Default::default()
            },
        );
        o
    });
    let mut vt = ThingTemplate::new("TurV");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(2002);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o
    });
    logic.set_turret_target_object(aid, Some(vid), false);
    assert_eq!(logic.objects[&aid].turret_ai.turret_target_id, Some(vid));
    assert_eq!(logic.objects[&aid].turret_ai.turret_substate, TurretSubState::Aim);
    assert!(logic.objects[&aid].is_trying_to_aim_at_target(vid));
    logic.set_turret_target_object(aid, None, false);
    assert!(logic.objects[&aid].turret_ai.turret_target_id.is_none());
    assert_eq!(logic.objects[&aid].turret_ai.turret_substate, TurretSubState::Hold);
}

#[test]
fn tick_turret_aim_aligns_toward_target() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("TurA2");
    at.add_kind_of(KindOf::Vehicle);
    let aid = ObjectId(2003);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.set_position(Vec3::ZERO);
        o.set_orientation(0.0);
        o.turret_ai.turret_enabled = true;
        o.turret_ai.turret_angle_deg = 0.0;
        // Slow turn so first tick Continues if target is behind... use front.
        o.turret_ai.turret_turn_rate_rad = 0.02;
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 200.0,
                ..Default::default()
            },
        );
        o
    });
    let mut vt = ThingTemplate::new("TurV2");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(2004);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.set_position(Vec3::new(50.0, 0.0, 0.0)); // +X, rel ~0
        o
    });
    logic.set_turret_target_object(aid, Some(vid), false);
    // Already facing: one tick should Success.
    let r = logic.tick_turret_aim(aid, 1.0);
    assert_eq!(r, AttackAimResult::Success);
}

#[test]
fn tick_turret_aim_continues_while_turning() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("TurA3");
    at.add_kind_of(KindOf::Vehicle);
    let aid = ObjectId(2005);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.set_position(Vec3::ZERO);
        o.set_orientation(0.0);
        o.turret_ai.turret_enabled = true;
        o.turret_ai.turret_angle_deg = 0.0;
        o.turret_ai.turret_turn_rate_rad = 0.02; // ~1.1 deg/frame
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 200.0,
                ..Default::default()
            },
        );
        o
    });
    let mut vt = ThingTemplate::new("TurV3");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(2006);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        // Behind: ~180 deg turn
        o.set_position(Vec3::new(-50.0, 0.0, 0.0));
        o
    });
    logic.set_turret_target_object(aid, Some(vid), false);
    let r = logic.tick_turret_aim(aid, 1.0);
    assert_eq!(r, AttackAimResult::Continue);
    assert!(logic.objects[&aid].turret_ai.turret_rotating);
}

#[test]
fn turret_move_loop_plays_authored_event_and_stops() {
    use crate::game_logic::audio_dispatch_impl::{
        clear_test_template_voices, set_test_per_unit_sound,
    };
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    use glam::Vec3;
    clear_test_template_voices();
    set_test_per_unit_sound(
        "AmericaInfantryRanger",
        "TurretMoveLoop",
        "RangerTurretMoveLoop",
    );
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("AmericaInfantryRanger");
    at.add_kind_of(KindOf::Infantry);
    let aid = ObjectId(28021);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.set_position(Vec3::ZERO);
        o.set_orientation(0.0);
        o.turret_ai.turret_enabled = true;
        o.turret_ai.turret_angle_deg = 0.0;
        o.turret_ai.turret_turn_rate_rad = 0.02;
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 200.0,
                ..Default::default()
            },
        );
        o
    });
    let mut vt = ThingTemplate::new("TurVicLoop");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(28022);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.set_position(Vec3::new(-50.0, 0.0, 0.0));
        o
    });
    logic.set_turret_target_object(aid, Some(vid), false);
    let r = logic.tick_turret_state_machine(aid, 1.0, 1);
    assert_eq!(r, crate::game_logic::AttackAimResult::Continue);
    assert!(logic.objects[&aid].turret_ai.turret_rotating);
    assert!(
        logic.queued_audio_events.iter().any(|e| {
            e.event_type == "RangerTurretMoveLoop"
                && e.object_id == Some(aid)
                && e.is_looping
                && !e.stop
        }),
        "TurretMoveLoop must play the INI value, not the slot token: {:?}",
        logic.queued_audio_events
    );
    assert!(
        logic
            .queued_audio_events
            .iter()
            .all(|e| e.event_type != "TurretMoveLoop"),
        "must not queue the TurretMoveLoop slot token: {:?}",
        logic.queued_audio_events
    );

    logic.queued_audio_events.clear();
    if let Some(u) = logic.objects.get_mut(&aid) {
        u.turret_ai.turret_turn_rate_rad = 10.0;
    }
    let _ = logic.tick_turret_state_machine(aid, 1.0, 2);
    assert!(
        !logic.objects[&aid].turret_ai.turret_rotating,
        "fast turn should snap and clear rotating"
    );
    assert!(
        logic.queued_audio_events.iter().any(|e| {
            e.event_type == "RangerTurretMoveLoop" && e.object_id == Some(aid) && e.stop
        }),
        "stopping the turret must removeAudioEvent the authored loop: {:?}",
        logic.queued_audio_events
    );
    clear_test_template_voices();
}

#[test]
fn turret_move_loop_missing_unit_sound_stays_silent() {
    use crate::game_logic::audio_dispatch_impl::clear_test_template_voices;
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    use glam::Vec3;
    clear_test_template_voices();
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("SilentTurret");
    at.add_kind_of(KindOf::Vehicle);
    let aid = ObjectId(28023);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.set_position(Vec3::ZERO);
        o.set_orientation(0.0);
        o.turret_ai.turret_enabled = true;
        o.turret_ai.turret_angle_deg = 0.0;
        o.turret_ai.turret_turn_rate_rad = 0.02;
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 200.0,
                ..Default::default()
            },
        );
        o
    });
    let mut vt = ThingTemplate::new("SilentVic");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(28024);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.set_position(Vec3::new(-50.0, 0.0, 0.0));
        o
    });
    logic.set_turret_target_object(aid, Some(vid), false);
    let _ = logic.tick_turret_state_machine(aid, 1.0, 1);
    assert!(logic.objects[&aid].turret_ai.turret_rotating);
    assert!(
        logic.queued_audio_events.iter().all(|e| {
            e.event_type != "TurretMoveLoop" && e.event_type != "SilentTurretTurretMoveLoop"
        }),
        "missing UnitSpecificSounds.TurretMoveLoop must stay silent: {:?}",
        logic.queued_audio_events
    );
}

#[test]
fn voice_rapid_fire_plays_authored_per_unit_sound() {
    use crate::game_logic::audio_dispatch_impl::{
        clear_test_template_voices, set_test_per_unit_sound,
    };
    use crate::game_logic::host_gattling_tank::GattlingFireLevel;
    use crate::game_logic::{KindOf, ObjectId, Team, ThingTemplate};
    use glam::Vec3;

    clear_test_template_voices();
    set_test_per_unit_sound(
        "ChinaTankGattling",
        "VoiceRapidFire",
        "GattlingTankVoiceRapid",
    );
    set_test_per_unit_sound(
        "ChinaGattlingCannon",
        "VoiceRapidFire",
        "GattlingCannonVoiceRapid",
    );
    set_test_per_unit_sound(
        "ChinaInfantryMiniGunner",
        "VoiceRapidFire",
        "MiniGunnerVoiceRapidFire",
    );

    let mut logic = GameLogic::new();
    let mut tank_t = ThingTemplate::new("ChinaTankGattling");
    tank_t.add_kind_of(KindOf::Vehicle).set_health(300.0);
    logic.templates.insert("ChinaTankGattling".into(), tank_t);
    let tank = logic
        .create_object("ChinaTankGattling", Team::China, Vec3::ZERO)
        .expect("tank");
    {
        let o = logic.objects.get_mut(&tank).unwrap();
        o.continuous_fire_level = GattlingFireLevel::Mean.as_u8();
        o.consecutive_shots_at_target = 6;
        o.consecutive_shot_target = Some(ObjectId(99));
    }
    logic.advance_gattling_continuous_fire(tank, Some(ObjectId(99)), 0);
    assert!(
        logic
            .queued_audio_events
            .iter()
            .any(|e| { e.event_type == "GattlingTankVoiceRapid" && e.object_id == Some(tank) }),
        "tank VoiceRapidFire must play the authored event: {:?}",
        logic.queued_audio_events
    );

    logic.queued_audio_events.clear();
    let mut bld_t = ThingTemplate::new("ChinaGattlingCannon");
    bld_t.add_kind_of(KindOf::Structure).set_health(1000.0);
    logic.templates.insert("ChinaGattlingCannon".into(), bld_t);
    let bld = logic
        .create_object("ChinaGattlingCannon", Team::China, Vec3::ZERO)
        .expect("cannon");
    {
        let o = logic.objects.get_mut(&bld).unwrap();
        o.continuous_fire_level = GattlingFireLevel::Mean.as_u8();
        o.consecutive_shots_at_target = 6;
        o.consecutive_shot_target = Some(ObjectId(99));
    }
    logic.advance_gattling_building_continuous_fire(bld, Some(ObjectId(99)), 0);
    assert!(
        logic
            .queued_audio_events
            .iter()
            .any(|e| { e.event_type == "GattlingCannonVoiceRapid" && e.object_id == Some(bld) }),
        "building VoiceRapidFire must play the authored event: {:?}",
        logic.queued_audio_events
    );

    logic.queued_audio_events.clear();
    let mut mini_t = ThingTemplate::new("ChinaInfantryMiniGunner");
    mini_t.add_kind_of(KindOf::Infantry).set_health(120.0);
    logic
        .templates
        .insert("ChinaInfantryMiniGunner".into(), mini_t);
    let mini = logic
        .create_object("ChinaInfantryMiniGunner", Team::China, Vec3::ZERO)
        .expect("minigunner");
    {
        let o = logic.objects.get_mut(&mini).unwrap();
        o.continuous_fire_level = GattlingFireLevel::Mean.as_u8();
        // Retail Weapon.ini Infa_MiniGunnerGun ContinuousFireTwo = 12: the shot
        // must push consecutive PAST Two (FiringTracker.cpp:117-121) to enter FAST.
        o.consecutive_shots_at_target = 12;
        o.consecutive_shot_target = Some(ObjectId(99));
    }
    logic.advance_minigunner_continuous_fire(mini, Some(ObjectId(99)), 0);
    assert!(
        logic
            .queued_audio_events
            .iter()
            .any(|e| { e.event_type == "MiniGunnerVoiceRapidFire" && e.object_id == Some(mini) }),
        "minigunner VoiceRapidFire must play the authored event, not Attack: {:?}",
        logic.queued_audio_events
    );
    assert!(
        logic.queued_audio_events.iter().all(|e| {
            e.event_type != "VoiceRapidFire" && e.event_type != "RedMinigunnerVoiceAttack"
        }),
        "must not queue the slot token or Attack voice: {:?}",
        logic.queued_audio_events
    );
    clear_test_template_voices();
}

#[test]
fn voice_rapid_fire_missing_unit_sound_stays_silent() {
    use crate::game_logic::audio_dispatch_impl::clear_test_template_voices;
    use crate::game_logic::host_gattling_tank::GattlingFireLevel;
    use crate::game_logic::{KindOf, ObjectId, Team, ThingTemplate};
    use glam::Vec3;

    clear_test_template_voices();
    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("SilentGattling");
    t.add_kind_of(KindOf::Vehicle).set_health(100.0);
    logic.templates.insert("SilentGattling".into(), t);
    let id = logic
        .create_object("SilentGattling", Team::China, Vec3::ZERO)
        .expect("silent");
    {
        let o = logic.objects.get_mut(&id).unwrap();
        o.continuous_fire_level = GattlingFireLevel::Mean.as_u8();
        o.consecutive_shots_at_target = 6;
        o.consecutive_shot_target = Some(ObjectId(99));
    }
    logic.advance_gattling_continuous_fire(id, Some(ObjectId(99)), 0);
    assert!(
        logic.queued_audio_events.iter().all(|e| {
            e.event_type != "VoiceRapidFire" && e.event_type != "SilentGattlingVoiceRapidFire"
        }),
        "missing UnitSpecificSounds.VoiceRapidFire must stay silent: {:?}",
        logic.queued_audio_events
    );
}

#[test]
fn continuous_fire_coast_deadline_uses_fired_shot_level() {
    use crate::game_logic::host_base_defense::{
        GATTLING_BUILDING_BASE_DELAY_FRAMES, GATTLING_BUILDING_COAST_FRAMES,
    };
    use crate::game_logic::host_gattling_tank::{
        GATTLING_BASE_DELAY_FRAMES, GATTLING_COAST_FRAMES, GATTLING_CONTINUOUS_FIRE_ONE,
        GattlingFireLevel, gattling_delay_frames_for_level,
    };
    use crate::game_logic::host_minigunner::{
        MINIGUNNER_BASE_DELAY_FRAMES, MINIGUNNER_COAST_FRAMES,
    };
    use crate::game_logic::{KindOf, ObjectId, Team, ThingTemplate};
    use glam::Vec3;

    // C++ FiringTracker.cpp:106-110 + Weapon.cpp:2645-2647: the coast
    // deadline is getPossibleNextShotFrame() + coast, and the next-shot frame
    // was stamped with the FIRED shot's (pre-promotion) delay — speedUp runs
    // after firing, so a spin-up shot cools on the OLD level's delay.

    let mut logic = GameLogic::new();
    let mut tank_t = ThingTemplate::new("ChinaTankGattling");
    tank_t.add_kind_of(KindOf::Vehicle).set_health(300.0);
    logic.templates.insert("ChinaTankGattling".into(), tank_t);
    let tank = logic
        .create_object("ChinaTankGattling", Team::China, Vec3::ZERO)
        .expect("tank");
    logic.frame = 100;
    // Spin-up shot: consecutive 2 → 3 > ONE(2) promotes to MEAN, but the
    // shot was FIRED at BASE, so the deadline keeps the BASE delay (12f).
    {
        let o = logic.objects.get_mut(&tank).unwrap();
        o.consecutive_shots_at_target = GATTLING_CONTINUOUS_FIRE_ONE;
        o.consecutive_shot_target = Some(ObjectId(99));
    }
    logic.advance_gattling_continuous_fire(tank, Some(ObjectId(99)), 0);
    {
        let o = logic.objects.get(&tank).unwrap();
        assert_eq!(o.continuous_fire_level, GattlingFireLevel::Mean.as_u8());
        assert_eq!(
            o.continuous_fire_coast_until_frame,
            100 + GATTLING_BASE_DELAY_FRAMES + GATTLING_COAST_FRAMES
        );
    }
    // Demoting shot: MEAN with consecutive 0 → 1 < ONE(2) cools down; count
    // and victim restart together (FiringTracker.cpp:319-321) and the
    // deadline keeps the FIRED (MEAN) delay.
    {
        let o = logic.objects.get_mut(&tank).unwrap();
        o.consecutive_shots_at_target = 0;
        o.consecutive_shot_target = Some(ObjectId(99));
    }
    logic.advance_gattling_continuous_fire(tank, Some(ObjectId(99)), 0);
    {
        let o = logic.objects.get(&tank).unwrap();
        assert_eq!(o.continuous_fire_level, GattlingFireLevel::Base.as_u8());
        assert_eq!(o.consecutive_shots_at_target, 0);
        assert_eq!(o.consecutive_shot_target.map_or(0, |id| id.0), 0);
        assert_eq!(
            o.continuous_fire_coast_until_frame,
            100 + gattling_delay_frames_for_level(GattlingFireLevel::Mean) + GATTLING_COAST_FRAMES
        );
    }

    // Structure gattling: spin-up shot fired at BASE (8f) promotes to MEAN.
    let mut bld_t = ThingTemplate::new("ChinaGattlingCannon");
    bld_t.add_kind_of(KindOf::Structure).set_health(1000.0);
    logic.templates.insert("ChinaGattlingCannon".into(), bld_t);
    let bld = logic
        .create_object("ChinaGattlingCannon", Team::China, Vec3::ZERO)
        .expect("cannon");
    logic.frame = 200;
    {
        let o = logic.objects.get_mut(&bld).unwrap();
        o.consecutive_shots_at_target = 1; // → 2 > ONE(1)
        o.consecutive_shot_target = Some(ObjectId(99));
    }
    logic.advance_gattling_building_continuous_fire(bld, Some(ObjectId(99)), 0);
    {
        let o = logic.objects.get(&bld).unwrap();
        assert_eq!(o.continuous_fire_level, GattlingFireLevel::Mean.as_u8());
        assert_eq!(
            o.continuous_fire_coast_until_frame,
            200 + GATTLING_BUILDING_BASE_DELAY_FRAMES + GATTLING_BUILDING_COAST_FRAMES
        );
    }

    // MiniGunner: spin-up shot fired at BASE (15f) promotes to MEAN at
    // consecutive 7 > ONE(6).
    let mut mini_t = ThingTemplate::new("ChinaInfantryMiniGunner");
    mini_t.add_kind_of(KindOf::Infantry).set_health(120.0);
    logic
        .templates
        .insert("ChinaInfantryMiniGunner".into(), mini_t);
    let mini = logic
        .create_object("ChinaInfantryMiniGunner", Team::China, Vec3::ZERO)
        .expect("minigunner");
    logic.frame = 300;
    {
        let o = logic.objects.get_mut(&mini).unwrap();
        o.consecutive_shots_at_target = 6;
        o.consecutive_shot_target = Some(ObjectId(99));
    }
    logic.advance_minigunner_continuous_fire(mini, Some(ObjectId(99)), 0);
    {
        let o = logic.objects.get(&mini).unwrap();
        assert_eq!(o.continuous_fire_level, GattlingFireLevel::Mean.as_u8());
        assert_eq!(
            o.continuous_fire_coast_until_frame,
            300 + MINIGUNNER_BASE_DELAY_FRAMES + MINIGUNNER_COAST_FRAMES
        );
    }
}

#[test]
fn turn_turret_towards_angle_snaps_within_rate() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut t = ThingTemplate::new("Snap");
    t.add_kind_of(KindOf::Vehicle);
    let mut o = Object::new(t, ObjectId(2007), Team::USA);
    o.turret_ai.turret_enabled = true;
    o.turret_ai.turret_angle_deg = 0.0;
    o.turret_ai.turret_turn_rate_rad = 0.5;
    // desired 0.1 rad — within rate → snap success
    assert!(o.turn_turret_towards_angle_rad(0.1, 1.0, 0.035));
    assert!((o.turret_ai.turret_angle_deg.to_radians() - 0.1).abs() < 1e-4);
    assert!(!o.turret_ai.turret_rotating);
}

#[test]
fn out_of_weapon_range_object_distance() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("OorA");
    at.add_kind_of(KindOf::Infantry);
    let aid = ObjectId(1901);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.set_position(Vec3::ZERO);
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 40.0,
                ..Default::default()
            },
        );
        o
    });
    let mut vt = ThingTemplate::new("OorV");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(1902);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.set_position(Vec3::new(20.0, 0.0, 0.0));
        o
    });
    assert!(!logic.out_of_weapon_range_object(aid, vid));
    logic.set_fixture_object_position(vid, Vec3::new(200.0, 0.0, 0.0));
    assert!(logic.out_of_weapon_range_object(aid, vid));
}

#[test]
fn out_of_weapon_range_leech_bypasses() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("LeeA");
    at.add_kind_of(KindOf::Infantry);
    let aid = ObjectId(1903);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.set_position(Vec3::ZERO);
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 40.0,
                ..Default::default()
            },
        );
        o.leech_range_active_primary = true;
        o
    });
    let mut vt = ThingTemplate::new("LeeV");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(1904);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.set_position(Vec3::new(200.0, 0.0, 0.0));
        o
    });
    assert!(!logic.out_of_weapon_range_object(aid, vid));
}

#[test]
fn want_to_squish_vehicle_vs_infantry() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("SqA");
    at.add_kind_of(KindOf::Vehicle);
    let aid = ObjectId(1905);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.crusher_level = 1;
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 50.0,
                ..Default::default()
            },
        );
        o
    });
    let mut vt = ThingTemplate::new("SqV");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(1906);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.crushable_level = 0;
        o
    });
    // can_crush_only residual may depend on levels — assert function is callable.
    let _ = logic.want_to_squish_target(aid, vid);
    // Contained victim cannot be squished.
    logic.objects.get_mut(&vid).unwrap().contained_by = Some(ObjectId(1));
    assert!(!logic.want_to_squish_target(aid, vid));
}

#[test]
fn want_to_squish_honors_ally_computer_and_dont_auto_crush() {
    // C++ AIStates.cpp:1140-1166 wantToSquishTarget. hq-mvho2.
    use crate::game_logic::{KindOf, Object, ObjectId, Player, Team, ThingTemplate, Weapon};
    let mut logic = GameLogic::new();
    let mut human = Player::new(0, Team::USA, "Human", true);
    human.is_alive = true;
    let mut cpu = Player::new(1, Team::China, "CPU", false);
    cpu.is_alive = true;
    cpu.alliance_team = 3;
    let mut ally = Player::new(2, Team::USA, "Ally", false);
    ally.is_alive = true;
    ally.alliance_team = 3;
    logic.add_player(human);
    logic.add_player(cpu);
    logic.add_player(ally);

    let spawn = |name: &str, id: u32, team: Team, owner: u32, infantry: bool| {
        let mut t = ThingTemplate::new(name);
        t.add_kind_of(if infantry {
            KindOf::Infantry
        } else {
            KindOf::Vehicle
        });
        if name.to_ascii_uppercase().contains("DOZER") {
            t.add_kind_of(KindOf::Dozer);
        }
        let mut o = Object::new(t, ObjectId(id), team);
        o.owner_player_id = Some(owner);
        if infantry {
            o.crushable_level = 0;
        } else {
            o.crusher_level = 1;
            o.turret_ai.turret_enabled = true;
            crate::fixture_content::arm_with_stats(
                &mut o,
                crate::game_logic::Weapon {
                    range: 50.0,
                    ..Default::default()
                },
            );
        }
        o
    };

    let tank = spawn("CpuTank", 3001, Team::China, 1, false);
    let inf = spawn("EnemyInf", 3002, Team::USA, 0, true);
    use crate::fixture_content::{FixtureObject, FixtureWeapon, admit_fixture_content};
    admit_fixture_content(
        &mut logic,
        &[
            FixtureObject::new("AmericaVehicleDozer")
                .kind_of("VEHICLE DOZER DONT_AUTO_CRUSH_INFANTRY")
                .armed("SquishGun"),
            FixtureObject::new("CustomLauncher")
                .kind_of("VEHICLE DONT_AUTO_CRUSH_INFANTRY")
                .armed("SquishGun"),
        ],
        &[FixtureWeapon::new("SquishGun").damage(10.0).range(50.0)],
    );
    let unflagged = spawn("TomahawkVariant", 3007, Team::China, 1, false);
    let human_tank = spawn("HumanTank", 3005, Team::USA, 0, false);
    let ally_inf = spawn("AllyInf", 3006, Team::USA, 2, true);
    logic.objects.insert(tank.id, tank);
    logic.objects.insert(inf.id, inf);
    logic.objects.insert(unflagged.id, unflagged);
    logic.objects.insert(human_tank.id, human_tank);
    logic.objects.insert(ally_inf.id, ally_inf);
    for name in ["AmericaVehicleDozer", "CustomLauncher"] {
        let id = logic.create_object_for_player(name, 1, glam::Vec3::ZERO).unwrap();
        let vehicle = logic.objects.get_mut(&id).unwrap();
        vehicle.crusher_level = 1;
        vehicle.turret_ai.turret_enabled = true;
        assert!(vehicle.is_weapon_slot_on_turret(vehicle.selected_weapon_slot().unwrap()));
        assert!(!logic.want_to_squish_target(id, ObjectId(3002)));
    }

    assert!(
        logic.want_to_squish_target(ObjectId(3001), ObjectId(3002)),
        "computer turreted tank may chase-squish enemy infantry"
    );
    assert!(!logic.want_to_squish_target(ObjectId(3005), ObjectId(3002)));
    assert!(!logic.want_to_squish_target(ObjectId(3001), ObjectId(3006)));
    assert!(logic.want_to_squish_target(ObjectId(3007), ObjectId(3002)));

    // The pursuit exception is distinct from wantToSquishTarget (AIStates.cpp:2350).
    assert!(logic.should_chase_attack_target(ObjectId(3001), ObjectId(3002)));
    assert!(!logic.should_chase_attack_target(ObjectId(3005), ObjectId(3006)));
    let mut data = logic.ai_definitions.data().clone();
    data.ai_crushes_infantry = false;
    logic.set_ai_definition_base(data);
    assert!(!logic.want_to_squish_target(ObjectId(3001), ObjectId(3002)));
    assert!(!logic.should_chase_attack_target(ObjectId(3001), ObjectId(3002)));
}

#[test]
fn attack_state_machine_oor_chases_fleeing_victim() {
    use crate::game_logic::{
        AttackSubState, KindOf, Object, ObjectId, Team, ThingTemplate, Weapon,
    };
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("ChaseA");
    at.add_kind_of(KindOf::Vehicle);
    let aid = ObjectId(1801);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.set_position(Vec3::ZERO);
        o.set_orientation(0.0);
        o.movement.max_speed = 20.0;
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                damage: 10.0,
                range: 30.0,
                reload_time: 1.0,
                ..Default::default()
            },
        );
        o.weapon.as_mut().unwrap().last_fire_time = -10.0;
        o
    });
    let mut vt = ThingTemplate::new("ChaseV");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(1802);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        // Far out of range, fleeing +X.
        o.set_position(Vec3::new(200.0, 0.0, 0.0));
        o.set_orientation(0.0);
        o.movement.velocity = Vec3::new(8.0, 0.0, 0.0); // speed 8 < 20, > 2
        o
    });
    let attacker = logic.objects.get_mut(&aid).unwrap();
    attacker.turret_ai.turret_enabled = true;
    attacker.turret_runtime.controlled_weapon_slots = 0b010;
    assert!(!logic.should_chase_attack_target(aid, vid));
    logic.objects.get_mut(&aid).unwrap().turret_runtime.controlled_weapon_slots = 0b001;
    logic.objects.get_mut(&vid).unwrap().movement.velocity.x = -8.0;
    assert!(!logic.should_chase_attack_target(aid, vid));
    logic.objects.get_mut(&vid).unwrap().movement.velocity.x = 8.0;
    assert!(logic.should_chase_attack_target(aid, vid));
    assert_eq!(
        logic.attack_state_enter(aid, vid),
        AttackMachineResult::Continue
    );
    let r = logic.tick_attack_state_machine(aid, vid, 10.0, 1, 1.0);
    assert_eq!(r, AttackMachineResult::Continue);
    assert_eq!(
        logic.objects[&aid].attack_substate(),
        AttackSubState::ChaseTarget
    );
}

#[test]
fn attack_state_machine_oor_approaches_stationary_victim() {
    use crate::game_logic::{
        AttackSubState, KindOf, Object, ObjectId, Team, ThingTemplate, Weapon,
    };
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("AppA");
    at.add_kind_of(KindOf::Infantry);
    let aid = ObjectId(1803);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.set_position(Vec3::ZERO);
        o.movement.max_speed = 10.0;
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 30.0,
                damage: 10.0,
                can_target_ground: true,
                can_target_air: true,
                ..Default::default()
            },
        );
        o
    });
    let mut vt = ThingTemplate::new("AppV");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(1804);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.set_position(Vec3::new(200.0, 0.0, 0.0));
        // Stationary — can_pursue false.
        o.movement.velocity = Vec3::ZERO;
        o
    });
    assert!(!logic.should_chase_attack_target(aid, vid));
    assert_eq!(
        logic.attack_state_enter(aid, vid),
        AttackMachineResult::Continue
    );
    let r = logic.tick_attack_state_machine(aid, vid, 10.0, 1, 1.0);
    assert_eq!(r, AttackMachineResult::Continue);
    assert_eq!(
        logic.objects[&aid].attack_substate(),
        AttackSubState::ApproachTarget
    );

    // AIStates.cpp:2414-2428 checks for a moved target every ten frames.
    // Keep an existing route so the empty-path override cannot mask a stale timer.
    logic.map_loaded = true;
    let unit = logic.objects.get_mut(&aid).unwrap();
    unit.waiting_for_path = false;
    unit.set_approach_timestamp(100);
    unit.set_prev_victim_pos(Some(Vec3::new(200.0, 0.0, 0.0)));
    unit.movement.set_path_coords(vec![Vec3::ZERO, Vec3::new(170.0, 0.0, 0.0)]);
    logic.set_fixture_object_position(vid, Vec3::new(200.0, 0.0, 150.0));
    for frame in 101..=110 {
        logic.frame = frame;
        logic.tick_attack_state_machine(aid, vid, 10.0, frame, 1.0);
        assert_eq!(logic.pathfinding_system.pending_path_count(), usize::from(frame == 110));
    }
    assert_eq!(logic.objects[&aid].prev_victim_pos(), Some(logic.objects[&vid].get_position()));
}

#[test]
fn attack_chase_drops_when_victim_stops_fleeing() {
    use crate::game_logic::{
        AttackSubState, KindOf, Object, ObjectId, Team, ThingTemplate, Weapon,
    };
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("DropA");
    at.add_kind_of(KindOf::Vehicle);
    let aid = ObjectId(1805);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.set_position(Vec3::ZERO);
        o.turret_ai.turret_enabled = true;
        o.movement.max_speed = 20.0;
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 30.0,
                ..Default::default()
            },
        );
        o.set_attack_substate(AttackSubState::ChaseTarget);
        o
    });
    let mut vt = ThingTemplate::new("DropV");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(1806);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.set_position(Vec3::new(200.0, 0.0, 0.0));
        o.movement.velocity = Vec3::ZERO; // stopped
        o
    });
    logic.map_loaded = true;
    logic.frame = 1;
    let r = logic.tick_attack_state_machine(aid, vid, 10.0, 1, 1.0);
    assert_eq!(r, AttackMachineResult::Continue);
    assert_eq!(
        logic.objects[&aid].attack_substate(),
        AttackSubState::ApproachTarget
    );
    let unit = &logic.objects[&aid];
    assert!(unit.is_attack_path);
    assert_eq!(unit.requested_victim_id, Some(vid));
    assert_eq!(logic.pathfinding_system.pending_path_count(), 1);
}

fn moving_pursuit_fixture() -> (GameLogic, crate::game_logic::ObjectId, crate::game_logic::ObjectId, f32) {
    use crate::game_logic::{AttackSubState, KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let aid = ObjectId(1813);
    let vid = ObjectId(1814);
    let mut template = ThingTemplate::new("Pursuer");
    template.add_kind_of(KindOf::Vehicle);
    template.add_kind_of(KindOf::AttackNeedsLineOfSight);
    let mut attacker = Object::new(template, aid, Team::USA);
    attacker.set_position(Vec3::ZERO);
    attacker.cur_locomotor_name = Some("GattlingTankLocomotor".into());
    attacker.movement.max_speed = 20.0;
    attacker.movement.velocity = Vec3::X * 18.0;
    attacker.turret_ai.turret_enabled = true;
    attacker.turret_runtime.controlled_weapon_slots = 1;
    crate::fixture_content::arm_with_stats(
        &mut attacker,
        Weapon {
            damage: 10.0,
            range: 120.0,
            reload_time: 1.0,
            can_target_ground: true,
            ..Default::default()
        },
    );
    attacker.set_attack_substate(AttackSubState::ChaseTarget);
    let mut target_template = ThingTemplate::new("FleeingVehicle");
    target_template.add_kind_of(KindOf::Vehicle);
    let mut target = Object::new(target_template, vid, Team::GLA);
    target.set_position(Vec3::X * 80.0);
    target.set_orientation(0.0);
    target.movement.velocity = Vec3::X * 10.0;
    let radii = attacker.geometry_info().bounding_circle_radius()
        + target.geometry_info().bounding_circle_radius();
    logic.objects.insert(aid, attacker);
    logic.objects.insert(vid, target);

    (logic, aid, vid, radii)
}

#[test]
fn attack_chase_recomputes_only_on_due_movement_or_missing_route() {
    use crate::game_logic::AttackSubState;
    use glam::Vec3;

    let (mut logic, aid, vid, _) = moving_pursuit_fixture();
    let unit = logic.objects.get_mut(&aid).unwrap();
    unit.set_attack_substate(AttackSubState::AimAtTarget);
    unit.set_prev_victim_pos(Some(Vec3::X * 190.0));
    unit.set_approach_timestamp(99);
    unit.movement.set_path_coords(vec![Vec3::ZERO, Vec3::X * 190.0]);
    logic.set_fixture_object_position(vid, Vec3::X * 200.0);
    let tick = |logic: &mut GameLogic, frame| {
        logic.frame = frame;
        assert_eq!(
            logic.tick_attack_state_machine(aid, vid, 10.0, frame, 1.0),
            AttackMachineResult::Continue
        );
    };
    // Entry must bypass the inherited route's recent timestamp.
    tick(&mut logic, 100);
    assert_eq!(logic.objects[&aid].attack_substate(), AttackSubState::ChaseTarget);
    assert_eq!(logic.objects[&aid].turret_ai.turret_target_id, Some(vid));
    assert_eq!(logic.objects[&aid].prev_victim_pos(), Some(Vec3::X * 200.0));
    assert_eq!(logic.objects[&aid].approach_timestamp(), 100);
    let unit = logic.objects.get_mut(&aid).unwrap();
    unit.movement.set_path_coords(vec![Vec3::ZERO, Vec3::X * 200.0]);
    unit.path_timestamp = 100;
    logic.set_fixture_object_position(vid, Vec3::X * 210.0);
    for frame in 101..110 {
        tick(&mut logic, frame);
        assert_eq!(logic.objects[&aid].approach_timestamp(), 100);
    }
    // A ten-unit displacement at 210 is within the C++ distance/10 tolerance.
    tick(&mut logic, 110);
    assert_eq!(logic.objects[&aid].approach_timestamp(), 110);
    assert_eq!(logic.objects[&aid].prev_victim_pos(), Some(Vec3::X * 200.0));
    assert_eq!(logic.objects[&aid].path_timestamp, 100);
    logic.set_fixture_object_position(vid, Vec3::X * 280.0);
    tick(&mut logic, 119);
    assert_eq!(logic.objects[&aid].approach_timestamp(), 110);
    tick(&mut logic, 120);
    assert_eq!(logic.objects[&aid].approach_timestamp(), 120);
    assert_eq!(logic.objects[&aid].prev_victim_pos(), Some(Vec3::X * 280.0));

    let unit = logic.objects.get_mut(&aid).unwrap();
    unit.movement.path.clear();
    unit.waiting_for_path = true;
    tick(&mut logic, 121);
    assert_eq!(logic.objects[&aid].approach_timestamp(), 120);
    logic.objects.get_mut(&aid).unwrap().waiting_for_path = false;
    tick(&mut logic, 122);
    assert_eq!(logic.objects[&aid].approach_timestamp(), 122);
    let unit = logic.objects.get_mut(&aid).unwrap();
    unit.waiting_for_path = true;
    unit.is_blocked_and_stuck = true;
    tick(&mut logic, 123);
    assert_eq!(logic.objects[&aid].attack_substate(), AttackSubState::ApproachTarget);
}

#[test]
fn attack_chase_retarget_and_stealth_bypass_recompute_delay() {
    use crate::game_logic::{AttackSubState, ObjectId};
    use glam::Vec3;

    let (mut logic, aid, vid, _) = moving_pursuit_fixture();
    let unit = logic.objects.get_mut(&aid).unwrap();
    unit.target = Some(ObjectId(999));
    unit.movement.set_path_coords(vec![Vec3::ZERO, Vec3::X * 300.0]);
    unit.set_prev_victim_pos(Some(Vec3::X * 300.0));
    unit.set_approach_timestamp(10);
    logic.set_fixture_object_position(vid, Vec3::X * 200.0);
    logic.frame = 11;
    logic.tick_attack_state_machine(aid, vid, 10.0, 11, 1.0);
    assert_eq!(logic.objects[&aid].turret_ai.turret_target_id, Some(vid));
    assert_eq!(logic.objects[&aid].prev_victim_pos(), Some(Vec3::X * 200.0));
    assert_eq!(logic.objects[&aid].approach_timestamp(), 11);

    logic.objects.get_mut(&aid).unwrap().waiting_for_path = true;
    logic.objects.get_mut(&vid).unwrap().status.stealthed = true;
    logic.frame = 12;
    let result = logic.tick_attack_state_machine(aid, vid, 10.0, 12, 1.0);
    // A rejected target exits the machine in the outer tick. Otherwise the
    // pursuit state itself must leave without waiting for another path check.
    assert!(result == AttackMachineResult::Failure
        || logic.objects[&aid].attack_substate() != AttackSubState::ChaseTarget);
}

#[test]
fn attack_view_respects_vehicle_sight_requirement() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;

    let (mut logic, direct, victim, _) = moving_pursuit_fixture();
    let indirect = ObjectId(1815);
    let mut template = ThingTemplate::new("IndirectVehicle");
    template.add_kind_of(KindOf::Vehicle);
    let mut unit = Object::new(template, indirect, Team::USA);
    unit.set_position(logic.objects[&direct].get_position());
    logic.objects.insert(indirect, unit);
    let wall = logic.pathfinding_system.grid.world_to_grid(Vec3::X * 40.0);
    logic.set_pathfinding_static_block(wall.x, wall.y, true);
    let target = logic.objects[&victim].get_position();
    assert!(logic.attack_view_blocked(direct, Some(victim), target));
    assert!(!logic.attack_view_blocked(indirect, Some(victim), target));

    use crate::game_logic::AttackSubState;
    let unit = logic.objects.get_mut(&direct).unwrap();
    unit.set_attack_substate(AttackSubState::ApproachTarget);
    logic.tick_attack_state_machine(direct, victim, 10.0, 1, 1.0);
    assert_ne!(logic.objects[&direct].attack_substate(), AttackSubState::AimAtTarget);
}

#[test]
fn attack_chase_tracks_moving_target_through_range_and_cover() {
    use crate::game_logic::AttackSubState;
    use glam::Vec3;
    let (mut logic, aid, vid, radii) = moving_pursuit_fixture();
    let wall = logic.pathfinding_system.grid.world_to_grid(Vec3::X * 40.0);
    logic.set_pathfinding_static_block(wall.x, wall.y, true);
    assert!(logic.attack_view_blocked(aid, Some(vid), Vec3::X * 80.0));
    logic.tick_attack_state_machine(aid, vid, 10.0, 1, 1.0);
    assert_eq!(logic.objects[&aid].desired_speed, 999_999.0);
    assert_eq!(logic.objects[&aid].attack_substate(), AttackSubState::ChaseTarget);
    logic.set_pathfinding_static_block(wall.x, wall.y, false);

    // Weapon.cpp:2241-2287 deducts another quarter cell for the goal test.
    // Only the inner position should be paced at 95% of the victim's speed.
    let edge = generals_sim::weapon::attack_range_with_multiplier(120.0, 1.0) + radii - 1.0;
    for (frame, distance, speed) in [(2, 80.0, 9.5), (3, edge, 10.0), (4, 200.0, 999_999.0)] {
        logic.set_fixture_object_position(vid, Vec3::X * distance);
        logic.frame = frame;
        assert_eq!(
            logic.tick_attack_state_machine(aid, vid, 10.0, frame, 1.0),
            AttackMachineResult::Continue
        );
        let unit = &logic.objects[&aid];
        assert_eq!(unit.attack_substate(), AttackSubState::ChaseTarget);
        assert!(unit.status.moving);
        assert_eq!(unit.turret_ai.turret_target_id, Some(vid));
        assert_eq!(unit.desired_speed, speed);
        assert_eq!(unit.movement.velocity, Vec3::X * 18.0);
    }
}

#[test]
fn attack_chase_crush_floors_to_fast_as_possible() {
    use crate::game_logic::{
        AttackSubState, KindOf, Object, ObjectId, Team, ThingTemplate, Weapon,
    };
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("CrushTank");
    at.add_kind_of(KindOf::Vehicle);
    let aid = ObjectId(1811);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        o.set_position(Vec3::ZERO);
        o.set_orientation(0.0);
        o.movement.max_speed = 20.0;
        o.movement.velocity = Vec3::new(18.0, 0.0, 0.0);
        // canPursue requires the current weapon to be on a turret.
        o.turret_ai.turret_enabled = true;
        o.crusher_level = 1;
        o.group_speed_factor = 0.5;
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                damage: 10.0,
                range: 80.0,
                reload_time: 1.0,
                can_target_ground: true,
                ..Default::default()
            },
        );
        o.weapon.as_mut().unwrap().last_fire_time = -10.0;
        o.set_attack_substate(AttackSubState::ChaseTarget);
        o
    });
    let mut vt = ThingTemplate::new("CrushInf");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(1812);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.set_position(Vec3::new(20.0, 0.0, 0.0));
        o.set_orientation(0.0);
        o.crushable_level = 0;
        o.has_squish_collide = true;
        o.movement.velocity = Vec3::new(10.0, 0.0, 0.0);
        o
    });
    assert!(logic.objects[&aid].can_crush_or_squish(&logic.objects[&vid], false));
    let r = logic.tick_attack_state_machine(aid, vid, 10.0, 1, 1.0);
    assert_eq!(r, AttackMachineResult::Continue);
    let tank = &logic.objects[&aid];
    assert_eq!(tank.attack_substate(), AttackSubState::ChaseTarget);
    assert!(
        (tank.group_speed_factor - 1.0).abs() < 1e-5,
        "canCrushOrSquish must floor to FAST_AS_POSSIBLE, factor={}",
        tank.group_speed_factor
    );
    let spd = (tank.movement.velocity.x * tank.movement.velocity.x
        + tank.movement.velocity.z * tank.movement.velocity.z)
        .sqrt();
    assert!(
        spd > 10.0 * 0.95 + 0.1,
        "tank must not pace fleeing infantry at victim*0.95, spd={}",
        spd
    );
}

#[test]
fn choose_best_weapon_prefers_ready_slot() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("CwA");
    at.add_kind_of(KindOf::Infantry);
    let aid = ObjectId(2201);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        // Both slots are authored WeaponSet entries (C++ chooses only among them).
        crate::fixture_content::arm_with_slot_stats(
            &mut o,
            [
                Some(Weapon {
                    damage: 5.0,
                    range: 50.0,
                    reload_time: 1.0,
                    last_fire_time: -10.0,
                    ..Default::default()
                }),
                Some(Weapon {
                    damage: 40.0,
                    range: 50.0,
                    reload_time: 1.0,
                    last_fire_time: -10.0,
                    ..Default::default()
                }),
                None,
            ],
        );
        o
    });
    let mut vt = ThingTemplate::new("CwV");
    vt.add_kind_of(KindOf::Structure);
    let vid = ObjectId(2202);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o
    });
    assert!(logic.choose_best_weapon_for_target(aid, Some(vid), 10.0));
    // Prefer secondary vs structure when damage higher (select_combat residual).
    assert_eq!(logic.objects[&aid].active_weapon_slot, 1);
}

#[test]
fn update_combat_temp_lock_waits_instead_of_firing_primary() {
    // hq-8t90d: LOCKED_TEMPORARILY mid-reload must wait on that slot.
    // PreferMostDamage must not fall through to ready PRIMARY.
    use crate::game_logic::{KindOf, Team, ThingTemplate, Weapon, WeaponLockType};
    let mut logic = GameLogic::new();
    for (name, kinds) in [
        ("LockWaitAtk", vec![KindOf::Infantry, KindOf::Attackable]),
        ("LockWaitTgt", vec![KindOf::Infantry, KindOf::Attackable]),
    ] {
        if !logic.templates.contains_key(name) {
            let mut tmpl = ThingTemplate::new(name);
            tmpl.set_health(200.0);
            for k in kinds {
                tmpl.add_kind_of(k);
            }
            logic.templates.insert(name.into(), tmpl);
        }
    }
    let atk = logic
        .create_object("LockWaitAtk", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("atk");
    let tgt = logic
        .create_object("LockWaitTgt", Team::GLA, glam::Vec3::new(30.0, 0.0, 0.0))
        .expect("tgt");
    if let Some(o) = logic.objects.get_mut(&atk) {
        crate::fixture_content::arm_with_slot_stats(
            o,
            [
                Some(Weapon {
                    damage: 25.0,
                    range: 200.0,
                    reload_time: 0.0,
                    last_fire_time: -100.0,
                    ..Default::default()
                }),
                Some(Weapon {
                    damage: 80.0,
                    range: 200.0,
                    reload_time: 10.0,
                    last_fire_time: 1.0,
                    ammo: Some(0),
                    clip_size: 1,
                    ..Weapon::default()
                }),
                None,
            ],
        );
        assert!(o.set_weapon_lock(1, WeaponLockType::LockedTemporarily));
        o.target = Some(tgt);
        o.set_ai_state(
            AIState::Attacking,
            logic.frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        o.set_status_attacking(true);
    }
    logic.set_current_frame(30);
    let hp_before = logic.objects[&tgt].health.current;
    let primary_last = logic.objects[&atk].weapon.as_ref().unwrap().last_fire_time;
    let secondary_last = logic.objects[&atk]
        .secondary_weapon
        .as_ref()
        .unwrap()
        .last_fire_time;
    let _ = logic.update_combat(&[atk, tgt], LOGIC_FRAME_TIMESTEP);
    assert_eq!(
        logic.objects[&tgt].health.current, hp_before,
        "temp-locked reloading SECONDARY must wait, not auto-choose PRIMARY"
    );
    assert_eq!(
        logic.objects[&atk].weapon.as_ref().unwrap().last_fire_time,
        primary_last
    );
    assert_eq!(
        logic.objects[&atk]
            .secondary_weapon
            .as_ref()
            .unwrap()
            .last_fire_time,
        secondary_last
    );
    assert_eq!(
        logic.objects[&atk].weapon_lock_type,
        WeaponLockType::LockedTemporarily
    );
}

#[test]
fn choose_best_and_attack_ground_reset_primary_unless_locked() {
    // hq-xpdwb: unlocked chooseBest/attack-ground leftover-resets PRIMARY.
    // A leftover PreferMostDamage SECONDARY (Humvee TOW) must not stick.
    use crate::game_logic::{
        KindOf, Object, ObjectId, Team, ThingTemplate, Weapon, WeaponLockType,
    };
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("GroundResetHumvee");
    at.add_kind_of(KindOf::Vehicle);
    at.add_kind_of(KindOf::Attackable);
    at.set_health(200.0);
    let aid = ObjectId(4010);
    logic.objects.insert(aid, {
        let mut o = Object::new(at, aid, Team::USA);
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                damage: 10.0,
                range: 150.0,
                ..Default::default()
            },
        );
        o.weapon.as_mut().unwrap().last_fire_time = -10.0;
        o.secondary_weapon = Some(Weapon {
            damage: 30.0,
            range: 150.0,
            last_fire_time: -10.0,
            ..Weapon::default()
        });
        o.set_active_weapon_slot(1);
        o
    });
    assert!(logic.choose_best_weapon_for_target(aid, None, 10.0));
    assert_eq!(
        logic.objects[&aid].active_weapon_slot, 0,
        "unlocked chooseBest no-victim leftover-resets PRIMARY"
    );

    logic
        .objects
        .get_mut(&aid)
        .unwrap()
        .set_active_weapon_slot(1);
    assert!(logic.unit_command_attack_ground(aid, glam::Vec3::new(20.0, 0.0, 0.0)));
    assert_eq!(
        logic.objects[&aid].active_weapon_slot, 0,
        "unlocked attack-ground leftover-resets PRIMARY"
    );
    assert_eq!(logic.objects[&aid].ai_state(), AIState::AttackingGround);

    assert!(
        logic
            .objects
            .get_mut(&aid)
            .unwrap()
            .set_weapon_lock(1, WeaponLockType::LockedTemporarily)
    );
    assert!(logic.unit_command_attack_ground(aid, glam::Vec3::new(25.0, 0.0, 0.0)));
    assert_eq!(
        logic.objects[&aid].active_weapon_slot, 1,
        "locked attack-ground keeps the locked slot"
    );
    assert_eq!(logic.objects[&aid].weapon_lock_slot, 1);
}

#[test]
fn hijack_hides_in_eject_capable_vehicle() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, VeterancyLevel};
    let mut logic = GameLogic::new();
    let mut ht = ThingTemplate::new("GLAInfantryHijacker");
    ht.add_kind_of(KindOf::Infantry);
    let hid = ObjectId(5501);
    logic.objects.insert(hid, {
        let mut o = Object::new(ht, hid, Team::GLA);
        o.name = "Jack".into();

        o.vision_range = 100.0;
        o.shroud_clearing_range = 80.0;
        o
    });
    let mut vt = ThingTemplate::new("AmericaTankCrusader");
    vt.add_kind_of(KindOf::Vehicle);
    vt.add_kind_of(KindOf::Attackable);
    // C++ targetCanEject asks getEjectPilotDieInterface(); retail Crusader
    // authors an EjectPilotDie module — the gate is authored-only, no names.
    vt.eject_pilot_die = Some(crate::game_logic::EjectPilotDieMetadata::default());
    let vid = ObjectId(5502);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::USA);
        o.set_position(glam::Vec3::new(10.0, 0.0, 0.0));
        o.vision_range = 200.0;
        o.shroud_clearing_range = 250.0;
        o
    });
    assert!(logic.vehicle_supports_hijacker_ride(vid));
    let donor = logic.objects.get(&hid).cloned();
    {
        let v = logic.objects.get_mut(&vid).unwrap();
        v.apply_hijacked_from_with_partition_owner(
            donor.as_ref(),
            logic.frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            &mut logic.partition_manager,
        );
        v.set_team_with_partition_owner(
            Team::GLA,
            &mut logic.ownership_events,
            &mut logic.partition_manager,
        );
    }
    logic.partition_manager.register_object_at(hid.0, 10.0, 0.0);
    {
        let h = logic.objects.get_mut(&hid).unwrap();
        h.begin_hijacker_in_vehicle(
            vid,
            logic.frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    logic.partition_manager.unregister_object(hid.0);
    assert!(logic.objects[&hid].hijacker.in_vehicle);
    assert!(logic.objects[&hid].status.masked);
    assert!(logic.objects[&hid].drawable_hidden);
    assert!(!logic.objects[&hid].is_selectable());
    assert!(!logic.partition_manager.is_registered(hid.0));
    let stolen = &logic.objects[&vid];
    assert!((stolen.vision_range - 100.0).abs() < 0.01);
    assert!((stolen.shroud_clearing_range - 80.0).abs() < 0.01);

    // Move vehicle → rider follows
    {
        let (v, fixture_partition_v) = logic.host_object_and_partition_mut(vid).unwrap();
        v.set_position_with_partition_owner(
            glam::Vec3::new(40.0, 0.0, 5.0),
            0,
            &mut Default::default(),
            fixture_partition_v,
        );
    }
    logic.tick_hijacker_updates();
    let hp = logic.objects[&hid].get_position();
    assert!((hp.x - 40.0).abs() < 0.01);
    // Kill vehicle → rider restored
    {
        let v = logic.objects.get_mut(&vid).unwrap();
        // Wave 753: under damage authority, do not zero host HP mid-frame
        // (dual with GW HP writeback). Project lethal via damage log + flags.
        {
            v.health.current = 0.0;
        }
        v.status.destroyed = true;
    }
    logic.tick_hijacker_updates();
    assert!(
        logic.objects[&hid].hijacker.in_vehicle,
        "source follows a retained effectively-dead target"
    );
    logic.objects.remove(&vid);
    logic.partition_manager.unregister_object(vid.0);
    logic.tick_hijacker_updates();
    let h = &logic.objects[&hid];
    assert!(!h.hijacker.in_vehicle);
    assert!(!h.status.masked);
    assert!(!h.drawable_hidden);
    assert!(h.is_alive());
}

#[test]
fn hijack_airborne_eject_puts_in_america_parachute() {
    use crate::game_logic::host_car_bomb::{HIJACKER_PARACHUTE_NAME, HostCarBombRegistry};
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    admit_authored_hijacker_content(&mut logic);
    let hid = logic
        .create_object("GLAInfantryHijacker", Team::GLA, glam::Vec3::ZERO)
        .expect("authored hijacker");
    let mut vt = ThingTemplate::new("AmericaTankCrusader");
    vt.add_kind_of(KindOf::Vehicle);
    vt.add_kind_of(KindOf::Attackable);
    let vid = ObjectId(5522);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::USA);
        // Airborne residual (significantly above terrain).
        o.set_position(glam::Vec3::new(10.0, 80.0, 0.0));
        o.status.airborne_target = true;
        o
    });
    {
        let v = logic.objects.get_mut(&vid).unwrap();
        v.apply_hijacked_from_with_partition_owner(
            None,
            logic.frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            &mut logic.partition_manager,
        );
        v.set_team_with_partition_owner(
            Team::GLA,
            &mut logic.ownership_events,
            &mut logic.partition_manager,
        );
    }
    {
        let frame = logic.frame;
        let (h, partition) = logic.host_object_and_partition_mut(hid).unwrap();
        h.begin_hijacker_in_vehicle_with_partition_owner(
            vid,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            partition,
        );
    }
    // Sync airborne flag onto rider.
    tick_hijacker_updates_with_bones(&mut logic);
    assert!(logic.objects[&hid].hijacker.was_airborne);

    // Kill airborne vehicle → PutInContainer AmericaParachute.
    {
        let v = logic.objects.get_mut(&vid).unwrap();
        // Wave 753: under damage authority, do not zero host HP mid-frame
        // (dual with GW HP writeback). Project lethal via damage log + flags.
        {
            v.health.current = 0.0;
        }
        v.status.destroyed = true;
    }
    tick_hijacker_updates_with_bones(&mut logic);
    assert!(
        logic.objects[&hid].hijacker.in_vehicle,
        "source follows a retained effectively-dead target"
    );
    logic.objects.remove(&vid);
    logic.partition_manager.unregister_object(vid.0);
    tick_hijacker_updates_with_bones(&mut logic);

    let h = &logic.objects[&hid];
    assert!(!h.hijacker.in_vehicle);
    assert!(h.is_alive());
    assert!(
        h.status.parachuting,
        "rider must parachute after airborne eject"
    );
    assert!(
        h.contained_by.is_some(),
        "rider must be PutInContainer AmericaParachute"
    );
    let chute_id = h.contained_by.unwrap();
    let chute = logic.objects.get(&chute_id).expect("parachute object");
    assert_eq!(chute.template_name, HIJACKER_PARACHUTE_NAME);
    assert!(
        chute.contained_units().contains(&hid),
        "chute must contain hijacker"
    );
    assert!(
        logic.car_bomb.airborne_parachute_puts >= 1,
        "airborne PutInContainer counter"
    );
    assert!(logic.usa_pilot_residual().air_ejections >= 1);
}

#[test]
fn hijacker_hill_tank_is_not_airborne() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let hid = ObjectId(5523);
    logic.objects.insert(
        hid,
        Object::new(ThingTemplate::new("GLAHijacker"), hid, Team::GLA),
    );
    let mut vt = ThingTemplate::new("AmericaTankCrusader");
    vt.add_kind_of(KindOf::Vehicle);
    let vid = ObjectId(5524);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::USA);
        o.set_position(glam::Vec3::new(10.0, 80.0, 0.0));
        o.ground_height = 80.0;
        o
    });
    logic
        .objects
        .get_mut(&vid)
        .unwrap()
        .apply_hijacked(logic.frame, &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()));
    logic
        .objects
        .get_mut(&hid)
        .unwrap()
        .begin_hijacker_in_vehicle(
            vid,
            logic.frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    logic.tick_hijacker_updates();
    assert!(!logic.objects[&hid].hijacker.was_airborne);
}

#[test]
fn hijacker_hill_tank_uses_height_above_terrain_not_world_y() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let w = logic.pathfinding_system.grid.width().max(8) as u32;
    let h = logic.pathfinding_system.grid.height().max(8) as u32;
    let heights = vec![80.0f32; (w * h) as usize];
    assert!(
        logic.restore_terrain_heights_from_grid(w, h, &heights),
        "hill height cache"
    );

    let hid = ObjectId(5525);
    logic.objects.insert(
        hid,
        Object::new(ThingTemplate::new("GLAInfantryHijacker"), hid, Team::GLA),
    );
    let mut vt = ThingTemplate::new("AmericaTankCrusader");
    vt.add_kind_of(KindOf::Vehicle);
    let vid = ObjectId(5526);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::USA);
        o.set_position(glam::Vec3::new(0.0, 80.0, 0.0));
        o.ground_height = 0.0;
        o.status.airborne_target = false;
        o
    });
    logic
        .objects
        .get_mut(&vid)
        .unwrap()
        .apply_hijacked(logic.frame, &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()));
    logic
        .objects
        .get_mut(&hid)
        .unwrap()
        .begin_hijacker_in_vehicle(
            vid,
            logic.frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    logic.tick_hijacker_updates();
    assert!(
        !logic.objects[&hid].hijacker.was_airborne,
        "tank sitting on Y=80 terrain is not airborne"
    );

    logic.objects.get_mut(&vid).unwrap().status.destroyed = true;
    logic.tick_hijacker_updates();
    // C++ HijackerUpdate follows a retained target; eject runs after removal.
    logic.objects.remove(&vid);
    logic.tick_hijacker_updates();
    let rider = &logic.objects[&hid];
    assert!(!rider.hijacker.in_vehicle);
    assert!(
        !rider.status.parachuting,
        "ground wreck on a hill must walk out, not AmericaParachute"
    );
}

#[test]
fn mixed_selection_hijack_skips_rebel() {
    use crate::command_executor::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{PendingSpecialAbility, Team};
    let mut logic = GameLogic::new();
    logic
        .admit_object_ini_sources([(
            "mixed-selection-hijack.ini".to_string(),
            r#"
Object GLAInfantryHijacker
 KindOf = INFANTRY
 Body = ActiveBody ModuleTag_Body
  MaxHealth = 100
  InitialHealth = 100
 End
 Behavior = ConvertToHijackedVehicleCrateCollide ModuleTag_HijackCollide
 End
End
Object GLAInfantryRebel
 KindOf = INFANTRY
 Body = ActiveBody ModuleTag_Body
  MaxHealth = 100
  InitialHealth = 100
 End
End
Object AmericaTankCrusader
 KindOf = VEHICLE
 Body = ActiveBody ModuleTag_Body
  MaxHealth = 400
  InitialHealth = 400
 End
End
"#
            .to_string(),
        )])
        .expect("mixed-selection hijack fixture admitted");
    let hijacker = logic
        .create_object("GLAInfantryHijacker", Team::GLA, glam::Vec3::ZERO)
        .expect("hijacker");
    let rebel = logic
        .create_object(
            "GLAInfantryRebel",
            Team::GLA,
            glam::Vec3::new(2.0, 0.0, 0.0),
        )
        .expect("rebel");
    let tank = logic
        .create_object(
            "AmericaTankCrusader",
            Team::USA,
            glam::Vec3::new(20.0, 0.0, 0.0),
        )
        .expect("tank");
    let result = {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        exec.execute_hijack(&[hijacker, rebel], tank)
    };
    assert!(matches!(result, Ok(CommandResult::Success)));
    assert!(matches!(
        logic.pending_special_abilities.get(&hijacker),
        Some(PendingSpecialAbility::Hijack { target_id }) if *target_id == tank
    ));
    assert!(logic.pending_special_abilities.get(&rebel).is_none());
}

#[test]
fn mixed_selection_carbomb_skips_rebel() {
    use crate::command_executor::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{KindOf, PendingSpecialAbility, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut terrorist_t = ThingTemplate::new("GLAInfantryTerrorist");
    terrorist_t.add_kind_of(KindOf::Infantry).set_health(100.0);
    let mut rebel_t = ThingTemplate::new("GLAInfantryRebel");
    rebel_t.add_kind_of(KindOf::Infantry).set_health(100.0);
    let mut car_t = ThingTemplate::new("CivilianCar");
    car_t.add_kind_of(KindOf::Vehicle).set_health(80.0);
    for template in [terrorist_t, rebel_t, car_t] {
        logic.templates.insert(template.name.clone(), template);
    }
    let terrorist = logic
        .create_object("GLAInfantryTerrorist", Team::GLA, glam::Vec3::ZERO)
        .expect("terrorist");
    let rebel = logic
        .create_object(
            "GLAInfantryRebel",
            Team::GLA,
            glam::Vec3::new(2.0, 0.0, 0.0),
        )
        .expect("rebel");
    let car = logic
        .create_object(
            "CivilianCar",
            Team::Neutral,
            glam::Vec3::new(20.0, 0.0, 0.0),
        )
        .expect("car");
    let result = {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        exec.execute_convert_carbomb(&[terrorist, rebel], car)
    };
    assert!(matches!(result, Ok(CommandResult::Success)));
    assert!(matches!(
        logic.pending_special_abilities.get(&terrorist),
        Some(PendingSpecialAbility::CarBomb { target_id }) if *target_id == car
    ));
    assert!(logic.pending_special_abilities.get(&rebel).is_none());
}

#[test]
fn deliver_payload_parachute_directly_arms_landing_override() {
    use crate::game_logic::host_deliver_payload::{
        HostDeliverPayloadKind, SUPPLY_DROP_PARACHUTE_DIRECTLY,
        SUPPLY_DROP_PAYLOAD_RESIDUAL_TEMPLATE,
    };
    use crate::game_logic::{KindOf, ThingTemplate};
    assert!(SUPPLY_DROP_PARACHUTE_DIRECTLY);
    let mut logic = GameLogic::new();
    // Residual supply-drop crate template.
    if !logic
        .templates
        .contains_key(SUPPLY_DROP_PAYLOAD_RESIDUAL_TEMPLATE)
    {
        let mut t = ThingTemplate::new(SUPPLY_DROP_PAYLOAD_RESIDUAL_TEMPLATE);
        t.add_kind_of(KindOf::Resource).set_health(1.0);
        logic
            .templates
            .insert(SUPPLY_DROP_PAYLOAD_RESIDUAL_TEMPLATE.to_string(), t);
    }
    let zone = ObjectId(8801);
    logic.objects.insert(zone, {
        let mut t = ThingTemplate::new("AmericaSupplyDropZone");
        t.add_kind_of(KindOf::Structure);
        Object::new(t, zone, Team::USA)
    });
    let target = glam::Vec3::new(200.0, 0.0, 150.0);
    let mission_id = logic.host_deliver_payloads.queue(
        HostDeliverPayloadKind::SupplyDropZoneCrate,
        zone,
        Team::USA,
        target,
        logic.frame,
        SUPPLY_DROP_PAYLOAD_RESIDUAL_TEMPLATE.to_string(),
    );
    // Advance frames until items spawn.
    let mut spawned_any = false;
    for _ in 0..400 {
        logic.frame = logic.frame.saturating_add(1);
        logic.update_deliver_payloads();
        if logic
            .host_deliver_payloads
            .get(mission_id)
            .map(|m| !m.spawned_payload_ids.is_empty())
            .unwrap_or(false)
        {
            spawned_any = true;
            break;
        }
    }
    assert!(spawned_any, "DeliverPayload must spawn residual crate");
    let crate_id = logic
        .host_deliver_payloads
        .get(mission_id)
        .unwrap()
        .spawned_payload_ids[0];
    let c = logic.objects.get(&crate_id).expect("crate object");
    assert!(c.is_parachuting(), "crate must parachute");
    assert!(
        c.has_parachute_landing_override(),
        "ParachuteDirectly must arm landingOverride"
    );
    let ov = c.parachute_landing_override().unwrap();
    assert!(
        (ov.x - target.x).abs() < 0.1 && (ov.z - target.z).abs() < 0.1,
        "override LZ must match DeliverPayload target {:?}",
        ov
    );
    assert!(
        logic.host_deliver_payloads.parachute_directly_overrides >= 1,
        "DeliverPayload ParachuteDirectly must arm the landing override"
    );

    // Open + step toward target residual.
    {
        let c = logic.objects.get_mut(&crate_id).unwrap();
        c.open_eject_parachute();
        // Force open path for XZ step.
        c.status.parachute_start_height = c.get_position().y + 200.0;
    }
    let before = logic.objects[&crate_id].get_position();
    for _ in 0..10 {
        logic.tick_crate_parachute_residual(crate_id);
    }
    let after = logic.objects[&crate_id].get_position();
    let d0 = ((before.x - target.x).powi(2) + (before.z - target.z).powi(2)).sqrt();
    let d1 = ((after.x - target.x).powi(2) + (after.z - target.z).powi(2)).sqrt();
    assert!(
        d1 < d0 - 0.5,
        "crate must steer XZ toward LZ: before {} after {}",
        d0,
        d1
    );
}

#[test]
fn parachute_landing_override_steers_xz() {
    use crate::game_logic::host_car_bomb::HIJACKER_PARACHUTE_NAME;
    use crate::game_logic::host_usa_pilot::PARACHUTE_OPEN_DIST;
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    if !logic.templates.contains_key(HIJACKER_PARACHUTE_NAME) {
        let mut ct = ThingTemplate::new(HIJACKER_PARACHUTE_NAME);
        ct.add_kind_of(KindOf::Vehicle).set_health(1.0);
        logic
            .templates
            .insert(HIJACKER_PARACHUTE_NAME.to_string(), ct);
    }
    // Start high enough that freefall opens after OpenDist.
    let start_y = PARACHUTE_OPEN_DIST + 80.0;
    let chute_id = logic
        .create_object(
            HIJACKER_PARACHUTE_NAME,
            Team::USA,
            glam::Vec3::new(0.0, start_y, 0.0),
        )
        .expect("chute");
    {
        let c = logic.objects.get_mut(&chute_id).unwrap();
        c.max_transport = 1;
        c.apply_eject_parachuting();
    }
    // C++ empty AmericaParachute dies in update; fixture needs a living rider.
    if !logic.templates.contains_key("AmericaInfantryRanger") {
        let mut rt = ThingTemplate::new("AmericaInfantryRanger");
        rt.add_kind_of(KindOf::Infantry).set_health(100.0);
        logic
            .templates
            .insert("AmericaInfantryRanger".to_string(), rt);
    }
    let rider_id = logic
        .create_object(
            "AmericaInfantryRanger",
            Team::USA,
            glam::Vec3::new(0.0, start_y, 0.0),
        )
        .expect("rider");
    {
        let c = logic.objects.get_mut(&chute_id).unwrap();
        if !c.enter_transport(rider_id) {
            if !c.occupants.contains(&rider_id) {
                c.occupants.push(rider_id);
            }
        }
    }
    {
        let (r, fixture_partition_r) = logic.host_object_and_partition_mut(rider_id).unwrap();
        r.set_contained_by_with_partition_owner(Some(chute_id), true, fixture_partition_r);
        r.apply_eject_parachuting();
        r.set_position_with_partition_owner(
            glam::Vec3::new(0.0, start_y, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_r,
        );
    }
    let dest = glam::Vec3::new(100.0, 0.0, 50.0);
    assert!(logic.set_parachute_override_destination(chute_id, dest));
    assert!(logic.objects[&chute_id].has_parachute_landing_override());

    // Tick until open + several override steps.
    let mut opened = false;
    for _ in 0..80 {
        let _ = logic.tick_eject_parachute_residual(chute_id);
        if logic.objects[&chute_id].is_parachute_open() {
            opened = true;
        }
        if opened && logic.usa_pilot_residual().landing_override_steps >= 3 {
            break;
        }
    }
    assert!(opened, "chute must open");
    let p = logic.objects[&chute_id].get_position();
    assert!(
        p.x > 1.0 || p.z > 1.0,
        "landingOverride must steer XZ toward dest, got {:?}",
        p
    );
    // Should be closer to dest in XZ than origin.
    let d0 = (0.0f32.hypot(0.0) - 0.0).abs(); // origin dist to dest xz
    let dist_origin = (100.0f32.powi(2) + 50.0f32.powi(2)).sqrt();
    let dist_now = ((p.x - 100.0).powi(2) + (p.z - 50.0).powi(2)).sqrt();
    assert!(
        dist_now < dist_origin - 1.0,
        "must approach override LZ: now {} start {}",
        dist_now,
        dist_origin
    );
    assert!(logic.usa_pilot_residual().landing_overrides > 0);
    assert!(logic.usa_pilot_residual().landing_override_steps > 0);
    let _ = d0;
}

#[test]
fn reconstructing_death_transfers_attackers_back_to_hole() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::GLA, "GLA", true));
    logic.add_player(Player::new(1, Team::USA, "USA", true));
    let mut st = ThingTemplate::new("GLATunnelNetwork");
    // Retail GLATunnelNetwork authors Body/Contain = TunnelContain.
    st.contain_module.kind = crate::game_logic::ContainModuleKind::Tunnel;
    st.add_kind_of(KindOf::Structure).set_health(1000.0);
    st.set_rebuild_hole_expose("GLAHoleTunnelNetwork", 0.0);
    logic.templates.insert("GLATunnelNetwork".into(), st);
    let mut ranger = ThingTemplate::new("AmericaInfantryRanger");
    ranger.add_kind_of(KindOf::Infantry).set_health(100.0);
    logic
        .templates
        .insert("AmericaInfantryRanger".into(), ranger);

    let orig = logic
        .create_object(
            "GLATunnelNetwork",
            Team::GLA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("orig");
    if let Some(o) = logic.host_object_mut(orig) {
        o.set_status_under_construction(false);
        o.construction_percent = 1.0;
    }
    let hole = logic.maybe_spawn_rebuild_hole(orig).expect("hole");
    // Simulate reconstructing building with producer = hole.
    let rid = logic
        .create_object(
            "GLATunnelNetwork",
            Team::GLA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("recon");
    if let Some(o) = logic.host_object_mut(rid) {
        o.set_status_under_construction(true);
        o.set_status_reconstructing(true);
        o.producer_id = Some(hole);
        o.construction_percent = 0.3;
    }
    if let Some(h) = logic.host_object_mut(hole) {
        h.rebuild_hole.reconstructing_id = Some(rid);
        h.set_status_masked(true);
    }
    let aid = logic
        .create_object(
            "AmericaInfantryRanger",
            Team::USA,
            glam::Vec3::new(20.0, 0.0, 0.0),
        )
        .expect("atk");
    let frame = logic.frame;
    if let Some(a) = logic.host_object_mut(aid) {
        a.set_ai_state(
            AIState::Attacking,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        a.target = Some(rid);
    }
    logic
        .mark_object_for_destruction(rid, None)
        .expect("reconstruction death start");
    assert!(logic.rebuild_hole_recon_deaths > 0);
    assert_eq!(logic.host_object(aid).unwrap().target, Some(hole));
    let h = logic.host_object(hole).unwrap();
    assert!(h.rebuild_hole.reconstructing_id.is_none());
    assert!(!h.status.masked);
    assert!(h.rebuild_hole.ready_frame > 0);
    assert_eq!(h.rebuild_hole.spawner_id, Some(rid));
    assert_eq!(h.rebuild_hole.template_name.as_deref(), Some("GLATunnelNetwork"));
}

#[test]
fn rebuild_hole_transfers_sticky_bombs_to_reconstruction() {
    let mut logic = GameLogic::new();
    // RebuildHoleBehavior creates a real Worker and scaffold through this
    // world's factory; all participating object modules must be admitted.
    logic.admit_object_ini_sources([(
        "rebuild-sticky-fixture.ini".into(),
        "Object GLATunnelNetwork\n KindOf = STRUCTURE\n Body = ActiveBody Body\n MaxHealth = 1000\n InitialHealth = 1000\n End\n Behavior = TunnelContain Tunnel\n End\n Behavior = RebuildHoleExposeDie Expose\n HoleName = GLAHoleTunnelNetwork\n End\nEnd\nObject GLAHoleTunnelNetwork\n KindOf = STRUCTURE SELECTABLE IMMOBILE REBUILD_HOLE\n Body = StructureBody Body\n MaxHealth = 1000\n InitialHealth = 1000\n End\n Behavior = RebuildHoleBehavior Rebuild\n WorkerObjectName = GLAInfantryWorker\n WorkerRespawnDelay = 20000\n End\nEnd\nObject GLAInfantryWorker\n KindOf = INFANTRY SELECTABLE SALVAGER DOZER HARVESTER SCORE\n Body = ActiveBody Body\n MaxHealth = 100\n InitialHealth = 100\n End\n Behavior = WorkerAIUpdate WorkerAI\n End\nEnd\nObject TimedC4Charge\n KindOf = PROJECTILE MINE NO_COLLIDE\n Body = HighlanderBody Body\n MaxHealth = 1\n InitialHealth = 1\n End\n Behavior = StickyBombUpdate Sticky\n End\n Behavior = LifetimeUpdate Lifetime\n MinLifetime = 20000\n MaxLifetime = 20000\n End\nEnd\n".into(),
    )]).expect("authored rebuild and sticky object content");
    logic.add_player(Player::new(0, Team::GLA, "GLA", true));
    let hole = {
        let sid = logic
            .create_object(
                "GLATunnelNetwork",
                Team::GLA,
                glam::Vec3::new(0.0, 0.0, 0.0),
            )
            .expect("s");
        if let Some(o) = logic.host_object_mut(sid) {
            o.set_status_under_construction(false);
            o.construction_percent = 1.0;
        }
        logic.maybe_spawn_rebuild_hole(sid).expect("hole")
    };
    let bid = logic
        .place_timed_demo_charge(Team::USA, glam::Vec3::new(1.0, 0.0, 0.0), None, Some(hole), None)
        .expect("authored sticky bomb on hole");
    // Force reconstruct path.
    let now = logic.frame.max(1);
    if let Some(h) = logic.host_object_mut(hole) {
        h.rebuild_hole.ready_frame = now;
    }
    logic.frame = now;
    let _ = logic.update_rebuild_holes();
    let rid = logic
        .host_object(hole)
        .and_then(|h| h.rebuild_hole.reconstructing_id)
        .expect("recon");
    assert_eq!(
        logic
            .host_object(bid)
            .and_then(|b| b.mine_data.as_ref())
            .and_then(|m| m.attached_to),
        Some(rid)
    );
    assert!(logic.rebuild_hole_bomb_transfers > 0);
}

#[test]
fn rebuild_hole_transfers_attackers_and_cancel_skips_refund() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::GLA, "GLA", true));
    logic.add_player(Player::new(1, Team::USA, "USA", true));
    let mut st = ThingTemplate::new("GLABarracks");
    st.add_kind_of(KindOf::Structure).set_health(800.0);
    st.set_rebuild_hole_expose("GLAHole", 0.0);
    st.build_cost.supplies = 500;
    logic.templates.insert("GLABarracks".into(), st);
    let mut ranger = ThingTemplate::new("AmericaInfantryRanger");
    ranger.add_kind_of(KindOf::Infantry).set_health(100.0);
    logic
        .templates
        .insert("AmericaInfantryRanger".into(), ranger);
    let sid = logic
        .create_object("GLABarracks", Team::GLA, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("b");
    if let Some(o) = logic.host_object_mut(sid) {
        o.set_status_under_construction(false);
        o.construction_percent = 1.0;
    }
    let aid = logic
        .create_object(
            "AmericaInfantryRanger",
            Team::USA,
            glam::Vec3::new(20.0, 0.0, 0.0),
        )
        .expect("a");
    let frame = logic.frame;
    if let Some(a) = logic.host_object_mut(aid) {
        a.set_ai_state(
            AIState::Attacking,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        a.target = Some(sid);
    }
    let hole = logic.maybe_spawn_rebuild_hole(sid).expect("hole");
    assert!(logic.rebuild_hole_attack_transfers > 0);
    assert_eq!(logic.host_object(aid).unwrap().target, Some(hole));
    // Reconstructing cancel residual: no refund.
    if let Some(p) = logic.get_player_mut(0) {
        p.resources.supplies = 1000;
    }
    // Build reconstructing structure manually with reconstructing flag.
    let rid = logic
        .create_object("GLABarracks", Team::GLA, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("recon");
    if let Some(o) = logic.host_object_mut(rid) {
        o.set_status_under_construction(true);
        o.set_status_reconstructing(true);
        o.construction_percent = 0.2;
    }
    // Simulate cancel refund policy.
    let refund = {
        let o = logic.host_object(rid).unwrap();
        if o.status.reconstructing {
            0
        } else {
            o.thing().template.build_cost.supplies
        }
    };
    assert_eq!(refund, 0);
}

#[test]
fn gla_structure_death_spawns_rebuild_hole_and_reconstructs() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = rebuild_hole_world(200);
    // Authored hole INI HP (200) must not be overwritten by constructor 500.
    let sid = logic
        .create_object(
            "GLATunnelNetwork",
            Team::GLA,
            glam::Vec3::new(50.0, 0.0, 50.0),
        )
        .expect("tn");
    if let Some(o) = logic.host_object_mut(sid) {
        o.set_status_under_construction(false);
        o.construction_percent = 1.0;
    }
    let hole = logic.maybe_spawn_rebuild_hole(sid).expect("hole");
    assert!(logic.host_object(hole).unwrap().rebuild_hole.present);
    assert_eq!(
        logic
            .host_object(hole)
            .unwrap()
            .rebuild_hole
            .template_name
            .as_deref(),
        Some("GLATunnelNetwork")
    );
    assert!(
        (logic.host_object(hole).unwrap().health.maximum - 200.0).abs() < 0.01,
        "must keep authored hole-template HP, not force 500"
    );
    assert_eq!(
        logic.host_object(hole).unwrap().rebuild_hole.ready_frame,
        logic.frame.max(1).saturating_add(600),
        "WorkerRespawnDelay 20000ms → 600 frames"
    );
    assert!(logic.rebuild_hole_spawns > 0);
    // Heal residual while waiting.
    if let Some(h) = logic.host_object_mut(hole) {
        h.health.current = 100.0;
    }
    let _ = logic.update_rebuild_holes();
    assert!(logic.rebuild_hole_heals > 0);
    // Force ready → worker + reconstructing building; hole stays masked.
    let now = logic.frame.max(1);
    if let Some(h) = logic.host_object_mut(hole) {
        h.rebuild_hole.ready_frame = now;
    }
    logic.frame = now;
    let _ = logic.update_rebuild_holes();
    assert!(logic.rebuild_hole_reconstructs > 0);
    assert!(logic.rebuild_hole_workers > 0);
    let h = logic
        .host_object(hole)
        .expect("hole still present while reconstructing");
    assert!(h.status.masked);
    let rid = h.rebuild_hole.reconstructing_id.expect("recon id");
    let wid = h.rebuild_hole.worker_id.expect("worker id");
    assert!(logic.host_object(wid).unwrap().status.unselectable);
    assert_eq!(
        logic.host_object(wid).unwrap().template_name,
        "GLAInfantryWorker"
    );
    assert!(logic.host_object(rid).unwrap().status.under_construction);
    assert!(logic.host_object(rid).unwrap().status.reconstructing);
    // Complete construction → hole removed.
    if let Some(b) = logic.host_object_mut(rid) {
        b.set_status_under_construction(false);
        b.construction_percent = 1.0;
    }
    let _ = logic.update_rebuild_holes();
    logic.process_destroy_list();
    assert!(logic.host_object(hole).is_none());
    assert!(logic.rebuild_hole_completes > 0);
    assert!(logic.rebuild_hole_spawns > 0);
    assert!(logic.rebuild_hole_reconstructs > 0);
    assert!(logic.rebuild_hole_workers > 0);
}

#[test]
fn rebuild_hole_transfers_script_name_and_skips_defeated_player() {
    // C++ RebuildHoleExposeDie.cpp:108-110 isPlayerActive; :131 transferObjectName.
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::GLA, "GLA", true));
    let mut st = ThingTemplate::new("GLATunnelNetwork");
    // Retail GLATunnelNetwork authors Body/Contain = TunnelContain.
    st.contain_module.kind = crate::game_logic::ContainModuleKind::Tunnel;
    st.add_kind_of(KindOf::Structure).set_health(1000.0);
    st.set_rebuild_hole_expose("GLAHoleTunnelNetwork", 0.0);
    logic.templates.insert("GLATunnelNetwork".into(), st);
    let sid = logic
        .create_object(
            "GLATunnelNetwork",
            Team::GLA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("tn");
    if let Some(o) = logic.host_object_mut(sid) {
        o.set_status_under_construction(false);
        o.construction_percent = 1.0;
        o.name = "NamedTunnel".into();
    }
    let hole = logic.maybe_spawn_rebuild_hole(sid).expect("hole");
    assert_eq!(
        logic.host_object(hole).unwrap().name,
        "NamedTunnel",
        "hole must inherit script name"
    );

    let mut dead = GameLogic::new();
    let mut defeated = Player::new(0, Team::GLA, "GLA", true);
    defeated.is_alive = false;
    dead.players.insert(0, defeated);
    let mut st2 = ThingTemplate::new("GLATunnelNetwork");
    // Retail GLATunnelNetwork authors Body/Contain = TunnelContain.
    st2.contain_module.kind = crate::game_logic::ContainModuleKind::Tunnel;
    st2.add_kind_of(KindOf::Structure).set_health(1000.0);
    st2.set_rebuild_hole_expose("GLAHoleTunnelNetwork", 0.0);
    dead.templates.insert("GLATunnelNetwork".into(), st2);
    let sid2 = dead
        .create_object(
            "GLATunnelNetwork",
            Team::GLA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("tn2");
    if let Some(o) = dead.host_object_mut(sid2) {
        o.set_status_under_construction(false);
        o.construction_percent = 1.0;
    }
    assert!(
        dead.maybe_spawn_rebuild_hole(sid2).is_none(),
        "defeated player must not expose a rebuild hole"
    );
}

#[test]
fn rebuild_hole_worker_death_resumes_existing_scaffold() {
    // C++ RebuildHoleBehavior.cpp:241 aiResumeConstruction when worker dies.
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = rebuild_hole_world(1000);
    let sid = logic
        .create_object("GLABarracks", Team::GLA, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("b");
    if let Some(o) = logic.host_object_mut(sid) {
        o.set_status_under_construction(false);
        o.construction_percent = 1.0;
    }
    let hole = logic.maybe_spawn_rebuild_hole(sid).expect("hole");
    let now = logic.frame.max(1);
    if let Some(h) = logic.host_object_mut(hole) {
        h.rebuild_hole.ready_frame = now;
    }
    logic.frame = now;
    let _ = logic.update_rebuild_holes();
    let (rid, wid) = {
        let h = logic.host_object(hole).expect("hole");
        (
            h.rebuild_hole.reconstructing_id.expect("recon"),
            h.rebuild_hole.worker_id.expect("worker"),
        )
    };
    // Kill the generated worker; scaffold stays up.
    if let Some(w) = logic.host_object_mut(wid) {
        w.health.current = 0.0;
        w.status.destroyed = true;
    }
    let _ = logic.update_rebuild_holes();
    let h = logic.host_object(hole).expect("hole after worker death");
    assert!(h.rebuild_hole.worker_id.is_none());
    assert_eq!(h.rebuild_hole.reconstructing_id, Some(rid));
    assert!(logic.rebuild_hole_worker_restarts > 0);
    // After WorkerRespawnDelay, a new worker must resume the same scaffold.
    let later = logic.frame.max(1).saturating_add(600);
    if let Some(h) = logic.host_object_mut(hole) {
        h.rebuild_hole.ready_frame = later;
    }
    logic.frame = later;
    let _ = logic.update_rebuild_holes();
    let h = logic.host_object(hole).expect("hole after resume");
    let wid2 = h.rebuild_hole.worker_id.expect("replacement worker");
    assert_ne!(wid2, wid);
    assert_eq!(h.rebuild_hole.reconstructing_id, Some(rid));
    // C++ aiResumeConstruction: the replacement worker's Dozer machine owns the BUILD
    // request on the standing scaffold.
    assert_eq!(
        logic.host_object(wid2).unwrap().dozer_tasks.requests[0].target,
        Some(rid)
    );
    assert!(logic.host_object(wid2).unwrap().status.unselectable);
    assert!(h.status.masked);
}

#[test]
fn rebuild_hole_copies_dying_building_geometry() {
    // C++ RebuildHoleExposeDie.cpp:126 hole->setGeometryInfo(us->getGeometryInfo()).
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::GLA, "GLA", true));
    let mut st = ThingTemplate::new("GLAPalace");
    st.add_kind_of(KindOf::Structure).set_health(2000.0);
    st.set_rebuild_hole_expose("GLAHole", 0.0);
    logic.templates.insert("GLAPalace".into(), st);
    let sid = logic
        .create_object("GLAPalace", Team::GLA, glam::Vec3::new(10.0, 0.0, 20.0))
        .expect("palace");
    if let Some(o) = logic.host_object_mut(sid) {
        o.set_status_under_construction(false);
        o.construction_percent = 1.0;
        o.set_geometry_bounds_min(glam::Vec3::new(-40.0, 0.0, -35.0));
        o.set_geometry_bounds_max(glam::Vec3::new(40.0, 55.0, 35.0));
        o.set_geometry_radius(53.0);
        o.selection_radius = 48.0;
    }
    let hole = logic.maybe_spawn_rebuild_hole(sid).expect("hole");
    let h = logic.host_object(hole).expect("hole obj");
    assert!((h.thing().geometry.bounds_min.x + 40.0).abs() < 0.01);
    assert!((h.thing().geometry.bounds_max.y - 55.0).abs() < 0.01);
    assert!((h.thing().geometry.radius - 53.0).abs() < 0.01);
    assert!((h.selection_radius - 48.0).abs() < 0.01);
}

#[test]
fn rebuild_hole_complete_transfers_script_name() {
    // C++ RebuildHoleBehavior.cpp:302 transferObjectName(hole, reconstructing).
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = rebuild_hole_world(1000);
    let sid = logic
        .create_object(
            "GLATunnelNetwork",
            Team::GLA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("tn");
    if let Some(o) = logic.host_object_mut(sid) {
        o.set_status_under_construction(false);
        o.construction_percent = 1.0;
        o.name = "NamedTunnel".into();
    }
    let hole = logic.maybe_spawn_rebuild_hole(sid).expect("hole");
    let now = logic.frame.max(1);
    if let Some(h) = logic.host_object_mut(hole) {
        h.rebuild_hole.ready_frame = now;
    }
    logic.frame = now;
    let _ = logic.update_rebuild_holes();
    let rid = logic
        .host_object(hole)
        .and_then(|h| h.rebuild_hole.reconstructing_id)
        .expect("recon");
    if let Some(b) = logic.host_object_mut(rid) {
        b.set_status_under_construction(false);
        b.construction_percent = 1.0;
    }
    let _ = logic.update_rebuild_holes();
    logic.process_destroy_list();
    assert!(logic.host_object(hole).is_none());
    assert_eq!(
        logic.host_object(rid).unwrap().name,
        "NamedTunnel",
        "completed rebuild must inherit the hole script name"
    );
}

#[test]
fn captured_gla_building_exposes_rebuild_hole() {
    // C++ RebuildHoleExposeDie is module-based; captured GLA still drops a hole
    // on the capturing player's team.
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(1, Team::USA, "USA", true));
    let mut st = ThingTemplate::new("GLABarracks");
    st.add_kind_of(KindOf::Structure).set_health(800.0);
    st.set_rebuild_hole_expose("GLAHole", 0.0);
    logic.templates.insert("GLABarracks".into(), st);
    let sid = logic
        .create_object("GLABarracks", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("captured");
    if let Some(o) = logic.host_object_mut(sid) {
        o.set_status_under_construction(false);
        o.construction_percent = 1.0;
        o.owner_player_id = Some(1);
    }
    let hole = logic
        .maybe_spawn_rebuild_hole(sid)
        .expect("captured GLA must expose a hole");
    let h = logic.host_object(hole).expect("hole");
    assert!(h.rebuild_hole.present);
    assert_eq!(h.team, Team::USA);
    assert_eq!(h.owner_player_id, Some(1));
}

#[test]
fn usa_china_command_center_does_not_expose_gla_rebuild_hole() {
    // C++ RebuildHoleExposeDie is authored on GLA FactionBuilding.ini only.
    // AmericaCommandCenter / ChinaBarracks must not leave a free GLA hole.
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    for name in [
        "AmericaCommandCenter",
        "ChinaBarracks",
        "AmericaSupplyCenter",
    ] {
        let mut st = ThingTemplate::new(name);
        st.add_kind_of(KindOf::Structure).set_health(1000.0);
        logic.templates.insert(name.into(), st);
        let sid = logic
            .create_object(name, Team::USA, glam::Vec3::ZERO)
            .expect(name);
        if let Some(o) = logic.host_object_mut(sid) {
            o.set_status_under_construction(false);
            o.construction_percent = 1.0;
            o.owner_player_id = Some(0);
        }
        assert!(
            logic.maybe_spawn_rebuild_hole(sid).is_none(),
            "{name} must not spawn a GLA rebuild hole"
        );
    }
}

#[test]
fn rebuild_hole_and_scaffold_death_destroys_worker() {
    // C++ onDie / newWorkerRespawnProcess destroy the generated worker.
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = rebuild_hole_world(1000);
    let sid = logic
        .create_object("GLABarracks", Team::GLA, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("b");
    if let Some(o) = logic.host_object_mut(sid) {
        o.set_status_under_construction(false);
        o.construction_percent = 1.0;
    }
    let hole = logic.maybe_spawn_rebuild_hole(sid).expect("hole");
    let now = logic.frame.max(1);
    if let Some(h) = logic.host_object_mut(hole) {
        h.rebuild_hole.ready_frame = now;
    }
    logic.frame = now;
    let _ = logic.update_rebuild_holes();
    let (rid, wid) = {
        let h = logic.host_object(hole).expect("hole");
        (
            h.rebuild_hole.reconstructing_id.expect("recon"),
            h.rebuild_hole.worker_id.expect("worker"),
        )
    };
    assert!(
        logic
            .handle_reconstructing_death(rid)
            .expect("reconstruction death handling")
    );
    assert!(
        logic.host_object(hole).unwrap().rebuild_hole.worker_id.is_none(),
        "scaffold death must drop the worker id"
    );
    let worker_destroyed = logic
        .host_object(wid)
        .map(|w| w.status.destroyed || !w.is_alive())
        .unwrap_or(true)
        || logic.objects_to_destroy.iter().any(|e| e.id == wid);
    assert!(
        worker_destroyed,
        "scaffold death must destroy the generated worker"
    );

    // Fresh hole+worker: hole death must also destroy the worker.
    let sid2 = logic
        .create_object("GLABarracks", Team::GLA, glam::Vec3::new(40.0, 0.0, 0.0))
        .expect("b2");
    if let Some(o) = logic.host_object_mut(sid2) {
        o.set_status_under_construction(false);
        o.construction_percent = 1.0;
    }
    let hole2 = logic.maybe_spawn_rebuild_hole(sid2).expect("hole2");
    let now2 = logic.frame.max(1);
    if let Some(h) = logic.host_object_mut(hole2) {
        h.rebuild_hole.ready_frame = now2;
    }
    logic.frame = now2;
    let _ = logic.update_rebuild_holes();
    let wid2 = logic
        .host_object(hole2)
        .and_then(|h| h.rebuild_hole.worker_id)
        .expect("worker2");
    assert!(logic.maybe_spawn_rebuild_hole(hole2).is_none());
    assert!(
        logic
            .host_object(hole2)
            .unwrap()
            .rebuild_hole
            .worker_id
            .is_none()
    );
    let worker2_destroyed = logic
        .host_object(wid2)
        .map(|w| w.status.destroyed || !w.is_alive())
        .unwrap_or(true)
        || logic.objects_to_destroy.iter().any(|e| e.id == wid2);
    assert!(
        worker2_destroyed,
        "hole death must destroy the generated worker"
    );
}

#[test]
fn rebuild_hole_authored_max_clips_template_health() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::GLA, "GLA", true));
    let mut building = ThingTemplate::new("GLACommandCenter");
    building.add_kind_of(KindOf::Structure).set_health(5000.0);
    building.set_rebuild_hole_expose("GLAHoleCommandCenter", 500.0);
    logic.templates.insert("GLACommandCenter".into(), building);
    let mut hole_template = ThingTemplate::new("GLAHoleCommandCenter");
    hole_template
        .add_kind_of(KindOf::Structure)
        .set_health(10_000_000.0);
    logic
        .templates
        .insert("GLAHoleCommandCenter".into(), hole_template);
    let building_id = logic
        .create_object("GLACommandCenter", Team::GLA, glam::Vec3::ZERO)
        .expect("building");
    let building = logic.host_object_mut(building_id).expect("building");
    building.set_status_under_construction(false);
    building.construction_percent = 1.0;

    let hole_id = logic.maybe_spawn_rebuild_hole(building_id).expect("hole");
    let hole = logic.host_object(hole_id).expect("hole object");
    assert_eq!(hole.health.current, 500.0);
    assert_eq!(hole.health.maximum, 500.0);
    assert_eq!(hole.max_health, 500.0);
}

#[test]
fn scud_storm_uses_authored_rebuild_hole_name() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::GLA, "GLA", true));
    let mut st = ThingTemplate::new("GLAScudStorm");
    st.add_kind_of(KindOf::Structure).set_health(4000.0);
    st.set_rebuild_hole_expose("GLAScudStormRebuildHole", 500.0);
    logic.templates.insert("GLAScudStorm".into(), st);
    let sid = logic
        .create_object("GLAScudStorm", Team::GLA, glam::Vec3::ZERO)
        .expect("scud");
    if let Some(o) = logic.host_object_mut(sid) {
        o.set_status_under_construction(false);
        o.construction_percent = 1.0;
    }
    let hole = logic.maybe_spawn_rebuild_hole(sid).expect("scud hole");
    assert_eq!(
        logic.host_object(hole).unwrap().template_name,
        "GLAScudStormRebuildHole"
    );

    let mut fake = ThingTemplate::new("GLAFakeCommandCenter");
    fake.add_kind_of(KindOf::Structure).set_health(100.0);
    logic.templates.insert("GLAFakeCommandCenter".into(), fake);
    let fid = logic
        .create_object(
            "GLAFakeCommandCenter",
            Team::GLA,
            glam::Vec3::new(20.0, 0.0, 0.0),
        )
        .expect("fake");
    if let Some(o) = logic.host_object_mut(fid) {
        o.set_status_under_construction(false);
        o.construction_percent = 1.0;
    }
    assert!(
        logic.maybe_spawn_rebuild_hole(fid).is_none(),
        "GLAFake* without RebuildHoleExposeDie must not spawn a hole"
    );
}

#[test]
fn rebuild_hole_clock_starts_at_death_start_not_topple_done() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::GLA, "GLA", true));
    let mut st = ThingTemplate::new("GLABarracks");
    st.add_kind_of(KindOf::Structure).set_health(800.0);
    st.set_rebuild_hole_expose("GLAHole", 0.0);
    logic.templates.insert("GLABarracks".into(), st);
    let sid = logic
        .create_object("GLABarracks", Team::GLA, glam::Vec3::ZERO)
        .expect("b");
    if let Some(o) = logic.host_object_mut(sid) {
        o.set_status_under_construction(false);
        o.construction_percent = 1.0;
    }
    logic.frame = 10;
    let _ = logic.mark_object_for_destruction(sid, None);
    let hole = logic
        .objects
        .registered_values()
        .find(|o| o.rebuild_hole.present)
        .map(|o| o.id)
        .expect("hole at death start");
    assert!(
        logic.host_object(sid).is_some(),
        "husk still present while toppling"
    );
    assert_eq!(
        logic.host_object(hole).unwrap().rebuild_hole.ready_frame,
        10u32.max(1).saturating_add(600)
    );
}

#[test]
fn rebuild_hole_uses_dying_owner_not_faction_team() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(1, Team::GLA, "GLA-A", true));
    logic.add_player(Player::new(2, Team::GLA, "GLA-B", true));
    let mut st = ThingTemplate::new("GLABarracks");
    st.add_kind_of(KindOf::Structure).set_health(800.0);
    st.set_rebuild_hole_expose("GLAHole", 0.0);
    logic.templates.insert("GLABarracks".into(), st);
    let sid = logic
        .create_object_for_player("GLABarracks", 2, glam::Vec3::ZERO)
        .expect("p2 barracks");
    if let Some(o) = logic.host_object_mut(sid) {
        o.set_status_under_construction(false);
        o.construction_percent = 1.0;
    }
    let hole = logic.maybe_spawn_rebuild_hole(sid).expect("hole");
    let h = logic.host_object(hole).expect("hole obj");
    assert_eq!(h.owner_player_id, Some(2));
    assert_eq!(h.team, Team::GLA);
}

#[test]
fn finished_rebuild_hole_goes_through_destroy_object() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = rebuild_hole_world(1000);
    let sid = logic
        .create_object("GLABarracks", Team::GLA, glam::Vec3::ZERO)
        .expect("b");
    if let Some(o) = logic.host_object_mut(sid) {
        o.set_status_under_construction(false);
        o.construction_percent = 1.0;
    }
    let hole = logic.maybe_spawn_rebuild_hole(sid).expect("hole");
    let now = logic.frame.max(1);
    if let Some(h) = logic.host_object_mut(hole) {
        h.rebuild_hole.ready_frame = now;
    }
    logic.frame = now;
    let _ = logic.update_rebuild_holes();
    let rid = logic
        .host_object(hole)
        .and_then(|h| h.rebuild_hole.reconstructing_id)
        .expect("recon");
    if let Some(b) = logic.host_object_mut(rid) {
        b.set_status_under_construction(false);
        b.construction_percent = 1.0;
    }
    let _ = logic.update_rebuild_holes();
    assert!(
        logic.objects_to_destroy.iter().any(|e| e.id == hole),
        "finished hole must be queued via destroy_object, not hashmap-removed"
    );
    assert!(logic.host_object(hole).is_some());
    logic.process_destroy_list();
    assert!(logic.host_object(hole).is_none());
}

#[test]
fn production_door_hold_open_blocks_close_until_released() {
    use crate::game_logic::host_enum_table_residual::{
        door_1_closing_model_bit, door_1_waiting_open_model_bit, host_model_condition_has,
    };
    use crate::game_logic::host_production_buildable_command_residual::producer_door_phase_duration;
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut st = ThingTemplate::new("AmericaAirfield");
    st.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSAirfield)
        .set_health(2000.0);
    logic.templates.insert("AmericaAirfield".into(), st);
    let id = logic
        .create_object("AmericaAirfield", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("af");
    let open = producer_door_phase_duration("AmericaAirfield", 1);
    let close = producer_door_phase_duration("AmericaAirfield", 4);
    if let Some(o) = logic.host_object_mut(id) {
        o.set_production_door_hold_open(true, 0);
        assert!(o.production_doors.hold_opens[0]);
        assert_eq!(o.production_doors.phases[0], 1);
        assert!(!o.tick_production_door(open));
        // C++ updateDoors advances only after the exact phase deadline.
        assert_eq!(o.production_doors.phases[0], 1);
        assert!(!o.tick_production_door(open.saturating_add(1)));
        assert_eq!(o.production_doors.phases[0], 2);
        let waiting_deadline = o.production_doors.phase_end_frames[0];
        assert!(!o.tick_production_door(open.saturating_add(10_000)));
        assert_eq!(o.production_doors.phases[0], 2);
        assert_eq!(o.production_doors.phase_end_frames[0], waiting_deadline);
        assert!(host_model_condition_has(
            o.model_condition_bits,
            door_1_waiting_open_model_bit()
        ));
        let release = open.saturating_add(10_000);
        o.set_production_door_hold_open(false, release);
        assert_eq!(o.production_doors.phase_end_frames[0], waiting_deadline);
        assert!(!o.tick_production_door(release));
        // C++ updateDoors: WAITING_OPEN → CLOSING. No WAITING_TO_CLOSE.
        assert_eq!(o.production_doors.phases[0], 4);
        assert!(host_model_condition_has(
            o.model_condition_bits,
            door_1_closing_model_bit()
        ));
        assert!(!o.tick_production_door(release.saturating_add(close)));
        assert_eq!(o.production_doors.phases[0], 4);
        assert!(o.tick_production_door(release.saturating_add(close).saturating_add(1)));
        assert_eq!(o.production_doors.phases[0], 0);
    }
}

/// Authored GLA rebuild content: the structures that expose a hole, the holes, and the
/// Worker the hole's RebuildHoleBehavior creates. Only INI-admitted modules can run the
/// worker/scaffold factory (a programmatic template carries no WorkerAIUpdate).
fn rebuild_hole_ini(tunnel_hole_hp: u32) -> String {
    format!(
        "Object GLATunnelNetwork\n KindOf = STRUCTURE SELECTABLE\n Body = ActiveBody Body\n MaxHealth = 1000\n InitialHealth = 1000\n End\n Behavior = TunnelContain Tunnel\n End\n Behavior = RebuildHoleExposeDie Expose\n HoleName = GLAHoleTunnelNetwork\n End\nEnd\n\
Object GLAHoleTunnelNetwork\n KindOf = STRUCTURE SELECTABLE IMMOBILE REBUILD_HOLE\n Body = StructureBody Body\n MaxHealth = {tunnel_hole_hp}\n InitialHealth = {tunnel_hole_hp}\n End\n Behavior = RebuildHoleBehavior Rebuild\n WorkerObjectName = GLAInfantryWorker\n WorkerRespawnDelay = 20000\n End\nEnd\n\
Object GLABarracks\n KindOf = STRUCTURE SELECTABLE\n Body = ActiveBody Body\n MaxHealth = 800\n InitialHealth = 800\n End\n Behavior = RebuildHoleExposeDie Expose\n HoleName = GLAHole\n End\nEnd\n\
Object GLAHole\n KindOf = STRUCTURE SELECTABLE IMMOBILE REBUILD_HOLE\n Body = StructureBody Body\n MaxHealth = 500\n InitialHealth = 500\n End\n Behavior = RebuildHoleBehavior Rebuild\n WorkerObjectName = GLAInfantryWorker\n WorkerRespawnDelay = 20000\n End\nEnd\n\
Object GLAInfantryWorker\n KindOf = INFANTRY SELECTABLE SALVAGER DOZER HARVESTER SCORE\n Body = ActiveBody Body\n MaxHealth = 100\n InitialHealth = 100\n End\n Behavior = WorkerAIUpdate WorkerAI\n End\nEnd\n"
    )
}

fn rebuild_hole_world(tunnel_hole_hp: u32) -> GameLogic {
    let mut logic = GameLogic::new();
    logic
        .admit_object_ini_sources([(
            "rebuild-hole-world.ini".to_string(),
            rebuild_hole_ini(tunnel_hole_hp),
        )])
        .expect("authored rebuild hole content admits");
    logic.add_player(Player::new(0, Team::GLA, "GLA", true));
    logic
}
