//! Turn rules and topology. Ownership is a seat index, never a faction.
use generals_game_domain::Team;
use glam::Vec2;
use std::f32::consts::TAU;

pub const GOODS: [&str; 4] = ["Timber", "Steel", "Fuel", "Grain"];
pub const COLORS: [u32; 6] = [0x54caff, 0xff6b55, 0x8ede70, 0xffc052, 0xc49bff, 0xff87ba];
pub const FACTIONS: [Team; 3] = [Team::USA, Team::China, Team::GLA];
pub const ROUNDS: usize = 10;
pub const ACTIONS: u8 = 3;
pub type Cargo = [u16; 4];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Seat {
    pub faction: usize,
    pub human: bool,
}
impl Seat {
    pub fn name(self) -> &'static str {
        FACTIONS[self.faction].get_name()
    }
}
pub fn roster() -> [Seat; 6] {
    std::array::from_fn(|i| Seat {
        faction: i % 3,
        human: i == 0,
    })
}
#[derive(Clone)]
pub struct Tile {
    pub center: Vec2,
    pub kind: usize,
}
#[derive(Clone, Default)]
pub struct Node {
    pub pos: Vec2,
    pub neighbors: Vec<usize>,
    pub land: Vec<usize>,
    pub owner: Option<usize>,
    pub level: u8,
}
#[derive(Clone)]
pub struct Player {
    pub seat: Seat,
    pub stock: Cargo,
    pub home: usize,
}
#[derive(Clone)]
pub struct Match {
    pub tiles: Vec<Tile>,
    pub nodes: Vec<Node>,
    pub players: Vec<Player>,
    pub links: Vec<(usize, usize, usize)>,
    pub turn: usize,
    pub round: usize,
    pub remaining: u8,
    pub seed: u32,
    pub finished: bool,
    pub traded: bool,
    pub events: Vec<String>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    Road(usize, usize),
    Camp(usize),
    City(usize),
    Drop(usize),
    Swap(usize, usize),
}
impl Move {
    pub fn cost(self) -> Cargo {
        match self {
            Self::Road(..) => [1, 0, 1, 0],
            Self::Camp(_) => [1, 1, 0, 1],
            Self::City(_) => [0, 2, 0, 2],
            Self::Swap(i, _) => {
                let mut v = [0; 4];
                v[i] = 2;
                v
            }
            Self::Drop(_) => [0; 4],
        }
    }
    pub fn title(self) -> &'static str {
        match self {
            Self::Road(..) => "Extend road",
            Self::Camp(_) => "Build outpost",
            Self::City(_) => "Upgrade to city",
            Self::Drop(_) => "Supply drop",
            Self::Swap(..) => "Trade",
        }
    }
}
pub fn hash(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846ca68b);
    x ^ (x >> 16)
}
impl Match {
    pub fn new(seats: &[Seat], seed: u32) -> Self {
        assert!((2..=6).contains(&seats.len()));
        let r: i32 = if seats.len() > 4 { 3 } else { 2 };
        let mut tiles = vec![];
        let mut nodes: Vec<Node> = vec![];
        let mut deck: Vec<usize> = (0..(1 + 3 * r * (r + 1)) as usize).map(|n| n % 4).collect();
        for i in (1..deck.len()).rev() {
            deck.swap(i, hash(seed.wrapping_add(i as u32)) as usize % (i + 1));
        }
        for z in -r..=r {
            for x in -r..=r {
                if (x + z).abs() > r {
                    continue;
                }
                let center = Vec2::new(3f32.sqrt() * (x as f32 + z as f32 * 0.5), 1.5 * z as f32);
                let mut ids = [0; 6];
                for (k, id) in ids.iter_mut().enumerate() {
                    let pos = center + Vec2::from_angle(TAU * (k as f32 + 0.5) / 6.);
                    *id = nodes
                        .iter()
                        .position(|n| n.pos.distance_squared(pos) < 0.001)
                        .unwrap_or_else(|| {
                            nodes.push(Node {
                                pos,
                                ..Default::default()
                            });
                            nodes.len() - 1
                        });
                    nodes[*id].land.push(tiles.len());
                }
                for i in 0..6 {
                    for j in [(i + 1) % 6, (i + 5) % 6] {
                        let n = &mut nodes[ids[i]];
                        if !n.neighbors.contains(&ids[j]) {
                            n.neighbors.push(ids[j]);
                        }
                    }
                }
                tiles.push(Tile {
                    center,
                    kind: deck[tiles.len()],
                });
            }
        }
        let mut players = vec![];
        for (i, &seat) in seats.iter().enumerate() {
            let target =
                Vec2::from_angle(TAU * (0.5 + i as f32 / seats.len() as f32)) * r as f32 * 1.45;
            let Some(home) = (0..nodes.len())
                .filter(|&k| nodes[k].owner.is_none() && nodes[k].land.len() == 3)
                .min_by(|&a, &b| {
                    nodes[a]
                        .pos
                        .distance_squared(target)
                        .total_cmp(&nodes[b].pos.distance_squared(target))
                })
            else {
                unreachable!("Both island sizes have at least six interior junctions")
            };
            nodes[home].owner = Some(i);
            nodes[home].level = 1;
            players.push(Player {
                seat,
                stock: [4, 3, 3, 3],
                home,
            });
        }
        // The starting rings are disjoint. Deal three different goods to
        // each, distributing the fourth across the remaining interior.
        let mut assigned = vec![false; tiles.len()];
        let mut left = [0usize; 4];
        for &kind in &deck {
            left[kind] += 1;
        }
        for (i, p) in players.iter().enumerate() {
            let mut kinds = [0, 1, 2, 3];
            kinds.rotate_left((i + seed as usize) % 4);
            if hash(seed ^ (i as u32)) & 1 != 0 {
                kinds.swap(0, 2);
            }
            for (&t, &kind) in nodes[p.home].land.iter().zip(&kinds) {
                debug_assert!(!assigned[t]);
                tiles[t].kind = kind;
                left[kind] -= 1;
                assigned[t] = true;
            }
        }
        let mut reserve = deck.into_iter().filter(|&kind| {
            if left[kind] == 0 {
                return false;
            }
            left[kind] -= 1;
            true
        });
        for (tile, taken) in tiles.iter_mut().zip(assigned) {
            if !taken && let Some(kind) = reserve.next() {
                tile.kind = kind;
            }
        }
        Self {
            tiles,
            nodes,
            players,
            links: vec![],
            seed,
            turn: 0,
            round: 1,
            remaining: ACTIONS,
            finished: false,
            traded: false,
            events: vec![],
        }
    }
    pub fn active(&self) -> &Player {
        &self.players[self.turn]
    }
    pub fn harvest(&self) -> [usize; 2] {
        let a = (self.round + self.seed as usize) % 4;
        [a, (a + 1 + self.round % 3) % 4]
    }
    pub fn score(&self, p: usize) -> usize {
        self.nodes
            .iter()
            .filter(|n| n.owner == Some(p))
            .map(|n| 2 * n.level as usize)
            .sum::<usize>()
            + self.links.iter().filter(|l| l.2 == p).count() / 3
    }
    pub fn action(&self, i: usize) -> Option<Move> {
        let n = self.nodes.get(i)?;
        match n.owner {
            Some(p) if p == self.turn => match n.level {
                0 => Some(Move::Camp(i)),
                1 => Some(Move::City(i)),
                _ => None,
            },
            None => n
                .neighbors
                .iter()
                .find(|&&k| self.nodes[k].owner == Some(self.turn))
                .map(|&k| Move::Road(k, i)),
            _ => None,
        }
    }
    pub fn legal(&self, m: Move) -> bool {
        !self.finished
            && self.remaining > 0
            && match m {
                Move::Swap(a, b) => a < 4 && b < 4 && a != b,
                Move::Drop(i) => i < 4,
                Move::Road(_, i) | Move::Camp(i) | Move::City(i) => self.action(i) == Some(m),
            }
            && self
                .active()
                .stock
                .into_iter()
                .zip(m.cost())
                .all(|(a, b)| a >= b)
    }
    pub fn play(&mut self, m: Move) -> bool {
        if !self.legal(m) {
            return false;
        }
        let p = self.turn;
        let stock = &mut self.players[p].stock;
        for (s, c) in stock.iter_mut().zip(m.cost()) {
            *s -= c
        }
        let event = match m {
            Move::Road(a, b) => {
                self.nodes[b].owner = Some(p);
                self.links.push((a, b, p));
                "built a road".into()
            }
            Move::Camp(i) | Move::City(i) => {
                self.nodes[i].level += 1;
                if self.nodes[i].level == 1 {
                    "built an outpost".into()
                } else {
                    "founded a city".into()
                }
            }
            Move::Drop(i) => {
                stock[i] += 1;
                format!("received {}", GOODS[i])
            }
            Move::Swap(a, b) => {
                stock[b] += 2;
                format!("traded {} for {}", GOODS[a], GOODS[b])
            }
        };
        self.events.insert(0, format!("P{}  {}", p + 1, event));
        self.events.truncate(4);
        self.remaining -= 1;
        true
    }
    /// One negotiated exchange per turn. Human acceptance is collected
    /// by the host before applying this operation to either inventory.
    pub fn can_exchange(&self, partner: usize, give: usize, get: usize) -> bool {
        let Some(other) = self.players.get(partner) else {
            return false;
        };
        !self.finished
            && !self.traded
            && partner != self.turn
            && give < 4
            && get < 4
            && give != get
            && self.active().stock[give] > 0
            && other.stock[get] > 0
            && (other.seat.human || other.stock[get] > other.stock[give])
    }
    pub fn exchange(&mut self, partner: usize, give: usize, get: usize) -> bool {
        if !self.can_exchange(partner, give, get) {
            return false;
        }
        self.players[self.turn].stock[give] -= 1;
        self.players[self.turn].stock[get] += 1;
        self.players[partner].stock[get] -= 1;
        self.players[partner].stock[give] += 1;
        self.traded = true;
        self.events
            .insert(0, format!("P{} and P{} traded", self.turn + 1, partner + 1));
        self.events.truncate(4);
        true
    }
    fn advance(&mut self) {
        self.traded = false;
        if self.turn + 1 == self.players.len() {
            if self.round == ROUNDS {
                self.finished = true;
                return;
            }
            let pulse = self.harvest();
            for n in &self.nodes {
                if let Some(p) = n.owner {
                    for &t in &n.land {
                        let k = self.tiles[t].kind;
                        if pulse.contains(&k) {
                            self.players[p].stock[k] += n.level as u16;
                        }
                    }
                }
            }
            self.turn = 0;
            self.round += 1;
        } else {
            self.turn += 1
        }
        self.remaining = ACTIONS;
    }
    pub fn suggestion(&self) -> Move {
        let mut best = (0, Move::Drop(0));
        for i in 0..self.nodes.len() {
            if let Some(m) = self.action(i) {
                let yield_count = self.nodes[i].land.len();
                let value = match m {
                    Move::Camp(_) => 25,
                    Move::City(_) => 19,
                    _ => 14,
                } + yield_count * 2;
                let mut deficits = m
                    .cost()
                    .into_iter()
                    .zip(self.active().stock)
                    .enumerate()
                    .filter(|(_, (need, have))| need > have);
                let first = deficits.next();
                let penalty = first.map_or(0, |_| 9 + deficits.count() * 4);
                if value > best.0 + penalty {
                    let choice = if let Some((k, _)) = first {
                        (0..4)
                            .max_by_key(|&j| self.active().stock[j])
                            .filter(|&j| self.active().stock[j] >= m.cost()[j] + 3)
                            .map_or(Move::Drop(k), |j| Move::Swap(j, k))
                    } else {
                        m
                    };
                    best = (value - penalty, choice)
                }
            }
        }
        best.1
    }
    pub fn end_turn(&mut self) {
        if self.finished {
            return;
        }
        self.advance();
        while !self.finished && !self.active().seat.human {
            for _ in 0..ACTIONS {
                self.play(self.suggestion());
            }
            self.advance();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn starts_are_balanced_across_sizes_and_seeds() {
        for size in 2..=6 {
            for seed in 0..60 {
                let game = Match::new(&roster()[..size], seed);
                assert_eq!(game.nodes.len(), if size <= 4 { 54 } else { 96 });
                for (i, p) in game.players.iter().enumerate() {
                    let home = &game.nodes[p.home];
                    assert_eq!(home.owner, Some(i));
                    let kinds = home
                        .land
                        .iter()
                        .fold(0u8, |mask, &id| mask | (1 << game.tiles[id].kind));
                    assert_eq!(kinds.count_ones(), 3);
                }
                for (i, n) in game.nodes.iter().enumerate() {
                    assert!((2..=3).contains(&n.neighbors.len()));
                    for &j in &n.neighbors {
                        assert!(game.nodes[j].neighbors.contains(&i));
                    }
                }
            }
        }
    }
    #[test]
    fn six_human_commanders_can_share_one_faction() {
        let mut g = Match::new(
            &[Seat {
                faction: 0,
                human: true,
            }; 6],
            7,
        );
        let first = g.active().home;
        let end = g.nodes[first].neighbors[0];
        assert!(g.play(Move::Road(first, end)));
        let after = g.active().stock;
        g.end_turn();
        assert_eq!(g.turn, 1);
        assert_eq!(g.active().stock, [4, 3, 3, 3]);
        assert!(!g.play(Move::Camp(end)));
        assert!(!g.play(Move::City(first)));
        assert_eq!(g.players[0].stock, after);
        assert!(g.exchange(0, 1, 0));
        assert_eq!(g.active().stock, [5, 2, 3, 3]);
        assert_eq!(g.players[0].stock, [2, 4, 2, 3]);
        assert!(!g.exchange(2, 1, 0));
        assert_eq!(g.remaining, ACTIONS);
    }
    #[test]
    fn all_sizes_finish_and_no_more_orders_are_applied() {
        for size in 2..=6 {
            let mut g = Match::new(&roster()[..size], 12);
            for _ in 0..ROUNDS {
                for _ in 0..ACTIONS {
                    assert!(g.play(g.suggestion()));
                }
                assert!(!g.play(Move::Drop(0)));
                g.end_turn();
            }
            assert!(g.finished);
            assert!(!g.play(Move::Drop(0)));
            for p in 0..size {
                assert!(g.score(p) > 2);
            }
        }
    }
}
