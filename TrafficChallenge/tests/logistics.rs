use glam::Vec2;
use traffic_challenge::{
    Agent, Command, HZ, Kind, Scene, evaluation,
    physics::{Physics, hits_wall, overlap},
    scenarios,
};

fn course(name: &str) -> Scene {
    scenarios::build(name, 0).unwrap()
}

#[test]
fn all_orientations_preserve_pads_roads_and_posts() {
    for name in scenarios::GROUPS.iter().chain(scenarios::LOGISTICS) {
        for seed in 0..64 {
            let s = scenarios::build_ordered(name, seed, 5).unwrap();
            for (i, a) in s.agents.iter().enumerate() {
                assert!(!hits_wall(&s.grid, a), "{name} {seed} {a:?}");
                if let Some(pos) = a.goal.filter(|_| s.rules.rally_radius.is_none()) {
                    assert!(
                        !hits_wall(&s.grid, &Agent { pos, ..*a }),
                        "{name} {seed} goal for {a:?}"
                    );
                }
                assert!(
                    s.agents[i + 1..]
                        .iter()
                        .all(|b| overlap(&s.grid, a, b) == 0.),
                    "{name} {seed} {i}"
                );
            }
        }
    }
}

#[test]
fn shared_orders_credit_different_safe_parking_locations() {
    let mut s = course("rally");
    let point = s.agents[0].goal.unwrap();
    assert!(s.agents.iter().all(|a| a.goal == Some(point)));
    s.agents.truncate(2);
    for (i, a) in s.agents.iter_mut().enumerate() {
        a.pos = point + Vec2::X * (i as f32 * 120. - 60.);
    }
    s.ticks = HZ;
    let r = evaluation::run(&s, 0, |_, _, _, _| {}, None).unwrap();
    assert_eq!(r.outcome.settled, 2);
    assert_eq!(r.outcome.final_overlaps, 0);
}

#[test]
fn overpass_uses_separate_decks_but_keeps_rails_and_same_lane_contacts() {
    for seed in 0..8 {
        let s = scenarios::build("overpass", seed).unwrap();
        let link = s.rules.facility.unwrap();
        let a = Agent {
            pos: link.entry,
            ..s.agents[0]
        };
        let b = Agent {
            pos: link.entry,
            ..*s.agents.iter().find(|b| b.group != a.group).unwrap()
        };
        let mut actors = [a, b];
        assert_eq!(overlap(&s.grid, &a, &b), 0.);
        assert_eq!(
            Physics::default().step(&s.grid, &mut actors, &[Command::default(); 2]),
            0
        );
        assert_eq!(actors[0].pos, actors[1].pos);
        assert!(overlap(&s.grid, &a, &a) > 0.);
        let along = if a.group == 0 {
            link.exit - link.entry
        } else {
            (link.exit - link.entry).perp()
        };
        assert!(hits_wall(
            &s.grid,
            &Agent {
                pos: a.pos + 2. * along.perp(),
                ..a
            }
        ));
        assert!(!hits_wall(
            &s.grid,
            &Agent {
                pos: a.pos + 2. * along,
                ..a
            }
        ));
    }
}

#[test]
fn a_single_repair_bay_never_services_two_vehicles_at_once() {
    let mut s = course("repair");
    let link = s.rules.facility.unwrap();
    s.agents.truncate(2);
    for (i, a) in s.agents.iter_mut().enumerate() {
        a.pos = link.entry + Vec2::Y * (i as f32 * 36. - 18.);
    }
    s.ticks = link.dwell;
    let outcome = evaluation::run(&s, 0, |_, _, _, _| {}, None)
        .unwrap()
        .outcome;
    assert_eq!(outcome.field.services_completed, 1);
    assert_eq!(outcome.field.service_fraction, Some(0.5));
    assert_eq!(outcome.settled, 0);
}

#[test]
fn a_tunnel_waits_for_a_free_exit_and_preserves_actor_identity() {
    let mut s = course("tunnel");
    let link = s.rules.facility.unwrap();
    s.agents.truncate(2);
    s.agents[0].pos = link.entry;
    s.agents[1].pos = link.exit;
    s.agents[1].group = 1;
    s.rules.lifetimes.push(scenarios::Lifetime {
        group: 1,
        spawn: 0,
        remove: link.dwell + 6,
    });
    s.ticks = link.dwell + HZ;
    let outcome = evaluation::run(
        &s,
        0,
        |tick, _, actors, _| {
            if (1..=link.dwell + 6).contains(&tick) {
                assert!(!actors[0].active());
            }
            if tick > link.dwell + 6 {
                assert!(actors[0].active());
                assert_eq!(actors[0].pos, link.exit);
            }
        },
        None,
    )
    .unwrap()
    .outcome;
    assert_eq!(outcome.field.services_completed, 1);
    assert_eq!(outcome.ordered, 1);
    assert_eq!(outcome.correction_per_unit, 0.);
    assert_eq!(outcome.detour, 0.);
}

#[test]
fn walking_to_a_ferry_cannot_substitute_for_transport() {
    let mut s = course("transport");
    let dock = s.rules.facility.unwrap();
    for a in &mut s.agents {
        if a.kind == Kind::Infantry {
            a.pos = a.goal.unwrap();
        } else {
            a.pos = dock.exit;
        }
    }
    s.ticks = 2 * HZ;
    let r = evaluation::run(&s, 0, |_, _, _, _| {}, None).unwrap();
    assert_eq!(r.outcome.field.service_fraction, Some(0.));
    assert_eq!(r.outcome.score, 0.);
}

#[test]
fn boarding_capacity_is_enforced_and_every_rider_must_disembark() {
    let s = course("transport");
    let mut solver = traffic_challenge::solver::Solver::default();
    let mut peak = 0;
    let out = evaluation::run(
        &s,
        0,
        |tick, g, agents, commands| {
            peak = peak.max(agents.iter().filter(|a| !a.active()).count());
            solver.plan(tick, g, agents, commands)
        },
        None,
    )
    .unwrap()
    .outcome;
    assert_eq!(peak, 6);
    assert_eq!(out.field.services_completed, 12);
    assert_eq!(out.field.service_fraction, Some(1.));
}
