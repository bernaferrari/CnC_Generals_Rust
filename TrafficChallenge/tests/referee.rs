//! Black-box checks. These do not depend on any particular submission.
use glam::Vec2;
use traffic_challenge::{
    Agent, Command, Grid, HZ, Kind, Scene, evaluation,
    physics::{hits_wall, overlap},
    scenarios,
};

fn straight() -> Scene {
    Scene {
        rules: Default::default(),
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

fn drive(tick: u32, _: &Grid, _: &[Agent], out: &mut [Command]) {
    if tick < 94 {
        out[0].velocity = Vec2::X * 48.;
    }
}

#[test]
fn a_pass_through_or_a_late_departure_is_not_an_arrival() {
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
    for name in scenarios::all()
        .chain(scenarios::TACTICS.iter().copied())
        .chain(scenarios::ARMOR.iter().copied())
    {
        for seed in 0..24 {
            let mut s = scenarios::build(name, seed).unwrap();
            let max_diameter = s
                .agents
                .iter()
                .map(|a| 2. * s.grid.half(a.kind).length())
                .fold(0., f32::max);
            for phase in ["start", "post"] {
                for (i, a) in s.agents.iter().enumerate() {
                    assert!(
                        !hits_wall(&s.grid, a),
                        "{name} {seed} {phase} {i} hits terrain"
                    );
                    for b in &s.agents[..i] {
                        if a.pos.distance_squared(b.pos) < max_diameter * max_diameter {
                            assert!(
                                overlap(&s.grid, a, b) < 0.01,
                                "{name} {seed} {phase} {i} overlaps"
                            );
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
    s.grid = Grid::new(60, 60, 10.);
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
    for name in scenarios::all()
        .chain(scenarios::TACTICS.iter().copied())
        .chain(scenarios::ARMOR.iter().copied())
    {
        let mut a = scenarios::build_ordered(name, 137, 0).unwrap();
        let mut b = scenarios::build_ordered(name, 137, 1).unwrap();
        assert!(a.agents.iter().zip(&b.agents).any(|(a, b)| a.pos != b.pos));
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
    for name in scenarios::all()
        .chain(scenarios::TACTICS.iter().copied())
        .chain(scenarios::ARMOR.iter().copied())
        .chain(["stress"])
    {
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

#[test]
fn occupied_tile_closes_only_after_the_whole_hull_clears_it() {
    let mut s = straight();
    let tile = 15 * s.grid.width + 10;
    s.rules.changes.push(scenarios::TerrainChange {
        tick: 0,
        cells: (tile..=tile + 6).collect(),
        blocked: true,
    });
    let mut closed = None;
    let r = evaluation::run(
        &s,
        0,
        |tick, g, a, c| {
            assert_eq!(g.blocked[tile], g.blocked[tile + 6]);
            if g.blocked[tile] {
                closed.get_or_insert(tick);
                assert_eq!(g.revision, 2);
                assert!(a[0].pos.x >= 186.);
            } else {
                assert!(closed.is_none());
                assert_eq!(g.ground[tile], traffic_challenge::Ground::Draining);
                assert_eq!(g.revision, 1);
            }
            c[0].velocity = Vec2::X * 48.;
        },
        None,
    )
    .unwrap();
    assert!(closed.unwrap() > 0);
    assert_eq!(r.outcome.wall_ticks, 0);
}

#[test]
fn future_orders_cannot_be_prepositioned_and_stalls_exclude_waiting_time() {
    let mut s = straight();
    s.rules.releases.push((0, 2 * HZ));
    let r = evaluation::run(
        &s,
        0,
        |tick, _, a, c| {
            if tick < 2 * HZ {
                assert_eq!(a[0].goal, None);
                c[0].velocity = Vec2::X * 48.;
            } else {
                assert!(a[0].goal.is_some());
                assert_eq!(a[0].pos, s.agents[0].pos);
            }
        },
        None,
    )
    .unwrap();
    assert!((r.outcome.jam_s_per_unit - 6.).abs() < 0.001);
    let i = &r.outcome.incidents[0];
    assert!((i.started_at_seconds - 2.).abs() < 0.001);
    assert_eq!(i.event, "stall");
}

#[test]
fn completing_shuttle_legs_advances_the_order_and_throughput() {
    let mut s = straight();
    s.ticks = 30 * HZ;
    s.rules.shuttle = true;
    s.grid.objective.shuttle = true;
    let mut changed = 0;
    let mut last = s.agents[0].goal;

    let r = evaluation::run(
        &s,
        0,
        |_, _, a, c| {
            if last != a[0].goal {
                changed += 1;
                last = a[0].goal;
                assert_eq!(
                    last,
                    if changed % 2 == 1 {
                        Some(s.agents[0].pos)
                    } else {
                        s.agents[0].goal
                    }
                );
            }
            c[0].velocity = (last.unwrap() - a[0].pos).clamp_length_max(24.);
        },
        None,
    )
    .unwrap();
    assert!(r.outcome.jobs_completed >= 3);
    assert_eq!(changed, r.outcome.jobs_completed);
    assert!((r.outcome.jobs_per_minute - 2. * changed as f32).abs() < 0.001);
    assert_eq!(r.outcome.settled, 1);
}

#[test]
fn deadlines_require_the_full_settling_interval() {
    let run = |deadline| {
        let mut s = straight();
        s.rules.deadline = Some(deadline);
        s.grid.objective.deadline = Some(deadline);
        evaluation::run(
            &s,
            0,
            |tick, _, _, c| {
                if tick < 94 {
                    c[0].velocity = Vec2::X * 48.;
                }
            },
            None,
        )
        .unwrap()
        .outcome
    };
    let early = run(8 * HZ);
    let stop = (early.last_arrival_s.unwrap() * HZ as f32).round() as u32;
    assert_eq!(run(stop + HZ / 2).on_time_fraction, 1.);
    let late = run(stop + HZ / 2 - 1);
    assert_eq!(late.on_time_fraction, 0.);
    assert_eq!(early.score, late.score * 2.);
}

#[test]
fn grid_dimensions_drive_both_clearance_and_pair_contacts() {
    let mut s = straight();
    let a = s.agents[0];
    let b = Agent {
        pos: a.pos + 30. * Vec2::X,
        ..a
    };
    assert!(overlap(&s.grid, &a, &b) > 1.);
    s.grid.dynamics.size = 0.90;
    assert_eq!(overlap(&s.grid, &a, &b), 0.);
}

#[test]
fn moving_someone_with_a_bumper_is_measured_after_the_pair_separates() {
    let mut s = straight();
    let mut bystander = s.agents[0];
    bystander.kind = Kind::Infantry;
    bystander.pos += Vec2::new(35., 1.);
    bystander.goal = None;
    s.agents.push(bystander);
    let r = evaluation::run(&s, 0, |_, _, _, c| c[0].velocity = Vec2::X * 48., None).unwrap();
    assert_eq!(r.outcome.final_overlaps, 0);
    assert!(r.outcome.correction_per_unit > 5.);
}

#[test]
fn clustered_stalls_keep_their_location_and_duration() {
    let mut s = straight();
    s.agents[0].pos = Vec2::new(122., 125.);
    for y in [150., 175.] {
        let mut next = s.agents[0];
        next.pos.y = y;
        s.agents.push(next);
    }
    let r = evaluation::run(&s, 0, |_, _, _, _| {}, None).unwrap();
    let incident = &r.outcome.incidents[0];
    assert_eq!(incident.event, "deadlock");
    assert_eq!(incident.affected_units, 3);
    assert_eq!(incident.location, Vec2::new(122., 150.));
    assert_eq!(incident.started_at_seconds, 0.);
    assert!((incident.duration_seconds - 8.).abs() < 0.001);
}

#[test]
fn an_unserved_priority_group_loses_credit_at_equal_throughput() {
    let mut s = straight();
    let mut other = s.agents[0];
    other.group = 1;
    other.pos.y += 65.;
    other.goal.as_mut().unwrap().y += 65.;
    s.agents.push(other);
    s.rules.priority = Some(0);
    s.grid.objective.priority = Some(0);
    let run = |chosen: usize| {
        evaluation::run(
            &s,
            0,
            |tick, _, _, c| {
                if tick < 94 {
                    c[chosen].velocity = Vec2::X * 48.;
                }
            },
            None,
        )
        .unwrap()
        .outcome
    };
    let urgent = run(0);
    let ordinary = run(1);
    assert_eq!(urgent.settled, ordinary.settled);
    assert!(urgent.priority_fraction > 0.75);
    assert_eq!(ordinary.priority_fraction, 0.);
    assert!(urgent.score > ordinary.score);
}

#[test]
fn escort_credit_uses_the_whole_trip() {
    let mut s = straight();
    let mut guard = s.agents[0];
    guard.group = 1;
    guard.pos.y += 40.;
    guard.goal.as_mut().unwrap().y += 40.;
    s.agents.push(guard);
    let escort = Some((1, 0, 45.));
    s.rules.escort = escort;
    s.grid.objective.escort = escort;
    let run = |delay: u32| {
        evaluation::run(
            &s,
            0,
            |tick, _, _, c| {
                if tick < 94 {
                    c[0].velocity = Vec2::X * 48.;
                }
                if (delay..delay + 94).contains(&tick) {
                    c[1].velocity = Vec2::X * 48.;
                }
            },
            None,
        )
        .unwrap()
        .outcome
    };
    let together = run(0);
    let late = run(HZ);
    assert_eq!(late.settled, 2);
    assert_eq!(together.escort_fraction, 1.);
    assert!(late.escort_fraction < 0.8);
    assert!(late.score < together.score);
}

#[test]
fn draining_bridge_admits_no_new_traffic_while_the_first_column_leaves() {
    let mut s = straight();
    s.grid = Grid::new(90, 30, 10.);
    s.agents[0].pos.x = 290.;
    let mut arriving = s.agents[0];
    arriving.pos.x = 200.;
    s.agents.push(arriving);
    let tile = 15 * s.grid.width + 25;
    s.rules.changes.push(scenarios::TerrainChange {
        tick: 0,
        cells: (tile..tile + 16).collect(),
        blocked: true,
    });
    let mut closed = false;
    let r = evaluation::run(
        &s,
        0,
        |_, g, a, c| {
            for cmd in c {
                cmd.velocity = Vec2::X * 48.;
            }
            assert!(a[1].pos.x <= 234.001);
            closed |= g.blocked[tile];
        },
        None,
    )
    .unwrap();
    assert!(closed);
    assert_eq!(r.outcome.wall_ticks, 0);
}

#[test]
fn a_neutral_column_ignores_commands_and_cannot_pad_the_score() {
    let mut scene = straight();
    scene.rules.independent = Some(1);
    scene.agents.push(Agent {
        pos: Vec2::new(100., 50.),
        goal: Some(Vec2::new(250., 50.)),
        group: 1,
        ..scene.agents[0]
    });
    let evaluate = |velocity| {
        evaluation::run(&scene, 0, |_, _, _, out| out[1].velocity = velocity, None)
            .unwrap()
            .outcome
    };
    let stopped = evaluate(Vec2::ZERO);
    assert_eq!(stopped, evaluate(Vec2::NEG_X * 90.));
    assert_eq!(stopped.ordered, 1);
    assert_eq!(stopped.field.independent_settled, 1);
    assert_eq!(stopped.score, 0.);
}

#[test]
fn terrain_reduces_traction_and_exposure_reduces_credit() {
    use traffic_challenge::Ground;
    let mut s = straight();
    let p = s.agents[0].pos;
    let normal = s.grid.limits(Kind::Car, p);
    let score = evaluation::run(&s, 0, drive, None).unwrap().outcome.score;
    s.grid.ground.fill(Ground::Mud);
    let mud = s.grid.limits(Kind::Car, p);
    assert!(mud.acceleration < normal.acceleration && mud.turn_rate < normal.turn_rate);
    let relative = |kind| s.grid.limits(kind, p).speed / s.grid.speed(kind);
    assert!(relative(Kind::Car) < relative(Kind::Tank));
    assert!(relative(Kind::Tank) < relative(Kind::Infantry));
    s.grid.ground.fill(Ground::Exposed);
    let exposed = evaluation::run(&s, 0, drive, None).unwrap().outcome;
    assert_eq!(exposed.field.safe_fraction, 0.);
    assert!((exposed.score - score * 0.45).abs() < 0.001);
}

#[test]
fn reversing_tracks_brake_before_changing_direction_and_keep_their_heading() {
    let scene = straight();
    let mut tank = scene.agents[0];
    tank.velocity = Vec2::X * 30.;
    let mut model = traffic_challenge::physics::Physics::default();
    let cmd = Command {
        reverse: true,
        velocity: Vec2::NEG_X * 80.,
    };
    for tick in 0..2 * HZ {
        let speed = tank.velocity.x;
        model.step(&scene.grid, std::slice::from_mut(&mut tank), &[cmd]);
        assert!((tank.velocity.x - speed).abs() < scene.grid.accel(Kind::Tank) / HZ as f32 + 0.001);
        assert_eq!(tank.heading, 0.);
        if tick == 0 {
            assert!(tank.velocity.x > 0.);
        }
    }
    assert!((tank.velocity.x + scene.grid.speed(Kind::Tank) * 0.6).abs() < 0.001);
}

#[test]
fn new_orders_apply_only_to_their_group_and_every_intermediate_leg_matters() {
    let mut s = straight();
    let mut second = s.agents[0];
    second.group = 1;
    second.pos.y = 50.;
    second.goal = Some(Vec2::new(250., 50.));
    s.agents.push(second);
    let offset = Vec2::NEG_X * 150.;
    let fixed = scenarios::OrderLeg {
        group: 0,
        start: 0,
        end: 3 * HZ,
        from: offset,
        to: offset,
    };
    let moving = scenarios::OrderLeg {
        group: 0,
        start: 3 * HZ,
        end: 6 * HZ,
        from: offset,
        to: Vec2::ZERO,
    };
    s.rules.orders = vec![fixed, moving];
    let report = evaluation::run(
        &s,
        0,
        |tick, _, agents, _| {
            assert_eq!(agents[1].goal, second.goal);
            let x = agents[0].goal.unwrap().x;
            if tick <= 3 * HZ {
                assert_eq!(x, 100.);
            } else if tick < 6 * HZ {
                assert!(x > 100. && x < 250.);
            } else {
                assert_eq!(x, 250.);
            }
        },
        None,
    )
    .unwrap();
    let credits = &report.outcome.field.order_credits;
    assert_eq!(credits.len(), 2);
    assert_eq!(credits[0], 1.);
    assert!(credits[1] < 0.2);
}
