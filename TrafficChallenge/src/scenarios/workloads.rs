//! Profile idle work, reuse, invalidation and long-lived state independently.
//! Keep these out of the fixed-density extreme sweep and the standard score.
use super::{generated::Layout, *};

pub const SCALE: &[&str] = &[
    "idle-city",
    "shared-front",
    "independent-posts",
    "local-closure",
    "order-burst",
    "nearby-orders",
    "clusters",
    "attrition",
];

pub const ENDURANCE: &[&str] = &["marathon", "long-haul"];

pub(super) fn build(name: &str, layout: &mut Layout) -> Option<Scene> {
    Some(match name {
        "idle-city" => idle_city(),
        "shared-front" => front(layout, true),
        "independent-posts" => front(layout, false),
        "local-closure" => districts(layout, true),
        "clusters" => districts(layout, false),
        "order-burst" => orders(layout, false),
        "nearby-orders" => orders(layout, true),
        "attrition" => attrition(layout),
        "long-haul" => long_haul(layout),
        "marathon" => layout.dispatch("marathon", 600),
        _ => return None,
    })
}

fn idle_city() -> Scene {
    let mut scene = course("idle-city", 310, 300, 5);
    deploy(
        &mut scene,
        Kind::Infantry,
        99_900,
        333,
        9.,
        vec2(1550., 1400.),
        None,
    );
    // The only active column has a clear route. A high cost here indicates
    // idle-agent work or fixed snapshot/physics overhead, not congestion.
    deploy(
        &mut scene,
        Kind::Infantry,
        100,
        10,
        9.,
        vec2(1500., 2880.),
        Some(vec2(1600., 2880.)),
    );
    scene
}

/// The starting ranks and travel direction match. A single rally circle
/// leaves room for 10,000 infantry at over six units of pitch. The other
/// course requires a unique private post for every actor, shuffled within
/// ranks to prevent a single translation solving all assignments.
fn front(layout: &mut Layout, shared: bool) -> Scene {
    let label = if shared {
        "shared-front"
    } else {
        "independent-posts"
    };
    let mut scene = course(label, 180, 100, 45);
    let center = vec2(1330., 500.);
    deploy(
        &mut scene,
        Kind::Infantry,
        10_000,
        100,
        8.,
        vec2(460., 500.),
        Some(center),
    );
    if shared {
        scene.rules.rally_radius = Some(410.);
        for a in &mut scene.agents {
            a.goal = Some(center);
        }
    } else {
        for (row, rank) in scene.agents.as_chunks_mut::<100>().0.iter_mut().enumerate() {
            // Swap within each 10-wide section. Preserve all other post
            // coordinates, so no two assignments can occupy the same bay.
            for squad in rank.as_chunks_mut::<10>().0 {
                let shift = 1 + layout.pick(9);
                let posts: [_; 10] = std::array::from_fn(|i| squad[(i + shift) % 10].goal.unwrap());
                for (a, post) in squad.iter_mut().zip(posts) {
                    // Score a lost rank as a lost formation. A single late
                    // unit has its own tail penalty, not a wiped-out army.
                    a.group = row as u16;
                    a.goal = Some(post);
                }
            }
        }
    }
    scene
}

/// Identical initial maps and traffic. Only one district changes, so the
/// pair measures the cost of discarding unrelated route and map caches.
fn districts(layout: &mut Layout, close: bool) -> Scene {
    let label = if close { "local-closure" } else { "clusters" };
    let mut scene = course(label, 450, 250, 16);
    for row in 0..10 {
        for col in 0..10 {
            let x = 45 * col;
            let y = 25 * row;
            for j in 0..25 {
                scene.grid.block(x, y + j);
            }
            for i in 0..45 {
                scene.grid.block(x + i, y);
            }
            let mid = vec2(x as f32 + 22.5, y as f32 + 12.5) * 10.;
            let dx = if layout.pick(2) == 0 { 140. } else { -140. };
            for sign in [-1., 1.] {
                let displacement = vec2(sign * dx, 0.);
                let center = mid + vec2(0., sign * 29.);
                deploy(
                    &mut scene,
                    Kind::Infantry,
                    50,
                    10,
                    9.,
                    center - displacement,
                    Some(center + displacement),
                );
            }
        }
    }
    if close {
        let x = 45 * layout.pick(10) + 22;
        let y = 25 * layout.pick(10) + 6;
        scene
            .rules
            .change(&scene.grid, 2, x..x + 1, y..y + 13, true);
        scene
            .rules
            .change(&scene.grid, 8, x..x + 1, y..y + 13, false);
    }
    scene
}

fn orders(layout: &mut Layout, repeat: bool) -> Scene {
    let label = if repeat {
        "nearby-orders"
    } else {
        "order-burst"
    };
    let mut scene = course(label, 108, 54, 31);
    let release = (2 + layout.pick(3) as u32) * HZ;
    deploy(
        &mut scene,
        Kind::Infantry,
        500,
        25,
        11.,
        vec2(200., 270.),
        Some(vec2(860., 270.)),
    );
    if repeat {
        // Each new destination is close to the previous one, not the final
        // post. An actor can reach every order before the next is issued.
        for i in 0..8 {
            let offset = vec2(-560. + i as f32 * 40., if i % 2 == 0 { -12. } else { 12. });
            scene.rules.orders.push(OrderLeg {
                group: 0,
                start: if i == 0 { 0 } else { (2 * i + 3) * HZ },
                end: (2 * i + 5) * HZ,
                from: offset,
                to: offset,
            });
        }
    } else {
        scene.rules.releases.push((0, release));
    }
    scene
}

/// Alternate lanes of reserved survivors and transient ranks. The latter
/// disappear in staggered groups through the busiest part of the crossing.
fn attrition(layout: &mut Layout) -> Scene {
    let mut scene = course("attrition", 100, 110, 28);
    let mut phase = (5 + layout.pick(3) as u32) * HZ;
    for rank in 0..20 {
        let y = 70. + 50. * rank as f32;
        for x in [165., 835.] {
            deploy(
                &mut scene,
                Kind::Infantry,
                100,
                20,
                9.,
                vec2(x, y),
                Some(vec2(1000. - x, y)),
            );
            if rank % 2 == 1 {
                let group = scene.agents.last().unwrap().group;
                scene.rules.lifetimes.push(Lifetime {
                    group,
                    spawn: 0,
                    remove: phase,
                });
                phase += HZ / 4;
            }
        }
    }
    scene
}

fn long_haul(layout: &mut Layout) -> Scene {
    let mut scene = layout.dispatch("long-haul", 1800);
    // Alternate shortcuts in the open aisle between two banks of shelves.
    // Never touch a reserved bay. Reopening limits stale-cache lifetimes.
    for second in (20..1780).step_by(30) {
        let y = 10 + layout.pick(50);
        scene
            .rules
            .change(&scene.grid, second, 34..39, y..y + 10, true);
        scene
            .rules
            .change(&scene.grid, second + 15, 34..39, y..y + 10, false);
    }
    scene
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn scenario(name: &str, seed: u64) -> Scene {
        super::super::build_ordered(name, seed, 913).unwrap()
    }

    #[test]
    fn marathon_extends_the_dispatch_course() {
        for seed in 0..16 {
            let short = super::super::build("dispatch", seed).unwrap();
            let long = super::super::build("marathon", seed).unwrap();
            assert_eq!(long.ticks, 600 * HZ);
            assert!(long.rules.shuttle);
            assert_eq!(short.grid.blocked, long.grid.blocked);
        }
    }

    #[test]
    fn populations_and_footprints_survive_orientation_and_permutation() {
        for seed in [0, 1, 4, 137, 1983] {
            for &name in SCALE.iter().chain(ENDURANCE) {
                let s = scenario(name, seed);
                assert_eq!(s.name, name);
                let population = match name {
                    "idle-city" => 100_000,
                    "nearby-orders" | "order-burst" => 500,
                    "attrition" => 4_000,
                    "long-haul" | "marathon" => 48,
                    _ => 10_000,
                };
                assert_eq!(s.agents.len(), population);
                let mut starts = HashSet::new();
                let mut destinations = HashSet::new();
                for a in &s.agents {
                    assert!(!crate::physics::hits_wall(&s.grid, a), "{name} seed {seed}");
                    assert!(starts.insert(a.pos.to_array().map(f32::to_bits)));
                    if let Some(pos) = a.goal {
                        assert!(!crate::physics::hits_wall(&s.grid, &Agent { pos, ..*a }));
                        destinations.insert(pos.to_array().map(f32::to_bits));
                    }
                }
                let expected = match name {
                    "idle-city" => 100,
                    "shared-front" => 1,
                    _ => population,
                };
                assert_eq!(destinations.len(), expected, "{name} seed {seed}");
            }
        }
    }

    #[test]
    fn one_changed_district_is_the_only_difference() {
        for seed in 0..16 {
            let base = scenario("clusters", seed);
            let changed = scenario("local-closure", seed);
            assert_eq!(base.grid.blocked, changed.grid.blocked);
            assert!(
                base.agents
                    .iter()
                    .zip(&changed.agents)
                    .all(|(a, b)| a.pos == b.pos && a.goal == b.goal)
            );
            let changes = &changed.rules.changes;
            assert_eq!(changes.len(), 2);
            assert_eq!(changes[0].cells, changes[1].cells);
            assert_eq!(changes[0].cells.len(), 13);
            assert!(changes[0].cells.iter().all(|&i| !base.grid.blocked[i]));
            assert!(changes[0].blocked && !changes[1].blocked);
        }
    }

    #[test]
    fn endurance_and_churn_have_repeated_events() {
        let long = scenario("long-haul", 137);
        assert_eq!(long.ticks, 1800 * HZ);
        assert!(long.rules.shuttle);
        assert_eq!(long.rules.changes.len(), 118);
        for pair in long.rules.changes.as_chunks::<2>().0 {
            assert!(pair[0].blocked && !pair[1].blocked);
            assert_eq!(pair[0].cells, pair[1].cells);
            assert!(pair[0].cells.iter().all(|&i| !long.grid.blocked[i]));
            assert!(pair[1].tick < long.ticks);
        }
        let fight = scenario("attrition", 137);
        assert_eq!(fight.rules.lifetimes.len(), 20);
        assert!(
            fight
                .rules
                .lifetimes
                .windows(2)
                .all(|w| w[0].remove < w[1].remove)
        );
        let casualties: usize = fight
            .rules
            .lifetimes
            .iter()
            .map(|l| fight.agents.iter().filter(|a| a.group == l.group).count())
            .sum();
        assert_eq!(casualties, 2000);
    }
}
