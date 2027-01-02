//! Original ParticleUplinkCannon full-vector motion through the native beam route.
use super::*;
use crate::game_logic::special_power_strikes::HostSpecialPowerStrikeRegistryMainExt;
use crate::save_load::{SnapshotBuilder, snapshot::decode_bincode_world_snapshot};

fn isolated(name: &str, run: impl FnOnce()) {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(module_path!(), name, run);
}

fn world(delta: Vec3, raw: u8) -> GameLogic {
    world_mode(delta, raw, true)
}

fn world_mode(delta: Vec3, raw: u8, scripted: bool) -> GameLogic {
    use glam::Vec3 as Coord3D;
    use game_engine::map_data::{MapData, MapWaypoint};
    let mut world = GameLogic::new();
    let mut map = MapData::new();
    map.width = 32;
    map.height = 32;
    map.heightmap = vec![raw; 32 * 32];
    for (id, point) in [(1, Vec3::ZERO), (2, delta), (3, Vec3::new(100., 0., 100.))] {
        map.waypoints.push(MapWaypoint {
            id,
            name: format!("Beam{id}"),
            location: Coord3D::new(point.x, point.z, point.y),
            path_label1: String::new(),
            path_label2: String::new(),
            path_label3: String::new(),
            bi_directional: false,
        });
    }
    map.waypoint_links = vec![(1, 2), (2, 3)];
    let owner = world.services.world_services.terrain();
    assert!(owner.write().unwrap().map_state_mut().admit_geometry(map).unwrap().is_empty());
    world.add_player(Player::new(0, Team::USA, "USA", true));
    let mut template = ThingTemplate::new("BeamSource");
    template.add_kind_of(KindOf::Structure).set_health(5000.);
    world.definitions.templates.insert("BeamSource".into(), template);
    let source = world
        .create_object_for_player("BeamSource", 0, Vec3::new(500., 0., 500.))
        .unwrap();
    if scripted {
        world
            .special_ops.special_power_strikes
            .note_scripted_waypoint_special_power(source, 1);
    }
    let strike = world
        .queue_special_power_strike(
            &crate::command_system::SpecialPowerType::ParticleCannon,
            source,
            Vec3::ZERO,
        )
        .unwrap();
    world
        .special_ops.special_power_strikes
        .record_impact_complete(strike, 0., 0, 0);
    world.timing.frame = world.special_ops.special_power_strikes.beam_fields()[0].spawn_frame;
    // Original component rows begin at the live driving-body boundary, after
    // map admission has legitimately grounded authored waypoint heights.
    // Admit their exact reticle vector through the real public override route.
    // Scripted mode and its next ID survive; manual also being armed does not
    // change the source manual||scripted branch or scripted fast speed.
    let id = world.special_ops.special_power_strikes.beam_fields()[0].id;
    assert!(
        world
            .special_ops.special_power_strikes
            .set_beam_override_destination(id, delta, world.timing.frame)
    );
    let field = &world.special_ops.special_power_strikes.beam_fields()[0];
    assert_eq!(
        field.drive.override_destination.to_array().map(f32::to_bits),
        delta.to_array().map(f32::to_bits),
        "exact original driving-body override input"
    );
    assert_eq!(
        field.drive.current_target_position,
        Vec3::ZERO,
        "exact original driving-body starting input"
    );
    assert!(
        field.drive.manual_target_mode,
        "actual override admission arms manual drive"
    );
    assert_eq!(field.drive.scripted_waypoint_mode, scripted);
    assert_eq!(field.drive.next_dest_waypoint_id, if scripted { 2 } else { 0 });
    world
}

fn next(world: &mut GameLogic) {
    world.timing.frame += 1;
    let _ = world.update_particle_beam_fields();
}

#[test]
fn actual_particle_drive_matches_original_zero_tiny_vertical_equal_and_diagonal_cases() {
    isolated(
        "actual_particle_drive_matches_original_zero_tiny_vertical_equal_and_diagonal_cases",
        || {
            let speed = 40.0_f32 / 30.0;
            // Source x/y/height maps to host x/z/y. Next-link admission is STRICT <.
            for (tag, delta, expected, next_id) in [
                ("zero", Vec3::ZERO, Vec3::new(0., 6.25, 0.), 3),
                (
                    "tiny",
                    Vec3::new(0.000001, 0., 0.),
                    Vec3::new(0.000001, 6.25, 0.),
                    3,
                ),
                (
                    "vertical",
                    Vec3::new(0., 4., 0.),
                    Vec3::new(0., 6.25, 0.),
                    2,
                ),
                (
                    "at_speed",
                    Vec3::new(speed, 0., 0.),
                    Vec3::new(speed, 6.25, 0.),
                    2,
                ),
                (
                    "below_speed",
                    Vec3::new(1., 0., 0.),
                    Vec3::new(1., 6.25, 0.),
                    3,
                ),
                (
                    "diagonal",
                    Vec3::new(3., 12., 4.),
                    Vec3::new((3. / 13.) * speed, 6.25, (4. / 13.) * speed),
                    2,
                ),
            ] {
                let mut owner = world(delta, 10);
                next(&mut owner);
                let field = &owner.special_ops.special_power_strikes.beam_fields()[0];
                assert_eq!(
                    field.drive.next_dest_waypoint_id, next_id,
                    "{tag}: source strict arrival"
                );
                assert_eq!(
                    field.drive.current_target_position.to_array().map(f32::to_bits),
                    expected.to_array().map(f32::to_bits),
                    "{tag}: source divide then scale; horizontal move then ground snap"
                );
                println!(
                    "PARTICLE_DRIVE_CPP {tag} {} {} {} {}",
                    field.drive.current_target_position.x.to_bits(),
                    field.drive.current_target_position.z.to_bits(),
                    field.drive.current_target_position.y.to_bits(),
                    field.drive.next_dest_waypoint_id
                );
            }
        },
    );
}

#[test]
fn actual_manual_particle_drive_uses_full_vector_without_scripted_fast_speed() {
    isolated(
        "actual_manual_particle_drive_uses_full_vector_without_scripted_fast_speed",
        || {
            let mut owner = world_mode(Vec3::new(3., 12., 4.), 10, false);
            next(&mut owner);
            let field = &owner.special_ops.special_power_strikes.beam_fields()[0];
            let speed = 20.0_f32 / 30.;
            let expected = Vec3::new((3. / 13.) * speed, 6.25, (4. / 13.) * speed);
            assert!(!field.drive.scripted_waypoint_mode);
            assert_eq!(
                field.drive.current_target_position.to_array().map(f32::to_bits),
                expected.to_array().map(f32::to_bits)
            );
            assert_eq!(field.drive.next_dest_waypoint_id, 0);
            println!(
                "PARTICLE_DRIVE_CPP manual_diagonal {} {} {} {}",
                field.drive.current_target_position.x.to_bits(),
                field.drive.current_target_position.z.to_bits(),
                field.drive.current_target_position.y.to_bits(),
                field.drive.next_dest_waypoint_id
            );
        },
    );
}

#[test]
fn actual_particle_ground_snap_uses_receiving_map_and_peer_reset_is_inert() {
    isolated(
        "actual_particle_ground_snap_uses_receiving_map_and_peer_reset_is_inert",
        || {
            let delta = Vec3::new(3., 12., 4.);
            let mut a = world(delta, 10);
            let mut b = world(delta, 30);
            let foreign = gamelogic::system::engine_stores::new_world_services();
            let foreign_owner = foreign.terrain();
            let held = foreign_owner.write().unwrap();
            gamelogic::system::engine_stores::with_world_services(&foreign, || {
                next(&mut a);
                next(&mut b);
                assert_eq!(
                    a.special_ops.special_power_strikes.beam_fields()[0]
                        .drive.current_target_position
                        .y,
                    6.25
                );
                assert_eq!(
                    b.special_ops.special_power_strikes.beam_fields()[0]
                        .drive.current_target_position
                        .y,
                    18.75
                );
                let before = b.special_ops.special_power_strikes.beam_fields()[0].drive.current_target_position;
                next(&mut a);
                assert_eq!(
                    b.special_ops.special_power_strikes.beam_fields()[0].drive.current_target_position,
                    before
                );
                b.reset();
                next(&mut a);
                assert_eq!(
                    a.special_ops.special_power_strikes.beam_fields()[0]
                        .drive.current_target_position
                        .y,
                    6.25
                );
            });
            drop(held);
        },
    );
}

#[test]
fn encoded_particle_drive_continues_full_vector_and_receiving_ground_after_restore() {
    isolated(
        "encoded_particle_drive_continues_full_vector_and_receiving_ground_after_restore",
        || {
            let delta = Vec3::new(3., 12., 4.);
            let mut source = world(delta, 10);
            next(&mut source);
            // `next` executes only the beam module, not the frame's physical
            // removal phase. The synthetic view currently has an active body;
            // retain that separately tracked content gap instead of snapshotting
            // a dead object whose pending removal is deliberately not serialized.
            let view = source.special_ops.special_power_strikes.view_objects()[0]
                .object_id
                .expect("actual special-power view object");
            assert_eq!(
                source.objects[&view].identity.template_name,
                "SpecialPowerViewObject"
            );
            assert!(!source.objects[&view].is_alive());
            assert_eq!(
                source
                    .objects_to_destroy
                    .iter()
                    .map(|event| event.id)
                    .collect::<Vec<_>>(),
                vec![view],
                "only the synthetic target view awaits this frame's removal phase"
            );
            let beam = &source.special_ops.special_power_strikes.beam_fields()[0];
            let caster = beam.source_object;
            assert!(source.objects[&caster].is_alive());
            assert_eq!(beam.drive.current_target_position.y, 6.25);
            source.process_destroy_list();
            assert!(!source.has_pending_object_removals());
            assert!(!source.objects.contains_key(&view));
            assert!(source.objects[&caster].is_alive());
            assert_eq!(source.special_ops.special_power_strikes.beam_fields().len(), 1);
            let builder = SnapshotBuilder::new();
            let snapshot = builder.create_world_snapshot(&source).unwrap();
            let encoded = generals_save::codec::encode(&snapshot).unwrap();
            let decoded = decode_bincode_world_snapshot(&encoded).unwrap();
            // Same independently admitted definitions/map and actual team foundation.
            let mut restored = world(delta, 10);
            builder
                .restore_from_snapshot(&decoded, &mut restored)
                .unwrap();
            assert_eq!(
                restored.special_ops.special_power_strikes.beam_fields()[0].drive.current_target_position,
                source.special_ops.special_power_strikes.beam_fields()[0].drive.current_target_position
            );
            for _ in 0..3 {
                next(&mut source);
                next(&mut restored);
                let a = &source.special_ops.special_power_strikes.beam_fields()[0];
                let b = &restored.special_ops.special_power_strikes.beam_fields()[0];
                assert_eq!(a.drive.current_target_position, b.drive.current_target_position);
                assert_eq!(a.drive.override_destination, b.drive.override_destination);
                assert_eq!(a.drive.next_dest_waypoint_id, b.drive.next_dest_waypoint_id);
                assert_eq!(a.drive.last_drive_update_frame, b.drive.last_drive_update_frame);
                assert_eq!(
                    a.drive.manual_drive_distance_total.to_bits(),
                    b.drive.manual_drive_distance_total.to_bits()
                );
            }
        },
    );
}

#[test]
fn encoded_particle_swath_continues_with_captured_settings() {
    isolated("encoded_particle_swath_continues_with_captured_settings", || {
        let mut source = world(Vec3::new(3., 12., 4.), 10);
        let settings = crate::game_logic::special_power_strikes::ParticleSwathSettings {
            swath_of_death_distance: 250.0,
            swath_of_death_amplitude: 150.0,
        };
        let field = &mut source.special_ops.special_power_strikes.beam_fields[0];
        field.drive.manual_target_mode = false;
        field.drive.scripted_waypoint_mode = false;
        field.uplink_settings.swath = settings;
        next(&mut source);
        source.process_destroy_list();
        let builder = SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).unwrap();
        let encoded = generals_save::codec::encode(&snapshot).unwrap();
        let decoded = decode_bincode_world_snapshot(&encoded).unwrap();
        let mut restored = world(Vec3::new(3., 12., 4.), 10);
        builder.restore_from_snapshot(&decoded, &mut restored).unwrap();
        assert_eq!(restored.special_ops.special_power_strikes.beam_fields()[0].uplink_settings.swath, settings);
        for _ in 0..3 {
            next(&mut source);
            next(&mut restored);
            assert_eq!(
                source.special_ops.special_power_strikes.beam_fields()[0].drive.current_target_position,
                restored.special_ops.special_power_strikes.beam_fields()[0].drive.current_target_position,
            );
        }
    });
}

fn swath_world(raw: u8) -> GameLogic {
    let mut owner = GameLogic::new();
    let mut map = game_engine::map_data::MapData::new();
    map.width = 32;
    map.height = 32;
    map.heightmap = vec![raw; 32 * 32];
    assert!(
        owner
            .services.world_services
            .terrain()
            .write()
            .unwrap()
            .map_state_mut().admit_geometry(map).unwrap()
            .is_empty()
    );
    owner.add_player(Player::new(0, Team::USA, "USA", true));
    let mut template = ThingTemplate::new("SwathSource");
    template.add_kind_of(KindOf::Structure).set_health(5000.);
    owner.definitions.templates.insert("SwathSource".into(), template);
    let ground = raw as f32 * 0.625;
    let source = owner
        .create_object_for_player("SwathSource", 0, Vec3::new(20., ground, 30.))
        .unwrap();
    owner
        .special_ops.special_power_strikes
        .note_script_fired_special_power(source);
    let strike = owner
        .queue_special_power_strike(
            &crate::command_system::SpecialPowerType::ParticleCannon,
            source,
            Vec3::new(130., ground, 120.),
        )
        .unwrap();
    owner
        .special_ops.special_power_strikes
        .record_impact_complete(strike, 0., 0, 0);
    owner.timing.frame = owner.special_ops.special_power_strikes.beam_fields()[0].spawn_frame;
    assert!(!owner.special_ops.special_power_strikes.beam_fields()[0].drive.manual_target_mode);
    assert!(!owner.special_ops.special_power_strikes.beam_fields()[0].drive.scripted_waypoint_mode);
    owner
}

#[test]
fn actual_nonmanual_particle_target_uses_receiving_deformation_and_peer_reset() {
    isolated(
        "actual_nonmanual_particle_target_uses_receiving_deformation_and_peer_reset",
        || {
            let mut first = swath_world(40);
            let mut peer = swath_world(90);
            let _ = first.update_particle_beam_fields();
            let _ = peer.update_particle_beam_fields();
            let first_target = first.special_ops.special_power_strikes.beam_fields()[0].drive.current_target_position;
            let peer_target = peer.special_ops.special_power_strikes.beam_fields()[0].drive.current_target_position;
            assert_eq!(first_target.y, 25.);
            assert_eq!(peer_target.y, 56.25);
            assert_eq!(
                first.special_ops.special_power_strikes.beam_fields()[0].pulse.last_swath_position,
                first_target
            );
            assert_eq!(
                first.special_ops.special_power_strikes.beam_fields()[0].scorch.last_scorch_position,
                first_target
            );
            assert_eq!(
                first.special_ops.special_power_strikes.remnant_fields()[0].position,
                first_target
            );
            assert_eq!(
                peer.special_ops.special_power_strikes.beam_fields()[0].scorch.last_scorch_position,
                peer_target
            );
            {
                let mut terrain = first.services.world_services.terrain().write().unwrap();
                for y in 0..32 {
                    for x in 0..32 {
                        terrain.set_raw_map_height_with_effects(x, y, 0, &mut |_| {});
                    }
                }
            }
            // Same-frame effects keep the earlier canonical target even after a
            // terrain callback. The next live frame admits the changed ground.
            let _ = first.update_particle_beam_fields();
            assert_eq!(
                first.special_ops.special_power_strikes.beam_fields()[0].drive.current_target_position,
                first_target
            );
            next(&mut first);
            assert_eq!(
                first.special_ops.special_power_strikes.beam_fields()[0]
                    .drive.current_target_position
                    .y,
                0.
            );
            assert_eq!(
                peer.special_ops.special_power_strikes.beam_fields()[0].drive.current_target_position,
                peer_target
            );
            peer.reset();
            next(&mut first);
            assert_eq!(
                first.special_ops.special_power_strikes.beam_fields()[0]
                    .drive.current_target_position
                    .y,
                0.
            );
        },
    );
}

#[test]
fn encoded_nonmanual_particle_target_continues_canonical_frame_and_ground() {
    isolated(
        "encoded_nonmanual_particle_target_continues_canonical_frame_and_ground",
        || {
            let mut source = swath_world(60);
            let _ = source.update_particle_beam_fields();
            next(&mut source);
            source.process_destroy_list();
            assert!(!source.has_pending_object_removals());
            let builder = SnapshotBuilder::new();
            let snapshot = builder.create_world_snapshot(&source).unwrap();
            let encoded = generals_save::codec::encode(&snapshot).unwrap();
            let decoded = decode_bincode_world_snapshot(&encoded).unwrap();
            let mut restored = swath_world(60);
            builder
                .restore_from_snapshot(&decoded, &mut restored)
                .unwrap();
            assert_eq!(
                restored.special_ops.special_power_strikes.beam_fields()[0].drive.current_target_position,
                source.special_ops.special_power_strikes.beam_fields()[0].drive.current_target_position
            );
            assert_eq!(
                restored.special_ops.special_power_strikes.beam_fields()[0].drive.last_drive_update_frame,
                source.special_ops.special_power_strikes.beam_fields()[0].drive.last_drive_update_frame
            );
            let _ = restored.update_particle_beam_fields();
            assert_eq!(
                restored.special_ops.special_power_strikes.beam_fields()[0].drive.current_target_position,
                source.special_ops.special_power_strikes.beam_fields()[0].drive.current_target_position
            );
            for _ in 0..12 {
                next(&mut source);
                next(&mut restored);
                let a = &source.special_ops.special_power_strikes.beam_fields()[0];
                let b = &restored.special_ops.special_power_strikes.beam_fields()[0];
                assert_eq!(a.drive.current_target_position, b.drive.current_target_position);
                assert_eq!(a.drive.last_drive_update_frame, b.drive.last_drive_update_frame);
                assert_eq!(a.pulse.last_swath_position, b.pulse.last_swath_position);
                assert_eq!(a.scorch.last_scorch_position, b.scorch.last_scorch_position);
                assert_eq!(a.pulse.next_tick_frame, b.pulse.next_tick_frame);
                assert_eq!(a.scorch.next_scorch_frame, b.scorch.next_scorch_frame);
                assert_eq!(a.drive.current_target_position.y, 37.5);
                assert_eq!(
                    source
                        .special_ops.special_power_strikes
                        .remnant_fields()
                        .iter()
                        .map(|field| field.position)
                        .collect::<Vec<_>>(),
                    restored
                        .special_ops.special_power_strikes
                        .remnant_fields()
                        .iter()
                        .map(|field| field.position)
                        .collect::<Vec<_>>()
                );
            }
        },
    );
}

fn authored_swath_world(distance: u32, amplitude: u32) -> (GameLogic, ObjectId) {
    let mut world = GameLogic::new();
    let mut map = game_engine::map_data::MapData::new();
    map.width = 32;
    map.height = 32;
    map.heightmap = vec![10; 32 * 32];
    assert!(world.services.world_services.terrain().write().unwrap().map_state_mut().admit_geometry(map).unwrap().is_empty());
    let ini = format!(
        "Object AuthoredSwathCannon\nKindOf = STRUCTURE\nGeometry = BOX\nGeometryMajorRadius = 20\nGeometryMinorRadius = 10\nGeometryHeight = 30\nBody = ActiveBody BodyTag\nMaxHealth = 5000\nInitialHealth = 5000\nEnd\nBehavior = ParticleUplinkCannonUpdate PUCTag\nSwathOfDeathDistance = {distance}\nSwathOfDeathAmplitude = {amplitude}\nEnd\nEnd\n\
         Object SwathVictim\nKindOf = VEHICLE\nGeometry = BOX\nGeometryMajorRadius = 4\nGeometryMinorRadius = 4\nGeometryHeight = 4\nBody = ActiveBody BodyTag\nMaxHealth = 5000\nInitialHealth = 5000\nEnd\nEnd"
    );
    let content = crate::assets::ReceivingObjectContent::from_sources([
        ("authored-swath-gameplay.ini".to_owned(), ini),
    ]).unwrap();
    world.admit_receiving_module_content(content).unwrap();
    world.add_player(Player::new(0, Team::USA, "USA", true));
    let source = world.create_object_for_player(
        "AuthoredSwathCannon", 0, Vec3::new(20., 6.25, 30.),
    ).unwrap();
    (world, source)
}

#[test]
fn authored_swath_fires_damages_and_survives_save_without_peer_leak() {
    isolated("authored_swath_fires_damages_and_survives_save_without_peer_leak", || {
        let (mut first, first_source) = authored_swath_world(250, 150);
        let (mut peer, peer_source) = authored_swath_world(80, 10);
        assert_eq!(first_source, peer_source);
        for (world, source) in [(&mut first, first_source), (&mut peer, peer_source)] {
            world.special_ops.special_power_strikes.note_script_fired_special_power(source);
            let id = world.queue_special_power_strike(
                &crate::command_system::SpecialPowerType::ParticleCannon,
                source,
                Vec3::new(130., 6.25, 120.),
            ).unwrap();
            world.timing.frame = world.special_ops.special_power_strikes.get(id).unwrap().impact_frame;
            world.update_special_power_strikes().unwrap();
            assert_eq!(world.special_ops.special_power_strikes.beam_fields().len(), 1);
            for _ in 0..20 {
                world.timing.frame += 1;
                world.update_particle_beam_fields().unwrap();
            }
        }
        let first_pos = first.special_ops.special_power_strikes.beam_fields()[0].drive.current_target_position;
        let peer_pos = peer.special_ops.special_power_strikes.beam_fields()[0].drive.current_target_position;
        assert_ne!(first_pos, peer_pos);
        let first_victim = first.create_object("SwathVictim", Team::GLA, first_pos).unwrap();
        let peer_victim = peer.create_object("SwathVictim", Team::GLA, peer_pos).unwrap();
        assert_eq!(first_victim, peer_victim);
        for (world, victim) in [(&mut first, first_victim), (&mut peer, peer_victim)] {
            let before = world.objects[&victim].active_body_ledger.health.current;
            for _ in 0..4 {
                world.timing.frame += 1;
                world.update_particle_beam_fields().unwrap();
            }
            assert!(world.objects[&victim].active_body_ledger.health.current < before);
            world.process_destroy_list();
        }
        let builder = SnapshotBuilder::new();
        let restore = |source: &GameLogic, distance, amplitude| {
            let snapshot = builder.create_world_snapshot(source).unwrap();
            let encoded = generals_save::codec::encode(&snapshot).unwrap();
            let decoded = decode_bincode_world_snapshot(&encoded).unwrap();
            let (mut result, _) = authored_swath_world(distance, amplitude);
            builder.restore_from_snapshot(&decoded, &mut result).unwrap();
            result
        };
        let mut first_restored = restore(&first, 250, 150);
        let mut peer_restored = restore(&peer, 80, 10);
        for _ in 0..6 {
            for world in [&mut first, &mut peer, &mut first_restored, &mut peer_restored] {
                world.timing.frame += 1;
                world.update_particle_beam_fields().unwrap();
            }
            for (original, restored, victim) in [
                (&first, &first_restored, first_victim),
                (&peer, &peer_restored, peer_victim),
            ] {
                let a = &original.special_ops.special_power_strikes.beam_fields()[0];
                let b = &restored.special_ops.special_power_strikes.beam_fields()[0];
                assert_eq!(a.uplink_settings.swath, b.uplink_settings.swath);
                assert_eq!(a.drive.current_target_position, b.drive.current_target_position);
                assert_eq!(a.pulse.last_swath_position, b.pulse.last_swath_position);
                assert_eq!(original.objects[&victim].active_body_ledger.health.current, restored.objects[&victim].active_body_ledger.health.current);
            }
            assert_ne!(
                first_restored.special_ops.special_power_strikes.beam_fields()[0].drive.current_target_position,
                peer_restored.special_ops.special_power_strikes.beam_fields()[0].drive.current_target_position,
            );
        }
    });
}

// Opt-in because retail assets are not distributable. From GeneralsRust/Code/Main:
// c++ -std=c++17 -O0 -ffp-contract=off scripts/cpp_oracles/particle_drive/swath.cpp -o /tmp/puc-swath
// PUC_RETAIL_BIG="/path/to/Zero Hour/Data/INIZH.big" PUC_SWATH_ORACLE=/tmp/puc-swath \
// cargo test retail_particle_swath_production_matches_original -- --ignored --nocapture
#[test]
#[ignore = "requires the integrator's retail INIZH.big and compiled C++ witness"]
fn retail_particle_swath_production_matches_original() {
    use std::io::Write;
    use std::process::{Command, Stdio};

    // The shared isolation helper selects a non-ignored child. This test is
    // intentionally ignored, so launch its exact child with --ignored first;
    // the helper then installs the same child-owned services as other tests.
    let name = "retail_particle_swath_production_matches_original";
    let exact = format!("{}::{name}", module_path!().split_once("::").unwrap().1);
    const CHILD: &str = "GENERALS_OBJECT_POSE_OWNER_CHILD";
    if std::env::var(CHILD).ok().as_deref() != Some(exact.as_str()) {
        let output = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", &exact, "--ignored", "--nocapture", "--test-threads=1"])
            .env(CHILD, &exact)
            .output()
            .expect("spawn ignored retail swath regression");
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "retail swath child failed: {stdout}\n{stderr}");
        assert!(stdout.contains("1 passed; 0 failed"), "retail swath child ran no regression: {stdout}\n{stderr}");
        print!("{stdout}");
        return;
    }

    isolated("retail_particle_swath_production_matches_original", || {
        let archive = std::fs::read(std::env::var_os("PUC_RETAIL_BIG").expect("PUC_RETAIL_BIG"))
            .expect("read retail INIZH.big");
        assert!(archive.len() >= 16 && (&archive[..4] == b"BIGF" || &archive[..4] == b"BIG4"));
        let u32_be = |bytes: &[u8]| u32::from_be_bytes(bytes.try_into().unwrap()) as usize;
        let count = u32_be(&archive[8..12]);
        let mut cursor = 16;
        let mut member = None;
        for _ in 0..count {
            let offset = u32_be(&archive[cursor..cursor + 4]);
            let size = u32_be(&archive[cursor + 4..cursor + 8]);
            cursor += 8;
            let end = cursor + archive[cursor..].iter().position(|&b| b == 0).unwrap();
            let name = std::str::from_utf8(&archive[cursor..end]).unwrap();
            cursor = end + 1;
            if name.eq_ignore_ascii_case("Data\\INI\\Object\\FactionBuilding.ini") {
                member = Some(&archive[offset..offset.checked_add(size).unwrap()]);
                break;
            }
        }
        let source = std::str::from_utf8(member.expect("retail FactionBuilding.ini member")).unwrap();
        // Admit the cannon's complete retail build-prerequisite closure. Each
        // object remains the actual archive text, including its own modules.
        let sources = [
            "AmericaPowerPlant",
            "AmericaSupplyCenter",
            "AmericaWarFactory",
            "AmericaAirfield",
            "AmericaStrategyCenter",
            "AmericaParticleCannonUplink",
        ].into_iter().map(|name| {
            let header = format!("\nObject {name}\r\n");
            let start = source.find(&header).unwrap_or_else(|| panic!("missing retail object {name}")) + 1;
            let rest = &source[start..];
            let end = rest.find("\nObject ").expect("next retail object") + 1;
            (format!("retail-FactionBuilding-{name}.ini"), rest[..end].to_owned())
        });
        let content = crate::assets::ReceivingObjectContent::from_sources(sources).unwrap();

        let mut retail = GameLogic::new();
        let mut map = game_engine::map_data::MapData::new();
        map.width = 32;
        map.height = 32;
        map.heightmap = vec![10; 32 * 32];
        assert!(retail.services.world_services.terrain().write().unwrap().map_state_mut().admit_geometry(map).unwrap().is_empty());
        retail.admit_receiving_module_content(content).unwrap();
        retail.add_player(Player::new(0, Team::USA, "USA", true));
        let source = retail.create_object_for_player(
            "AmericaParticleCannonUplink", 0, Vec3::new(20., 6.25, 30.),
        ).unwrap();
        let (mut peer, peer_source) = authored_swath_world(80, 10);
        for (world, cannon) in [(&mut retail, source), (&mut peer, peer_source)] {
            world.special_ops.special_power_strikes.note_script_fired_special_power(cannon);
            let strike = world.queue_special_power_strike(
                &crate::command_system::SpecialPowerType::ParticleCannon,
                cannon,
                Vec3::new(130., 6.25, 120.),
            ).unwrap();
            world.timing.frame = world.special_ops.special_power_strikes.get(strike).unwrap().impact_frame;
            world.update_special_power_strikes().unwrap();
            assert_eq!(world.special_ops.special_power_strikes.beam_fields().len(), 1);
        }
        let settings = retail.special_ops.special_power_strikes.beam_fields()[0].uplink_settings.swath;
        assert_eq!((settings.swath_of_death_distance, settings.swath_of_death_amplitude), (200., 50.));
        assert_eq!(
            (peer.special_ops.special_power_strikes.beam_fields()[0].uplink_settings.swath.swath_of_death_distance,
             peer.special_ops.special_power_strikes.beam_fields()[0].uplink_settings.swath.swath_of_death_amplitude),
            (80., 10.)
        );

        for _ in 0..20 {
            for world in [&mut retail, &mut peer] {
                world.timing.frame += 1;
                world.update_particle_beam_fields().unwrap();
            }
        }
        let field = &retail.special_ops.special_power_strikes.beam_fields()[0];
        assert!(!field.drive.manual_target_mode && !field.drive.scripted_waypoint_mode);
        assert!(field.source_axis_set);
        let mut child = Command::new(std::env::var_os("PUC_SWATH_ORACLE").expect("PUC_SWATH_ORACLE"))
            .stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().expect("run swath witness");
        writeln!(child.stdin.take().unwrap(), "{} {} {} {} {} {} {} {} {} {} {}",
            field.source_position.x, field.source_position.z, field.source_position.y,
            field.position.x, field.position.z, field.position.y,
            retail.timing.frame, field.spawn_frame, field.expires_frame,
            settings.swath_of_death_distance, settings.swath_of_death_amplitude,
        ).unwrap();
        let result = child.wait_with_output().unwrap();
        assert!(result.status.success());
        let output = std::str::from_utf8(&result.stdout).unwrap();
        let values: Vec<f32> = output.split_whitespace().map(|s| s.parse().unwrap()).collect();
        assert_eq!(values.len(), 2);
        let actual = field.drive.current_target_position;
        assert!((actual.x - values[0]).abs() < 0.001, "actual {actual:?}, C++ {values:?}");
        assert!((actual.z - values[1]).abs() < 0.001, "actual {actual:?}, C++ {values:?}");
        assert_ne!(actual, peer.special_ops.special_power_strikes.beam_fields()[0].drive.current_target_position);
        println!("retail swath: actual {actual:?}, C++ {values:?}");
    });
}
