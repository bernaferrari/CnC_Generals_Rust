//! Placement and active-order heuristics used by the two offline examples.
use switchback::{Battle, COST, RANGE, campaign::Mission};

type Point = [f32; 2];
// Combat tick and the exact arguments of a public player command.
type Order = (u32, &'static str, usize, usize, Point);

pub struct Attempt {
    pub game: Battle,
    pub orders: Vec<Order>,
}

impl Attempt {
    pub fn new(map: &Mission, mode: usize) -> Self {
        Self {
            game: Battle::new(map.clone(), mode),
            orders: vec![],
        }
    }

    pub fn issue(&mut self, op: &'static str, a: usize, b: usize, p: Point) {
        assert!(self.game.act(op, a, b, p), "rejected {op}({a}, {b}, {p:?})");
        self.orders
            .push((self.game.state().plan.ticks, op, a, b, p));
    }

    // Return to the chosen deployment during the next free planning phase.
    pub fn undo_swaps(&mut self, from: usize) {
        for i in (from..self.orders.len()).rev() {
            let (_, op, a, b, _) = self.orders[i];
            if op == "swap" {
                self.issue("swap", b, a, [0.; 2]);
            }
        }
    }
}

pub fn preferred_mod(choices: &[usize]) -> usize {
    [1, 14, 0, 2, 7, 4, 12, 10, 11, 3, 8, 5, 6, 9, 13]
        .into_iter()
        .find(|id| choices.contains(id))
        .expect("draft must offer a known mod")
}

fn dist(a: Point, b: Point) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

// Length of each road within range. Prefer bends and sites that cover all lanes.
fn coverage(game: &Battle, pad: usize, range: f32) -> f32 {
    let [x, z] = game.map().pads[pad];
    let mut total = 0.;
    let mut worst = f32::INFINITY;
    for road in &game.map().roads {
        let mut covered = 0.;
        for edge in road.windows(2) {
            let [[a, b], [u, v]] = [edge[0], edge[1]];
            let len = dist(edge[0], edge[1]);
            let along = ((u - a) * (x - a) + (v - b) * (z - b)) / len;
            let across = ((u - a) * (z - b) - (v - b) * (x - a)) / len;
            let half = (range * range - across * across).max(0.).sqrt();
            covered += (along + half).clamp(0., len) - (along - half).clamp(0., len);
        }
        total += covered;
        worst = worst.min(covered);
    }
    total / game.map().roads.len() as f32 + worst * 0.65
}

pub fn build(attempt: &mut Attempt, kit: &[usize], upgrade_order: &[usize]) {
    loop {
        let game = &attempt.game;
        let p = &game.state().plan;
        let mut occupied: Vec<_> = p
            .towers
            .iter()
            .enumerate()
            .filter_map(|(i, t)| t.as_ref().map(|t| (i, t)))
            .collect();
        occupied.sort_by_key(|(_, t)| upgrade_order.iter().position(|k| *k == t.kind));
        let count = occupied.len();
        // Buy two weapons before specializing, and pair support with a damage dealer.
        if (count >= 2 && count != 3 || count == p.towers.len())
            && let Some(&(i, t)) = occupied.iter().find(|(_, t)| t.level < 3)
        {
            if p.cash < game.price(i) {
                break;
            }
            let branch = if t.level == 1 {
                0
            } else {
                [1, 1, 1, 2, 2, 2][t.kind]
            };
            attempt.issue("upgrade", i, branch, [0.; 2]);
        } else {
            let kind = kit[count % kit.len()];
            if p.cash < COST[kind] {
                break;
            }
            let Some(i) = (0..p.towers.len())
                .filter(|&i| p.towers[i].is_none())
                .max_by(|&a, &b| {
                    coverage(game, a, RANGE[kind]).total_cmp(&coverage(game, b, RANGE[kind]))
                })
            else {
                break;
            };
            attempt.issue("build", i, kind, [0.; 2]);
        }
    }
}

pub struct Tactics {
    pub strike_threshold: usize,
    pub leak_distance: f32,
    pub swap_threshold: u32,
    pub boss_weight: usize,
    pub overdrive_weight: u32,
}

pub fn command(attempt: &mut Attempt, tactics: &Tactics, mut adjust: impl FnMut(u32) -> u32) {
    let game = &attempt.game;
    let s = game.state();
    if s.units.is_empty() {
        return;
    }
    if s.strike_cd == 0 {
        let r = if s.plan.mods.contains(&8) { 4. } else { 3.1 };
        let score = |pos| {
            s.units
                .iter()
                .filter(|u| dist(pos, u.pos) <= r)
                .map(|u| {
                    1 + 5 * usize::from(u.left < tactics.leak_distance)
                        + tactics.boss_weight * usize::from(u.kind == 7)
                })
                .sum::<usize>()
        };
        if let Some(u) = s.units.iter().max_by_key(|u| score(u.pos))
            && score(u.pos) >= tactics.strike_threshold
        {
            attempt.issue("strike", 0, 0, u.pos);
        }
    }
    let game = &attempt.game;
    let s = game.state();
    if s.swap_cd > 0 {
        return;
    }
    let mut best = (0, 0, 0);
    for (a, tower) in s.plan.towers.iter().enumerate() {
        let Some(t) = tower else { continue };
        for (b, &pos) in game.map().pads.iter().enumerate() {
            if a == b {
                continue;
            }
            let targets = s
                .units
                .iter()
                .filter(|u| dist(pos, u.pos) < game.range(t))
                .map(|u| if u.left < 7. || u.kind == 7 { 3 } else { 1 })
                .sum::<u32>();
            let value = targets
                * t.level
                * if s.plan.towers[b].is_some() {
                    tactics.overdrive_weight
                } else {
                    1
                };
            let value = adjust(value);
            if value > best.2 {
                best = (a, b, value);
            }
        }
    }
    let (a, b, value) = best;
    if value >= tactics.swap_threshold {
        attempt.issue("swap", a, b, [0.; 2]);
    }
}
