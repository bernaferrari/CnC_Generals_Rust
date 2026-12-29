//! Black-box checks. These do not depend on any particular submission.
use glam::Vec2;
use traffic_challenge::{
    Agent, Command, Grid, HZ, Kind, Scene, evaluation,
    physics::{hits_wall, overlap},
    scenarios,
};

fn straight() -> Scene {
    Scene {
        name: "test",
        redirect: None,
        grid: Grid::new(60, 30, 10.),
        agents: vec![Agent {
            kind: Kind::Tank,
            group: 0,
            pos: Vec2::new(100., 150.),
            heading: 0.,
            velocity: Vec2::ZERO,
            goal: Some(Vec2::new(250., 150.)),
        }],
        ticks: 8 * HZ,
    }
}

#[test]
fn idle_planner_cannot_win_and_non_finite_commands_are_rejected() {
    let s = straight();
    let report = evaluation::run(&s, 0, |_, _, _, _| {}, None).unwrap();
    assert_eq!(report.outcome.settled, 0);
    assert_eq!(report.outcome.score, 0.);
    assert_eq!(report.outcome.last_arrival_s, None);
    assert!(report.outcome.jam_s_per_unit >= 7.9);
    let invalid = evaluation::run(&s, 0, |_, _, _, out| out[0].velocity.x = f32::NAN, None);
    assert!(invalid.unwrap_err().contains("tick 0, actor 0"));
}

#[test]
fn a_pass_through_or_a_late_departure_is_not_an_arrival() {
    fn drive(tick: u32, _: &Grid, _: &[Agent], out: &mut [Command]) {
        if tick < 94 {
            out[0].velocity = Vec2::X * 48.;
        }
    }
    let s = straight();
    let arrived = evaluation::run(&s, 0, drive, None).unwrap().outcome;
    assert_eq!(arrived.settled, 1);
    assert_eq!(arrived.settled_20s, 1);
    assert!(arrived.score > 95.);
    let moved = evaluation::run(
        &s,
        0,
        |tick, grid, agents, out| {
            drive(tick, grid, agents, out);
            if tick >= 6 * HZ {
                out[0].velocity = Vec2::X * 48.;
            }
        },
        None,
    )
    .unwrap();
    assert_eq!(moved.outcome.settled, 0);
    assert!(moved.outcome.score < arrived.score);
    assert_eq!(
        arrived,
        evaluation::run(&s, 0, drive, None).unwrap().outcome
    );
}

#[test]
fn bystanders_do_not_inflate_the_arrival_count() {
    let s = scenarios::build("through", 0).unwrap();
    let r = evaluation::run(&s, 0, |_, _, _, _| {}, None).unwrap();
    assert_eq!(r.outcome.ordered, 32);
    assert_eq!(r.outcome.parked, 25);
    assert_eq!(r.outcome.parked_away, 0);
    assert_eq!(r.outcome.settled, 0);
}

#[test]
fn starts_and_reserved_posts_fit_every_layout_and_orientation() {
    for &name in scenarios::NAMES {
        for seed in 0..24 {
            let mut s = scenarios::build(name, seed).unwrap();
            for phase in ["start", "post"] {
                for (i, a) in s.agents.iter().enumerate() {
                    assert!(
                        !hits_wall(&s.grid, a),
                        "{name} {seed} {phase} {i} hits terrain"
                    );
                    for b in &s.agents[..i] {
                        if a.pos.distance_squared(b.pos) < 40. * 40. {
                            assert!(overlap(a, b) < 0.01, "{name} {seed} {phase} {i} overlaps");
                        }
                    }
                }
                for a in &mut s.agents {
                    a.pos = a.goal.unwrap_or(a.pos);
                }
            }
        }
    }
}

#[test]
fn serving_both_formations_beats_stranding_one_at_equal_throughput() {
    let mut s = straight();
    s.grid.height = 60;
    s.grid.blocked.resize(s.grid.width * s.grid.height, false);
    for i in 1..4 {
        let mut a = s.agents[0];
        a.group = (i / 2) as u16;
        a.pos.y += i as f32 * 75.;
        a.goal.as_mut().unwrap().y = a.pos.y;
        s.agents.push(a);
    }
    let run = |ids: [usize; 2]| {
        evaluation::run(
            &s,
            0,
            |tick, _, _, out| {
                if tick < 94 {
                    for i in ids {
                        out[i].velocity = Vec2::X * 48.;
                    }
                }
            },
            None,
        )
        .unwrap()
        .outcome
    };
    let fair = run([0, 2]);
    let starved = run([0, 1]);
    assert_eq!(fair.settled, 2);
    assert_eq!(fair.settled, starved.settled);
    assert_eq!(fair.worst_formation, 0.5);
    assert_eq!(starved.worst_formation, 0.);
    assert!(fair.score > starved.score + 5.);
}

#[test]
fn new_orders_are_visible_on_the_exact_tick_and_final_posts_determine_credit() {
    let scene = scenarios::build("redirect", 143).unwrap();
    let event = scene.redirect.unwrap();
    let post = scene.agents[0].goal.unwrap();
    let r = evaluation::run(
        &scene,
        143,
        |tick, _, agents, _| {
            assert_eq!(
                agents[0].goal.unwrap(),
                if tick < event.tick {
                    post + event.initial_offset
                } else {
                    post
                }
            );
        },
        None,
    )
    .unwrap();
    assert_eq!(r.outcome.settled, 0);
}

#[test]
fn permutation_changes_only_actor_order() {
    for name in scenarios::NAMES {
        let mut a = scenarios::build_ordered(name, 137, 0).unwrap();
        let mut b = scenarios::build_ordered(name, 137, 1).unwrap();
        assert_ne!(a.agents[0].pos, b.agents[0].pos);
        let key = |a: &Agent| (a.group, a.pos.x.to_bits(), a.pos.y.to_bits());
        a.agents.sort_by_key(key);
        b.agents.sort_by_key(key);
        assert_eq!(
            serde_json::to_vec(&a).unwrap(),
            serde_json::to_vec(&b).unwrap()
        );
    }
}

// This is a static feasibility check, not a claim about convoy scheduling.
// A free 3x3 neighborhood provides the width of a straight tank lane.
#[test]
fn terrain_connects_every_start_and_destination_with_clearance() {
    use std::collections::VecDeque;
    for &name in scenarios::NAMES.iter().chain(&["stress"]) {
        for seed in (0..32u64).map(|i| i.wrapping_mul(0x9e3779b97f4a7c15)) {
            let s = scenarios::build(name, seed).unwrap();
            let g = &s.grid;
            let mut seen = vec![false; g.blocked.len()];
            let mut pending = VecDeque::from([g.tile(s.agents[0].pos)]);
            while let Some((x, y)) = pending.pop_front() {
                if g.solid(x, y) {
                    continue;
                }
                let i = y as usize * g.width + x as usize;
                if seen[i] || (-1..=1).any(|u| (-1..=1).any(|v| g.solid(x + u, y + v))) {
                    continue;
                }
                seen[i] = true;
                pending.extend([(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)]);
            }
            for a in &s.agents {
                for p in [a.pos, a.goal.unwrap_or(a.pos)] {
                    let (x, y) = g.tile(p);
                    assert!(
                        seen[y as usize * g.width + x as usize],
                        "{name} {seed} {p:?}"
                    );
                }
            }
        }
    }
}
