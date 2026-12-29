//! Whoever comes out of a falling building does so on the ground beside it,
//! once, and walks away from it. The ruin itself is in nobody's way.
//!
//! Enhanced rules only.
use super::gunnery::noise;
use super::{GameLogic, HostGeometryType, KindOf, Object, ObjectId, ScriptPresentationEffects};
use generals_game_domain::math::PortableMath as _;
use glam::{Vec2, Vec3, Vec3Swizzles};

/// Room between the walls and somebody who just got out.
const ROOM: f32 = 5.;

/// Where the walls of a building stood.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(in crate::game_logic) struct Walls { id: ObjectId, at: Vec3, half: Vec2, turn: f32 }

impl Walls {
    pub(super) fn valid(&self, known: impl Fn(ObjectId) -> bool) -> bool {
        known(self.id) && self.at.is_finite() && self.half.is_finite()
            && self.half.min_element() >= 0. && self.turn.is_finite()
    }

    pub(super) fn write_crc(&self, crc: &mut game_engine::common::crc::WordCrc) {
        crc.write_u32(self.id.0);
        for v in self.at.to_array().into_iter().chain(self.half.to_array()) { crc.write_f32(v); }
        crc.write_f32(self.turn);
    }

    pub(in crate::game_logic) fn of(o: &Object) -> Self {
        let info = o.geometry_info();
        let half = if info.geom_type == HostGeometryType::Box { Vec2::new(info.major_radius, info.minor_radius) } else { Vec2::splat(info.major_radius) };
        Self { id: o.id, at: o.get_position(), half, turn: o.get_orientation() }
    }

    fn axes(&self) -> (Vec2, Vec2) {
        let (sin, cos) = self.turn.p_sin_cos();
        let along = Vec2::new(cos, -sin);
        (along, along.perp())
    }

    /// How far a point lies inside the walls, negative outside.
    fn depth(&self, p: Vec2) -> f32 {
        let (along, across) = self.axes();
        let off = p - self.at.xz();
        let gap = Vec2::new(off.dot(along), off.dot(across)).abs() - self.half;
        if gap.max_element() > 0. { -gap.max(Vec2::ZERO).length() } else { -gap.max_element() }
    }

    /// Where a ray from the middle leaves the walls.
    fn rim(&self, out: Vec2) -> Vec2 {
        let (along, across) = self.axes();
        let far = (self.half.x / out.dot(along).abs().max(1e-3)).min(self.half.y / out.dot(across).abs().max(1e-3));
        self.at.xz() + out * far
    }
}

impl GameLogic {
    /// Places on open ground along the walls, best first: towards `want`, and
    /// with a way out in front of them. Everybody gets one of his own.
    pub(super) fn ways_out(&self, walls: &Walls, want: Vec2, count: usize) -> Vec<(Vec2, Vec2)> {
        const TRIES: u32 = 28;
        let grid = &self.pathfinding_system.grid;
        let open = |p: Vec2| {
            let cell = grid.world_to_grid(Vec3::new(p.x, walls.at.y, p.y));
            grid.is_valid_pos(cell) && grid.cell_passable_for(cell, generals_sim::pathfinding::SURFACE_GROUND, false)
        };
        let mut spots: Vec<(f32, Vec2, Vec2)> = (0..TRIES).map(|i| {
            let (sin, cos) = (i as f32 * std::f32::consts::TAU / TRIES as f32).p_sin_cos();
            let out = Vec2::new(cos, sin);
            let at = walls.rim(out) + out * ROOM;
            // Room to walk on counts for more than the side. The first cell may
            // still belong to the building.
            let room = [12., 20., 30.].into_iter().take_while(|far| open(at + out * *far)).count();
            (3. * room as f32 + 1.6 * out.dot(want) + 0.8 * noise(walls.id.0 ^ i, 120), at, out)
        }).collect();
        spots.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut taken: Vec<(Vec2, Vec2)> = Vec::new();
        for gap in [9f32, 5., 0.1] {
            for &(_, at, out) in &spots {
                if taken.len() >= count { return taken; }
                if taken.iter().all(|t| t.0.distance(at) >= gap) { taken.push((at, out)); }
            }
        }
        taken
    }

    /// Soldiers who were in there and live stand at the edge and walk off.
    pub(super) fn step_clear(&mut self, walls: &Walls, inside: &[ObjectId], effects: &mut ScriptPresentationEffects<'_>) {
        let out: Vec<ObjectId> = inside.iter().copied().filter(|id| self.objects.get(id).is_some_and(|o| {
            o.is_kind_of(KindOf::Infantry) && o.is_alive() && !o.status.destroyed && o.transit.contained_by.is_none()
                && walls.depth(o.get_position().xz()) > -3. * ROOM
        })).collect();
        let now = self.timing.frame;
        for (id, (at, away)) in out.iter().zip(self.ways_out(walls, Vec2::ZERO, out.len())) {
            let to = Vec3::new(at.x, walls.at.y, at.y);
            let to = to.with_y(self.terrain_ground_height_at(to).unwrap_or(walls.at.y));
            if !self.set_owned_object_position_with_effects(*id, to, now, effects) { continue; }
            self.rotate_owned_pivot_with_effects(*id, to + Vec3::new(away.x, 0., away.y) * 100., 10., now, effects);
            if let Some(o) = self.objects.get_mut(id) {
                o.set_physical_velocity(Vec3::ZERO);
            }
            self.logistics.field_operations.crews.spare(*id, now.wrapping_add(40));
            self.stroll(*id, walls.id, at + away * (16. + 14. * noise(id.0, 121)));
        }
    }
}

/// For the drive lab.
impl GameLogic {
    pub(crate) fn lab_demolish(&mut self, id: ObjectId) {
        let _ = self.apply_owned_kill_with_effects(id, super::combat::DamageType::Unresistable,
            super::host_usa_pilot::HostDeathType::Normal, &mut Default::default());
    }

    pub(crate) fn lab_blast(&mut self, at: Vec3, damage: f32) {
        let kind = super::combat::DamageType::Explosive;
        let hit: Vec<_> = self.objects.registered().filter(|(_, o)| o.is_kind_of(KindOf::Infantry) && o.get_position().distance(at) < 60.)
            .map(|(id, o)| (*id, o.get_position() - at)).collect();
        for (id, off) in hit {
            let context = super::object::DamageHitContext::new(None, None, kind).with_blast_offset(off, 60.);
            let _ = self.apply_owned_damage_with_effects(id, damage, None, kind,
                super::host_usa_pilot::HostDeathType::from_host_damage_type(kind), None, &context, &mut Default::default());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{AIState, HostGeometryInfo, LocomotorAppearance, Player, Team, ThingTemplate};
    use generals_sim::world_rules::MotionRules;

    const MIDDLE: Vec3 = Vec3::new(300., 0., 300.);

    /// A house in the middle and men where they are wanted.
    fn world(men: &[Vec3]) -> (GameLogic, ObjectId, Vec<ObjectId>) {
        let mut world = GameLogic::new();
        world.rules.motion_rules = MotionRules::Enhanced;
        world.pathfinding_system.grid = crate::game_logic::PathfindingGrid::new(640., 640., 10.);
        world.add_player(Player::new(0, Team::USA, "USA", true));
        let shape = |geom_type, major_radius, minor_radius| HostGeometryInfo { geom_type, major_radius, minor_radius, height: 20., is_small: false, authored: true };
        let mut house = ThingTemplate::new("House");
        house.add_kind_of(KindOf::Structure).add_kind_of(KindOf::Immobile).set_health(1000.);
        house.geometry.geometry_info = shape(HostGeometryType::Box, 50., 40.);
        world.definitions.templates.insert("House".into(), house);
        let mut man = ThingTemplate::new("Man");
        man.add_kind_of(KindOf::Infantry).set_health(100.);
        man.geometry.geometry_info = shape(HostGeometryType::Cylinder, 3., 3.);
        world.definitions.templates.insert("Man".into(), man);
        let house = world.create_object_for_player("House", 0, MIDDLE).unwrap();
        let men = men.iter().map(|at| {
            let id = world.create_object_for_player("Man", 0, *at).unwrap();
            let o = world.objects.get_mut(&id).unwrap();
            let binding = crate::game_logic::locomotor_bootstrap::fixture_locomotor_binding("BasicHumanLocomotor").expect("a locomotor");
            crate::game_logic::locomotor_bootstrap::apply_host_locomotor_binding(o, &binding);
            (o.movement.max_speed, o.movement.acceleration, o.motion.locomotor.braking, o.movement.turn_rate) = (20., 80., 80., 8.);
            o.motion.locomotor.loco_appearance = LocomotorAppearance::LegsTwo;
            o.motion.locomotor.wander_width_factor = 0.;
            id
        }).collect();
        world.update_owned_partition_with_effects(&mut Default::default()).unwrap();
        (world, house, men)
    }

    #[test]
    fn a_squad_walks_straight_over_a_fresh_ruin() {
        let start: Vec<Vec3> = (0..4).map(|i| Vec3::new(200., 0., 285. + 10. * i as f32)).collect();
        let (mut world, house, men) = world(&start);
        world.sync_structure_path_blocks();
        let middle = world.pathfinding_system.grid.world_to_grid(MIDDLE);
        assert!(world.pathfinding_system.grid.is_static_blocked(middle), "the house stands in the way");
        world.note_fall(house);
        let walls = world.objects.get(&house).and_then(Object::surface_release).unwrap();
        world.release_structure(house, walls, 60., false);
        world.release_collapsing_footprint(house);
        world.objects.remove(&house);
        world.pathfinding_system.grid.observe_landscape(&world.battle.environment.landscape.ground);
        assert!(!world.pathfinding_system.grid.is_static_blocked(middle));
        for (id, at) in men.iter().zip(&start) {
            world.move_object_with_pathfinding_for_test(*id, at.with_x(420.), Some(AIState::Moving));
        }
        for tick in 1..420 {
            let before: Vec<_> = men.iter().map(|id| world.objects[id].get_position()).collect();
            world.timing.frame = tick;
            world.update_movement_for_test(&men, 1. / 30.);
            for (id, was) in men.iter().zip(before) {
                let at = world.objects[id].get_position();
                assert!((at.y - was.y).abs() < 0.05, "jumps at {at}");
                assert!(at.x >= was.x - 0.02, "turns back at {at}");
                // All the way across, at the pace he set out with.
                if (225.0..400.).contains(&was.x) { assert!((at.x - was.x) * 30. > 17., "slows down at {at}"); }
            }
        }
        for id in &men { assert!(world.objects[id].get_position().x > 410.); }
    }

    #[test]
    fn a_garrison_that_survives_the_collapse_leaves_once_and_for_good() {
        let (mut world, house, men) = world(&[MIDDLE; 8]);
        let walls = Walls::of(&world.objects[&house]);
        world.step_clear(&walls, &men, &mut Default::default());
        world.objects.remove(&house);
        for (i, id) in men.iter().enumerate() {
            let at = world.objects[id].get_position();
            assert!(walls.depth(at.xz()) <= -3.5 && at.y.abs() < 0.1, "{at}");
            assert!(men[..i].iter().all(|o| world.objects[o].get_position().distance(at) > 4.), "two in one place");
        }
        let mut last: Vec<f32> = men.iter().map(|id| walls.depth(world.objects[id].get_position().xz())).collect();
        for tick in 1..200 {
            world.timing.frame = tick;
            world.update_movement_for_test(&men, 1. / 30.);
            for (id, last) in men.iter().zip(&mut last) {
                let at = world.objects[id].get_position();
                let deep = walls.depth(at.xz());
                assert!(deep <= *last + 0.1 && at.y.abs() < 0.1, "back towards the ruin at {at}");
                *last = deep;
            }
        }
        assert!(last.iter().all(|deep| *deep < -12.), "{last:?}");
    }

    #[test]
    fn a_thrown_man_comes_down_near_where_he_stood() {
        for damage in [130., 300., 2000.] {
            let (mut world, _, men) = world(&[Vec3::new(120., 0., 120.)]);
            world.lab_blast(Vec3::new(112., 0., 120.), damage);
            let v = world.objects[&men[0]].physical_velocity();
            let up = v.y * v.y / (2. * generals_sim::body::GRAVITY);
            let far = v.with_y(0.).length() * 2. * v.y / generals_sim::body::GRAVITY;
            assert!(up < 14. && far < 60., "{damage}: {up} up and {far} far");
        }
    }
}
