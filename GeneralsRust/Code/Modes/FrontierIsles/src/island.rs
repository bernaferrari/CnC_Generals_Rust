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
    pub factory: bool,
    pub squads: u8,
}
#[derive(Clone)]
pub struct Player {
    pub seat: Seat,
    pub stock: Cargo,
    pub home: usize,
    pub influence: usize,
    pub delivered: usize,
}
#[derive(Clone)]
pub struct Match {
    pub radius: i32,
    pub raided: bool,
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
    Factory(usize),
    Train(usize),
    March(usize, usize),
    Deliver(usize),
    Raid,
    Drop(usize),
    Swap(usize, usize),
}
impl Move {
    pub fn cost(self) -> Cargo {
        match self {
            Self::Factory(_) => [1, 2, 0, 0],
            Self::Train(_) => [0, 1, 0, 1],
            Self::March(..) => [0, 0, 1, 0],
            Self::Raid => [0, 0, 1, 0],
            Self::Road(..) => [1, 0, 1, 0],
            Self::Camp(_) => [1, 1, 0, 1],
            Self::City(_) => [0, 2, 0, 2],
            Self::Deliver(i) | Self::Swap(i, _) => {
                let mut v = [0; 4];
                v[i] = 2;
                v
            }
            Self::Drop(_) => [0; 4],
        }
    }
    pub fn title(self) -> &'static str {
        match self {
            Self::Factory(_) => "Build factory",
            Self::Train(_) => "Produce squad",
            Self::March(..) => "Deploy",
            Self::Deliver(_) => "Deliver cargo",
            Self::Raid => "Raid convoy",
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
    pub fn cargo(&self) -> usize {
        [0, 1, 3][(self.seed as usize + self.round + self.turn) % 3]
    }
    pub fn new(seats: &[Seat], seed: u32) -> Self {
        assert!((2..=6).contains(&seats.len()));
        let r: i32 = 2;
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
            let target = if seats.len() >= 5 {
                // Pick the same handed corner in each sector. The six triples
                // partition both rings, leaving only the center unclaimed.
                Vec2::from_angle(TAU * (0.5 + i as f32 / 6.) + 0.19) * 2.65
            } else {
                Vec2::from_angle(TAU * (0.5 + i as f32 / seats.len() as f32)) * r as f32 * 1.45
            };
            let Some(home) = (0..nodes.len())
                .filter(|&k| nodes[k].owner.is_none() && nodes[k].land.len() == 3)
                .min_by(|&a, &b| {
                    nodes[a]
                        .pos
                        .distance_squared(target)
                        .total_cmp(&nodes[b].pos.distance_squared(target))
                })
            else {
                unreachable!("The island has at least six interior junctions")
            };
            nodes[home].owner = Some(i);
            nodes[home].level = 1;
            players.push(Player {
                seat,
                stock: [4, 3, 3, 3],
                home,
                influence: 0,
                delivered: 0,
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
            // With six seats, grain (four tiles) must be omitted twice.
            let slot = (i + seed as usize) % players.len();
            kinds.rotate_left(if players.len() == 6 {
                slot % 4
            } else {
                (i + seed as usize) % 4
            });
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
            radius: r,
            raided: false,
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
    pub fn at_depot(&self, i: usize) -> bool {
        self.nodes[i].land.contains(&(self.tiles.len() / 2))
    }
    pub fn control(&self, p: usize) -> usize {
        self.nodes
            .iter()
            .enumerate()
            .filter(|(i, n)| n.owner == Some(p) && self.at_depot(*i))
            .count()
    }
    pub fn leader(&self) -> Option<usize> {
        let best = (0..self.players.len()).max_by_key(|&i| self.control(i))?;
        let count = self.control(best);
        (count > 0 && (0..self.players.len()).all(|i| i == best || self.control(i) < count))
            .then_some(best)
    }
    pub fn next_checkpoint(&self) -> usize {
        [3, 6, 9, 10]
            .into_iter()
            .find(|&r| r >= self.round)
            .unwrap_or(10)
    }
    pub fn demand(&self) -> usize {
        let period = match self.next_checkpoint() {
            3 => 0,
            6 => 1,
            9 => 2,
            _ => 3,
        };
        (self.seed as usize + period) % 4
    }
    pub fn score(&self, p: usize) -> usize {
        self.players[p].influence
            + self
                .nodes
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
    pub fn defense(&self, i: usize) -> u8 {
        let n = &self.nodes[i];
        if n.owner.is_none() || n.owner == Some(self.turn) {
            0
        } else {
            n.squads + n.level
        }
    }
    pub fn march_target(&self, from: usize, to: usize) -> bool {
        let Some(src) = self.nodes.get(from) else {
            return false;
        };
        let Some(dst) = self.nodes.get(to) else {
            return false;
        };
        src.owner == Some(self.turn)
            && src.squads > 0
            && src.neighbors.contains(&to)
            && !self
                .players
                .iter()
                .enumerate()
                .any(|(i, p)| i != self.turn && p.home == to)
            && (dst.owner != Some(self.turn) || src.squads + dst.squads <= 6)
    }
    pub fn legal(&self, m: Move) -> bool {
        !self.finished
            && self.remaining > 0
            && match m {
                Move::Swap(a, b) => a < 4 && b < 4 && a != b,
                Move::Factory(i) => self
                    .nodes
                    .get(i)
                    .is_some_and(|n| n.owner == Some(self.turn) && n.level > 0 && !n.factory),
                Move::Train(i) => self
                    .nodes
                    .get(i)
                    .is_some_and(|n| n.owner == Some(self.turn) && n.factory && n.squads < 6),
                Move::March(a, b) => {
                    self.march_target(a, b)
                        && (self.nodes[a].squads > self.defense(b) || self.nodes[b].squads > 0)
                }
                Move::Raid => !self.raided,
                Move::Deliver(k) => {
                    k == self.demand()
                        && self.active().delivered != self.next_checkpoint()
                        && self.control(self.turn) > 0
                }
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
        let cargo = self.cargo();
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
            Move::Factory(i) => {
                self.nodes[i].factory = true;
                "built a factory".into()
            }
            Move::Train(i) => {
                self.nodes[i].squads += 1;
                "produced a squad".into()
            }
            Move::March(a, b) => {
                let force = std::mem::take(&mut self.nodes[a].squads);
                let defense = self.defense(b);
                let target = &mut self.nodes[b];
                if target.owner == Some(p) {
                    target.squads += force;
                    "reinforced a junction".into()
                } else if force > defense {
                    let displaced = target.owner.replace(p);
                    target.squads = force - defense;
                    self.links.retain(|&(x, y, _)| x != b && y != b);
                    self.links.push((a, b, p));
                    displaced.map_or_else(
                        || "claimed a junction".to_owned(),
                        |other| format!("captured P{}’s junction", other + 1),
                    )
                } else {
                    target.squads = target.squads.saturating_sub(force);
                    "attacked · defenders held".into()
                }
            }
            Move::Deliver(k) => {
                self.players[p].delivered = self.next_checkpoint();
                self.players[p].influence += 1;
                format!("delivered {} · +1 pt", GOODS[k])
            }
            Move::Raid => {
                self.raided = true;
                stock[cargo] += 3;
                format!("raided convoy · +3 {}", GOODS[cargo])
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
        self.raided = false;
        self.traded = false;
        if self.turn + 1 == self.players.len() {
            if self.round == self.next_checkpoint()
                && let Some(i) = self.leader()
            {
                self.players[i].influence += 2;
                self.events
                    .insert(0, format!("P{}  held the depot · +2 pts", i + 1));
                self.events.truncate(4);
            }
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
    fn campaign(&self) -> Option<Move> {
        let home = self.active().home;
        if self.round < 2 {
            return None;
        }
        let mut best = None;
        for (i, n) in self
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| n.owner == Some(self.turn) && n.squads > 0)
        {
            for &j in &n.neighbors {
                let m = Move::March(i, j);
                let t = &self.nodes[j];
                if !self.legal(m) || n.squads <= self.defense(j) {
                    continue;
                }
                let value = if t.owner.is_some_and(|p| p != self.turn) {
                    10 + 3 * t.level
                } else if t.owner.is_none() && self.at_depot(j) {
                    9
                } else if !self.at_depot(i) && t.pos.length() + 0.1 < n.pos.length() {
                    4
                } else {
                    continue;
                };
                if best.is_none_or(|(v, _)| value > v) {
                    best = Some((value, m))
                }
            }
        }
        if let Some((_, m)) = best {
            return Some(m);
        }
        if self.remaining != ACTIONS {
            return None;
        }
        let m = if self.nodes[home].factory {
            Move::Train(home)
        } else {
            Move::Factory(home)
        };
        self.legal(m).then_some(m)
    }
    pub fn suggestion(&self) -> Move {
        let delivery = Move::Deliver(self.demand());
        if self.legal(delivery)
            && (self.round == self.next_checkpoint() || self.active().stock[self.demand()] >= 4)
        {
            return delivery;
        }
        if let Some(m) = self.campaign() {
            return m;
        }
        let mut best = (0, Move::Drop(0));
        for i in 0..self.nodes.len() {
            if let Some(m) = self.action(i) {
                let yield_count = self.nodes[i].land.len() + if self.at_depot(i) { 2 } else { 0 };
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
        if self.legal(Move::Raid)
            && self.active().stock[2] > 1
            && self.active().stock[self.cargo()] <= 1
        {
            return Move::Raid;
        }
        best.1
    }
    pub fn end_turn(&mut self) {
        self.end_turn_with(|_, _| {});
    }
    pub fn end_turn_with(&mut self, mut observe: impl FnMut(&Self, Move)) {
        if self.finished {
            return;
        }
        self.advance();
        while !self.finished && !self.active().seat.human {
            for _ in 0..ACTIONS {
                let action = self.suggestion();
                observe(self, action);
                self.play(action);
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
            for seed in 0..120 {
                let game = Match::new(&roster()[..size], seed);
                assert_eq!(game.tiles.len(), 19);
                assert_eq!(game.nodes.len(), 54);
                let mut occupied = std::collections::HashSet::new();
                for (i, p) in game.players.iter().enumerate() {
                    let home = &game.nodes[p.home];
                    assert_eq!(home.owner, Some(i));
                    assert!(home.land.iter().all(|&tile| occupied.insert(tile)));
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

#[test]
fn raid_costs_one_action_and_fuel_and_resets_on_handoff() {
    let mut seats = roster();
    seats[1].human = true;
    let mut game = Match::new(&seats[..2], 7);
    let cargo = game.cargo();
    let mut expected = game.active().stock;
    expected[2] -= 1;
    expected[cargo] += 3;
    assert!(game.play(Move::Raid));
    assert_eq!(game.active().stock, expected);
    assert_eq!(game.remaining, ACTIONS - 1);
    assert!(!game.play(Move::Raid));
    game.end_turn();
    assert!(game.legal(Move::Raid));
    game.players[1].stock[2] = 0;
    assert!(!game.play(Move::Raid));
}

#[test]
fn conquest_respects_home_defenses_and_transfers_factories() {
    let mut g = Match::new(&roster()[..2], 7);
    let a = g.active().home;
    let b = g.nodes[a].neighbors[0];
    let enemy = g.players[1].home;
    g.nodes[b].owner = Some(1);
    g.nodes[b].level = 1;
    g.nodes[b].factory = true;
    g.nodes[b].squads = 2;
    g.links.push((enemy, b, 1));
    g.nodes[a].squads = 2;
    assert!(!g.play(Move::Train(b)));
    assert!(g.play(Move::March(a, b)));
    assert_eq!(g.nodes[b].owner, Some(1));
    assert_eq!(g.nodes[b].squads, 0);
    g.nodes[a].squads = 3;
    g.players[0].stock[2] = 0;
    assert!(!g.play(Move::March(a, b)));
    assert_eq!(g.nodes[a].squads, 3);
    g.players[0].stock[2] = 2;
    assert!(g.play(Move::March(a, b)));
    assert_eq!(g.nodes[b].owner, Some(0));
    assert_eq!(g.nodes[b].squads, 2);
    assert_eq!(g.links, vec![(a, b, 0)]);
    g.nodes[b].neighbors.push(enemy);
    assert!(!g.legal(Move::March(b, enemy)));
    assert!(g.play(Move::Train(b)));
}

#[test]
fn contracts_renew_at_checkpoints_and_ties_cancel_only_control_bonus() {
    let mut seats = roster();
    seats[1].human = true;
    for tied in [true, false] {
        let mut g = Match::new(&seats[..2], 7);
        let corners: Vec<_> = (0..g.nodes.len()).filter(|&i| g.at_depot(i)).collect();
        assert_eq!(corners.len(), 6);
        let k = g.demand();
        assert!(!g.play(Move::Deliver(k)));
        g.nodes[corners[0]].owner = Some(0);
        if tied {
            g.nodes[corners[1]].owner = Some(1);
        }
        assert!(!g.play(Move::Deliver((k + 1) % 4)));
        assert!(g.play(Move::Deliver(k)));
        assert!(!g.play(Move::Deliver(k)));
        for _ in 0..6 {
            g.end_turn();
        }
        assert_eq!(g.round, 4);
        assert_eq!(g.players[0].influence, if tied { 1 } else { 3 });
        assert_ne!(g.demand(), k);
        assert!(g.play(Move::Deliver(g.demand())));
    }
}
