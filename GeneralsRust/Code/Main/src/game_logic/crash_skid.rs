//! Enhanced crash skid. No C++ counterpart: Classic wrecks keep the retail
//! HelicopterSlowDeath / JetSlowDeath ground behaviour untouched.
//!
//! A wreck that reaches the ground with horizontal speed keeps sliding along
//! its velocity, losing speed to ground friction, and crushes what it
//! ploughs through by the two bodies' [`PhysicalProfile::strike`]. The state
//! is saved with the object; every step runs on the 30 Hz logic clock and
//! draws no random numbers.
//!
//! [`PhysicalProfile::strike`]: generals_sim::material::PhysicalProfile::strike
use generals_game_domain::math::PortableMath as _;
use super::{GameLogic, ObjectId, ScriptPresentationEffects};
use generals_sim::time::LOGIC_FRAMES_PER_SECOND as HZ;
use glam::{Vec2, Vec3};

/// Slowest horizontal touchdown (units per second) that starts a skid.
pub(crate) const SKID_MIN_SPEED: f32 = 15.;
/// Fastest skid a wreck keeps (units per second).
const SKID_MAX_SPEED: f32 = 240.;
/// Speed a ploughing wreck loses per logic frame.
const SKID_FRICTION: f32 = 0.11 * HZ;

#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct CrashSkid {
    /// Remaining ground velocity, host (x, z), units per second.
    pub velocity: [f32; 2],
    /// Logic frame of ground contact.
    pub impact_frame: u32,
    /// Horizontal speed at contact, units per second.
    pub impact_speed: f32,
    /// +1 or -1: which way the wreck slews (from slip against the nose).
    pub spin: f32,
    /// Raw ids already crushed by this skid.
    pub struck: std::collections::BTreeSet<u32>,
    /// Host position of ground contact.
    pub impact_at: [f32; 3],
    /// Ground direction of travel at contact, unit (x, z).
    pub impact_heading: [f32; 2],
}

impl CrashSkid {
    /// The impact direction and spin drive both the skid and the rendered
    /// tumble, even after friction has brought the wreck to rest.
    pub(crate) fn valid(&self) -> bool {
        Vec2::from(self.velocity).length_squared().is_finite()
            && self.impact_speed >= 0.
            && (self.impact_speed * self.impact_speed).is_finite()
            && self.spin.abs() == 1.
            && Vec3::from(self.impact_at).length_squared().is_finite()
            && Vec2::from(self.impact_heading).is_normalized()
    }

    pub fn is_sliding(&self) -> bool {
        Vec2::from(self.velocity).length_squared() > 0.
    }

    /// Render-only tumble `(yaw, pitch, roll)` in radians `frames` after
    /// contact: a slew that decays to rest and a rocking roll and pitch.
    /// A closed form, so every display rate and a restored game agree.
    #[must_use]
    pub fn tumble(&self, frames: f32) -> (f32, f32, f32) {
        let t = frames.max(0.) / HZ;
        let speed = self.impact_speed;
        let spin0 = (speed / 60.).min(5.) * self.spin;
        let k = 1.6;
        let yaw = spin0 / k * (1. - (-k * t).p_exp());
        let rock = (speed / 500.).min(0.45) * self.spin;
        let roll = rock * (-2.2 * t).p_exp() * (7. * t).p_sin();
        let pitch = 0.6 * rock.abs() * (-2.6 * t).p_exp() * (9. * t).p_sin();
        (yaw, pitch, roll)
    }
}

impl GameLogic {
    /// Resolve touchdown before spawning breakup pieces. Both aircraft
    /// families use the same hit list, including when no skid follows.
    pub(in crate::game_logic) fn land_crashing_aircraft(
        &mut self,
        id: ObjectId,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        let Some(o) = self.objects.get(&id) else { return Ok(false) };
        let birth = (o.display.visual_object_generation, self.view.visual_world_epoch);
        let landed = self.apply_crash_landing_impact(id, effects)?;
        if !self.spawn_identity_matches(id, birth.0, birth.1) {
            return Ok(false);
        }
        self.begin_crash_skid(id, &landed);
        Ok(true)
    }

    /// Enhanced: called on the logic frame a crashing aircraft touches down.
    /// `struck` are the bodies the landing itself already crushed.
    pub(crate) fn begin_crash_skid(&mut self, id: ObjectId, struck: &[ObjectId]) {
        if !self.rules.motion_rules.enhanced() {
            return;
        }
        let Some(object) = self.objects.get_mut(&id) else { return };
        // A touchdown may precede the first dead-body physics step.
        // Complete the locomotor handoff here exactly once in that case.
        let v = object.physical_velocity();
        let ground = Vec2::new(v.x, v.z).clamp_length_max(SKID_MAX_SPEED);
        let speed = ground.length();
        if !(speed >= SKID_MIN_SPEED) {
            return;
        }
        let nose = object.unit_direction_vector_2d();
        let slip = nose.perp_dot(ground / speed);
        // The regular swept physics step owns translation. Cancel any
        // steering still pending from the last airborne tick.
        object.motion.locomotor.is_braking = false;
        object.motion.locomotor.horizontal_stepped_frame = None;
        object.motion.physics.pending_velocity_change = Vec3::ZERO;
        object.set_physical_velocity(Vec3::new(ground.x, 0., ground.y));
        object.motion.physics.crash_skid = Some(Box::new(CrashSkid {
            velocity: ground.into(),
            impact_frame: self.timing.frame,
            impact_speed: speed,
            spin: if slip < 0. { -1. } else { 1. },
            struck: struck.iter().map(|o| o.0).collect(),
            impact_at: object.get_position().into(),
            impact_heading: (ground / speed).into(),
        }));
    }

    /// Enhanced crash breakup: the pieces the authored hit-ground OCL just
    /// threw (rotor blades, tail, wings, panels) keep the wreck's forward
    /// momentum instead of scattering from a standstill. The authored random
    /// fling stays as drawn; this adds a deterministic share of the skid
    /// velocity along the slide, a fixed fan of sideways spread and a hop,
    /// lighter pieces carrying more. No random numbers are drawn and Classic
    /// (or a wreck that lands without sliding) is left untouched.
    pub(crate) fn fling_crash_breakup(&mut self, id: ObjectId, pieces: &[ObjectId]) {
        if !self.rules.motion_rules.enhanced() || pieces.is_empty() {
            return;
        }
        let Some(skid) = self.objects.get(&id).and_then(|o| o.motion.physics.crash_skid.as_ref()) else {
            return;
        };
        if skid.impact_frame != self.timing.frame {
            return;
        }
        let velocity = Vec2::from(skid.velocity);
        let speed = velocity.length();
        if !(speed >= SKID_MIN_SPEED) {
            return;
        }
        let along = velocity / speed;
        let side = along.perp();
        let mut n = 0u32;
        for piece in pieces {
            let Some(object) = self.objects.get_mut(piece) else { continue };
            if *piece == id || object.identity.template_name != "GenericDebris" {
                continue;
            }
            let launch = breakup_launch(n, object.physics_get_mass(), speed);
            n += 1;
            // Only top up what the authored disposition has not already
            // carried forward (INHERIT_VELOCITY pieces keep their own share).
            let mass = object.physics_get_mass();
            let pending = object.motion.physics.pending_velocity_change;
            let forward = (launch.x - Vec2::new(pending.x, pending.z).dot(along)).max(0.);
            let kick = along * forward + side * launch.y;
            let lift = (launch.z - pending.y).max(0.);
            object.apply_physics_force(Vec3::new(kick.x, lift, kick.y) * mass, self.timing.frame);
        }
    }

    /// Enhanced: one logic frame of a skid. The wreck keeps the remaining
    /// ground velocity (physics moves and grounds it), slows by friction and
    /// crushes each new body it slides through once.
    pub(crate) fn tick_crash_skid(
        &mut self,
        id: ObjectId,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        if !self.rules.motion_rules.enhanced() {
            return Ok(());
        }
        let Some(object) = self.objects.get(&id) else { return Ok(()) };
        let Some(skid) = object.motion.physics.crash_skid.as_ref().filter(|s| s.is_sliding()) else {
            return Ok(());
        };
        // A wall sweep may have removed part or all of the previous
        // step. Never put the blocked component back on the next tick.
        let v = object.physical_velocity();
        let velocity = Vec2::new(v.x, v.z).clamp_length_max(SKID_MAX_SPEED);
        let speed = velocity.length();
        let at = object.get_position();
        let hits = self.crash_strikes(id, at, speed, |other| !skid.struck.contains(&other.0));
        let deck = object.motion.pathfind_layer != generals_sim::pathfinding::PathfindLayerEnum::Ground as u8;
        let patch = super::ground_surface::ContactSurface::at(
            self.battle.environment.ground_surface.as_ref(), &self.battle.environment.landscape.ground, at, deck,
        );
        let next = velocity.move_towards(Vec2::ZERO, SKID_FRICTION * patch.drag(object.body_material()));
        let object = self.objects.get_mut(&id).expect("skidding wreck");
        if let Some(skid) = object.motion.physics.crash_skid.as_mut() {
            skid.velocity = next.into();
            skid.struck.extend(hits.iter().map(|(victim, _)| victim.0));
        }
        object.set_physical_velocity(Vec3::new(next.x, object.physical_velocity().y, next.y));
        self.apply_crash_hits(id, hits, effects)
    }
}

/// Velocity one breakup piece leaves with, units per second:
/// `(forward, sideways, up)`. Piece `n` of a fixed golden-ratio fan, so the
/// spread is even and repeatable; light pieces ride closer to the wreck's
/// own speed, heavy ones lag and hop less.
pub(crate) fn breakup_launch(n: u32, mass: f32, speed: f32) -> Vec3 {
    let phase = (n as f32 * 0.618_034).fract();
    let light = (1.1 - 0.05 * mass.max(0.)).clamp(0.55, 1.05);
    let forward = speed * light * (0.8 + 0.35 * phase);
    let sideways = speed * 0.55 * (phase * 2. - 1.);
    let up = (18. + 0.25 * speed) * light * (0.7 + 0.6 * (1. - phase));
    Vec3::new(forward, sideways, up)
}

/// Presentation furrow for a sliding wreck: the ground segment it ploughed
/// on the completed tick, host `(from, to)` in x/z.
pub(crate) fn furrow_segment(object: &super::Object) -> Option<(Vec2, Vec2)> {
    let skid = object.motion.physics.crash_skid.as_ref().filter(|s| s.is_sliding())?;
    let p: Vec3 = object.get_position();
    let to = Vec2::new(p.x, p.z);
    Some((to - Vec2::from(skid.velocity) / HZ, to))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::physical_consequences::tests::{CENTER, health, spawn, world};
    use generals_sim::world_rules::MotionRules;

    fn skid_through(rules: MotionRules) -> (GameLogic, ObjectId, ObjectId, ObjectId) {
        let mut world = world(rules);
        let wreck = spawn(&mut world, "Copter", Vec3::new(0., 0.5, 0.));
        let soldier = spawn(&mut world, "Rifleman", Vec3::new(30., 0., 0.));
        let far = spawn(&mut world, "Rifleman", Vec3::new(0., 0., 60.));
        {
            let o = world.objects.get_mut(&wreck).unwrap();
            o.set_velocity_per_tick(Vec3::new(4., -1., 0.));
        }
        world.begin_crash_skid(wreck, &[]);
        for _ in 0..40 {
            world.update_owned_partition_with_effects(&mut Default::default()).unwrap();
            world.tick_crash_skid(wreck, &mut Default::default()).unwrap();
            world.integrate_owned_physics_motion_with_effects(&mut Default::default()).unwrap();
            world.timing.frame += 1;
        }
        (world, wreck, soldier, far)
    }

    #[test]
    fn enhanced_wreck_skids_slows_and_crushes_what_it_ploughs_through() {
        let (world, wreck, soldier, far) = skid_through(MotionRules::Enhanced);
        let o = &world.objects[&wreck];
        let skid = o.motion.physics.crash_skid.as_ref().unwrap();
        assert!(!skid.is_sliding(), "friction brings it to rest");
        let travelled = o.get_position().x - CENTER.x;
        assert!(travelled > 40. && travelled < 120., "{travelled}");
        assert!(health(&world, soldier) < 100. || !world.objects[&soldier].is_alive());
        assert_eq!(health(&world, far), 100.);
        assert_eq!(skid.struck.iter().filter(|&&s| s == soldier.0).count(), 1, "struck once");
    }

    #[test]
    fn landing_and_skid_share_one_hit_history_regardless_of_impact_order() {
        let mut w = world(MotionRules::Enhanced);
        let wreck = spawn(&mut w, "Copter", Vec3::ZERO);
        let a = spawn(&mut w, "Tank", Vec3::X * 4.);
        let b = spawn(&mut w, "Tank", Vec3::X * 5.);
        w.objects.get_mut(&wreck).unwrap().set_velocity_per_tick(Vec3::X);
        let before = (health(&w, a), health(&w, b));
        w.begin_crash_skid(wreck, &[b, a, b]);
        w.update_owned_partition_with_effects(&mut Default::default()).unwrap();
        w.tick_crash_skid(wreck, &mut Default::default()).unwrap();
        let skid = w.objects[&wreck].motion.physics.crash_skid.as_ref().unwrap();
        assert_eq!(skid.struck, [a.0, b.0].into());
        assert_eq!((health(&w, a), health(&w, b)), before);
    }

    #[test]
    fn a_crowded_touchdown_never_crushes_the_same_body_twice() {
        let mut w = world(MotionRules::Enhanced);
        let wreck = spawn(&mut w, "Copter", Vec3::ZERO);
        let tanks: Vec<_> = (0..40).map(|_| spawn(&mut w, "Tank", Vec3::X * 4.)).collect();
        w.objects.get_mut(&wreck).unwrap().set_velocity_per_tick(Vec3::X);
        assert!(w.land_crashing_aircraft(wreck, &mut Default::default()).unwrap());
        let after: Vec<_> = tanks.iter().map(|&id| health(&w, id)).collect();
        assert!(after.iter().all(|&health| health > 0. && health < 400.));
        w.tick_crash_skid(wreck, &mut Default::default()).unwrap();
        for (&id, before) in tanks.iter().zip(after) {
            assert_eq!(health(&w, id), before);
        }
        let wreck = w.objects.get_mut(&wreck).unwrap();
        wreck.set_physical_velocity(Vec3::ZERO);
        let id = wreck.id;
        w.tick_crash_skid(id, &mut Default::default()).unwrap();
        assert!(!w.objects[&id].motion.physics.crash_skid.as_ref().unwrap().is_sliding());
    }

    #[test]
    fn a_locomotor_hands_its_speed_to_the_skid_once() {
        let mut w = world(MotionRules::Enhanced);
        let id = spawn(&mut w, "Copter", Vec3::ZERO);
        let o = w.objects.get_mut(&id).unwrap();
        o.active_body_ledger.health.current = 0.;
        o.motion.locomotor.horizontal_stepped_frame = Some(0);
        o.set_physical_velocity(Vec3::X * 60.);
        w.begin_crash_skid(id, &[]);
        let o = &w.objects[&id];
        assert_eq!(o.movement.velocity.x, 60.);
        assert_eq!(o.physical_velocity().x, 60.);
        assert_eq!(o.motion_destination(1).x, CENTER.x + 2.);
    }

    #[test]
    fn skid_uses_its_own_support_material() {
        use crate::game_logic::ground_surface::GroundSurface;
        use generals_sim::material::Material;
        use generals_sim::pathfinding::PathfindLayerEnum::{Ground, Bridge1};
        let remaining = |ground: Material, layer| {
            let mut world = world(MotionRules::Enhanced);
            world.battle.environment.ground_surface = Some(GroundSurface::new(
                32,
                0,
                vec![ground as u8; 32 * 32].into(),
            ));
            let id = spawn(&mut world, "Copter", Vec3::ZERO);
            let actor = world.objects.get_mut(&id).unwrap();
            actor.motion.pathfind_layer = layer as u8;
            actor.set_velocity_per_tick(Vec3::X * 3.);
            world.begin_crash_skid(id, &[]);
            world.tick_crash_skid(id, &mut Default::default()).unwrap();
            world.objects[&id].movement.velocity.x
        };
        assert!(remaining(Material::Snow, Ground) > remaining(Material::Sand, Ground));
        assert_eq!(remaining(Material::Snow, Bridge1), remaining(Material::Sand, Bridge1));
    }

    fn breakup(rules: MotionRules) -> (GameLogic, Vec<ObjectId>) {
        let mut world = world(rules);
        let wreck = spawn(&mut world, "Copter", Vec3::new(0., 0.5, 0.));
        let pieces: Vec<_> = (0..4).map(|i| spawn(&mut world, "Tank", Vec3::new(0., 1., i as f32))).collect();
        for p in &pieces {
            let o = world.objects.get_mut(p).unwrap();
            o.identity.template_name = "GenericDebris".into();
            o.motion.physics.physics_mass = 6.;
        }
        world.objects.get_mut(&wreck).unwrap().set_velocity_per_tick(Vec3::new(0., -1., 5.));
        world.begin_crash_skid(wreck, &[]);
        let mut thrown = pieces.clone();
        thrown.push(wreck);
        world.fling_crash_breakup(wreck, &thrown);
        (world, pieces)
    }

    #[test]
    fn enhanced_breakup_flings_authored_pieces_along_the_slide_with_a_spread() {
        let (world, pieces) = breakup(MotionRules::Enhanced);
        let accel: Vec<Vec3> = pieces.iter().map(|p| world.objects[p].motion.physics.pending_velocity_change).collect();
        for a in &accel {
            assert!(a.z > 2.5 * HZ && a.y > 0., "forward along the slide and a hop: {a}");
        }
        let (lo, hi) = accel.iter().fold((f32::MAX, f32::MIN), |(lo, hi), a| (lo.min(a.x), hi.max(a.x)));
        assert!(lo < -0.5 * HZ && hi > 0.5 * HZ, "the pieces fan out to both sides: {lo}..{hi}");
        // Deterministic: the same crash throws the same pieces the same way.
        let (again, more) = breakup(MotionRules::Enhanced);
        let repeat: Vec<Vec3> = more.iter().map(|p| again.objects[p].motion.physics.pending_velocity_change).collect();
        assert_eq!(accel, repeat);
        // A piece the authored disposition already carried forward is only topped up.
        assert!(breakup_launch(0, 1., 120.).x > breakup_launch(0, 12., 120.).x, "light pieces fly further");
    }

    #[test]
    fn classic_breakup_leaves_the_authored_pieces_alone() {
        let (world, pieces) = breakup(MotionRules::Classic);
        for p in &pieces {
            assert_eq!(world.objects[p].motion.physics.pending_velocity_change, Vec3::ZERO);
        }
    }

    #[test]
    fn classic_wreck_never_skids() {
        let (world, wreck, soldier, _) = skid_through(MotionRules::Classic);
        assert!(world.objects[&wreck].motion.physics.crash_skid.is_none());
        assert_eq!(health(&world, soldier), 100.);
    }

    #[test]
    fn restoring_an_aircraft_replaces_or_clears_its_skid() {
        use crate::game_logic::object::ObjectBehaviorRecords;
        let mut world = world(MotionRules::Enhanced);
        let wreck = spawn(&mut world, "Copter", Vec3::ZERO);
        let skid = CrashSkid {
            velocity: [60., 30.], impact_frame: 7, impact_speed: 66., spin: -1., struck: [3].into(),
            impact_at: [1., 2., 3.], impact_heading: [1., 0.],
        };
        let mut object = world.objects[&wreck].clone();
        object.motion.physics.crash_skid = Some(Box::new(skid));
        let encode = |o: &crate::game_logic::Object| generals_save::encode(&ObjectBehaviorRecords::capture(o).unwrap()).unwrap();
        let mut fresh = world.objects[&wreck].clone();
        for source in [&object, &world.objects[&wreck]] {
            let restored: ObjectBehaviorRecords = generals_save::decode(&encode(source)).unwrap();
            restored.apply(&mut fresh).unwrap();
            assert_eq!(fresh.motion.physics.crash_skid, source.motion.physics.crash_skid);
        }
    }

    #[test]
    fn tumble_decays_to_a_resting_slew() {
        let skid = CrashSkid { impact_speed: 120., spin: 1., ..Default::default() };
        assert_eq!(skid.tumble(0.), (0., 0., 0.));
        let (yaw, pitch, roll) = skid.tumble(300.);
        assert!(yaw > 1. && pitch.abs() < 1e-3 && roll.abs() < 1e-3);
        let (later, _, _) = skid.tumble(600.);
        assert!((later - yaw).abs() < 1e-3);
        let snapshot = serde_json::to_string(&skid).unwrap();
        assert_eq!(serde_json::from_str::<CrashSkid>(&snapshot).unwrap(), skid);
    }
}
