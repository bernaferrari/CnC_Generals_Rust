use generals_main::command_system::SpecialPowerType;
use generals_main::game_logic::{GameLogic, GameMode, ObjectId, Player, Team};
use generals_main::save_load::{
    SaveLoadError, Snapshot, SnapshotBuilder, WorldSnapshot, XferLoad, XferSave,
    WORLD_SNAPSHOT_BINCODE_VERSION, WORLD_SNAPSHOT_DIRECT_XFER_VERSION,
};
use glam::Vec3;
use std::io::Cursor;

const SOURCE: &str = "ParticleSettingsSource";

fn world(speed: u32, fast: u32, delay: &str) -> (GameLogic, ObjectId) {
    let mut game = GameLogic::new();
    game.admit_object_ini_sources([(
        "ParticleSettings.ini".into(),
        format!(
            "Object {SOURCE}\n KindOf = STRUCTURE SELECTABLE SCORE\n Body = ActiveBody Body\n MaxHealth = 1000\n InitialHealth = 1000\n End\n Behavior = ParticleUplinkCannonUpdate Puc\n  ManualDrivingSpeed = {speed}\n  ManualFastDrivingSpeed = {fast}\n  DoubleClickToFastDriveDelay = {delay}\n End\nEnd\n"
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
    assert_eq!(strike.manual_drive_settings.manual_driving_speed, speed);
    assert_eq!(strike.manual_drive_settings.manual_fast_driving_speed, fast);
    assert_eq!(strike.manual_drive_settings.double_click_to_fast_drive_delay, delay);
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
    let mut bytes = Cursor::new(Vec::new());
    snapshot.xfer(&mut XferSave::new(&mut bytes)).unwrap();
    let mut decoded = WorldSnapshot::default();
    decoded
        .xfer(&mut XferLoad::new(Cursor::new(bytes.into_inner())))
        .unwrap();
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
    let mut reader = XferLoad::new(Cursor::new(37_u32.to_le_bytes()));
    assert!(matches!(
        WorldSnapshot::default().xfer(&mut reader),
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
    assert_eq!(queued_direct.version, WORLD_SNAPSHOT_DIRECT_XFER_VERSION);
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
        first.special_power_strikes().beam_fields()[0].manual_drive_settings.manual_driving_speed,
        90.0
    );
    assert_eq!(
        peer.special_power_strikes().beam_fields()[0].manual_drive_settings.manual_driving_speed,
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

    assert_eq!(peer.special_power_strikes().beam_fields()[0].manual_drive_settings.double_click_to_fast_drive_delay, 6);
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
