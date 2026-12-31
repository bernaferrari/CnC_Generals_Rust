//! External native benchmark consumer. Keep both the referee and the kit unchanged.
use rts_traffic::{Agent, Planner};
use traffic_challenge::{DT, baselines, evaluation, scenarios, solver};

fn main() {
    println!(
        "scene,seed,solver,settled,ordered,worst_group,jam_s,turn_deg,overlap_pair_s,final_overlaps,wall_ticks,planner_p95_ms,tick_p95_ms,score"
    );
    let seed = std::env::var("SEED").map_or(0, |s| s.parse().expect("integer SEED"));
    for name in std::env::args().skip(1) {
        let scene = scenarios::build(&name, seed).expect("unknown Traffic Challenge course");
        for mode in ["starter", "flow", "flow+kit", "flow+walkers"] {
            let mut starter = solver::Solver::default();
            let mut route = baselines::Solver::default();
            let mut traffic = Planner::default();
            let mut input = Vec::new();
            let report = evaluation::run(
                &scene,
                seed,
                |tick, grid, actors, out| {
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
