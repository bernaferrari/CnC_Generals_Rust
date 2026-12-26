use super::*;

impl Battle {
    pub(super) fn step(&mut self) {
        self.spawn();
        let s = &mut self.state;
        s.elapsed += 1;
        s.plan.ticks += 1;
        s.swap_cd = s.swap_cd.saturating_sub(1);
        s.strike_cd = s.strike_cd.saturating_sub(1);
        for u in &mut s.units {
            u.travel(&self.mission.roads[u.lane]);
            if u.left <= 0. {
                let loss = [1, 1, 3, 2, 2, 1, 2, 10, 1][u.kind];
                s.plan.life = s.plan.life.saturating_sub(loss);
                s.plan.leaks += loss;
                s.events.push(Event(7, u.pos, u.pos, loss as f32));
            }
        }
        s.units.retain(|u| u.left > 0.);
        if s.plan.life == 0 {
            s.plan.phase = Phase::Lost;
            return;
        }
        for i in 0..s.units.len() {
            let u = &s.units[i];
            if u.stun > 0 || u.hp <= 0. {
                continue;
            }
            let (kind, origin) = (u.kind, u.pos);
            if kind == 3 || (kind == 4 && s.elapsed.is_multiple_of(30)) {
                for (j, other) in s.units.iter_mut().enumerate() {
                    if i != j && other.hp > 0. && dist(other.pos, origin) < 2.65 {
                        if kind == 3 {
                            other.shield = true;
                        } else if other.hp < other.max {
                            other.hp = (other.hp + other.max.min(220.) * 0.09).min(other.max);
                            s.events.push(Event(10, origin, other.pos, 0.));
                        }
                    }
                }
            }
        }
        for i in 0..self.mission.pads.len() {
            if let Some(mut tower) = self.state.plan.towers[i].take() {
                self.fire(&mut tower, self.mission.pads[i], self.range_bonus[i]);
                self.state.plan.towers[i] = Some(tower);
            }
        }
        self.remove_dead();
        let s = &self.state;
        if s.units.is_empty() && s.cursor == self.mission.waves[s.plan.wave].spawns.len() {
            self.wave_over();
        }
    }

    fn spawn(&mut self) {
        let scale = self.health_scale();
        let s = &mut self.state;
        let wave = &self.mission.waves[s.plan.wave];
        while let Some(spawn) = wave
            .spawns
            .get(s.cursor)
            .filter(|spawn| spawn.tick <= s.elapsed)
        {
            let (lane, kind) = (spawn.lane, spawn.kind);
            let hp = HP[kind] * scale;
            s.units.push(Unit {
                id: s.cursor,
                kind,
                lane,
                pos: self.mission.roads[lane][0],
                facing: 0.,
                hp,
                max: hp,
                left: self.lengths[lane],
                slow: 0,
                shield: false,
                stun: 0,
                marked: 0,
                segment: 1,
                burn: 0,
            });
            s.cursor += 1;
        }
    }
    pub(super) fn remove_dead(&mut self) {
        let s = &mut self.state;
        s.units.retain(|u| {
            if u.hp > 0. {
                return true;
            }
            s.plan.kills += 1;
            let bounty = [4, 3, 7, 6, 6, 5, 6, 51, 1][u.kind] + self.bounty_bonus;
            s.plan.cash += bounty;
            let effect = if u.kind == 8 { 11 } else { 6 };
            s.events.push(Event(effect, u.pos, u.pos, bounty as f32));
            false
        });
    }

    fn fire(&mut self, t: &mut Tower, src: Point, bonus: f32) {
        t.boost = t.boost.saturating_sub(1);
        t.jammed = self
            .state
            .units
            .iter()
            .any(|u| u.kind == 6 && u.hp > 0. && u.stun == 0 && dist(src, u.pos) < 3.5);
        if t.cd > 0 {
            t.cd = t.cd.saturating_sub(if t.boost > 0 { 2 } else { 1 });
            if t.cd > 0 {
                return;
            }
        }
        let k = t.kind;
        let range = self.range(t) + bonus;
        let score = |u: &Unit| match t.priority {
            1 => -u.hp,
            2 => -SPEED[u.kind],
            _ => u.left,
        };
        let Some((first, target)) = self
            .state
            .units
            .iter()
            .enumerate()
            .filter(|(_, u)| u.hp > 0. && dist(src, u.pos) <= range)
            .min_by(|(_, a), (_, b)| {
                score(a)
                    .total_cmp(&score(b))
                    .then_with(|| a.left.total_cmp(&b.left))
            })
        else {
            return;
        };
        let hit = target.pos;
        t.facing = (hit[1] - src[1]).atan2(hit[0] - src[0]);
        let spec = (k, t.branch);
        let mut cd = [12., 55., 24., 74., 40., 57.][k];
        if t.jammed {
            cd *= 1.65;
        }
        if self.has(14) {
            cd *= 0.85;
        }
        if spec == (0, 1) {
            cd *= 0.65;
        }
        t.cd = cd as u32;
        let mut damage = [10., 41., 11., 92., 26., 54.][k] * [0., 1., 1.85, 3.15][t.level as usize];
        if self.has(0) {
            damage *= 1.18;
        }
        let area = if self.has(11) { 1.25 } else { 1. };
        let radius = match k {
            1 => {
                if t.branch == 2 {
                    2.65
                } else {
                    1.85
                }
            }
            2 => {
                if t.branch == 2 {
                    2.7
                } else {
                    1.45
                }
            }
            5 => {
                if t.branch == 1 {
                    2.45
                } else {
                    1.25
                }
            }
            _ => 0.,
        } * area;
        let hops = match spec {
            (4, _) => (if t.branch == 1 { 5 } else { 3 }) + usize::from(self.has(11)),
            (3, 2) => 2,
            _ => 1,
        };
        let mut from = src;
        let mut next = first;
        let mut visited = [usize::MAX; 6];
        for hop in 0..hops {
            if hop > 0 {
                let candidate = self
                    .state
                    .units
                    .iter()
                    .enumerate()
                    .filter(|(i, u)| {
                        !visited.contains(i)
                            && u.hp > 0.
                            && if k == 3 {
                                dist(src, u.pos) <= range
                            } else {
                                dist(from, u.pos) < 2.9
                            }
                    })
                    .min_by(|(_, a), (_, b)| dist(from, a.pos).total_cmp(&dist(from, b.pos)));
                let Some((i, _)) = candidate else { break };
                next = i;
            }
            visited[hop] = next;
            let end = self.state.units[next].pos;
            self.state.events.push(Event(k, from, end, radius));
            for i in 0..self.state.units.len() {
                let u = &self.state.units[i];
                if u.hp <= 0. || (i != next && (radius == 0. || dist(u.pos, end) > radius)) {
                    continue;
                }
                let mut power = damage;
                if i != next {
                    power *= if k == 2 { 1. } else { 0.68 };
                }
                if hop > 0 {
                    power *= if k == 3 { 0.9 } else { 0.72 };
                }
                if u.kind == 5 && k == 5 {
                    power *= 1.75;
                }
                if spec == (5, 2) && matches!(u.kind, 2 | 3 | 7) {
                    power *= 2.;
                }
                if spec == (3, 1) && u.hp <= u.max * 0.45 {
                    power *= 2.4;
                }
                if u.marked > 0 {
                    power *= 1.45;
                }
                if self.has(10) && u.slow > 0 {
                    power *= 1.35;
                }
                if self.has(12) && matches!(u.kind, 2 | 7) {
                    power *= 1.4;
                }
                if self.has(13) && u.left <= self.lengths[u.lane] * 0.25 {
                    power *= 1.55;
                }
                if k != 3 && spec != (0, 2) && !self.has(2) {
                    if u.shield {
                        power *= 0.64;
                    }
                    if matches!(u.kind, 2 | 7) {
                        power *= if k == 0 { 0.54 } else { 0.83 };
                    }
                }
                let u = &mut self.state.units[i];
                if spec == (1, 1) {
                    u.burn = 90;
                }
                if k == 2 && u.kind != 5 {
                    u.slow = if t.branch == 2 { 78 } else { 48 };
                }
                if spec == (2, 1) {
                    u.marked = 60;
                }
                if spec == (4, 2) {
                    u.stun = if u.kind == 7 { 4 } else { 12 };
                }
                u.hp -= power;
                if u.hp <= 0. {
                    t.kills += 1;
                }
            }
            if k == 4 {
                from = end;
            }
        }
    }
}

impl Unit {
    fn travel(&mut self, road: &[Point]) {
        self.shield = false;
        if self.burn > 0 {
            self.hp -= 1.15;
            self.burn -= 1;
            if self.hp <= 0.0 {
                return;
            }
        }
        self.marked = self.marked.saturating_sub(1);
        self.slow = self.slow.saturating_sub(1);
        if self.stun > 0 {
            self.stun -= 1;
            return;
        }
        let mut step = SPEED[self.kind] / 30.;
        if self.slow > 0 {
            step *= if self.kind == 7 { 0.77 } else { 0.52 };
        }
        self.left -= step;
        while let Some(&to) = road.get(self.segment) {
            let d = dist(to, self.pos);
            if d > step {
                self.facing = (to[1] - self.pos[1]).atan2(to[0] - self.pos[0]);
                self.pos[0] += (to[0] - self.pos[0]) * step / d;
                self.pos[1] += (to[1] - self.pos[1]) * step / d;
                return;
            }
            step -= d;
            self.pos = to;
            self.segment += 1;
        }
        self.left = 0.;
    }
}
