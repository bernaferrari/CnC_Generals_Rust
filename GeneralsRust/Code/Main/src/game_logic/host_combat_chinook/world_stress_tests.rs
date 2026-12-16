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
    let mut world = flight_world();
    world.motion_rules = rules;
    let center = Vec3::new(200., 100., 200.);
    let spot = |i: usize| {
        let a = i as f32 * std::f32::consts::TAU / COUNT as f32;
        center + Vec3::new(a.cos(), 0., a.sin()) * 150. + Vec3::Y * ((i % 3) as f32 - 1.) * spacing
    };
    let ids: [ObjectId; COUNT] = std::array::from_fn(|i| {
        world.create_object("Hq46k12CombatChinook", Team::USA, spot(i)).unwrap()
    });
    let goals: [Vec3; COUNT] = std::array::from_fn(|i| spot((i + COUNT / 2) % COUNT));
    for i in 0..COUNT {
        let travel = goals[i] - spot(i);
        let (actor, partition) = world.host_object_and_partition_mut(ids[i]).unwrap();
        actor.set_orientation_with_partition_owner(travel.z.atan2(travel.x), partition);
    }
    world.update_owned_partition_with_effects(&mut Default::default()).unwrap();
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
            assert!((0. ..=400.).contains(&a.x) && (0. ..=400.).contains(&a.z), "{rules:?} left the map: {p:?}");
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
    isolated_in(module_path!(), "world_stress_synthetic_ring_replays_identically_under_both_rule_sets", || {
        let (classic, classic_closest) = trace(MotionRules::Classic);
        let (enhanced, enhanced_closest) = trace(MotionRules::Enhanced);
        assert_eq!(classic, trace(MotionRules::Classic).0, "Classic replay diverged");
        assert_eq!(enhanced, trace(MotionRules::Enhanced).0, "Enhanced replay diverged");
        assert_ne!(classic, enhanced, "Enhanced rules must change the crowded crossing");
        // Shared contacts and anticipation must not pack the crowd tighter
        // than the original after-the-fact overlap response.
        assert!(
            enhanced_closest >= classic_closest.min(13.),
            "enhanced {enhanced_closest} vs classic {classic_closest}"
        );
    });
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
    let dir = tempfile::TempDir::new().unwrap();
    let mut saves = crate::save_load::SaveFileManager::with_save_directory(dir.path());
    saves.init().unwrap();
    saves.quick_save(&world).unwrap();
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
