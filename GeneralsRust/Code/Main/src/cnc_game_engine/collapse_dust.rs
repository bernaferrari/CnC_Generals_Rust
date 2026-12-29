//! Enhanced collapse dust: remember each structure from the logic frame it
//! starts to sink, so its dust cloud keeps billowing and settling after the
//! rubble is gone. Presentation-only state owned by this engine instance;
//! never saved and never read by the simulation.
#![cfg(feature = "game_client")]
use crate::game_logic::{GameLogic, ObjectId};
use crate::presentation_frame::PresentationFrame;
use game_client::effects::particle_renderer::{CollapseDust, COLLAPSE_DUST_SECONDS};
use glam::Vec2;

/// Logic frames a collapse cloud lasts.
const COLLAPSE_FRAMES: u32 = COLLAPSE_DUST_SECONDS as u32 * generals_sim::time::LOGIC_HZ;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Cloud {
    id: ObjectId,
    /// Z-up ground point.
    center: Vec2,
    ground: f32,
    radius: f32,
    start: u32,
    /// StructureCollapseUpdate building height: the depth at which every
    /// floor has been crushed into the ground plane.
    height: f32,
    /// Monotonic sink depth latch. Completion resets the presentation
    /// translation to zero, so the deepest observed sink is kept: floor
    /// bands vent and crush by depth, never by cloud age, and a mid-collapse
    /// save/load resumes the same progression.
    depth: f32,
    /// Ground direction of the broken side (zero when it falls straight).
    opening: Vec2,
}

#[derive(Clone, Default)]
pub(crate) struct CollapseDustTracker {
    clouds: Vec<Cloud>,
    last_frame: Option<u32>,
}

impl CollapseDustTracker {
    /// Record structures sinking in this presented frame. Classic records
    /// nothing; a restart or older save forgets every cloud.
    pub(crate) fn observe(&mut self, frame: &PresentationFrame, world: &GameLogic) {
        let now = frame.frame.0;
        if !world.rules.motion_rules.enhanced() || self.last_frame.is_some_and(|last| now < last) {
            self.clouds.clear();
        }
        self.last_frame = Some(now);
        if !world.rules.motion_rules.enhanced() {
            return;
        }
        self.clouds.retain(|c| now.wrapping_sub(c.start) < COLLAPSE_FRAMES);
        for o in &frame.objects {
            let Some(obj) = world.objects.get(&o.id) else { continue };
            let sink = -obj.presentation_collapse_height_offset();
            if let Some(cloud) = self.clouds.iter_mut().find(|c| c.id == o.id) {
                cloud.depth = cloud.depth.max(sink);
                continue;
            }
            if !(sink > 0.) {
                continue;
            }
            let p = obj.get_position();
            let collapse = obj.display.collapse.structure_collapse_data.as_ref();
            let height = collapse.map(|d| d.building_height).unwrap_or(0.);
            let opening = collapse.and_then(|d| d.fall_dir)
                .or_else(|| obj.broken_side())
                .map_or(Vec2::ZERO, Vec2::from);
            self.clouds.push(Cloud {
                id: o.id,
                center: Vec2::new(p.x, p.z),
                ground: p.y,
                radius: obj.geometry_info().bounding_circle_radius().max(8.),
                start: now,
                height,
                depth: sink,
                opening,
            });
        }
    }

    /// Clouds still settling at `now`, for the Enhanced particle path.
    pub(crate) fn sources(&self, now: u32) -> Vec<CollapseDust> {
        self.clouds
            .iter()
            .filter(|c| now.wrapping_sub(c.start) < COLLAPSE_FRAMES)
            .map(|c| CollapseDust {
                center: c.center,
                ground: c.ground,
                radius: c.radius,
                age: now.wrapping_sub(c.start) as f32 * generals_sim::time::LOGIC_FRAME_TIMESTEP,
                seed: c.id.0,
                height: c.height,
                depth: c.depth,
                opening: c.opening,
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{KindOf, Object, Team, ThingTemplate};
    use generals_sim::world_rules::MotionRules;

    fn sinking_world(rules: MotionRules) -> (GameLogic, PresentationFrame) {
        let mut t = ThingTemplate::new("Barracks");
        t.add_kind_of(KindOf::Structure);
        t.destruction.authored_structure_collapse = true;
        t.geometry.geometry_info.authored = true;
        t.geometry.geometry_info.geom_type = crate::game_logic::HostGeometryType::Box;
        t.geometry.geometry_info.height = 20.0;
        let mut b = Object::new(t, ObjectId(5), Team::USA);
        b.active_body_ledger.health.current = 100.;
        b.set_position(glam::Vec3::new(64., 0., 64.));
        let rng = game_engine::common::random_value::SessionRandom::default();
        assert!(b.begin_structure_collapse(1, &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()), &rng));
        for f in 1..200 {
            if b.presentation_collapse_height_offset() < -1. || b.tick_structure_collapse(f, &rng) {
                break;
            }
        }
        assert!(b.presentation_collapse_height_offset() < 0., "the witness must be sinking");
        let mut world = GameLogic::new();
        world.rules.motion_rules = rules;
        world.add_object(b);
        let mut frame = PresentationFrame::try_build_from_logic(&mut world, 1).unwrap();
        frame.frame.0 = 1;
        (world, frame)
    }

    #[test]
    fn enhanced_collapse_leaves_a_cloud_that_settles_and_classic_leaves_none() {
        let (world, frame) = sinking_world(MotionRules::Enhanced);
        let mut dust = CollapseDustTracker::default();
        dust.observe(&frame, &world);
        let cloud = dust.sources(31);
        assert_eq!(cloud.len(), 1);
        assert!((cloud[0].age - 1.).abs() < 1e-4 && cloud[0].center == Vec2::splat(64.));
        assert!(cloud[0].height > 0. && cloud[0].depth > 0., "venting tracks the sink");
        assert!(dust.sources(1 + COLLAPSE_FRAMES).is_empty(), "the dust settles");

        let (world, frame) = sinking_world(MotionRules::Classic);
        let mut classic = CollapseDustTracker::default();
        classic.observe(&frame, &world);
        assert!(classic.sources(31).is_empty());
    }
}
