use generals_main::command_system::SpecialPowerType;
use generals_main::game_logic::{GameLogic, GameMode, ObjectId, Player, Team};
use generals_main::save_load::{
    SaveLoadError, SnapshotBuilder, WorldSnapshot,
    WORLD_SNAPSHOT_BINCODE_VERSION,
};
use glam::Vec3;

const SOURCE: &str = "ParticleSettingsSource";

fn world(speed: u32, fast: u32, delay: &str) -> (GameLogic, ObjectId) {
    world_with_cannon_fields(speed, fast, delay, "", "")
}

fn world_with_cannon_fields(
    speed: u32,
    fast: u32,
    delay: &str,
    fields: &str,
    extra_objects: &str,
) -> (GameLogic, ObjectId) {
    let mut game = GameLogic::new();
    game.admit_object_ini_sources([(
        "ParticleSettings.ini".into(),
        format!(
            "Object {SOURCE}\n KindOf = STRUCTURE SELECTABLE SCORE\n Body = ActiveBody Body\n MaxHealth = 1000\n InitialHealth = 1000\n End\n Behavior = ParticleUplinkCannonUpdate Puc\n  ManualDrivingSpeed = {speed}\n  ManualFastDrivingSpeed = {fast}\n  DoubleClickToFastDriveDelay = {delay}\n{fields} End\nEnd\n{extra_objects}"
        ),
    )])
    .expect("typed ParticleUplinkCannonUpdate module admitted");
    game.start_new_game(GameMode::SinglePlayer).unwrap();
    game.add_player(Player::new(0, Team::China, "CannonOwner", true));
    let source = game
        .create_object_for_player(SOURCE, 0, Vec3::ZERO)
        .expect("authored cannon source");
    (game, source)
}

fn assert_strike(game: &GameLogic, strike_id: u32, speed: f32, fast: f32, delay: u32) {
    let strike = game
        .special_power_strikes()
        .get(strike_id)
        .expect("queued cannon strike");
    assert_eq!(strike.uplink_settings.manual_drive.manual_driving_speed, speed);
    assert_eq!(strike.uplink_settings.manual_drive.manual_fast_driving_speed, fast);
    assert_eq!(strike.uplink_settings.manual_drive.double_click_to_fast_drive_delay, delay);
}

fn queue(game: &mut GameLogic, source: ObjectId) -> u32 {
    game.queue_special_power_strike(
        &SpecialPowerType::ParticleCannon,
        source,
        Vec3::ZERO,
    )
    .expect("Particle Cannon queued")
}

fn bincode_roundtrip(snapshot: &WorldSnapshot) -> WorldSnapshot {
    let bytes = bincode::serde::encode_to_vec(snapshot, bincode::config::legacy()).unwrap();
    let (decoded, consumed): (WorldSnapshot, usize) =
        bincode::serde::decode_from_slice(&bytes, bincode::config::legacy()).unwrap();
    assert_eq!(consumed, bytes.len());
    decoded
}

fn xfer_roundtrip(snapshot: &mut WorldSnapshot) -> WorldSnapshot {
    let bytes = snapshot.to_bytes().unwrap();
    let mut decoded = WorldSnapshot::from_bytes(&bytes).unwrap();
    decoded
}

fn advance_until_beam(game: &mut GameLogic) {
    for _ in 0..120 {
        game.update();
        if !game.special_power_strikes().beam_fields().is_empty() {
            return;
        }
    }
    panic!("production fixed-step update did not resolve the queued Particle Cannon");
}

#[test]
fn particle_pulse_uses_firing_cannon_rules_after_queued_and_active_restore() {
    use generals_sim::armor::ArmorDefinitions;
    use generals_sim::damage::{CombatDamage, DeathOutcome};
    use std::sync::Arc;

    fn arena(fields: &str) -> (GameLogic, ObjectId) {
        let (mut world, source) = world_with_cannon_fields(
            90,
            240,
            "100ms",
            fields,
            "Object BeamWitness\n KindOf = STRUCTURE\n Body = ActiveBody Body\n MaxHealth = 1000\n InitialHealth = 1000\n End\n ArmorSet\n Conditions = None\n Armor = BeamWitnessArmor\n End\nEnd\n",
        );
        let armor = ArmorDefinitions::load_from_str(
            "Armor BeamWitnessArmor\n Armor = PARTICLE_BEAM 0%\n Armor = FLAME 100%\nEnd\n",
        )
        .unwrap();
        world.admit_armor_definitions(Arc::new(armor));
        (world, source)
    }

    let (mut firing, cannon) = arena(" DamageType = FLAME\n DeathType = POISONED\n");
    let target = Vec3::new(64., 0., 64.);
    let victim = firing
        .create_object_for_player("BeamWitness", 0, target)
        .unwrap();
    firing
        .queue_special_power_strike(&SpecialPowerType::ParticleCannon, cannon, target)
        .unwrap();

    let builder = SnapshotBuilder::new();
    let queued = builder.create_world_snapshot(&firing).unwrap();
    let (mut receiving, other_cannon) = arena(" DamageType = PARTICLE_BEAM\n DeathType = LASERED\n");
    assert_eq!(other_cannon, cannon);
    builder
        .restore_from_snapshot(&bincode_roundtrip(&queued), &mut receiving)
        .unwrap();
    advance_until_beam(&mut receiving);
    assert_eq!(receiving.host_object(victim).unwrap().health.current, 965.);

    receiving.destroy_object(cannon).unwrap();
    receiving.process_destroy_list_if_needed();
    assert!(receiving.host_object(cannon).is_none());
    let active = builder.create_world_snapshot(&receiving).unwrap();
    let (mut resumed, _) = arena(" DamageType = PARTICLE_BEAM\n DeathType = LASERED\n");
    builder
        .restore_from_snapshot(&bincode_roundtrip(&active), &mut resumed)
        .unwrap();
    let beam = &resumed.special_power_strikes().beam_fields()[0];
    assert_eq!(beam.uplink_settings.damage_type, CombatDamage::Flame);
    assert_eq!(beam.uplink_settings.death_type, DeathOutcome::Poisoned);
    let previous_pulses = beam.pulses_made;
    for _ in 0..8 {
        resumed.update();
        if resumed.special_power_strikes().beam_fields()[0].pulses_made > previous_pulses {
            assert_eq!(resumed.host_object(victim).unwrap().health.current, 930.);
            return;
        }
    }
    panic!("restored beam did not pulse after source retirement");
}

#[cfg(not(feature = "game_client"))]
#[test]
fn clientless_particle_beam_uses_receiving_launch_and_ground_hit_sounds() {
    use game_engine::common::ini::ini_fx_list::{FXList, FXNugget, get_fx_list_store_mut};

    const LAUNCH: &str = "FX_AuthoredBeamLaunch";
    const GROUND: &str = "FX_AuthoredBeamGround";
    fn install_catalog(world: &GameLogic, launch: &str, ground: &str) {
        world.with_own_services(|| {
            let mut catalog = get_fx_list_store_mut();
            for (fx, sound) in [(LAUNCH, launch), (GROUND, ground)] {
                let mut list = FXList::new(fx.into());
                list.add_nugget(FXNugget::Sound { name: sound.into() });
                catalog.add_fx_list(list);
            }
        });
    }

    let (mut owner, source) = world_with_cannon_fields(
        90,
        240,
        "100ms",
        &format!(" BeamLaunchFX = {LAUNCH}\n GroundHitFX = {GROUND}\n DelayBetweenLaunchFX = 200ms\n"),
        "",
    );
    let (peer, peer_source) = world(90, 240, "100ms");
    assert_eq!(source, peer_source);
    assert!(owner.select_local_player(Some(0)));
    for (world, launch, ground) in [
        (&owner, "OwnerBeamLaunch", "OwnerBeamGround"),
        (&peer, "PeerBeamLaunch", "PeerBeamGround"),
    ] {
        install_catalog(world, launch, ground);
    }
    owner.with_own_services(|| {
        let services = gamelogic::system::engine_stores::try_active_services().unwrap();
        let shroud = services.shroud_control();
        shroud.init_grid(500., 500.).unwrap();
        shroud.reveal(&Vec3::new(80., 80., 0.), 160., 1).unwrap();
    });

    let target = Vec3::new(64., 0., 64.);
    owner
        .queue_special_power_strike(&SpecialPowerType::ParticleCannon, source, target)
        .expect("queued cannon strike");
    peer.with_own_services(|| {
        advance_until_beam(&mut owner);
        for _ in 0..180 {
            if owner.special_power_strikes().beam_fields()[0].scorch_marks_made != 0 {
                return;
            }
            owner.update();
        }
        panic!("the live cannon never reached its first ground hit");
    });
    let beam = &owner.special_power_strikes().beam_fields()[0];
    let (source_position, scorch_position) = (beam.source_position, beam.last_scorch_position);
    let next_launch = beam.next_launch_fx_frame;
    let initial_launch = beam.spawn_frame;
    let requests = owner.queued_audio_events.drain_requests();
    let sounds = requests
        .iter()
        .filter(|request| request.event_type.starts_with("OwnerBeam"))
        .map(|request| (request.event_type.as_str(), request.position, request.player_index))
        .collect::<Vec<_>>();
    assert_eq!(
        sounds.first(),
        Some(&("OwnerBeamLaunch", Some(source_position), None)),
    );
    assert_eq!(
        sounds.last(),
        Some(&("OwnerBeamGround", Some(scorch_position), None)),
    );
    assert!(
        !requests
            .iter()
            .any(|request| request.event_type.starts_with("PeerBeam"))
    );
    assert!(peer.queued_audio_events.is_empty());
    assert_eq!(next_launch, initial_launch + 6);

    let builder = SnapshotBuilder::new();
    let active = builder.create_world_snapshot(&owner).unwrap();
    let (mut resumed, _) = world(90, 240, "100ms");
    install_catalog(&resumed, "ResumedBeamLaunch", "ResumedBeamGround");
    builder
        .restore_from_snapshot(&bincode_roundtrip(&active), &mut resumed)
        .unwrap();
    resumed.queued_audio_events.drain_requests();
    for _ in 0..7 {
        resumed.update();
        let next_after_update = resumed.special_power_strikes().beam_fields()[0].next_launch_fx_frame;
        let requests = resumed.queued_audio_events.drain_requests();
        let launched = requests.iter().any(|request| request.event_type == "ResumedBeamLaunch");
        if next_after_update == next_launch {
            assert!(!launched);
        } else {
            assert!(launched);
            assert_eq!(next_after_update, next_launch + 6);
            return;
        }
    }
    panic!("restored beam did not refresh its authored launch effect");
}

fn drive_one_step(game: &mut GameLogic, beam_id: u32) -> f32 {
    let frame = game.get_frame();
    assert!(game.special_power_strikes_mut().set_beam_override_destination(
        beam_id,
        Vec3::new(100.0, 0.0, 0.0),
        frame,
    ));
    let before = game
        .special_power_strikes()
        .beam_fields()
        .iter()
        .find(|beam| beam.id == beam_id)
        .unwrap()
        .current_target_position;
    game.update();
    let after = game
        .special_power_strikes()
        .beam_fields()
        .iter()
        .find(|beam| beam.id == beam_id)
        .unwrap()
        .current_target_position;
    after.distance(before)
}

#[test]
fn authored_settings_are_instance_owned_and_survive_queued_and_active_save_paths() {
    let (mut first, first_source) = world(90, 240, "100ms");
    let (mut peer, peer_source) = world(180, 600, "200ms");
    assert_eq!(first_source, peer_source, "worlds deliberately reuse ObjectIds");

    let first_strike = queue(&mut first, first_source);
    let peer_strike = queue(&mut peer, peer_source);
    assert_strike(&first, first_strike, 90.0, 240.0, 3);
    assert_strike(&peer, peer_strike, 180.0, 600.0, 6);

    let builder = SnapshotBuilder::new();
    let mut queued = builder.create_world_snapshot(&first).unwrap();
    assert_eq!(queued.version, WORLD_SNAPSHOT_BINCODE_VERSION);

    // Both readers reject obsolete outer versions before using their settings.
    let mut obsolete = bincode_roundtrip(&queued);
    obsolete.version = 37;
    let mut receiving = world(90, 240, "100ms").0;
    assert!(matches!(
        builder.restore_from_snapshot(&bincode_roundtrip(&obsolete), &mut receiving),
        Err(SaveLoadError::VersionMismatch { actual: 37, .. })
    ));
    assert!(matches!(
        WorldSnapshot::from_bytes(&37_u32.to_le_bytes()),
        Err(SaveLoadError::VersionMismatch { actual: 37, .. })
    ));

    // Both current codecs retain the source settings before impact.
    let queued_bincode = bincode_roundtrip(&queued);
    let mut queued_bincode_world = world(90, 240, "100ms").0;
    builder
        .restore_from_snapshot(&queued_bincode, &mut queued_bincode_world)
        .unwrap();
    assert_strike(&queued_bincode_world, first_strike, 90.0, 240.0, 3);

    let queued_direct = xfer_roundtrip(&mut queued);
    assert_eq!(queued_direct.version, WORLD_SNAPSHOT_BINCODE_VERSION);
    let mut queued_direct_world = world(90, 240, "100ms").0;
    builder
        .restore_from_snapshot(&queued_direct, &mut queued_direct_world)
        .unwrap();
    assert_strike(&queued_direct_world, first_strike, 90.0, 240.0, 3);

    // This is the production GameLogic fixed-step impact route, rather than a
    // test-only registry completion call.
    for game in [
        &mut first,
        &mut peer,
        &mut queued_bincode_world,
        &mut queued_direct_world,
    ] {
        advance_until_beam(game);
    }
    let first_beam = first.special_power_strikes().beam_fields()[0].id;
    let peer_beam = peer.special_power_strikes().beam_fields()[0].id;
    assert_eq!(
        first.special_power_strikes().beam_fields()[0].uplink_settings.manual_drive.manual_driving_speed,
        90.0
    );
    assert_eq!(
        peer.special_power_strikes().beam_fields()[0].uplink_settings.manual_drive.manual_driving_speed,
        180.0
    );

    // The active beam's actual manual movement uses its own captured speed.
    let first_step = drive_one_step(&mut first, first_beam);
    let peer_step = drive_one_step(&mut peer, peer_beam);
    assert!((first_step - 3.0).abs() < 0.001, "first world step: {first_step}");
    assert!((peer_step - 6.0).abs() < 0.001, "peer world step: {peer_step}");

    // A second save after impact carries the active beam sidecar via bincode
    // and direct Xfer; restored beams continue to use their captured settings.
    let mut active = builder.create_world_snapshot(&first).unwrap();
    let active_bincode = bincode_roundtrip(&active);
    let mut active_bincode_world = world(90, 240, "100ms").0;
    builder
        .restore_from_snapshot(&active_bincode, &mut active_bincode_world)
        .unwrap();
    let active_direct = xfer_roundtrip(&mut active);
    let mut active_direct_world = world(90, 240, "100ms").0;
    builder
        .restore_from_snapshot(&active_direct, &mut active_direct_world)
        .unwrap();
    assert_eq!(drive_one_step(&mut first, first_beam), drive_one_step(&mut active_bincode_world, first_beam));
    assert_eq!(drive_one_step(&mut first, first_beam), drive_one_step(&mut active_direct_world, first_beam));

    assert_eq!(peer.special_power_strikes().beam_fields()[0].uplink_settings.manual_drive.double_click_to_fast_drive_delay, 6);
}

#[test]
fn repeated_command_clicks_use_each_worlds_delay_and_survive_active_save() {
    let (mut first, first_source) = world(90, 240, "100ms");
    let (mut peer, peer_source) = world(180, 600, "200ms");
    assert_eq!(first_source, peer_source);
    queue(&mut first, first_source);
    queue(&mut peer, peer_source);
    advance_until_beam(&mut first);
    advance_until_beam(&mut peer);
    let destination = Vec3::new(1000.0, 0.0, 0.0);
    assert!(first.unit_command_set_special_power_overridable_destination(first_source, destination));
    assert!(peer.unit_command_set_special_power_overridable_destination(peer_source, destination));
    for _ in 0..3 {
        first.update();
        peer.update();
    }

    // Three frames is the first world's exclusive boundary, but is inside
    // the second world's six-frame double-click interval.
    assert!(first.unit_command_set_special_power_overridable_destination(first_source, destination));
    assert!(peer.unit_command_set_special_power_overridable_destination(peer_source, destination));
    let first_beam = first.special_power_strikes().beam_fields()[0].clone();
    let peer_beam = peer.special_power_strikes().beam_fields()[0].clone();
    assert_eq!(first_beam.last_driving_click_frame - first_beam.second_last_driving_click_frame, 3);
    assert_eq!(peer_beam.last_driving_click_frame - peer_beam.second_last_driving_click_frame, 3);

    let builder = SnapshotBuilder::new();
    let mut snapshot = builder.create_world_snapshot(&peer).unwrap();
    let restored_snapshot = xfer_roundtrip(&mut snapshot);
    let mut restored = world(180, 600, "200ms").0;
    builder.restore_from_snapshot(&restored_snapshot, &mut restored).unwrap();
    assert_eq!(restored.special_power_strikes().beam_fields()[0].last_driving_click_frame, peer_beam.last_driving_click_frame);
    assert_eq!(restored.special_power_strikes().beam_fields()[0].second_last_driving_click_frame, peer_beam.second_last_driving_click_frame);

    first.update();
    peer.update();
    restored.update();
    let first_after = &first.special_power_strikes().beam_fields()[0];
    let peer_after = &peer.special_power_strikes().beam_fields()[0];
    let restored_after = &restored.special_power_strikes().beam_fields()[0];
    assert!((first_after.current_target_position.distance(first_beam.current_target_position) - 3.0).abs() < 0.001);
    assert!((peer_after.current_target_position.distance(peer_beam.current_target_position) - 20.0).abs() < 0.001);
    assert_eq!(restored_after.current_target_position, peer_after.current_target_position);
}

#[test]
fn omitted_manual_fields_use_receiving_module_defaults() {
    let mut game = GameLogic::new();
    game.admit_object_ini_sources([(
        "ParticleDefaults.ini".into(),
        format!(
            "Object {SOURCE}\n KindOf = STRUCTURE SELECTABLE SCORE\n Body = ActiveBody Body\n MaxHealth = 1000\n InitialHealth = 1000\n End\n Behavior = ParticleUplinkCannonUpdate Puc\n End\nEnd\n"
        ),
    )])
    .unwrap();
    game.start_new_game(GameMode::SinglePlayer).unwrap();
    game.add_player(Player::new(0, Team::China, "CannonOwner", true));
    let source = game.create_object_for_player(SOURCE, 0, Vec3::ZERO).unwrap();
    let strike = queue(&mut game, source);
    // C++ constructor defaults are already in logic-frame units.
    assert_strike(&game, strike, 0.0, 0.0, 500);
}
