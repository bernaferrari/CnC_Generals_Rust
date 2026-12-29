use super::*;
use crate::{physics::Physics, scenarios::build};

#[test]
fn unchanged_orders_reuse_their_lane_reservations() {
    let mut s = build("gate", 0).unwrap();
    let mut planner = Solver::default();
    let mut commands = vec![Command::default(); s.agents.len()];
    planner.plan(0, &s.grid, &s.agents, &mut commands);
    assert_eq!(planner.roads.lanes.len(), 1);
    let occupants = planner.lights[0].remaining;
    assert!(occupants.iter().all(|&n| n > 0));
    planner.plan(1, &s.grid, &s.agents, &mut commands);
    assert_eq!(planner.lights[0].remaining, occupants);
    let agent = &mut s.agents[0];
    agent.goal = Some(agent.pos);
    planner.plan(2, &s.grid, &s.agents, &mut commands);
    assert_eq!(commands[0].velocity, Vec2::ZERO);
    assert!(planner.routes[0].path.is_empty());
}

#[test]
fn open_formation_stops_without_pivoting() {
    let mut s = build("open", 0).unwrap();
    let mut planner = Solver::default();
    let mut physics = Physics::default();
    let mut commands = vec![Command::default(); s.agents.len()];
    for tick in 0..s.ticks {
        planner.plan(tick, &s.grid, &s.agents, &mut commands);
        physics.step(&s.grid, &mut s.agents, &commands);
    }
    for a in s.agents {
        assert!(a.pos.distance(a.goal.unwrap()) < a.tolerance());
        assert_eq!(a.velocity, Vec2::ZERO);
        assert!(a.heading.abs() < 0.01);
    }
}

#[test]
fn opposing_and_parked_traffic_clear_in_both_directions() {
    for name in ["gate", "through"] {
        for seed in 0..4 {
            let mut s = build(name, seed).unwrap();
            let mut planner = Solver::default();
            let mut physics = Physics::default();
            let mut commands = vec![Command::default(); s.agents.len()];
            for tick in 0..s.ticks {
                planner.plan(tick, &s.grid, &s.agents, &mut commands);
                let overlaps = physics.step(&s.grid, &mut s.agents, &commands);
                assert_eq!(overlaps, 0, "{name} seed {seed} tick {tick}");
            }
            for a in s.agents {
                if let Some(goal) = a.goal {
                    assert!(
                        a.pos.distance(goal) < a.tolerance(),
                        "{name} seed {seed} agent {a:?}"
                    );
                    assert_eq!(a.velocity, Vec2::ZERO);
                }
            }
        }
    }
}

#[test]
fn rally_offsets_survive_motion_without_funneling_to_one_point() {
    let mut s = build("open", 0).unwrap();
    let radius = 140.;
    s.grid.objective.rally_radius = Some(radius);
    for a in &mut s.agents {
        a.goal = Some(Vec2::new(550., 220.));
    }
    let mut planner = Solver::default();
    let mut commands = vec![Command::default(); s.agents.len()];
    planner.plan(0, &s.grid, &s.agents, &mut commands);
    let mut slots = std::collections::HashSet::new();
    for (a, route) in s.agents.iter_mut().zip(&planner.routes) {
        assert!(route.offset.length() < radius);
        let slot = a.goal.unwrap() + route.offset;
        assert!(slots.insert(slot.to_array().map(f32::to_bits)));
        a.pos = slot;
    }
    planner.plan(1, &s.grid, &s.agents, &mut commands);
    assert!(commands.iter().all(|c| c.velocity == Vec2::ZERO));
}

#[test]
fn inactive_slots_do_not_accumulate_in_the_corner_bucket() {
    let mut s = build("open", 0).unwrap();
    let mut neighbors = Neighbors::default();
    neighbors.rebuild(&s.grid, &s.agents);
    for a in &mut s.agents {
        a.group = u16::MAX;
        a.pos = Vec2::ZERO;
        a.goal = None;
    }
    neighbors.rebuild(&s.grid, &s.agents);
    assert!(neighbors.heads.iter().all(|&id| id == END));
}

#[test]
fn convoy_brakes_for_a_turning_corner_but_passes_a_parallel_hull() {
    let grid = Grid::new(100, 100, 10.);
    let a = Agent {
        kind: Kind::Car,
        group: 0,
        pos: Vec2::splat(300.),
        heading: 0.,
        velocity: Vec2::X * 20.,
        goal: Some(Vec2::new(800., 300.)),
    };
    let half = grid.half(a.kind);
    let mut pair = [
        a,
        Agent {
            pos: a.pos + Vec2::new(2. * half.x + 4., 2. * half.y + 3.),
            velocity: Vec2::X * 4.,
            ..a
        },
    ];
    let mut neighbors = Neighbors::default();
    let mut pace = |agents: &[Agent]| {
        neighbors.rebuild(&grid, agents);
        neighbors.steer(&grid, agents, 0, Vec2::X, 40., true).x
    };
    assert_eq!(pace(&pair), 40.);
    pair[1].heading = std::f32::consts::FRAC_PI_4;
    assert!(pace(&pair) < 10.);
    pair[1].heading = 0.;
    pair[0].heading = std::f32::consts::FRAC_PI_4;
    assert!(pace(&pair) < 10.);
}

#[test]
fn long_island_routes_follow_trips_instead_of_surveying_the_wrong_axis() {
    for seed in 0..8 {
        let s = build("bypass", seed).unwrap();
        let mut planner = Solver::default();
        planner.route_batch(&s.grid, &s.agents);
        assert!(planner.routes.iter().all(|r| !r.path.is_empty()));
    }
}

#[test]
fn opposing_convoys_reserve_separate_lanes_wide_enough_for_heavy_tanks() {
    let mut grid = Grid::new(60, 40, 10.);
    for y in 0..40 {
        if !(16..23).contains(&y) {
            grid.block(29, y);
        }
    }
    let east = Agent {
        kind: Kind::HeavyTank,
        group: 0,
        heading: 0.,
        pos: Vec2::new(100., 170.),
        velocity: Vec2::ZERO,
        goal: Some(Vec2::new(500., 170.)),
    };
    let west = Agent {
        group: 1,
        pos: Vec2::new(500., 215.),
        goal: Some(Vec2::new(100., 215.)),
        ..east
    };
    let mut roads = Roads::survey(&grid, &[east, west]);
    let eastbound = roads.reserve(&grid, &east, east.goal.unwrap());
    let westbound = roads.reserve(&grid, &west, west.goal.unwrap());
    assert_eq!((eastbound.len(), westbound.len()), (1, 1));
    assert_ne!(eastbound[0].lane, westbound[0].lane);
    assert!(
        roads
            .lanes
            .iter()
            .all(|lane| lane.width >= 2. * grid.half(east.kind).y)
    );
}
