//! Tracked columns share the same roads but have different clearance and pace.
use super::{generated::Layout, *};

pub const NAMES: &[&str] = &[
    "mixed-armor",
    "passing",
    "backout",
    "regroup",
    "right-of-way",
];

pub(super) fn build(name: &str, layout: &mut Layout) -> Option<Scene> {
    Some(match name {
        "mixed-armor" => mixed_armor(layout),
        "passing" => passing(layout),
        "backout" => backout(layout),
        "regroup" => regroup(layout),
        "right-of-way" => right_of_way(layout),
        _ => return None,
    })
}

/// A narrow northern cut and a two-way southern road. Fast tanks start
/// behind the heavy column, with medium tanks coming the other way.
fn mixed_armor(layout: &mut Layout) -> Scene {
    let mut s = course("mixed-armor", 88, 52, 40);
    let x = 37 + layout.pick(5);
    divider(&mut s.grid, x..x + 6, |y| {
        (14..16).contains(&y) || (30..39).contains(&y)
    });
    deploy(
        &mut s,
        Kind::LightTank,
        6,
        3,
        32.,
        vec2(110., 260.),
        Some(vec2(765., 145.)),
    );
    deploy(
        &mut s,
        Kind::Tank,
        6,
        3,
        42.,
        vec2(745., 315.),
        Some(vec2(135., 370.)),
    );
    deploy(
        &mut s,
        Kind::HeavyTank,
        4,
        2,
        58.,
        vec2(265., 345.),
        Some(vec2(715., 395.)),
    );
    s
}

// A parallel lane lets scouts pass the slower column. The last opening
// is shared with a platoon coming back from the far bank.
fn passing(layout: &mut Layout) -> Scene {
    let mut s = course("passing", 112, 56, 44);
    let high = 17 + layout.pick(4);
    divider(&mut s.grid, 32..63, |y| {
        (high..high + 2).contains(&y) || (27..31).contains(&y)
    });
    divider(&mut s.grid, 75..81, |y| (23..30).contains(&y));
    deploy(
        &mut s,
        Kind::LightTank,
        8,
        4,
        30.,
        vec2(95., 290.),
        Some(vec2(995., 180.)),
    );
    deploy(
        &mut s,
        Kind::HeavyTank,
        3,
        3,
        57.,
        vec2(235., 290.),
        Some(vec2(960., 355.)),
    );
    deploy(
        &mut s,
        Kind::Tank,
        4,
        2,
        43.,
        vec2(985., 255.),
        Some(vec2(165., 390.)),
    );
    s.rules.priority = Some(0);
    s
}

// The heavy hull cannot pivot inside a 40-unit firing bay. Back clear
// before turning. Crossing scouts must leave the mouths of the bays clear.
fn backout(layout: &mut Layout) -> Scene {
    let mut s = course("backout", 84, 52, 38);
    let mouth = 36 + layout.pick(6);
    divider(&mut s.grid, mouth..84, |y| {
        (12..16).contains(&y) || (24..28).contains(&y) || (36..40).contains(&y)
    });
    deploy(
        &mut s,
        Kind::HeavyTank,
        3,
        1,
        120.,
        vec2(690., 260.),
        Some(vec2(110., 260.)),
    );
    for a in &mut s.agents {
        a.heading = 0.;
    }
    deploy(
        &mut s,
        Kind::LightTank,
        6,
        3,
        32.,
        vec2(300., 445.),
        Some(vec2(300., 75.)),
    );
    s
}

// The two halves of the same platoon start on opposite sides of a ridge.
// An intermediate order scores their reunion before the final push.
fn regroup(layout: &mut Layout) -> Scene {
    let mut s = course("regroup", 112, 64, 44);
    let end = 42 + layout.pick(6);
    for x in 0..end {
        for y in 19..45 {
            s.grid.block(x, y);
        }
    }
    divider(&mut s.grid, 76..81, |y| (28..36).contains(&y));
    let final_post = vec2(977., 320.);
    deploy(
        &mut s,
        Kind::LightTank,
        12,
        3,
        34.,
        vec2(145., 320.),
        Some(final_post),
    );
    for a in &mut s.agents {
        a.pos.y += (a.pos.y - 320.).signum() * 166.;
        a.heading = 0.;
    }
    tactics::post(&mut s, 0, 0..16, vec2(610., 320.) - final_post);
    deploy(
        &mut s,
        Kind::HeavyTank,
        4,
        2,
        58.,
        vec2(977., 475.),
        Some(vec2(160., 510.)),
    );
    s
}

// Priority armor waits on the apron while two ordinary columns approach.
// Avoid booking the whole bridge before the late order is released.
fn right_of_way(layout: &mut Layout) -> Scene {
    let mut s = course("right-of-way", 104, 60, 48);
    let x = 42 + layout.pick(5);
    divider(&mut s.grid, x..x + 15, |y| (27..33).contains(&y));
    deploy(
        &mut s,
        Kind::Tank,
        8,
        4,
        41.,
        vec2(160., 250.),
        Some(vec2(880., 200.)),
    );
    deploy(
        &mut s,
        Kind::LightTank,
        8,
        4,
        31.,
        vec2(885., 380.),
        Some(vec2(140., 385.)),
    );
    deploy(
        &mut s,
        Kind::HeavyTank,
        3,
        3,
        56.,
        vec2(775., 300.),
        Some(vec2(145., 105.)),
    );
    s.rules.priority = Some(2);
    s.rules.releases.push((2, (4 + layout.pick(3) as u32) * HZ));
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        evaluation,
        physics::{hits_wall, overlap},
    };

    #[test]
    fn intermediate_posts_fit_when_the_platoon_reunites() {
        for seed in 0..64 {
            let s = build_ordered("regroup", seed, 3).unwrap();
            let leg = &s.rules.orders[0];
            let mut posts = s.agents;
            for a in &mut posts {
                a.pos = a.goal.unwrap();
                if a.group == leg.group {
                    a.pos += leg.from;
                }
                assert!(!hits_wall(&s.grid, a), "seed {seed} {a:?}");
            }
            for (i, a) in posts.iter().enumerate() {
                for b in &posts[..i] {
                    assert_eq!(overlap(&s.grid, a, b), 0., "seed {seed} {a:?} {b:?}");
                }
            }
        }
    }

    #[test]
    fn straight_reverse_is_a_feasible_exit_in_every_orientation() {
        for seed in 0..16 {
            let s = build_ordered("backout", seed, 7).unwrap();
            let report = evaluation::run(
                &s,
                seed,
                |_, _, actors, out| {
                    for (a, cmd) in actors.iter().zip(out) {
                        cmd.reverse = a.kind == Kind::HeavyTank;
                        cmd.velocity = (a.goal.unwrap() - a.pos) * 1.4;
                    }
                },
                None,
            )
            .unwrap();
            let o = report.outcome;
            assert_eq!(o.settled, s.agents.len(), "seed {seed}");
            assert_eq!(o.wall_ticks, 0);
            assert_eq!(o.overlap_pair_s, 0.);
        }
    }
}
