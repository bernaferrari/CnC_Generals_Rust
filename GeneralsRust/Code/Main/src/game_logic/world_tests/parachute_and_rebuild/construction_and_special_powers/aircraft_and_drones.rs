use super::*;

#[test]
fn airfield_dock_reloads_countermeasures() {
    use generals_sim::combat::countermeasures::{
        FULL_LOAD_COUNTERMEASURES, aircraft_has_countermeasures_upgrade,
    };
    use crate::game_logic::host_upgrades::UPGRADE_AMERICA_COUNTERMEASURES;
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);

    let mut af = ThingTemplate::new("AmericaAirfield");
    af.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSAirfield)
        .set_health(5000.0);
    // Retail AmericaAirfield authors ParkingPlace (NumRows/NumCols/HasRunways):
    // C++ ParkingPlaceBehaviorModuleData. FSAirfield KindOf alone admits no
    // aircraft stalls (thing.rs ParkingPlaceMetadata contract).
    af.docking.parking_place = Some(crate::game_logic::ParkingPlaceMetadata {
        num_rows: 1,
        num_cols: 4,
        approach_height: 60.0,
        landing_deck_height_offset: 0.0,
        has_runways: true,
        park_in_hangars: false,
        heal_amount_per_second: 0.0,
    });
    logic.definitions.templates.insert("AmericaAirfield".into(), af);

    let mut raptor = ThingTemplate::new("AmericaJetRaptor");
    raptor.add_kind_of(KindOf::Aircraft).set_health(160.0);
    logic.definitions.templates.insert("AmericaJetRaptor".into(), raptor);

    let af_id = logic
        .create_object("AmericaAirfield", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("af");
    // Ensure constructed residual for dock.
    if let Some(o) = logic.host_object_mut(af_id) {
        o.set_status_under_construction(false);
        o.work.construction.percent = 1.0;
    }

    let air = logic
        .create_object(
            "AmericaJetRaptor",
            Team::USA,
            glam::Vec3::new(5.0, 0.0, 0.0),
        )
        .expect("raptor");
    {
        let ai_entry_frame = logic.timing.frame;
        let (o, fixture_partition_o) = logic.host_object_and_partition_mut(air).unwrap();
        o.apply_upgrade_tag(UPGRADE_AMERICA_COUNTERMEASURES);
        o.set_ai_state(
            AIState::Docked,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        o.set_contained_by_with_partition_owner(Some(af_id), true, fixture_partition_o);
        assert!(aircraft_has_countermeasures_upgrade(&o.armament.upgrades.applied_upgrades));
    }
    // Exhaust flares.
    {
        let st = logic.special_ops.countermeasures.ensure(air);
        st.available = 0;
        st.volleys_fired = 5;
    }
    assert_eq!(logic.special_ops.countermeasures.get(air).map(|s| s.available), Some(0));

    let _ = logic.tick_airfield_parking_heal();
    assert!(
        logic.special_ops.countermeasures.total_reloads() > 0,
        "airfield dock must reload CM residual"
    );
    assert_eq!(
        logic.special_ops.countermeasures.get(air).map(|s| s.available),
        Some(FULL_LOAD_COUNTERMEASURES)
    );
}

#[test]
fn countermeasures_diverts_projectile_direct_hits() {
    use generals_sim::combat::countermeasures::{
        EVASION_RATE, FULL_LOAD_COUNTERMEASURES, try_divert_missile,
    };
    use crate::game_logic::host_upgrades::UPGRADE_AMERICA_COUNTERMEASURES;
    use crate::game_logic::{KindOf, Team, ThingTemplate, Weapon};
    assert!((EVASION_RATE - 0.30).abs() < 1e-6);
    assert_eq!(FULL_LOAD_COUNTERMEASURES, 20);

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    ensure_test_player_for_team(&mut logic, Team::GLA);

    let mut raptor = ThingTemplate::new("AmericaJetRaptor");
    raptor.add_kind_of(KindOf::Aircraft).set_health(160.0);
    logic.definitions.templates.insert("AmericaJetRaptor".into(), raptor);
    let mut buggy = ThingTemplate::new("GLAVehicleRocketBuggy");
    buggy.add_kind_of(KindOf::Vehicle).set_health(100.0);
    logic
        .definitions.templates
        .insert("GLAVehicleRocketBuggy".into(), buggy);

    let air = logic
        .create_object(
            "AmericaJetRaptor",
            Team::USA,
            glam::Vec3::new(0.0, 20.0, 0.0),
        )
        .expect("raptor");
    {
        let (o, fixture_partition_o) = logic.host_object_and_partition_mut(air).unwrap();
        o.set_position_with_partition_owner(
            glam::Vec3::new(0.0, 20.0, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_o,
        );
        o.status.airborne_target = true;
        o.apply_upgrade_tag(UPGRADE_AMERICA_COUNTERMEASURES);
        assert!(o.has_upgrade_tag(UPGRADE_AMERICA_COUNTERMEASURES));
    }
    let shooter = logic
        .create_object(
            "GLAVehicleRocketBuggy",
            Team::GLA,
            glam::Vec3::new(100.0, 0.0, 0.0),
        )
        .expect("buggy");

    // Unit residual: pure diversion rolls (registry path).
    let mut any = false;
    for f in 0..100u32 {
        if try_divert_missile(
            &mut logic.special_ops.countermeasures,
            air,
            ObjectId(500 + f),
            f,
            true,
            &logic.timing.logic_random,
        ) {
            any = true;
        }
    }
    assert!(any, "registry diversion residual");
    assert!(logic.special_ops.countermeasures.total_diverts() > 0);

    // Negative integration regression: a directly constructed hitscan projectile
    // is not a WeaponTemplate projectile launch. C++ Weapon.cpp:1144-1155 reports
    // only inside the projectile-template branch; projectile update must not
    // rediscover or report it later.
    logic.special_ops.countermeasures.clear();
    let weapon = Weapon {
        damage: 5.0,
        splash_radius: 0.0,
        ..Weapon::default()
    };
    let air_pos = glam::Vec3::new(0.0, 20.0, 0.0);
    let hp0 = logic.host_object(air).unwrap().active_body_ledger.health.current;
    for i in 0..60u32 {
        let pid = logic.weapons.combat_system.fire_projectile_ex(
            glam::Vec3::new(100.0, 20.0, 0.0),
            air_pos,
            &weapon,
            shooter,
            Some(air),
            f32::INFINITY, // hitscan residual
            false,
        );
        if let Some(p) = logic.weapons.combat_system.projectile_mut(pid) {
            p.position = air_pos;
            p.target_position = air_pos;
            p.target_id = Some(air);
            p.explosion_radius = 0.0;
            p.damage = 5.0;
            p.max_lifetime = 10.0;
            p.is_small_missile = true;
        }
        let _ = logic.weapons.combat_system.update_projectiles_with_countermeasures(
            1.0 / 30.0,
            &mut logic.objects,
            Some(&mut logic.special_ops.countermeasures),
            1000 + i,
            &mut logic.feedback.health_events,
            &mut logic.events.ownership_events,
        );
    }
    assert_eq!(
        logic.special_ops.countermeasures.total_reports(),
        0,
        "Direct-path hitscan damage must not synthesize a launch report"
    );
    let hp1 = logic
        .host_object(air)
        .map(|o| o.active_body_ledger.health.current)
        .unwrap_or(0.0);
    assert!(hp1 <= hp0);
    let _ = hp0;
    let _ = hp1;
    let _ = shooter;
}

#[test]
fn spy_drone_dynamic_shroud_grow_pulse() {
    use crate::game_logic::host_spy_drone::{
        SPY_DRONE_GROW_UPDATES_TO_FINAL, SPY_DRONE_REQUIRED_SCIENCE, SPY_DRONE_TEMPLATE,
        SPY_DRONE_VISION_RANGE, spy_drone_scan_radius_after_updates,
    };
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    if let Some(p) = logic.get_player_mut(0) {
        p.unlock_science(SPY_DRONE_REQUIRED_SCIENCE);
    }
    assert!(logic.activate_spy_drone(0, Team::USA, Vec3::new(200.0, 0.0, 200.0), None,));
    let act = logic.spy_drones().last().expect("activation");
    assert!(act.growing || act.grow_index > 0);
    assert!(act.radius + 0.01 < SPY_DRONE_VISION_RANGE || act.grow_index > 0);
    // Drive grow to final.
    for _ in 0..SPY_DRONE_GROW_UPDATES_TO_FINAL + 2 {
        logic.update_spy_drone_grow();
    }
    let act = logic.spy_drones().last().expect("activation");
    assert!(!act.growing, "grow pulse must complete");
    assert!((act.radius - SPY_DRONE_VISION_RANGE).abs() < 0.01);
    assert!(
        (spy_drone_scan_radius_after_updates(SPY_DRONE_GROW_UPDATES_TO_FINAL)
            - SPY_DRONE_VISION_RANGE)
            .abs()
            < 0.01
    );
    assert!(
        logic
            .host_objects()
            .registered_values()
            .any(|o| o.identity.template_name == SPY_DRONE_TEMPLATE)
    );
}

#[test]
fn spy_drone_special_power_spawns_vehicle() {
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::host_spy_drone::{
        SPY_DRONE_REQUIRED_SCIENCE, SPY_DRONE_TEMPLATE,
    };
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    let mut cc = ThingTemplate::new("AmericaCommandCenter");
    cc.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::CommandCenter)
        .set_health(5000.0);
    // Retail AmericaCommandCenter authors a SpyDrone SpecialPowerModule
    // (RequiredScience SCIENCE_SpyDrone, SharedNSync) — C++ SpecialPowerModule
    // dispatch is per-module (SpecialPower.cpp / Player::doFindSpecialPowerSourceObject).
    cc.powers.special_power_modules.push(sw_module_fixture(
        "ModuleTag_SpyDroneSpecialPower",
        "SpecialSpyDrone",
        SpecialPowerType::SpyDrone,
        30_000,
        Some(SPY_DRONE_REQUIRED_SCIENCE),
        true,
    ));
    logic.definitions.templates.insert("AmericaCommandCenter".into(), cc);
    let cc1 = logic
        .create_object(
            "AmericaCommandCenter",
            Team::USA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("cc");
    // Science gate.
    assert!(!logic.is_special_power_ready_for(cc1, &SpecialPowerType::SpyDrone));
    if let Some(p) = logic.get_player_mut_by_team(Team::USA) {
        p.unlock_science(SPY_DRONE_REQUIRED_SCIENCE);
    }
    assert!(logic.is_special_power_ready_for(cc1, &SpecialPowerType::SpyDrone));
    let before = logic.host_objects().registered_len();
    assert!(logic.activate_spy_drone(0, Team::USA, glam::Vec3::new(50.0, 0.0, 50.0), Some(cc1),));
    assert!(logic.host_objects().registered_len() > before);
    let drone = logic
        .host_objects()
        .registered_values()
        .find(|o| o.identity.template_name == SPY_DRONE_TEMPLATE)
        .expect("drone spawned");
    assert!(drone.is_alive());
    assert_eq!(drone.team, Team::USA);
    // Consume shared timer.
    assert!(logic.consume_special_power_charge_for(cc1, &SpecialPowerType::SpyDrone));
    assert!(!logic.is_special_power_ready_for(cc1, &SpecialPowerType::SpyDrone));
}
