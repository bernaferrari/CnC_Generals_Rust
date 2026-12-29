//! The people inside a building. When it is badly hit they run for the nearest
//! friendly roof. When it comes down the last ones sprint out from under it,
//! and some dig themselves out of the rubble a while later. The rest stay
//! buried: nobody is ever shown who was not seen alive first. What burns or is
//! stored in there goes off one room after another.
//!
//! Civilian evacuees are neutral. Rangers return to their player. Both the
//! evacuation and delayed damage must continue on the same ticks after load.
mod continuation;
pub(crate) use continuation::CrewContinuation;
use super::gunnery::{noise, tick_age};
use super::survivors::Walls;
use super::{GameLogic, KindOf, Object, ObjectId, ScriptPresentationEffects, Team};
use generals_sim::GameLogicResult;
use glam::{Vec2, Vec3, Vec3Swizzles};
use std::collections::BTreeMap;

/// Share of its health below which people leave a building.
const ALARM: f32 = 0.6;
/// Below this nobody stays who can still get out.
const HOPELESS: f32 = 0.25;
/// Staff out in the open at once, over the whole field.
const MOST: usize = 72;

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct Home { inside: u8, leaving: u8, next: u32, from: Vec2, lost: bool }

/// Someone about to appear where a building was.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct Find { tick: u32, walls: Walls, at: Vec3, away: Vec2, who: String, side: Option<u32>, fate: Fate }

/// A store of fuel or ammunition about to go up inside a dying building.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct Store { tick: u32, at: Vec3, power: f32 }

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
enum Fate {
    /// Out of the door while it is still coming down.
    Runs,
    /// Out of the rubble, hurt.
    Digs,
    /// The same, and still under orders of the player who lost the building.
    Serves,
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct Runner { id: ObjectId, until: u32, roof: Option<ObjectId> }

/// Walls that come down on a tick. The building itself may be gone by then.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct Masonry { tick: u32, id: ObjectId, at: Vec3, high: f32, reach: f32 }

#[derive(Default, Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Crews {
    homes: BTreeMap<ObjectId, Home>,
    finds: Vec<Find>,
    stores: Vec<Store>,
    /// Buildings whose walls are on their way down.
    masonry: Vec<Masonry>,
    out: Vec<Runner>,
    /// Got out just in time: no wall comes down on them.
    spared: Vec<(ObjectId, u32)>,
    pub(super) bystanders: super::bystanders::Bystanders,
}

impl Crews {
    pub(super) fn clear(&mut self) { *self = Self::default(); }

    pub(super) fn spare(&mut self, id: ObjectId, until: u32) { self.spared.push((id, until)); }
}

/// Detach due events before callbacks can add more. Keep both the insertion
/// order and the pending queue's allocation, even when nothing is due.
fn take_due<T>(queue: &mut Vec<T>, now: u32, tick: impl Fn(&T) -> u32) -> Vec<T> {
    queue.extract_if(.., |event| tick_age(now, tick(event)) >= 0).collect()
}

/// Side it was built by, and how many work in it.
fn staff(o: &Object) -> Option<u8> {
    if !o.is_kind_of(KindOf::Structure) || o.is_kind_of(KindOf::FSBaseDefense) || o.is_kind_of(KindOf::Bridge)
        || o.is_kind_of(KindOf::BridgeTower) || o.status.under_construction || o.effects.mine_data.is_some() { return None; }
    let radius = o.geometry_info().bounding_circle_radius();
    if radius < 16. || o.active_body_ledger.health.maximum < 300. { return None; }
    let count = ((radius / 11.) as u8).clamp(2, 7);
    Some(if o.is_kind_of(KindOf::CommandCenter) { 12 } else { count })
}

/// A headquarters has officers and crews in it, a workshop has mechanics.
fn worker(o: &Object, i: u32) -> &'static str {
    let name = o.identity.template_name.as_str();
    let r = noise(o.id.0 ^ i.wrapping_mul(0x9E37_79B9), 71);
    let pick = |from: &[&'static str]| from[((r * from.len() as f32) as usize).min(from.len() - 1)];
    let head = o.is_kind_of(KindOf::CommandCenter);
    if name.contains("America") {
        pick(if head { &["AmericaInfantryOfficer", "AmericaInfantryPilot", "AmericaInfantryPilot", "AmericanFarmer01"] } else { &["AmericanFarmer01", "AmericanFarmer01", "AmericaInfantryPilot"] })
    } else if name.contains("China") {
        pick(if head { &["ChinaInfantryOfficer", "ChinaInfantryHacker", "AsianFarmer01", "AsianFarmer01"] } else { &["AsianFarmer01"] })
    } else if name.contains("GLA") {
        pick(&["GLAInfantryWorker", "MogadishuMaleCivilian01", "MogadishuMaleCivilian02", "MogadishuMaleCivilian03"])
    } else {
        pick(&["AmericanFarmer01", "MogadishuMaleCivilian02", "MogadishuFemaleCivilian01"])
    }
}

/// Where somebody coming from `at` reaches the walls of `o`.
fn door(o: &Object, at: Vec3) -> Vec2 {
    let p = o.get_position().xz();
    p + (at.xz() - p).normalize_or(Vec2::X) * (o.geometry_info().bounding_circle_radius() + 6.)
}

impl GameLogic {
    /// `left` is the share of health after a hit that came from `from`.
    pub(super) fn alarm_crew(&mut self, id: ObjectId, from: Vec3, left: f32) {
        if left > ALARM || left <= 0. { return; }
        if let Some(home) = self.logistics.field_operations.crews.homes.get_mut(&id) {
            // Now it is hopeless, and all but the last two go.
            if left < HOPELESS && !home.lost {
                home.lost = true;
                home.leaving = home.leaving.max(home.inside.saturating_sub(2));
            }
            return;
        }
        let Some(o) = self.objects.get(&id) else { return };
        let Some(count) = staff(o) else { return };
        let from = (from - o.get_position()).xz().normalize_or(Vec2::X);
        self.logistics.field_operations.crews.homes.insert(id, Home { inside: count, leaving: count.div_ceil(2), next: self.timing.frame.wrapping_add(6), from, lost: false });
    }

    /// The building is dead. Decide what became of everyone in it.
    pub(super) fn bury_crew(&mut self, id: ObjectId, cause: super::hit_cause::Cause) {
        let Some(count) = self.objects.get(&id).and_then(staff) else { return };
        let home = self.logistics.field_operations.crews.homes.remove(&id).unwrap_or(Home { inside: count, leaving: 0, next: 0, from: Vec2::X, lost: true });
        let Some(o) = self.objects.get(&id) else { return };
        let (root, info, side, now) = (o.get_position(), o.geometry_info(), o.owner_player_id, self.timing.frame);
        let radius = info.bounding_circle_radius();
        let army = ["America", "China", "GLA"].iter().any(|n| o.identity.template_name.contains(n));
        let whole = o.work.construction.percent <= 0. || o.work.construction.percent >= 1. || !o.status.under_construction;
        let mut finds = Vec::new();
        for i in 0..u32::from(home.inside) {
            let r = |lane| noise(id.0 ^ i.wrapping_mul(0x9E37_79B9), lane);
            let fate = r(73);
            // Whoever is near a door makes it, away from what hit the place.
            let (tick, away, out, fate) = if fate < 0.5 {
                (now.wrapping_add(3 + (34. * r(74)) as u32), Vec2::from_angle(2.6 * (r(72) - 0.5)).rotate(-home.from), 0.95, Fate::Runs)
            } else if fate < 0.8 {
                // Nobody climbs out of the middle of a heap: the edge is where a man
                // can free himself, and while there still is a heap to free himself from.
                (now.wrapping_add(75 + (150. * r(74)) as u32), Vec2::from_angle(r(72) * std::f32::consts::TAU), 0.88 + 0.12 * r(75), Fate::Digs)
            } else { continue };
            let flat = root.xz() + away * radius * out;
            finds.push(Find { tick, walls: Walls::of(o), at: Vec3::new(flat.x, root.y, flat.y), away, who: worker(o, i).to_owned(), side, fate });
        }
        // The fire finds the stores, starting where the building was hit.
        // Bullets and rams light no fire: then it just comes down.
        let lit = cause.throws() || cause == super::hit_cause::Cause::Fire;
        let stores = if !army || !whole || !lit { 0 } else if o.is_kind_of(KindOf::CommandCenter) { 6 } else { ((radius / 15.) as u32).clamp(1, 4) };
        let mut when = now.wrapping_add(9);
        for i in 0..stores {
            let r = |lane| noise(id.0 ^ i.wrapping_mul(0x85EB_CA6B), lane);
            let along = home.from * (0.55 - 1.1 * (i as f32 + 0.5) / stores as f32);
            let flat = root.xz() + (along + home.from.perp() * (1.1 * r(81) - 0.55)) * radius * 0.8;
            self.logistics.field_operations.crews.stores.push(Store { tick: when, at: Vec3::new(flat.x, root.y + 0.3 * info.height.min(50.) * (0.4 + r(82)), flat.y), power: 0.55 + 0.45 * r(83) + if i + 1 == stores { 0.35 } else { 0. } });
            when = when.wrapping_add(7 + (11. * r(84)) as u32);
        }
        self.logistics.field_operations.crews.finds.extend(finds);
    }

    /// Soldiers who were in the building and are still fit for duty.
    pub(super) fn dig_out(&mut self, id: ObjectId, who: &'static str, count: u32) {
        let Some(o) = self.objects.get(&id) else { return };
        let (root, radius, side) = (o.get_position(), o.geometry_info().bounding_circle_radius(), o.owner_player_id);
        let Some(side) = side.filter(|id| self.get_player(*id).is_some_and(|p| p.is_alive)) else { return };
        let (walls, turn) = (Walls::of(o), noise(id.0, 85) * std::f32::consts::TAU);
        for i in 0..count.min(12) {
            let r = |lane| noise(id.0 ^ i.wrapping_mul(0xC2B2_AE35), lane);
            // In twos and threes, wherever there is a way through.
            let away = Vec2::from_angle(turn + (i % 3) as f32 * 2.1 + 0.5 * r(86));
            let flat = root.xz() + away * radius * 0.92;
            self.logistics.field_operations.crews.finds.push(Find {
                tick: self.timing.frame.wrapping_add(80 + i * 13 + (20. * r(87)) as u32), walls, at: Vec3::new(flat.x, root.y, flat.y), away, who: who.to_owned(), side: Some(side), fate: Fate::Serves,
            });
        }
    }

    fn place_staff(&mut self, who: &str, mut at: Vec3, side: Option<u32>, effects: &mut ScriptPresentationEffects<'_>) -> Option<ObjectId> {
        at.y = self.terrain_ground_height_at(at).unwrap_or(at.y);
        let team = side.and_then(|id| self.get_player(id)).map_or(Team::Neutral, |p| p.team);
        self.create_object_for_owner_or_team_with_effects(who, team, side, at, None, effects)
    }

    /// Walls come down on whoever stands under them, whichever side he is on.
    pub(super) fn drop_masonry(&mut self, id: ObjectId) {
        let Some(house) = self.objects.get(&id) else { return };
        let info = house.geometry_info();
        // Many buildings were given a height of one for want of a better one.
        let high = info.height.max(0.3 * info.major_radius.min(info.minor_radius)).clamp(0., 60.);
        // A tall wall reaches further out when it goes.
        let reach = info.bounding_circle_radius() * 0.8 + 0.3 * high;
        if high < 8. || reach < 12. { return; }
        let at = house.get_position();
        self.logistics.field_operations.crews.masonry.push(Masonry { tick: self.timing.frame.wrapping_add(13), id, at, high, reach });
    }

    fn land_masonry(&mut self, effects: &mut ScriptPresentationEffects<'_>) -> GameLogicResult<()> {
        let now = self.timing.frame;
        let due = take_due(&mut self.logistics.field_operations.crews.masonry, now, |m| m.tick);
        for Masonry { id, at, high, reach, .. } in due {
            let mut near = Vec::new();
            self.partition_manager.visit_radius_coi_order(at.x, at.z, reach, |raw| near.push(ObjectId(raw)));
            near.sort_unstable_by_key(|id| id.0);
            near.dedup();
            let hits: Vec<_> = near.into_iter().filter_map(|other| {
                let o = self.objects.get(&other)?;
                let hurt = if o.is_kind_of(KindOf::Infantry) { 1.9 } else if o.is_kind_of(KindOf::Vehicle) { 3.4 } else { return None };
                let away = (o.get_position() - at).xz().length();
                if other == id || !o.is_alive() || o.status.destroyed || o.transit.contained_by.is_some() || o.status.airborne_target
                    || away > reach || self.logistics.field_operations.crews.spared.iter().any(|(id, until)| *id == other && tick_age(now, *until) < 0) || self.logistics.field_operations.crews.out.iter().any(|r| r.id == other) { return None; }
                // Not every spot gets a slab.
                let luck = 0.35 + 0.95 * noise(other.0 ^ id.0, 91);
                Some((other, (o.get_position() - at), hurt * high * luck * (1. - 0.6 * away / reach)))
            }).collect();
            for (victim, away, amount) in hits {
                let kind = crate::game_logic::combat::DamageType::Crush;
                let context = super::object::DamageHitContext::new(None, None, kind).with_blast_offset(away, reach);
                self.apply_owned_damage_with_effects(victim, amount, None, kind,
                    super::host_usa_pilot::HostDeathType::from_host_damage_type(kind), None, &context, effects)?;
            }
        }
        Ok(())
    }

    fn blow_stores(&mut self, effects: &mut ScriptPresentationEffects<'_>) -> GameLogicResult<()> {
        let now = self.timing.frame;
        let due = take_due(&mut self.logistics.field_operations.crews.stores, now, |s| s.tick);
        for Store { at, power, .. } in due {
            self.note_charge(super::gunnery::ChargeKind::Blast, at, 260. * power, 34. * power);
            self.dispatch_fx_list_at_host_position_with_effects(if power > 0.9 { "FX_GenericTankDeathExplosion" } else { "FX_BarrelDeathExplosion" }, at, effects);
            self.fire_burst(at, 34. * power, 16. * power, ObjectId(0), effects)?;
        }
        Ok(())
    }

    /// The nearest sound building of his own side, if the way there leads away
    /// from the shooting, or else any place that is farther from it.
    fn send_to_safety(&mut self, id: ObjectId, side: Option<u32>, away: Vec2, not: Option<ObjectId>) {
        let Some(at) = self.objects.get(&id).map(Object::get_position) else { return };
        let mut dangers = self.dangers_near(at.xz());
        // What hit the building came from the other side of it.
        dangers.push(super::bystanders::Danger { at: at.xz() - away * 90., tick: self.timing.frame });
        let roof = self.objects.registered().map(|(_, o)| o).filter(|o| {
            Some(o.id) != not && o.owner_player_id == side && o.is_alive() && staff(o).is_some()
                && o.active_body_ledger.health.current > 0.6 * o.active_body_ledger.health.maximum
                && super::bystanders::leads_away(&dangers, at.xz(), door(o, at))
        }).map(|o| (o.get_position().distance(at), o)).filter(|(d, _)| *d < 700.)
            .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.id.0.cmp(&b.1.id.0)))
            .map(|(_, o)| (o.id, door(o, at)));
        let to = match roof {
            Some((_, to)) => to,
            None => self.safe_spot(id, &dangers).unwrap_or_else(|| at.xz() + away * (130. + 90. * noise(id.0, 77))),
        };
        let mut goal = Vec3::new(to.x, at.y, to.y);
        goal.y = self.terrain_ground_height_at(goal).unwrap_or(at.y);
        if let Some(o) = self.objects.get_mut(&id) { o.orders.is_panicking = noise(id.0, 78) < 0.35; }
        let _ = self.unit_command_script_move_to(id, goal);
        self.escort(id, to);
        let until = self.timing.frame.wrapping_add(if roof.is_some() { 1500 } else { 900 });
        self.logistics.field_operations.crews.out.push(Runner { id, until, roof: roof.map(|r| r.0) });
    }

    pub(super) fn tick_crews(&mut self, effects: &mut ScriptPresentationEffects<'_>) -> GameLogicResult<()> {
        if !self.rules.motion_rules.enhanced() { return Ok(()); }
        let now = self.timing.frame;
        self.logistics.field_operations.crews.spared.retain(|(_, until)| tick_age(now, *until) < 0);
        self.mind_bystanders(effects);
        self.blow_stores(effects)?;
        self.land_masonry(effects)?;
        let now = self.timing.frame;
        // Out of the door, one after another.
        if !self.logistics.field_operations.crews.homes.is_empty() {
            let due: Vec<(ObjectId, Home)> = self.logistics.field_operations.crews.homes.iter()
                .filter(|(_, h)| h.leaving > 0 && tick_age(now, h.next) >= 0).map(|(&id, &h)| (id, h)).collect();
            for (id, home) in due {
                let Some(o) = self.objects.get(&id).filter(|o| o.is_alive()) else { self.logistics.field_operations.crews.homes.remove(&id); continue };
                if staff(o).is_none() { continue; }
                let who = worker(o, u32::from(home.inside));
                let (root, radius, side) = (o.get_position(), o.geometry_info().bounding_circle_radius(), o.owner_player_id);
                // Away from whoever is shooting.
                let turn = 1.5 * (noise(id.0 ^ u32::from(home.leaving), 79) - 0.5) + 0.35;
                let away = Vec2::from_angle(turn).rotate(-home.from);
                let ways = self.ways_out(&Walls::of(o), away, 1);
                let door = ways.first().map_or(root.xz() + away * radius * 0.92, |w| w.0);
                if self.logistics.field_operations.crews.out.len() < MOST && let Some(man) = self.place_staff(who, Vec3::new(door.x, root.y, door.y), None, effects) {
                    self.send_to_safety(man, side, away, Some(id));
                }
                if let Some(h) = self.logistics.field_operations.crews.homes.get_mut(&id) {
                    h.leaving -= 1;
                    h.inside -= 1;
                    h.next = now.wrapping_add(7 + (16. * noise(id.0 ^ now, 80)) as u32);
                }
            }
            if now.is_multiple_of(64) {
                // Repaired buildings are staffed again.
                let objects = &self.objects;
                self.logistics.field_operations.crews.homes.retain(|id, _| objects.get(id).is_some_and(|o| o.is_alive() && o.active_body_ledger.health.current < 0.85 * o.active_body_ledger.health.maximum));
            }
        }
        let due = take_due(&mut self.logistics.field_operations.crews.finds, now, |f| f.tick);
        for mut find in due {
            // At the edge, where nobody else just came out.
            let ways = self.ways_out(&find.walls, find.away, 5);
            let men = &self.logistics.field_operations.crews.out;
            let free = |at: Vec2| men.iter().filter_map(|r| self.objects.get(&r.id)).all(|o| o.get_position().xz().distance(at) > 5.);
            if let Some((at, away)) = ways.iter().copied().find(|(at, _)| free(*at)).or(ways.first().copied()) {
                (find.at.x, find.at.z, find.away) = (at.x, at.y, away);
            }
            let serves = find.fate == Fate::Serves;
            if !serves && self.logistics.field_operations.crews.out.len() >= MOST { continue; }
            let Some(man) = self.place_staff(&find.who, find.at, find.side.filter(|_| serves), effects) else { continue };
            if find.fate != Fate::Runs && let Some(o) = self.objects.get_mut(&man) {
                o.active_body_ledger.health.current *= if serves { 0.7 } else { 0.4 };
            }
            if serves {
                // Clear of the rubble, and ready for orders.
                let to = find.at.xz() + find.away * (22. + 16. * noise(man.0, 88));
                let mut goal = Vec3::new(to.x, find.at.y, to.y);
                goal.y = self.terrain_ground_height_at(goal).unwrap_or(goal.y);
                let _ = self.unit_command_script_move_to(man, goal);
            } else {
                self.send_to_safety(man, find.side, find.away, None);
            }
        }
        if now.is_multiple_of(10) && !self.logistics.field_operations.crews.out.is_empty() {
            let mut inside = Vec::new();
            self.logistics.field_operations.crews.out.retain(|r| {
                let Some(o) = self.objects.get(&r.id).filter(|o| o.is_alive()) else { return false };
                let home = r.roof.and_then(|id| self.objects.get(&id)).filter(|b| b.is_alive())
                    .is_some_and(|b| b.get_position().xz().distance(o.get_position().xz()) < b.geometry_info().bounding_circle_radius() + 14.);
                let finished = home || tick_age(now, r.until) > 0;
                if finished { inside.push(r.id); }
                !finished
            });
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
        world.rules.motion_rules = rules;
        let mut man = ThingTemplate::new("AmericanFarmer01");
        man.add_kind_of(KindOf::Infantry);
        world.definitions.templates.insert("AmericanFarmer01".into(), man);
        let mut template = ThingTemplate::new("AmericaBarracks");
        template.add_kind_of(KindOf::Structure);
        template.geometry.geometry_info = crate::game_logic::HostGeometryInfo {
            geom_type: crate::game_logic::HostGeometryType::Box, major_radius: 40., minor_radius: 30., height: 25., is_small: false, authored: true,
        };
        let mut house = Object::new(template, ObjectId(1), Team::USA);
        house.active_body_ledger.health.maximum = 1000.;
        house.active_body_ledger.health.current = 500.;
        world.objects.insert(ObjectId(1), house);
        world.alarm_crew(ObjectId(1), Vec3::X * 100., 0.5);
        for _ in 0..200 {
            world.timing.frame += 1;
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
