//! The people inside a building. When it is badly hit they run for the nearest
//! friendly roof. Those still in there when it comes down are thrown clear,
//! buried, or dig themselves out of the rubble a while later.
//!
//! They belong to nobody, so they change no score and no unit count, but they
//! are ordinary men to everything else: blasts throw them, tanks scare them
//! and fire burns them. Enhanced rules only, never saved.
use super::combat::DamageType;
use super::gunnery::noise;
use super::{GameLogic, KindOf, Object, ObjectId, ScriptPresentationEffects, Team};
use generals_sim::GameLogicResult;
use glam::{Vec2, Vec3, Vec3Swizzles};
use std::collections::BTreeMap;

/// Share of its health below which people leave a building.
const ALARM: f32 = 0.6;
/// Staff out in the open at once, over the whole field.
const MOST: usize = 48;

#[derive(Clone, Copy, Debug)]
struct Home { inside: u8, leaving: u8, next: u32, from: Vec2 }

/// Someone about to appear where a building was.
#[derive(Clone, Debug)]
struct Find { tick: u32, at: Vec3, away: Vec2, who: &'static str, side: Option<u32>, fate: Fate }

#[derive(Clone, Copy, Debug, PartialEq)]
enum Fate { Thrown(f32), Survived }

#[derive(Clone, Copy, Debug)]
struct Runner { id: ObjectId, until: u32, roof: Option<ObjectId> }

#[derive(Default)]
pub(crate) struct Crews {
    homes: BTreeMap<ObjectId, Home>,
    finds: Vec<Find>,
    out: Vec<Runner>,
}

impl Crews {
    pub(super) fn clear(&mut self) { *self = Self::default(); }
}

/// Who works in it, and how many.
fn staff(o: &Object) -> Option<(&'static str, u8)> {
    if !o.is_kind_of(KindOf::Structure) || o.is_kind_of(KindOf::FSBaseDefense) || o.is_kind_of(KindOf::Bridge)
        || o.is_kind_of(KindOf::BridgeTower) || o.status.under_construction || o.mine_data.is_some() { return None; }
    let radius = o.geometry_info().bounding_circle_radius();
    if radius < 16. || o.health.maximum < 300. { return None; }
    let name = o.template_name.as_str();
    let lane = (noise(o.id.0, 71) * 3.) as usize;
    let who = if name.contains("America") { "AmericanFarmer01" }
        else if name.contains("China") { "AsianFarmer01" }
        else if name.contains("GLA") { ["MogadishuMaleCivilian01", "MogadishuMaleCivilian02", "MogadishuMaleCivilian03"][lane.min(2)] }
        else { ["AmericanFarmer01", "MogadishuMaleCivilian02", "MogadishuFemaleCivilian01"][lane.min(2)] };
    Some((who, ((radius / 11.) as u8).clamp(2, 7)))
}

impl GameLogic {
    /// `left` is the share of health after a hit that came from `from`.
    pub(super) fn alarm_crew(&mut self, id: ObjectId, from: Vec3, left: f32) {
        if left > ALARM || left <= 0. || self.crews.homes.contains_key(&id) { return; }
        let Some(o) = self.objects.get(&id) else { return };
        let Some((_, count)) = staff(o) else { return };
        let from = (from - o.get_position()).xz().normalize_or(Vec2::X);
        self.crews.homes.insert(id, Home { inside: count, leaving: count.div_ceil(2), next: self.frame + 6, from });
    }

    /// The building is dead. Decide what became of everyone in it.
    pub(super) fn bury_crew(&mut self, id: ObjectId) {
        let Some((who, count)) = self.objects.get(&id).and_then(staff) else { return };
        let home = self.crews.homes.remove(&id).unwrap_or(Home { inside: count, leaving: 0, next: 0, from: Vec2::X });
        let Some(o) = self.objects.get(&id) else { return };
        let (root, radius) = (o.get_position(), o.geometry_info().bounding_circle_radius());
        let (now, side) = (self.frame, o.owner_player_id);
        for i in 0..u32::from(home.inside) {
            let r = |lane| noise(id.0 ^ i.wrapping_mul(0x9E37_79B9), lane);
            let away = Vec2::from_angle(r(72) * std::f32::consts::TAU);
            let fate = r(73);
            let (tick, out, fate) = if fate < 0.45 { (now + 2 + (6. * r(74)) as u32, 0.35 + 0.4 * r(75), Fate::Thrown(4. + 14. * r(76))) }
                else if fate < 0.8 { (now + 130 + (420. * r(74)) as u32, 0.55 + 0.4 * r(75), Fate::Survived) }
                else { continue };
            let flat = root.xz() + away * radius * out;
            self.crews.finds.push(Find { tick, at: Vec3::new(flat.x, root.y, flat.y), away, who, side, fate });
        }
    }

    fn place_staff(&mut self, who: &str, mut at: Vec3, up: f32, effects: &mut ScriptPresentationEffects<'_>) -> Option<ObjectId> {
        at.y = self.terrain_ground_height_at(at).unwrap_or(at.y) + up;
        self.create_object_for_owner_or_team_with_effects(who, Team::Neutral, None, at, None, effects)
    }

    /// The nearest sound building of his own side, or just away from here.
    fn send_to_safety(&mut self, id: ObjectId, side: Option<u32>, away: Vec2, not: Option<ObjectId>) {
        let Some(at) = self.objects.get(&id).map(Object::get_position) else { return };
        let roof = self.objects.registered().map(|(_, o)| o).filter(|o| {
            Some(o.id) != not && o.owner_player_id == side && o.is_alive() && staff(o).is_some()
                && o.health.current > 0.6 * o.health.maximum
        }).map(|o| (o.get_position().distance(at), o)).filter(|(d, _)| *d < 700.)
            .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.id.0.cmp(&b.1.id.0)))
            .map(|(_, o)| (o.id, o.get_position(), o.geometry_info().bounding_circle_radius()));
        let to = match roof {
            Some((_, p, r)) => p.xz() + (at - p).xz().normalize_or(Vec2::X) * (r + 6.),
            None => at.xz() + away * (130. + 90. * noise(id.0, 77)),
        };
        let mut goal = Vec3::new(to.x, at.y, to.y);
        goal.y = self.terrain_ground_height_at(goal).unwrap_or(at.y);
        if let Some(o) = self.objects.get_mut(&id) { o.is_panicking = noise(id.0, 78) < 0.35; }
        let _ = self.unit_command_script_move_to(id, goal);
        let until = self.frame + if roof.is_some() { 1500 } else { 900 };
        self.crews.out.push(Runner { id, until, roof: roof.map(|r| r.0) });
    }

    pub(super) fn tick_crews(&mut self, effects: &mut ScriptPresentationEffects<'_>) -> GameLogicResult<()> {
        if !self.motion_rules.enhanced() { return Ok(()); }
        let now = self.frame;
        // Out of the door, one after another.
        if !self.crews.homes.is_empty() {
            let due: Vec<(ObjectId, Home)> = self.crews.homes.iter()
                .filter(|(_, h)| h.leaving > 0 && now >= h.next).map(|(&id, &h)| (id, h)).collect();
            for (id, home) in due {
                let Some(o) = self.objects.get(&id).filter(|o| o.is_alive()) else { self.crews.homes.remove(&id); continue };
                let Some((who, _)) = staff(o) else { continue };
                let (root, radius, side) = (o.get_position(), o.geometry_info().bounding_circle_radius(), o.owner_player_id);
                // Away from whoever is shooting.
                let turn = 1.5 * (noise(id.0 ^ u32::from(home.leaving), 79) - 0.5) + 0.35;
                let away = Vec2::from_angle(turn).rotate(-home.from);
                let door = root.xz() + away * radius * 0.92;
                if self.crews.out.len() < MOST && let Some(man) = self.place_staff(who, Vec3::new(door.x, root.y, door.y), 0., effects) {
                    self.send_to_safety(man, side, away, Some(id));
                }
                if let Some(h) = self.crews.homes.get_mut(&id) {
                    h.leaving -= 1;
                    h.inside -= 1;
                    h.next = now + 7 + (16. * noise(id.0 ^ now, 80)) as u32;
                }
            }
            if now.is_multiple_of(64) {
                // Repaired buildings are staffed again.
                let objects = &self.objects;
                self.crews.homes.retain(|id, _| objects.get(id).is_some_and(|o| o.is_alive() && o.health.current < 0.85 * o.health.maximum));
            }
        }
        let (due, later) = std::mem::take(&mut self.crews.finds).into_iter().partition::<Vec<_>, _>(|f| f.tick <= now);
        self.crews.finds = later;
        for find in due {
            if self.crews.out.len() >= MOST { continue; }
            match find.fate {
                Fate::Thrown(up) => {
                    let Some(man) = self.place_staff(find.who, find.at, up, effects) else { continue };
                    let kind = DamageType::Explosive;
                    let back = Vec3::new(find.away.x, 0.4, find.away.y) * 14.;
                    let context = super::object::DamageHitContext::new(None, None, kind).with_blast_offset(back, 60.);
                    self.apply_owned_damage_with_effects(
                        man, 400., None, kind, super::host_usa_pilot::HostDeathType::from_host_damage_type(kind),
                        None, &context, effects,
                    )?;
                }
                Fate::Survived => {
                    let Some(man) = self.place_staff(find.who, find.at, 0., effects) else { continue };
                    if let Some(o) = self.objects.get_mut(&man) { o.health.current *= 0.4; }
                    self.send_to_safety(man, find.side, find.away, None);
                }
            }
        }
        if now.is_multiple_of(10) && !self.crews.out.is_empty() {
            let mut inside = Vec::new();
            let mut out = std::mem::take(&mut self.crews.out);
            out.retain(|r| {
                let Some(o) = self.objects.get(&r.id).filter(|o| o.is_alive()) else { return false };
                let home = r.roof.and_then(|id| self.objects.get(&id)).filter(|b| b.is_alive())
                    .is_some_and(|b| b.get_position().xz().distance(o.get_position().xz()) < b.geometry_info().bounding_circle_radius() + 14.);
                if home || now > r.until { inside.push(r.id); }
                !home && now <= r.until
            });
            self.crews.out = out;
            for id in inside { self.destroy_object_with_effects(id, effects)?; }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::ThingTemplate;
    use generals_sim::world_rules::MotionRules;

    fn shelled(rules: MotionRules) -> usize {
        let mut world = GameLogic::new();
        world.motion_rules = rules;
        let mut man = ThingTemplate::new("AmericanFarmer01");
        man.add_kind_of(KindOf::Infantry);
        world.templates.insert("AmericanFarmer01".into(), man);
        let mut template = ThingTemplate::new("AmericaBarracks");
        template.add_kind_of(KindOf::Structure);
        template.geometry_info = crate::game_logic::HostGeometryInfo {
            geom_type: crate::game_logic::HostGeometryType::Box, major_radius: 40., minor_radius: 30., height: 25., is_small: false, authored: true,
        };
        let mut house = Object::new(template, ObjectId(1), Team::USA);
        house.health.maximum = 1000.;
        house.health.current = 500.;
        world.objects.insert(ObjectId(1), house);
        world.alarm_crew(ObjectId(1), Vec3::X * 100., 0.5);
        for _ in 0..200 {
            world.frame += 1;
            world.tick_crews(&mut Default::default()).unwrap();
        }
        world.objects.registered().count() - 1
    }

    #[test]
    fn people_leave_a_burning_house_once() {
        assert_eq!(shelled(MotionRules::Classic), 0);
        let out = shelled(MotionRules::Enhanced);
        assert!((1..=4).contains(&out), "{out}");
    }
}
