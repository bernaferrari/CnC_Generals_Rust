//! Enhanced crash breakup: remember each wreck from the logic frame it
//! strikes the ground at speed, so its sparks, flakes and clods finish
//! their arcs even when the authored final blow-up removes the hull first.
//! Presentation-only state owned by this engine instance; never saved and
//! never read by the simulation (the saved `CrashSkid` carries the impact).
#![cfg(feature = "game_client")]
use crate::game_logic::{GameLogic, ObjectId};
use crate::presentation_frame::PresentationFrame;
use game_client::effects::particle_renderer::{CrashBreakup, CRASH_BREAKUP_SECONDS};
use glam::{Vec2, Vec3};

/// Logic frames a breakup stays visible.
const BREAKUP_FRAMES: u32 =
    (CRASH_BREAKUP_SECONDS * generals_sim::time::LOGIC_HZ as f32) as u32 + 1;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Impact {
    id: ObjectId,
    start: u32,
    breakup: CrashBreakup,
}

#[derive(Clone, Default)]
pub(crate) struct CrashBreakupTracker {
    impacts: Vec<Impact>,
    last_frame: Option<u32>,
}

impl CrashBreakupTracker {
    /// Record wrecks that struck the ground within the breakup's lifetime.
    /// Classic records nothing; a restart or rewind forgets every impact.
    pub(crate) fn observe(&mut self, frame: &PresentationFrame, world: &GameLogic) {
        let now = frame.frame.0;
        if !world.rules.motion_rules.enhanced() || self.last_frame.is_some_and(|last| now < last) {
            self.impacts.clear();
        }
        self.last_frame = Some(now);
        if !world.rules.motion_rules.enhanced() {
            return;
        }
        self.impacts.retain(|i| now.wrapping_sub(i.start) < BREAKUP_FRAMES);
        for o in &frame.objects {
            let Some(obj) = world.objects.get(&o.id) else { continue };
            let Some(skid) = obj.motion.physics.crash_skid.as_ref() else { continue };
            let heading = Vec2::from(skid.impact_heading);
            // Saves from before the breakup carry no heading.
            if !heading.is_normalized()
                || now.wrapping_sub(skid.impact_frame) >= BREAKUP_FRAMES
                || self.impacts.iter().any(|i| i.id == o.id && i.start == skid.impact_frame)
            {
                continue;
            }
            let [x, y, z] = skid.impact_at;
            self.impacts.push(Impact {
                id: o.id,
                start: skid.impact_frame,
                breakup: CrashBreakup {
                    at: Vec3::new(x, z, y),
                    heading,
                    speed: skid.impact_speed,
                    age: 0.,
                    seed: o.id.0,
                    material: obj.body_material(),
                    radius: obj.geometry_info().bounding_circle_radius().max(1.),
                },
            });
        }
    }

    /// Breakups still in flight. `lag` is how many logic frames the
    /// presented pose trails the completed tick (interpolated display).
    pub(crate) fn sources(&self, now: u32, lag: f32) -> Vec<CrashBreakup> {
        self.impacts
            .iter()
            .filter(|i| now.wrapping_sub(i.start) < BREAKUP_FRAMES)
            .map(|i| CrashBreakup {
                age: (now.wrapping_sub(i.start) as f32 - lag.clamp(0., 1.)).max(0.)
                    * generals_sim::time::LOGIC_FRAME_TIMESTEP,
                ..i.breakup
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::crash_skid::CrashSkid;
    use crate::game_logic::{Object, Team, ThingTemplate};
    use generals_sim::world_rules::MotionRules;

    fn crashed_world(rules: MotionRules, heading: [f32; 2]) -> (GameLogic, PresentationFrame) {
        let mut wreck = Object::new(ThingTemplate::new("Comanche"), ObjectId(9), Team::USA);
        wreck.set_position(Vec3::new(64., 3., 80.));
        wreck.motion.physics.crash_skid = Some(Box::new(CrashSkid {
            velocity: [120., 0.],
            impact_frame: 10,
            impact_speed: 120.,
            impact_at: [64., 3., 80.],
            impact_heading: heading,
            ..Default::default()
        }));
        let mut world = GameLogic::new();
        world.rules.motion_rules = rules;
        world.add_object(wreck);
        let mut frame = PresentationFrame::try_build_from_logic(&mut world, 1).unwrap();
        frame.frame.0 = 12;
        (world, frame)
    }

    #[test]
    fn enhanced_impact_is_remembered_in_z_up_and_ages_smoothly() {
        let (world, frame) = crashed_world(MotionRules::Enhanced, [1., 0.]);
        let mut breakup = CrashBreakupTracker::default();
        breakup.observe(&frame, &world);
        breakup.observe(&frame, &world);
        let s = breakup.sources(12, 0.);
        assert_eq!(s.len(), 1, "one impact, observed twice");
        assert_eq!(s[0].at, Vec3::new(64., 80., 3.));
        assert_eq!((s[0].heading, s[0].speed), (Vec2::X, 120.));
        assert!((s[0].age - 2. / 30.).abs() < 1e-6);
        // Interpolated display: half a frame behind the completed tick.
        assert!((breakup.sources(12, 0.5)[0].age - 1.5 / 30.).abs() < 1e-6);
        assert!(breakup.sources(10 + BREAKUP_FRAMES, 0.).is_empty(), "the breakup ends");
    }

    #[test]
    fn classic_and_older_saves_show_no_breakup() {
        let (world, frame) = crashed_world(MotionRules::Classic, [1., 0.]);
        let mut breakup = CrashBreakupTracker::default();
        breakup.observe(&frame, &world);
        assert!(breakup.sources(12, 0.).is_empty());
        let (world, frame) = crashed_world(MotionRules::Enhanced, [0., 0.]);
        breakup.observe(&frame, &world);
        assert!(breakup.sources(12, 0.).is_empty());
    }
}
