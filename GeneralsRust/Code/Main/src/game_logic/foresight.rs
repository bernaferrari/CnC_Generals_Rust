//! What a blow would set off, told before it is struck: where a building comes
//! down, where fire runs, where a rotor drives the gas. Every answer asks the
//! same law that will later do it, so the promise and the event agree.
use super::{GameLogic, KindOf, Object, ObjectId};
use super::physical_consequences::{section_of, weakened_side};
use generals_sim::structure_topple as topple;
use glam::{Vec2, Vec3, Vec3Swizzles};

/// Ground swept by something that comes down: from the foot of the building
/// to where its top lands, `half` to either side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Fall {
    pub(crate) from: Vec2,
    pub(crate) to: Vec2,
    pub(crate) half: f32,
}

impl Fall {
    pub(crate) fn holds(&self, p: Vec2, radius: f32) -> bool {
        let axis = self.to - self.from;
        let along = (p - self.from).dot(axis) / axis.length_squared().max(1.);
        along > 0. && p.distance(self.from + axis * along.min(1.)) < self.half + radius * 0.5
    }

    /// A lane with a round end.
    pub(crate) fn outline(&self) -> Vec<Vec2> {
        let ahead = (self.to - self.from).normalize_or(Vec2::X);
        let side = ahead.perp() * self.half;
        let mut rim = vec![self.from + side];
        rim.extend((0..=8).map(|i| {
            self.to + Vec2::from_angle(-std::f32::consts::PI * i as f32 / 8.).rotate(side)
        }));
        rim.push(self.from - side);
        rim
    }
}

/// Which harm a weapon leaves on the ground.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Brings { Fire, Gas }

impl GameLogic {
    /// Where the material of a falling building lands. A surviving wall stops
    /// its leading edge.
    pub(super) fn heap_reaches(&self, id: ObjectId, at: Vec3, direction: Vec2, radius: f32, height: f32) -> Vec2 {
        let p = at.xz();
        let terrain = crate::read_or_recover(self.services.world_services.terrain());
        let level = |q: Vec2| super::landscape::bed(&terrain, q).height + 2.;
        let reach = radius + height * 0.32;
        let steps = (reach / 5.).ceil() as i32;
        let from = at.with_y(level(p));
        let mut hit = p;
        for i in 1..=steps {
            let q = p + direction * (reach * i as f32 / steps as f32);
            let to = Vec3::new(q.x, level(q), q.y);
            if !self.airflow_clear(from, to, |k| k != id)
                || self.transmission_over_ground(terrain.geometry(), from, to, 0.) < 0.45 { break; }
            hit = q;
        }
        hit
    }

    /// Height that decides how far a building's material is thrown.
    pub(super) fn falling_height(o: &Object) -> f32 {
        // As built. The body itself is already a ruin when this is asked at its death.
        super::partition_geometry::max_height_above(&o.thing().template.geometry.geometry_info)
            .max(o.display.collapse.structure_collapse_data.as_ref().map_or(0., |c| c.building_height))
            .clamp(3., 96.)
    }

    /// Where this building would come down if these attackers brought it down
    /// from where they stand. None if it would settle in place.
    pub(crate) fn foresee_fall(&self, id: ObjectId, attackers: &[ObjectId]) -> Option<Fall> {
        if !self.rules.motion_rules.enhanced() { return None; }
        let o = self.objects.get(&id).filter(|o| o.is_kind_of(KindOf::Structure) && o.is_alive())?;
        let make = &o.thing().template.destruction;
        let topples = make.authored_structure_topple && !make.authored_structure_collapse;
        if !topples && Self::falling_height(o) < super::landscape::FALLS_OVER { return None; }
        let at = o.get_position();
        let mut sections = o.condition.damage.section_damage;
        let shooters: Vec<_> = attackers.iter().filter_map(|a| self.objects.get(a))
            .filter(|a| a.id != id && a.can_attack()).map(|a| a.get_position()).collect();
        let share = o.active_body_ledger.health.current / shooters.len().max(1) as f32;
        for from in shooters { sections[section_of(at, from)] += share; }
        let ahead = Vec2::from(weakened_side(&sections)?);
        self.fall_towards(o, ahead, topples)
    }

    fn fall_towards(&self, o: &Object, ahead: Vec2, topples: bool) -> Option<Fall> {
        let at = o.get_position();
        let shape = o.geometry_info();
        if !topples {
            let radius = o.surface_release()?.radius.clamp(4., 60.);
            let to = self.heap_reaches(o.id, at, ahead, radius, Self::falling_height(o));
            let half = o.physical_profile(self.battle.environment.ground_surface.as_ref(), self.timing.frame).radius;
            return Some(Fall { from: at.xz(), to, half });
        }
        let width = topple::facing_width(o.get_orientation(), ahead.to_angle(), shape.major_radius, shape.minor_radius);
        let edge = topple::TOPPLED_STRUCTURE_WEAPON_PRIMARY_RADIUS;
        Some(Fall { from: at.xz(), to: at.xz() + ahead * shape.max_height_above_position(), half: width + edge })
    }

    /// What these units would leave burning or poisoned where they strike.
    pub(crate) fn brings(&self, units: &[ObjectId]) -> Option<Brings> {
        use super::combat::DamageType::{Anthrax, Toxin};
        let catalog = self.rules.combat_rules.weapon_definitions.as_ref();
        let mut found = None;
        for o in units.iter().filter_map(|id| self.objects.get(id)) {
            let Some(slot) = o.armament.selected_slot() else { continue };
            let Some(rule) = o.weapon_rule_for_targeting(slot, catalog) else { continue };
            let kind = super::armor::map_store_damage_type(rule.damage_type);
            if super::atmosphere::thermal(kind) && !matches!(kind, super::combat::DamageType::Laser) { return Some(Brings::Fire); }
            if matches!(kind, Toxin | Anthrax) { found = Some(Brings::Gas); }
        }
        found
    }

    /// How far a flame lit here would run with the wind through what grows,
    /// or how far gas let go here would drift. None where it goes nowhere.
    pub(crate) fn foresee_drift(&self, at: Vec2, brings: Brings) -> Option<Fall> {
        if !self.rules.motion_rules.enhanced() { return None; }
        let wind = self.prevailing_wind(self.timing.frame);
        let ahead = wind.try_normalize()?;
        let step = generals_sim::environment::landscape::SPAN;
        let most = match brings { Brings::Fire => 9., Brings::Gas => 1.5 + wind.length() * 0.35 };
        let mut to = at;
        for i in 1..=most as i32 {
            let q = at + ahead * step * i as f32;
            // One bare cell is as good as a fire break.
            if brings == Brings::Fire && self.grass_at(q) < 0.3 { break; }
            if !self.air_passes(to, q) { break; }
            to = q;
        }
        (to.distance(at) > step * 1.5).then_some(Fall { from: at, to, half: step * 1.4 })
    }

    fn air_passes(&self, a: Vec2, b: Vec2) -> bool {
        let point = |p: Vec2| {
            let p = Vec3::new(p.x, 0., p.y);
            p.with_y(self.terrain_ground_height_at(p).unwrap_or_default() + 3.)
        };
        self.airflow_clear(point(a), point(b), |_| true)
    }

    /// Deepest heap near a place and how many patches of ground hold one.
    pub(crate) fn rubble_near(&self, at: Vec2, radius: f32) -> (f32, usize) {
        self.battle.environment.landscape.ground.iter()
            .filter(|(p, c)| p.distance(at) < radius && c.rubble > 0.6)
            .fold((0., 0), |(deep, n), (_, c)| (c.rubble.max(deep), n + 1))
    }

    /// Where the wash of these helicopters would drive the gas around `at`:
    /// the middle of what they reach, and the way it leaves.
    pub(crate) fn foresee_wash(&self, units: &[ObjectId], at: Vec2) -> Vec<Fall> {
        use generals_sim::surface_motion::Coupling;
        if !self.rules.motion_rules.enhanced() { return Vec::new(); }
        let radius = units.iter().filter_map(|id| self.objects.get(id))
            .filter(|o| o.aircraft_coupling() == Some(Coupling::Rotor))
            .map(|o| generals_sim::airflow::rotor_radius(o.display.selection_radius)).fold(0., f32::max);
        if radius <= 0. { return Vec::new(); }
        let ground = &self.battle.environment.landscape.ground;
        // Eight ways out. Each one that holds gas gets a lane.
        (0..8).filter_map(|i| {
            let ahead = Vec2::from_angle(i as f32 * std::f32::consts::FRAC_PI_4);
            let gas: f32 = [0.35, 0.7, 1.].iter().map(|r| ground.sample(at + ahead * radius * r).gas).sum();
            (gas > 0.15).then(|| Fall { from: at + ahead * radius * 0.5, to: at + ahead * radius * 1.5, half: 6. })
        }).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fall_covers_its_lane_and_nothing_behind_the_building() {
        let fall = Fall { from: Vec2::ZERO, to: Vec2::X * 50., half: 10. };
        assert!(fall.holds(Vec2::new(30., 8.), 0.) && fall.holds(Vec2::new(58., 0.), 0.));
        assert!(!fall.holds(Vec2::new(-5., 0.), 0.) && !fall.holds(Vec2::new(30., 14.), 0.));
        assert!(fall.outline().iter().all(|p| p.x >= -0.01 && p.x <= 60.01 && p.y.abs() <= 10.01));
    }
}
