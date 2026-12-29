//! Dead machines and their pieces as rigid bodies. A hull that dies keeps the
//! motion of the blow, tumbles, slides, and comes to rest along the ground.
//! A resting body skips integration until a force arrives or support falls away.
use generals_game_domain::math::PortableMath as _;
use super::super::*;
use generals_sim::body::{self, loose::{Ground, GroundProbe, Loose}};
use crate::game_logic::ground_surface::ContactSurface;
use generals_sim::time::LOGIC_FRAMES_PER_SECOND as HZ;
use glam::{Quat, Vec3};

/// A touch slower than this neither raises dust nor hurts anyone.
const HEAVY_LANDING: f32 = 16.;

impl Object {
    /// Box of a hull. Model axes are X forward, Y up, Z right.
    pub(in crate::game_logic) fn hull_box(&self) -> Vec3 {
        let shape = self.geometry_info();
        let height = super::super::partition_geometry::max_height_above(shape).clamp(2., 24.);
        let side = if shape.minor_radius > 0. { shape.minor_radius } else { shape.major_radius };
        Vec3::new(shape.major_radius, 0.42 * height, 0.8 * side).clamp(Vec3::ONE, Vec3::splat(40.))
    }

    /// Give this body to the shared physics, moving as it moves now.
    pub(in crate::game_logic) fn set_loose(&mut self, half: Vec3) -> &mut Loose {
        if self.motion.loose.is_none() {
            let mut body = Loose::new(half);
            // A wreck inherits the old motor only once. Later blasts add
            // to its live momentum, including earlier hits in this tick.
            let velocity = self.movement.velocity;
            if velocity.length_squared().is_finite() {
                body.velocity = velocity.clamp_length_max(60.);
            }
            self.motion.loose = Some(Box::new(body));
            self.publish_loose_velocity();
        }
        self.motion.loose.as_deref_mut().expect("newly installed or existing rigid body")
    }

    /// Collect every force the older systems queued, so anything that can
    /// push an object can also wake a wreck.
    fn absorb_forces(&mut self) -> bool {
        let Some(loose) = self.motion.loose.as_mut() else { return false };
        let push = self.motion.physics.pending_velocity_change;
        let rates = Vec3::new(self.motion.shock.roll_rate, self.motion.shock.yaw_rate, self.motion.shock.pitch_rate) * HZ;
        self.motion.physics.pending_velocity_change = Vec3::ZERO;
        self.motion.shock.clear_rotation_rates();
        // Torque alone can wake a wreck. An invalid channel must never
        // corrupt a valid impulse on the other channel.
        let finite = |v: Vec3| if v.length_squared().is_finite() { v } else { Vec3::ZERO };
        let (push, rates) = (finite(push), finite(rates));
        self.motion.physics.last_velocity_change = push;
        // A collapsed deck releases a stationary wreck without an impulse.
        // Wake it through the same path as an external push, with no added speed.
        let lost_support = self.motion.physics_motion.allow_to_fall && loose.asleep();
        if !lost_support && push == Vec3::ZERO && rates == Vec3::ZERO {
            return !loose.asleep();
        }
        loose.push(push, Vec3::ZERO);
        loose.spin = (loose.spin + rates).clamp_length_max(11.);
        self.publish_loose_velocity();
        true
    }

    pub(super) fn uses_loose_motion(&self) -> bool {
        self.motion.loose.is_some()
            || (self.display.appearance.debris_draw.is_some() && self.motion.physics.pending_velocity_change.length_squared() >= 1e-6 * HZ * HZ)
    }

    pub(super) fn needs_loose_step(&self) -> bool {
        self.motion.loose.as_ref().is_none_or(|body| !body.asleep())
            || self.motion.physics_motion.allow_to_fall
            || self.motion.physics.pending_velocity_change != Vec3::ZERO
            || self.motion.shock.roll_rate != 0.
            || self.motion.shock.yaw_rate != 0.
            || self.motion.shock.pitch_rate != 0.
    }

    /// Pieces join the shared physics on the first force they receive.
    pub(super) fn admit_loose_body(&mut self) -> bool {
        if self.motion.loose.is_none() {
            let size = (self.physics_get_mass() / 5.).p_cbrt().clamp(0.5, 3.);
            // OCL launch forces are authored per tick. Preserve their direction,
            // but keep a torn-off panel low and a heavy part near its source.
            let limit = 48. / size.max(0.8);
            self.motion.physics.pending_velocity_change = self.motion.physics.pending_velocity_change.clamp_length_max(limit);
            self.motion.physics.pending_velocity_change.y = self.motion.physics.pending_velocity_change.y.min(0.55 * limit);
            self.set_loose(Vec3::new(2.3, 0.7, 1.5) * size);
        }
        self.absorb_forces()
    }
}

/// Heavy pieces that lie around as cover. A long war would bury the map.
const WRECKAGE_KEPT: usize = 160;

impl GameLogic {
    /// The oldest heavy pieces sink away once there are too many.
    pub(super) fn clear_old_wreckage(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        if !self.rules.motion_rules.enhanced() || !self.timing.frame.is_multiple_of(30) { return Ok(()); }
        // The roster is newest first, including when IDs are reused. Allocate
        // only for the excess and retire those pieces oldest first.
        let excess: Vec<_> = self.objects.candidates(Self::DEBRIS)
            .filter(|(_, o)| o.display.appearance.debris_draw.is_some() && !o.motion.collision.kill_when_resting_on_ground
                && o.life.slow_death.is_none() && !o.status.destroyed)
            .skip(WRECKAGE_KEPT)
            .map(|(&id, _)| id)
            .collect();
        for id in excess.into_iter().rev() {
            self.apply_owned_kill_with_effects(
                id,
                crate::game_logic::combat::DamageType::Unresistable,
                crate::game_logic::host_usa_pilot::HostDeathType::Normal,
                effects,
            )?;
        }
        Ok(())
    }

    pub(super) fn step_loose_body(
        &mut self,
        id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let Some(object) = self.objects.get(&id) else { return Ok(()) };
        let Some(mut body) = object.motion.loose.as_deref().copied() else { return Ok(()) };
        let start = object.get_transform_matrix();
        let (scale, mut turn, mut foot) = start.to_scale_rotation_translation();
        let from = foot;
        let gravity = object.gravity_per_second_squared().abs();
        let material = object.body_material();
        let mass = object.physics_get_mass();

        let ground = generals_sim::pathfinding::PathfindLayerEnum::Ground as u8;
        let fallback = if object.motion.pathfind_layer == ground { object.motion.surface.ground_height } else { 0. };
        #[cfg(feature = "game_client")]
        let start_center = from + turn * (Vec3::Y * body.half.y);
        let landing = {
            // Hold one read loan for the tick. Each corner can be on a
            // different side of a bridge edge, even within one substep.
            let terrain = crate::read_or_recover(self.services.world_services.terrain());
            let map = terrain.height_map();
            let geometry = map.has_height_map().then(|| terrain.geometry());
            let grid = &self.pathfinding_system.grid;
            let layered = grid.wall_piece_count() != 0 || geometry.map_or_else(
                || grid.first_bridge_layer_id().is_some(),
                |g| g.bridges.iter().next().is_some(),
            );
            body.step_sampled(&mut foot, &mut turn, gravity, |p, probe, start_y| {
                let at = Vec3::new(p.x, start_y, p.y);
                let raw = self.terrain_ground_with_height_map(at, map).unwrap_or(fallback);
                let support = layered.then(|| grid.support_below(geometry, at, raw, true));
                let height = support.as_ref().map_or(raw, |s| s.height);
                let on_deck = support.as_ref().is_some_and(|s| s.layer != ground);
                match probe {
                    GroundProbe::Center if !on_deck => {
                        let level = terrain.regions().water_height_at_location(p.x, p.y);
                        let water = match support {
                            Some(s) => s.exposed_water(level),
                            None => level.filter(|&h| h.is_finite() && h > height),
                        };
                        Ground { height, water, ..Ground::default() }
                    }
                    GroundProbe::Corner { y } if y < height => {
                        let patch = ContactSurface::at(
                            self.battle.environment.ground_surface.as_ref(), &self.battle.environment.landscape.ground, at, on_deck,
                        );
                        Ground {
                            height,
                            grip: (0.5 * patch.drag(material)).clamp(0.08, 0.95),
                            spring: patch.spring(material),
                            water: None,
                        }
                    }
                    _ => Ground { height, ..Ground::default() },
                }
            })
        };

        // Walls stop it. It keeps what it had along the wall.
        let flat = (foot - from).with_y(0.);
        if flat.length_squared() > 0.0001 {
            let hit = self.sweep_geometry(object, foot, body.velocity, None);
            // The truncated path still points along the incoming trajectory.
            // Only the velocity removed by the sweep points into the wall.
            let into = (body.velocity - hit.velocity).with_y(0.);
            body.velocity -= into * 1.25;
            body.spin += into.cross(Vec3::Y) * 0.04;
            foot = hit.end.with_y(foot.y);
        }
        if !foot.is_finite() || !turn.is_finite() {
            log::error!("loose body {id:?} left the world: {body:?}");
            (foot, turn) = (from, Quat::IDENTITY);
            body = Loose::new(body.half);
        }
        let actor = object.display.visual_draw_identity_token.clone();
        let birth = (object.display.visual_object_generation, self.view.visual_world_epoch);
        let center = foot + turn * (Vec3::Y * body.half.y);
        let (support_layer, support_y) = self.layer_below(foot.with_y(center.y), fallback, true);
        let asleep = body.asleep();
        let pose = glam::Mat4::from_scale_rotation_translation(scale, turn, foot);
        self.set_owned_object_transform_with_effects(id, pose, self.timing.frame, effects);
        let Some(object) = self.objects.get(&id) else { return Ok(()) };
        if !std::sync::Arc::ptr_eq(&actor, &object.display.visual_draw_identity_token) {
            return Ok(());
        }
        if object.motion.pathfind_layer != support_layer {
            self.set_owned_pathfinder_layer(id, support_layer);
        }
        let Some(object) = self.objects.get_mut(&id) else { return Ok(()) };
        let Some(rigid) = object.motion.loose.as_deref_mut() else { return Ok(()) };
        *rigid = body;
        object.set_ground_height_residual(support_y, true);
        object.publish_loose_velocity();
        object.motion.physics_motion.allow_to_fall = false;
        // Scrap has no health of its own, so it is never "alive". What matters
        // is that it may go and has not begun to. Heavy pieces stay as cover.
        let finished = asleep
            && object.display.appearance.debris_draw.is_some()
            && object.motion.collision.kill_when_resting_on_ground
            && object.life.slow_death.is_none()
            && !object.status.destroyed;

        if landing.speed > HEAVY_LANDING && mass >= 15. {
            object.motion.collision.landing_bounce.audio_pending = u32::from(!object.motion.collision.landing_bounce.sound_name.is_empty()).into();
            object.motion.collision.landing_bounce.volume = (landing.speed / 60.).clamp(0.2, 1.);
            #[cfg(feature = "game_client")]
            if !landing.splash
                && self.layer_below(landing.at.with_y(start_center.y.max(center.y)), fallback, true).0 == ground
            {
                use generals_sim::environment::{Receiver, blast::SurfaceImpact};
                let weight = (mass / 50.).clamp(0.3, 1.4);
                self.work.frame_scratch.surface_impacts.push(SurfaceImpact::new(
                    landing.at, Receiver::Terrain, 6. + 5. * weight,
                    (landing.speed / 260. * weight).min(0.35),
                ));
            }
            // Whatever it comes down on takes the weight of it.
            let hits = self.crash_strikes(id, foot, landing.speed, |_| true);
            self.apply_crash_hits(id, hits, effects)?;
        }
        if finished && self.spawn_identity_matches(id, birth.0, birth.1) {
            self.apply_owned_kill_with_effects(
                id,
                crate::game_logic::combat::DamageType::Unresistable,
                crate::game_logic::host_usa_pilot::HostDeathType::Normal,
                effects,
            )?;
        }
        Ok(())
    }

    /// A blast moves the dead as it moves the living. The same pressure that
    /// wakes a wreck is what threw it in the first place.
    pub(in crate::game_logic) fn push_loose_bodies(&mut self, at: Vec3, radius: f32, damage: f32) {
        let frame = self.timing.frame;
        let reach = 1.25 * radius.max(1.);
        for id in self.impact_candidates(at, reach) {
            let Some(object) = self.objects.get(&id) else { continue };
            if object.motion.loose.is_none() || object.display.appearance.drawable_hidden || object.transit.contained_by.is_some()
                || object.life.slow_death.as_ref().is_some_and(|d| d.begin_frame == frame)
            {
                continue;
            }
            let away = object.get_position() - at;
            if away.length_squared() >= reach * reach
                || self.separated_by_floor(at + Vec3::Y, object.get_position() + Vec3::Y)
            {
                continue;
            }
            // The same cover that protects a living crew shields its fuel
            // and hull after death. No damage callbacks run during this pass.
            let exposure = self.blast_exposure(at, radius, object, id);
            let energy = damage * (1. - away.length() / reach) * exposure;
            if energy <= 0. {
                continue;
            }
            let speed = body::blast_speed(energy, object.physics_get_mass());
            let Some(object) = self.objects.get_mut(&id) else { continue };
            object.arm_wreck(energy);
            if speed > 5. {
                object.throw_loose(away, speed);
            }
        }
    }
}

impl Object {
    /// Throw a loose body away from a blast that went off at `-away`. It is
    /// struck low and off center, which is what makes a hull roll over.
    pub(in crate::game_logic) fn throw_loose(&mut self, away: Vec3, speed: f32) {
        if let Some(body) = self.motion.loose.as_mut() {
            body.blast(self.id.0, away, speed);
            self.publish_loose_velocity();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::ground_surface::GroundSurface;
    use generals_sim::{material::Material, world_rules::MotionRules};

    const WRECK: ObjectId = ObjectId(81);

    fn wreck(at: Vec3, velocity: Vec3) -> Object {
        let mut t = ThingTemplate::new("LoosePanel");
        t.add_kind_of(KindOf::Hulk);
        t.geometry.geometry_info.authored = true;
        t.geometry.geometry_info.geom_type = crate::game_logic::HostGeometryType::Box;
        t.geometry.geometry_info.major_radius = 1.;
        t.geometry.geometry_info.minor_radius = 1.;
        t.geometry.geometry_info.height = 2.;
        let mut o = Object::new(t, WRECK, Team::USA);
        o.set_position(at);
        o.set_loose(Vec3::splat(0.5)).velocity = velocity;
        o
    }

    fn world(body: Object) -> GameLogic {
        let mut w = GameLogic::new();
        w.rules.motion_rules = MotionRules::Enhanced;
        w.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
        w.services.world_services.terrain().write().unwrap().height_map_mut()
            .admit(41, 41, 0, vec![0; 41 * 41]).unwrap();
        w.objects.insert(WRECK, body);
        w
    }

    fn cross_deck(at: Vec3, velocity: Vec3, destroyed: bool) -> (Vec3, Vec3, u8, f32) {
        use generals_sim::{object::BodyDamageType, pathfinding::PathfindLayerEnum, terrain::BridgeInfo};
        let mut w = world(wreck(at, velocity));
        // Live map geometry uses Z-up and can precede its navigation stamp.
        let mut deck = BridgeInfo::new();
        deck.from_left = Vec3::new(100., 50., 12.);
        deck.from_right = Vec3::new(200., 50., 12.);
        deck.to_left = Vec3::new(100., 150., 12.);
        deck.to_right = Vec3::new(200., 150., 12.);
        if destroyed { deck.cur_damage_state = BodyDamageType::Rubble; }
        w.services.world_services.terrain().write().unwrap()
            .prepend_bridge_on_layer(deck, "Span".into(), PathfindLayerEnum::Bridge1);
        let (layer, height) = w.layer_below(at, 0., true);
        let o = w.objects.get_mut(&WRECK).unwrap();
        o.motion.pathfind_layer = layer;
        o.set_ground_height_residual(height, true);
        w.step_loose_body(WRECK, &mut Default::default()).unwrap();
        let o = &w.objects[&WRECK];
        (o.get_position(), o.physical_velocity(), o.motion.pathfind_layer, o.motion.surface.ground_height)
    }

    #[test]
    fn falling_wreck_meets_the_deck_on_the_substep_it_enters() {
        let ground = generals_sim::pathfinding::PathfindLayerEnum::Ground as u8;
        // Only the fourth substep crosses both the deck edge and its plane.
        let at = Vec3::new(97.6, 13.2, 100.);
        let velocity = Vec3::new(90., -45., 0.);
        let (p, v, layer, h) = cross_deck(at, velocity, false);
        assert!(p.x > 100. && p.y > 11.8 && v.y > -35., "position {p:?}, velocity {v:?}");
        assert_ne!(layer, ground);
        assert_eq!(h, 12.);
        let (p, v, layer, h) = cross_deck(at, velocity, true);
        assert!(p.y < 11.8 && v.y < -45.);
        assert_eq!((layer, h), (ground, 0.));
    }

    #[test]
    fn a_wreck_leaving_or_passing_under_a_deck_falls_freely() {
        let ground = generals_sim::pathfinding::PathfindLayerEnum::Ground as u8;
        for (at, velocity) in [
            (Vec3::new(102.4, 13.2, 100.), Vec3::new(-90., -45., 0.)),
            (Vec3::new(97.6, 11.1, 100.), Vec3::new(90., -15., 0.)),
        ] {
            let crossed = cross_deck(at, velocity, false);
            let clear = cross_deck(at, velocity, true);
            assert_eq!(crossed, clear);
            assert_eq!((crossed.2, crossed.3), (ground, 0.));
            assert!(crossed.1.y < velocity.y);
        }
    }

    #[test]
    fn loss_of_bridge_support_wakes_a_sleeping_wreck_without_a_push() {
        use generals_sim::pathfinding::PathfindLayerEnum;

        let at = Vec3::new(120., 12., 100.);
        let mut body = wreck(at, Vec3::ZERO);
        body.set_ground_height_residual(at.y, true);
        body.motion.pathfind_layer = PathfindLayerEnum::Bridge1 as u8;
        body.motion.loose.as_mut().unwrap().rest();
        let mut w = world(body);
        w.integrate_owned_physics_motion_with_effects(&mut Default::default()).unwrap();
        assert_eq!(w.objects[&WRECK].get_position(), at);
        assert!(!w.objects[&WRECK].needs_loose_step());

        // The span's death callback changes layer and releases the body.
        w.set_owned_pathfinder_layer(WRECK, PathfindLayerEnum::Ground as u8);
        w.objects.get_mut(&WRECK).unwrap().motion.physics_motion.allow_to_fall = true;
        w.integrate_owned_physics_motion_with_effects(&mut Default::default()).unwrap();
        let falling = &w.objects[&WRECK];
        assert!(falling.get_position().y < at.y);
        assert_eq!(falling.motion.surface.ground_height, 0.);
        assert!(falling.physical_velocity().y < 0.);
        assert_eq!(falling.physical_velocity().with_y(0.), Vec3::ZERO);
        assert_eq!(falling.motion.physics.pending_velocity_change, Vec3::ZERO);
        assert!(!falling.motion.physics_motion.allow_to_fall);
        assert!(falling.needs_loose_step());
    }

    #[test]
    fn pure_torque_and_small_pushes_each_wake_a_wreck_once() {
        let mut o = wreck(Vec3::ZERO, Vec3::ZERO);
        o.motion.loose.as_mut().unwrap().rest();
        assert!(!o.needs_loose_step());
        o.motion.shock.yaw_rate = 0.1;
        assert!(o.admit_loose_body());
        assert_eq!(o.motion.loose.as_ref().unwrap().spin, Vec3::Y * 3.);
        assert_eq!(o.motion.shock.yaw_rate, 0.);
        o.motion.loose.as_mut().unwrap().rest();
        o.motion.physics.pending_velocity_change = Vec3::X * 0.5;
        o.motion.shock.pitch_rate = f32::INFINITY;
        assert!(o.admit_loose_body());
        assert!(o.admit_loose_body());
        assert_eq!(o.physical_velocity(), Vec3::X * 0.5);
        assert!(o.motion.loose.as_ref().unwrap().valid());
        assert_eq!(o.motion.physics.pending_velocity_change, Vec3::ZERO);
    }

    #[test]
    fn direct_velocity_wakes_sleeping_debris_and_resets_both_views() {
        let mut object = wreck(Vec3::ZERO, Vec3::ZERO);
        object.reset_dynamic_physics();
        assert!(!object.needs_loose_step());
        let v = Vec3::new(15., 20., 0.);
        object.add_velocity(v);
        assert!(object.needs_loose_step());
        assert_eq!(object.physical_velocity(), v);
        assert_eq!(object.movement.velocity, v);
        assert_eq!(object.velocity_magnitude(), 25.);
        object.reset_dynamic_physics();
        assert_eq!(object.velocity_magnitude(), 0.);
        assert_eq!(object.movement.velocity, Vec3::ZERO);
        assert!(!object.needs_loose_step());
        object.set_velocity_per_tick(Vec3::X);
        assert!(object.needs_loose_step());
        assert_eq!(object.physical_velocity(), Vec3::X * HZ);
        assert_eq!(object.movement.velocity, Vec3::X * HZ);
    }

    #[test]
    fn velocity_limits_and_stop_use_the_rigid_solver_between_pose_updates() {
        // The solver has advanced, but the new pose has not yet been published.
        let mut object = wreck(Vec3::ZERO, Vec3::new(6., 8., 0.));
        assert_eq!(object.velocity_magnitude(), 10.);
        object.scrub_velocity_2d(3.);
        assert_eq!(object.physical_velocity(), Vec3::new(3., 8., 0.));
        object.scrub_velocity_vertical(4.);
        assert_eq!(object.velocity_magnitude(), 5.);
        assert_eq!(object.movement.velocity, Vec3::new(3., 4., 0.));

        object.add_velocity(Vec3::X * f32::MAX);
        assert_eq!(object.physical_velocity(), object.movement.velocity);
        assert_eq!(object.velocity_magnitude(), 5.);
        object.stop_moving(&mut crate::game_logic::ObjectAudio::record(&mut Vec::new()));
        assert_eq!(object.physical_velocity(), Vec3::ZERO);
        assert_eq!(object.movement.velocity, Vec3::ZERO);

        object.reset_dynamic_physics();
        object.set_physical_velocity(Vec3::Y * f32::MAX);
        assert!(!object.needs_loose_step());
        assert_eq!(object.physical_velocity(), Vec3::ZERO);
    }

    #[test]
    fn glancing_wreck_rebounds_only_across_the_wall() {
        let mut w = world(wreck(Vec3::new(100., 4., 100.), Vec3::new(90., 0., 60.)));
        let mut t = ThingTemplate::new("Wall");
        t.set_health(100.).add_kind_of(KindOf::Structure).add_kind_of(KindOf::Immobile);
        t.geometry.geometry_info.authored = true;
        t.geometry.geometry_info.geom_type = crate::game_logic::HostGeometryType::Box;
        t.geometry.geometry_info.major_radius = 1.;
        t.geometry.geometry_info.minor_radius = 8.;
        t.geometry.geometry_info.height = 15.;
        let mut wall = Object::new(t, ObjectId(82), Team::USA);
        let p = Vec3::new(103.5, 0., 100.);
        wall.set_position(p);
        w.partition_manager.register_object_geometry(
            wall.id.0, p.x, p.z,
            super::super::collide_dispatch::host_object_footprint(&wall),
        );
        w.objects.insert(wall.id, wall);
        w.step_loose_body(WRECK, &mut Default::default()).unwrap();
        let o = &w.objects[&WRECK];
        let v = o.physical_velocity();
        assert!((100. ..102.).contains(&o.get_position().x), "{:?}", o.get_position());
        assert!(v.x < -20. && v.z > 59., "{v:?}");
        assert_eq!(o.movement.velocity, v);

        // Residual overlap in the partition must not apply a second
        // spring to a body that has already bounced away from this wall.
        w.objects.get_mut(&WRECK).unwrap().set_position(Vec3::new(101.75, 4., 100.));
        assert!(w.apply_immobile_collide_bounce(WRECK, ObjectId(82), 1.).unwrap());
        let o = &w.objects[&WRECK];
        assert_eq!(o.motion.physics.pending_velocity_change, Vec3::ZERO);
        assert_eq!(o.movement.velocity, v);
        assert_eq!(o.physical_velocity(), v);
    }

    #[test]
    fn loose_body_lands_on_the_material_under_its_touching_corners() {
        let drop_onto = |left: Material, right: Material| {
            let mut w = world(wreck(Vec3::new(99.75, 0.8, 100.), Vec3::new(90., -45., 0.)));
            let map: Vec<_> = (0..41 * 41).map(|i| {
                if i % 41 < 10 { left as u8 } else { right as u8 }
            }).collect();
            w.battle.environment.ground_surface = Some(GroundSurface::new(41, 0, map.into()));
            w.step_loose_body(WRECK, &mut Default::default()).unwrap();
            w.objects[&WRECK].physical_velocity()
        };
        let sand = drop_onto(Material::Sand, Material::Sand);
        let road = drop_onto(Material::Concrete, Material::Concrete);
        assert!(road.x > sand.x, "road {road:?}, sand {sand:?}");
        assert_eq!(drop_onto(Material::Sand, Material::Concrete), road);
        assert_eq!(drop_onto(Material::Concrete, Material::Sand), sand);
    }
}
