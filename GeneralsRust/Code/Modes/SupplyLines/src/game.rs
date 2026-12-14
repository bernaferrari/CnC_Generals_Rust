//! Pure, deterministic turn rules. A match owns every piece of mutable state.
use generals_game_domain::Team;
use std::collections::VecDeque;

pub const WIDTH: usize = 5;
pub const N: usize = WIDTH * WIDTH;
pub const HQ: [usize; 2] = [10, 14];
pub const PORTS: [usize; 2] = [2, 22];
pub const ROUNDS: usize = 8;
pub const ACTIONS: u8 = 3;
pub const GOODS: [&str; 3] = ["Steel", "Fuel", "Power"];
pub const SIDES: [Team; 2] = [Team::USA, Team::China];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Game {
    pub round: usize,
    pub turn: usize,
    pub actions: u8,
    pub owner: [Option<usize>; N],
    pub stock: [[u16; 3]; 2],
    pub score: [u16; 2],
    pub hills: [bool; N],
    pub served: [bool; 2],
    pub log: VecDeque<String>,
    pub route: Vec<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    Depot(usize),
    Deliver(usize),
    Trade(usize, usize),
    Salvage,
}

pub fn name(i: usize) -> String {
    format!("{}{}", (b'A' + (i % WIDTH) as u8) as char, i / WIDTH + 1)
}
pub fn distance(i: usize, j: usize) -> usize {
    (i % WIDTH).abs_diff(j % WIDTH) + (i / WIDTH).abs_diff(j / WIDTH)
}
pub fn good(i: usize) -> usize {
    // Mirrored deposits give both headquarters equal opening opportunities.
    (i / WIDTH + (i % WIDTH).min(4 - i % WIDTH)) % 3
}

impl Game {
    pub fn new(hills: [bool; N]) -> Self {
        let mut owner = [None; N];
        owner[HQ[0]] = Some(0);
        owner[HQ[1]] = Some(1);
        Self {
            round: 1,
            turn: 0,
            actions: ACTIONS,
            owner,
            stock: [[5, 3, 2]; 2],
            score: [0; 2],
            hills,
            served: [false; 2],
            log: VecDeque::new(),
            route: vec![],
        }
    }

    pub fn finished(&self) -> bool {
        self.round > ROUNDS
    }
    pub fn storm(round: usize) -> usize {
        [12, 6, 18, 11, 8, 16, 13, 7, 17][(round - 1) % 9]
    }
    pub fn demand(&self, port: usize) -> usize {
        (self.round + usize::from(port == PORTS[1])) % 3
    }
    pub fn price(&self, port: usize) -> u16 {
        if (self.round % 2 == 1) == (port == PORTS[0]) {
            5
        } else {
            3
        }
    }
    pub fn cost(&self, i: usize) -> u16 {
        1 + u16::from(self.hills[i])
    }
    // Depots are open to both factions. Every rival relay earns its owner
    // a power cell on delivery, so a shortcut can fund the competition.
    pub fn route_to(&self, target: usize) -> Option<Vec<usize>> {
        self.route_with_link(target, None)
    }

    // A Chinook can bridge one missing link on an otherwise disconnected
    // delivery. It cannot build a depot or permanently open a closed sector.
    pub fn dispatch(&self, port: usize) -> Option<(Vec<usize>, bool)> {
        if !PORTS.contains(&port) {
            return None;
        }
        if let Some(path) = self.route_to(port) {
            return Some((path, false));
        }
        (0..N)
            .filter(|&j| !PORTS.contains(&j) && !HQ.contains(&j))
            .filter_map(|j| self.route_with_link(port, Some(j)))
            .min_by_key(|path| (path.len(), self.toll(path)))
            .map(|path| (path, true))
    }

    fn route_with_link(&self, target: usize, link: Option<usize>) -> Option<Vec<usize>> {
        let start = HQ[self.turn];
        let storm = Self::storm(self.round);
        if target >= N || target == storm || target == HQ[1 - self.turn] {
            return None;
        }
        let mut parent = [None; N];
        parent[start] = Some(start);
        let mut todo = VecDeque::from([start]);
        while let Some(at) = todo.pop_front() {
            if at == target {
                let mut path = vec![at];
                let mut cursor = at;
                while cursor != start {
                    cursor = parent[cursor]?;
                    path.push(cursor);
                }
                path.reverse();
                return Some(path);
            }
            for (j, prev) in parent.iter_mut().enumerate() {
                if prev.is_none()
                    && distance(at, j) == 1
                    && j != HQ[1 - self.turn]
                    && (Some(j) == link || (j != storm && (j == target || self.owner[j].is_some())))
                {
                    *prev = Some(at);
                    todo.push_back(j);
                }
            }
        }
        None
    }
    pub fn toll(&self, path: &[usize]) -> u16 {
        path.iter()
            .filter(|&&j| j != Self::storm(self.round) && self.owner[j] == Some(1 - self.turn))
            .count() as u16
    }
    pub fn cargo(&self, port: usize) -> [u16; 3] {
        let mut cost = [0, 1, 0];
        cost[self.demand(port)] += 1;
        cost
    }
    pub fn check(&self, order: Order) -> Result<(), &'static str> {
        if self.finished() {
            return Err("Match complete");
        }
        if self.actions == 0 {
            return Err("End your turn");
        }
        let stock = self.stock[self.turn];
        match order {
            Order::Depot(i) => {
                if i >= N || PORTS.contains(&i) || self.owner[i].is_some() {
                    return Err("Site occupied");
                }
                if i == Self::storm(self.round) {
                    return Err("Storm closed this sector");
                }
                if stock[0] < self.cost(i) {
                    return Err("Need more steel");
                }
                if self.route_to(i).is_none() {
                    return Err("Extend from a connected depot");
                }
            }
            Order::Deliver(i) => {
                let Some(k) = PORTS.iter().position(|&p| p == i) else {
                    return Err("Choose a terminal");
                };
                if self.served[k] {
                    return Err("Delivered this turn");
                }
                let (_, lift) = self.dispatch(i).ok_or("Connect this terminal first")?;
                let mut cost = self.cargo(i);
                if lift {
                    cost[2] += 2;
                    if stock[2] < cost[2] {
                        return Err("Need power for airlift");
                    }
                }
                if cost.iter().zip(stock).any(|(&n, have)| n > have) {
                    return Err("Missing cargo or fuel");
                }
            }
            Order::Trade(a, b) => {
                if a >= 3 || b >= 3 || a == b {
                    return Err("Choose different goods");
                }
                if stock[a] < 2 {
                    return Err("Need two to exchange");
                }
                if self.stock[1 - self.turn][b] == 0 {
                    return Err("Rival has none to trade");
                }
            }
            Order::Salvage => {}
        }
        Ok(())
    }
    pub fn play(&mut self, order: Order) -> Result<(), &'static str> {
        self.check(order)?;
        let p = self.turn;
        let other = 1 - p;
        let mut path = vec![];
        let event = match order {
            Order::Depot(i) => {
                self.stock[p][0] -= self.cost(i);
                self.owner[i] = Some(p);
                format!("opened {}", name(i))
            }
            Order::Deliver(i) => {
                let (delivery, lift) = self.dispatch(i).ok_or("Route closed")?;
                path = delivery;
                if lift {
                    self.stock[p][2] -= 2;
                }
                let toll = self.toll(&path);
                self.stock[other][2] += toll;
                for (k, n) in self.cargo(i).into_iter().enumerate() {
                    self.stock[p][k] -= n;
                }
                self.served[usize::from(i == PORTS[1])] = true;
                self.score[p] += self.price(i);
                format!("{}  +{} pts · {} toll", name(i), self.price(i), toll)
            }
            Order::Trade(a, b) => {
                self.stock[p][a] -= 2;
                self.stock[other][a] += 2;
                self.stock[p][b] += 1;
                self.stock[other][b] -= 1;
                format!("traded 2 {} for {}", GOODS[a], GOODS[b])
            }
            Order::Salvage => {
                self.stock[p][0] += 1;
                self.stock[p][1] += 1;
                "salvaged steel and fuel".into()
            }
        };
        self.route = path;
        self.actions -= 1;
        self.log
            .push_front(format!("{}  {}", SIDES[p].get_name(), event));
        self.log.truncate(6);
        Ok(())
    }
    fn end(&mut self) {
        self.turn = 1 - self.turn;
        self.actions = ACTIONS;
        self.served = [false; 2];
        if self.turn == 0 {
            self.round += 1;
            if self.finished() {
                return;
            }
            for (i, owner) in self.owner.iter().enumerate() {
                if i != Self::storm(self.round)
                    && let Some(p) = owner
                {
                    self.stock[*p][good(i)] += 1;
                }
            }
        }
    }
    pub fn choose(&self) -> Order {
        let mut ports = PORTS;
        ports.sort_by_key(|&i| std::cmp::Reverse(self.price(i)));
        for i in ports {
            if self.check(Order::Deliver(i)).is_ok() {
                return Order::Deliver(i);
            }
        }
        for port in ports {
            if self.served[usize::from(port == PORTS[1])] {
                continue;
            }
            if self.route_to(port).is_some() {
                let stock = self.stock[self.turn];
                for (b, n) in self.cargo(port).into_iter().enumerate() {
                    if stock[b] < n
                        && let Some(a) = (0..3)
                            .filter(|&a| {
                                self.check(Order::Trade(a, b)).is_ok()
                                    && stock[a] >= self.cargo(port)[a] + 2
                            })
                            .max_by_key(|&a| stock[a])
                    {
                        return Order::Trade(a, b);
                    }
                }
                continue;
            }
            if let Some(i) = (0..N)
                .filter(|&i| self.check(Order::Depot(i)).is_ok())
                .min_by_key(|&i| {
                    (
                        distance(i, port),
                        i == Self::storm(self.round + 1),
                        self.cost(i),
                        distance(i, HQ[self.turn]),
                    )
                })
            {
                return Order::Depot(i);
            }
        }
        Order::Salvage
    }
    pub fn finish_round(&mut self) {
        if self.finished() {
            return;
        }
        self.end();
        for _ in 0..ACTIONS {
            if self.play(self.choose()).is_err() {
                break;
            }
        }
        self.end();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refused_orders_are_atomic() {
        let mut g = Game::new([false; N]);
        for order in [
            Order::Depot(12),
            Order::Depot(24),
            Order::Deliver(2),
            Order::Trade(0, 0),
            Order::Depot(N),
        ] {
            let before = g.clone();
            assert!(g.play(order).is_err());
            assert_eq!(g, before);
        }
    }
    #[test]
    fn rival_relays_pay_only_on_dispatch() {
        let mut g = Game::new([false; N]);
        g.owner[5] = Some(0);
        g.owner[6] = Some(1);
        g.owner[1] = Some(1);
        assert_eq!(g.route_to(2), Some(vec![10, 5, 6, 1, 2]));
        g.play(Order::Deliver(2)).unwrap();
        assert_eq!((g.score, g.stock[1][2], g.stock[0][1]), ([5, 0], 4, 1));
        assert!(g.play(Order::Deliver(2)).is_err());
        g.finish_round();
        assert!(g.route_to(2).is_none());
    }
    #[test]
    fn chinook_bridges_one_gap_without_building_a_depot() {
        let mut g = Game::new([false; N]);
        g.owner[5] = Some(0);
        g.owner[0] = Some(0);
        assert_eq!(g.dispatch(2), Some((vec![10, 5, 0, 1, 2], true)));
        g.play(Order::Deliver(2)).unwrap();
        assert_eq!(g.stock[0], [5, 1, 0]);
        assert!(g.owner[1].is_none());
    }
    #[test]
    fn exchange_conserves_goods() {
        let mut g = Game::new([false; N]);
        g.play(Order::Trade(0, 2)).unwrap();
        assert_eq!(g.stock, [[3, 3, 3], [7, 3, 1]]);
    }
    #[test]
    fn bots_can_finish_even_on_rough_maps() {
        for hills in [[false; N], [true; N]] {
            let mut g = Game::new(hills);
            for _ in 0..ROUNDS {
                for _ in 0..ACTIONS {
                    g.play(g.choose()).unwrap();
                }
                assert!(g.play(Order::Salvage).is_err());
                g.finish_round();
            }
            assert!(g.finished());
            assert!(g.score.iter().all(|&n| n > 0));
            let before = g.clone();
            g.finish_round();
            assert_eq!(g, before);
        }
    }
}
