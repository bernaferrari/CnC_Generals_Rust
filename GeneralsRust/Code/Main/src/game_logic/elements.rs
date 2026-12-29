//! What standing grass, flames and foul air mean to the men among them, and
//! what a fire whirl does to everything around it. All of it reads and writes
//! the one shared ground, so whatever lights, soaks, tramples or poisons that
//! ground changes the fight on it.
//!
//! Grass hides a man who keeps still. Trample it, burn it or roll a
//! tank over it and he lies in the open. Men step out of fire and gas
//! by themselves, upwind and onto burnt ground if there is any, and go back
//! once it is over. A whirl draws in the air, with the smoke, gas and scrap in it.
//!
//! Enhanced rules only.
use super::{AIState, GameLogic, KindOf, Object, ObjectId};
use generals_sim::environment::landscape::{Cell, Deposit, SPAN};
use generals_sim::material::Material;
use glam::{Vec2, Vec3, Vec3Swizzles};

/// How far the flames of a fire whirl reach.
pub(crate) const WHIRL: f32 = 52.;
/// Heat, gas or dust a man does not stand in when he has a choice.
const BEARS: f32 = 0.08;

/// Harm in the ground itself, 0 where it is safe.
fn harm(c: &Cell) -> f32 {
    (c.heat - 0.34).max(0.) + c.gas + c.concentration() + c.fallout
}

pub(crate) fn whirls(o: &Object) -> bool { is_whirl(&o.identity.template_name) }

pub(crate) fn is_whirl(name: &str) -> bool { name.contains("Firestorm") && !name.contains("Test") }

impl GameLogic {
    /// Standing grass at a point, 0 bare to 1 waist high.
    pub(super) fn grass_at(&self, p: Vec2) -> f32 {
        if self.battle.environment.ground_surface.as_ref().and_then(|s| s.at(p.x, p.y)) != Some(Material::Turf) { return 0.; }
        self.battle.environment.landscape.ground.sample(p).grass()
    }

    /// How well the grass hides this man. Lying down hides him far better.
    pub(super) fn hidden_by_grass(&self, o: &Object) -> f32 {
        if !o.is_kind_of(KindOf::Infantry) || o.movement.velocity.xz().length() > 6. { return 0.; }
        self.grass_at(o.get_position().xz()) * if o.display.appearance.prone_timer > 0. { 0.8 } else { 0.4 }
    }

    /// Harm where a man stands, and flames about to reach him.
    pub(super) fn peril(&self, p: Vec2) -> f32 {
        let ground = &self.battle.environment.landscape.ground;
        if ground.is_empty() { return 0.; }
        let near = [Vec2::X, Vec2::Y, -Vec2::X, -Vec2::Y].into_iter()
            .map(|d| ground.sample(p + d * SPAN)).map(|c| c.blaze.max(0.5 * harm(&c))).fold(0., f32::max);
        let near = near * self.grass_at(p).max(0.3);
        harm(&ground.sample(p)).max(0.6 * near)
    }

    /// The nearest decent way out of fire or gas, if he stands in any.
    pub(super) fn way_out(&self, o: &Object) -> Option<Vec3> {
        let at = o.get_position();
        let me = at.xz();
        let here = self.peril(me);
        if here < BEARS || o.motion.pathfind_layer != generals_sim::pathfinding::PathfindLayerEnum::Ground as u8 { return None; }
        let wind = self.prevailing_wind(self.timing.frame).clamp_length_max(8.);
        let grid = &self.pathfinding_system.grid;
        let surfaces = if o.motion.locomotor.locomotor_surfaces == 0 { generals_sim::pathfinding::SURFACE_GROUND } else { o.motion.locomotor.locomotor_surfaces };
        let turn = o.id.0 as f32 * 2.4;
        let mut best: Option<(f32, Vec2)> = None;
        for reach in [26., 48., 80., 120.] {
            for k in 0..12 {
                let dir = Vec2::from_angle(turn + k as f32 * std::f32::consts::TAU / 12.);
                let p = me + dir * reach;
                let left = self.peril(p);
                if left >= BEARS { continue; }
                let through = self.peril(me + dir * reach * 0.5);
                let cost = reach + 90. * through + 26. * self.grass_at(p) + 2.5 * dir.dot(wind);
                if best.is_some_and(|b| b.0 <= cost) { continue; }
                let cell = grid.world_to_grid(Vec3::new(p.x, at.y, p.y));
                if grid.is_valid_pos(cell) && grid.cell_passable_for(cell, surfaces, false) { best = Some((cost, p)); }
            }
            // The next ring is farther than anything it could save.
            if best.is_some_and(|b| b.0 < reach * 1.5) { break; }
        }
        let (_, p) = best?;
        Some(Vec3::new(p.x, self.terrain_ground_height_at(Vec3::new(p.x, at.y, p.y)).unwrap_or(at.y), p.y))
    }

    /// Fire whirls light the ground under them and pull everything loose in.
    pub(super) fn turn_whirls(&mut self) {
        if !self.rules.motion_rules.enhanced() || !self.timing.frame.is_multiple_of(3) { return; }
        let whirls: Vec<(ObjectId, Vec3)> = self.objects.registered_values()
            .filter(|o| whirls(o) && !o.status.destroyed).map(|o| (o.id, o.get_position())).collect();
        if whirls.is_empty() { return; }
        for &(_, at) in &whirls {
            let eye = at.xz();
            for k in 0..10 {
                let arm = Vec2::from_angle(k as f32 * 2.4 + self.timing.frame as f32 * 0.07);
                self.battle.environment.landscape.ground.deposit(eye + arm * (WHIRL * 0.17 * (k as f32).sqrt()), Deposit::Heat, 0.16);
            }
            // Smoke and gas lying around it run inward along a spiral.
            let far = (2.4 * WHIRL / SPAN) as i32;
            for x in -far..=far {
                for y in -far..=far {
                    let arm = Vec2::new(x as f32, y as f32) * SPAN;
                    let d = arm.length();
                    if d < SPAN || d > 2.4 * WHIRL { continue; }
                    let pull = 20. * (1. - d / (2.6 * WHIRL));
                    let inward = -arm / d;
                    self.battle.environment.landscape.ground.gust(eye + arm, (inward + 0.7 * inward.perp()) * pull);
                }
            }
        }
        let mut pulled = Vec::new();
        for (_, o) in self.objects.awake() {
            let Some(body) = o.motion.loose.as_ref() else { continue };
            if o.display.appearance.drawable_hidden { continue; }
            let p = o.get_position();
            for &(_, at) in &whirls {
                let arm = p - at;
                let d = arm.xz().length().max(4.);
                if d > 2.4 * WHIRL || arm.y > 90. { continue; }
                // Scrap flies, a hull only creeps.
                let light = (14. / o.physics_get_mass().max(1.)).min(1.);
                let inward = -arm.with_y(0.) / d;
                let k = light * (1. - d / (2.6 * WHIRL));
                let around = inward.cross(Vec3::Y);
                let lift = if d < WHIRL { 7. * k } else { 0. };
                let push = (inward * 4.5 + around * 6.) * k + Vec3::Y * lift;
                if push.length() > 0.8 { pulled.push((o.id, push, 0.3 * body.half.x)); }
            }
        }
        for (id, push, arm) in pulled {
            if let Some(o) = self.objects.get_mut(&id) && let Some(body) = &mut o.motion.loose {
                body.push(push, Vec3::Y * arm);
                o.publish_loose_velocity();
            }
        }
    }

    /// Whether a man who stands about, or shoots, would rather be elsewhere.
    pub(super) fn minds_peril(o: &Object) -> bool {
        o.can_move() && !o.status.using_ability && !matches!(o.ai_state(), AIState::Moving)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{Team, ThingTemplate};
    use crate::game_logic::ground_surface::GroundSurface;
    use generals_sim::world_rules::MotionRules;

    const HERE: Vec3 = Vec3::new(320., 0., 320.);

    fn field(material: Material) -> GameLogic {
        let mut world = GameLogic::new();
        world.rules.motion_rules = MotionRules::Enhanced;
        world.pathfinding_system.grid = crate::game_logic::PathfindingGrid::new(640., 640., 10.);
        world.override_world_size(1280., 1280.);
        world.battle.environment.ground_surface = Some(GroundSurface::new(64, 0, vec![material as u8; 64 * 64].into()));
        world
    }

    fn man(world: &mut GameLogic) -> ObjectId {
        let mut template = ThingTemplate::new("Rifleman");
        template.add_kind_of(KindOf::Infantry);
        let mut man = Object::new(template, ObjectId(7), Team::USA);
        man.set_position(HERE);
        world.objects.insert(man.id, man);
        ObjectId(7)
    }

    #[test]
    fn grass_hides_a_man_until_it_is_trampled_or_burnt() {
        let mut world = field(Material::Turf);
        let id = man(&mut world);
        let standing = world.hidden_by_grass(&world.objects[&id]);
        world.objects.get_mut(&id).unwrap().display.appearance.prone_timer = 1.;
        let lying = world.hidden_by_grass(&world.objects[&id]);
        assert!(standing > 0.2 && lying > standing);
        world.battle.environment.landscape.ground.burn(HERE.xz(), 1.);
        for tick in 1..200 { world.advance_landscape(3 * tick, 0.); }
        let burnt = world.hidden_by_grass(&world.objects[&id]);
        assert!(burnt < 0.25 * lying, "{burnt} of {lying}: {:?}", world.battle.environment.landscape.ground.sample(HERE.xz()));
        let mut road = field(Material::Concrete);
        let id = man(&mut road);
        assert_eq!(road.hidden_by_grass(&road.objects[&id]), 0.);
    }

    #[test]
    fn a_man_leaves_gas_and_flames_for_clean_ground() {
        for what in [Deposit::Gas, Deposit::Heat] {
            let mut world = field(Material::Turf);
            let id = man(&mut world);
            assert!(world.way_out(&world.objects[&id]).is_none());
            for x in -3..=3 {
                for y in -3..=3 { world.battle.environment.landscape.ground.deposit(HERE.xz() + Vec2::new(x as f32, y as f32) * SPAN, what, 1.); }
            }
            let to = world.way_out(&world.objects[&id]).expect("a way out");
            assert!(world.peril(to.xz()) < BEARS && to.distance(HERE) > 3. * SPAN, "{to}");
        }
    }

    #[test]
    fn dust_on_a_bridge_harms_whoever_crosses_it_for_whoever_dropped_it() {
        use crate::game_logic::landscape::claim;
        let mut world = field(Material::Turf);
        let id = man(&mut world);
        let at = {
            let o = world.objects.get_mut(&id).unwrap();
            o.motion.pathfind_layer = 5;
            o.active_body_ledger.health.maximum = 3.;
            o.active_body_ledger.health.current = 3.;
            o.get_position().xz()
        };
        world.timing.frame = 6;
        world.exchange_with_bodies(&mut Default::default()).unwrap();
        assert_eq!(world.objects[&id].active_body_ledger.health.current, 3., "a clean deck is safe");
        world.battle.environment.landscape.decks.deposit(5, at, Deposit::Fallout, 2., claim(ObjectId(99), Team::China));
        for _ in 0..20 {
            world.timing.frame += 6;
            world.exchange_with_bodies(&mut Default::default()).unwrap();
        }
        let o = &world.objects[&id];
        assert!(!o.is_alive(), "{:?}", o.active_body_ledger.health);
    }

    #[test]
    fn a_whirl_lights_the_ground_and_draws_scrap_in() {
        let mut world = field(Material::Turf);
        let mut storm = Object::new(ThingTemplate::new("FirestormSmall"), ObjectId(1), Team::USA);
        storm.set_position(HERE);
        world.objects.insert(storm.id, storm);
        let mut scrap = Object::new(ThingTemplate::new("Scrap"), ObjectId(2), Team::USA);
        scrap.set_position(HERE + Vec3::X * 80.);
        scrap.motion.physics.physics_mass = 5.;
        scrap.set_loose(Vec3::ONE);
        world.objects.insert(scrap.id, scrap);
        world.timing.frame = 3;
        world.turn_whirls();
        assert!(world.battle.environment.landscape.ground.sample(HERE.xz()).heat > 0.1);
        assert!(world.objects[&ObjectId(2)].motion.loose.as_ref().unwrap().velocity.x < -0.5);
    }

    #[test]
    fn fallout_harms_exactly_where_the_ground_shows_it() {
        use crate::game_logic::combat::DamageType::{Explosive, Radiation};
        let mut world = field(Material::Turf);
        // It runs out from the source. Far ground is clean until it arrives.
        for frame in 0..=135 {
            world.timing.frame = frame;
            if frame.is_multiple_of(23) { world.surface_impact(HERE, 200., Radiation, 25., false, Default::default()); }
            world.advance_landscape(frame, 0.);
            if frame == 30 {
                let dose = |out: f32| world.battle.environment.landscape.ground.sample(HERE.xz() + Vec2::X * out).fallout;
                assert!(dose(32.) > 0.1 && dose(160.) == 0., "{} {}", dose(32.), dose(160.));
            }
        }
        let dose = |out: f32| world.battle.environment.landscape.ground.sample(HERE.xz() + Vec2::X * out).fallout;
        let harms = generals_sim::environment::landscape::FALLOUT_HARMS;
        assert!(dose(0.) > dose(100.) && dose(100.) > harms, "{} {}", dose(0.), dose(100.));
        assert!(dose(185.) > 0. && dose(225.) == 0.);
        assert!(world.harms_through_ground(Radiation, ObjectId(7)));
        assert!(!world.harms_through_ground(Explosive, ObjectId(7)));
        world.rules.motion_rules = generals_sim::world_rules::MotionRules::Classic;
        assert!(!world.harms_through_ground(Radiation, ObjectId(7)));
    }

    #[test]
    fn fallout_goes_round_a_standing_building() {
        use crate::game_logic::combat::DamageType::Radiation;
        let mut world = field(Material::Turf);
        let mut template = ThingTemplate::new("Factory");
        template.add_kind_of(KindOf::Structure);
        template.geometry.geometry_info = crate::game_logic::HostGeometryInfo {
            geom_type: crate::game_logic::HostGeometryType::Box, is_small: false, height: 30.,
            major_radius: 40., minor_radius: 30., authored: true,
        };
        let mut factory = Object::new(template, ObjectId(9), Team::USA);
        factory.set_position(HERE + Vec3::X * 150.);
        world.objects.insert(factory.id, factory);
        for frame in 0..=135 {
            world.timing.frame = frame;
            if frame.is_multiple_of(23) { world.surface_impact(HERE, 200., Radiation, 25., false, Default::default()); }
            world.advance_landscape(frame, 0.);
        }
        let dose = |at: Vec2| world.battle.environment.landscape.ground.sample(HERE.xz() + at).fallout;
        assert!(dose(Vec2::X * 150.) < 0.01 && dose(Vec2::Y * 150.) > 0.05);
        assert!(dose(Vec2::X * 40.) > 0.1, "the open side still burns");
    }

    #[test]
    fn a_flash_leaves_no_hull_at_its_heart_and_spares_the_far_one() {
        use crate::game_logic::physical_consequences::tests::{CENTER, spawn, world};
        let mut w = world(MotionRules::Enhanced);
        let near = spawn(&mut w, "Tank", Vec3::X * 40.);
        let far = spawn(&mut w, "Tank", Vec3::X * 220.);
        w.update_owned_partition_with_effects(&mut Default::default()).unwrap();
        w.battle.environment.atmosphere.release_pressure(CENTER, 0, 210., 55., true);
        w.timing.frame = 1;
        w.advance_atmosphere(1, 0.);
        w.resolve_tree_falls(vec![], &mut Default::default()).unwrap();
        let (alive, hidden) = w.objects.get(&near).map_or((false, true), |o| (o.is_alive(), o.display.appearance.drawable_hidden));
        assert!(!alive && hidden, "alive {alive} hidden {hidden}");
        assert!(w.objects[&far].is_alive() && !w.objects[&far].display.appearance.drawable_hidden);
    }
}
