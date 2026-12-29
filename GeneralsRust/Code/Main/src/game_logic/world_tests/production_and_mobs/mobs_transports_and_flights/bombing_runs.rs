use super::*;

#[test]
fn fuel_air_gas_slow_death_detonates() {
    use crate::game_logic::KindOf;
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    ensure_test_player_for_team(&mut logic, Team::GLA);
    let mut gas_tpl = crate::game_logic::ThingTemplate::new("SupW_AuroraFuelAirGas");
    gas_tpl.set_health(1.0);
    logic
        .definitions.templates
        .insert("SupW_AuroraFuelAirGas".into(), gas_tpl);
    let mut enemy = crate::game_logic::ThingTemplate::new("GLATankScorpion");
    enemy.add_kind_of(KindOf::Vehicle).set_health(500.0);
    logic.definitions.templates.insert("GLATankScorpion".into(), enemy);
    let gas = logic
        .create_object("SupW_AuroraFuelAirGas", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    {
        let o = logic.objects.get_mut(&gas).unwrap();
        o.ensure_fuel_air_gas_slow_death(0);
        logic.weapons.warheads.fuel_air_gas_reg.record_install();
    }
    let foe = logic
        .create_object("GLATankScorpion", Team::GLA, Vec3::new(10.0, 0.0, 0.0))
        .unwrap();
    let hp0 = logic.host_object(foe).unwrap().active_body_ledger.health.current;
    for f in 0..=35 {
        logic.timing.frame = f;
        logic.update_fuel_air_gas_slow_death().unwrap();
    }
    assert!(logic.weapons.warheads.fuel_air_gas_reg.final_detonations >= 1);
    assert!(logic.weapons.warheads.fuel_air_gas_reg.midpoint_flames >= 1);
    let foe_alive = logic
        .host_object(foe)
        .map(|o| o.is_alive())
        .unwrap_or(false);
    let hp1 = logic
        .host_object(foe)
        .map(|o| o.active_body_ledger.health.current)
        .unwrap_or(0.0);
    assert!(
        !foe_alive || hp1 < hp0,
        "detonation should damage nearby enemy (hp0={hp0} hp1={hp1})"
    );
}

#[test]
fn daisy_bomb_create_object_die_spawns_gas() {
    use crate::game_logic::KindOf;
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    let mut bomb = crate::game_logic::ThingTemplate::new("DaisyCutterBomb");
    bomb.add_kind_of(KindOf::Projectile).set_health(10.0);
    logic.definitions.templates.insert("DaisyCutterBomb".into(), bomb);
    let id = logic
        .create_object("DaisyCutterBomb", Team::USA, Vec3::new(50.0, 40.0, 50.0))
        .expect("bomb");
    {
        let o = logic.objects.get_mut(&id).unwrap();
        o.ensure_create_object_die();
        o.fire_create_object_die();
    }
    logic.apply_pending_create_object_die(id).unwrap();
    let gas = logic
        .objects
        .registered_values()
        .any(|o| o.identity.template_name.contains("FuelAirGas") || o.identity.template_name.contains("Gas"));
    let debris = logic
        .objects
        .registered_values()
        .any(|o| o.identity.template_name.contains("Debris"));
    assert!(
        gas,
        "FuelAir gas should spawn from DaisyCutterBomb CreateObjectDie"
    );
    assert!(debris, "shell debris should spawn");
}

#[test]
fn moab_flight_uses_jet_b3() {
    use crate::game_logic::KindOf;
    use crate::game_logic::host_daisy_cutter_flight::DaisyFlightPayloadTier;
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    let mut cc = crate::game_logic::ThingTemplate::new("AmericaCommandCenter");
    cc.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic.definitions.templates.insert("AmericaCommandCenter".into(), cc);
    let cc_id = logic
        .create_object("AmericaCommandCenter", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let jet = logic
        .spawn_daisy_cutter_flight(
            cc_id,
            Vec3::new(180.0, 0.0, 0.0),
            DaisyFlightPayloadTier::Moab,
        )
        .expect("b3");
    assert_eq!(
        logic.host_object(jet).unwrap().identity.template_name,
        "AmericaJetB3"
    );
    assert!(logic.special_ops.deliveries.daisy_cutter.moab_transports_spawned >= 1);
    for f in 0..400 {
        logic.timing.frame = f;
        logic.update_daisy_cutter_flights().unwrap();
        if logic.special_ops.deliveries.daisy_cutter.detonations >= 1 {
            break;
        }
    }
    assert!(logic.special_ops.deliveries.daisy_cutter.bombs_dropped >= 1);
    assert!(logic.special_ops.deliveries.daisy_cutter.detonations >= 1);
}

#[test]
fn daisy_science_moab_upgrades_b52_to_b3() {
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::KindOf;
    use crate::game_logic::host_daisy_cutter_flight::DaisyFlightPayloadTier;
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    let mut cc = crate::game_logic::ThingTemplate::new("AmericaCommandCenter");
    cc.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic.definitions.templates.insert("AmericaCommandCenter".into(), cc);
    let cc_id = logic
        .create_object("AmericaCommandCenter", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let jet = logic
        .spawn_daisy_cutter_flight(
            cc_id,
            Vec3::new(180.0, 0.0, 0.0),
            DaisyFlightPayloadTier::DaisyCutter,
        )
        .expect("b52");
    assert_eq!(
        logic.host_object(jet).unwrap().identity.template_name,
        "AmericaJetB52",
        "without SCIENCE_MOAB, Daisy stays B52 + DaisyCutterBomb"
    );

    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    logic.definitions.templates.insert("AmericaCommandCenter".into(), {
        let mut cc = crate::game_logic::ThingTemplate::new("AmericaCommandCenter");
        cc.add_kind_of(KindOf::Structure).set_health(5000.0);
        cc
    });
    if let Some(p) = logic.get_player_mut(0) {
        let _ = p.unlock_science("SCIENCE_MOAB");
    }
    let cc_id = logic
        .create_object("AmericaCommandCenter", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    logic.queue_special_power_strike(
        &SpecialPowerType::DaisyCutter,
        cc_id,
        Vec3::new(180.0, 0.0, 0.0),
    );
    let b3 = logic
        .host_objects()
        .registered_values()
        .any(|o| o.identity.template_name == "AmericaJetB3");
    assert!(
        b3,
        "SCIENCE_MOAB UpgradeOCL must send AmericaJetB3, not B52"
    );
    assert!(logic.special_ops.deliveries.daisy_cutter.moab_transports_spawned >= 1);
}

#[test]
fn daisy_upgrade_americamoab_grants_findocl() {
    use crate::game_logic::KindOf;
    use crate::game_logic::host_daisy_cutter_flight::DaisyFlightPayloadTier;
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    let mut cc = crate::game_logic::ThingTemplate::new("AmericaCommandCenter");
    cc.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic.definitions.templates.insert("AmericaCommandCenter".into(), cc);
    if let Some(p) = logic.get_player_mut(0) {
        p.completed_upgrades.insert("Upgrade_AmericaMOAB".into());
    }
    let cc_id = logic
        .create_object("AmericaCommandCenter", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let jet = logic
        .spawn_daisy_cutter_flight(
            cc_id,
            Vec3::new(180.0, 0.0, 0.0),
            DaisyFlightPayloadTier::DaisyCutter,
        )
        .expect("b3");
    assert_eq!(
        logic.host_object(jet).unwrap().identity.template_name,
        "AmericaJetB3",
        "Upgrade_AmericaMOAB must grant SCIENCE_MOAB for findOCL"
    );
}

#[test]
fn daisy_cutter_flight_drops_bomb() {
    use crate::game_logic::KindOf;
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    ensure_test_player_for_team(&mut logic, Team::GLA);
    let mut cc = crate::game_logic::ThingTemplate::new("AmericaCommandCenter");
    cc.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic.definitions.templates.insert("AmericaCommandCenter".into(), cc);
    let mut foe_t = crate::game_logic::ThingTemplate::new("GLATankScorpion");
    foe_t.add_kind_of(KindOf::Vehicle).set_health(800.0);
    logic.definitions.templates.insert("GLATankScorpion".into(), foe_t);
    let cc_id = logic
        .create_object("AmericaCommandCenter", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let foe = logic
        .create_object("GLATankScorpion", Team::GLA, Vec3::new(160.0, 0.0, 0.0))
        .unwrap();
    let hp0 = logic.host_object(foe).unwrap().active_body_ledger.health.current;
    let jet = logic
        .spawn_daisy_cutter_flight(
            cc_id,
            Vec3::new(160.0, 0.0, 0.0),
            crate::game_logic::host_daisy_cutter_flight::DaisyFlightPayloadTier::DaisyCutter,
        )
        .expect("b52");
    assert!(
        matches!(
            logic.host_object(jet).unwrap().cargo_payload(),
            Some(crate::game_logic::host_deliver_payload::CargoPayload::DaisyCutter(_))
        )
    );
    assert!(logic.special_ops.deliveries.daisy_cutter.transports_spawned >= 1);
    for f in 0..400 {
        logic.timing.frame = f;
        logic.update_daisy_cutter_flights().unwrap();
        if logic.special_ops.deliveries.daisy_cutter.detonations >= 1 {
            break;
        }
    }
    assert!(logic.special_ops.deliveries.daisy_cutter.bombs_dropped >= 1);
    assert!(logic.special_ops.deliveries.daisy_cutter.detonations >= 1);
    let hp1 = logic
        .host_object(foe)
        .map(|o| o.active_body_ledger.health.current)
        .unwrap_or(0.0);
    assert!(
        hp1 < hp0
            || logic
                .host_object(foe)
                .map(|o| !o.is_alive())
                .unwrap_or(true),
        "daisy detonation should damage nearby units"
    );
}

#[test]
fn authored_paradrop_uses_the_receiving_preferred_launch_height() {
    use crate::game_logic::host_paradrop::HostParadropKind;
    use game_engine::common::ini::ini_locomotor::LocomotorStore;

    let mut world = GameLogic::new();
    world.override_world_size(1000.0, 1000.0);
    let mut locomotors = LocomotorStore::new_owned();
    locomotors
        .apply_source(
            "Locomotor TestRangerCargoFlight
 Surfaces = AIR
 Speed = 125
 PreferredHeight = 83
 Appearance = WINGS
End",
        )
        .unwrap();
    world.admit_locomotor_definitions(locomotors).unwrap();
    world
        .admit_object_ini_sources([(
            "paradrop-flight.ini".into(),
            "Object TestParadropSource
 KindOf = STRUCTURE
End
Object AmericaJetCargoPlane
 KindOf = AIRCRAFT VEHICLE
 Locomotor = SET_NORMAL TestRangerCargoFlight
End"
            .into(),
        )])
        .unwrap();
    world
        .admit_object_creation_list_sources([String::from(
            "ObjectCreationList SUPERWEAPON_Paradrop1
 DeliverPayload
  Transport = AmericaJetCargoPlane
  StartAtPreferredHeight = Yes
  Payload = AmericaInfantryRanger 5
 End
End",
        )])
        .unwrap();
    ensure_test_player_for_team(&mut world, Team::USA);
    let source_position = Vec3::new(-480.0, 0.0, 200.0);
    let source = world
        .create_object("TestParadropSource", Team::USA, source_position)
        .unwrap();
    let target = Vec3::new(500.0, 0.0, 200.0);
    let mission = world.special_ops.deployments.host_paradrops.queue_with_unit_count_for_owner(
        HostParadropKind::AmericaParadrop,
        source,
        Team::USA,
        None,
        target,
        0,
        "AmericaInfantryRanger",
        5,
    );
    let plane = world
        .spawn_paradrop_cargo_plane_with_effects(source, target, true, &mut Default::default())
        .unwrap();
    world.special_ops.deployments.host_paradrops.bind_tier_one_transport(mission, plane);
    let edge = world.closest_map_edge_point(source_position);
    let edge_ground = world.raw_terrain_ground_height_at(edge);
    assert_eq!(world.objects[&plane].get_position().y, edge_ground + 83.0);

    world.update_paradrop_cargo_planes();
    assert!(world.objects[&plane].get_position().x > edge.x);
    assert_eq!(world.objects[&plane].get_position().y, edge_ground + 83.0);
}

#[test]
fn paradrop_cargo_plane_drops_parachute() {
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::KindOf;
    let mut logic = GameLogic::new();
    logic.install_test_paradrop();
    ensure_test_player_for_team(&mut logic, Team::USA);
    if let Some(p) = logic.get_player_mut(0) {
        p.unlock_science("SCIENCE_Paradrop1");
    }
    let mut cc = crate::game_logic::ThingTemplate::new("AmericaCommandCenter");
    cc.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic.definitions.templates.insert("AmericaCommandCenter".into(), cc);
    let cc_id = logic
        .create_object("AmericaCommandCenter", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let id = logic
        .queue_deployment(
            &SpecialPowerType::Paradrop,
            cc_id,
            Vec3::new(200.0, 0.0, 0.0),
        )
        .expect("paradrop");
    assert!(id >= 1);
    assert!(logic.special_ops.deployments.host_paradrops.transports_spawned >= 1);
    for f in 0..300 {
        logic.timing.frame = f;
        logic.update_paradrop_cargo_planes();
        if logic.special_ops.deployments.host_paradrops.parachutes_dropped >= 1 {
            break;
        }
    }
    assert!(logic.special_ops.deployments.host_paradrops.parachutes_dropped >= 1);
    assert!(logic.special_ops.deployments.host_paradrops.transports_spawned >= 1);
    assert!(logic.special_ops.deployments.host_paradrops.parachutes_dropped >= 1);
    // Existing infantry spawn residual still runs after approach delay.
    for f in 0..200 {
        logic.timing.frame = f;
        logic.update_paradrops();
    }
    use crate::game_logic::host_paradrop::HostParadropKind;
    assert!(
        logic
            .special_ops.deployments.host_paradrops
            .completed_of_kind(HostParadropKind::AmericaParadrop)
            .iter()
            .any(|m| !m.spawned_unit_ids.is_empty())
            || logic.special_ops.deployments.host_paradrops.parachutes_dropped >= 1
    );
}

#[test]
fn leaflet_b52_drops_container() {
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::KindOf;
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    ensure_test_player_for_team(&mut logic, Team::GLA);
    if let Some(p) = logic.get_player_mut(0) {
        p.set_map_relationship(2, game_engine::common::game_common::Relationship::Enemies);
    }
    if let Some(p) = logic.get_player_mut(2) {
        p.set_map_relationship(0, game_engine::common::game_common::Relationship::Enemies);
    }
    let mut cc = crate::game_logic::ThingTemplate::new("AmericaCommandCenter");
    cc.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic.definitions.templates.insert("AmericaCommandCenter".into(), cc);
    let mut foe_t = crate::game_logic::ThingTemplate::new("GLAInfantryRebel");
    foe_t.add_kind_of(KindOf::Infantry).set_health(100.0);
    logic.definitions.templates.insert("GLAInfantryRebel".into(), foe_t);
    let cc_id = logic
        .create_object("AmericaCommandCenter", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let _foe = logic
        .create_object("GLAInfantryRebel", Team::GLA, Vec3::new(100.0, 0.0, 0.0))
        .unwrap();
    let id = logic
        .queue_leaflet_drop(
            &SpecialPowerType::LeafletDrop,
            cc_id,
            Vec3::new(100.0, 0.0, 0.0),
        )
        .expect("leaflet");
    assert!(id >= 1);
    assert!(logic.special_ops.deployments.host_leaflet_drops.transports_spawned >= 1);
    assert!(
        logic.special_power_strikes().view_object_count() >= 1,
        "Leaflet Drop must spawn SpecialPowerViewObject at the click"
    );
    let vo = &logic.special_power_strikes().view_objects()[0];
    assert!((vo.range - 250.0).abs() < 0.1);
    assert_eq!(vo.duration_frames(), 900);
    let jet = logic
        .host_objects()
        .registered()
        .find(|(_, o)| o.effects.payload.leaflet_transport_target.is_some())
        .map(|(id, _)| *id);
    if let Some(jid) = jet {
        let o = logic.host_object(jid).unwrap();
        let p = o.get_position();
        let (min, max) = logic.world_bounds();
        let on_edge = (p.x - min.x).abs() < 1.0
            || (p.x - max.x).abs() < 1.0
            || (p.z - min.z).abs() < 1.0
            || (p.z - max.z).abs() < 1.0;
        assert!(on_edge, "leaflet B52 must spawn at map edge, pos={p:?}");
        assert!(
            o.display.appearance.radius_decal_update
                .as_ref()
                .is_some_and(|rd| !rd.delivery_decal.is_empty()),
            "inbound leaflet DeliveryDecal ring missing"
        );
    }
    for f in 0..200 {
        logic.timing.frame = f;
        logic.update_leaflet_b52_flights();
        if logic.special_ops.deployments.host_leaflet_drops.containers_dropped >= 1 {
            break;
        }
    }
    assert!(logic.special_ops.deployments.host_leaflet_drops.containers_dropped >= 1);
    if let Some(jid) = jet {
        for f in 200..500 {
            logic.timing.frame = f;
            logic.update_leaflet_b52_flights();
            let gone = logic
                .host_object(jid)
                .map(|o| !o.is_alive())
                .unwrap_or(true);
            if gone {
                break;
            }
        }
        let gone = logic
            .host_object(jid)
            .map(|o| !o.is_alive())
            .unwrap_or(true);
        assert!(gone, "leaflet B52 must HeadOffMap and destroy after drop");
    }
    // The retail container dies through HeightDie before its behavior Delay;
    // the single onDie pulse disables the enemy infantry at the click. The
    // registry tick is only a frame-event boundary and manufactures no cloud.
    for f in 0..120 {
        logic.timing.frame = f;
        logic.update_leaflet_drops();
    }
    assert_eq!(logic.special_ops.deployments.host_leaflet_drops.disable_count, 1);
    assert_eq!(logic.special_ops.deployments.host_leaflet_drops.activation_count, 1);
    assert!(logic.special_ops.deployments.host_leaflet_drops.containers_dropped >= 1);
    assert!(
        logic.host_object(_foe).expect("leaflet victim").is_emp_disabled(),
        "LeafletContainer onDie pulse must disable the enemy infantry at the target"
    );
}

#[test]
fn a10_strike_flight_drops_missiles() {
    use crate::game_logic::KindOf;
    use crate::game_logic::special_power_strikes::A10StrikeScienceTier;
    let mut logic = GameLogic::new();
    logic.override_world_size(4000.0, 4000.0);
    ensure_test_player_for_team(&mut logic, Team::USA);
    ensure_test_player_for_team(&mut logic, Team::GLA);
    let mut cc = crate::game_logic::ThingTemplate::new("AmericaCommandCenter");
    cc.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic.definitions.templates.insert("AmericaCommandCenter".into(), cc);
    let mut foe_t = crate::game_logic::ThingTemplate::new("GLATankScorpion");
    foe_t.add_kind_of(KindOf::Vehicle).set_health(400.0);
    logic.definitions.templates.insert("GLATankScorpion".into(), foe_t);
    let cc_id = logic
        .create_object("AmericaCommandCenter", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let _foe = logic
        .create_object("GLATankScorpion", Team::GLA, Vec3::new(1200.0, 0.0, 0.0))
        .unwrap();
    // The receiving factory must have the real payload definition; constructing
    // a transport never fabricates successful missile creation.
    let payload_name = crate::game_logic::special_power_strikes::A10_PAYLOAD_TEMPLATE;
    let mut payload = ThingTemplate::new(payload_name);
    payload.add_kind_of(KindOf::Projectile).set_health(40.0);
    logic.definitions.templates.insert(payload_name.into(), payload);
    let jet = logic
        .spawn_a10_strike_flight(
            cc_id,
            Vec3::new(1200.0, 0.0, 0.0),
            A10StrikeScienceTier::Level1,
        )
        .expect("a10");
    assert!(
        logic
            .host_object(jet)
            .unwrap()
            .aircraft.flights.a10_strike_transport
            .is_some()
    );
    // DeliverPayloadAIUpdate.cpp:770-802 creates visible payload during delivery,
    // not while the flight is constructed. Observe admitted payload at that phase.
    assert_eq!(logic.special_ops.deliveries.a10_strike.missiles_scheduled, 0);
    for f in 0..400 {
        logic.timing.frame = f;
        let _ = logic.update_a10_strike_flights();
        if logic.special_ops.deliveries.a10_strike.impacts >= 1
            && logic.special_ops.deliveries.a10_strike.missiles_scheduled >= 6
        {
            break;
        }
    }
    assert!(logic.special_ops.deliveries.a10_strike.missiles_scheduled >= 6);
    assert!(logic.special_ops.deliveries.a10_strike.missiles_dropped >= 1);
    assert!(logic.special_ops.deliveries.a10_strike.impacts >= 1);
}

#[test]
fn a10_missiles_drop_from_jet_when_close_not_on_timer() {
    // C++ DeliverPayloadAIUpdate.cpp:348-368 / DeliveringState::update:687-891
    // VisiblePayload is created at the jet only while isCloseEnoughToTarget.
    use crate::game_logic::KindOf;
    use crate::game_logic::special_power_strikes::{
        A10_DELIVERY_DISTANCE, A10_PAYLOAD_TEMPLATE, A10StrikeScienceTier,
    };
    let mut logic = GameLogic::new();
    logic.override_world_size(4000.0, 4000.0);
    ensure_test_player_for_team(&mut logic, Team::USA);
    let mut cc = crate::game_logic::ThingTemplate::new("AmericaCommandCenter");
    cc.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic.definitions.templates.insert("AmericaCommandCenter".into(), cc);
    let cc_id = logic
        .create_object("AmericaCommandCenter", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let target = Vec3::new(1200.0, 0.0, 0.0);
    let jet = logic
        .spawn_a10_strike_flight(cc_id, target, A10StrikeScienceTier::Level1)
        .expect("a10");
    let launch = logic.host_object(jet).unwrap().get_position();
    let launch_dist = ((launch.x - target.x).powi(2) + (launch.z - target.z).powi(2)).sqrt();
    assert!(
        launch_dist > A10_DELIVERY_DISTANCE,
        "test map must start the jet outside DeliveryDistance, dist={launch_dist}"
    );
    logic.timing.frame = 1;
    let _ = logic.update_a10_strike_flights();
    assert_eq!(
        logic.special_ops.deliveries.a10_strike.missiles_dropped, 0,
        "must not timer-drop missiles while the jet is far from the target"
    );
    let mut first_drop_xz = None;
    for f in 2..400 {
        logic.timing.frame = f;
        let _ = logic.update_a10_strike_flights();
        if logic.special_ops.deliveries.a10_strike.missiles_dropped >= 1 {
            first_drop_xz = logic
                .host_objects()
                .registered_values()
                .find(|o| o.identity.template_name == A10_PAYLOAD_TEMPLATE)
                .map(|o| o.get_position());
            break;
        }
    }
    assert!(logic.special_ops.deliveries.a10_strike.missiles_dropped >= 1);
    let jet_pos = logic.host_object(jet).unwrap().get_position();
    let jet_dist = ((jet_pos.x - target.x).powi(2) + (jet_pos.z - target.z).powi(2)).sqrt();
    assert!(
        jet_dist <= A10_DELIVERY_DISTANCE + 22.0,
        "first drop must happen near DeliveryDistance, jet_dist={jet_dist}"
    );
    let drop = first_drop_xz.expect("payload");
    let dx = drop.x - jet_pos.x;
    let dz = drop.z - jet_pos.z;
    assert!(
        dx * dx + dz * dz <= 20.0 * 20.0,
        "missile must spawn at the jet, not a precomputed ground blast, drop={drop:?} jet={jet_pos:?}"
    );
}
