//! Enhanced aircraft attitude owner. No C++ counterpart: Classic draws keep
//! the retail `Drawable::calcPhysicsXformHoverOrWings` spring untouched.
//!
//! Each aircraft advances once per logic tick from the frozen logic
//! velocity and heading, so the pose is identical at every display rate.
//! Draws between ticks blend the two latest poses by the same fraction the
//! root interpolation uses. Rotor craft also read the shared airflow field:
//! another rotor overhead buffets them with its downwash.

use super::physics_visual_host::FrozenHostPhysicsObject;
use crate::game_logic::{GameMode, ObjectId};
use crate::presentation_frame::PresentationFrame;
use game_client::physics_visual::flight_attitude::{FlightAttitude, FlightBody, FlightObservation};
use game_client::physics_visual::{
    PhysicsVisualAppearance, PhysicsVisualXform, glam_yup_physics_visual_local,
};
use generals_sim::time::LOGIC_FRAME_TIMESTEP;
use glam::{Mat4, Vec2, Vec3};
use std::collections::HashMap;

/// The Enhanced body for an admitted draw, or `None` for the retail path.
pub(crate) fn enhanced_flight_body(
    frame: &PresentationFrame,
    object: &FrozenHostPhysicsObject,
) -> Option<FlightBody> {
    if !frame.host_physics_visuals.enhanced
        || frame.game_mode == GameMode::Shell
        || !object.facts.aircraft
    {
        return None;
    }
    match object.facts.appearance {
        PhysicsVisualAppearance::Hover => Some(FlightBody::Rotor),
        PhysicsVisualAppearance::Wings => Some(FlightBody::Jet),
        _ => None,
    }
}

#[derive(Debug)]
struct Track {
    epoch: u64,
    generation: u64,
    body: FlightBody,
    tick: u32,
    attitude: FlightAttitude,
    modulators: Vec2,
    previous: PhysicsVisualXform,
    current: PhysicsVisualXform,
}

#[derive(Debug, Default)]
pub(crate) struct FlightAttitudeOwner {
    tracks: HashMap<ObjectId, Track>,
    /// Rotor discs of the latest tick: `(epoch, tick, sources)`.
    wash: Option<(u64, u32, Vec<(ObjectId, [f32; 4])>)>,
}

impl FlightAttitudeOwner {
    pub(crate) fn retain(&mut self, keep: impl Fn(&ObjectId) -> bool) {
        self.tracks.retain(|id, _| keep(id));
    }

    /// Local attitude matrix (host Y-up) for one admitted draw.
    pub(crate) fn pose(
        &mut self,
        frame: &PresentationFrame,
        id: ObjectId,
        object: &FrozenHostPhysicsObject,
        body: FlightBody,
        display_alpha: f32,
    ) -> Mat4 {
        let epoch = frame.host_physics_visuals.world_epoch;
        let tick = frame.frame.0;
        let continuing = match self.tracks.get(&id).filter(|t| {
            t.epoch == epoch && t.generation == object.generation && t.body == body
        }) {
            Some(t) if t.tick == tick => None,
            Some(t) if t.tick.checked_add(1) == Some(tick) => Some(true),
            _ => Some(false),
        };
        if let Some(continuing) = continuing {
            let observation = self.observe(frame, id, object, body);
            let params = object.facts.params;
            if !continuing {
                self.tracks.insert(
                    id,
                    Track {
                        epoch,
                        generation: object.generation,
                        body,
                        tick,
                        attitude: FlightAttitude::default(),
                        modulators: Vec2::ZERO,
                        previous: PhysicsVisualXform::default(),
                        current: PhysicsVisualXform::default(),
                    },
                );
            }
            let track = self.tracks.get_mut(&id).expect("track inserted above");
            let dt = if continuing { LOGIC_FRAME_TIMESTEP } else { 0.0 };
            let (pitch, roll) = track.attitude.advance(body, observation, dt);
            // Authored rudder/elevator hunting, once per logic tick as the
            // original 30 Hz engine loop drew it.
            track.modulators += Vec2::new(params.rudder_correction_rate, params.elevator_correction_rate);
            let xform = match object.facts.crash_tumble {
                // A skidding wreck slews and rocks on the ground instead.
                Some([yaw, pitch, roll]) => PhysicsVisualXform {
                    total_pitch: pitch,
                    total_roll: roll,
                    total_yaw: yaw,
                    total_z: 0.0,
                },
                None => PhysicsVisualXform {
                    total_pitch: pitch + params.elevator_correction_degree * track.modulators.y.cos(),
                    total_roll: roll,
                    total_yaw: params.rudder_correction_degree * track.modulators.x.sin(),
                    total_z: 0.0,
                },
            };
            track.previous = if continuing { track.current } else { xform };
            track.current = xform;
            track.tick = tick;
        }
        let track = &self.tracks[&id];
        let a = if display_alpha.is_finite() { display_alpha.clamp(0.0, 1.0) } else { 1.0 };
        let mix = |p: f32, c: f32| p + (c - p) * a;
        let (p, c) = (track.previous, track.current);
        glam_yup_physics_visual_local(PhysicsVisualXform {
            total_pitch: mix(p.total_pitch, c.total_pitch),
            total_roll: mix(p.total_roll, c.total_roll),
            total_yaw: mix(p.total_yaw, c.total_yaw),
            total_z: 0.0,
        })
    }

    fn observe(
        &mut self,
        frame: &PresentationFrame,
        id: ObjectId,
        object: &FrozenHostPhysicsObject,
        body: FlightBody,
    ) -> FlightObservation {
        let b = &object.facts.body;
        // Body vectors are per logic frame (Z-up).
        let velocity = Vec3::new(b.vel_x, b.vel_y, b.vel_z) / LOGIC_FRAME_TIMESTEP;
        let (wash, wash_push) = if body == FlightBody::Rotor {
            self.wash_at(frame, id, Vec3::new(b.pos_x, b.pos_z, b.pos_y))
        } else {
            (0.0, Vec2::ZERO)
        };
        FlightObservation {
            velocity,
            heading: b.dir_y.atan2(b.dir_x),
            wash,
            wash_push,
            grounded: !b.significantly_above_terrain,
        }
    }

    /// Downwash from every other visible rotor disc above `host` (Y-up),
    /// using the same disc profile the terrain and particle receivers read.
    fn wash_at(&mut self, frame: &PresentationFrame, id: ObjectId, host: Vec3) -> (f32, Vec2) {
        let key = (frame.host_physics_visuals.world_epoch, frame.frame.0);
        if self.wash.as_ref().map(|w| (w.0, w.1)) != Some(key) {
            self.wash = Some((key.0, key.1, frame.surface_sources().collect()));
        }
        let sources = &self.wash.as_ref().expect("wash sources cached").2;
        wash_from_sources(sources, id, host)
    }
}

pub(super) fn wash_from_sources(
    sources: &[(ObjectId, [f32; 4])],
    id: ObjectId,
    host: Vec3,
) -> (f32, Vec2) {
    let mut wash = 0.0;
    let mut push = Vec2::ZERO;
    for &(other, [x, altitude, z, radius]) in sources {
        let gap = altitude - host.y;
        if other == id || radius <= 0.0 || gap <= 0.0 {
            continue;
        }
        let offset = (Vec2::new(host.x, host.z) - Vec2::new(x, z)) / radius;
        let (outward, strength) = generals_sim::airflow::rotor(offset, gap, radius);
        wash += strength;
        push += outward;
    }
    (f32::min(wash, 1.0), push)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{GameLogic, LocomotorAppearance, Team};
    use generals_sim::world_rules::MotionRules;

    fn world(rules: MotionRules) -> (GameLogic, ObjectId) {
        let mut world = GameLogic::new();
        crate::fixture_content::admit_fixture_objects(
            &mut world,
            &[crate::fixture_content::FixtureObject::new("AmericaVehicleComanche")
                .kind_of("AIRCRAFT")
                .health(100.0)],
        );
        world.start_new_game(GameMode::Skirmish).unwrap();
        world.motion_rules = rules;
        let id = world
            .create_object("AmericaVehicleComanche", Team::USA, Vec3::new(100.0, 80.0, 100.0))
            .unwrap();
        let heli = world.host_object_mut(id).unwrap();
        heli.loco_appearance = LocomotorAppearance::Hover;
        heli.ground_height = 0.0;
        (world, id)
    }

    /// Draw `ticks` frames, accelerating forward (host +X) each tick, at
    /// `draws` displays per tick. Returns the final hull up axis.
    fn fly(rules: MotionRules, ticks: u32, draws: u32) -> (Vec3, Option<game_client::drawable::LocoInfo>) {
        let (mut world, id) = world(rules);
        let generation = world.host_object(id).unwrap().visual_object_generation;
        let mut loco = None;
        let mut random = Default::default();
        let mut pose = Mat4::IDENTITY;
        for tick in 0..ticks {
            {
                let heli = world.host_object_mut(id).unwrap();
                heli.movement.velocity = Vec3::new(4.0 * tick as f32, 0.0, 0.0);
            }
            let frame = PresentationFrame::try_build_from_logic(&mut world, 1).unwrap();
            for draw in 0..draws {
                let alpha = (draw + 1) as f32 / draws as f32;
                if let Some(p) = world.host_physics_visuals.advance_native_draw(
                    &frame, id, generation, &mut loco, &mut random, alpha,
                ) {
                    pose = p;
                }
            }
            world.frame += 1;
        }
        (pose.transform_vector3(Vec3::Y), loco)
    }

    #[test]
    fn enhanced_rotor_noses_down_identically_at_any_display_rate() {
        let (up30, loco) = fly(MotionRules::Enhanced, 20, 1);
        let (up144, _) = fly(MotionRules::Enhanced, 20, 5);
        assert!(loco.is_none(), "Enhanced never advances the retail spring");
        assert!((up30 - up144).length() < 1e-5, "{up30} vs {up144}");
        // Accelerating toward +X tilts the rotor disc (hull up) forward.
        assert!(up30.x > 0.02, "{up30}");
    }

    #[test]
    fn classic_rotor_keeps_the_retail_spring() {
        let (_, loco) = fly(MotionRules::Classic, 5, 1);
        assert!(loco.is_some(), "Classic advances the retail Drawable spring");
    }

    #[test]
    fn enhanced_skidding_wreck_slews_on_the_ground() {
        use crate::game_logic::crash_skid::CrashSkid;
        let (mut world, id) = world(MotionRules::Enhanced);
        let generation = world.host_object(id).unwrap().visual_object_generation;
        world.host_object_mut(id).unwrap().crash_skid =
            Some(CrashSkid { velocity: [3., 0.], impact_speed: 4., spin: 1., ..Default::default() });
        let mut loco = None;
        let mut random = Default::default();
        let mut pose = Mat4::IDENTITY;
        for _ in 0..30 {
            let frame = PresentationFrame::try_build_from_logic(&mut world, 1).unwrap();
            pose = world
                .host_physics_visuals
                .advance_native_draw(&frame, id, generation, &mut loco, &mut random, 1.0)
                .unwrap();
            world.frame += 1;
        }
        let nose = pose.transform_vector3(Vec3::X);
        assert!(nose.x < 0.95, "the wreck slewed: {nose}");
    }

    #[test]
    fn enhanced_jets_take_the_wing_attitude_and_classic_keeps_retail() {
        use game_client::physics_visual::PhysicsVisualAppearance as A;
        for (rules, expected) in [(MotionRules::Enhanced, Some(FlightBody::Jet)), (MotionRules::Classic, None)] {
            let (mut world, id) = world(rules);
            world.host_object_mut(id).unwrap().loco_appearance = LocomotorAppearance::Wings;
            let frame = PresentationFrame::try_build_from_logic(&mut world, 1).unwrap();
            let object = &frame.host_physics_visuals.objects[&id];
            assert_eq!(object.facts.appearance, A::Wings);
            assert_eq!(enhanced_flight_body(&frame, object), expected);
        }
    }

    #[test]
    fn rotor_wash_only_reaches_craft_below_the_disc() {
        let me = ObjectId(1);
        let other = ObjectId(2);
        let disc = [0.0, 60.0, 0.0, 40.0];
        let (below, _) = wash_from_sources(&[(other, disc)], me, Vec3::new(5.0, 40.0, 0.0));
        let (above, _) = wash_from_sources(&[(other, disc)], me, Vec3::new(5.0, 70.0, 0.0));
        let (own, _) = wash_from_sources(&[(me, disc)], me, Vec3::new(5.0, 40.0, 0.0));
        let (outside, _) = wash_from_sources(&[(other, disc)], me, Vec3::new(80.0, 40.0, 0.0));
        assert!(below > 0.1, "{below}");
        assert_eq!((above, own, outside), (0.0, 0.0, 0.0));
    }
}
