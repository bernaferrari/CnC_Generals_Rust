use super::*;
use crate::{
    evaluation::run,
    physics::{hits_wall, overlap, wreck_cells},
};

#[test]
fn every_layout_has_valid_spawns_posts_and_orders() {
    for &name in NAMES {
        for seed in 0..64 {
            let scene = build_ordered(name, seed, 37).unwrap();
            let grid = &scene.grid;
            let rules = &scene.rules;
            let spawn = |a: &Agent| {
                rules
                    .lifetimes
                    .iter()
                    .find(|l| l.group == a.group)
                    .map_or(0, |l| l.spawn)
            };
            let final_pose = |a: &Agent| Agent {
                pos: a.goal.unwrap_or(a.pos),
                ..*a
            };
            for (i, a) in scene.agents.iter().enumerate() {
                for pose in [*a, final_pose(a)] {
                    assert!(!hits_wall(grid, &pose), "{name} seed {seed}: {pose:?}");
                }
                for b in &scene.agents[..i] {
                    if spawn(a) == spawn(b) {
                        assert_eq!(
                            overlap(grid, a, b),
                            0.,
                            "{name} seed {seed} spawns {a:?} and {b:?}"
                        );
                    }
                    assert_eq!(
                        overlap(grid, &final_pose(a), &final_pose(b)),
                        0.,
                        "{name} seed {seed} goals"
                    );
                }
                // Check feasibility of at least the direct free-flow trip.
                if let Some(goal) = a.goal {
                    let time = (scene.ticks - spawn(a)) as f32 / HZ as f32;
                    assert!(a.pos.distance(goal) / grid.speed(a.kind) + 0.5 < time);
                }
                let mut last = spawn(a);
                for leg in rules.orders.iter().filter(|leg| leg.group == a.group) {
                    assert!(last <= leg.start && leg.start < leg.end && leg.end < scene.ticks);
                    for delta in [leg.from, leg.to] {
                        let p = Agent {
                            pos: a.goal.unwrap() + delta,
                            ..*a
                        };
                        assert!(!hits_wall(grid, &p), "{name} seed {seed}: {p:?}");
                    }
                    last = leg.end;
                }
            }
        }
    }
}

#[test]
fn temporary_ground_edits_touch_only_open_cells_then_restore_firm_ground() {
    for name in ["kite", "artillery", "slick"] {
        for seed in 0..16 {
            let scene = build_ordered(name, seed, 0).unwrap();
            let mut ground = scene.grid.ground.clone();
            let mut last = 0;
            assert!(!scene.rules.ground_changes.is_empty());
            for change in &scene.rules.ground_changes {
                assert!(last <= change.tick && change.tick < scene.ticks);
                assert!(!change.cells.is_empty());
                for &cell in &change.cells {
                    assert!(!scene.grid.blocked[cell]);
                    assert_ne!(ground[cell], change.ground);
                    ground[cell] = change.ground;
                }
                last = change.tick;
            }
            assert_eq!(ground, scene.grid.ground);
        }
    }
}

#[test]
fn short_replaced_clicks_are_visible_but_only_two_persistent_orders_are_graded() {
    let scene = build_ordered("command-spam", 137, 3).unwrap();
    let mut last = None;
    let mut orders = 0;
    let report = run(
        &scene,
        137,
        |_, _, actors, _| {
            let goal = actors.iter().find(|a| a.group == 0).unwrap().goal;
            if last != goal {
                last = goal;
                orders += 1;
            }
        },
        None,
    )
    .unwrap();
    // Initial and final orders surround each eight-click burst plus hold.
    assert_eq!(orders, 21);
    assert_eq!(report.outcome.field.order_credits.len(), 2);
}

#[test]
fn blocked_production_pads_never_insert_colliding_or_free_units() {
    let scene = build_ordered("factory-rush", 137, 1).unwrap();
    let result = run(
        &scene,
        137,
        |tick, _, actors, _| {
            let live = actors.iter().filter(|a| a.active()).count();
            assert_eq!(live, if tick < HZ / 2 { 2 } else { 4 });
        },
        None,
    )
    .unwrap()
    .outcome;
    assert_eq!(result.ordered, 40);
    assert_eq!(result.missed, 40);
    assert_eq!(result.wall_ticks, 0);
    assert_eq!(result.final_overlaps, 0);
}

#[test]
fn lead_casualty_closes_the_street_at_its_last_observed_pose() {
    for seed in 0..8 {
        let scene = build_ordered("wreck", seed, 37).unwrap();
        let death = scene.rules.lifetimes[0].remove;
        let mut scout = None;
        let report = run(
            &scene,
            seed,
            |tick, grid, actors, _| {
                let leader = actors.iter().find(|a| a.group == 0).copied();
                if tick < death {
                    assert!(leader.is_some());
                    scout = leader;
                } else if tick == death {
                    assert!(leader.is_none());
                    assert!(grid.revision > 0);
                    // The referee integrates a final 1/30 s step after the
                    // previous observation. The former footprint must intersect.
                    let tiles = wreck_cells(&scene.grid, &scout.unwrap());
                    assert!(tiles.iter().any(|&i| grid.blocked[i]));
                }
            },
            None,
        )
        .unwrap();
        assert_eq!(report.outcome.ordered, 15);
        assert_eq!(report.outcome.field.independent, 0);
        assert_eq!(report.outcome.wall_ticks, 0);
    }
}

#[test]
fn rasterization_matches_rotated_wall_tests_exactly() {
    let scene = build_ordered("wreck", 0, 1).unwrap();
    let mut grid = Grid::new(9, 9, 10.);
    for index in 0..12 {
        let hull = Agent {
            pos: vec2(43., 48.),
            heading: index as f32 * 0.27,
            ..scene.agents[0]
        };
        let cells = wreck_cells(&grid, &hull);
        for i in 0..grid.blocked.len() {
            grid.blocked[i] = true;
            assert_eq!(cells.contains(&i), hits_wall(&grid, &hull));
            grid.blocked[i] = false;
        }
    }
}

#[test]
fn the_make_room_convoy_can_pass_without_contact_and_allies_can_return() {
    // A geometric witness for the authored maneuver. Interleave three
    // straight strokes without pathfinding, collision pushing or teleporting.
    for seed in [0, 1, 2, 4, 7, 137, 893] {
        let scene = build_ordered("make-room", seed, 37).unwrap();
        let outcome = run(
            &scene,
            seed,
            |tick, _, actors, commands| {
                for ((a, start), command) in actors.iter().zip(&scene.agents).zip(commands) {
                    let axis = Vec2::from_angle(start.heading);
                    let target = start.goal.unwrap_or_else(|| {
                        if tick < 30 * HZ {
                            start.pos + axis * 45.
                        } else {
                            start.pos
                        }
                    });
                    let distance = (target - a.pos).dot(axis);
                    if distance.abs() > 0.5 {
                        command.reverse = distance < 0.;
                        command.velocity = axis * distance.clamp(-20., 36.);
                    }
                }
            },
            None,
        )
        .unwrap()
        .outcome;
        assert_eq!(outcome.settled, 7);
        assert_eq!(outcome.parked_away, 0);
        assert_eq!(outcome.correction_per_unit, 0.);
        assert_eq!(outcome.wall_ticks, 0);
    }
}
