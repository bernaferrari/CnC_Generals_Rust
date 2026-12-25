use super::*;

impl Battle {
    pub fn act(&mut self, op: &str, a: usize, b: usize, point: Point) -> bool {
        let phase = self.state.plan.phase;
        if phase == Phase::Draft && op == "pick" && self.state.plan.choices.contains(&a) {
            let p = &mut self.state.plan;
            p.mods.push(a);
            p.choices.clear();
            if a == 7 {
                p.cash += 200;
            }
            if a == 9 {
                p.cash += 80;
            }
            p.phase = Phase::Plan;
            return true;
        }
        if !matches!(phase, Phase::Plan | Phase::Active) {
            return false;
        }
        let live = phase == Phase::Active;
        let refund = self.refund(a);
        let price = self.price(a);
        let boosted = self.has(3);
        let swap_delay = if self.has(6) { 180 } else { 330 };
        let strike_delay = if self.has(5) { 540 } else { 900 };
        let power = self.health_scale() * if self.has(8) { 300. } else { 190. };
        let radius = if self.has(8) { 4.0 } else { 3.1 };
        let p = &mut self.state.plan;
        let occupied = |i: usize| p.towers.get(i).is_some_and(Option::is_some);
        match op {
            "start" if !live && p.towers.iter().any(Option::is_some) => {
                p.phase = Phase::Active;
            }
            "build" if b < 6 && a < p.towers.len() && !occupied(a) && p.cash >= COST[b] => {
                p.cash -= COST[b];
                p.towers[a] = Some(Tower {
                    kind: b,
                    level: 1,
                    branch: 0,
                    priority: 0,
                    spent: COST[b],
                    cd: 0,
                    boost: 0,
                    jammed: false,
                    kills: 0,
                    facing: std::f32::consts::PI,
                });
            }
            "sell" if occupied(a) => {
                p.cash += refund;
                p.towers[a] = None;
            }
            "upgrade" if price > 0 && p.cash >= price => {
                let Some(t) = &mut p.towers[a] else {
                    return false;
                };
                if (t.level == 1 && b != 0) || (t.level == 2 && !(1..=2).contains(&b)) {
                    return false;
                }
                p.cash -= price;
                t.spent += price;
                t.level += 1;
                t.branch = b;
            }
            "target" if occupied(a) && b < 3 => {
                if let Some(t) = p.towers[a].as_mut() {
                    t.priority = b;
                }
            }
            "swap" if occupied(a) && a != b && b < p.towers.len() && self.state.swap_cd == 0 => {
                p.towers.swap(a, b);
                if live {
                    self.state.swap_cd = swap_delay;
                    p.swaps += 1;
                    for i in [a, b] {
                        if let Some(t) = p.towers[i].as_mut() {
                            t.boost = if boosted { 210 } else { 120 };
                            t.cd = 0;
                        }
                    }
                }
                self.state
                    .events
                    .push(Event(9, self.mission.pads[a], self.mission.pads[b], 0.));
            }
            "strike"
                if live
                    && self.state.strike_cd == 0
                    && (-2.0..=34.).contains(&point[0])
                    && (-2.0..=20.).contains(&point[1]) =>
            {
                p.strikes += 1;
                self.state.strike_cd = strike_delay;
                self.state.events.push(Event(8, point, point, radius));
                for u in &mut self.state.units {
                    if dist(point, u.pos) <= radius {
                        u.hp -= power;
                    }
                }
                self.remove_dead();
            }
            _ => return false,
        }
        true
    }
}
