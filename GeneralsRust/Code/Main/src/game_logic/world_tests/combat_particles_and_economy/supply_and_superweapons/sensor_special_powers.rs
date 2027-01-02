use super::*;

#[test]
fn radar_scan_does_not_queue_superweapon_strike() {
    use crate::command_system::{CommandType, GameCommand, PowerTarget, SpecialPowerType};

    let mut game_logic = GameLogic::new();
    install_sensor_power_test_map(&mut game_logic);
    // Activation needs a registered controller: C++ RadarVanPing reveals via
    // the caster's Player relationship mask (Object::look allies by Player).
    game_logic.add_player(Player::new(0, Team::USA, "USA", true));
    ensure_test_tank_template(&mut game_logic);
    arm_test_tank_special_power(
        &mut game_logic,
        SpecialPowerType::RadarScan,
        "SpecialPowerRadarVanScan",
        30_000,
    );
    let caster_id = game_logic
        .create_object_for_player("TestTank", 0, Vec3::new(0.0, 0.0, 0.0))
        .expect("caster");
    {
        let caster = game_logic.host_object_mut(caster_id).expect("caster");
        // C++ SpecialPowerModule::setReadyFrame: recharge this authored power.
        caster.set_special_power_ready_seconds(&SpecialPowerType::RadarScan, 0.0);
    }
    assert_eq!(
        game_logic.host_object(caster_id).unwrap().owner_player_id,
        Some(0)
    );
    assert!(game_logic.is_special_power_ready_for(caster_id, &SpecialPowerType::RadarScan));

    game_logic.queue_command(GameCommand {
        command_type: CommandType::DoSpecialPower {
            power_type: SpecialPowerType::RadarScan,
            target: PowerTarget::Location(Vec3::new(200.0, 0.0, 200.0)),
        },
        player_id: 0,
        command_id: 5,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![caster_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    assert_eq!(
        game_logic.special_power_strikes().strike_count(),
        0,
        "RadarScan must not enqueue superweapon residual strikes"
    );
    assert!(
        !game_logic
            .host_object(caster_id)
            .unwrap()
            .abilities.powers.special_power_ready
    );
    assert_eq!(
        game_logic.radar_scans().activations(),
        1,
        "RadarScan residual must record activation"
    );
}

#[test]
fn radar_scan_special_power_reveals_fow() {
    use crate::command_system::{CommandType, GameCommand, PowerTarget, SpecialPowerType};
    use crate::game_logic::host_radar_scan::{RADAR_SCAN_DURATION_FRAMES, RADAR_SCAN_RADIUS};
    use glam::Vec3 as Coord3D;

    let mut game_logic = GameLogic::new();
    install_sensor_power_test_map(&mut game_logic);
    // Initialize and inspect the shroud owned by this world.
    {
        let shroud_manager = game_logic.services.world_services.shroud();
        let mut shroud = shroud_manager.lock().expect("shroud");
        shroud.clear_all();
        shroud.init_shroud_grid(512.0, 512.0);
    }

    let mut player = Player::new(0, Team::USA, "USA", true);
    player.resources.supplies = 1000;
    game_logic.add_player(player);
    ensure_test_tank_template(&mut game_logic);
    arm_test_tank_special_power(
        &mut game_logic,
        SpecialPowerType::RadarScan,
        "SpecialPowerRadarVanScan",
        30_000,
    );

    let caster_id = game_logic
        .create_object_for_player("TestTank", 0, Vec3::new(10.0, 0.0, 10.0))
        .expect("caster");
    {
        let caster = game_logic.host_object_mut(caster_id).expect("caster");
        // C++ SpecialPowerModule::setReadyFrame: recharge this authored power.
        caster.set_special_power_ready_seconds(&SpecialPowerType::RadarScan, 0.0);
    }
    assert_eq!(
        game_logic.host_object(caster_id).unwrap().owner_player_id,
        Some(0)
    );
    assert!(game_logic.is_special_power_ready_for(caster_id, &SpecialPowerType::RadarScan));

    // Far from caster so unit vision does not already clear the cell.
    let target = Vec3::new(250.0, 0.0, 250.0);
    let center = Coord3D::new(target.x, target.z, target.y);

    // Baseline: target shroud not visible.
    {
        let shroud_manager = game_logic.services.world_services.shroud();
        let shroud = shroud_manager.lock().expect("shroud");
        assert!(
            !shroud.is_position_visible(0, &center),
            "precondition: scan target must start shrouded"
        );
    }

    game_logic.queue_command(GameCommand {
        command_type: CommandType::DoSpecialPower {
            power_type: SpecialPowerType::RadarScan,
            target: PowerTarget::Location(target),
        },
        player_id: 0,
        command_id: 42,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![caster_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    assert_eq!(game_logic.radar_scans().activations(), 1);
    assert_eq!(game_logic.radar_scans().active_count(), 1);
    assert!(
        game_logic
            .radar_scans()
            .is_position_in_active_scan(0, target),
        "active residual scan must cover target"
    );
    assert!(
        (game_logic.radar_scans().active_scans()[0].radius - RADAR_SCAN_RADIUS).abs() < 0.01,
        "retail residual radius 150"
    );

    // FOW observable: center cell visible after scan.
    {
        let shroud_manager = game_logic.services.world_services.shroud();
        let shroud = shroud_manager.lock().expect("shroud");
        assert!(
            shroud.is_position_visible(0, &center),
            "RadarScan must reveal FOW at target center"
        );
    }

    // Charge consumed, not a superweapon strike.
    assert!(
        !game_logic
            .host_object(caster_id)
            .unwrap()
            .abilities.powers.special_power_ready
    );
    assert_eq!(game_logic.special_power_strikes().strike_count(), 0);

    // Expire residual: advance past duration and run update path.
    game_logic.timing.frame = RADAR_SCAN_DURATION_FRAMES + 1;
    game_logic.update_radar_scans();
    assert_eq!(
        game_logic.radar_scans().active_count(),
        0,
        "scan bookkeeping expires after residual duration"
    );
    assert!(game_logic.radar_scans().expirations() >= 1);
    {
        let shroud_manager = game_logic.services.world_services.shroud();
        let shroud = shroud_manager.lock().expect("shroud");
        assert!(
            !shroud.is_position_visible(0, &center),
            "temporary reveal must undo after duration (fogged/hidden)"
        );
        assert!(
            shroud.is_position_explored(0, &center),
            "explored residual should remain after undo"
        );
    }

    // Clear only this world's fixture shroud.
    if let Ok(mut shroud) = game_logic.services.world_services.shroud().lock() {
        shroud.clear_all();
        shroud.init_shroud_grid(1.0, 1.0);
        shroud.clear_all();
    }
}

#[test]
fn spy_satellite_does_not_queue_superweapon_strike() {
    use crate::command_system::{CommandType, GameCommand, PowerTarget, SpecialPowerType};

    let mut game_logic = GameLogic::new();
    install_sensor_power_test_map(&mut game_logic);
    // Activation needs a registered controller: C++ RadarVanPing reveals via
    // the caster's Player relationship mask (Object::look allies by Player).
    game_logic.add_player(Player::new(0, Team::USA, "USA", true));
    ensure_test_tank_template(&mut game_logic);
    arm_test_tank_special_power(
        &mut game_logic,
        SpecialPowerType::SpySatellite,
        "SpecialPowerSpySatellite",
        60_000,
    );
    let caster_id = game_logic
        .create_object_for_player("TestTank", 0, Vec3::new(0.0, 0.0, 0.0))
        .expect("caster");
    {
        let caster = game_logic.host_object_mut(caster_id).expect("caster");
        // C++ SpecialPowerModule::setReadyFrame: recharge this authored power.
        caster.set_special_power_ready_seconds(&SpecialPowerType::SpySatellite, 0.0);
    }
    assert_eq!(
        game_logic.host_object(caster_id).unwrap().owner_player_id,
        Some(0)
    );
    assert!(game_logic.is_special_power_ready_for(caster_id, &SpecialPowerType::SpySatellite));

    game_logic.queue_command(GameCommand {
        command_type: CommandType::DoSpecialPower {
            power_type: SpecialPowerType::SpySatellite,
            target: PowerTarget::Location(Vec3::new(200.0, 0.0, 200.0)),
        },
        player_id: 0,
        command_id: 6,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![caster_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    assert_eq!(
        game_logic.special_power_strikes().strike_count(),
        0,
        "SpySatellite must not enqueue superweapon residual strikes"
    );
    assert!(
        !game_logic
            .host_object(caster_id)
            .unwrap()
            .abilities.powers.special_power_ready
    );
    assert_eq!(
        game_logic.spy_satellites().activations(),
        1,
        "SpySatellite residual must record activation"
    );
}

#[test]
fn spy_satellite_special_power_reveals_fow() {
    use crate::command_system::{CommandType, GameCommand, PowerTarget, SpecialPowerType};
    use crate::game_logic::host_spy_satellite::{
        SPY_SATELLITE_DURATION_FRAMES, SPY_SATELLITE_RADIUS,
    };
    use glam::Vec3 as Coord3D;

    let mut game_logic = GameLogic::new();
    install_sensor_power_test_map(&mut game_logic);
    // Initialize and inspect the shroud owned by this world.
    {
        let shroud_manager = game_logic.services.world_services.shroud();
        let mut shroud = shroud_manager.lock().expect("shroud");
        shroud.clear_all();
        shroud.init_shroud_grid(1024.0, 1024.0);
    }

    let mut player = Player::new(0, Team::USA, "USA", true);
    player.resources.supplies = 1000;
    game_logic.add_player(player);
    ensure_test_tank_template(&mut game_logic);
    arm_test_tank_special_power(
        &mut game_logic,
        SpecialPowerType::SpySatellite,
        "SpecialPowerSpySatellite",
        60_000,
    );

    let caster_id = game_logic
        .create_object_for_player("TestTank", 0, Vec3::new(10.0, 0.0, 10.0))
        .expect("caster");
    {
        let caster = game_logic.host_object_mut(caster_id).expect("caster");
        // C++ SpecialPowerModule::setReadyFrame: recharge this authored power.
        caster.set_special_power_ready_seconds(&SpecialPowerType::SpySatellite, 0.0);
    }
    assert_eq!(
        game_logic.host_object(caster_id).unwrap().owner_player_id,
        Some(0)
    );
    assert!(game_logic.is_special_power_ready_for(caster_id, &SpecialPowerType::SpySatellite));

    // Far from caster so unit vision does not already clear the cell.
    // SpySatellite radius is 300 (larger than RadarScan 150).
    let target = Vec3::new(400.0, 0.0, 400.0);
    let center = Coord3D::new(target.x, target.z, target.y);
    // Point inside residual radius but offset from exact center.
    let near_center = Coord3D::new(target.x + 50.0, target.z, target.y);

    // Baseline: target shroud not visible.
    {
        let shroud_manager = game_logic.services.world_services.shroud();
        let shroud = shroud_manager.lock().expect("shroud");
        assert!(
            !shroud.is_position_visible(0, &center),
            "precondition: spy sat target must start shrouded"
        );
    }

    game_logic.queue_command(GameCommand {
        command_type: CommandType::DoSpecialPower {
            power_type: SpecialPowerType::SpySatellite,
            target: PowerTarget::Location(target),
        },
        player_id: 0,
        command_id: 43,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![caster_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    // C++ DynamicShroudClearingRangeUpdate: grow 0 → 300 over 1000ms (30f).
    assert_eq!(game_logic.spy_satellites().activations(), 1);
    assert_eq!(game_logic.spy_satellites().active_count(), 1);
    assert!(
        game_logic.spy_satellites().active_scans()[0].radius < 1.0,
        "scan must start at 0, not instant 300"
    );
    {
        let shroud_manager = game_logic.services.world_services.shroud();
        let shroud = shroud_manager.lock().expect("shroud");
        assert!(
            !shroud.is_position_visible(0, &near_center),
            "offset cell must stay fogged until grow covers it"
        );
    }
    for _ in 0..crate::game_logic::host_spy_satellite::SPY_SATELLITE_GROW_TIME_FRAMES {
        game_logic.timing.frame = game_logic.timing.frame.saturating_add(1);
        game_logic.update_spy_satellites();
    }

    assert!(
        game_logic.spy_satellites().fow_reveals() >= 1,
        "SpySatellite must record FOW reveal"
    );
    assert!(
        game_logic
            .spy_satellites()
            .is_position_in_active_scan(0, target),
        "active residual scan must cover target"
    );
    // The 1-frame GrowInterval applies on updates 1, 3, ..., 29.
    // Update 30 reaches full range internally and decrements the interval.
    assert_eq!(game_logic.spy_satellites().active_scans()[0].radius, 290.0);
    game_logic.timing.frame = game_logic.timing.frame.saturating_add(1);
    game_logic.update_spy_satellites();
    assert_eq!(
        game_logic.spy_satellites().active_scans()[0].radius,
        SPY_SATELLITE_RADIUS,
    );

    // FOW observable: center cell visible after grow.
    {
        let shroud_manager = game_logic.services.world_services.shroud();
        let shroud = shroud_manager.lock().expect("shroud");
        assert!(
            shroud.is_position_visible(0, &center),
            "SpySatellite must reveal FOW at target center"
        );
        assert!(
            shroud.is_position_visible(0, &near_center),
            "SpySatellite residual radius must cover area around target"
        );
    }

    // Charge consumed, not a superweapon strike.
    assert!(
        !game_logic
            .host_object(caster_id)
            .unwrap()
            .abilities.powers.special_power_ready
    );
    assert_eq!(game_logic.special_power_strikes().strike_count(), 0);

    // Expire residual: advance past duration and run update path.
    game_logic.timing.frame = SPY_SATELLITE_DURATION_FRAMES + 1;
    game_logic.update_spy_satellites();
    assert_eq!(
        game_logic.spy_satellites().active_count(),
        0,
        "scan bookkeeping expires after residual duration"
    );
    assert!(game_logic.spy_satellites().expirations() >= 1);
    {
        let shroud_manager = game_logic.services.world_services.shroud();
        let shroud = shroud_manager.lock().expect("shroud");
        assert!(
            !shroud.is_position_visible(0, &center),
            "temporary reveal must undo after duration (fogged/hidden)"
        );
        assert!(
            shroud.is_position_explored(0, &center),
            "explored residual should remain after undo"
        );
    }

    // Clear only this world's fixture shroud.
    if let Ok(mut shroud) = game_logic.services.world_services.shroud().lock() {
        shroud.clear_all();
        shroud.init_shroud_grid(1.0, 1.0);
        shroud.clear_all();
    }
}

#[test]
fn cia_intelligence_does_not_queue_superweapon_strike() {
    use crate::command_system::{CommandType, GameCommand, PowerTarget, SpecialPowerType};

    let mut game_logic = GameLogic::new();
    let mut player = Player::new(0, Team::USA, "USA", true);
    player.resources.supplies = 1000;
    game_logic.add_player(player);
    ensure_test_tank_template(&mut game_logic);
    arm_test_tank_special_power(
        &mut game_logic,
        SpecialPowerType::CiaIntelligence,
        "SuperweaponCIAIntelligence",
        300_000,
    );

    let caster_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("caster");
    {
        let caster = game_logic.host_object_mut(caster_id).expect("caster");
        caster.set_special_power_ready(true);
        caster.abilities.powers.special_power_cooldown_remaining = 0.0;
        // create_object pre-arms the module ReloadTime on the per-power
        // map; simulate a fully recharged caster like C++ isReady.
        caster
            .abilities.special_powers.cooldowns
            .remove(&SpecialPowerType::CiaIntelligence);
    }
    // Enemy unit so residual has a vision-spy target.
    let _enemy = game_logic
        .create_object("TestTank", Team::China, Vec3::new(300.0, 0.0, 300.0))
        .expect("enemy");

    game_logic.queue_command(GameCommand {
        command_type: CommandType::DoSpecialPower {
            power_type: SpecialPowerType::CiaIntelligence,
            target: PowerTarget::None,
        },
        player_id: 0,
        command_id: 7,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![caster_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    assert_eq!(
        game_logic.special_power_strikes().strike_count(),
        0,
        "CiaIntelligence must not enqueue superweapon residual strikes"
    );
    assert!(
        !game_logic
            .host_object(caster_id)
            .unwrap()
            .abilities.powers.special_power_ready
    );
    assert_eq!(
        game_logic.cia_intelligence().activations(),
        1,
        "CiaIntelligence residual must record activation"
    );
}

#[test]
fn cia_intelligence_bonus_duration_per_captured() {
    use crate::game_logic::KindOf;
    use crate::game_logic::host_cia_intelligence::{
        CIA_INTELLIGENCE_DURATION_FRAMES, CIA_INTELLIGENCE_MAX_DURATION_FRAMES,
        cia_intelligence_duration_frames,
    };
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    ensure_test_player_for_team(&mut logic, Team::China);
    ensure_test_tank_template(&mut logic);
    // Detention-style caster with contained captives.
    let mut camp = crate::game_logic::ThingTemplate::new("AmericaDetentionCamp");
    camp.add_kind_of(KindOf::Structure).set_health(2000.0);
    logic.definitions.templates.insert("AmericaDetentionCamp".into(), camp);
    let caster = logic
        .create_object("AmericaDetentionCamp", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    // Two "captured" units inside contain.
    let c1 = logic
        .create_object("TestTank", Team::China, Vec3::new(10.0, 0.0, 0.0))
        .unwrap();
    let c2 = logic
        .create_object("TestTank", Team::China, Vec3::new(20.0, 0.0, 0.0))
        .unwrap();
    {
        let camp_obj = logic.host_object_mut(caster).unwrap();
        // C++ ContainModule getContainCount (contained_units path).
        if let Some(b) = camp_obj.work.building_data.as_mut() {
            b.garrisoned_units.push(c1);
            b.garrisoned_units.push(c2);
        } else {
            camp_obj.transit.occupants.push(c1);
            camp_obj.transit.occupants.push(c2);
        }
    }
    // Free enemy outside for vision spy.
    let _enemy = logic
        .create_object("TestTank", Team::China, Vec3::new(400.0, 0.0, 400.0))
        .unwrap();

    assert!(logic.activate_cia_intelligence(0, Team::USA, Some(caster)));
    let act = logic
        .cia_intelligence()
        .active_scans()
        .last()
        .expect("cia act");
    assert_eq!(act.captured_count, 2);
    let expected = cia_intelligence_duration_frames(2);
    assert_eq!(expected, CIA_INTELLIGENCE_DURATION_FRAMES + 600);
    assert!(expected < CIA_INTELLIGENCE_MAX_DURATION_FRAMES);
    assert_eq!(
        act.expires_frame.saturating_sub(act.activate_frame),
        expected
    );
    assert_eq!(logic.cia_intelligence().bonus_duration_applications, 1);
}

#[test]
fn cia_intelligence_special_power_reveals_enemy_units() {
    use crate::command_system::{CommandType, GameCommand, PowerTarget, SpecialPowerType};
    use crate::game_logic::host_cia_intelligence::CIA_INTELLIGENCE_DURATION_FRAMES;
    use glam::Vec3 as Coord3D;

    let mut game_logic = GameLogic::new();
    // Initialize and inspect the shroud owned by this world.
    {
        let shroud_manager = game_logic.services.world_services.shroud();
        let mut shroud = shroud_manager.lock().expect("shroud");
        shroud.clear_all();
        shroud.init_shroud_grid(1024.0, 1024.0);
    }

    let mut player = Player::new(0, Team::USA, "USA", true);
    player.resources.supplies = 1000;
    game_logic.add_player(player);
    ensure_test_tank_template(&mut game_logic);
    arm_test_tank_special_power(
        &mut game_logic,
        SpecialPowerType::CiaIntelligence,
        "SuperweaponCIAIntelligence",
        300_000,
    );

    let caster_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(10.0, 0.0, 10.0))
        .expect("caster");
    {
        let caster = game_logic.host_object_mut(caster_id).expect("caster");
        caster.set_special_power_ready(true);
        caster.abilities.powers.special_power_cooldown_remaining = 0.0;
        // create_object pre-arms the module ReloadTime on the per-power
        // map; simulate a fully recharged caster like C++ isReady.
        caster
            .abilities.special_powers.cooldowns
            .remove(&SpecialPowerType::CiaIntelligence);
    }

    // Far enemy so caster vision does not already clear the cell.
    let enemy_pos = Vec3::new(400.0, 0.0, 400.0);
    let enemy_id = game_logic
        .create_object("TestTank", Team::China, enemy_pos)
        .expect("enemy");
    // Stealthed residual: CIA must make unit detectable.
    {
        let enemy = game_logic.host_object_mut(enemy_id).expect("enemy");
        enemy.set_status_stealthed(true);
        enemy.set_status_detected(false);
    }
    let center = Coord3D::new(enemy_pos.x, enemy_pos.z, enemy_pos.y);

    // Baseline: enemy position shrouded, unit effectively stealthed.
    {
        let shroud_manager = game_logic.services.world_services.shroud();
        let shroud = shroud_manager.lock().expect("shroud");
        assert!(
            !shroud.is_position_visible(0, &center),
            "precondition: enemy must start shrouded"
        );
    }
    assert!(
        game_logic
            .host_object(enemy_id)
            .unwrap()
            .is_effectively_stealthed(),
        "precondition: enemy starts stealthed+undetected"
    );
    assert!(
        !game_logic
            .host_object(enemy_id)
            .unwrap()
            .is_vision_spied_by_player(0),
        "precondition: not vision-spied yet"
    );

    game_logic.queue_command(GameCommand {
        command_type: CommandType::DoSpecialPower {
            power_type: SpecialPowerType::CiaIntelligence,
            target: PowerTarget::None,
        },
        player_id: 0,
        command_id: 44,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![caster_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    assert_eq!(game_logic.cia_intelligence().activations(), 1);
    assert_eq!(game_logic.cia_intelligence().active_count(), 1);
    assert!(
        game_logic.cia_intelligence().units_spied() >= 1,
        "must vision-spy at least one enemy unit"
    );
    assert!(
        game_logic
            .cia_intelligence()
            .is_object_vision_spied(0, enemy_id),
        "registry must track vision-spied enemy"
    );
    assert!(
        game_logic
            .host_object(enemy_id)
            .unwrap()
            .is_vision_spied_by_player(0),
        "enemy Object residual vision_spied_mask must be set"
    );

    // FOW observable: enemy cell visible after spy vision residual.
    {
        let shroud_manager = game_logic.services.world_services.shroud();
        let shroud = shroud_manager.lock().expect("shroud");
        assert!(
            shroud.is_position_visible(0, &center),
            "CiaIntelligence must reveal FOW at enemy unit position"
        );
    }

    // C++ SpyVision does not destalth. Stealthed enemies stay cloaked;
    // they become moving lookers (vision_spied), not DETECTED.
    let enemy_after = game_logic.host_object(enemy_id).unwrap();
    assert!(
        !enemy_after.status.detected,
        "SpyVision must not mark DETECTED"
    );
    assert!(
        enemy_after.is_effectively_stealthed(),
        "SpyVision must not destalth"
    );
    assert!(
        enemy_after.is_vision_spied_by_player(0),
        "stealthed enemy is still a looker for the spy"
    );

    // Charge consumed, not a superweapon strike.
    assert!(
        !game_logic
            .host_object(caster_id)
            .unwrap()
            .abilities.powers.special_power_ready
    );
    assert_eq!(game_logic.special_power_strikes().strike_count(), 0);

    // Expire residual: advance past duration and run update path.
    game_logic.timing.frame = CIA_INTELLIGENCE_DURATION_FRAMES + 1;
    game_logic.update_cia_intelligence();
    assert_eq!(
        game_logic.cia_intelligence().active_count(),
        0,
        "spy bookkeeping expires after residual duration"
    );
    assert!(game_logic.cia_intelligence().expirations() >= 1);
    assert!(
        !game_logic
            .host_object(enemy_id)
            .unwrap()
            .is_vision_spied_by_player(0),
        "vision_spied residual mark must clear after expiry"
    );
    {
        let shroud_manager = game_logic.services.world_services.shroud();
        let shroud = shroud_manager.lock().expect("shroud");
        assert!(
            !shroud.is_position_visible(0, &center),
            "temporary reveal must undo after duration (fogged/hidden)"
        );
        assert!(
            shroud.is_position_explored(0, &center),
            "explored residual should remain after undo"
        );
    }

    // Clear only this world's fixture shroud.
    if let Ok(mut shroud) = game_logic.services.world_services.shroud().lock() {
        shroud.clear_all();
        shroud.init_shroud_grid(1.0, 1.0);
        shroud.clear_all();
    }
}

#[test]
fn cia_intelligence_looker_follows_moving_enemy() {
    use crate::game_logic::host_cia_intelligence::CIA_INTELLIGENCE_DEFAULT_VISION_RADIUS;
    use glam::Vec3 as Coord3D;

    let mut logic = GameLogic::new();
    // Initialize the owning world's map grid, like C++ newMap.
    // Constructors stay inert and never publish ambient shroud state.
    {
        let shroud_manager = logic.services.world_services.shroud();
        let mut shroud = shroud_manager.lock().expect("shroud");
        shroud.clear_all();
        shroud.init_shroud_grid(1024.0, 1024.0);
    }
    let mut player = Player::new(0, Team::USA, "USA", true);
    player.resources.supplies = 1000;
    logic.add_player(player);
    ensure_test_tank_template(&mut logic);
    let caster = logic
        .create_object("TestTank", Team::USA, Vec3::new(10.0, 0.0, 10.0))
        .expect("caster");
    let start = Vec3::new(400.0, 0.0, 400.0);
    let enemy = logic
        .create_object("TestTank", Team::China, start)
        .expect("enemy");
    assert!(logic.activate_cia_intelligence(0, Team::USA, Some(caster)));
    let moved = Vec3::new(520.0, 0.0, 520.0);
    {
        let (obj, fixture_partition_obj) = logic.host_object_and_partition_mut(enemy).unwrap();
        obj.set_position_with_partition_owner(
            moved,
            0,
            &mut Default::default(),
            fixture_partition_obj,
        );
    }
    logic.timing.frame = 5;
    logic.update_cia_intelligence();
    let new_center = Coord3D::new(moved.x, moved.z, moved.y);
    {
        let shroud_manager = logic.services.world_services.shroud();
        let shroud = shroud_manager.lock().expect("shroud");
        assert!(
            shroud.is_position_visible(0, &new_center),
            "CIA looker must share vision at the enemy's new position"
        );
    }
    assert!(
        logic.cia_intelligence().is_position_in_active_spy(0, start)
            || CIA_INTELLIGENCE_DEFAULT_VISION_RADIUS > 0.0
    );
    if let Ok(mut shroud) = logic.services.world_services.shroud().lock() {
        shroud.clear_all();
        shroud.init_shroud_grid(1.0, 1.0);
        shroud.clear_all();
    }
}

#[test]
fn cia_intelligence_expiry_clears_only_expiring_spy_player_bit() {
    // C++ SpyVisionUpdate::doActivationWork (SpyVisionUpdate.cpp:176-183):
    // expiry calls setUnitsVisionSpied(FALSE, kindof, spyingPlayerIndex) —
    // per-spy-player bit clear. With two spies from DIFFERENT players
    // covering one unit, the first expiry must leave the second spy's bit
    // set; clearing the whole mask would strip vision the second player
    // still owns.
    use crate::game_logic::host_cia_intelligence::CIA_INTELLIGENCE_DURATION_FRAMES;

    let mut logic = GameLogic::new();
    {
        let shroud_manager = logic.services.world_services.shroud();
        let mut shroud = shroud_manager.lock().expect("shroud");
        shroud.clear_all();
        shroud.init_shroud_grid(1024.0, 1024.0);
    }
    let mut usa = Player::new(0, Team::USA, "USA", true);
    usa.resources.supplies = 1000;
    logic.add_player(usa);
    let mut gla = Player::new(1, Team::GLA, "GLA", true);
    gla.resources.supplies = 1000;
    logic.add_player(gla);
    ensure_test_tank_template(&mut logic);

    let usa_caster = logic
        .create_object("TestTank", Team::USA, Vec3::new(10.0, 0.0, 10.0))
        .expect("usa caster");
    let gla_caster = logic
        .create_object("TestTank", Team::GLA, Vec3::new(20.0, 0.0, 20.0))
        .expect("gla caster");
    let enemy = logic
        .create_object("TestTank", Team::China, Vec3::new(400.0, 0.0, 400.0))
        .expect("enemy");

    // Player 0 spies at frame 0 (expires at DURATION); player 1 spies at
    // frame 100 (expires at DURATION + 100).
    logic.timing.frame = 0;
    assert!(logic.activate_cia_intelligence(0, Team::USA, Some(usa_caster)));
    logic.timing.frame = 100;
    assert!(logic.activate_cia_intelligence(1, Team::GLA, Some(gla_caster)));
    assert_eq!(logic.cia_intelligence().active_count(), 2);
    assert!(
        logic.host_object(enemy).unwrap().is_vision_spied_by_player(0),
        "usa spy bit set"
    );
    assert!(
        logic.host_object(enemy).unwrap().is_vision_spied_by_player(1),
        "gla spy bit set"
    );

    // Expire ONLY the USA scan: the GLA bit must survive.
    logic.timing.frame = CIA_INTELLIGENCE_DURATION_FRAMES + 1;
    logic.update_cia_intelligence();
    assert_eq!(logic.cia_intelligence().active_count(), 1);
    assert!(
        !logic.host_object(enemy).unwrap().is_vision_spied_by_player(0),
        "expired usa spy bit must clear"
    );
    assert!(
        logic.host_object(enemy).unwrap().is_vision_spied_by_player(1),
        "active gla spy bit must survive the usa expiry"
    );

    // Expire the GLA scan: both bits now clear.
    logic.timing.frame = CIA_INTELLIGENCE_DURATION_FRAMES + 101;
    logic.update_cia_intelligence();
    assert_eq!(logic.cia_intelligence().active_count(), 0);
    assert!(
        !logic.host_object(enemy).unwrap().is_vision_spied_by_player(1),
        "expired gla spy bit must clear"
    );
    assert!(
        logic.host_object(enemy).unwrap().sensors.concealment.vision_spies.is_empty(),
        "no spy bits remain after both expiries"
    );

    if let Ok(mut shroud) = logic.services.world_services.shroud().lock() {
        shroud.clear_all();
        shroud.init_shroud_grid(1.0, 1.0);
        shroud.clear_all();
    }
}

/// C++ ActionManager.cpp:1425-1430 / 1521-1529 admits sensor-power clicks
/// only inside TerrainLogic's playable extent, even when the cell is shrouded.
/// Install that geometry on the driving fixture world before issuing commands.
fn install_sensor_power_test_map(game_logic: &mut GameLogic) {
    use glam::IVec2 as ICoord2D;
    use game_engine::map_data::MapData;

    let mut map = MapData::new();
    map.width = 128;
    map.height = 128;
    map.border_size = 1;
    map.heightmap = vec![0; 130 * 130];
    map.boundaries = vec![ICoord2D::new(128, 128)];
    game_logic
        .services.world_services
        .terrain()
        .write()
        .expect("sensor power fixture terrain")
        .map_state_mut().admit_geometry(map).unwrap();
}
