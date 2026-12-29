//! People who are not in this fight. Where shots are fired, where they land and
//! where something blew up is where they do not want to be. Each notices in his
//! own time, freezes for a moment, then runs for a place that is farther from
//! all of it, better still behind a wall, and never through the danger to get
//! there. When it has been quiet for a while he calms down and walks back.
//!
//! The hearing cursor and escape orders continue across saves.
use super::gunnery::{ChargeKind, noise, tick_age};
use super::{AIState, GameLogic, KindOf, Object, ObjectId, ScriptPresentationEffects};
use glam::{Vec2, Vec3, Vec3Swizzles};
use std::collections::BTreeMap;

/// Shots closer than this are his business.
const EARSHOT: f32 = 170.;
/// Dangers within this say which way not to run.
const WARY: f32 = 330.;
/// How long a place stays a bad one.
const MEMORY: u32 = 240;
/// Quiet for this long, and life goes on.
const CALM: u32 = 420;
/// Dangers closer together than this are one.
const LUMP: f32 = 24.;

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(super) struct Danger { pub at: Vec2, pub tick: u32 }

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
enum Mood {
    /// Rooted to the spot until then.
    Frozen(u32),
    Running,
    /// Out of it, keeping low and looking back.
    Hiding,
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct Scare { mood: Mood, home: Vec3, to: Vec2, heard: u32, chose: u32 }

#[derive(Default, Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(super) struct Bystanders {
    dangers: Vec<Danger>,
    scares: BTreeMap<ObjectId, Scare>,
    read: u32,
}

impl Bystanders {
    pub(super) fn idle(&self) -> bool {
        self.dangers.is_empty() && self.scares.is_empty()
    }

    pub(super) fn valid(&self, now: u32, valid_id: impl Fn(ObjectId) -> bool) -> bool {
        (self.read == 0 || tick_age(now, self.read) >= -1)
            && self.dangers.len() <= 160
            && self.dangers.iter().all(|d| d.at.is_finite() && tick_age(now, d.tick) >= 0)
            && self.scares.iter().all(|(&id, s)| {
                valid_id(id)
                    && s.home.is_finite()
                    && s.to.is_finite()
                    && tick_age(now, s.heard) >= 0
                    && (matches!(s.mood, Mood::Frozen(_)) || tick_age(now, s.chose) >= 0)
                    && !matches!(s.mood, Mood::Frozen(until) if tick_age(now, until) < -63)
            })
    }

    pub(super) fn write_crc(&self, crc: &mut game_engine::common::crc::WordCrc) {
        crc.write_u32(self.read);
        crc.write_u32(self.dangers.len() as u32);
        for danger in &self.dangers {
            for v in danger.at.to_array() { crc.write_f32(v); }
            crc.write_u32(danger.tick);
        }
        crc.write_u32(self.scares.len() as u32);
        for (id, scare) in &self.scares {
            crc.write_u32(id.0);
            match scare.mood {
                Mood::Frozen(until) => { crc.write_u32(0); crc.write_u32(until); }
                Mood::Running => crc.write_u32(1),
                Mood::Hiding => crc.write_u32(2),
            }
            for v in scare.home.to_array().into_iter().chain(scare.to.to_array()) {
                crc.write_f32(v);
            }
            crc.write_u32(scare.heard);
            crc.write_u32(scare.chose);
        }
    }

    fn note(&mut self, at: Vec2, tick: u32) {
        let full = self.dangers.len() >= 160;
        match self.dangers.iter_mut().find(|d| d.at.distance_squared(at) < LUMP * LUMP) {
            Some(d) if tick_age(tick, d.tick) > 0 => d.tick = tick,
            Some(_) => {}
            None if !full => self.dangers.push(Danger { at, tick }),
            None => {}
        }
    }
}

/// Distance from `p` to the nearest of them.
fn nearest(dangers: &[Danger], p: Vec2) -> f32 {
    dangers.iter().map(|d| d.at.distance(p)).fold(f32::INFINITY, f32::min)
}

/// Whether running from `from` to `to` leads closer to any of them on the way.
pub(super) fn leads_away(dangers: &[Danger], from: Vec2, to: Vec2) -> bool {
    dangers.iter().all(|d| {
        let start = d.at.distance(from);
        let way = to - from;
        let t = ((d.at - from).dot(way) / way.length_squared().max(1e-3)).clamp(0., 1.);
        // In the thick of it any step may pass somewhere close at first.
        (from + way * t).distance(d.at) >= 0.85 * start.min(90.) && to.distance(d.at) > start.min(EARSHOT)
    })
}

impl GameLogic {
    fn minds_his_own(&self, o: &Object) -> bool {
        o.is_kind_of(KindOf::Infantry) && o.is_alive() && !o.status.destroyed && o.transit.contained_by.is_none() && o.can_move()
            && !o.is_disabled() && !o.is_parachuting() && !o.can_attack()
            && o.owner_player_id.and_then(|id| self.get_player(id)).is_none_or(|p| p.team == super::Team::Neutral)
    }

    /// Dangers that matter to somebody at `at`.
    pub(super) fn dangers_near(&self, at: Vec2) -> Vec<Danger> {
        let mut near: Vec<_> = self.logistics.field_operations.crews.bystanders.dangers.iter().filter(|d| d.at.distance_squared(at) < WARY * WARY).copied().collect();
        near.sort_by(|a, b| a.at.distance_squared(at).total_cmp(&b.at.distance_squared(at)));
        near.truncate(24);
        near
    }

    /// A place to run to that is farther from every danger, and the way there
    /// too. Walls between him and the shooting count, company does not.
    pub(super) fn safe_spot(&self, id: ObjectId, dangers: &[Danger]) -> Option<Vec2> {
        let o = self.objects.get(&id)?;
        let from = o.get_position();
        let me = from.xz();
        let grid = &self.pathfinding_system.grid;
        let worst = dangers.iter().min_by(|a, b| a.at.distance_squared(me).total_cmp(&b.at.distance_squared(me)))?;
        // The middle of all of it, the near ones first.
        let away = dangers.iter().map(|d| (me - d.at) / d.at.distance_squared(me).max(60.)).sum::<Vec2>()
            .try_normalize().or_else(|| (me - worst.at).try_normalize())
            .unwrap_or_else(|| Vec2::from_angle(noise(id.0, 111) * std::f32::consts::TAU));
        let mut spots: Vec<(f32, Vec2)> = Vec::new();
        for i in 0..11u32 {
            let turn = (i.div_ceil(2) as f32) * 0.28 * if i % 2 == 0 { 1. } else { -1. } + 0.2 * (noise(id.0, 112) - 0.5);
            for (k, far) in [75., 125., 180.].into_iter().enumerate() {
                let far = far * (0.85 + 0.3 * noise(id.0 ^ i, 113 + k as u32));
                let to = me + Vec2::from_angle(turn).rotate(away) * far;
                let goal = Vec3::new(to.x, from.y, to.y);
                let cell = grid.world_to_grid(goal);
                if !grid.is_valid_pos(cell) || !grid.cell_passable_for(cell, generals_sim::pathfinding::SURFACE_GROUND, false) || !leads_away(dangers, me, to) { continue; }
                let hidden = grid.solid_contact(Vec3::new(worst.at.x, from.y, worst.at.y), goal, false).is_some();
                let company = self.logistics.field_operations.crews.bystanders.scares.iter().filter(|(other, s)| **other != id && s.to.distance_squared(to) < 14. * 14.).count();
                let worth = (nearest(dangers, to) - nearest(dangers, me)).min(170.) + if hidden { 70. } else { 0. }
                    - 0.35 * far - 35. * company as f32 + 24. * noise(id.0 ^ (i * 3 + k as u32), 114);
                spots.push((worth, to));
            }
        }
        spots.sort_by(|a, b| b.0.total_cmp(&a.0));
        spots.into_iter().take(6).map(|(_, to)| to).find(|to| {
            grid.quick_path_exists(from, Vec3::new(to.x, from.y, to.y)) && self.peril(*to) < 0.04
        })
    }

    /// Somebody was sent to a place of safety by others, see crew.rs.
    pub(super) fn escort(&mut self, id: ObjectId, to: Vec2) {
        let Some(home) = self.objects.get(&id).map(Object::get_position) else { return };
        let now = self.timing.frame;
        self.logistics.field_operations.crews.bystanders.scares.insert(id, Scare { mood: Mood::Running, home, to, heard: now, chose: now });
    }

    fn run_to(&mut self, id: ObjectId, to: Vec2, runs: bool) -> bool {
        let Some(at) = self.objects.get(&id).map(Object::get_position) else { return false };
        let goal = Vec3::new(to.x, at.y, to.y);
        let goal = goal.with_y(self.terrain_ground_height_at(goal).unwrap_or(at.y));
        if let Some(o) = self.objects.get_mut(&id) { o.orders.is_panicking = runs; }
        self.unit_command_script_move_to(id, goal)
    }

    pub(super) fn mind_bystanders(&mut self, effects: &mut ScriptPresentationEffects<'_>) {
        let now = self.timing.frame;
        if now.is_multiple_of(4) {
            let by = &mut self.logistics.field_operations.crews.bystanders;
            let read = by.read;
            by.read = now.wrapping_add(1);
            by.dangers.retain(|d| now.wrapping_sub(d.tick) < MEMORY);
            // Process directly in firing order. Later shots in the burst are
            // still pending, even if their timestamps have wrapped to zero.
            let audible = |tick| tick_age(now, tick) >= 0 && tick_age(tick, read) >= 0;
            for r in self.weapons.gunnery.rounds.iter().filter(|r| audible(r.tick)) {
                by.note(r.from.xz(), r.tick);
                by.note(r.to.xz(), r.tick);
            }
            for c in self.weapons.gunnery.charges.iter().filter(|c| c.kind == ChargeKind::Blast && audible(c.tick)) {
                by.note(c.at.xz(), c.tick);
            }
        }
        // Everybody looks up twice a second, not all on the same tick.
        if self.logistics.field_operations.crews.bystanders.idle() { return; }
        let turn: Vec<ObjectId> = self.objects.registered()
            .filter(|(id, o)| (id.0 ^ now) & 15 == 0 && self.minds_his_own(o)).map(|(id, _)| *id).collect();
        let mut looks_back = Vec::new();
        for id in turn {
            let Some(o) = self.objects.get(&id) else { continue };
            let at = o.get_position();
            let me = at.xz();
            let state = o.ai_state();
            let known = self.logistics.field_operations.crews.bystanders.scares.get(&id).copied();
            // Whoever is under way on somebody else's business carries on with it.
            if known.is_none() && state != AIState::Idle { continue; }
            let dangers = self.dangers_near(me);
            let loud = dangers.first().filter(|d| d.at.distance(me) < EARSHOT).map(|_| dangers.iter().map(|d| d.tick).min_by_key(|&tick| now.wrapping_sub(tick)).unwrap_or(0));
            let Some(mut scare) = known else {
                if loud.is_some() {
                    // The nearer it is, the sooner he understands.
                    let near = (nearest(&dangers, me) / EARSHOT).clamp(0., 1.);
                    let wait = (6. + 34. * near * (0.4 + noise(id.0, 115)) + 10. * noise(id.0, 116)) as u32;
                    self.logistics.field_operations.crews.bystanders.scares.insert(id, Scare { mood: Mood::Frozen(now.wrapping_add(wait)), home: at, to: me, heard: now, chose: 0 });
                }
                continue;
            };
            if let Some(tick) = loud.filter(|&tick| tick_age(tick, scare.heard) > 0) { scare.heard = tick; }
            let choose = match scare.mood {
                Mood::Frozen(until) => tick_age(now, until) >= 0,
                // Something new between him and where he is going.
                Mood::Running if now.wrapping_sub(scare.chose) > 40 && loud.is_some() && state == AIState::Moving => !leads_away(&dangers, me, scare.to),
                Mood::Running if state != AIState::Moving => {
                    scare.mood = Mood::Hiding;
                    if let Some(o) = self.objects.get_mut(&id) { o.orders.is_panicking = false; }
                    false
                }
                // It has come after him.
                Mood::Hiding => now.wrapping_sub(scare.chose) > 90 && dangers.iter().any(|d| tick_age(d.tick, scare.chose) > 20 && d.at.distance(me) < 0.7 * EARSHOT),
                Mood::Running => false,
            };
            if choose {
                scare.chose = now;
                match self.safe_spot(id, &dangers) {
                    Some(to) if self.run_to(id, to, noise(id.0, 78) < 0.5) => (scare.mood, scare.to) = (Mood::Running, to),
                    // Nowhere better: he stays down where he is.
                    _ => scare.mood = Mood::Hiding,
                }
            } else if scare.mood == Mood::Hiding {
                if now.wrapping_sub(scare.heard) > CALM + id.0 % 90 {
                    self.logistics.field_operations.crews.bystanders.scares.remove(&id);
                    if scare.home.xz().distance(me) > 20. && self.peril(scare.home.xz()) < 0.04 { self.run_to(id, scare.home.xz(), false); }
                    continue;
                }
                if let Some(d) = dangers.first() { looks_back.push((id, d.at)); }
            }
            self.logistics.field_operations.crews.bystanders.scares.insert(id, scare);
        }
        for (id, to) in looks_back {
            let Some(at) = self.objects.get(&id).map(Object::get_position) else { continue };
            self.rotate_owned_pivot_with_effects(id, Vec3::new(to.x, at.y, to.y), 1.2, now, effects);
        }
        if now.is_multiple_of(64) {
            let objects = &self.objects;
            self.logistics.field_operations.crews.bystanders.scares.retain(|id, _| objects.get(id).is_some_and(Object::is_alive));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::ThingTemplate;
    use generals_sim::world_rules::MotionRules;

    fn square(rules: MotionRules, people: usize) -> (GameLogic, Vec<ObjectId>) {
        let mut world = GameLogic::new();
        world.rules.motion_rules = rules;
        world.pathfinding_system.grid = crate::game_logic::PathfindingGrid::new(1000., 1000., 10.);
        let mut man = ThingTemplate::new("Farmer");
        man.add_kind_of(KindOf::Infantry).set_health(100.);
        world.definitions.templates.insert("Farmer".into(), man);
        let ids = (0..people).map(|i| {
            let at = Vec3::new(500. + (i % 4) as f32 * 9., 0., 500. + (i / 4) as f32 * 9.);
            let id = world.create_object("Farmer", super::super::Team::Neutral, at).unwrap();
            world.objects.get_mut(&id).unwrap().movement.max_speed = 20.;
            id
        }).collect();
        (world, ids)
    }

    #[test]
    fn everybody_runs_away_from_shooters_on_any_side_and_from_what_they_hit() {
        for side in 0..8 {
            let (mut world, ids) = square(MotionRules::Enhanced, 12);
            let shooter = Vec2::splat(510.) + Vec2::from_angle(side as f32 * 0.785) * 120.;
            let target = Vec2::splat(510.) + Vec2::from_angle(side as f32 * 0.785) * 40.;
            for at in [shooter, target] { world.logistics.field_operations.crews.bystanders.dangers.push(Danger { at, tick: 1 }); }
            for tick in 1..90 {
                world.timing.frame = tick;
                world.mind_bystanders(&mut Default::default());
            }
            let mut spots: Vec<Vec2> = Vec::new();
            for id in &ids {
                let from = world.objects[id].get_position().xz();
                let scare = world.logistics.field_operations.crews.bystanders.scares[id];
                assert_eq!(scare.mood, Mood::Running, "side {side}");
                for danger in [shooter, target] {
                    assert!(scare.to.distance(danger) > from.distance(danger) + 20., "side {side}: {from} to {} past {danger}", scare.to);
                }
                spots.push(scare.to);
            }
            let same = spots.iter().enumerate().filter(|(i, a)| spots[..*i].iter().any(|b| a.distance(*b) < 5.)).count();
            assert!(same <= 2, "side {side}: {same} share a spot");
        }
    }

    #[test]
    fn distant_noise_leaves_them_where_they_are() {
        let (mut world, ids) = square(MotionRules::Enhanced, 4);
        world.logistics.field_operations.crews.bystanders.dangers.push(Danger { at: Vec2::new(900., 500.), tick: 1 });
        for tick in 1..60 {
            world.timing.frame = tick;
            world.mind_bystanders(&mut Default::default());
        }
        assert!(ids.iter().all(|id| world.objects[id].ai_state() == AIState::Idle) && world.logistics.field_operations.crews.bystanders.scares.is_empty());
    }
}
