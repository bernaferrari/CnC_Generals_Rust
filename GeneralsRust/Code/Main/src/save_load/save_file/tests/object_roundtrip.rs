use super::*;

#[test]
fn archive_round_trip_preserves_projectile_partition_and_object_lifecycle() {
    let mut source = GameLogic::new();
    let mut template = ThingTemplate::new("LifecycleArchiveNative");
    let definitions: Box<[_]> = vec![
        crate::game_logic::native_lifecycle_definition::NativeLifecycleDefinition {
            module_tag: Some("LifetimeUpdate".into()),
            kind: crate::game_logic::native_lifecycle_definition::NativeLifecycleKind::Lifetime(
                generals_sim::object::lifetime::LifetimeFrameRange {
                    minimum: 10,
                    maximum: 20,
                },
            ),
        },
    ]
    .into_boxed_slice();
    template.modules.native_lifecycle_definitions = Some(definitions.clone());
    source
        .definitions.templates
        .insert("LifecycleArchiveNative".to_string(), template);
    source.add_player(Player::new(0, Team::USA, "USA", true));
    let object_id = source
        .create_object("LifecycleArchiveNative", Team::USA, Vec3::ZERO)
        .expect("native lifecycle object");
    {
        let object = source.host_object_mut(object_id).expect("object");
        object.life.native_lifecycle = Some(crate::game_logic::native_lifecycle::NativeLifecycleRuntime {
            definitions: definitions.clone(),
            states: vec![crate::game_logic::native_lifecycle::NativeLifecycleState::Lifetime {
                die_frame: LifecycleDeadline::from_frame(90),
                active: true,
            }]
            .into_boxed_slice(),
        });
        object.transit.passengers.initial_transport_payload_created = false;
    }

    let projectile_id = source.weapons.combat_system.fire_projectile(
        Vec3::ZERO,
        Vec3::new(100.0, 0.0, 0.0),
        &crate::game_logic::Weapon::default(),
        object_id,
        None,
        100.0,
    );
    {
        let projectile = source
            .weapons.combat_system
            .projectile_mut(projectile_id)
            .expect("seeded projectile");
        projectile.position = Vec3::new(-0.0, f32::MIN_POSITIVE, 4.0);
        projectile.stream_binding = Some(
            crate::game_logic::combat::ProjectileStreamBinding {
                slot: 1,
                name: "ArchiveWeapon".into(),
            },
        );
        projectile.source_projectile_team_id = Some(0);
        projectile.collision_geometry = Some(crate::game_logic::HostGeometryInfo {
            geom_type: crate::game_logic::HostGeometryType::Sphere,
            height: 2.0,
            major_radius: -0.0,
            minor_radius: f32::MIN_POSITIVE,
            ..Default::default()
        });
    }

    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let lifecycle = &snapshot.objects[&object_id].lifecycle;
    assert!(lifecycle.native_lifecycle.is_some());
    let cprj = &snapshot.combat_projectile.flights;
    assert_eq!(cprj.projectiles.len(), 1);
    assert_eq!(
        cprj.projectiles[0].position_bits[0],
        (-0.0f32).to_bits()
    );

    let save_info = fixture_save_info();
    let archive = encode_snapshot_archive(&snapshot, &save_info);
    let decoded = decode_versioned_archive(&archive);
    assert_eq!(
        decoded.snapshot.combat_projectile,
        snapshot.combat_projectile
    );
    assert_eq!(
        decoded.snapshot.lifecycle_records.partition_continuation,
        snapshot.lifecycle_records.partition_continuation
    );
    assert_eq!(
        decoded.snapshot.objects[&object_id].lifecycle.native_lifecycle,
        lifecycle.native_lifecycle
    );
    assert_eq!(
        encode_snapshot_archive(&decoded.snapshot, &save_info),
        archive,
        "compressed archive must re-encode to exact bits after typed lifecycle decode"
    );

    let mut receiving = GameLogic::new();
    receiving.add_player(Player::new(0, Team::USA, "USA", true));
    receiving.definitions.templates = source.definitions.templates.clone();
    builder
        .restore_from_snapshot(&decoded.snapshot, &mut receiving)
        .unwrap();
    let object = receiving.host_object(object_id).expect("restored object");
    let runtime = object.life.native_lifecycle.as_ref().expect("restored lifecycle");
    assert_eq!(runtime.states.len(), 1);
    assert!(matches!(
        runtime.states[0],
        crate::game_logic::native_lifecycle::NativeLifecycleState::Lifetime {
            die_frame,
            active: true,
        } if die_frame.frame() == 90
    ));
    assert!(!object.transit.passengers.initial_transport_payload_created);
    let restored = receiving.weapons.combat_system.projectiles_snapshot();
    assert_eq!(restored.len(), 1);
    assert_eq!(restored[0].position.x.to_bits(), (-0.0f32).to_bits());
    assert_eq!(restored[0].position.y.to_bits(), f32::MIN_POSITIVE.to_bits());
    assert_eq!(
        restored[0].stream_binding.as_ref().map(|binding| binding.name.as_str()),
        Some("ArchiveWeapon")
    );
    assert_eq!(restored[0].source_projectile_team_id, Some(0));
    assert_eq!(
        restored[0].collision_geometry.unwrap().major_radius.to_bits(),
        (-0.0f32).to_bits()
    );
}

#[test]
fn archive_round_trip_preserves_native_die_and_special_power_owners() {
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::combat::DamageType;
    use crate::game_logic::host_usa_pilot::HostDeathType;
    use crate::game_logic::object::DamageHitContext;

    let mut source = GameLogic::new();
    source.add_player(Player::new(0, Team::USA, "USA", true));

    let mut death_template = ThingTemplate::new("ArchiveHelicopter");
    death_template.body.body_kind = Some(crate::game_logic::thing::BodyKind::Active);
    death_template.set_health(100.0);
    death_template.modules.native_die_declarations = Some(
        crate::game_logic::native_die_definition::bind(&[
            crate::assets::ini_parser::BehaviorModuleDefinition {
                class_name: "HelicopterSlowDeathBehavior".into(),
                module_tag: Some("ArchiveRotorDeath".into()),
                attributes: [("DestructionDelay".to_string(), "1000".to_string())]
                    .into_iter()
                    .collect(),
            },
        ])
        .into_boxed_slice(),
    );
    source
        .definitions.templates
        .insert("ArchiveHelicopter".to_string(), death_template);
    let slow_id = source
        .create_object("ArchiveHelicopter", Team::USA, Vec3::ZERO)
        .expect("helicopter slow-death object");
    let removal_id = source
        .create_object("ArchiveHelicopter", Team::USA, Vec3::new(20.0, 0.0, 0.0))
        .expect("pending-removal object");

    let mut power_template = ThingTemplate::new("ArchivePower");
    power_template.set_health(100.0);
    power_template
        .powers.special_power_modules
        .push(crate::game_logic::SpecialPowerModuleMetadata {
            source_index: 3,
            module_tag: Some("ArchivePowerModule".into()),
            module_kind: crate::game_logic::SpecialPowerModuleKind::OclSpecialPower,
            special_power_template: "SpecialPowerParticleCannon".into(),
            special_power_template_id: 3,
            command_power: Some(SpecialPowerType::ParticleCannon),
            reload_time_frames: 300,
            required_science: None,
            public_timer: true,
            shared_n_sync: true,
            shortcut_power: false,
            update_module_starts_attack: false,
            starts_paused: false,
            scripted_special_power_only: false,
            cash_bounty: None,
            reference_object: None,
});
    source
        .definitions.templates
        .insert("ArchivePower".to_string(), power_template);
    let power_id = source
        .create_object("ArchivePower", Team::USA, Vec3::new(40.0, 0.0, 0.0))
        .expect("special-power object");

    source
        .apply_owned_damage(
            slow_id,
            1000.0,
            None,
            DamageType::Unresistable,
            HostDeathType::Normal,
            None,
            &DamageHitContext::default(),
        )
        .unwrap();
    {
        let object = source.host_object_mut(slow_id).expect("slow-death object");
        let flight = object
            .life.native_die_runtime
            .slow_death
            .as_mut()
            .expect("seeded slow death")
            .helicopter
            .as_mut()
            .expect("seeded helicopter continuation");
        flight.forward_angle = -0.0;
        flight.forward_speed = f32::MIN_POSITIVE;
        flight.self_spin = f32::from_bits(0x3f80_0001);
        flight.spin_towards_maximum = false;
        flight.last_spin_update = 37;
        flight.blade_frames = 91;
        flight.hit_ground = None;
        flight.retired = false;
    }
    source.destroy_object(removal_id).unwrap();
    assert!(
        source
            .pending_object_removal_snapshot()
            .iter()
            .any(|row| row.id == removal_id && !row.needs_death_effects())
    );

    if let Some(player) = source.get_player_mut(0) {
        player.reset_shared_special_power_timer(&SpecialPowerType::ParticleCannon, 77.5);
        player
            .authored_special_power_timers
            .insert("specialpowerparticlecannon".into(), -0.0);
    }
    {
        let object = source.host_object_mut(power_id).expect("power object");
        object.set_special_power_ready_seconds(&SpecialPowerType::ParticleCannon, 12.5);
        object.pause_special_power_countdown(&SpecialPowerType::ParticleCannon, true);
        object.pause_special_power_countdown(&SpecialPowerType::ParticleCannon, true);
        object.set_special_power_ready_seconds(&SpecialPowerType::SpySatellite, f32::MIN_POSITIVE);
        object.abilities.special_powers.paused.insert(SpecialPowerType::SpySatellite, 16_777_219);
        object.abilities.special_powers.authored_special_power_timers.get_mut(&3).unwrap().1 = 16_777_217;
        object.abilities.special_powers.authored_public_timer_registered.insert(3);
        object.abilities.special_powers.authored_public_timer_hidden_by_science.insert(3);
    }

    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let slow = snapshot.objects[&slow_id].native_die.runtime.slow_death
        .expect("seeded slow-death continuation");
    let helicopter = slow.helicopter.expect("seeded helicopter state");
    assert_eq!(helicopter.forward_angle.to_bits(), (-0.0f32).to_bits());
    assert_eq!(helicopter.forward_speed.to_bits(), f32::MIN_POSITIVE.to_bits());
    assert_eq!(helicopter.self_spin.to_bits(), 0x3f80_0001);
    assert!(
        snapshot.pending_object_removals
            .iter()
            .any(|row| row.id == removal_id && !row.needs_death_effects())
    );

    let player = snapshot.players.iter().find(|player| player.id == 0).unwrap();
    assert_eq!(
        player.shared_special_power_cooldowns[&SpecialPowerType::ParticleCannon].to_bits(),
        77.5f32.to_bits()
    );
    assert_eq!(
        player.authored_special_power_timers["specialpowerparticlecannon"].to_bits(),
        (-0.0f32).to_bits()
    );
    let behaviors = &snapshot.objects[&power_id].lifecycle.behaviors;
    let power = behaviors.special_power_cooldowns.as_ref().expect("Object power record");
    assert_eq!(
        power.per_power[&SpecialPowerType::SpySatellite].to_bits(),
        f32::MIN_POSITIVE.to_bits()
    );
    assert_eq!(power.paused[&SpecialPowerType::SpySatellite], 16_777_219);
    assert!(power.public_timer_registrations[&3]);
    let authored_timers = behaviors.authored_special_power_timers.as_ref().unwrap();
    assert_eq!(authored_timers[&3], (12.5, 16_777_217));

    let save_info = fixture_save_info();
    let archive = encode_snapshot_archive(&snapshot, &save_info);
    let decoded = decode_versioned_archive(&archive);
    assert_eq!(
        encode_snapshot_archive(&decoded.snapshot, &save_info),
        archive,
        "compressed archive must re-encode to exact bits after typed lifecycle decode"
    );

    let mut receiving = GameLogic::new();
    receiving.add_player(Player::new(0, Team::USA, "USA", true));
    receiving.definitions.templates = source.definitions.templates.clone();
    builder
        .restore_from_snapshot(&decoded.snapshot, &mut receiving)
        .unwrap();
    let restored_slow = receiving
        .host_object(slow_id)
        .expect("restored slow-death object");
    let restored_flight = restored_slow
        .life.native_die_runtime
        .slow_death
        .expect("restored slow death")
        .helicopter
        .expect("restored helicopter continuation");
    assert_eq!(restored_flight.forward_angle.to_bits(), (-0.0f32).to_bits());
    assert_eq!(
        restored_flight.forward_speed.to_bits(),
        f32::MIN_POSITIVE.to_bits()
    );
    assert_eq!(restored_flight.self_spin.to_bits(), 0x3f80_0001);
    assert_eq!(restored_flight.last_spin_update, 37);
    assert_eq!(restored_flight.blade_frames, 91);
    assert!(
        receiving
            .pending_object_removal_snapshot()
            .iter()
            .any(|row| row.id == removal_id && !row.needs_death_effects())
    );

    let player = receiving.get_player(0).expect("restored player");
    assert_eq!(
        player
            .shared_special_power_cooldowns
            .get(&SpecialPowerType::ParticleCannon)
            .map(|value| value.to_bits()),
        Some(77.5f32.to_bits())
    );
    assert_eq!(
        player
            .authored_special_power_timers
            .get("specialpowerparticlecannon")
            .map(|value| value.to_bits()),
        Some((-0.0f32).to_bits())
    );
    let power = receiving
        .host_object(power_id)
        .expect("restored power object");
    assert_eq!(
        power
            .abilities.special_powers.cooldowns
            .get(&SpecialPowerType::SpySatellite)
            .map(|value| value.to_bits()),
        Some(f32::MIN_POSITIVE.to_bits())
    );
    assert_eq!(
        power
            .abilities.special_powers.paused
            .get(&SpecialPowerType::SpySatellite),
        Some(&16_777_219)
    );
    assert_eq!(
        power
            .abilities.special_powers.authored_special_power_timers
            .get(&3)
            .map(|(remaining, paused)| { (remaining.to_bits(), *paused) }),
        Some((12.5f32.to_bits(), 16_777_217))
    );
    assert!(power.abilities.special_powers.authored_public_timer_registered.contains(&3));
    assert!(power.abilities.special_powers.authored_public_timer_hidden_by_science.contains(&3));
}

#[test]
fn btry_archive_round_trip_uses_typed_record_without_legacy_frame() {
    let mut source = GameLogic::new();
    for name in [
        "ArchiveBoobyStructure",
        "ArchiveBoobyPlanter",
        "ArchiveBoobyCharge",
    ] {
        source
            .definitions.templates
            .insert(name.to_string(), ThingTemplate::new(name));
    }
    source.add_player(Player::new(0, Team::GLA, "GLA", true));
    let structure_id = source
        .create_object("ArchiveBoobyStructure", Team::GLA, Vec3::new(40.0, 0.0, 12.0))
        .expect("booby-trapped structure");
    let planter_id = source
        .create_object("ArchiveBoobyPlanter", Team::GLA, Vec3::new(34.0, 0.0, 12.0))
        .expect("booby-trap planter");
    let charge_id = source
        .create_object("ArchiveBoobyCharge", Team::GLA, Vec3::new(40.0, 0.0, 12.0))
        .expect("booby-trap charge");

    let mut registry = crate::game_logic::host_booby_trap::HostBoobyTrapRegistry::new();
    registry.install(
        structure_id,
        planter_id,
        Team::GLA,
        30,
        8.0,
        Some(charge_id),
    );
    registry.record_upgrade_applied(1);
    registry.record_detonation(2, true, false);
    {
        let plant = registry.plant_mut(structure_id).expect("seeded plant");
        plant.geometry_radius = 1.0e-42f32;
        plant.plant_x = -0.0;
        plant.plant_z = f32::MIN_POSITIVE;
        plant.next_ping_frame = Some(41);
    }
    source.restore_booby_traps(registry.with_spawned_count(3));
    source
        .host_object_mut(structure_id)
        .expect("structure")
        .set_status_booby_trapped(true);

    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let typed = snapshot
        .lifecycle_records
        .booby_traps
        .clone()
        .expect("typed BTRY record");
    let btry = &typed;
    assert_eq!(btry.plants.len(), 1);
    let plant = &btry.plants[0];
    assert_eq!(plant.structure_id, structure_id);
    assert_eq!(plant.planter_id, planter_id);
    assert_eq!(plant.charge_object_id, Some(charge_id));
    assert_eq!(plant.geometry_radius_bits, 1.0e-42f32.to_bits());
    assert_eq!(plant.plant_x_bits, (-0.0f32).to_bits());
    assert_eq!(plant.plant_z_bits, f32::MIN_POSITIVE.to_bits());
    assert_eq!(plant.next_ping_frame, Some(41));
    assert_eq!(btry.last_plant_frames.len(), 1);
    assert_eq!(btry.last_plant_frames[0].planter_id, planter_id);
    assert_eq!(btry.last_plant_frames[0].plant_frame, 30);
    assert_eq!(btry.plants_total, 1);
    assert_eq!(btry.detonations_total, 1);
    assert_eq!(btry.units_hit_total, 2);
    assert_eq!(btry.capture_triggers, 1);
    assert_eq!(btry.death_triggers, 0);
    assert_eq!(btry.upgrades_applied, 1);
    assert_eq!(btry.objects_spawned, 3);
    assert_eq!(btry.trapped_ids, vec![structure_id.0]);

    let save_info = fixture_save_info();
    let archive = encode_snapshot_archive(&snapshot, &save_info);
    let decoded = decode_versioned_archive(&archive);
    assert_eq!(
        decoded.snapshot.lifecycle_records.booby_traps,
        snapshot.lifecycle_records.booby_traps
    );
    assert_eq!(
        encode_snapshot_archive(&decoded.snapshot, &save_info),
        archive,
        "compressed archive must re-encode to exact bits after typed BTRY decode"
    );

    let mut receiving = GameLogic::new();
    receiving.add_player(Player::new(0, Team::GLA, "GLA", true));
    receiving.definitions.templates = source.definitions.templates.clone();
    builder
        .restore_from_snapshot(&decoded.snapshot, &mut receiving)
        .unwrap();
    let restored = receiving.booby_trap_registry();
    let plant = restored.plant(structure_id).expect("restored plant");
    assert_eq!(plant.planter_id, planter_id);
    assert_eq!(plant.charge_object_id, Some(charge_id));
    assert_eq!(plant.geometry_radius.to_bits(), 1.0e-42f32.to_bits());
    assert_eq!(plant.plant_x.to_bits(), (-0.0f32).to_bits());
    assert_eq!(plant.plant_z.to_bits(), f32::MIN_POSITIVE.to_bits());
    assert_eq!(plant.next_ping_frame, Some(41));
    assert_eq!(restored.plants_total, 1);
    assert_eq!(restored.detonations_total, 1);
    assert_eq!(restored.units_hit_total, 2);
    assert_eq!(restored.capture_triggers, 1);
    assert_eq!(restored.death_triggers, 0);
    assert_eq!(restored.upgrades_applied, 1);
    assert_eq!(receiving.booby_trap_objects_spawned(), 3);
    assert!(
        receiving
            .host_object(structure_id)
            .expect("restored structure")
            .status
            .booby_trapped
    );
}
