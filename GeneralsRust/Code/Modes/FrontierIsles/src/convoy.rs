//! Breakwater. The simulation runs in fixed steps. Orders are editable while paused.
use glam::{Vec2, vec2};
pub const STEP: f32 = 1. / 30.;
pub const GATES: [f32; 3] = [-1.46, 1.46, 3.86];
pub const POSTS: [Vec2; 2] = [vec2(-2.12, -1.55), vec2(2.08, 1.55)];
fn smooth(x: f32) -> f32 {
    let t = ((x - 0.61) * 1.14).clamp(0., 1.);
    t * t * (3. - 2. * t)
}
pub fn route(x: f32) -> Vec2 {
    vec2(x, 0.64 * (x * 1.46).sin() * smooth(x.abs()))
}
pub fn bank(y: f32) -> f32 {
    0.21 * (y * 1.7).sin() + 0.11 * y
}
pub fn ground(p: Vec2) -> Vec2 {
    let mut v = p.clamp(vec2(-4.35, -2.36), vec2(4.35, 2.36));
    if (v.x - bank(v.y)).abs() < 0.51 && v.y.abs() > 0.24 {
        v.x = bank(v.y) + if v.x < bank(v.y) { -0.54 } else { 0.54 };
    }
    v
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Side {
    Escort,
    Raiders,
    Freight,
}
pub struct Vehicle {
    pub pos: Vec2,
    pub facing: Vec2,
    pub hp: i32,
    pub side: Side,
    pub slot: usize,
    pub order: Option<Vec2>,
    cooldown: f32,
}
impl Vehicle {
    fn new(side: Side, slot: usize, pos: Vec2) -> Self {
        Self {
            side,
            slot,
            pos,
            facing: if side == Side::Raiders {
                -Vec2::X
            } else {
                Vec2::X
            },
            hp: 100,
            order: None,
            cooldown: 0.25,
        }
    }
    fn advance(&mut self, to: Vec2, speed: f32) {
        let mut goal = ground(to);
        let p = self.pos;
        let side = if p.x < bank(p.y) { -1. } else { 1. };
        let shore = (p.x - bank(p.y)).abs();
        if (goal.x - bank(goal.y)) * side < 0. {
            goal = if shore > 0.52 && p.y.abs() > 0.15 {
                vec2(side * 0.68, 0.)
            } else {
                vec2(-side * 0.68, 0.)
            };
        } else if shore < 0.52 && goal.y.abs() > 0.24 {
            goal = vec2(side * 0.68, 0.)
        }
        let delta = goal - p;
        if delta.length() > 0.035 {
            self.facing = delta.normalize();
            self.pos += delta.clamp_length_max(speed * STEP);
            if self.pos.y.abs() > 0.24 && (self.pos.x - bank(self.pos.y)) * side < 0.51 {
                self.pos.x = bank(self.pos.y) + side * 0.51;
            }
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Ready,
    Moving,
    Paused,
    Won,
    Lost,
}
pub struct Effect {
    pub pos: Vec2,
    pub from: Option<Vec2>,
    pub age: f32,
}
pub struct Run {
    pub units: Vec<Vehicle>,
    pub phase: Phase,
    pub leg: usize,
    pub x: f32,
    pub effects: Vec<Effect>,
    pub captured: [bool; 2],
    pub funds: u8,
    pub time: f32,
    pub strike: Option<(Vec2, f32)>,
    pub selection: Option<usize>,
    pub kills: usize,
    pub notice: Option<(&'static str, f32)>,
    wave: usize,
}
impl Run {
    pub fn new() -> Self {
        let mut units = vec![];
        for i in 0..3 {
            let mut truck = Vehicle::new(Side::Freight, i, route(-3.18 - i as f32 * 0.46));
            truck.facing = (route(truck.pos.x + 0.01) - truck.pos).normalize();
            units.push(truck);
            units.push(Vehicle::new(
                Side::Escort,
                i,
                [vec2(-2.68, 0.32), vec2(-3.15, 1.22), vec2(-3.76, -0.46)][i],
            ));
        }
        let mut s = Self {
            units,
            phase: Phase::Ready,
            leg: 0,
            x: -3.18,
            effects: vec![],
            captured: [false; 2],
            funds: 2,
            time: 0.,
            strike: None,
            selection: None,
            kills: 0,
            notice: None,
            wave: 0,
        };
        s.spawn();
        s
    }
    fn spawn(&mut self) {
        let (x, y, count) = [
            (-1.54, -2.14, 3),
            (-0.98, 2.25, 3),
            (1.35, -2.2, 4),
            (2.25, 2.3, 4),
            (3.58, -2.2, 5),
        ][self.wave];
        for i in 0..count {
            let p = vec2(
                x + (i as f32 - (count - 1) as f32 * 0.5) * 0.34,
                y * (1. - (i % 2) as f32 * 0.16),
            );
            self.units.push(Vehicle::new(Side::Raiders, i, ground(p)));
        }
        self.wave += 1;
    }
    pub fn count(&self, side: Side) -> usize {
        self.units
            .iter()
            .filter(|u| u.side == side && u.hp > 0)
            .count()
    }
    pub fn toggle(&mut self) {
        self.phase = match self.phase {
            Phase::Moving => Phase::Paused,
            Phase::Ready | Phase::Paused => Phase::Moving,
            _ => return,
        };
    }
    pub fn order(&mut self, goal: Option<Vec2>) {
        let mut k = 0;
        for (i, u) in self.units.iter_mut().enumerate() {
            if u.hp <= 0 || u.side != Side::Escort || self.selection.is_some_and(|s| s != i) {
                continue;
            }
            u.order = goal.map(|p| {
                ground(
                    p + if k == 0 {
                        Vec2::ZERO
                    } else {
                        Vec2::from_angle(k as f32 * 2.4) * 0.36
                    },
                )
            });
            k += 1;
        }
    }
    pub fn recruit(&mut self) {
        if self.funds < 2 || self.count(Side::Escort) >= 6 {
            return;
        }
        let Some(slot) = (0..6).find(|&i| {
            !self
                .units
                .iter()
                .any(|u| u.side == Side::Escort && u.hp > 0 && u.slot == i)
        }) else {
            return;
        };
        self.funds -= 2;
        self.units.push(Vehicle::new(
            Side::Escort,
            slot,
            ground(route(self.x) + vec2(-0.55, 0.48)),
        ));
        self.notice = Some(("Reinforcements joined", 2.));
    }
    pub fn repair(&mut self) {
        if self.funds == 0 || !self.damaged() {
            return;
        }
        self.funds -= 1;
        for u in &mut self.units {
            if u.side != Side::Raiders && u.hp > 0 {
                u.hp = (u.hp + 40).min(100);
            }
        }
        self.notice = Some(("Field repairs complete", 2.));
    }
    pub fn damaged(&self) -> bool {
        self.units
            .iter()
            .any(|u| u.side != Side::Raiders && (1..100).contains(&u.hp))
    }
    pub fn air(&mut self, p: Vec2) {
        if self.funds == 0 || self.strike.is_some() {
            return;
        }
        self.funds -= 1;
        self.strike = Some((p, 0.));
    }
    fn damage(&mut self, i: usize, dmg: i32) {
        let u = &mut self.units[i];
        if u.hp <= 0 {
            return;
        }
        u.hp = (u.hp - dmg).max(0);
        if u.hp == 0 {
            self.effects.push(Effect {
                pos: u.pos,
                from: None,
                age: 0.,
            });
            if u.side == Side::Raiders {
                self.kills += 1
            }
            if self.selection == Some(i) {
                self.selection = None
            }
        }
    }
    pub fn tick(&mut self) {
        if self.phase != Phase::Moving {
            return;
        }
        self.time += STEP;
        if let Some((_, t)) = &mut self.notice {
            *t -= STEP;
            if *t <= 0. {
                self.notice = None;
            }
        }
        self.effects.retain_mut(|e| {
            e.age += STEP;
            e.age < if e.from.is_some() { 0.17 } else { 1.65 }
        });
        if let Some((pos, age)) = self.strike {
            if age < 1. && age + STEP >= 1. {
                self.effects.push(Effect {
                    pos,
                    from: None,
                    age: 0.,
                });
                for i in 0..self.units.len() {
                    let u = &self.units[i];
                    if u.side == Side::Raiders && u.pos.distance(pos) < 0.94 {
                        self.damage(i, 120)
                    }
                }
            }
            self.strike = (age < 2.).then_some((pos, age + STEP));
        }
        self.x = (self.x + STEP * 0.13).min(GATES[self.leg]);
        if self.wave < 5 && self.x > [-4., -2.22, -1.30, 0.75, 1.94][self.wave] {
            self.spawn()
        }
        for i in 0..self.units.len() {
            let u = &self.units[i];
            if u.hp <= 0 {
                continue;
            }
            let slot = u.slot;
            let foe = u.side == Side::Raiders;
            if u.side == Side::Freight {
                let p = route(self.x - slot as f32 * 0.46);
                let unit = &mut self.units[i];
                unit.facing = (p - unit.pos).normalize_or(unit.facing);
                unit.pos = p;
                continue;
            }
            let target = self
                .units
                .iter()
                .enumerate()
                .filter(|(_, v)| v.hp > 0 && (v.side == Side::Raiders) != foe)
                .min_by(|(_, a), (_, b)| {
                    a.pos
                        .distance_squared(u.pos)
                        .total_cmp(&b.pos.distance_squared(u.pos))
                })
                .map(|(j, v)| (j, v.pos));
            let offset = [
                vec2(0.5, -0.42),
                vec2(0., 0.58),
                vec2(-0.82, -0.56),
                vec2(-0.82, 0.53),
                vec2(0.56, 0.49),
                vec2(-0.28, -0.6),
            ][slot];
            let mut dest = u
                .order
                .unwrap_or_else(|| route(self.x + offset.x) + vec2(0., offset.y));
            let mut hit = None;
            if let Some((j, pos)) = target {
                let distance = pos.distance(u.pos);
                if foe {
                    dest = if distance < 0.83 { u.pos } else { pos };
                }
                if distance < if foe { 1.0 } else { 1.52 } && u.cooldown <= 0. {
                    self.effects.push(Effect {
                        pos,
                        from: Some(u.pos),
                        age: 0.,
                    });
                    hit = Some(j);
                }
            }
            let u = &mut self.units[i];
            u.advance(dest, if foe { 0.43 } else { 0.91 });
            u.cooldown -= STEP;
            if let Some(j) = hit {
                u.cooldown = if foe { 0.85 } else { 0.64 };
                self.damage(j, if foe { 7 } else { 26 });
            }
        }
        for (k, p) in POSTS.into_iter().enumerate() {
            if !self.captured[k]
                && self
                    .units
                    .iter()
                    .any(|u| u.hp > 0 && u.side == Side::Escort && p.distance(u.pos) < 0.45)
            {
                self.captured[k] = true;
                self.funds += 2;
                self.notice = Some(("Supply post secured   +2", 2.4));
            }
        }
        if self.count(Side::Freight) < 2 {
            self.phase = Phase::Lost
        } else if self.x >= GATES[self.leg] {
            if self.leg == 2 {
                self.phase = Phase::Won
            } else {
                self.leg += 1;
                self.funds += 1;
                self.phase = Phase::Ready;
                self.notice = None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn crossing() {
        for sign in [-1., 1.] {
            for y in [-2., -1., 0., 1., 2.] {
                let goal = vec2(2. * sign, -y);
                let mut u = Vehicle::new(Side::Escort, 0, vec2(-2. * sign, y));
                for _ in 0..420 {
                    u.advance(goal, 0.9);
                    assert!(u.pos.y.abs() <= 0.24 || (u.pos.x - bank(u.pos.y)).abs() >= 0.509);
                }
                assert!(u.pos.distance(goal) < 0.06, "{:?} -> {:?}", u.pos, goal);
            }
        }
    }
    #[test]
    fn support_changes_the_mission_outcome() {
        for active in [false, true] {
            let mut game = Run::new();
            for _ in 0..3000 {
                if game.phase == Phase::Ready {
                    if active {
                        game.recruit();
                    }
                    game.toggle()
                }
                if active
                    && game
                        .units
                        .iter()
                        .any(|u| u.hp > 0 && u.side != Side::Raiders && u.hp < 55)
                {
                    game.repair()
                }
                game.tick();
                if matches!(game.phase, Phase::Lost | Phase::Won) {
                    break;
                }
            }
            assert_eq!(game.phase, if active { Phase::Won } else { Phase::Lost });
        }
    }

    #[test]
    fn paused_orders_are_editable_and_capture_only_pays_once() {
        let mut r = Run::new();
        r.selection = Some(1);
        r.order(Some(POSTS[0]));
        assert!(r.units[3].order.is_none());
        r.tick();
        assert_eq!(r.time, 0.);
        r.air(vec2(-1.7, -1.7));
        r.toggle();
        for _ in 0..120 {
            r.tick();
        }
        assert!(r.captured[0]);
        assert_eq!(r.funds, 3);
        assert!(r.kills > 0);
        r.toggle();
        let pos = r.units[1].pos;
        r.order(None);
        for _ in 0..60 {
            r.tick();
        }
        assert_eq!(pos, r.units[1].pos);
        assert!(r.units[1].order.is_none());
    }
}
