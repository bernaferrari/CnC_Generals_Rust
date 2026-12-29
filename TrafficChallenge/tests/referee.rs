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
