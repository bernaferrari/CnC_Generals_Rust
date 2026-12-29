use super::*;

#[test]
fn cleanup_stream_continues_after_an_encoded_world_restore() {
    use crate::fixture_content::{FixtureObject, admit_fixture_content};
    use crate::game_logic::host_cleanup_area::HOST_CLEANUP_PROJECTILE;
    use crate::save_load::{SnapshotBuilder, snapshot::decode_bincode_world_snapshot};

    fn world() -> GameLogic {
        let mut world = GameLogic::new();
        admit_fixture_content(
            &mut world,
            &[
                FixtureObject::new("CleanupSaveCaster").kind_of("VEHICLE").health(240.0),
                FixtureObject::new(HOST_CLEANUP_PROJECTILE).kind_of("PROJECTILE").health(1.0),
            ],
            &[],
        );
        world
    }

    let mut running = world();
    let source = running
        .create_object("CleanupSaveCaster", Team::USA, Vec3::ZERO)
        .unwrap();
    running.set_current_frame(60);
    let aim = Vec3::new(150.0, 0.0, 0.0);
    let flight = running
        .spawn_cleanup_stream_projectile(source, Vec3::ZERO, aim, 0)
        .unwrap();
    running.update_cleanup_stream_projectiles().unwrap();
    let midpoint = running.host_object(flight).unwrap().get_position();
    assert!(midpoint.x > 0.0 && midpoint.x < aim.x);

    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&running).unwrap();
    let bytes = generals_save::codec::encode(&snapshot).unwrap();
    let snapshot = decode_bincode_world_snapshot(&bytes).unwrap();
    let mut restored = world();
    builder.restore_from_snapshot(&snapshot, &mut restored).unwrap();
    assert_eq!(restored.host_object(flight).unwrap().get_position(), midpoint);

    let mut reached_impact = false;
    for frame in 61..110 {
        for world in [&mut running, &mut restored] {
            world.set_current_frame(frame);
            world.update_cleanup_stream_projectiles().unwrap();
            world.process_destroy_list();
        }
        let live = running.host_object(flight).map(|object| object.get_position());
        let saved = restored.host_object(flight).map(|object| object.get_position());
        assert_eq!(saved, live, "cleanup flight diverged on frame {frame}");
        if live.is_none() {
            reached_impact = true;
            break;
        }
    }
    assert!(reached_impact, "the clean-up projectile must reach its ordinary impact path");
}

#[test]
fn cleanup_stream_projectile_flies_and_clears() {
    use crate::game_logic::host_cleanup_area::{
        CLEANUP_STREAM_MISSILE_FUEL_FRAMES, HOST_CLEANUP_PROJECTILE,
        HOST_CLEANUP_PROJECTILE_STREAM, cleanup_stream_flight_frames,
    };
    use crate::game_logic::special_power_strikes::HostSuperweaponKind;

    let mut logic = GameLogic::new();
    ensure_test_tank_template(&mut logic);

    let mut amb_tpl = ThingTemplate::new("USA_Ambulance");
    amb_tpl
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .set_health(240.0);
    logic.definitions.templates.insert("USA_Ambulance".to_string(), amb_tpl);

    let amb = logic
        .create_object("USA_Ambulance", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("ambulance");
    let anthrax_caster = logic
        .create_object("TestTank", Team::GLA, Vec3::new(-50.0, 0.0, 0.0))
        .expect("anthrax caster");
    let aim = Vec3::new(20.0, 0.0, 0.0);
    let strike_id = logic.special_power_strikes_mut().queue(
        HostSuperweaponKind::AnthraxBomb,
        anthrax_caster,
        Team::GLA,
        aim,
        0,
    );
    logic.timing.frame = 90;
    logic
        .special_power_strikes_mut()
        .record_impact_complete(strike_id, 0.0, 0, 0);
    let fields_before = logic.special_power_strikes().toxin_fields().len();
    assert!(fields_before > 0, "seed toxin field");

    assert!(logic.activate_cleanup_area(0, aim, Some(amb)));
    // C++ CleanupHazardUpdate::setCleanupAreaParameters only stores the order;
    // the spray stream spawns in the update loop (GameLogic step ticks it
    // every frame). One loop tick fires the first shot at the idle caster.
    let _ = logic.update_cleanup_area_orders();
    assert!(logic.weapons.contamination.cleanup_stream_missiles_spawned > 0);
    let snap = logic.projectile_stream_snapshot();
    assert!(
        snap.iter().any(|(sid, name, pts, _)| {
            *sid == amb && name == HOST_CLEANUP_PROJECTILE_STREAM && !pts.is_empty()
        }),
        "CleanupHazardProjectileStream residual should register points"
    );
    assert_eq!(
        logic.special_power_strikes().toxin_fields().len(),
        fields_before,
        "toxin should remain until stream impact"
    );

    let max_steps = cleanup_stream_flight_frames(20.0)
        .saturating_add(CLEANUP_STREAM_MISSILE_FUEL_FRAMES)
        .max(20);
    for _ in 0..max_steps {
        logic.timing.frame = logic.timing.frame.saturating_add(1);
        let _ = logic.update_cleanup_stream_projectiles();
        if !logic
            .objects
            .registered()
            .any(|(id, object)| logic.objects.cleanup_stream_flight(*id).is_some() && object.is_alive())
        {
            break;
        }
    }
    logic.process_destroy_list();

    assert!(
        logic.special_power_strikes().toxin_fields().is_empty()
            || logic.cleanup_areas().toxin_cleared_total() > 0,
        "cleanup stream impact should clear toxin residual"
    );
    assert!(
        !logic
            .objects
            .registered()
            .any(|(id, object)| logic.objects.cleanup_stream_flight(*id).is_some() && object.is_alive()),
        "cleanup projectile should detonate"
    );
    let _ = HOST_CLEANUP_PROJECTILE;
}

#[test]
fn cleanup_area_clears_hazards_and_mines() {
    use crate::command_system::{CommandType, GameCommand, PowerTarget, SpecialPowerType};
    use crate::game_logic::host_cleanup_area::{
        CLEANUP_AREA_ACTIVATE_AUDIO, HOST_CLEANUP_AREA_RADIUS,
    };
    use crate::game_logic::special_power_strikes::{
        ANTHRAX_TOXIN_DAMAGE_PER_TICK, HostSuperweaponKind,
    };

    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    ensure_test_player_for_team(&mut game_logic, Team::USA);

    // Residual ambulance caster template. Retail Ambulance authors the
    // CleanupAreaPower module (AmericaVehicle.ini:166243-166247,
    // SpecialPowerTemplate = SpecialAbilityAmbulanceCleanupArea) — the C++
    // doSpecialPower caster gate requires it (SpecialPower.cpp:308).
    let mut amb_tpl = ThingTemplate::new("USA_Ambulance");
    amb_tpl
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .set_health(240.0);
    attach_command_special_power(
        &mut amb_tpl,
        crate::command_system::SpecialPowerType::CleanupArea,
        "SpecialAbilityAmbulanceCleanupArea",
        SpecialPowerModuleKind::CleanupAreaPower,
        0,
    );
    game_logic
        .definitions.templates
        .insert("USA_Ambulance".to_string(), amb_tpl);

    let caster_id = game_logic
        .create_object("USA_Ambulance", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("ambulance");
    {
        let caster = game_logic.host_object_mut(caster_id).expect("caster");
        caster.set_special_power_ready(true);
        caster.abilities.powers.special_power_cooldown_remaining = 0.0;
    }

    // Spawn anthrax toxin residual via strike, then clear with CleanupArea.
    let anthrax_caster = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(-50.0, 0.0, 0.0))
        .expect("anthrax caster");
    let strike_id = game_logic.special_power_strikes_mut().queue(
        HostSuperweaponKind::AnthraxBomb,
        anthrax_caster,
        Team::GLA,
        Vec3::new(20.0, 0.0, 0.0),
        0,
    );
    // Force complete impact to spawn toxin field at (20,0,0).
    game_logic.timing.frame = 90;
    game_logic
        .special_power_strikes_mut()
        .record_impact_complete(strike_id, 0.0, 0, 0);
    assert_eq!(
        game_logic.special_power_strikes().toxin_fields().len(),
        1,
        "setup: toxin field must exist before cleanup"
    );

    // Place enemy land mine near cleanup target.
    let mine_id = game_logic
        .place_land_mine(Team::GLA, Vec3::new(15.0, 0.0, 0.0), Some(anthrax_caster))
        .expect("mine");
    assert!(
        game_logic
            .host_object(mine_id)
            .and_then(|o| o.effects.mine_data.as_ref())
            .is_some()
    );

    let target = Vec3::new(20.0, 0.0, 0.0);
    game_logic.queue_command(GameCommand {
        command_type: CommandType::DoSpecialPower {
            power_type: SpecialPowerType::CleanupArea,
            target: PowerTarget::Location(target),
        },
        player_id: 0, // Team::USA
        command_id: 88,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![caster_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    // World tick pumps both subsystems each frame (world_tick/step.rs:505
    // update_cleanup_area_orders, then the stream drain): approach/spray,
    // then advance the CleanupStreamProjectile flight to impact clear.
    for _ in 0..60 {
        game_logic.timing.frame = game_logic.timing.frame.saturating_add(1);
        let _ = game_logic.update_cleanup_area_orders();
        let _ = game_logic.update_cleanup_stream_projectiles();
        if !game_logic
            .objects
            .registered()
            .any(|(id, object)| game_logic.objects.cleanup_stream_flight(*id).is_some() && object.is_alive())
            && game_logic
                .cleanup_areas()
                .activations()
                .iter()
                .any(|a| a.radiation_cleared + a.toxin_cleared + a.mines_cleared > 0)
        {
            break;
        }
    }
    game_logic.process_destroy_list();

    assert!(
        game_logic.cleanup_areas().activation_count() > 0,
        "CleanupArea must record activation"
    );
    let cleared_total = game_logic.cleanup_areas().radiation_cleared_total()
        + game_logic.cleanup_areas().toxin_cleared_total()
        + game_logic.cleanup_areas().mines_cleared_total();
    assert!(
        cleared_total > 0,
        "CleanupArea must clear at least one residual hazard/mine"
    );
    assert!(
        game_logic
            .cleanup_areas()
            .activations()
            .iter()
            .any(|a| a.total_cleared() > 0),
        "a CleanupArea activation must carry the clear bookkeeping"
    );
    assert!(
        game_logic.special_power_strikes().toxin_fields().is_empty(),
        "toxin field in radius must be cleared"
    );
    // Mine disarmed (detonated residual bookkeeping) and queued for destroy.
    let mine_disarmed = game_logic
        .host_object(mine_id)
        .and_then(|o| o.effects.mine_data.as_ref())
        .map(|d| d.detonated)
        .unwrap_or(true);
    assert!(
        mine_disarmed,
        "enemy mine in cleanup radius must be disarmed"
    );
    game_logic.process_destroy_list();
    assert!(
        game_logic.host_object(mine_id).is_none()
            || game_logic
                .host_object(mine_id)
                .map(|o| !o.is_alive() || o.status.destroyed)
                .unwrap_or(true),
        "disarmed mine must leave destroy residual"
    );
    assert!(
        game_logic
            .queued_audio_events
            .iter()
            .any(|e| e.event_type == CLEANUP_AREA_ACTIVATE_AUDIO),
        "cleanup must queue detox audio"
    );
    assert!(
        (game_logic.cleanup_areas().activations()[0].radius - HOST_CLEANUP_AREA_RADIUS).abs() < 0.1
    );
    let _ = ANTHRAX_TOXIN_DAMAGE_PER_TICK;
}

#[test]
fn cleanup_area_does_not_queue_superweapon_strike() {
    use crate::command_system::{CommandType, GameCommand, PowerTarget, SpecialPowerType};

    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    ensure_test_player_for_team(&mut game_logic, Team::USA);
    // Retail Ambulance authors the CleanupAreaPower module
    // (AmericaVehicle.ini:166243-166247, SpecialPowerTemplate =
    // SpecialAbilityAmbulanceCleanupArea) — the C++ doSpecialPower caster
    // gate requires it (SpecialPower.cpp:308).
    let mut amb_tpl = ThingTemplate::new("USA_Ambulance");
    amb_tpl
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .set_health(240.0);
    attach_command_special_power(
        &mut amb_tpl,
        crate::command_system::SpecialPowerType::CleanupArea,
        "SpecialAbilityAmbulanceCleanupArea",
        SpecialPowerModuleKind::CleanupAreaPower,
        0,
    );
    game_logic
        .definitions.templates
        .insert("USA_Ambulance".to_string(), amb_tpl);
    let caster_id = game_logic
        .create_object("USA_Ambulance", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("ambulance");
    {
        let caster = game_logic.host_object_mut(caster_id).expect("caster");
        caster.set_special_power_ready(true);
        caster.abilities.powers.special_power_cooldown_remaining = 0.0;
    }
    game_logic.queue_command(GameCommand {
        command_type: CommandType::DoSpecialPower {
            power_type: SpecialPowerType::CleanupArea,
            target: PowerTarget::Location(Vec3::new(10.0, 0.0, 0.0)),
        },
        player_id: 0,
        command_id: 89,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![caster_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    assert_eq!(
        game_logic.special_power_strikes().pending_count(),
        0,
        "CleanupArea must not enqueue superweapon residual strikes"
    );
    assert!(game_logic.cleanup_areas().activation_count() > 0);
}

#[test]
fn nuclear_missile_host_path_queues_damage_after_delay_and_radiation() {
    use crate::command_system::{CommandType, GameCommand, PowerTarget, SpecialPowerType};
    use crate::game_logic::special_power_strikes::{
        HostSuperweaponKind, NUKE_RADIATION_AUDIO, NUKE_RADIATION_DAMAGE_PER_TICK,
    };

    let mut game_logic = GameLogic::new();
    // Enhanced rules harm through the dose in the ground instead.
    game_logic.rules.motion_rules = generals_sim::world_rules::MotionRules::Classic;
    ensure_test_tank_template(&mut game_logic);
    ensure_test_player_for_team(&mut game_logic, Team::China);
    if let Some(tpl) = game_logic.definitions.templates.get_mut("TestTank") {
        attach_command_special_power(
            tpl,
            crate::command_system::SpecialPowerType::NuclearMissile,
            "SuperweaponNeutronMissile",
            SpecialPowerModuleKind::OclSpecialPower,
            0,
        );
    }

    let caster_id = game_logic
        .create_object("TestTank", Team::China, Vec3::new(0.0, 0.0, 0.0))
        .expect("caster");
    let enemy_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(40.0, 0.0, 0.0))
        .expect("enemy");
    // Survivor for radiation: far enough to avoid lethal blast but
    // inside radiation radius (200). Blast outer = 210, max 3500 at ≤60.
    // Place at ~150: mid falloff still high; use high HP survivor that lives
    // past blast if outside inner, then takes radiation ticks.
    let rad_victim_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(150.0, 0.0, 0.0))
        .expect("rad victim");
    let far_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(800.0, 0.0, 0.0))
        .expect("far enemy");
    {
        let enemy = game_logic.host_object_mut(enemy_id).expect("enemy");
        enemy.active_body_ledger.health.current = 800.0;
        enemy.active_body_ledger.health.maximum = 800.0;
        enemy.template_mut().body.armor = 0.0;
    }
    {
        let v = game_logic
            .host_object_mut(rad_victim_id)
            .expect("rad victim");
        // Blast falloff at 150: inner 60, outer 210 → t=(150-60)/150=0.6 → dmg=3500*0.4=1400
        v.active_body_ledger.health.current = 5000.0;
        v.active_body_ledger.health.maximum = 5000.0;
        v.template_mut().body.armor = 0.0;
    }
    {
        let far = game_logic.host_object_mut(far_id).expect("far");
        far.active_body_ledger.health.current = 500.0;
        far.active_body_ledger.health.maximum = 500.0;
        far.template_mut().body.armor = 0.0;
    }
    {
        let caster = game_logic.host_object_mut(caster_id).expect("caster");
        caster.set_special_power_ready(true);
        caster.abilities.powers.special_power_cooldown_remaining = 0.0;
        caster.abilities.powers.special_power_cooldown = 10.0;
    }

    let target = Vec3::new(40.0, 0.0, 0.0);
    game_logic.queue_command(GameCommand {
        command_type: CommandType::DoSpecialPower {
            power_type: SpecialPowerType::NuclearMissile,
            target: PowerTarget::Location(target),
        },
        player_id: 1, // Team::China
        command_id: 50,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![caster_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    assert!(
        !game_logic
            .special_power_strikes()
            .pending_of_kind(HostSuperweaponKind::NuclearMissile)
            .is_empty(),
        "NuclearMissile must queue a pending host strike"
    );
    assert!(
        game_logic
            .queued_audio_events
            .iter()
            .any(|e| e.event_type == "SuperweaponNuclearMissile"),
        "activation must queue SuperweaponNuclearMissile audio"
    );
    assert!(
        game_logic
            .special_power_strikes()
            .radiation_fields()
            .is_empty(),
        "radiation must not spawn before impact"
    );

    // Before impact delay: no damage.
    let health_before = game_logic.host_object(enemy_id).unwrap().active_body_ledger.health.current;
    let rad_before = game_logic
        .host_object(rad_victim_id)
        .unwrap()
        .active_body_ledger.health
        .current;
    game_logic.timing.frame = 179;
    let _ = game_logic.update_special_power_strikes();
    assert_eq!(
        game_logic.host_object(enemy_id).unwrap().active_body_ledger.health.current,
        health_before,
        "no blast damage before impact frame 180"
    );
    assert!(
        game_logic
            .special_power_strikes()
            .completed_of_kind(HostSuperweaponKind::NuclearMissile)
            .is_empty()
    );

    // At impact: blast + radiation field spawn + first radiation tick.
    game_logic.feedback.health_events.clear_damage();
    game_logic.timing.frame = 180;
    let _ = game_logic.update_special_power_strikes();

    assert!(
        !game_logic
            .special_power_strikes()
            .completed_of_kind(HostSuperweaponKind::NuclearMissile)
            .is_empty(),
        "NuclearMissile must complete on impact frame"
    );
    // C++ truth (SUPERWEAPON_NeutronMissile): the live NeutronMissile owns the
    // NeutronMissileSlowDeathBehavior; its MIDPOINT OCL spawns the residual
    // radiation field. Replay the host loop order (step.rs ticks flights,
    // strike fields, and slow-death every frame) so the MIDPOINT request is
    // observed on its frame.
    for f in 181..=1200 {
        game_logic.timing.frame = f;
        let _ = game_logic.update_neutron_missile_flights();
        let _ = game_logic.update_neutron_slow_death_fields();
        game_logic.update_nuclear_radiation_fields().unwrap();
        if game_logic
            .special_power_strikes()
            .radiation_fields_spawned_total()
            > 0
        {
            break;
        }
    }
    assert!(
        game_logic
            .special_power_strikes()
            .neutron_slow_death_field_count()
            >= 1,
        "NuclearMissile impact must arm NeutronMissileSlowDeath multi-blast residual"
    );

    assert!(
        game_logic
            .special_power_strikes()
            .radiation_fields_spawned_total()
            > 0,
        "NuclearMissile must spawn residual radiation"
    );

    // Advance multi-blast residual through Blast6 (~1180ms @ 30 FPS).
    for _ in 0..40 {
        game_logic.timing.frame = game_logic.timing.frame.saturating_add(1);
        let _ = game_logic.update_neutron_slow_death_fields();
        game_logic.update_nuclear_radiation_fields().unwrap();
    }

    let enemy_after = game_logic.host_object(enemy_id).map(|o| o.active_body_ledger.health.current);
    let enemy_dealt = test_observed_damage_to(
        &game_logic.feedback.health_events,
        enemy_id,
        health_before,
        enemy_after.unwrap_or(0.0),
    );
    assert!(
        enemy_dealt + 0.1 >= health_before
            || enemy_after.is_none()
            || enemy_after == Some(0.0)
            || game_logic
                .host_object(enemy_id)
                .map(|o| o.status.destroyed || !o.is_alive())
                .unwrap_or(true),
        "enemy at epicenter must take lethal NuclearMissile multi-blast residual damage (dealt={enemy_dealt}, after={enemy_after:?})"
    );

    // Radiation victim took multi-blast falloff and/or radiation ticks.
    let rad_after = game_logic
        .host_object(rad_victim_id)
        .map(|o| o.active_body_ledger.health.current)
        .unwrap_or(0.0);
    let rad_dealt = test_observed_damage_to(
        &game_logic.feedback.health_events,
        rad_victim_id,
        rad_before,
        rad_after,
    );
    assert!(
        rad_dealt > 0.0 || rad_after < rad_before,
        "mid-radius victim must take multi-blast and/or radiation damage (before={rad_before}, after={rad_after}, dealt={rad_dealt})"
    );
    // Far unit untouched.
    assert!(
        game_logic
            .host_object(far_id)
            .map(|o| (o.active_body_ledger.health.current - 500.0).abs() < 0.1)
            .unwrap_or(false),
        "enemies outside blast/radiation radius must be untouched"
    );

    assert!(
        game_logic
            .queued_audio_events
            .iter()
            .any(|e| e.event_type == "NuclearMissileImpact"),
        "impact must queue NuclearMissileImpact audio"
    );
    assert!(
        game_logic
            .queued_audio_events
            .iter()
            .any(|e| e.event_type == NUKE_RADIATION_AUDIO),
        "impact must queue radiation ambient residual"
    );
    assert!(
        !game_logic
            .combat_particles()
            .systems_of_kind(CombatParticleKind::DeathExplosion)
            .is_empty(),
        "impact must register DeathExplosion particle residual"
    );

    // Second radiation tick after interval: more residual damage if still alive.
    let rad_mid = game_logic
        .host_object(rad_victim_id)
        .map(|o| o.active_body_ledger.health.current);
    if let Some(mid_hp) = rad_mid {
        game_logic.feedback.health_events.clear_damage();
        // Frame is already past impact + multi-blast advance; step one radiation interval.
        game_logic.timing.frame = game_logic.timing.frame.saturating_add(23);
        let _ = game_logic.update_special_power_strikes();
        game_logic.update_nuclear_radiation_fields().unwrap();
        let rad_later = game_logic
            .host_object(rad_victim_id)
            .map(|o| o.active_body_ledger.health.current)
            .unwrap_or(0.0);
        let tick_dealt =
            test_observed_damage_to(&game_logic.feedback.health_events, rad_victim_id, mid_hp, rad_later);
        assert!(
            tick_dealt + 0.1 >= NUKE_RADIATION_DAMAGE_PER_TICK * 0.5
                || rad_later < mid_hp - NUKE_RADIATION_DAMAGE_PER_TICK * 0.5
                || rad_later == 0.0
                || game_logic.host_object(rad_victim_id).is_none(),
            "second radiation tick must apply residual damage (mid={mid_hp}, later={rad_later}, dealt={tick_dealt})"
        );
        assert!(
            game_logic
                .special_power_strikes()
                .radiation_damage_applications_total()
                > 0,
            "radiation damage honesty after tick"
        );
    }

    let completed = game_logic
        .special_power_strikes()
        .completed_of_kind(HostSuperweaponKind::NuclearMissile);
    assert_eq!(completed.len(), 1);
    // Instant impact hits suppressed; multi-blast residual applies damage.
    assert_eq!(
        completed[0].phase,
        crate::game_logic::special_power_strikes::HostStrikePhase::Completed
    );
    assert!(
        game_logic
            .special_power_strikes()
            .neutron_slow_death_spawned_total()
            >= 1
            || game_logic
                .special_power_strikes()
                .neutron_slow_death_field_count()
                >= 1
            || completed[0].result.objects_hit >= 1
            || completed[0].result.total_damage_applied > 0.0,
        "nuclear path must arm multi-blast residual or record blast damage"
    );

    game_logic.process_destroy_list();
}
