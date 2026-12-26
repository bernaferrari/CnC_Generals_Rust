//! A command team and one detachment per Fire Base. Stamina belongs to
//! the detachment, so a transfer cannot reset a screen under fire.
use crate::field::{Point, nearest};
use glam::Vec2;
use serde::Serialize;
use switchback::{Battle, Event, Phase, Unit};

#[derive(Clone, Serialize)]
pub struct Squad {
    // 0 is the command center. The remaining keys are tower index + 1.
    pub source: usize,
    pub position: Point,
    pub goal: Point,
    pub axis: Point,
    pub strength: u32,
    pub regroup: u32,
    pub walking: bool,
    pub guarding: bool,
    pub firing: [bool; 3],
    pub facing: [f32; 3],
}
pub const STRENGTH: u32 = 360;

impl Squad {
    pub fn order(&mut self, roads: &[Vec<Point>], point: Point, planning: bool) {
        self.guarding = false;
        let (q, v, _) = nearest(roads, point);
        self.goal = q.to_array();
        self.axis = v.perp().to_array();
        if planning {
            self.position = self.goal;
        }
        self.walking = self.position != self.goal;
    }
    pub fn guard(&mut self, derrick: Point, planning: bool) {
        self.guarding = true;
        self.goal = derrick;
        self.axis = [1., 0.];
        if planning {
            self.position = derrick;
        }
        self.walking = self.position != self.goal;
        self.firing = [false; 3];
    }
    pub fn member(&self, slot: usize) -> Point {
        if self.guarding && !self.walking {
            let angle = slot as f32 * std::f32::consts::TAU / 3. + 0.65;
            return (Vec2::from(self.position) + Vec2::from_angle(angle) * 1.05).to_array();
        }

        let side = Vec2::from(self.axis);
        let position = Vec2::from(self.position);
        (position
            + side * (slot as f32 - 1.) * 0.92
            + side.perp() * if slot == 1 { 0.25 } else { 0. })
        .to_array()
    }
    fn advance(&mut self, units: &mut [Unit], fx: &mut Vec<Event>, tick: u32, power: f32) {
        self.firing = [false; 3];
        let delta = Vec2::from(self.goal) - Vec2::from(self.position);
        self.walking = delta.length() > 0.16;
        if self.walking {
            self.position = (Vec2::from(self.position) + delta.normalize() * 0.16).to_array();
            self.facing.fill(delta.to_angle());
        } else {
            self.position = self.goal;
        }
        if self.regroup > 0 {
            self.regroup -= 1;
            if self.regroup == 0 {
                self.strength = STRENGTH;
            }
            return;
        }
        if self.walking || self.guarding {
            return;
        }
        let mut held = [usize::MAX; 3];
        let mut cost = 0;
        for slot in 0..3 {
            let src = self.member(slot);
            let distance = |u: &Unit| Vec2::from(src).distance(u.pos.into());
            let target = units
                .iter_mut()
                .filter(|u| u.hp > 0. && distance(u) < 3.1 && !held.contains(&u.id))
                .min_by(|a, b| distance(a).total_cmp(&distance(b)));
            let Some(u) = target else { continue };
            let dir = Vec2::from(u.pos) - Vec2::from(src);
            self.facing[slot] = dir.to_angle();
            if dir.length() < 1.12 {
                held[slot] = u.id;
                if u.kind == 7 {
                    u.slow = u.slow.max(3);
                    cost += 5;
                } else {
                    u.stun = u.stun.max(1);
                    cost += if matches!(u.kind, 2 | 3) { 2 } else { 1 };
                }
            }
            if (tick + slot as u32 * 5).is_multiple_of(17) {
                self.firing[slot] = true;
                u.hp -= power
                    * if u.kind == crate::field::REBEL {
                        2.5
                    } else {
                        1.
                    };
                fx.push(Event(0, src, u.pos, 0.));
            }
        }
        self.strength = self.strength.saturating_sub(cost);
        if self.strength == 0 {
            self.regroup = 240;
        }
    }
}

pub fn income(battle: &Battle) -> u32 {
    if battle.state().plan.mode == 0 { 1 } else { 3 }
}
pub fn transfer(squads: &mut [Squad], a: usize, dest: usize) {
    for squad in squads {
        if squad.source == a + 1 {
            squad.source = dest + 1
        } else if squad.source == dest + 1 {
            squad.source = a + 1
        }
    }
}
pub fn sync(squads: &mut Vec<Squad>, battle: &mut Battle, roads: &[Vec<Point>]) {
    let plan = &battle.state().plan;
    let available = |source: usize| {
        source == 0
            || plan.towers[source - 1]
                .as_ref()
                .is_some_and(|t| t.kind == 1)
    };
    squads.retain(|s| available(s.source));
    for source in 0..=plan.towers.len() {
        if !available(source) || squads.iter().any(|s| s.source == source) {
            continue;
        }
        let rally = if source == 0 {
            roads[0][roads[0].len() / 3]
        } else {
            battle.map().pads[source - 1]
        };
        let mut team = Squad {
            source,
            goal: rally,
            position: rally,
            axis: [0., 1.],
            strength: STRENGTH,
            regroup: 0,
            walking: false,
            guarding: false,
            firing: [false; 3],
            facing: [std::f32::consts::PI; 3],
        };
        team.order(roads, rally, true);
        squads.push(team);
    }
    if plan.phase != Phase::Active {
        for team in squads.iter_mut() {
            team.strength = STRENGTH;
            team.regroup = 0;
            team.walking = false;
            team.position = team.goal;
            team.firing = [false; 3];
        }
    }
    let held = squads
        .iter()
        .any(|s| s.guarding && !s.walking && s.regroup == 0);
    battle.set_bounty_bonus(if held { income(battle) } else { 0 });
}

pub fn tick(squads: &mut [Squad], battle: &mut Battle) {
    let tick = battle.state().plan.ticks;
    let power = 5.5 * battle.health_scale().sqrt();
    let guards = crate::field::sentries(*battle.map().roads[0].last().unwrap());
    battle.support(|units, fx| {
        for team in squads {
            team.advance(units, fx, tick, power);
        }
        // The two fixed machine guns cover the last few seconds of the
        // approach. They can pick off stragglers, but cannot stop armor.
        for (i, src) in guards.into_iter().enumerate() {
            if !(tick + i as u32 * 3).is_multiple_of(6) {
                continue;
            }
            if let Some(enemy) = units
                .iter_mut()
                .filter(|u| u.hp > 0. && Vec2::from(u.pos).distance(src.into()) < 4.7)
                .min_by(|a, b| a.left.total_cmp(&b.left))
            {
                enemy.hp -= power
                    * if enemy.kind == crate::field::REBEL {
                        4.0
                    } else {
                        1.0
                    };
                fx.push(Event(0, src, enemy.pos, 0.));
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::field::formations;
    use switchback::campaign::{Spawn, campaign};

    #[test]
    fn a_screen_holds_three_files_then_needs_to_regroup() {
        let mut map = formations(campaign().remove(0));
        let gate = map.roads[0][0];
        map.waves[0].spawns = (0..3)
            .map(|lane| Spawn {
                lane,
                kind: 2,
                tick: 0,
            })
            .collect();
        let mut game = Battle::new(map, 0);
        assert!(game.act("build", 0, 0, [0.; 2]));
        assert!(game.act("start", 0, 0, [0.; 2]));
        game.advance(1);
        let mut squads = Vec::new();
        let roads = game.map().roads[..1].to_vec();
        sync(&mut squads, &mut game, &roads);
        let squad = &mut squads[0];
        squad.order(&game.map().roads[..1], gate, true);
        let start = game.state().units.iter().map(|u| u.pos).collect::<Vec<_>>();
        assert!(start[0] != start[1] && start[0] != start[2] && start[1] != start[2]);
        for _ in 0..60 {
            tick(&mut squads, &mut game);
            game.advance(1);
        }
        assert_eq!(
            game.state().units.iter().map(|u| u.pos).collect::<Vec<_>>(),
            start
        );
        assert_eq!(squads[0].regroup, 240);
        tick(&mut squads, &mut game);
        game.advance(1);
        assert_ne!(game.state().units[0].pos, start[0]);
        for _ in 0..239 {
            tick(&mut squads, &mut game);
        }
        assert_eq!(squads[0].strength, STRENGTH);
    }
}
