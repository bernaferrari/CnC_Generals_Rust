//! Dead machines and their pieces as rigid bodies. A hull that dies keeps the
//! motion of the blow, tumbles, slides, and comes to rest along the ground.
//! At rest it leaves the tick entirely until another blast reaches it.
use generals_game_domain::math::PortableMath as _;
use super::super::*;
use generals_sim::body::{self, loose::{Ground, Loose}};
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
        self.loose.get_or_insert_with(|| Box::new(Loose::new(half)))
    }

    /// Collect every force the older systems queued, so anything that can
    /// push an object can also wake a wreck.
    fn absorb_forces(&mut self) -> bool {
        let Some(loose) = self.loose.as_mut() else { return false };
        let push = self.physics_accel * HZ;
        let rates = Vec3::new(self.shock.roll_rate, self.shock.yaw_rate, self.shock.pitch_rate) * HZ;
        self.physics_accel = Vec3::ZERO;
        self.shock.clear_rotation_rates();
        if push.length_squared() > 1. {
            loose.push(push, Vec3::ZERO);
            loose.spin = (loose.spin + rates).clamp_length_max(11.);
        }
        !loose.asleep()
    }

    pub(super) fn uses_loose_motion(&self) -> bool {
        self.loose.is_some()
            || (self.debris_draw.is_some() && self.physics_accel.length_squared() >= 1e-6)
    }

    pub(super) fn needs_loose_step(&self) -> bool {
        self.loose.as_ref().is_none_or(|body| !body.asleep())
            || self.physics_accel != Vec3::ZERO
            || self.shock.roll_rate != 0.
            || self.shock.yaw_rate != 0.
            || self.shock.pitch_rate != 0.
    }

    /// Pieces join the shared physics on the first force they receive.
    pub(super) fn admit_loose_body(&mut self) -> bool {
        if self.loose.is_none() {
            let size = (self.physics_get_mass() / 5.).p_cbrt().clamp(0.5, 3.);
            // OCL launch forces are authored per tick. Preserve their direction,
            // but keep a torn-off panel low and a heavy part near its source.
            let limit = 48. / size.max(0.8);
            self.physics_accel = self.physics_accel.clamp_length_max(limit / HZ);
            self.physics_accel.y = self.physics_accel.y.min(0.55 * limit / HZ);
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
        if !self.motion_rules.enhanced() || !self.frame.is_multiple_of(30) { return Ok(()); }
        // The roster is newest first, including when IDs are reused. Allocate
        // only for the excess and retire those pieces oldest first.
        let excess: Vec<_> = self.objects.candidates(Self::DEBRIS)
            .filter(|(_, o)| o.debris_draw.is_some() && !o.kill_when_resting_on_ground
                && o.slow_death.is_none() && !o.status.destroyed)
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
        let Some(mut body) = object.loose.as_deref().copied() else { return Ok(()) };
        let start = object.get_transform_matrix();
        let (scale, mut turn, mut foot) = start.to_scale_rotation_translation();
        let from = foot;
        let gravity = object.physics_gravity().abs() * HZ * HZ;
        let material = object.body_material();
        let mass = object.physics_get_mass();

        // One floor for a deck, one sample per corner for open ground.
        let (layer, deck) = self.layer_below(foot + Vec3::Y * (body.half.y + 0.5), object.ground_height, true);
        let on_deck = layer != generals_sim::pathfinding::PathfindLayerEnum::Ground as u8;
        let landing = {
            let terrain = crate::read_or_recover(self.world_services.terrain());
            let patch = ContactSurface::at(self.ground_surface.as_ref(), &self.landscape.ground, foot, on_deck);
            let grip = 0.5 * patch.drag(material);
            let spring = patch.spring(material);
            let water = (!on_deck).then(|| terrain.regions().water_height_at_location(foot.x, foot.z)).flatten();
            body.step(&mut foot, &mut turn, gravity, |p| Ground {
                height: if on_deck { deck } else { terrain.get_ground_height(p.x, p.y, None) },
                grip: grip.clamp(0.08, 0.95),
                spring,
                water,
            })
        };

        // Walls stop it. It keeps what it had along the wall.
        let flat = (foot - from).with_y(0.);
        if flat.length_squared() > 0.01 {
            let reached = self.sweep_geometry(&self.objects[&id], foot, Vec3::ZERO, None).end;
            let missing = (foot - reached).with_y(0.);
            if let Some(into) = missing.try_normalize().filter(|_| missing.length() > 0.02) {
                let speed = body.velocity.dot(into);
                if speed > 0. {
                    body.velocity -= into * (1.25 * speed);
                    body.spin += into.cross(Vec3::Y) * (speed * 0.04);
                }
                foot = reached.with_y(foot.y);
            }
        }
        if !foot.is_finite() || !turn.is_finite() {
            log::error!("loose body {id:?} left the world: {body:?}");
            (foot, turn) = (from, Quat::IDENTITY);
            body = Loose::new(body.half);
        }
        let actor = object.visual_draw_identity_token.clone();
        let birth = (object.visual_object_generation, self.visual_world_epoch);
        let (support_layer, support_y) = if foot == from {
            (layer, deck)
        } else {
            self.layer_below(foot + Vec3::Y * (body.half.y + 0.5), deck, true)
        };
        let asleep = body.asleep();
        let pose = glam::Mat4::from_scale_rotation_translation(scale, turn, foot);
        self.set_owned_object_transform_with_effects(id, pose, self.frame, effects);
        let Some(object) = self.objects.get(&id) else { return Ok(()) };
        if !std::sync::Arc::ptr_eq(&actor, &object.visual_draw_identity_token) {
            return Ok(());
        }
        if object.pathfind_layer != support_layer {
            self.set_owned_pathfinder_layer(id, support_layer);
        }
        let Some(object) = self.objects.get_mut(&id) else { return Ok(()) };
        object.set_ground_height_residual(support_y, true);
        *object.set_loose(body.half) = body;
        object.movement.velocity = body.velocity / HZ;
        object.invalidate_velocity_magnitude();
        object.physics_motion.allow_to_fall = false;
        // Scrap has no health of its own, so it is never "alive". What matters
        // is that it may go and has not begun to. Heavy pieces stay as cover.
        let finished = asleep
            && object.debris_draw.is_some()
            && object.kill_when_resting_on_ground
            && object.slow_death.is_none()
            && !object.status.destroyed;

        if landing.speed > HEAVY_LANDING && mass >= 15. {
            object.landing_bounce.audio_pending = u32::from(!object.landing_bounce.sound_name.is_empty()).into();
            object.landing_bounce.volume = (landing.speed / 60.).clamp(0.2, 1.);
            #[cfg(feature = "game_client")]
            if !on_deck && !landing.splash {
                use generals_sim::environment::{Receiver, blast::SurfaceImpact};
                let weight = (mass / 50.).clamp(0.3, 1.4);
                self.surface_impacts.push(SurfaceImpact::new(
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
        let frame = self.frame;
        let reach = 1.25 * radius.max(1.);
        for id in self.impact_candidates(at, reach) {
            let Some(object) = self.objects.get(&id) else { continue };
            if object.loose.is_none() || object.drawable_hidden || object.contained_by.is_some()
                || object.slow_death.as_ref().is_some_and(|d| d.begin_frame == frame)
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
        if let Some(body) = self.loose.as_mut() {
            body.blast(self.id.0, away, speed);
        }
    }
}
