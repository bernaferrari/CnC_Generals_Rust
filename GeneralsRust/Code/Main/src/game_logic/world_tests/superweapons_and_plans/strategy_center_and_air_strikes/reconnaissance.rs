use super::*;

#[test]
fn leaflet_drop_disables_enemy_infantry_and_vehicles() {
    use crate::command_system::{CommandType, GameCommand, PowerTarget, SpecialPowerType};
    use crate::game_logic::host_leaflet_drop::{
        HostLeafletDropKind, HostLeafletDropPhase, HOST_LEAFLET_RADIUS, LEAFLET_DELAY_FRAMES,
        LEAFLET_DISABLED_DURATION_FRAMES,
    };

    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    // C++ SpecialPower.cpp:308 canUseSpecialPower requires an authored
    // SpecialPowerModule; author the retail module on the caster template.
    author_superweapon_special_power_module(
        &mut game_logic,
        "TestTank",
        SpecialPowerType::LeafletDrop,
        "SpecialPowerLeafletDrop",
        300,
    );
    ensure_test_infantry_template(&mut game_logic);
    ensure_test_barracks_template(&mut game_logic);
    // Science + player residual required by is_special_power_ready_for.
    ensure_test_player_for_team(&mut game_logic, Team::USA);
    ensure_test_player_for_team(&mut game_logic, Team::GLA);
    // C++ LeafletDropBehavior::doDisableAttack gates on the PLAYER
    // relationship; with no relations map C++ returns NEUTRAL
    // (Player.cpp:542-570), so author the USA→GLA enemy edge explicitly.
    if let Some(p) = game_logic.get_player_mut(0) {
        p.unlock_science("SCIENCE_LeafletDrop");
    }
    // C++ curVictim->getRelationship(source) reads the victim's map, so both
    // edges of the USA↔GLA war must carry Enemies.
    if let Some(p) = game_logic.get_player_mut(0) {
        p.set_map_relationship(2, game_engine::common::game_common::Relationship::Enemies);
    }
    if let Some(p) = game_logic.get_player_mut(2) {
        p.set_map_relationship(0, game_engine::common::game_common::Relationship::Enemies);
    }

    // player_id 0 → Team::USA residual ownership for command path.
    let caster_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(500.0, 0.0, 500.0))
        .expect("caster");
    {
        let caster = game_logic.host_object_mut(caster_id).expect("caster");
        caster.set_special_power_ready(true);
        caster.abilities.powers.special_power_cooldown_remaining = 0.0;
        caster.abilities.powers.special_power_cooldown = 10.0;
        caster.set_special_power_ready_seconds(&SpecialPowerType::LeafletDrop, 0.0);
    }

    let enemy_vehicle_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(10.0, 0.0, 0.0))
        .expect("enemy vehicle");
    let enemy_infantry_id = game_logic
        .create_object("TestInfantry", Team::GLA, Vec3::new(15.0, 0.0, 0.0))
        .expect("enemy infantry");
    let construction_infantry_id = game_logic
        .create_object("TestInfantry", Team::GLA, Vec3::new(25.0, 0.0, 0.0))
        .expect("under-construction infantry");
    // Default Geometry is a radius-1 sphere: planar 110.5 is outside the raw
    // radius, but its boundary is 109.5 from the point query and must be hit.
    let sphere_slack_vehicle_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(110.5, 0.0, 0.0))
        .expect("bounding-sphere edge vehicle");
    // At height 111, center distance 111 minus radius 1 equals AffectRadius
    // exactly; PartitionManager's strict `<` must exclude this victim.
    let vertical_edge_vehicle_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(0.0, 111.0, 0.0))
        .expect("vertical strict-edge vehicle");
    let far_vehicle_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(300.0, 0.0, 0.0))
        .expect("far vehicle");
    let ally_vehicle_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(20.0, 0.0, 0.0))
        .expect("ally vehicle");
    let barracks_id = game_logic
        .create_object("TestBarracks", Team::GLA, Vec3::new(30.0, 0.0, 0.0))
        .expect("enemy barracks");
    game_logic
        .host_object_mut(construction_infantry_id)
        .expect("construction infantry")
        .status
        .under_construction = true;

    for id in [
        enemy_vehicle_id,
        sphere_slack_vehicle_id,
        vertical_edge_vehicle_id,
        far_vehicle_id,
        ally_vehicle_id,
    ] {
        let unit = game_logic.host_object_mut(id).expect("unit");
        crate::fixture_content::arm_with_stats(
            unit,
            crate::game_logic::Weapon {
                damage: 25.0,
                range: 150.0,
                reload_time: 0.1,
                ..Default::default()
            },
        );
        unit.armament.weapon.as_mut().unwrap().last_fire_time = -10.0;
    }

    let vehicle_hp = game_logic
        .host_object(enemy_vehicle_id)
        .expect("vehicle")
        .active_body_ledger.health
        .current;

    assert_eq!(game_logic.host_leaflet_drops().activation_count(), 0);
    assert_eq!(game_logic.host_leaflet_drops().disable_count(), 0);

    let impact = Vec3::new(0.0, 0.0, 0.0);
    // Special-power admission reads the driving session's shroud.
    game_logic
        .services.world_services
        .shroud()
        .lock()
        .expect("own shroud")
        .clear_all();

    game_logic.queue_command(GameCommand {
        command_type: CommandType::DoSpecialPower {
            power_type: SpecialPowerType::LeafletDrop,
            target: PowerTarget::Location(impact),
        },
        player_id: 0,
        command_id: 81,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![caster_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    assert_eq!(
        game_logic.host_leaflet_drops().activation_count(),
        1,
        "LeafletDrop residual must record activation"
    );
    assert_eq!(game_logic.host_leaflet_drops().disable_count(), 0);
    assert_eq!(
        game_logic.host_leaflet_drops().pending_count(),
        1,
        "LeafletDrop starts as a queued delivery mission"
    );
    assert!(
        game_logic
            .queued_audio_events
            .iter()
            .any(|e| e.event_type == "LeafletDrop"),
        "activation must queue LeafletDrop audio"
    );
    assert_eq!(
        game_logic.special_power_strikes().strike_count(),
        0,
        "LeafletDrop must not enqueue superweapon residual strikes"
    );

    // Retail LeafletContainer dies by HeightDie long before the behavior's
    // authored Delay start frame. Calling the mission tick across Delay must
    // not manufacture the old Rust timed cloud.
    for frame in [
        LEAFLET_DELAY_FRAMES - 1,
        LEAFLET_DELAY_FRAMES,
        LEAFLET_DELAY_FRAMES + 20,
    ] {
        game_logic.timing.frame = frame;
        game_logic.update_leaflet_drops();
        assert!(
            !game_logic
                .host_object(enemy_vehicle_id)
                .unwrap()
                .is_emp_disabled(),
            "Delay frame {frame} must not apply a timed leaflet disable"
        );
    }
    assert_eq!(game_logic.host_leaflet_drops().disable_count(), 0);
    assert_eq!(game_logic.host_leaflet_drops().pending_count(), 1);

    // Fly the DeliverPayload B52, drop LeafletContainer, and let the falling
    // payload cross HeightDie TargetHeight 5. The only area pulse is onDie.
    let mut death_frame = None;
    for frame in (LEAFLET_DELAY_FRAMES + 21)..=600 {
        game_logic.timing.frame = frame;
        game_logic.update_leaflet_b52_flights();
        if game_logic.host_leaflet_drops().pending_count() == 0 {
            death_frame = Some(frame);
            break;
        }
    }
    let death_frame = death_frame.expect("LeafletContainer must die by HeightDie");
    assert!(
        game_logic.host_leaflet_drops().containers_dropped >= 1,
        "B52 must drop the LeafletContainer payload"
    );
    assert_eq!(
        game_logic.host_leaflet_drops().disable_count(),
        4,
        "one onDie pulse must hit vehicle, infantry, construction infantry, and bounding-sphere edge"
    );
    assert_eq!(game_logic.host_leaflet_drops().activation_count(), 1);
    let completed = game_logic
        .host_leaflet_drops()
        .completed_of_kind(HostLeafletDropKind::UsaLeafletDrop);
    assert_eq!(completed.len(), 1);
    assert_eq!(completed[0].phase, HostLeafletDropPhase::Completed);
    assert!(
        (completed[0].target_position.x - impact.x).abs() < 0.01
            && (completed[0].target_position.z - impact.z).abs() < 0.01
    );
    assert_eq!(completed[0].disables, 4);

    // In-radius enemy vehicle: DISABLED_EMP, no HP damage.
    let vehicle = game_logic
        .host_object(enemy_vehicle_id)
        .expect("enemy vehicle");
    assert!(
        vehicle.is_emp_disabled(),
        "in-radius enemy vehicle must be DISABLED_EMP"
    );
    assert!(vehicle.is_disabled());
    assert!(!vehicle.can_move());
    assert!(!vehicle.can_attack());
    assert_eq!(
        vehicle.active_body_ledger.health.current, vehicle_hp,
        "Leaflet residual must not damage vehicle HP"
    );
    assert_eq!(
        vehicle.status.disabled_emp_until_frame,
        death_frame + LEAFLET_DISABLED_DURATION_FRAMES
    );

    // In-radius enemy infantry: DISABLED_EMP (unlike EMP Pulse residual).
    let infantry = game_logic
        .host_object(enemy_infantry_id)
        .expect("enemy infantry");
    assert!(
        infantry.is_emp_disabled(),
        "in-radius enemy infantry must be DISABLED_EMP leaflet residual"
    );

    // EMPUpdate.cpp:486-503 has no under-construction rejection.
    let construction = game_logic
        .host_object(construction_infantry_id)
        .expect("construction infantry");
    assert!(
        construction.is_emp_disabled(),
        "under-construction infantry is still a legal LeafletDrop victim in C++"
    );

    // FROM_BOUNDINGSPHERE_3D subtracts victim radius and is a strict compare.
    let sphere_edge = game_logic
        .host_object(sphere_slack_vehicle_id)
        .expect("sphere edge");
    assert!(
        sphere_edge.is_emp_disabled(),
        "victim bounding-sphere slack must count even when the position is beyond AffectRadius"
    );
    let vertical_edge = game_logic
        .host_object(vertical_edge_vehicle_id)
        .expect("vertical edge");
    assert!(
        !vertical_edge.is_emp_disabled(),
        "3D center distance equal to AffectRadius after radius subtraction must fail the strict query"
    );

    // Out-of-radius enemy vehicle: unaffected.
    let far = game_logic.host_object(far_vehicle_id).expect("far");
    assert!(
        !far.is_emp_disabled(),
        "out-of-radius must not be leaflet'd"
    );
    assert!(far.can_move());

    // Same-team ally: not disabled (enemies only).
    let ally = game_logic.host_object(ally_vehicle_id).expect("ally");
    assert!(
        !ally.is_emp_disabled(),
        "ally must not receive leaflet DISABLED_EMP residual"
    );

    // Structure residual: not disabled (LeafletDropBehavior INFANTRY|VEHICLE only).
    let barracks = game_logic.host_object(barracks_id).expect("barracks");
    assert!(
        !barracks.is_emp_disabled(),
        "structures must not receive leaflet DISABLED_EMP residual"
    );

    // Impact audio residual belongs to the single death pulse.
    assert_eq!(
        game_logic
            .queued_audio_events
            .iter()
            .filter(|e| e.event_type == "LeafletDropEffect")
            .count(),
        1,
        "exactly one impact pulse must queue LeafletDropEffect audio"
    );

    // Radius residual honesty.
    assert!((HOST_LEAFLET_RADIUS - 110.0).abs() < 0.01);

    // A unit entering the area after the container's death is not hit: C++
    // never reaches the post-start per-frame update in the retail object.
    {
        let (far, fixture_partition_far) = game_logic
            .host_object_and_partition_mut(far_vehicle_id)
            .expect("far mut");
        far.set_position_with_partition_owner(
            Vec3::new(5.0, 0.0, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_far,
        );
    }
    game_logic.timing.frame = death_frame + 1;
    game_logic.update_leaflet_drops();
    game_logic.update_leaflet_b52_flights();
    let walked_in = game_logic.host_object(far_vehicle_id).expect("walk-in");
    assert!(
        !walked_in.is_emp_disabled(),
        "walk-in after container death must not receive a leaflet pulse"
    );
    assert_eq!(
        game_logic.host_leaflet_drops().disable_count(),
        4,
        "the completed onDie pulse must not repeat"
    );
    assert_eq!(
        game_logic
            .queued_audio_events
            .iter()
            .filter(|e| e.event_type == "LeafletDropEffect")
            .count(),
        1,
        "no later pulse may re-queue impact audio"
    );

    // Expire residual timer → vehicle recovers.
    let until = game_logic
        .host_object(enemy_vehicle_id)
        .expect("vehicle")
        .status
        .disabled_emp_until_frame;
    assert!(until > game_logic.timing.frame);
    game_logic.set_fixture_object_position(
        enemy_vehicle_id,
        Vec3::new(HOST_LEAFLET_RADIUS + 50.0, 0.0, 0.0),
    );
    // Object.cpp:2317-2335 observes the current frame, before GameLogic.cpp:
    // 3798-3802 increments it. Check both sides of that phase boundary.
    game_logic.timing.frame = until - 1;
    assert!(game_logic
        .host_object(enemy_vehicle_id)
        .unwrap()
        .is_emp_disabled());
    game_logic.update_with_dt(LOGIC_FRAME_TIMESTEP);
    assert_eq!(game_logic.timing.frame, until, "finish the pre-deadline frame");
    assert!(game_logic
        .host_object(enemy_vehicle_id)
        .unwrap()
        .is_emp_disabled());
    game_logic.update_with_dt(LOGIC_FRAME_TIMESTEP);
    assert_eq!(
        game_logic.timing.frame,
        until + 1,
        "finish the deadline logic frame"
    );
    let recovered = game_logic.host_object(enemy_vehicle_id).expect("vehicle");
    assert!(
        !recovered.is_emp_disabled(),
        "DISABLED_EMP must clear after DisabledDuration"
    );
    assert!(recovered.can_move());
    assert!(recovered.can_attack());
}

#[test]
fn radar_scan_spawns_radar_van_ping_object() {
    use crate::game_logic::KindOf;
    use crate::game_logic::host_radar_scan::{RADAR_SCAN_DURATION_FRAMES, RADAR_VAN_PING_TEMPLATE};
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::GLA);
    let mut van = crate::game_logic::ThingTemplate::new("GLAVehicleRadarVan");
    van.add_kind_of(KindOf::Vehicle).set_health(400.0);
    logic.definitions.templates.insert("GLAVehicleRadarVan".into(), van);
    let van_id = logic
        .create_object("GLAVehicleRadarVan", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    assert!(logic.activate_radar_scan(0, Team::GLA, Vec3::new(100.0, 0.0, 100.0), Some(van_id),));
    assert!(logic.special_ops.recon.radar_scans.pings_spawned >= 1);
    let ping = logic
        .host_objects()
        .registered_values()
        .find(|o| o.effects.area_effect.radar_van_ping)
        .expect("RadarVanPing");
    assert_eq!(ping.identity.template_name, RADAR_VAN_PING_TEMPLATE);
    // C++ StealthDetectorUpdate.cpp:167-282 — RadarVanPing ModuleTag_04.
    assert!(
        ping.sensors.detector.enabled,
        "RadarVanPing must be a stealth detector like SpySatellitePing"
    );
    assert!(
        (ping.sensors.detector.range - 150.0).abs() < 0.1,
        "DetectionRange 0 → VisionRange 150, got {}",
        ping.sensors.detector.range
    );
    let pid = ping.id;
    logic.timing.frame = RADAR_SCAN_DURATION_FRAMES + 5;
    let _ = logic.update_radar_van_pings();
    assert!(
        logic
            .host_object(pid)
            .map(|o| !o.is_alive() || o.status.destroyed)
            .unwrap_or(true)
    );
}

#[test]
fn radar_van_scan_fires_stealth_discover_feedback() {
    use crate::game_logic::host_radar_stealth_vision::SPOTTER_AUDIO_STEALTH_DISCOVERED;
    use crate::game_logic::{KindOf, Player};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::GLA, "Local", true));
    logic.add_player(Player::new(1, Team::China, "China", false));
    let mut hero = crate::game_logic::ThingTemplate::new("ChinaInfantryBlackLotus");
    hero.add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Hero)
        .set_health(120.0);
    hero.stealth.stealth_update = Some(crate::game_logic::object::StealthUpdateData {
        innate_stealth: false,
        granted_by_special_power: true,
        ..Default::default()
    });
    logic
        .definitions.templates
        .insert("ChinaInfantryBlackLotus".into(), hero);
    let lotus = logic
        .create_object_for_player("ChinaInfantryBlackLotus", 1, Vec3::new(100.0, 0.0, 100.0))
        .expect("lotus");
    {
        let obj = logic.host_object_mut(lotus).unwrap();
        obj.apply_grant_stealth(0);
        obj.set_status_detected(false);
    }
    logic.queued_audio_events.clear();
    let ping = logic
        .spawn_radar_van_ping(Team::GLA, Vec3::new(100.0, 0.0, 100.0), None)
        .expect("ping");
    run_detector_first_scan(&mut logic, ping);
    assert!(
        logic.host_object(lotus).unwrap().sensors.stealth_update.detection_expires_frame > logic.timing.frame,
        "first scan must mark the detection timer"
    );
    logic.timing.frame += 1;
    logic.update_stealth_and_detection().unwrap();
    assert!(logic.host_object(lotus).unwrap().status.detected);
    let text = logic
        .last_radar_message_text()
        .unwrap_or("")
        .to_ascii_lowercase();
    assert!(
        text.contains("stealth"),
        "Radar Van Scan first reveal must show StealthDiscovered, got {text:?}"
    );
    assert!(
        logic
            .queued_audio_events
            .iter()
            .any(|e| e.event_type == SPOTTER_AUDIO_STEALTH_DISCOVERED),
        "Radar Van Scan first reveal must play StealthDiscoveredSound"
    );
}

#[test]
fn spy_satellite_spawns_ping_object() {
    use crate::game_logic::KindOf;
    use crate::game_logic::host_spy_satellite::{
        SPY_SATELLITE_DURATION_FRAMES, SPY_SATELLITE_PING_TEMPLATE,
    };
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    if let Some(p) = logic.get_player_mut(0) {
        p.unlock_science("SCIENCE_SpySatellite");
    }
    let mut cc = crate::game_logic::ThingTemplate::new("AmericaCommandCenter");
    cc.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic.definitions.templates.insert("AmericaCommandCenter".into(), cc);
    let cc_id = logic
        .create_object("AmericaCommandCenter", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    assert!(logic.activate_spy_satellite(0, Team::USA, Vec3::new(100.0, 0.0, 100.0), Some(cc_id),));
    assert!(logic.special_ops.recon.spy_satellites.pings_spawned >= 1);
    let ping = logic
        .host_objects()
        .registered_values()
        .find(|o| o.effects.area_effect.spy_satellite_ping)
        .expect("ping");
    assert_eq!(ping.identity.template_name, SPY_SATELLITE_PING_TEMPLATE);
    let pid = ping.id;
    // Advance past DeletionUpdate lifetime.
    logic.timing.frame = SPY_SATELLITE_DURATION_FRAMES + 5;
    let _ = logic.update_spy_satellite_pings();
    assert!(
        logic
            .host_object(pid)
            .map(|o| !o.is_alive() || o.status.destroyed)
            .unwrap_or(true)
    );
}

#[test]
fn spy_satellite_destalths_units_in_scan() {
    use crate::game_logic::KindOf;
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    ensure_test_player_for_team(&mut logic, Team::GLA);
    let mut cc = crate::game_logic::ThingTemplate::new("AmericaCommandCenter");
    cc.add_kind_of(KindOf::Structure).set_health(5000.0);
    logic.definitions.templates.insert("AmericaCommandCenter".into(), cc);
    let mut hero = crate::game_logic::ThingTemplate::new("GLAInfantryJarmenKell");
    hero.add_kind_of(KindOf::Infantry).set_health(120.0);
    // C++ StealthDetectorUpdate::markAsDetected needs Object::getStealth(): the
    // granted stealth is an authored StealthUpdate module.
    hero.stealth.stealth_update = Some(crate::game_logic::object::StealthUpdateData {
        innate_stealth: false,
        granted_by_special_power: true,
        ..Default::default()
    });
    logic.definitions.templates.insert("GLAInfantryJarmenKell".into(), hero);
    let cc_id = logic
        .create_object("AmericaCommandCenter", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let kell = logic
        .create_object(
            "GLAInfantryJarmenKell",
            Team::GLA,
            Vec3::new(100.0, 0.0, 100.0),
        )
        .unwrap();
    {
        let obj = logic.host_object_mut(kell).unwrap();
        obj.apply_grant_stealth(0);
        obj.set_status_detected(false);
    }
    assert!(logic.host_object(kell).unwrap().is_effectively_stealthed());
    assert!(logic.activate_spy_satellite(0, Team::USA, Vec3::new(100.0, 0.0, 100.0), Some(cc_id),));
    let ping = logic
        .host_objects()
        .registered_values()
        .find(|o| o.effects.area_effect.spy_satellite_ping)
        .expect("ping");
    assert!(
        ping.sensors.detector.enabled,
        "SpySatellitePing must be a stealth detector"
    );
    assert!(
        (ping.sensors.detector.range - 300.0).abs() < 0.1,
        "DetectionRange 0 → VisionRange 300"
    );
    assert!(!logic.host_object(kell).unwrap().status.detected);
    logic.update_stealth_and_detection().unwrap();
    let kell_after = logic.host_object(kell).unwrap();
    assert!(
        kell_after.status.detected,
        "SpySat scan must destalth units in radius"
    );
    assert!(!kell_after.is_effectively_stealthed());
}

#[test]
fn radar_scan_and_spy_sat_looker_mask_uses_player_relationship() {
    let mut logic = GameLogic::new();
    let mut usa_a = Player::new(0, Team::USA, "USA-A", true);
    usa_a.alliance_team = 1;
    let mut usa_b = Player::new(1, Team::USA, "USA-B", false);
    usa_b.alliance_team = 2;
    let mut china_ally = Player::new(2, Team::China, "China-ally", false);
    china_ally.alliance_team = 1;
    logic.add_player(usa_a);
    logic.add_player(usa_b);
    logic.add_player(china_ally);

    assert_eq!(
        logic.player_relationship(0, 1),
        game_engine::common::game_common::Relationship::Enemies
    );
    assert_eq!(
        logic.player_relationship(0, 2),
        game_engine::common::game_common::Relationship::Allies
    );

    assert!(logic.activate_radar_scan(0, Team::USA, Vec3::new(100.0, 0.0, 100.0), None));
    let radar_mask = logic
        .special_ops.recon.radar_scans
        .active_scans()
        .last()
        .expect("radar scan")
        .player_mask;
    assert_eq!(
        radar_mask & (1u32 << 1),
        0,
        "FFA same-faction enemy must not share RadarVanScan disk"
    );
    assert_ne!(
        radar_mask & (1u32 << 0),
        0,
        "controller must see own RadarVanScan disk"
    );
    assert_ne!(
        radar_mask & (1u32 << 2),
        0,
        "cross-faction ally must share RadarVanScan disk"
    );

    assert!(logic.activate_spy_satellite(0, Team::USA, Vec3::new(200.0, 0.0, 200.0), None));
    let sat_mask = logic
        .special_ops.recon.spy_satellites
        .active_scans()
        .last()
        .expect("spy sat")
        .player_mask;
    assert_eq!(
        sat_mask & (1u32 << 1),
        0,
        "FFA same-faction enemy must not share SpySat disk"
    );
    assert_ne!(sat_mask & (1u32 << 0), 0);
    assert_ne!(sat_mask & (1u32 << 2), 0);
}
