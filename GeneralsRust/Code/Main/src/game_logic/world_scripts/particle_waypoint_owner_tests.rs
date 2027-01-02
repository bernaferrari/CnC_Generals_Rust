//! Actual scripted ParticleCannon admission, field handoff and receiving update.
use super::*;
use crate::game_logic::special_power_strikes::HostSpecialPowerStrikeRegistryMainExt;

fn isolated(name: &str, run: impl FnOnce()) {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(module_path!(), name, run);
}

fn map(axis_z: bool, end: (f32, f32)) -> game_engine::map_data::MapData {
    use glam::Vec3 as Coord3D;
    use game_engine::map_data::{MapData, MapWaypoint};
    let mut map = MapData::new();
    map.width = 32;
    map.height = 32;
    map.heightmap = vec![0; 32 * 32];
    let points = if axis_z {
        [(0., 0.), (0., 1.), (0., 50.), end]
    } else {
        [(0., 0.), (1., 0.), (50., 0.), end]
    };
    for (index, (x, y)) in points.into_iter().enumerate() {
        map.waypoints.push(MapWaypoint {
            id: index as u32 + 1,
            name: format!("ParticleWaypoint{index}"),
            location: Coord3D::new(x, y, 0.),
            path_label1: String::new(),
            path_label2: String::new(),
            path_label3: String::new(),
            bi_directional: false,
        });
    }
    map.waypoint_links = vec![(1, 2), (2, 3), (3, 4)];
    map
}

fn admit(world: &mut GameLogic, axis_z: bool, end: (f32, f32)) {
    let owner = world.services.world_services.terrain();
    assert!(
        owner
            .write()
            .unwrap()
            .map_state_mut().admit_geometry(map(axis_z, end)).unwrap()
            .is_empty()
    );
}

fn caster(world: &mut GameLogic) -> ObjectId {
    world.add_player(Player::new(0, Team::USA, "USA", true));
    let mut template = ThingTemplate::new("OwnedParticleCannon");
    template.add_kind_of(KindOf::Structure).set_health(5000.);
    world
        .definitions.templates
        .insert("OwnedParticleCannon".into(), template);
    world
        .create_object_for_player("OwnedParticleCannon", 0, Vec3::new(500., 0., 500.))
        .unwrap()
}

fn queue(world: &mut GameLogic, source: ObjectId, waypoint: u32) -> u32 {
    world
        .special_ops.special_power_strikes
        .note_scripted_waypoint_special_power(source, waypoint);
    world
        .queue_special_power_strike(
            &crate::command_system::SpecialPowerType::ParticleCannon,
            source,
            Vec3::ZERO,
        )
        .unwrap()
}

#[test]
fn actual_scripted_particle_start_and_arrival_use_current_receiving_waypoints() {
    isolated(
        "actual_scripted_particle_start_and_arrival_use_current_receiving_waypoints",
        || {
            let mut a = GameLogic::new();
            let mut b = GameLogic::new();
            admit(&mut a, false, (100., 0.));
            admit(&mut b, true, (0., 100.));
            let aid = caster(&mut a);
            let bid = caster(&mut b);
            assert_eq!(aid, bid);
            let foreign = gamelogic::system::engine_stores::new_world_services();
            let foreign_owner = foreign.terrain();
            let mut held = foreign_owner.write().unwrap();
            held.map_state_mut().admit_geometry(map(false, (250., 250.))).unwrap();
            gamelogic::system::engine_stores::with_world_services(&foreign, || {
                let astrike = queue(&mut a, aid, 1);
                let bstrike = queue(&mut b, bid, 1);
                assert_eq!(
                    a.special_ops.special_power_strikes
                        .get(astrike)
                        .unwrap()
                        .steering.next_dest_waypoint_id,
                    2
                );
                assert_eq!(
                    a.special_ops.special_power_strikes
                        .get(astrike)
                        .unwrap()
                        .steering.waypoint_override,
                    Vec3::new(1., 0., 0.)
                );
                assert_eq!(
                    b.special_ops.special_power_strikes
                        .get(bstrike)
                        .unwrap()
                        .steering.waypoint_override,
                    Vec3::new(0., 0., 1.)
                );
                a.special_ops.special_power_strikes
                    .record_impact_complete(astrike, 0., 0, 0);
                b.special_ops.special_power_strikes
                    .record_impact_complete(bstrike, 0., 0, 0);
                let spawn = a.special_ops.special_power_strikes.beam_fields()[0].spawn_frame;
                assert_eq!(spawn, b.special_ops.special_power_strikes.beam_fields()[0].spawn_frame);
                a.timing.frame = spawn + 1;
                b.timing.frame = spawn + 1;
                let _ = a.update_particle_beam_fields();
                let _ = b.update_particle_beam_fields();
                let af = &a.special_ops.special_power_strikes.beam_fields()[0];
                let bf = &b.special_ops.special_power_strikes.beam_fields()[0];
                assert_eq!(af.drive.next_dest_waypoint_id, 3);
                assert_eq!(bf.drive.next_dest_waypoint_id, 3);
                assert_eq!(af.drive.override_destination, Vec3::new(50., 0., 0.));
                assert_eq!(bf.drive.override_destination, Vec3::new(0., 0., 50.));
                // The old destination vector completes this frame; newly chosen
                // next-link destination only affects the following frame.
                assert_eq!(af.drive.current_target_position, Vec3::new(1., 0., 0.));
                assert_eq!(bf.drive.current_target_position, Vec3::new(0., 0., 1.));
                let peer = bf.clone();
                // Read the receiving chain again on arrival, not a start-time copy.
                admit(&mut a, false, (100., 25.));
                a.timing.frame += 40;
                let _ = a.update_particle_beam_fields();
                // ParticleUplinkCannonUpdate.cpp:532–578 converts authored
                // speed to one logic step. A frame-label jump is one update,
                // never forty unexecuted simulation steps.
                let jumped = &a.special_ops.special_power_strikes.beam_fields()[0];
                assert_eq!(jumped.drive.next_dest_waypoint_id, 3);
                assert_eq!(jumped.drive.override_destination, Vec3::new(50., 0., 0.));
                assert_eq!(jumped.drive.manual_drive_applications, 2);
                assert!((jumped.drive.current_target_position.x - (1. + 40. / 30.)).abs() < 0.00001);
                let after_jump = jumped.drive.current_target_position;
                let _ = a.update_particle_beam_fields();
                assert_eq!(
                    a.special_ops.special_power_strikes.beam_fields()[0].drive.current_target_position,
                    after_jump,
                    "observing the same frame cannot apply another movement step"
                );
                // Execute the remaining real steps to the first arrival,
                // retaining the old-vector/new-destination observation below.
                for step in 1..=36 {
                    a.timing.frame += 1;
                    let _ = a.update_particle_beam_fields();
                    if step < 36 {
                        assert_eq!(
                            a.special_ops.special_power_strikes.beam_fields()[0].drive.next_dest_waypoint_id,
                            3
                        );
                    }
                }
                let af = &a.special_ops.special_power_strikes.beam_fields()[0];
                assert_eq!(af.drive.manual_drive_applications, 38);
                assert_eq!(af.drive.next_dest_waypoint_id, 4);
                assert_eq!(af.drive.override_destination, Vec3::new(100., 0., 25.));
                assert_eq!(af.drive.current_target_position, Vec3::new(50., 0., 0.));
                assert_eq!(
                    b.special_ops.special_power_strikes.beam_fields()[0].drive.current_target_position,
                    peer.drive.current_target_position
                );
                assert_eq!(
                    b.special_ops.special_power_strikes.beam_fields()[0].drive.override_destination,
                    peer.drive.override_destination
                );
                b.reset();
                a.timing.frame += 1;
                let _ = a.update_particle_beam_fields();
                assert_eq!(
                    a.special_ops.special_power_strikes.beam_fields()[0].drive.override_destination,
                    Vec3::new(100., 0., 25.)
                );
            });
            held.map_state_mut().reset();
            drop(held);
            a.timing.frame += 1;
            let _ = a.update_particle_beam_fields();
            assert_eq!(
                a.special_ops.special_power_strikes.beam_fields()[0].drive.next_dest_waypoint_id,
                4
            );
        },
    );
}

#[test]
fn actual_scripted_particle_start_keeps_receiving_terminal_or_missing_waypoint_policy() {
    isolated(
        "actual_scripted_particle_start_keeps_receiving_terminal_or_missing_waypoint_policy",
        || {
            let mut world = GameLogic::new();
            admit(&mut world, false, (100., 25.));
            let source = caster(&mut world);
            let terminal = queue(&mut world, source, 4);
            let terminal = world.special_ops.special_power_strikes.get(terminal).unwrap();
            assert!(terminal.steering.scripted_waypoint_mode);
            assert_eq!(terminal.steering.next_dest_waypoint_id, 4);
            assert_eq!(terminal.steering.waypoint_override, Vec3::new(100., 0., 25.));
            let missing = queue(&mut world, source, 999);
            let missing = world.special_ops.special_power_strikes.get(missing).unwrap();
            assert!(missing.steering.scripted_waypoint_mode);
            assert_eq!(missing.steering.next_dest_waypoint_id, 999);
            assert_eq!(missing.steering.waypoint_override, Vec3::ZERO);
        },
    );
}
