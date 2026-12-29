//! Execute the actual tracking and scoring paths with small scripted trajectories.
use super::*;
use crate::{Kind, scenarios};

fn tank() -> Agent {
    Agent {
        kind: Kind::Tank,
        pos: Vec2::new(50., 50.),
        heading: 0.,
        velocity: Vec2::ZERO,
        goal: Some(Vec2::new(400., 50.)),
        group: 0,
    }
}

fn follow(ticks: u32, mut update: impl FnMut(u32, &mut Agent)) -> Track {
    let mut a = tank();
    let grid = Grid::new(50, 50, 10.);
    let mut t = Track::new(&a);
    for i in 1..=ticks {
        update(i, &mut a);
        t.sample(i, &tank(), &a, &grid, false);
    }
    t
}

#[test]
fn one_stranded_unit_in_a_thousand_matters_even_below_percentile_resolution() {
    let blocked = follow(10 * HZ, |_, _| {});
    let fine = Track::new(&tank());
    let mut summary = Summary::default();
    for _ in 0..999 {
        summary.add(0, &fine, 1.);
    }
    summary.add(0, &blocked, 10.);
    let control = summary.finish(false);
    assert_eq!((control.p95_delay_s, control.p99_delay_s), (1., 1.));
    assert_eq!(control.stuck_units, 1);
    assert!((control.worst_stall_s - 10.).abs() < 0.001);
    assert!(!control.clean_finish);
    assert!(control.score < 93.);
}

#[test]
fn tail_delay_uses_nearest_rank_and_respects_formation_boundaries() {
    let mut summary = Summary::default();
    for delay in (1..=100).rev() {
        summary.add(u16::from(delay <= 50), &Track::new(&tank()), delay as f32);
    }
    let q = summary.finish(true);
    assert_eq!(
        (q.p95_delay_s, q.p99_delay_s, q.formation_recovery_s),
        (95., 99., 49.)
    );
    assert!(q.clean_finish);
}

#[test]
fn crossing_traffic_allows_one_queue_restart_but_cannot_mask_an_unresolved_stall() {
    let mut actors = [tank(), tank()];
    actors[1].pos.y += 45.;
    let grid = Grid::new(100, 100, 10.);
    let mut tracks = actors.map(|a| Track::new(&a));
    for i in 1..=10 * HZ {
        for (j, (t, a)) in tracks.iter_mut().zip(&mut actors).enumerate() {
            a.velocity = if j == 1
                || i <= HOLD
                || (HZ + 1..=HZ + HOLD).contains(&i)
                || (2 * HZ + 1..=2 * HZ + HOLD).contains(&i)
            {
                Vec2::X * 24.
            } else {
                Vec2::ZERO
            };
            a.pos += a.velocity * DT;
            t.sample(i, &tank(), a, &grid, false);
        }
        if i.is_multiple_of(HOLD) {
            sample_neighbors(&grid, &actors, &mut tracks);
        }
    }
    let mut summary = Summary::default();
    summary.add(0, &tracks[0], 0.);
    let q = summary.finish(false);
    assert_eq!(q.stop_starts, 2);
    assert_eq!(q.queue_restarts, 1);
    assert_eq!(q.stuck_units, 1);
    assert!(q.detached_fraction > 0.);
}

#[test]
fn new_order_and_teleport_clear_the_route_history_but_an_uncommanded_reversal_counts() {
    let t = follow(2 * HZ, |i, a| {
        if i == HZ + 1 {
            a.goal = Some(Vec2::new(30., 50.));
        }
        a.pos.x += if i <= HOLD || i > HZ && i <= HZ + HOLD {
            1.
        } else {
            -1.
        };
    });
    assert_eq!(t.motion.reversals, 2);
    assert_eq!(t.motion.orders, 2);
    let mut waiting = follow(7 * HZ, |_, _| {});
    let to = Vec2::new(240., 50.);
    waiting.teleport(to);
    waiting.sample(
        7 * HZ + 1,
        &tank(),
        &Agent { pos: to, ..tank() },
        &Grid::new(50, 50, 10.),
        false,
    );
    assert_eq!(waiting.travel, 0.);
    assert_eq!(waiting.since_progress, 1);
    assert_eq!(waiting.current_stall, 0);
}

#[test]
fn steering_ignores_wraparound_and_counts_only_sustained_opposite_arcs() {
    let mut t = Track::new(&Agent {
        heading: 3.13,
        ..tank()
    });
    let grid = Grid::new(50, 50, 10.);
    for (i, heading) in [-3.13_f32, 3.13, -3.13, -2.8, -3.13]
        .into_iter()
        .enumerate()
    {
        t.sample(
            i as u32 + 1,
            &tank(),
            &Agent { heading, ..tank() },
            &grid,
            false,
        );
    }
    assert_eq!(t.motion.steering, 1);
    assert!(t.turn < 0.8);
}

#[test]
fn overshooting_after_settling_is_not_stable_idle() {
    let t = follow(HOLD + 31, |i, a| {
        a.pos.x = 400. + i.saturating_sub(HOLD + 1) as f32;
    });
    assert_eq!(t.motion.overshoots, 1);
    assert_eq!(t.motion.drift, 30.);
    assert_eq!(t.still, 0);
}

#[test]
fn blocked_factory_pads_count_even_when_an_actor_never_materializes() {
    let mut scene = scenarios::build("open", 0).unwrap();
    scene.agents = vec![tank(), Agent { group: 1, ..tank() }];
    scene.rules.lifetimes.push(scenarios::Lifetime {
        group: 1,
        spawn: HZ,
        remove: u32::MAX,
    });
    let q = run(&scene, 0, |_, _, _, _| {}, None)
        .unwrap()
        .outcome
        .control;
    assert_eq!(q.blocked_spawns, 1);
    assert_eq!(q.stuck_units, 2);
    assert!((q.worst_spawn_delay_s - (scene.ticks - HZ) as f32 * DT).abs() < 0.001);
}

#[test]
fn retiring_at_the_horizon_keeps_the_order_and_earlier_casualties_are_excluded() {
    let mut scene = scenarios::build("open", 0).unwrap();
    scene.agents = vec![
        tank(),
        Agent {
            group: 1,
            pos: Vec2::new(50., 150.),
            ..tank()
        },
    ];
    for group in 0..2 {
        scene.rules.lifetimes.push(scenarios::Lifetime {
            group,
            spawn: 0,
            remove: scene.ticks - u32::from(group),
        });
    }
    let r = run(&scene, 0, |_, _, _, _| {}, None).unwrap().outcome;
    assert_eq!((r.ordered, r.parked, r.control.stuck_units), (1, 0, 1));
}

#[test]
fn unresolved_jitter_inside_a_rally_circle_is_stuck_but_recovery_clears_it() {
    let mut a = tank();
    let mut grid = Grid::new(50, 50, 10.);
    grid.objective.rally_radius = Some(100.);
    a.pos.x = 320.;
    let track = |moving: bool, rest: u32| {
        let mut t = Track::new(&a);
        let mut driven = a;
        for i in 1..=6 * HZ + rest {
            driven.velocity = if i <= 6 * HZ {
                Vec2::X * if i % 2 == 0 { 4. } else { -4. }
            } else {
                Vec2::ZERO
            };
            driven.pos += driven.velocity * DT;
            t.sample(i, &a, &driven, &grid, moving);
        }
        let mut summary = Summary::default();
        summary.add(0, &t, 0.);
        summary.finish(t.still >= HOLD)
    };
    let jitter = track(false, 0);
    assert_eq!((jitter.stuck_units, jitter.unsettled_at_post), (1, 1));
    assert_eq!(track(true, 0).stuck_units, 0);
    assert_eq!(track(false, HOLD - 1).stuck_units, 1);
    let recovered = track(false, HOLD);
    assert!(recovered.clean_finish);
    assert!(recovered.score > jitter.score);
}
