//! Reproducible synthetic courses. Distances, vehicle dimensions and velocities all
//! use the simulator's world units. There are no external maps or random spawns.
use crate::{Agent, Grid, HZ, Kind, Scene};
use glam::{Vec2, vec2};
use std::ops::Range;

mod battlefield;
mod events;
mod logistics;
mod workloads;
pub use battlefield::{DYNAMICS, NAMES as BATTLEFIELD};
pub use logistics::{GROUPS, LOGISTICS};
pub use workloads::{ENDURANCE, SCALE};
mod field;
mod generated;
pub use field::NAMES as FIELD;
mod networks;
mod operations;
mod tactics;
pub use events::{GroundChange, Lifetime, OrderLeg, Rules, TerrainChange};
pub use tactics::NAMES as TACTICS;

pub const NAMES: &[&str] = &[
    "open",
    "gate",
    "through",
    "intersection",
    "warehouse",
    "chicane",
    "bypass",
    "merge",
    "evacuation",
    "redirect",
    "thousand",
    "legion",
    "dispatch",
    "collapse",
    "manhattan",
    "emergency",
    "reversal",
    "escort",
    "gridlock",
    "parking",
    "rush",
    "construction",
    "deadline",
];

pub fn all() -> impl Iterator<Item = &'static str> {
    NAMES.iter().chain(FIELD).copied()
}

pub const EXTRA_NAMES: &[&str] = &[
    "marathon",
    "surge",
    "stress",
    "stress-100",
    "stress-1000",
    "stress-5000",
    "stress-10000",
    "stress-25000",
    "stress-50000",
    "stress-100000",
];

/// Three low bits choose the orientation. A separate permutation salt lets
/// the referee vary actor order while holding geometry exactly fixed.
pub fn build(name: &str, seed: u64) -> Option<Scene> {
    build_ordered(name, seed, 0)
}

pub fn build_ordered(name: &str, seed: u64, order: u64) -> Option<Scene> {
    let mut layout = generated::Layout::new(seed >> 3);
    let mut scene = match name {
        "open" => open(),
        // Retain the centered opening as a calibration case in all orientations.
        "gate" if seed < 8 => gate(20..23),
        "gate" => gate(layout.gate()),
        "intersection" => layout.intersection(),
        "warehouse" => layout.warehouse(),
        "chicane" => layout.chicane(),
        "bypass" => layout.bypass(),
        "merge" => layout.merge(),
        "evacuation" => layout.evacuation(),
        "redirect" => layout.redirect(),
        "dispatch" => layout.dispatch("dispatch", 60),
        "marathon" => layout.dispatch("marathon", 600),
        "collapse" => layout.collapse(),
        "manhattan" => layout.manhattan(),
        "emergency" => layout.emergency(),
        "reversal" => layout.reversal(),
        "escort" => layout.escort(),
        "gridlock" => layout.gridlock(),
        "parking" => layout.parking(),
        "rush" => layout.rush(),
        "construction" => layout.construction(),
        "deadline" => layout.deadline(crate::Dynamics::sample(seed)),
        "surge" => networks::surge(layout),
        "stress" => networks::stress("stress", 10_000),
        "through" => through(),
        "thousand" => crossing("thousand", 1, layout),
        "legion" => crossing("legion", 2, layout),
        _ if BATTLEFIELD.contains(&name) => battlefield::build(name, &mut layout)?,
        _ if SCALE.contains(&name) || ENDURANCE.contains(&name) => {
            workloads::build(name, &mut layout)?
        }
        _ if GROUPS.contains(&name) || LOGISTICS.contains(&name) => {
            logistics::build(name, &mut layout)?
        }
        _ if TACTICS.contains(&name) => tactics::build_tactics(name, &mut layout)?,
        _ if FIELD.contains(&name) => field::build_field(name, &mut layout)?,
        _ => {
            let label = *EXTRA_NAMES.iter().find(|&&key| key == name)?;
            networks::stress(label, label.strip_prefix("stress-")?.parse().ok()?)
        }
    };
    scene.rules.transform(&scene.grid, seed);
    Some(scene.variant(seed, order))
}

fn course(name: &'static str, width: usize, height: usize, seconds: u32) -> Scene {
    Scene {
        name,
        grid: Grid::new(width, height, 10.),
        agents: Vec::new(),
        ticks: seconds * HZ,
        redirect: None,
        rules: Rules::default(),
    }
}

// Build both ends from the same offsets. Front ranks have farther goals,
// so swapping front and back rows is never necessary just to park.
fn deploy(
    scene: &mut Scene,
    kind: Kind,
    count: usize,
    columns: usize,
    spacing: f32,
    start: Vec2,
    end: Option<Vec2>,
) {
    let group = scene.agents.last().map_or(0, |a| a.group + 1);
    let heading = end.map_or(0., |goal| (goal - start).to_angle());
    let rows = count.div_ceil(columns);
    let center = vec2((columns - 1) as f32, (rows - 1) as f32) * 0.5;
    scene.agents.extend((0..count).map(|i| {
        let slot = vec2((i % columns) as f32, (i / columns) as f32);
        let offset = (slot - center) * spacing;
        Agent {
            kind,
            group,
            pos: start + offset,
            heading,
            velocity: Vec2::ZERO,
            goal: end.map(|goal| goal + offset),
        }
    }));
}

// A bank-to-bank divider prevents a shortcut around the edge of the map.
// The x range and openings are in grid cells, with exclusive upper bounds.
fn divider(grid: &mut Grid, columns: Range<usize>, is_open: impl Fn(usize) -> bool) {
    for y in 0..grid.height {
        if !is_open(y) {
            for x in columns.clone() {
                grid.block(x, y);
            }
        }
    }
}

/// A narrow northern cut and a two-way southern road. Fast tanks start
/// behind the heavy column, with medium tanks coming the other way.
#[cfg(all(feature = "demo", any(test, target_arch = "wasm32")))]
pub(crate) fn mixed_armor() -> Scene {
    let mut s = course("armor", 88, 52, 40);
    divider(&mut s.grid, 41..47, |y| {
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

fn open() -> Scene {
    let mut s = course("open", 82, 44, 20);
    deploy(
        &mut s,
        Kind::Tank,
        20,
        5,
        40.,
        vec2(170., 220.),
        Some(vec2(650., 220.)),
    );
    s
}

fn gate(gap: Range<usize>) -> Scene {
    let mut s = course("gate", 76, 43, 40);
    // Only one 20-unit-wide tank fits. Head-on traffic needs to yield
    // before the entrance. There is room on both banks to form a queue.
    divider(&mut s.grid, 37..39, |y| gap.contains(&y));
    deploy(
        &mut s,
        Kind::Tank,
        6,
        2,
        40.,
        vec2(215., 175.),
        Some(vec2(555., 175.)),
    );
    deploy(
        &mut s,
        Kind::Tank,
        6,
        2,
        40.,
        vec2(545., 255.),
        Some(vec2(205., 255.)),
    );
    deploy(
        &mut s,
        Kind::Infantry,
        12,
        4,
        8.,
        vec2(135., 290.),
        Some(vec2(620., 290.)),
    );
    s
}

fn through() -> Scene {
    let mut s = course("through", 96, 50, 30);
    // Gaps between the hulls are 30 units along each eastbound lane.
    // A planner can thread the gaps, go around or ask bystanders to move.
    deploy(&mut s, Kind::Tank, 25, 5, 50., vec2(480., 250.), None);
    deploy(
        &mut s,
        Kind::Tank,
        8,
        2,
        40.,
        vec2(160., 250.),
        Some(vec2(790., 250.)),
    );
    deploy(
        &mut s,
        Kind::Infantry,
        24,
        8,
        8.,
        vec2(88., 245.),
        Some(vec2(858., 245.)),
    );
    s
}

fn crossing(name: &'static str, scale: usize, mut layout: generated::Layout) -> Scene {
    // Scale the frontage and army together. Keeping the crossing distance
    // fixed makes the larger case a test of congestion and solver cost.
    let mut s = course(name, 144, 156 * scale, if scale == 1 { 50 } else { 60 });
    // Keep the same total frontage while redistributing usable width among
    // the five crossings. A lane assignment for one layout can jam the next.
    let gaps = layout.roads().map(|r| r.start * scale..r.end * scale);
    // Shift the banks independently. Every crossing remains between the
    // inner-most deployment columns, even at maximum spacing and hull size.
    let banks = 64 + layout.pick(6)..74 + layout.pick(7);
    divider(&mut s.grid, banks, |y| {
        gaps.iter().any(|gap| gap.contains(&y))
    });
    let at = |x, y| vec2(x, y * scale as f32);
    // Opposing tanks compete for the same short routes. Wider crossings
    // can be worth a detour depending on the generated layout.
    deploy(
        &mut s,
        Kind::Tank,
        210 * scale,
        14,
        38. + layout.pick(3) as f32,
        at(315., 355.),
        Some(at(1115., 415.)),
    );
    deploy(
        &mut s,
        Kind::Tank,
        125 * scale,
        9,
        38. + layout.pick(5) as f32,
        at(1115., 510.),
        Some(at(320., 355.)),
    );
    deploy(
        &mut s,
        Kind::Car,
        250 * scale,
        15,
        29. + layout.pick(4) as f32,
        at(305., 1055.),
        Some(at(1130., 1175.)),
    );
    // A northbound formation crosses the fast column's exit before
    // settling in a separate strip between the two vehicle formations.
    deploy(
        &mut s,
        Kind::Infantry,
        415 * scale,
        21,
        7. + layout.pick(2) as f32,
        at(990., 1400.),
        Some(at(990., 802.)),
    );
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn courses_have_stable_rosters_and_room_to_reach_every_goal() {
        assert!(build("unknown", 0).is_none());
        let counts = [
            20, 24, 57, 36, 89, 16, 72, 50, 432, 25, 1000, 2000, 48, 30, 64, 61, 36, 19, 24, 24,
            180, 40, 240,
        ];
        assert_eq!(NAMES.len(), counts.len());
        assert_eq!(FIELD.len(), field::ROSTER.len());
        let practice = NAMES
            .iter()
            .zip(counts)
            .map(|(&name, count)| (count, if name == "through" { 25 } else { 0 }));
        for (name, (count, parked)) in all().zip(practice.chain(field::ROSTER.iter().copied())) {
            let s = build(name, 0).unwrap();
            assert_eq!(s.name, name);
            assert_eq!(s.agents.len(), count);
            assert_eq!(s.agents.iter().filter(|a| a.goal.is_none()).count(), parked);
            for a in &s.agents {
                let Some(goal) = a.goal else { continue };
                let trip = goal + s.redirect.map_or(Vec2::ZERO, |r| r.initial_offset) - a.pos;
                assert!(trip.length() < a.kind.speed() * s.ticks as f32 / HZ as f32);
                assert!(Vec2::from_angle(a.heading).dot(trip.normalize()) > 0.999);
            }
        }
    }

    #[test]
    fn crossing_layouts_redistribute_the_same_total_width() {
        let gaps = [0, 8, 16].map(|seed| {
            let g = build("thousand", seed).unwrap().grid;
            (0..g.height)
                .filter(|&y| !g.solid(70, y as i32))
                .collect::<Vec<_>>()
        });
        for (i, gap) in gaps.iter().enumerate() {
            assert_eq!(gap.len(), 104);
            assert!(!gaps[..i].contains(gap));
        }
        let vertical = build("gate", 0).unwrap();
        let horizontal = build("gate", 4).unwrap();
        assert_eq!(vertical.grid.height, horizontal.grid.width);
        assert_eq!(vertical.grid.width, horizontal.grid.height);
        for y in 0..vertical.grid.height as i32 {
            for x in 0..vertical.grid.width as i32 {
                assert_eq!(vertical.grid.solid(x, y), horizontal.grid.solid(y, x));
            }
        }
        for a in horizontal.agents {
            let trip = a.goal.unwrap() - a.pos;
            assert!(Vec2::from_angle(a.heading).dot(trip.normalize()) > 0.999);
        }
    }

    #[test]
    fn openings_exercise_one_lane_and_differing_capacities() {
        let widths = |name| {
            let grid = build(name, 0).unwrap().grid;
            let mut lengths = Vec::new();
            let mut gap = 0.;
            for y in 0..grid.height {
                if !grid.solid((grid.width / 2) as i32, y as i32) {
                    gap += grid.cell;
                } else if gap > 0. {
                    lengths.push(gap);
                    gap = 0.;
                }
            }
            lengths
        };
        let width = 2. * Kind::Tank.half().y;
        let single = widths("gate");
        assert_eq!(single.len(), 1);
        assert!((width..2. * width).contains(&single[0]));
        let roads = widths("thousand");
        assert!(roads.iter().all(|&w| w > width));
        let narrowest = roads.iter().copied().fold(f32::INFINITY, f32::min);
        assert!(roads.iter().any(|&w| w >= 2. * narrowest));
    }
}
