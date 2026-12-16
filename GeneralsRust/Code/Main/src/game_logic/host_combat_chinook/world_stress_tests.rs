//! Repeatable crowded-traffic stress scenarios (plan Phase 9).
//!
//! Six authored transports cross one choke point from a ring. Each scenario
//! checks the properties every world change must keep: bit-identical replay
//! of the same inputs, finite and bounded motion, Classic rules that really
//! differ from Enhanced, and a mid-crowd save that continues like the
//! uninterrupted run.
use super::flight_fixture::flight_world;
use super::live_flight_tests::isolated_in;
use crate::game_logic::{GameLogic, ObjectId, Team};
use generals_sim::world_rules::MotionRules;
use glam::Vec3;

const COUNT: usize = 6;
const TICKS: u32 = 300;

fn ring(rules: MotionRules, spacing: f32) -> (GameLogic, [ObjectId; COUNT], [Vec3; COUNT]) {
    crossing(rules, spacing, ["Hq46k12CombatChinook"; COUNT])
}

fn crossing(
    rules: MotionRules,
    spacing: f32,
    fleet: [&str; COUNT],
) -> (GameLogic, [ObjectId; COUNT], [Vec3; COUNT]) {
    let mut world = flight_world();
    world.motion_rules = rules;
    let center = Vec3::new(200., 100., 200.);
    let spot = |i: usize| {
        let a = i as f32 * std::f32::consts::TAU / COUNT as f32;
        center + Vec3::new(a.cos(), 0., a.sin()) * 150. + Vec3::Y * ((i % 3) as f32 - 1.) * spacing
    };
    let ids: [ObjectId; COUNT] =
        std::array::from_fn(|i| world.create_object(fleet[i], Team::USA, spot(i)).unwrap());
    let goals: [Vec3; COUNT] = std::array::from_fn(|i| spot((i + COUNT / 2) % COUNT));
    for i in 0..COUNT {
        let travel = goals[i] - spot(i);
        let (actor, partition) = world.host_object_and_partition_mut(ids[i]).unwrap();
        actor.set_orientation_with_partition_owner(travel.z.atan2(travel.x), partition);
    }
    world
        .update_owned_partition_with_effects(&mut Default::default())
        .unwrap();
    for (id, goal) in ids.into_iter().zip(goals) {
        world.move_object_with_pathfinding_for_test(id, goal.with_y(0.), None);
    }
    (world, ids, goals)
}

fn positions(world: &GameLogic, ids: &[ObjectId; COUNT]) -> [Vec3; COUNT] {
    ids.map(|id| world.host_object(id).unwrap().get_position())
}

/// Per-tick checksums and the closest approach of any two transports.
fn trace(rules: MotionRules) -> (Vec<u32>, f32) {
    let (mut world, ids, _) = ring(rules, 0.);
    let mut crcs = Vec::with_capacity(TICKS as usize);
    let mut closest = f32::MAX;
    for tick in 0..TICKS {
        world.update_with_dt(1. / 30.);
        let p = positions(&world, &ids);
        for (i, a) in p.iter().enumerate() {
            assert!(a.is_finite(), "{rules:?} tick {tick}: {p:?}");
            assert!(
                (0. ..=400.).contains(&a.x) && (0. ..=400.).contains(&a.z),
                "{rules:?} left the map: {p:?}"
            );
            for b in &p[..i] {
                closest = closest.min(a.distance(*b));
            }
        }
        crcs.push(world.continuation_crc());
    }
    (crcs, closest)
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn world_stress_synthetic_ring_replays_identically_under_both_rule_sets() {
    isolated_in(
        module_path!(),
        "world_stress_synthetic_ring_replays_identically_under_both_rule_sets",
        || {
            let (classic, classic_closest) = trace(MotionRules::Classic);
            let (enhanced, enhanced_closest) = trace(MotionRules::Enhanced);
            assert_eq!(
                classic,
                trace(MotionRules::Classic).0,
                "Classic replay diverged"
            );
            assert_eq!(
                enhanced,
                trace(MotionRules::Enhanced).0,
                "Enhanced replay diverged"
            );
            assert_ne!(
                classic, enhanced,
                "Enhanced rules must change the crowded crossing"
            );
            // Shared contacts and anticipation must not pack the crowd tighter
            // than the original after-the-fact overlap response.
            assert!(
                enhanced_closest >= classic_closest.min(13.),
                "enhanced {enhanced_closest} vs classic {classic_closest}"
            );
        },
    );
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn world_stress_synthetic_ring_continues_after_a_mid_crowd_save() {
    isolated_in(
        module_path!(),
        "world_stress_synthetic_ring_continues_after_a_mid_crowd_save",
        || {
            verify_crossing_restore(0., 60);
            verify_crossing_restore(18., 110);
        },
    );
}

#[cfg(not(target_arch = "wasm32"))]
fn verify_crossing_restore(spacing: f32, save_tick: u32) {
    let (mut world, ids, _) = ring(MotionRules::Enhanced, spacing);
    for _ in 0..save_tick {
        world.update_with_dt(1. / 30.);
    }
    let mut loaded = restored(&world);
    for tick in save_tick..TICKS {
        world.update_with_dt(1. / 30.);
        loaded.update_with_dt(1. / 30.);
        let (p, q) = (positions(&world, &ids), positions(&loaded, &ids));
        for i in 0..COUNT {
            assert!(
                p[i].distance(q[i]) < 0.01,
                "restore from tick {save_tick} diverged at {tick}: {p:?} {q:?}"
            );
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn restored(world: &GameLogic) -> GameLogic {
    let dir = tempfile::TempDir::new().unwrap();
    let mut saves = crate::save_load::SaveFileManager::with_save_directory(dir.path());
    saves.init().unwrap();
    saves.quick_save(world).unwrap();
    let save = saves.load_game_snapshot("quicksave").unwrap();
    let mut loaded = flight_world();
    loaded.motion_rules = MotionRules::Classic;
    saves
        .restore_game_snapshot(&save.snapshot, &mut loaded)
        .unwrap();
    assert_eq!(
        loaded.motion_rules,
        MotionRules::Enhanced,
        "rules travel with the save"
    );
    loaded
}

// Measure oriented box overlap independently of the sweep's time-of-impact logic.
fn penetration(a: &crate::game_logic::Object, b: &crate::game_logic::Object) -> f32 {
    use glam::Vec3Swizzles;
    let (pa, ha) = a.contact_vertical_span();
    let (pb, hb) = b.contact_vertical_span();
    let mut depth = ha + hb - (pa.y - pb.y).abs();
    let u = a.unit_direction_vector_2d();
    let v = b.unit_direction_vector_2d();
    for axis in [u, u.perp(), v, v.perp()] {
        let span = |o: &crate::game_logic::Object, forward: glam::Vec2| {
            let shape = o.geometry_info();
            shape.major_radius * forward.dot(axis).abs()
                + shape.minor_radius * forward.perp().dot(axis).abs()
        };
        depth = depth.min(span(a, u) + span(b, v) - (pa - pb).xz().dot(axis).abs());
    }
    depth.max(0.)
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn world_stress_synthetic_mixed_air_traffic() {
    isolated_in(
        module_path!(),
        "world_stress_synthetic_mixed_air_traffic",
        || {
            let fleet = std::array::from_fn(|i| {
                if i % 2 == 0 {
                    "LightShuttle"
                } else {
                    "Hq46k12CombatChinook"
                }
            });
            for spacing in [18., 0.] {
                let (mut world, ids, goals) = crossing(MotionRules::Enhanced, spacing, fleet);
                let mut worst = (0., 0, 0, 0);
                let mut arrived = [false; COUNT];
                let mut replay = None;
                for tick in 0..600 {
                    if tick == 100 {
                        replay = Some(restored(&world));
                    }
                    world.update_with_dt(1. / 30.);
                    let p = positions(&world, &ids);
                    if let Some(loaded) = replay.as_mut() {
                        loaded.update_with_dt(1. / 30.);
                        for (i, q) in positions(loaded, &ids).into_iter().enumerate() {
                            assert!(
                                q.distance(p[i]) < 0.01,
                                "spacing {spacing}, tick {tick}, aircraft {i} diverged: {q:?} vs {:?}",
                                p[i]
                            );
                        }
                    }
                    for i in 0..COUNT {
                        let a = world.host_object(ids[i]).unwrap();
                        assert!(a.is_alive() && p[i].is_finite());
                        arrived[i] |= (p[i] - goals[i]).with_y(0.).length() < 8.;
                        for j in 0..i {
                            let depth = penetration(a, world.host_object(ids[j]).unwrap());
                            if depth > worst.0 {
                                worst = (depth, tick, i, j);
                            }
                        }
                    }
                }
                assert!(
                    worst.0 < 0.02 && arrived.iter().all(|&x| x),
                    "spacing {spacing}, overlap {worst:?}, arrivals {arrived:?}, end {:?}",
                    positions(&world, &ids)
                );
            }
        },
    );
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn world_stress_synthetic_crowded_landing() {
    isolated_in(
        module_path!(),
        "world_stress_synthetic_crowded_landing",
        || {
            use generals_sim::chinook::ChinookFlightStatus;
            let mut world = flight_world();
            world.motion_rules = MotionRules::Enhanced;
            let mut spots = Vec::new();
            let mut ids = Vec::new();
            for y in [0., 70., 100., 130.] {
                let pos = Vec3::new(200., y, 200.);
                let id = world
                    .create_object("Hq46k12CombatChinook", Team::USA, pos)
                    .unwrap();
                ids.push(id);
                if y == 0. {
                    spots.push(pos);
                    continue;
                }
                world
                    .host_object_mut(id)
                    .unwrap()
                    .unit_ai_runtime
                    .update_transport_movement(|m| {
                        m.pending_evacuate = true;
                    });
            }
            world
                .update_owned_partition_with_effects(&mut Default::default())
                .unwrap();
            world.tick_chinook_ai(1. / 30.).unwrap();
            for actor in world.objects.registered_values() {
                if actor.get_position().y == 0. {
                    continue;
                }
                let ai = actor.chinook_ai.as_ref().unwrap();
                assert_eq!(ai.flight_status, ChinookFlightStatus::Landing);
                let dest = Vec3::new(ai.dest[0], ai.dest[2], ai.dest[1]);
                for other in &spots {
                    let d = (dest - *other).abs();
                    assert!(
                        d.x >= 44. || d.z >= 14.,
                        "overlapping landing slots {dest:?} and {other:?}"
                    );
                }
                spots.push(dest);
            }
            assert_eq!(spots.len(), 4);
            let mut divergence = None;
            let mut touched = [true, false, false, false];
            let mut replay = None;
            let mut worst = (0., 0, 0, 0);
            for tick in 0..480 {
                if tick == 30 {
                    replay = Some(restored(&world));
                }
                world.update_with_dt(1. / 30.);
                if let Some(loaded) = replay.as_mut() {
                    loaded.update_with_dt(1. / 30.);
                }
                for (i, &id) in ids.iter().enumerate() {
                    let actor = world.host_object(id).unwrap();
                    let p = actor.get_position();
                    assert!(actor.is_alive() && p.is_finite());
                    touched[i] |= p.y <= 3.;
                    if let Some(loaded) = &replay {
                        let q = loaded.host_object(id).unwrap().get_position();
                        if p.distance(q) >= 0.01 {
                            divergence.get_or_insert((i, tick, p, q));
                        }
                    }
                    for j in 0..i {
                        let depth = penetration(actor, world.host_object(ids[j]).unwrap());
                        if depth > worst.0 {
                            worst = (depth, tick, i, j);
                        }
                    }
                }
            }
            assert!(
                divergence.is_none() && worst.0 < 0.02 && touched.iter().all(|&x| x),
                "divergence {divergence:?}, landing overlap {worst:?}, touchdown {touched:?}, end {:?}",
                ids.iter()
                    .map(|&id| world.host_object(id).unwrap().get_position())
                    .collect::<Vec<_>>()
            );
        },
    );
}
