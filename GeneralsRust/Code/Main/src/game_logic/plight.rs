//! What a unit is going through right now, in the one word a player needs.
//! It reads the same fear, cover and ground that decide how the unit fights.
use super::{GameLogic, KindOf, ObjectId};
use glam::Vec3Swizzles;

/// Worst last, so the worst of several is the largest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Plight { InCover, Pinned, Irradiated, Choking, Burning }

/// Fear that puts a man on the ground.
const PINS: f32 = 0.5;
/// Cover worth showing.
const SHIELDS: f32 = 0.25;
/// Foul air or dust that costs health.
const HARMS: f32 = 0.08;

impl GameLogic {
    pub(crate) fn plights(&self) -> Vec<(ObjectId, Plight)> {
        if !self.rules.motion_rules.enhanced() { return Vec::new(); }
        let now = self.timing.frame;
        let craft = &self.logistics.field_operations.fieldcraft;
        let ground = &self.battle.environment.landscape.ground;
        self.objects.registered().filter_map(|(&id, o)| {
            let man = o.is_kind_of(KindOf::Infantry);
            if !man && !o.is_kind_of(KindOf::Vehicle) || !o.is_alive() || o.transit.contained_by.is_some() || o.status.airborne_target {
                return None;
            }
            if o.condition.damage.fire_spread.as_ref().is_some_and(|f| f.is_aflame()) { return Some((id, Plight::Burning)); }
            if !man { return None; }
            if !ground.is_empty() {
                let c = ground.sample(o.get_position().xz());
                if c.heat > 0.42 { return Some((id, Plight::Burning)); }
                if c.gas + c.concentration() > HARMS { return Some((id, Plight::Choking)); }
                if c.fallout > HARMS { return Some((id, Plight::Irradiated)); }
            }
            if craft.fear(id, now) > PINS { return Some((id, Plight::Pinned)); }
            (craft.shelter(id) > SHIELDS).then_some((id, Plight::InCover))
        }).collect()
    }
}
