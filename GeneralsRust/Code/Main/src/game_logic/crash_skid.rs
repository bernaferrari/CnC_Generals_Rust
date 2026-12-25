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
use glam::{Vec2, Vec3};

/// Slowest horizontal touchdown (units per logic frame) that starts a skid.
pub(crate) const SKID_MIN_SPEED: f32 = 0.5;
/// Fastest skid a wreck keeps (units per logic frame).
const SKID_MAX_SPEED: f32 = 8.;
/// Speed a ploughing wreck loses per logic frame.
const SKID_FRICTION: f32 = 0.11;
/// Bodies one skid remembers having struck.
const SKID_STRUCK_LIMIT: usize = 32;

#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct CrashSkid {
    /// Remaining ground velocity, host (x, z), units per logic frame.
    pub velocity: [f32; 2],
    /// Logic frame of ground contact.
    pub impact_frame: u32,
    /// Horizontal speed at contact, units per logic frame.
    pub impact_speed: f32,
    /// +1 or -1: which way the wreck slews (from slip against the nose).
    pub spin: f32,
    /// Raw ids already crushed by this skid.
    #[serde(default)]
    pub struck: Vec<u32>,
    /// Host position of ground contact (older saves: zero, unknown).
    #[serde(default)]
    pub impact_at: [f32; 3],
    /// Ground direction of travel at contact, unit (x, z). Older saves: zero.
    #[serde(default)]
    pub impact_heading: [f32; 2],
}

impl CrashSkid {
    pub fn is_sliding(&self) -> bool {
        Vec2::from(self.velocity).length_squared() > 0.
    }

    /// Render-only tumble `(yaw, pitch, roll)` in radians `frames` after
    /// contact: a slew that decays to rest and a rocking roll and pitch.
    /// A closed form, so every display rate and a restored game agree.
    #[must_use]
    pub fn tumble(&self, frames: f32) -> (f32, f32, f32) {
        let t = frames.max(0.) / 30.;
        let speed = self.impact_speed * 30.;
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
    /// Enhanced: called on the logic frame a crashing aircraft touches down.
    /// `struck` are the bodies the landing itself already crushed.
    pub(crate) fn begin_crash_skid(&mut self, id: ObjectId, struck: &[ObjectId]) {
        if !self.motion_rules.enhanced() {
            return;
        }
        let Some(object) = self.objects.get_mut(&id) else { return };
        // A dead body's ground velocity is per logic frame (see
        // `Object::wreck_velocity`).
        let v = object.movement.velocity;
        let ground = Vec2::new(v.x, v.z).clamp_length_max(SKID_MAX_SPEED);
        let speed = ground.length();
        if !(speed >= SKID_MIN_SPEED) {
            return;
        }
        let nose = object.unit_direction_vector_2d();
        let slip = nose.perp_dot(ground / speed);
        object.crash_skid = Some(Box::new(CrashSkid {
            velocity: ground.into(),
            impact_frame: self.frame,
            impact_speed: speed,
            spin: if slip < 0. { -1. } else { 1. },
            struck: struck.iter().take(SKID_STRUCK_LIMIT).map(|o| o.0).collect(),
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
        if !self.motion_rules.enhanced() || pieces.is_empty() {
            return;
        }
        let Some(skid) = self.objects.get(&id).and_then(|o| o.crash_skid.as_ref()) else {
            return;
        };
        if skid.impact_frame != self.frame {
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
            if *piece == id || object.template_name != "GenericDebris" {
                continue;
            }
            let launch = breakup_launch(n, object.physics_get_mass(), speed);
            n += 1;
            // Only top up what the authored disposition has not already
            // carried forward (INHERIT_VELOCITY pieces keep their own share).
            let mass = object.physics_get_mass();
            let pending = object.physics_accel;
            let forward = (launch.x - Vec2::new(pending.x, pending.z).dot(along)).max(0.);
            let kick = along * forward + side * launch.y;
            let lift = (launch.z - pending.y).max(0.);
            object.apply_physics_force(Vec3::new(kick.x, lift, kick.y) * mass, self.frame);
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
        if !self.motion_rules.enhanced() {
            return Ok(());
        }
        let Some(object) = self.objects.get(&id) else { return Ok(()) };
        let Some(skid) = object.crash_skid.as_ref().filter(|s| s.is_sliding()) else {
            return Ok(());
        };
        let velocity = Vec2::from(skid.velocity);
        let speed = velocity.length();
        let at = object.get_position();
        let struck = &skid.struck;
        let hits = self.crash_strikes(id, at, speed * 30., |other| !struck.contains(&other.0));
        let drag = object.slide_drag_on(self.ground_surface.as_ref(), object.body_material());
        let next = velocity * (1. - SKID_FRICTION * drag / speed).max(0.);
        let object = self.objects.get_mut(&id).expect("skidding wreck");
        if let Some(skid) = object.crash_skid.as_mut() {
            skid.velocity = next.into();
            for (victim, _) in &hits {
                if skid.struck.len() < SKID_STRUCK_LIMIT {
                    skid.struck.push(victim.0);
                }
            }
        }
        object.movement.velocity.x = next.x;
        object.movement.velocity.z = next.y;
        object.invalidate_velocity_magnitude();
        self.apply_crash_hits(id, hits, effects)
    }
}

/// Velocity one breakup piece leaves with, units per logic frame:
/// `(forward, sideways, up)`. Piece `n` of a fixed golden-ratio fan, so the
/// spread is even and repeatable; light pieces ride closer to the wreck's
/// own speed, heavy ones lag and hop less.
pub(crate) fn breakup_launch(n: u32, mass: f32, speed: f32) -> Vec3 {
    let phase = (n as f32 * 0.618_034).fract();
    let light = (1.1 - 0.05 * mass.max(0.)).clamp(0.55, 1.05);
    let forward = speed * light * (0.8 + 0.35 * phase);
    let sideways = speed * 0.55 * (phase * 2. - 1.);
    let up = (0.6 + 0.25 * speed) * light * (0.7 + 0.6 * (1. - phase));
    Vec3::new(forward, sideways, up)
}

/// Presentation furrow for a sliding wreck: the ground segment it ploughed
/// on the completed tick, host `(from, to)` in x/z.
pub(crate) fn furrow_segment(object: &super::Object) -> Option<(Vec2, Vec2)> {
    let skid = object.crash_skid.as_ref().filter(|s| s.is_sliding())?;
    let p: Vec3 = object.get_position();
    let to = Vec2::new(p.x, p.z);
    Some((to - Vec2::from(skid.velocity), to))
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
            o.movement.velocity = Vec3::new(4., -1., 0.);
        }
        world.begin_crash_skid(wreck, &[]);
        for _ in 0..40 {
            world.update_owned_partition_with_effects(&mut Default::default()).unwrap();
            world.tick_crash_skid(wreck, &mut Default::default()).unwrap();
            // Stand in for physics: advance the wreck by its ground velocity.
            let frame = world.frame;
            let (o, partition) = world.host_object_and_partition_mut(wreck).unwrap();
            let v = o.movement.velocity;
            let p = o.get_position() + Vec3::new(v.x, 0., v.z);
            o.set_position_with_partition_owner(p, frame, &mut Default::default(), partition);
            world.frame += 1;
        }
        (world, wreck, soldier, far)
    }

    #[test]
    fn enhanced_wreck_skids_slows_and_crushes_what_it_ploughs_through() {
        let (world, wreck, soldier, far) = skid_through(MotionRules::Enhanced);
        let o = &world.objects[&wreck];
        let skid = o.crash_skid.as_ref().unwrap();
        assert!(!skid.is_sliding(), "friction brings it to rest");
        let travelled = o.get_position().x - CENTER.x;
        assert!(travelled > 40. && travelled < 120., "{travelled}");
        assert!(health(&world, soldier) < 100. || !world.objects[&soldier].is_alive());
        assert_eq!(health(&world, far), 100.);
        assert_eq!(skid.struck.iter().filter(|&&s| s == soldier.0).count(), 1, "struck once");
    }

    #[test]
    fn skid_uses_its_own_support_material() {
        use crate::game_logic::ground_surface::GroundSurface;
        use generals_sim::material::Material;
        use generals_sim::pathfinding::PathfindLayerEnum::{Ground, Bridge1};
        let remaining = |ground: Material, layer| {
            let mut world = world(MotionRules::Enhanced);
            world.ground_surface = Some(GroundSurface::new(
                32,
                0,
                vec![ground as u8; 32 * 32].into(),
            ));
            let id = spawn(&mut world, "Copter", Vec3::ZERO);
            let actor = world.objects.get_mut(&id).unwrap();
            actor.pathfind_layer = layer as u8;
            actor.movement.velocity = Vec3::X * 3.;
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
            o.template_name = "GenericDebris".into();
            o.physics_mass = 6.;
        }
        world.objects.get_mut(&wreck).unwrap().movement.velocity = Vec3::new(0., -1., 5.);
        world.begin_crash_skid(wreck, &[]);
        let mut thrown = pieces.clone();
        thrown.push(wreck);
        world.fling_crash_breakup(wreck, &thrown);
        (world, pieces)
    }

    #[test]
    fn enhanced_breakup_flings_authored_pieces_along_the_slide_with_a_spread() {
        let (world, pieces) = breakup(MotionRules::Enhanced);
        let accel: Vec<Vec3> = pieces.iter().map(|p| world.objects[p].physics_accel).collect();
        for a in &accel {
            assert!(a.z > 2.5 && a.y > 0., "forward along the slide and a hop: {a}");
        }
        let (lo, hi) = accel.iter().fold((f32::MAX, f32::MIN), |(lo, hi), a| (lo.min(a.x), hi.max(a.x)));
        assert!(lo < -0.5 && hi > 0.5, "the pieces fan out to both sides: {lo}..{hi}");
        // Deterministic: the same crash throws the same pieces the same way.
        let (again, more) = breakup(MotionRules::Enhanced);
        let repeat: Vec<Vec3> = more.iter().map(|p| again.objects[p].physics_accel).collect();
        assert_eq!(accel, repeat);
        // A piece the authored disposition already carried forward is only topped up.
        assert!(breakup_launch(0, 1., 4.).x > breakup_launch(0, 12., 4.).x, "light pieces fly further");
    }

    #[test]
    fn classic_breakup_leaves_the_authored_pieces_alone() {
        let (world, pieces) = breakup(MotionRules::Classic);
        for p in &pieces {
            assert_eq!(world.objects[p].physics_accel, Vec3::ZERO);
        }
    }

    #[test]
    fn classic_wreck_never_skids() {
        let (world, wreck, soldier, _) = skid_through(MotionRules::Classic);
        assert!(world.objects[&wreck].crash_skid.is_none());
        assert_eq!(health(&world, soldier), 100.);
    }

    #[test]
    fn a_skid_is_saved_with_the_object_and_older_saves_have_none() {
        use crate::game_logic::object::ObjectBehaviorRecords;
        let mut world = world(MotionRules::Enhanced);
        let wreck = spawn(&mut world, "Copter", Vec3::ZERO);
        let skid = CrashSkid {
            velocity: [2., 1.], impact_frame: 7, impact_speed: 2.2, spin: -1., struck: vec![3],
            impact_at: [1., 2., 3.], impact_heading: [1., 0.],
        };
        let mut object = world.objects[&wreck].clone();
        object.crash_skid = Some(Box::new(skid.clone()));
        let json = serde_json::to_value(ObjectBehaviorRecords::capture(&object).unwrap()).unwrap();
        let mut fresh = world.objects[&wreck].clone();
        serde_json::from_value::<ObjectBehaviorRecords>(json.clone()).unwrap().apply(&mut fresh).unwrap();
        assert_eq!(fresh.crash_skid, Some(skid).map(Box::new));
        let mut old = json;
        old.as_object_mut().unwrap().remove("crash_skid");
        let mut fresh = world.objects[&wreck].clone();
        serde_json::from_value::<ObjectBehaviorRecords>(old).unwrap().apply(&mut fresh).unwrap();
        assert_eq!(fresh.crash_skid, None);
    }

    #[test]
    fn tumble_decays_to_a_resting_slew() {
        let skid = CrashSkid { impact_speed: 4., spin: 1., ..Default::default() };
        assert_eq!(skid.tumble(0.), (0., 0., 0.));
        let (yaw, pitch, roll) = skid.tumble(300.);
        assert!(yaw > 1. && pitch.abs() < 1e-3 && roll.abs() < 1e-3);
        let (later, _, _) = skid.tumble(600.);
        assert!((later - yaw).abs() < 1e-3);
        let snapshot = serde_json::to_string(&skid).unwrap();
        assert_eq!(serde_json::from_str::<CrashSkid>(&snapshot).unwrap(), skid);
    }
}
