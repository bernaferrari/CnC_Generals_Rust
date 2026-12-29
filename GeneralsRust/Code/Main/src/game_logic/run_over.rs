//! Vehicles against men on foot. Whatever the hull really touches is hit, no
//! more and no less. Slowly, it pushes a man along and out of the way. Fast,
//! it knocks him down and takes him with it, and every body costs the vehicle
//! a little of its speed. Those who see it coming in time may jump aside.
//!
//! Enhanced rules only. Classic keeps SquishCollide.
use super::gunnery::noise;
use super::host_usa_pilot::HostDeathType;
use super::{AIState, GameLogic, KindOf, Object, ObjectId, ScriptPresentationEffects};
use super::combat::DamageType;
use generals_sim::GameLogicResult;
use glam::{Vec2, Vec3, Vec3Swizzles};

/// Slower than this a hull shoves, faster it kills.
const RAM: f32 = 7.;
/// Slower than this nobody runs from it.
const SCARY: f32 = 10.;
/// A man seen from above.
const MAN: f32 = 1.6;
/// Share of its top speed a vehicle keeps in the thickest crowd.
const MOMENTUM: f32 = 0.5;

/// The outline of a hull on the ground.
#[derive(Clone, Copy)]
struct Bumper { at: Vec2, ahead: Vec2, half: Vec2 }

impl Bumper {
    fn of(o: &Object) -> Self {
        let shape = o.geometry_info();
        let half = if shape.geom_type == super::HostGeometryType::Box { Vec2::new(shape.major_radius, shape.minor_radius) }
            // Round hulls are drawn longer than wide all the same.
            else { Vec2::new(shape.major_radius, 0.7 * shape.major_radius) };
        Self { at: o.get_position().xz(), ahead: o.unit_direction_vector_2d(), half }
    }

    /// Ahead and to the right of the middle.
    fn local(&self, p: Vec2) -> Vec2 {
        let d = p - self.at;
        Vec2::new(d.dot(self.ahead), d.dot(self.ahead.perp()))
    }

    fn world(&self, v: Vec2) -> Vec2 { self.ahead * v.x + self.ahead.perp() * v.y }

    /// Where a disc at `p`, which the hull moved by `step` this tick, first
    /// met it, as seen from the hull. None if it never did.
    fn touch(&self, p: Vec2, step: Vec2) -> Option<Vec2> {
        let now = self.local(p);
        let back = Vec2::new(step.dot(self.ahead), step.dot(self.ahead.perp()));
        let reach = self.half + MAN;
        let (mut enter, mut leave) = (0f32, 1f32);
        // From where he was as seen from the hull a tick ago to now.
        let from = now + back;
        for axis in 0..2 {
            let run = -back[axis];
            if run.abs() < 1e-5 {
                if now[axis].abs() >= reach[axis] { return None; }
                continue;
            }
            let (a, b) = ((-reach[axis] - from[axis]) / run, (reach[axis] - from[axis]) / run);
            enter = enter.max(a.min(b));
            leave = leave.min(a.max(b));
        }
        (enter < leave).then(|| from - back * enter)
    }
}

/// Chance that a man who sees a hull come at him gets out of its way.
fn nimble(o: &Object) -> f32 {
    if o.is_kind_of(KindOf::Hero) { 0.9 } else { 0.3 + 0.14 * o.veterancy.experience.level as u32 as f32 }
}

impl Object {
    /// On foot, on the ground, and in nobody's hands.
    fn walks_about(&self) -> bool {
        self.is_kind_of(KindOf::Infantry) && self.is_alive() && !self.status.destroyed && self.transit.contained_by.is_none()
            && !self.is_parachuting() && !self.status.no_collisions && !self.is_kind_of(KindOf::NoCollide)
            && !self.is_significantly_above_terrain()
    }

    /// Drives over men who are not his.
    pub(super) fn rams(&self) -> bool {
        self.motion.collision.crusher_level > 0 && self.is_kind_of(KindOf::Vehicle) && !self.is_kind_of(KindOf::Aircraft)
            && self.is_alive() && !self.status.disabled_unmanned && !self.is_disabled() && self.transit.contained_by.is_none()
            && !self.is_significantly_above_terrain()
    }

    /// A body leaves the bumper with the speed of the vehicle, in units per second.
    fn bowl_over(&mut self, speed: Vec3) {
        if self.life.slow_death.is_none() || self.display.appearance.drawable_hidden { return; }
        self.set_physical_velocity(speed);
        self.motion.physics_motion.allow_to_fall = true;
        self.set_extra_friction(0.);
        self.motion.shock.allow_bounce = false;
    }
}

/// Query only the pedestrians a driver could hit. A convoy crossing its
/// own infantry visits one owner entry per patch, regardless of density.
/// Other owners still pass through the full relationship and bumper tests.
#[derive(Default)]
struct FootTraffic {
    frame: u32,
    patches: game_engine::common::fast_hash::FxHashMap<(i32, i32, u8), Vec<(Option<u32>, Vec<u32>)>>,
}

impl FootTraffic {
    fn cell(p: Vec2) -> (i32, i32) {
        let p = (p / 32.).floor();
        (p.x as i32, p.y as i32)
    }

    fn survey(world: &GameLogic) -> Self {
        let mut field = Self { frame: world.timing.frame, ..Self::default() };
        for (_, o) in world.objects.registered() {
            if !o.walks_about() { continue; }
            let (x, z) = Self::cell(o.get_position().xz());
            let patch = field.patches.entry((x, z, o.motion.pathfind_layer)).or_default();
            let i = patch.iter().position(|(owner, _)| *owner == o.owner_player_id)
                .unwrap_or_else(|| {
                    patch.push((o.owner_player_id, Vec::new()));
                    patch.len() - 1
                });
            patch[i].1.push(o.id.0);
        }
        field
    }

    fn nearby(&self, driver: &Object, hull: Bumper, step: Vec2, reach: f32, ids: &mut Vec<u32>) {
        // Project the same expanded hull as Bumper::touch onto the world axes.
        // Every patch swept this tick is exhaustive, even when warning scans
        // ahead of the vehicle are budgeted.
        let at = hull.at;
        let half = hull.half + MAN;
        let extent = hull.ahead.abs() * half.x + hull.ahead.perp().abs() * half.y;
        let (left, top) = Self::cell(at.min(at - step) - extent);
        let (right, bottom) = Self::cell(at.max(at - step) + extent);
        ids.clear();
        let (x0, z0) = Self::cell(at - reach);
        let (x1, z1) = Self::cell(at + reach);
        for z in z0..=z1 {
            for x in x0..=x1 {
                let Some(patch) = self.patches.get(&(x, z, driver.motion.pathfind_layer)) else { continue };
                for (owner, members) in patch {
                    if owner.is_none() || *owner != driver.owner_player_id {
                        if (left..=right).contains(&x) && (top..=bottom).contains(&z) {
                            ids.extend_from_slice(members);
                            continue;
                        }
                        // Only warnings can wait their turn in a packed army.
                        let seed = driver.id.0.wrapping_mul(0x9e37_79b9)
                            .wrapping_add(self.frame.wrapping_mul(32)) as usize;
                        for part in super::partition_manager::crowd_slices(members, seed, 32) {
                            ids.extend_from_slice(part);
                        }
                    }
                }
            }
        }
    }
}

struct Hit { driver: ObjectId, man: ObjectId, at: Vec2, blow: Vec2, speed: f32, share: f32 }

impl GameLogic {
    pub(super) fn may_ram(&self, driver: &Object, man: &Object) -> bool {
        use game_engine::common::game_common::Relationship;
        self.rules.motion_rules.enhanced() && driver.can_crush_or_squish(man, false)
            && self.object_relationship(driver, man) != Relationship::Allies
            // Whoever is about to steal it, or to stick a charge to it, is on it already.
            && !(man.targeting.target == Some(driver.id) && (super::host_squish_collide::template_has_hijacker_update(&man.thing().template)
                || man.plays(super::Role::TankHunter) && man.ai_state() == AIState::SpecialAbility))
    }

    /// A player sent this vehicle against a man on foot: it does not stop
    /// short of him to shoot. One or two of a group are enough for that.
    pub(crate) fn order_to_ram(&mut self, driver: ObjectId, man: ObjectId) {
        let room = &mut self.logistics.field_operations.fieldcraft.room;
        if let Some(old) = room.rams.remove(&driver) {
            room.ram_claims.remove(&(old, driver));
        }
        let fits = self.objects.get(&driver).zip(self.objects.get(&man)).is_some_and(|(o, m)| {
            o.rams() && m.walks_about() && self.may_ram(o, m) && o.get_position().distance(m.get_position()) < 260.
        });
        let room = &mut self.logistics.field_operations.fieldcraft.room;
        if fits && room.ram_claims.range((man, ObjectId(0))..=(man, ObjectId(u32::MAX)))
            .take(2).count() < 2 {
            room.rams.insert(driver, man);
            room.ram_claims.insert((man, driver));
        }
    }

    /// Whether he is still after the man he was sent to run down.
    pub(super) fn out_to_ram(&self, driver: &Object, man: ObjectId) -> bool {
        self.rules.motion_rules.enhanced() && self.logistics.field_operations.fieldcraft.room.rams.get(&driver.id) == Some(&man)
            && self.objects.get(&man).is_some_and(|m| m.walks_about() && self.may_ram(driver, m))
    }

    /// After everybody has moved: who was hit, who is pushed, who jumps.
    pub(super) fn run_over(&mut self, dt: f32, effects: &mut ScriptPresentationEffects<'_>) -> GameLogicResult<()> {
        if !self.rules.motion_rules.enhanced() { return Ok(()); }
        if !self.logistics.field_operations.fieldcraft.room.rams.is_empty() {
            let mut rams = std::mem::take(&mut self.logistics.field_operations.fieldcraft.room.rams);
            rams.retain(|id, man| self.objects.get(id).is_some_and(|o| o.is_alive() && o.targeting.target == Some(*man)));
            self.logistics.field_operations.fieldcraft.room.ram_claims.retain(|(man, id)| rams.get(id) == Some(man));
            self.logistics.field_operations.fieldcraft.room.rams = rams;
        }
        let mut pedestrians = None;
        let mut near = Vec::new();
        let (mut hits, mut shoves, mut jumps) = (Vec::new(), Vec::new(), Vec::new());
        for (_, o) in self.objects.registered() {
            let v = o.physical_velocity().xz();
            let speed = v.length();
            if speed < 1. || !o.rams() { continue; }
            let hull = Bumper::of(o);
            let step = v * dt;
            let warning = if speed > SCARY { speed * 0.95 } else { 0. };
            let reach = hull.half.length() + warning.max(step.length()) + 6.;
            if self.objects.registered_len() >= 256 && reach <= 512. {
                pedestrians.get_or_insert_with(|| FootTraffic::survey(self))
                    .nearby(o, hull, step, reach, &mut near);
            } else {
                near = self.partition_manager.ids_in_radius(hull.at.x, hull.at.y, reach);
            }
            near.sort_unstable();
            for &raw in &near {
                let Some(man) = self.objects.get(&ObjectId(raw)).filter(|m| m.walks_about() && m.motion.pathfind_layer == o.motion.pathfind_layer) else { continue };
                let p = man.get_position().xz();
                let local = hull.local(p);
                if local.length_squared() > reach * reach || !self.may_ram(o, man) { continue; }
                if let Some(met) = hull.touch(p, step) {
                    // Out over the nearest edge of the hull.
                    let over = met.abs() - hull.half;
                    let out = if over.x > over.y { Vec2::new(met.x.signum(), 0.) } else { Vec2::new(0., met.y.signum()) };
                    let closing = (v - man.physical_velocity().xz()).dot(hull.world(out));
                    if closing >= RAM {
                        hits.push(Hit { driver: o.id, man: man.id, at: met, blow: v, speed, share: met.y / hull.half.y.max(1.) });
                    } else {
                        let deep = hull.half + MAN - local.abs();
                        let push = if deep.x < deep.y { Vec2::new(deep.x * local.x.signum(), 0.) } else { Vec2::new(0., deep.y * local.y.signum()) };
                        if deep.min_element() > 0. { shoves.push((o.id, man.id, hull.world(push), closing.max(0.))); }
                    }
                    continue;
                }
                // Straight ahead of it, and just enough time left.
                let gap = local.x * v.dot(hull.ahead).signum() - hull.half.x;
                if warning <= 0. || gap <= 0. || local.y.abs() > hull.half.y + MAN || man.motion.movement_yield.is_moving_away() || !man.can_move() { continue; }
                let salt = o.id.0.wrapping_mul(31) ^ (self.timing.frame / 120);
                let wakes = 0.3 + 0.6 * noise(man.id.0, salt);
                if gap / speed < wakes && noise(man.id.0, salt ^ 0x51) < nimble(man) {
                    let side = if local.y.abs() < 0.4 { if noise(man.id.0, salt ^ 0x77) < 0.5 { 1. } else { -1. } } else { local.y.signum() };
                    jumps.push((o.id, man.id, hull, side, local.y));
                }
            }
        }
        for (driver, man, hull, side, off) in jumps {
            let Some(from) = self.objects.get(&man).map(Object::get_position) else { continue };
            for side in [side, -side] {
                let to = from.xz() + hull.world(Vec2::new(2., side * (hull.half.y + 5.) - off));
                let goal = Vec3::new(to.x, from.y, to.y);
                let grid = &self.pathfinding_system.grid;
                let cell = grid.world_to_grid(goal);
                if grid.is_valid_pos(cell) && grid.cell_passable_for(cell, generals_sim::pathfinding::SURFACE_GROUND, false)
                    && grid.solid_contact(from, goal, false).is_none()
                {
                    self.stroll(man, driver, to);
                    break;
                }
            }
        }
        for (driver, man, push, closing) in shoves {
            let Some(from) = self.objects.get(&man).filter(|m| m.is_alive()).map(Object::get_position) else { continue };
            let to = from + Vec3::new(push.x, 0., push.y);
            let grid = &self.pathfinding_system.grid;
            // Between the hull and a wall there is nowhere to go.
            if closing > 1. && grid.solid_contact(from, to, false).is_some() {
                let speed = self.objects.get(&driver).map_or(Vec2::ZERO, |o| o.physical_velocity().xz());
                hits.push(Hit { driver, man, at: Vec2::ZERO, blow: speed, speed: closing, share: 0. });
            } else {
                self.publish_travel_position(man, to, self.timing.frame, effects);
            }
        }
        for hit in hits { self.knock_down(hit, effects)?; }
        Ok(())
    }

    fn knock_down(&mut self, hit: Hit, effects: &mut ScriptPresentationEffects<'_>) -> GameLogicResult<()> {
        let Hit { driver, man, at, blow, speed, share } = hit;
        let Some(o) = self.objects.get(&driver) else { return Ok(()) };
        if !self.objects.get(&man).is_some_and(Object::is_alive) { return Ok(()) }
        let context = super::object::DamageHitContext::new(Some(o), None, DamageType::Crush);
        let hull = Bumper::of(o);
        let size = (hull.half.x * hull.half.y / 130.).clamp(0.4, 2.);
        let tracked = o.motion.locomotor.loco_appearance == super::LocomotorAppearance::Treads;
        // The ordinary death keeps the man and his weight. A body that is
        // swapped for a stain cannot be thrown.
        self.apply_owned_damage_with_effects(man, super::host_squish_collide::SQUISH_HUGE_DAMAGE, Some(driver), DamageType::Crush,
            HostDeathType::Normal, None, &context, effects)?;
        let r = |lane| noise(man.0, lane ^ self.timing.frame);
        let nose = at.x.abs() >= hull.half.x * 0.9;
        // Tracks pull some under. The rest go over the bow or off to the side.
        let under = nose && share.abs() > 0.35 && share.abs() < 1. && r(1) < if tracked { 0.6 } else { 0.35 };
        let side = hull.world(Vec2::new(0., share.clamp(-1., 1.) + 0.5 * (r(2) - 0.5)));
        let flat = if under { blow * 0.3 } else { blow * (0.75 + 0.45 * r(3)) + side * speed * 0.35 };
        let up = if under { 2. } else { 5. + speed * (0.22 + 0.2 * r(4)) };
        let Some(body) = self.objects.get_mut(&man) else { return Ok(()) };
        body.blow_defector_cover();
        if body.is_alive() { return Ok(()); }
        let place = body.get_position();
        body.bowl_over(Vec3::new(flat.x, up, flat.y).clamp_length_max(46.));
        let Some(o) = self.objects.get_mut(&driver) else { return Ok(()) };
        let floor = MOMENTUM * o.effective_max_speed();
        let mut velocity = o.physical_velocity();
        // Impulse uses the speed at contact. Earlier hits in this tick may
        // already have slowed the vehicle, so clamp its remaining momentum.
        let remaining = velocity.xz().length();
        if remaining > floor {
            let keeps = (1. - 0.06 / size).max(floor / remaining);
            velocity.x *= keeps;
            velocity.z *= keeps;
        }
        // Something passes under the running gear.
        if under && !o.is_above_terrain() {
            let bump = 0.16 * generals_sim::time::LOGIC_FRAMES_PER_SECOND / size.sqrt();
            velocity.y = velocity.y.max(bump);
        }
        o.set_physical_velocity(velocity);
        self.queue_audio_event(crate::game_logic::AudioEventRequest::new("InfantryCrush").with_object(man).with_position(place));
        // Friends of his see it too.
        let side = self.objects.get(&driver).and_then(|o| o.owner_player_id);
        self.frighten(side, place, 45., 0.3);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{Player, Team, ThingTemplate};
    use generals_sim::world_rules::MotionRules;

    /// A tank heading along +X at `speed`, and men of `side` at these offsets.
    fn field(rules: MotionRules, speed: f32, side: u32, men: &[[f32; 2]]) -> (GameLogic, ObjectId, Vec<ObjectId>) {
        let mut world = GameLogic::new();
        world.rules.motion_rules = rules;
        world.pathfinding_system.grid = crate::game_logic::PathfindingGrid::new(640., 640., 10.);
        for (id, team) in [(0, Team::USA), (1, Team::GLA)] {
            let mut player = Player::new(id, team, team.get_name(), true);
            player.set_map_relationship(1 - id, game_engine::common::game_common::Relationship::Enemies);
            world.add_player(player);
        }
        let shape = |geom_type, major_radius, minor_radius| crate::game_logic::HostGeometryInfo {
            geom_type, major_radius, minor_radius, height: 10., is_small: false, authored: true,
        };
        let mut tank = ThingTemplate::new("Tank");
        tank.add_kind_of(KindOf::Vehicle).set_health(400.);
        tank.geometry.geometry_info = shape(crate::game_logic::HostGeometryType::Box, 15., 9.);
        world.definitions.templates.insert("Tank".into(), tank);
        let mut man = ThingTemplate::new("Man");
        man.add_kind_of(KindOf::Infantry).set_health(100.);
        man.geometry.geometry_info = shape(crate::game_logic::HostGeometryType::Cylinder, 3., 3.);
        world.definitions.templates.insert("Man".into(), man);
        let start = Vec3::new(300., 0., 300.);
        let driver = world.create_object_for_player("Tank", 0, start).unwrap();
        let o = world.objects.get_mut(&driver).unwrap();
        o.motion.collision.crusher_level = 2;
        o.movement.max_speed = 30.;
        o.set_physical_velocity(Vec3::X * speed);
        let men = men.iter().map(|&[x, z]| {
            let id = world.create_object_for_player("Man", side, start + Vec3::new(x, 0., z)).unwrap();
            world.objects.get_mut(&id).unwrap().motion.collision.has_squish_collide = true;
            id
        }).collect();
        world.update_owned_partition_with_effects(&mut Default::default()).unwrap();
        (world, driver, men)
    }

    fn alive(world: &GameLogic, men: &[ObjectId]) -> Vec<bool> {
        men.iter().map(|id| world.objects.get(id).is_some_and(Object::is_alive)).collect()
    }

    #[test]
    fn convoy_queries_skip_own_infantry_and_keep_opponents_on_the_same_layer() {
        let (mut world, driver, ids) = field(MotionRules::Enhanced, 25., 1, &[[15., 0.], [15., 1.]]);
        let other_layer = world.objects[&driver].motion.pathfind_layer.wrapping_add(1);
        world.objects.get_mut(&ids[1]).unwrap().motion.pathfind_layer = other_layer;
        for _ in 0..256 {
            world.create_object_for_player("Man", 0, Vec3::new(312., 0., 300.)).unwrap();
        }
        let mut near = Vec::new();
        let tank = &world.objects[&driver];
        FootTraffic::survey(&world).nearby(tank, Bumper::of(tank), Vec2::X, 50., &mut near);
        assert_eq!(near, [ids[0].0]);
    }

    #[test]
    fn dense_bow_contacts_are_exact_on_both_sides_of_the_spatial_threshold() {
        for total in [255, 256] {
            let mut offsets = vec![[15., 0.]; 33];
            offsets.resize(total - 1, [200., 180.]);
            let (mut world, driver, ids) = field(MotionRules::Enhanced, 16., 1, &offsets);
            assert_eq!(world.objects.registered_len(), total);
            world.run_over(1. / 30., &mut Default::default()).unwrap();
            assert_eq!(alive(&world, &ids[..33]), [false; 33]);
            assert!(alive(&world, &ids[33..]).into_iter().all(|alive| alive));
            let speed = world.objects[&driver].physical_velocity().xz().length();
            assert!((speed - 15.).abs() < 0.001, "remaining speed {speed}");
        }
    }

    #[test]
    fn repeated_contacts_never_accelerate_a_slow_vehicle() {
        let (mut world, driver, ids) = field(MotionRules::Enhanced, 11., 1, &[[15., 0.]; 3]);
        world.run_over(1. / 30., &mut Default::default()).unwrap();
        assert_eq!(alive(&world, &ids), [false; 3]);
        assert_eq!(world.objects[&driver].physical_velocity().x, 11.);
    }

    #[test]
    fn the_hull_hits_what_it_touches_and_nothing_beside_it() {
        // Under the bow, at the edge of the bow, beside the hull, behind it.
        let men = [[15., 0.], [15.5, 9.], [0., 12.], [-18., 0.], [20., 0.]];
        let (mut world, driver, ids) = field(MotionRules::Enhanced, 25., 1, &men);
        world.run_over(1. / 30., &mut Default::default()).unwrap();
        assert_eq!(alive(&world, &ids), [false, false, true, true, true]);
        let left = world.objects[&driver].physical_velocity().x;
        assert!(left < 25. && left > 15., "{left}");
    }

    #[test]
    fn a_slow_hull_pushes_and_own_men_are_spared() {
        let (mut world, _, ids) = field(MotionRules::Enhanced, 4., 1, &[[15., 2.]]);
        world.run_over(1. / 30., &mut Default::default()).unwrap();
        assert_eq!(alive(&world, &ids), [true]);
        assert!(world.objects[&ids[0]].get_position().x > 316., "{}", world.objects[&ids[0]].get_position());
        let (mut world, _, ids) = field(MotionRules::Enhanced, 25., 0, &[[15., 0.]]);
        world.run_over(1. / 30., &mut Default::default()).unwrap();
        assert_eq!(alive(&world, &ids), [true]);
    }

    #[test]
    fn some_jump_aside_and_always_the_same_ones() {
        let men: Vec<_> = (0..40).map(|i| [24., (i % 9) as f32 - 4.]).collect();
        let jumped = || {
            let (mut world, _, ids) = field(MotionRules::Enhanced, 25., 1, &men);
            world.run_over(1. / 30., &mut Default::default()).unwrap();
            ids.iter().map(|id| world.objects[id].motion.movement_yield.is_moving_away()).collect::<Vec<_>>()
        };
        let first = jumped();
        let count = first.iter().filter(|j| **j).count();
        assert!((3..24).contains(&count), "{count}");
        assert_eq!(first, jumped());
    }
}
