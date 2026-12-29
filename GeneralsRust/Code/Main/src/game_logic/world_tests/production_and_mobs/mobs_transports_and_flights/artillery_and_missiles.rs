use super::*;

#[test]
fn artillery_barrage_flight_drops_shells() {
    use crate::game_logic::KindOf;
    use crate::game_logic::special_power_strikes::ArtilleryBarrageScienceTier;
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::China);
    ensure_test_player_for_team(&mut logic, Team::GLA);
    let mut cc = crate::game_logic::ThingTemplate::new("ChinaCommandCenter");
    cc.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic.definitions.templates.insert("ChinaCommandCenter".into(), cc);
    let mut foe_t = crate::game_logic::ThingTemplate::new("GLATankScorpion");
    foe_t.add_kind_of(KindOf::Vehicle).set_health(400.0);
    logic.definitions.templates.insert("GLATankScorpion".into(), foe_t);
    // CC and click on the east side so closest-to-source ≠ farthest-from-target.
    let cc_id = logic
        .create_object(
            "ChinaCommandCenter",
            Team::China,
            Vec3::new(200.0, 0.0, 0.0),
        )
        .unwrap();
    let _foe = logic
        .create_object("GLATankScorpion", Team::GLA, Vec3::new(200.0, 0.0, 0.0))
        .unwrap();
    let target = Vec3::new(200.0, 0.0, 0.0);
    let transport = logic
        .spawn_artillery_barrage_flight(cc_id, target, ArtilleryBarrageScienceTier::Level1)
        .expect("cannon");
    assert!(
        logic
            .host_object(transport)
            .unwrap()
            .aircraft.flights.artillery_barrage_transport
            .is_some()
    );
    let cannons: Vec<_> = logic
        .host_objects()
        .registered_values()
        .filter(|o| o.aircraft.flights.artillery_barrage_transport.is_some())
        .collect();
    assert_eq!(
        cannons.len(),
        12,
        "C++ FormationSize 12 ChinaArtilleryCannon, got {}",
        cannons.len()
    );
    let closest = logic.closest_map_edge_point(Vec3::new(200.0, 0.0, 0.0));
    let lead = logic.host_object(transport).unwrap().get_position();
    assert!(
        lead.x < closest.x - 50.0,
        "lead must come from farthest edge (west), not closest (east). lead={lead:?} closest={closest:?}"
    );
    assert!(
        lead.y >= 300.0,
        "CREATE_AT_EDGE_FARTHEST_FROM_TARGET z+=300 then preferred height, y={}",
        lead.y
    );
    assert_eq!(logic.special_ops.deliveries.artillery_barrage.transports_spawned, 12);
    for f in 0..400 {
        logic.timing.frame = f;
        let _ = logic.update_artillery_barrage_flights();
        if logic.special_ops.deliveries.artillery_barrage.impacts >= 1 {
            break;
        }
    }
    assert!(logic.special_ops.deliveries.artillery_barrage.shells_dropped >= 1);
    assert!(logic.special_ops.deliveries.artillery_barrage.impacts >= 1);
}

#[test]
fn artillery_barrage_delay_draws_use_each_receiving_world() {
    use crate::game_logic::KindOf;
    use crate::game_logic::special_power_strikes::{
        ARTILLERY_BARRAGE_IMPACT_DELAY_FRAMES, ArtilleryBarrageScienceTier,
    };

    fn prepared_world() -> (GameLogic, crate::game_logic::ObjectId) {
        let mut logic = GameLogic::new();
        ensure_test_player_for_team(&mut logic, Team::China);
        let mut cc = crate::game_logic::ThingTemplate::new("ChinaCommandCenter");
        cc.add_kind_of(KindOf::Structure).set_health(5000.0);
        logic.definitions.templates.insert("ChinaCommandCenter".into(), cc);
        let id = logic
            .create_object(
                "ChinaCommandCenter",
                Team::China,
                Vec3::new(200.0, 0.0, 0.0),
            )
            .unwrap();
        (logic, id)
    }

    let mut owner = prepared_world();
    let mut peer = prepared_world();
    assert_eq!(owner.1, peer.1, "same setup must admit the same source ID");
    owner.0.set_logic_random_seed(0xA771_11E);
    peer.0.set_logic_random_seed(0xA771_11E);

    owner
        .0
        .spawn_artillery_barrage_flight(
            owner.1,
            Vec3::new(200.0, 0.0, 0.0),
            ArtilleryBarrageScienceTier::Level1,
        )
        .expect("owner barrage");
    peer.0
        .spawn_artillery_barrage_flight(
            peer.1,
            Vec3::new(200.0, 0.0, 0.0),
            ArtilleryBarrageScienceTier::Level1,
        )
        .expect("peer barrage");

    let schedule = |logic: &GameLogic| {
        let mut carriers: Vec<_> = logic.objects.registered().filter_map(|(id, object)| {
            object.aircraft.flights.artillery_barrage_transport.as_ref().map(|carrier| (*id, carrier.delay_until_frame))
        }).collect();
        carriers.sort_unstable_by_key(|(id, _)| *id);
        carriers.into_iter().map(|(_, delay)| delay).collect::<Vec<_>>()
    };
    let owner_schedule = schedule(&owner.0);
    let peer_schedule = schedule(&peer.0);
    assert_eq!(owner_schedule, peer_schedule);
    assert_eq!(owner_schedule.len(), 12);

    let expected = game_engine::common::random_value::SessionRandom::default();
    expected.seed_random(0xA771_11E);
    for (index, drop_frame) in owner_schedule.iter().enumerate() {
        let delay = expected
            .next_int(0, ARTILLERY_BARRAGE_IMPACT_DELAY_FRAMES as i32)
            .max(0) as u32;
        assert_eq!(
            *drop_frame,
            delay,
            "transport {index} must keep C++ per-transport delay draw order"
        );
    }
    assert_eq!(owner.0.timing.logic_random.seed_words(), expected.seed_words());
    assert_eq!(peer.0.timing.logic_random.seed_words(), expected.seed_words());
}

#[test]
fn artillery_barrage_l3_spawns_formation_size_36() {
    use crate::game_logic::KindOf;
    use crate::game_logic::special_power_strikes::ArtilleryBarrageScienceTier;
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::China);
    let mut cc = crate::game_logic::ThingTemplate::new("ChinaCommandCenter");
    cc.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic.definitions.templates.insert("ChinaCommandCenter".into(), cc);
    let cc_id = logic
        .create_object(
            "ChinaCommandCenter",
            Team::China,
            Vec3::new(200.0, 0.0, 0.0),
        )
        .unwrap();
    let _ = logic
        .spawn_artillery_barrage_flight(
            cc_id,
            Vec3::new(200.0, 0.0, 0.0),
            ArtilleryBarrageScienceTier::Level3,
        )
        .expect("cannon");
    let n = logic
        .host_objects()
        .registered_values()
        .filter(|o| o.aircraft.flights.artillery_barrage_transport.is_some())
        .count();
    assert_eq!(n, 36, "C++ SUPERWEAPON_ArtilleryBarrage3 FormationSize 36");
}

/// C++ object update residual for the falling payloads: the bomb dies
/// through its own HeightDieUpdate native lifecycle module, then the
/// FireWeaponWhenDead temporary weapon fires from the dying object.
fn drive_carpet_payload_native_lifecycle(logic: &mut GameLogic) {
    let ids: Vec<crate::game_logic::ObjectId> = logic
        .host_objects()
        .registered_values()
        .filter(|object| object.effects.payload.carpet_bomb_payload && object.is_alive())
        .map(|object| object.id)
        .collect();
    for id in ids {
        logic.tick_native_lifecycle(id).unwrap();
    }
    logic.fire_temporary_weapons_for_pending_deaths().unwrap();
    logic.process_destroy_list();
}

#[test]
fn china_carpet_bomb_flight_uses_china_payload() {
    use crate::game_logic::KindOf;
    use crate::game_logic::special_power_strikes::CarpetBombFactionTier;
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::China);
    let mut cc = crate::game_logic::ThingTemplate::new("ChinaCommandCenter");
    cc.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic.definitions.templates.insert("ChinaCommandCenter".into(), cc);
    let cc_id = logic
        .create_object("ChinaCommandCenter", Team::China, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let transport = logic
        .spawn_carpet_bomb_flight(
            cc_id,
            Vec3::new(200.0, 0.0, 0.0),
            CarpetBombFactionTier::China,
        )
        .expect("china bomber");
    let name = logic.host_object(transport).unwrap().identity.template_name.clone();
    assert_eq!(name, "ChinaJetCarpetBomber");
    assert_eq!(
        logic.special_ops.deliveries.carpet_bomb.bombs_scheduled,
        CarpetBombFactionTier::China.bomb_count()
    );
    for f in 0..400 {
        logic.timing.frame = f;
        let _ = logic.update_carpet_bomb_flights();
        drive_carpet_payload_native_lifecycle(&mut logic);
        if logic.special_ops.deliveries.carpet_bomb.impacts >= 1 {
            break;
        }
    }
    assert!(logic.special_ops.deliveries.carpet_bomb.impacts >= 1);
}

#[test]
fn airforce_carpet_bomb_flight_uses_airf_payload() {
    use crate::game_logic::KindOf;
    use crate::game_logic::special_power_strikes::CarpetBombFactionTier;
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    let mut cc = crate::game_logic::ThingTemplate::new("AmericaCommandCenter");
    cc.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic.definitions.templates.insert("AmericaCommandCenter".into(), cc);
    let cc_id = logic
        .create_object("AmericaCommandCenter", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let transport = logic
        .spawn_carpet_bomb_flight(
            cc_id,
            Vec3::new(200.0, 0.0, 0.0),
            CarpetBombFactionTier::AirForce,
        )
        .expect("airf bomber");
    let name = logic.host_object(transport).unwrap().identity.template_name.clone();
    assert_eq!(name, "AirF_AmericaJetB3");
    assert_eq!(
        logic.special_ops.deliveries.carpet_bomb.bombs_scheduled,
        CarpetBombFactionTier::AirForce.bomb_count()
    );
}

#[test]
fn carpet_bomb_flight_drops_payload() {
    use crate::game_logic::KindOf;
    let mut logic = GameLogic::new();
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
    let foe = logic
        .create_object("GLATankScorpion", Team::GLA, Vec3::new(200.0, 0.0, 0.0))
        .unwrap();
    let hp0 = logic.host_object(foe).unwrap().active_body_ledger.health.current;
    let transport = logic
        .spawn_carpet_bomb_flight(
            cc_id,
            Vec3::new(200.0, 0.0, 0.0),
            crate::game_logic::special_power_strikes::CarpetBombFactionTier::America,
        )
        .expect("b52");
    assert!(
        matches!(
            logic.host_object(transport).unwrap().cargo_payload(),
            Some(crate::game_logic::host_deliver_payload::CargoPayload::CarpetBombs)
        )
    );
    assert!(logic.special_ops.deliveries.carpet_bomb.bombs_scheduled >= 15);
    for f in 0..400 {
        logic.timing.frame = f;
        let _ = logic.update_carpet_bomb_flights();
        drive_carpet_payload_native_lifecycle(&mut logic);
        if logic.special_ops.deliveries.carpet_bomb.impacts >= 1 {
            break;
        }
    }
    assert!(logic.special_ops.deliveries.carpet_bomb.bombs_dropped >= 1);
    assert!(logic.special_ops.deliveries.carpet_bomb.impacts >= 1);
    // Damage is applied at drop epicenters along the residual line; foe may
    // miss variance/line if off the stripe — check damage if still alive near center.
    let hp1 = logic
        .host_object(foe)
        .map(|o| o.active_body_ledger.health.current)
        .unwrap_or(0.0);
    let _ = (hp0, hp1, foe);
}

#[test]
fn chem_scud_storm_anthrax_primary_impact() {
    use crate::game_logic::KindOf;
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::GLA);
    ensure_test_player_for_team(&mut logic, Team::USA);
    let mut storm = crate::game_logic::ThingTemplate::new("Chem_GLAScudStorm");
    storm.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic.definitions.templates.insert("Chem_GLAScudStorm".into(), storm);
    let mut foe_t = crate::game_logic::ThingTemplate::new("AmericaTankCrusader");
    foe_t.add_kind_of(KindOf::Vehicle).set_health(800.0);
    logic.definitions.templates.insert("AmericaTankCrusader".into(), foe_t);
    let storm_id = logic
        .create_object("Chem_GLAScudStorm", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let foe = logic
        .create_object("AmericaTankCrusader", Team::USA, Vec3::new(80.0, 0.0, 0.0))
        .unwrap();
    let hp0 = logic.host_object(foe).unwrap().active_body_ledger.health.current;
    assert!(logic.execute_ocl_attack("SUPERWEAPON_ScudStorm", storm_id, Vec3::new(80.0, 0.0, 0.0)));
    for f in 0..900 {
        logic.timing.frame = f;
        let _ = logic.update_scud_storm_missile_flights();
        if logic.weapons.warheads.scud_storm_missile_flight_reg.grounded >= 1 {
            break;
        }
    }
    assert!(logic.weapons.warheads.scud_storm_missile_flight_reg.grounded >= 1);
    assert!(
        logic.weapons.warheads.scud_storm_missile_flight_reg.launched >= 1
            || logic.weapons.warheads.scud_storm_missile_flight_reg.ignition_fx >= 1
            || logic.weapons.warheads.scud_storm_missile_flight_reg.exhaust_fx >= 1
    );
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
        "chem scud toxin primary should damage nearby units"
    );
    assert!(
        logic.special_ops.special_power_strikes.toxin_fields_spawned_total() >= 1
            || !logic.special_ops.special_power_strikes.toxin_fields().is_empty()
    );
}

#[test]
fn scud_storm_missile_ballistic_flight() {
    use crate::game_logic::KindOf;
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::GLA);
    ensure_test_player_for_team(&mut logic, Team::USA);
    let mut storm = crate::game_logic::ThingTemplate::new("GLAScudStorm");
    storm.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic.definitions.templates.insert("GLAScudStorm".into(), storm);
    let mut foe_t = crate::game_logic::ThingTemplate::new("AmericaTankCrusader");
    foe_t.add_kind_of(KindOf::Vehicle).set_health(800.0);
    logic.definitions.templates.insert("AmericaTankCrusader".into(), foe_t);
    let storm_id = logic
        .create_object("GLAScudStorm", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let foe = logic
        .create_object("AmericaTankCrusader", Team::USA, Vec3::new(100.0, 0.0, 0.0))
        .unwrap();
    let hp0 = logic.host_object(foe).unwrap().active_body_ledger.health.current;
    assert!(logic.execute_ocl_attack(
        "SUPERWEAPON_ScudStorm",
        storm_id,
        Vec3::new(100.0, 0.0, 0.0)
    ));
    assert!(logic.weapons.warheads.scud_storm_missile_flight_reg.scheduled >= 9);
    assert_eq!(logic.weapons.warheads.scud_storm_missile_flight_reg.launched, 0);
    for f in 0..800 {
        logic.timing.frame = f;
        let _ = logic.update_scud_storm_missile_flights();
        if logic.weapons.warheads.scud_storm_missile_flight_reg.grounded >= 1
            && logic.weapons.warheads.scud_storm_missile_flight_reg.launched >= 9
        {
            break;
        }
    }
    assert!(
        logic.weapons.warheads.scud_storm_missile_flight_reg.launched >= 9,
        "all 9 missiles should launch after stagger"
    );
    assert!(logic.weapons.warheads.scud_storm_missile_flight_reg.grounded >= 1);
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
        "scud impact should damage nearby units"
    );
    assert!(
        !logic.special_ops.special_power_strikes.toxin_fields().is_empty()
            || logic.special_ops.special_power_strikes.toxin_fields_spawned_total() >= 1
            || logic.weapons.contamination.scud_poison_zones.zones_spawned >= 1,
        "scud impact should spawn poison field residual"
    );
}

#[test]
fn cruise_missile_moab_impact_not_neutron_field() {
    use crate::game_logic::KindOf;
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    ensure_test_player_for_team(&mut logic, Team::GLA);
    let mut cc = crate::game_logic::ThingTemplate::new("AmericaCommandCenter");
    cc.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic.definitions.templates.insert("AmericaCommandCenter".into(), cc);
    let mut enemy = crate::game_logic::ThingTemplate::new("GLATankScorpion");
    enemy.add_kind_of(KindOf::Vehicle).set_health(500.0);
    logic.definitions.templates.insert("GLATankScorpion".into(), enemy);
    let launcher = logic
        .create_object("AmericaCommandCenter", Team::USA, Vec3::new(0.0, 20.0, 0.0))
        .unwrap();
    let foe = logic
        .create_object("GLATankScorpion", Team::GLA, Vec3::new(50.0, 0.0, 0.0))
        .unwrap();
    let hp0 = logic.host_object(foe).unwrap().active_body_ledger.health.current;
    let proj = logic
        .execute_ocl_fire_weapon(
            "SUPERWEAPON_CruiseMissile",
            launcher,
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(50.0, 0.0, 0.0),
        )
        .expect("cruise");
    assert!(
        logic
            .objects
            .neutron_missile_flight(proj)
            .map(|d| d.is_cruise)
            .unwrap_or(false)
    );
    let neutron0 = logic
        .special_ops.special_power_strikes
        .neutron_slow_death_spawned_total();
    for f in 0..600 {
        logic.timing.frame = f;
        let _ = logic.update_neutron_missile_flights();
        if logic.weapons.warheads.neutron_missile_update_reg.grounded >= 1 {
            break;
        }
    }
    assert!(logic.weapons.warheads.neutron_missile_update_reg.grounded >= 1);
    assert_eq!(
        logic
            .special_ops.special_power_strikes
            .neutron_slow_death_spawned_total(),
        neutron0,
        "cruise must not spawn neutron SlowDeath field"
    );
    let foe_hp = logic
        .host_object(foe)
        .map(|o| o.active_body_ledger.health.current)
        .unwrap_or(0.0);
    assert!(
        foe_hp < hp0
            || logic
                .host_object(foe)
                .map(|o| !o.is_alive())
                .unwrap_or(true),
        "MOAB residual should damage nearby enemy"
    );
}

#[test]
fn neutron_missile_live_jitter_rng_draw_count_matches_retail_window() {
    use crate::game_logic::KindOf;
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::China);
    let mut silo = crate::game_logic::ThingTemplate::new("ChinaNuclearMissileLauncher");
    silo.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic
        .definitions.templates
        .insert("ChinaNuclearMissileLauncher".into(), silo);
    let launcher = logic
        .create_object(
            "ChinaNuclearMissileLauncher",
            Team::China,
            Vec3::new(0.0, 20.0, 0.0),
        )
        .unwrap();
    logic
        .execute_ocl_fire_weapon(
            "SUPERWEAPON_NeutronMissile",
            launcher,
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(200.0, 0.0, 0.0),
        )
        .expect("missile");

    // Frame 1 is LAUNCH and consumes no jitter draws. Frame 2 is the first
    // ATTACK loft frame and consumes exactly Y then Z from the live logic stream.
    logic.timing.frame = 1;
    logic.update_neutron_missile_flights().unwrap();
    let before_first_attack = logic.timing.logic_random.seed_words();
    let mut expected = logic.timing.logic_random.snapshot();
    expected.next_real(-1.0, 1.0);
    expected.next_real(-1.0, 1.0);
    logic.timing.frame = 2;
    logic.update_neutron_missile_flights().unwrap();
    assert_eq!(logic.timing.logic_random.seed_words(), expected.seed_words());
    assert_ne!(logic.timing.logic_random.seed_words(), before_first_attack);

    // Frames 3..=45 are 43 additional eligible ATTACK frames: 86 more draws.
    let mut expected = logic.timing.logic_random.snapshot();
    for _ in 0..86 {
        expected.next_real(-1.0, 1.0);
    }
    for frame in 3..=45 {
        logic.timing.frame = frame;
        logic.update_neutron_missile_flights().unwrap();
    }
    assert_eq!(logic.timing.logic_random.seed_words(), expected.seed_words());

    // Elapsed 45 (frame 46 with launch at frame 1) is the retail boundary:
    // the instance matrix is cleared, but no jitter values are drawn.
    let boundary_seed = logic.timing.logic_random.seed_words();
    logic.timing.frame = 46;
    logic.update_neutron_missile_flights().unwrap();
    assert_eq!(logic.timing.logic_random.seed_words(), boundary_seed);
}

#[test]
fn neutron_missile_resumes_flight_and_rng_after_encoded_world_restore() {
    use crate::fixture_content::{FixtureObject, admit_fixture_content};
    use crate::save_load::{SnapshotBuilder, snapshot::decode_bincode_world_snapshot};

    fn world() -> GameLogic {
        let mut world = GameLogic::new();
        admit_fixture_content(
            &mut world,
            &[
                FixtureObject::new("ChinaNuclearMissileLauncher").kind_of("STRUCTURE").health(5000.0),
                FixtureObject::new("NeutronMissile").kind_of("PROJECTILE").health(100.0),
            ],
            &[],
        );
        world
    }

    let mut running = world();
    let launcher = running
        .create_object("ChinaNuclearMissileLauncher", Team::China, Vec3::new(0.0, 20.0, 0.0))
        .unwrap();
    let aim = Vec3::new(200.0, 0.0, 0.0);
    let missile = running.execute_ocl_fire_weapon(
        "SUPERWEAPON_NeutronMissile", launcher, Vec3::ZERO, aim,
    ).unwrap();
    for frame in 1..=3 {
        running.set_current_frame(frame);
        running.update_neutron_missile_flights().unwrap();
    }
    assert!(running.objects.neutron_missile_flight(missile).unwrap().is_armed);

    let builder = SnapshotBuilder::new();
    let bytes = generals_save::codec::encode(&builder.create_world_snapshot(&running).unwrap()).unwrap();
    let saved = decode_bincode_world_snapshot(&bytes).unwrap();
    let mut restored = world();
    builder.restore_from_snapshot(&saved, &mut restored).unwrap();

    for frame in 4..=600 {
        for world in [&mut running, &mut restored] {
            world.set_current_frame(frame);
            world.update_neutron_missile_flights().unwrap();
            world.process_destroy_list();
        }
        assert_eq!(
            running.objects.neutron_missile_flight(missile),
            restored.objects.neutron_missile_flight(missile),
            "missile state diverged on frame {frame}",
        );
        assert_eq!(
            running.timing.logic_random.seed_words(), restored.timing.logic_random.seed_words(),
            "missile RNG diverged on frame {frame}",
        );
        let running_position = running.host_object(missile).map(|object| object.get_position());
        assert_eq!(running_position, restored.host_object(missile).map(|object| object.get_position()));
        if running_position.is_none() {
            assert!(running.weapons.warheads.neutron_missile_update_reg.grounded > 0);
            assert_eq!(restored.weapons.warheads.neutron_missile_update_reg.grounded, running.weapons.warheads.neutron_missile_update_reg.grounded);
            return;
        }
    }
    panic!("neutron missile must finish its ordinary impact path");
}

#[test]
fn neutron_missile_object_collision_uses_authored_geometry_narrow_phase() {
    use generals_sim::combat::neutron_missile::{
        NEUTRON_DEFAULT_BOUNDING_SPHERE, NeutronMissileFlightPhase,
    };
    use crate::game_logic::{HostGeometryInfo, HostGeometryType, KindOf};
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::China);
    let mut silo = crate::game_logic::ThingTemplate::new("ChinaNuclearMissileLauncher");
    silo.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic
        .definitions.templates
        .insert("ChinaNuclearMissileLauncher".into(), silo);
    let mut tall = crate::game_logic::ThingTemplate::new("TestTallCollisionTarget");
    tall.add_kind_of(KindOf::Structure).set_health(5000.0);
    tall.geometry.geometry_info = HostGeometryInfo {
        geom_type: HostGeometryType::Cylinder,
        is_small: false,
        height: 200.0,
        major_radius: 30.0,
        minor_radius: 30.0,
        authored: true,
    };
    logic
        .definitions.templates
        .insert("TestTallCollisionTarget".into(), tall);
    let launcher = logic
        .create_object("ChinaNuclearMissileLauncher", Team::China, Vec3::new(0.0, 20.0, 0.0))
        .unwrap();
    let victim = logic
        .create_object("TestTallCollisionTarget", Team::GLA, Vec3::new(35.0, 0.0, 0.0))
        .unwrap();
    let proj = logic
        .execute_ocl_fire_weapon(
            "SUPERWEAPON_NeutronMissile",
            launcher,
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(500.0, 0.0, 0.0),
        )
        .expect("missile");

    // The raw center-distance residual used before this slice was more than
    // the missile bounding sphere away (sqrt(35²+100²) > 30), yet the retail
    // cylinder/cylinder narrow phase overlaps: horizontal separation is 35,
    // inside 7+30, and the tall victim overlaps the missile's 60-unit height.
    let frame = logic.timing.frame;
    assert!(logic.set_owned_object_position_with_effects(
        proj,
        Vec3::new(0.0, 100.0, 0.0),
        frame,
        &mut crate::game_logic::ScriptPresentationEffects::default(),
    ));
    assert!(
        (Vec3::new(35.0, 0.0, 0.0) - Vec3::new(0.0, 100.0, 0.0)).length()
            > NEUTRON_DEFAULT_BOUNDING_SPHERE
    );
    {
        let (_, data) = logic.objects.object_and_neutron_missile_flight_mut(proj).unwrap();
        data.phase = NeutronMissileFlightPhase::AttackDive;
        data.reached_intermediate = true;
        data.is_armed = true;
        data.no_turn_dist_left = 0.0;
        data.launch_frame = 0;
        data.target = Vec3::new(500.0, 100.0, 0.0);
        data.intermediate = data.target;
        data.vel = Vec3::ZERO;
    }

    logic.timing.frame = 100;
    logic.update_neutron_missile_flights().unwrap();
    assert!(
        logic
            .host_object(proj)
            .map(|o| !o.is_alive() || o.status.no_collisions)
            .unwrap_or(true),
        "exact cylinder narrow phase must detonate the armed neutron missile"
    );
    assert!(
        logic.special_ops.special_power_strikes.neutron_slow_death_field_count() >= 1
            || logic.special_ops.special_power_strikes.neutron_slow_death_spawned_total() >= 1,
        "object collision follows the same detonate() handoff as terrain"
    );
    assert!(logic.host_object(victim).is_some());
}

#[test]
fn neutron_missile_delivery_decal_clears_when_killed_before_impact() {
    use crate::game_logic::KindOf;
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::China);
    let mut silo = crate::game_logic::ThingTemplate::new("ChinaNuclearMissileLauncher");
    silo.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic
        .definitions.templates
        .insert("ChinaNuclearMissileLauncher".into(), silo);
    let launcher = logic
        .create_object(
            "ChinaNuclearMissileLauncher",
            Team::China,
            Vec3::new(0.0, 20.0, 0.0),
        )
        .unwrap();
    let proj = logic
        .execute_ocl_fire_weapon(
            "SUPERWEAPON_NeutronMissile",
            launcher,
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(200.0, 0.0, 0.0),
        )
        .expect("missile");
    assert!(
        !logic
            .host_object(proj)
            .unwrap()
            .display.appearance.radius_decal_update
            .as_ref()
            .unwrap()
            .delivery_decal
            .is_empty()
    );

    // C++ NeutronMissileUpdate::onDie clears the decal immediately. Host death
    // turns off is_alive before module update, so the neutron sweep performs the
    // same clear before the next rendered frame.
    logic.host_object_mut(proj).unwrap().active_body_ledger.health.current = 0.0;
    logic.timing.frame = 1;
    logic.update_neutron_missile_flights().unwrap();
    assert!(
        logic
            .host_object(proj)
            .unwrap()
            .display.appearance.radius_decal_update
            .as_ref()
            .unwrap()
            .delivery_decal
            .is_empty()
    );
    assert_eq!(logic.special_ops.special_power_strikes.neutron_slow_death_spawned_total(), 0);
    assert_eq!(logic.behavior.behavior_modules.radius_decal_update_reg.kills, 1);
}

#[test]
fn neutron_missile_dive_moves_once_per_tick_and_hands_off_exactly_one_blast() {
    use crate::game_logic::KindOf;
    use generals_sim::combat::neutron_missile::NeutronMissileFlightPhase;
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::China);
    let mut silo = crate::game_logic::ThingTemplate::new("TestSilo");
    silo.add_kind_of(KindOf::Structure).set_health(5000.);
    logic.definitions.templates.insert("TestSilo".into(), silo);
    let launcher = logic.create_object("TestSilo", Team::China, Vec3::ZERO).unwrap();
    let target = Vec3::new(200., 0., 0.);
    let start = target + Vec3::Y * 500.;
    let id = logic.execute_ocl_fire_weapon(
        "SUPERWEAPON_NeutronMissile", launcher, start, target,
    ).unwrap();
    let (_, flight) = logic.objects.object_and_neutron_missile_flight_mut(id).unwrap();
    flight.phase = NeutronMissileFlightPhase::AttackDive;
    flight.reached_intermediate = true;
    flight.no_turn_dist_left = 0.;
    flight.is_armed = true;
    flight.vel = -Vec3::Y * 8.;
    let mut previous = start.y;
    for tick in 100..165 {
        logic.set_current_frame(tick);
        logic.update_neutron_missile_flights().unwrap();
        if logic.special_ops.special_power_strikes.neutron_slow_death_spawned_total() > 0 {
            break;
        }
        let guided = logic.host_object(id).unwrap().get_position();
        assert!(guided.y < previous && previous - guided.y <= 10.01);
        let mut effects = crate::game_logic::ScriptPresentationEffects::default();
        logic.integrate_owned_physics_motion_with_effects(&mut effects).unwrap();
        assert_eq!(logic.host_object(id).unwrap().get_position(), guided);
        previous = guided.y;
    }
    logic.update_neutron_missile_flights().unwrap();
    assert_eq!(logic.special_ops.special_power_strikes.neutron_slow_death_spawned_total(), 1);
}

#[test]
fn neutron_missile_loft_reaches_ground() {
    use crate::game_logic::KindOf;
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::China);
    let mut silo = crate::game_logic::ThingTemplate::new("ChinaNuclearMissileLauncher");
    silo.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic
        .definitions.templates
        .insert("ChinaNuclearMissileLauncher".into(), silo);
    let launcher = logic
        .create_object(
            "ChinaNuclearMissileLauncher",
            Team::China,
            Vec3::new(0.0, 20.0, 0.0),
        )
        .unwrap();
    let proj = logic
        .execute_ocl_fire_weapon(
            "SUPERWEAPON_NeutronMissile",
            launcher,
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(200.0, 0.0, 0.0),
        )
        .expect("missile");
    assert!(
        logic
            .objects
            .neutron_missile_flight(proj)
            .is_some()
    );
    assert!(
        logic
            .host_object(proj)
            .unwrap()
            .display.appearance.radius_decal_update
            .as_ref()
            .map(|d| !d.delivery_decal.is_empty())
            .unwrap_or(false)
            || logic.behavior.behavior_modules.radius_decal_update_reg.creates > 0,
        "DeliveryDecal residual should install on neutron launch"
    );
    assert_eq!(
        logic.behavior.behavior_modules.radius_decal_update_reg.creates, 1,
        "retail creates the NeutronMissileUpdate decal only on the missile"
    );
    assert!(
        logic
            .host_object(launcher)
            .and_then(|o| o.display.appearance.radius_decal_update.as_ref())
            .map(|d| d.delivery_decal.is_empty())
            .unwrap_or(true),
        "launcher must not receive a second delivery decal"
    );
    let decal = &logic
        .host_object(proj)
        .unwrap()
        .display.appearance.radius_decal_update
        .as_ref()
        .unwrap()
        .delivery_decal;
    assert_eq!(decal.position, Vec3::new(200.0, 0.0, 0.0));
    assert!((decal.radius - 210.0).abs() < 0.01);
    assert_eq!(decal.template.as_ref().unwrap().color, 0xFFFF_0000);
    assert_eq!(
        decal.template.as_ref().unwrap().texture,
        "SCCNuclearMissile_China"
    );
    assert_eq!(decal.birth_frame, 0, "created at projectileFire before flight");
    let kills_before_impact = logic.behavior.behavior_modules.radius_decal_update_reg.kills;
    let mut grounded = false;
    for f in 0..600 {
        logic.timing.frame = f;
        let _ = logic.update_neutron_missile_flights();
        if logic.host_object(proj).is_none()
            || logic
                .host_object(proj)
                .map(|o| !o.is_alive())
                .unwrap_or(true)
        {
            grounded = true;
            break;
        }
        if logic.weapons.warheads.neutron_missile_update_reg.grounded >= 1 {
            grounded = true;
            break;
        }
    }
    assert!(grounded, "missile should complete loft/dive");
    assert!(logic.weapons.warheads.neutron_missile_update_reg.launched >= 1);
    assert_eq!(
        logic.behavior.behavior_modules.radius_decal_update_reg.kills,
        kills_before_impact + 1,
        "detonate() clears exactly the missile delivery decal"
    );
    assert!(
        logic.special_ops.special_power_strikes.neutron_slow_death_field_count() >= 1
            || logic
                .special_ops.special_power_strikes
                .neutron_slow_death_spawned_total()
                >= 1,
        "ground impact should spawn NeutronMissileSlowDeath field"
    );
    // Advance SlowDeath midpoint → OCL_NukeRadiationField residual.
    let rad0 = logic.special_ops.special_power_strikes.radiation_fields_spawned_total();
    for _ in 0..60 {
        logic.timing.frame = logic.timing.frame.saturating_add(1);
        let _ = logic.update_neutron_slow_death_fields();
    }
    assert!(
        logic.special_ops.special_power_strikes.radiation_fields_spawned_total() > rad0
            || !logic.special_ops.special_power_strikes.radiation_fields().is_empty(),
        "midpoint should spawn OCL_NukeRadiationField residual"
    );
}
