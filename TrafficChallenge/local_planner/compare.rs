//! External native benchmark consumer. Keep both the referee and the kit unchanged.
mod bends;
mod coordinated;
mod passage;
mod routes;
mod straight;
mod tunnel;

use rts_traffic::{Agent, Planner};
use traffic_challenge::{DT, baselines, evaluation, scenarios, solver};

fn main() {
    println!(
        "scene,seed,solver,settled,ordered,worst_group,jam_s,turn_deg,overlap_pair_s,final_overlaps,wall_ticks,planner_p95_ms,tick_p95_ms,score"
    );
    let seed = std::env::var("SEED").map_or(0, |s| s.parse().expect("integer SEED"));
    let mut courses = std::env::args().skip(1).collect::<Vec<_>>();
    if courses == ["all"] {
        courses = scenarios::all().map(str::to_owned).collect();
    }
    for name in courses {
        let scene = scenarios::build(&name, seed).expect("unknown Traffic Challenge course");
        let mut modes = if std::env::var_os("KIT_ONLY").is_some() {
            vec!["kit"]
        } else {
            vec!["starter", "flow", "kit"]
        };
        if std::env::var_os("INCLUDE_LEGACY").is_some() {
            modes.extend(["flow+kit", "flow+walkers"]);
        }
        for mode in modes {
            let mut coordinated = coordinated::Coordinated::default();
            let mut starter = solver::Solver::default();
            let mut route = baselines::Solver::default();
            let mut traffic = Planner::default();
            let mut input = Vec::new();
            let report = evaluation::run(
                &scene,
                seed,
                |tick, grid, actors, out| {
                    if mode == "kit" {
                        coordinated.plan(tick, grid, actors, out);
                        return;
                    }
                    if mode == "starter" {
                        starter.plan(tick, grid, actors, out);
                        return;
                    }
                    route.plan(tick, grid, actors, out);
                    if mode == "flow" {
                        return;
                    }
                    let walkers = mode == "flow+walkers";
                    let eligible = |a: &traffic_challenge::Agent| {
                        a.active()
                            && a.goal.is_some()
                            && (!walkers || a.kind == traffic_challenge::Kind::Infantry)
                    };
                    if !actors.iter().any(eligible) {
                        return;
                    }
                    input.clear();
                    for (id, (a, cmd)) in actors.iter().zip(out.iter()).enumerate() {
                        if !a.active() {
                            continue;
                        }
                        let limits = grid.limits(a.kind, a.pos);
                        input.push(Agent {
                            id: id as u32,
                            position: a.pos.to_array(),
                            velocity: a.velocity.to_array(),
                            preferred: cmd.velocity.clamp_length_max(limits.speed).to_array(),
                            radius: grid.half(a.kind).min_element(),
                            heading: a.heading,
                            // Predict the turn the referee can actually execute.
                            turn_rate: if a.kind == traffic_challenge::Kind::Infantry {
                                0.
                            } else {
                                limits.turn_rate
                            },
                            layer: 0,
                            mobile: eligible(a),
                        });
                    }
                    let advice = traffic.plan(&input, DT, |[x, y], r| {
                        let tile = |v: f32| (v / grid.cell).floor() as i32;
                        (tile(y - r)..=tile(y + r))
                            .any(|j| (tile(x - r)..=tile(x + r)).any(|i| grid.solid(i, j)))
                    });
                    for (a, suggestion) in input.iter().zip(advice) {
                        if !a.mobile {
                            continue;
                        }
                        let cmd = &mut out[a.id as usize];
                        // The referee integrates finite acceleration and may need a
                        // forward command even while rotating. Keep steering authority
                        // on the route, and leave final braking to the route follower.
                        let actor = &actors[a.id as usize];
                        if actor
                            .goal
                            .is_some_and(|g| g.distance(actor.pos) > actor.tolerance() * 2.)
                        {
                            if walkers {
                                if suggestion.velocity != [0.; 2] {
                                    cmd.velocity = suggestion.velocity.into();
                                }
                            } else {
                                cmd.velocity = cmd.velocity.lerp(suggestion.velocity.into(), 0.35);
                            }
                        }
                    }
                },
                None,
            )
            .expect("referee rejected run");
            let o = report.outcome;
            println!(
                "{name},{seed},{mode},{},{},{:.3},{:.3},{:.2},{:.3},{},{},{:.4},{:.4},{:.2}",
                o.settled,
                o.ordered,
                o.worst_formation,
                o.jam_s_per_unit,
                o.turn_deg_per_unit,
                o.overlap_pair_s,
                o.final_overlaps,
                o.wall_ticks,
                report.planner.p95_ms,
                report.tick.p95_ms,
                o.score
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_lane_arrivals_and_clearance() {
        // Cover rotations, permutations, offset apertures and varying traction.
        for seed in 0..1024 {
            let scene = scenarios::build("gate", seed).unwrap();
            let mut driver = coordinated::Coordinated::default();
            let result = evaluation::run(
                &scene,
                seed,
                |tick, grid, actors, out| driver.plan(tick, grid, actors, out),
                None,
            )
            .unwrap()
            .outcome;
            assert_eq!(result.settled, result.ordered, "seed {seed}");
            assert_eq!(result.final_overlaps, 0, "seed {seed}");
            assert_eq!(result.overlap_pair_s, 0., "seed {seed}");
            assert_eq!(result.wall_ticks, 0, "seed {seed}");
            if seed == 0 {
                let mut reference = solver::Solver::default();
                let old = evaluation::run(
                    &scene,
                    seed,
                    |tick, grid, actors, out| reference.plan(tick, grid, actors, out),
                    None,
                )
                .unwrap()
                .outcome;
                assert!(
                    result.score > old.score
                        && result.jam_s_per_unit < old.jam_s_per_unit
                        && result.turn_deg_per_unit < old.turn_deg_per_unit
                );
            }
        }
    }

    #[test]
    fn large_crossings_beat_the_reference_without_host_steering() {
        for name in ["thousand", "legion"] {
            for seed in [0, 13, 42] {
                let scene = scenarios::build(name, seed).unwrap();
                let mut kit = coordinated::Coordinated::default();
                let mut starter = solver::Solver::default();
                let current = evaluation::run(
                    &scene,
                    seed,
                    |tick, grid, actors, out| kit.plan(tick, grid, actors, out),
                    None,
                )
                .unwrap()
                .outcome;
                let control = evaluation::run(
                    &scene,
                    seed,
                    |tick, grid, actors, out| starter.plan(tick, grid, actors, out),
                    None,
                )
                .unwrap()
                .outcome;
                assert_eq!(current.ordered, control.ordered);
                assert_eq!(current.wall_ticks, 0, "{name} {seed}");
                assert_eq!(current.final_overlaps, 0, "{name} {seed}");
                assert!(
                    current.settled > control.settled && current.score > control.score,
                    "{name} {seed} settled {} vs {}, score {} vs {}",
                    current.settled,
                    control.settled,
                    current.score,
                    control.score
                );
            }
        }
    }

    #[test]
    fn changed_roster_invalidates_delayed_orders() {
        let mut scene = scenarios::build("thousand", 0).unwrap();
        let mut kit = coordinated::Coordinated::default();
        let mut commands = vec![Default::default(); scene.agents.len()];
        kit.plan(0, &scene.grid, &scene.agents, &mut commands);
        let mut mover = scene
            .agents
            .iter()
            .copied()
            .find(|a| a.kind == traffic_challenge::Kind::Car)
            .unwrap();
        mover.goal = Some(mover.pos + glam::Vec2::X * 40.);
        scene.agents = vec![mover];
        kit.plan(1, &scene.grid, &scene.agents, &mut commands[..1]);
        assert!(commands[0].velocity.x > 0.);
        scene.agents[0].goal = None;
        kit.plan(2, &scene.grid, &scene.agents, &mut commands[..1]);
        assert_eq!(commands[0].velocity, glam::Vec2::ZERO);
    }

    #[test]
    fn queue_relinquishes_changed_routes() {
        let mut scene = scenarios::build("gate", 0).unwrap();
        let mut queue = passage::Queue::new(&scene.grid, &scene.agents).unwrap();
        let mut out = vec![Default::default(); scene.agents.len()];
        scene.agents[0].goal = None;
        assert!(!queue.plan(&scene.grid, &scene.agents, &mut out));
        assert!(passage::Queue::new(&scene.grid, &scene.agents).is_none());
        let open = scenarios::build("open", 0).unwrap();
        assert!(passage::Queue::new(&open.grid, &open.agents).is_none());
        let many = scenarios::build("thousand", 0).unwrap();
        assert!(passage::Queue::new(&many.grid, &many.agents).is_none());
    }
}

#[cfg(test)]
mod lane_tests {
    use super::*;
    #[test]
    fn clear_lanes_finish_without_swerving() {
        for name in ["open", "intersection"] {
            for seed in 0..128 {
                let scene = scenarios::build(name, seed).unwrap();
                let mut driver = coordinated::Coordinated::default();
                let r = evaluation::run(
                    &scene,
                    seed,
                    |tick, grid, actors, out| driver.plan(tick, grid, actors, out),
                    None,
                )
                .unwrap()
                .outcome;
                assert_eq!(
                    (r.settled, r.wall_ticks, r.final_overlaps),
                    (r.ordered, 0, 0),
                    "{name} {seed}"
                );
                assert_eq!(r.overlap_pair_s, 0., "{name} {seed}");
                assert!(
                    r.turn_deg_per_unit < 0.1 && r.jam_s_per_unit < 0.01,
                    "{name} {seed} {} {}",
                    r.turn_deg_per_unit,
                    r.jam_s_per_unit
                );
            }
        }
    }
}

#[cfg(test)]
#[test]
fn intersection_rechecks_the_exit_and_relinquishes_changed_orders() {
    let mut scene = scenarios::build("intersection", 0).unwrap();
    let plan = straight::March::new(&scene.grid, &scene.agents).unwrap();
    let mut commands = vec![Default::default(); scene.agents.len()];
    // A fresh snapshot still showing every car at the start cannot
    // release the slower vehicles just because time has elapsed.
    assert!(plan.plan(&scene.agents, &mut commands));
    for (a, c) in scene.agents.iter().zip(&commands) {
        if a.kind == traffic_challenge::Kind::Tank {
            assert!(c.velocity.length() < scene.grid.speed(a.kind));
        }
    }
    for a in &mut scene.agents {
        if a.kind == traffic_challenge::Kind::Car {
            a.pos = a.goal.unwrap();
        }
    }
    assert!(plan.plan(&scene.agents, &mut commands));
    for (a, c) in scene.agents.iter().zip(&commands) {
        if a.kind == traffic_challenge::Kind::Tank {
            assert!((c.velocity.length() - scene.grid.speed(a.kind)).abs() < 0.01);
        }
    }
    scene.agents[0].goal = None;
    assert!(!plan.plan(&scene.agents, &mut commands));
    let mut blocked = scenarios::build("open", 0).unwrap();
    let (x, y) = blocked.grid.tile(blocked.agents[0].goal.unwrap());
    blocked.grid.block(x as usize, y as usize);
    assert!(straight::March::new(&blocked.grid, &blocked.agents).is_none());
}

#[cfg(test)]
#[test]
fn vehicles_turn_before_the_wall_and_clear_staggered_openings() {
    for (name, minimum) in [
        ("bypass", 50),
        ("parking", 20),
        ("escort", 17),
        ("rush", 130),
    ] {
        for seed in [0, 27] {
            let scene = scenarios::build(name, seed).unwrap();
            let mut driver = coordinated::Coordinated::default();
            let outcome = evaluation::run(
                &scene,
                seed,
                |tick, grid, actors, out| driver.plan(tick, grid, actors, out),
                None,
            )
            .unwrap()
            .outcome;
            assert!(
                outcome.settled >= minimum,
                "{name} {seed}: {} settled",
                outcome.settled
            );
            assert_eq!(
                (outcome.final_overlaps, outcome.wall_ticks),
                (0, 0),
                "{name} {seed}"
            );
        }
    }
}

#[test]
fn vehicles_regain_turning_room_after_a_map_change() {
    for seed in [101, 112] {
        let scene = scenarios::build("reversal", seed).unwrap();
        let mut driver = coordinated::Coordinated::default();
        let result = evaluation::run(
            &scene,
            seed,
            |tick, grid, actors, out| driver.plan(tick, grid, actors, out),
            None,
        )
        .unwrap()
        .outcome;
        assert_eq!(result.settled, result.ordered, "seed {seed}");
        assert_eq!((result.final_overlaps, result.wall_ticks), (0, 0));
    }
}

#[test]
fn parallel_groups_wait_for_orders_and_yield_to_a_redirect() {
    let mut scene = scenarios::build("rush", 0).unwrap();
    let goal = scene.agents[0].goal.take();
    let mut queue = passage::Queue::new(&scene.grid, &scene.agents).unwrap();
    let mut out = vec![Default::default(); scene.agents.len()];
    assert!(queue.plan(&scene.grid, &scene.agents, &mut out));
    assert_eq!(out[0].velocity, glam::Vec2::ZERO);
    scene.agents[0].goal = goal;
    assert!(queue.plan(&scene.grid, &scene.agents, &mut out));
    scene.agents[0].goal = None;
    assert!(!queue.plan(&scene.grid, &scene.agents, &mut out));
}
