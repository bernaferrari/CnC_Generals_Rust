//! A killed object can leave the render list in the same tick as its death
//! event. Keep one shared frame of poses so a death still has a position.
use crate::wire::WireDestruction;
use generals_main::game_logic::KindOf;
use generals_main::presentation_frame::{
    FrameObjects, PresentationEvent, PresentationFrame, RenderableObject,
};
use glam::{Vec2, Vec3};

// Mirrors Main gunnery::SMOULDER. The age of a retained ruin never restarts.
const SMOULDER_TICKS: u32 = 1100;

pub fn is_tree(o: &RenderableObject) -> bool {
    o.kind_of.contains(&KindOf::Shrubbery)
}

fn topple_direction(o: &RenderableObject) -> Option<[f32; 2]> {
    if o.motion.collapse.lean_radians.abs() < 0.0001 && o.motion.collapse.ash == 0. {
        return None;
    }
    Vec2::new(o.motion.collapse.dir_x, o.motion.collapse.dir_y)
        .try_normalize()
        .map(|d| d.to_array())
}

#[derive(Default)]
pub struct DestructionHistory {
    revision: u64,
    tick: u32,
    previous: FrameObjects,
    recent: Vec<WireDestruction>,
}

impl DestructionHistory {
    pub fn observe(
        &mut self,
        revision: u64,
        frame: &PresentationFrame,
        seen: &impl Fn(Vec3) -> bool,
    ) -> Vec<WireDestruction> {
        let now = frame.frame.0;
        if self.revision != revision || now < self.tick {
            *self = Self::default();
        }
        self.revision = revision;
        self.tick = now;
        self.recent.retain(|d| now - d.frame < SMOULDER_TICKS);

        // Neither fog transitions nor the sale/removal of scenery are impacts.
        // A dying actor can also stay registered while the rubble is visible.
        let killed = frame.events.iter().filter_map(|event| match event {
            PresentationEvent::ObjectDestroyed { id, .. }
            | PresentationEvent::DamageApplied {
                target: id,
                destroyed: true,
                ..
            } => Some(*id),
            _ => None,
        });
        let dead = frame.objects.iter().filter(|o| o.destroyed).map(|o| o.id);
        for id in killed.chain(dead) {
            let Some(o) = self.previous.by_id(id) else {
                continue;
            };
            let tree = is_tree(o);
            if o.destroyed
                || (!tree && !o.is_structure && !o.is_unit)
                || o.occupants.contained_by.is_some()
                || o.construction.sold
                || o.drawable_hidden
                || o.stealth.effectively_stealthed
                || o.stealth.disguised
                || o.visual.opacity.explicit_opacity <= 0.
                || (!frame.fow_shell_bypass && o.vision.fow_visibility.visibility_alpha <= 0.)
                || !seen(o.position)
                || self.recent.iter().any(|d| d.id == id.0)
            {
                continue;
            }
            let last = frame.objects.by_id(id);
            if last.is_some_and(|v| v.construction.sold || !seen(v.position)) {
                continue;
            }
            self.recent.push(WireDestruction {
                id: id.0,
                object_type: crate::session::object_type_label(o.commands.object_type),
                team_color: o.visual.team_color,
                frame: now,
                position: o.position.to_array(),
                orientation: o.orientation.is_finite().then_some(o.orientation),
                mesh_scale: o.visual.mesh_scale.is_finite().then_some(o.visual.mesh_scale),
                template_name: o.template_name.clone(),
                model_key: o.visual.model_key.clone().unwrap_or_default(),
                is_structure: o.is_structure,
                is_tree: tree,
                radius: o.bounds.selection_radius,
                height: o.bounds.max_height_above_position,
                direction: last
                    .and_then(topple_direction)
                    .or_else(|| topple_direction(o)),
                death_type: last
                    .filter(|v| !v.damage.death_type_name.is_empty())
                    .map(|v| v.damage.death_type_name.clone()),
            });
        }
        self.previous = frame.objects.clone();
        self.recent
            .iter()
            .filter(|d| seen(d.position.into()))
            .cloned()
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use generals_main::parallel_harness::{HeadlessSkirmish, SharedSkirmishAssets};

    #[test]
    fn a_confirmed_loss_keeps_its_previous_pose_across_missing_frames() {
        std::thread::Builder::new()
            .stack_size(64 * 1024 * 1024)
            .spawn(|| {
                let assets = SharedSkirmishAssets::load_retail().unwrap();
                let mut sim = HeadlessSkirmish::start(&assets, 42).unwrap();
                let mut frame = sim.build_presentation_frame(0).unwrap();
                frame.fow_shell_bypass = true;
                let mut history = DestructionHistory::default();
                assert!(history.observe(1, &frame, &|_| true).is_empty());
                let o = frame
                    .objects
                    .iter()
                    .find(|o| o.is_structure && !o.destroyed && !o.drawable_hidden && !o.construction.sold)
                    .unwrap()
                    .clone();
                frame.objects.retain(|v| v.id != o.id);
                frame.frame.0 += 1;
                frame.events = vec![
                    PresentationEvent::ObjectDestroyed {
                        id: o.id,
                        team: o.team,
                    },
                    PresentationEvent::DamageApplied {
                        target: o.id,
                        source: None,
                        amount: o.health_current,
                        destroyed: true,
                    },
                ];
                let deaths = history.observe(1, &frame, &|_| true);
                assert_eq!(deaths.len(), 1);
                assert_eq!(deaths[0].id, o.id.0);
                assert_eq!(deaths[0].position, o.position.to_array());
                assert_eq!(deaths[0].orientation, Some(o.orientation));
                assert_eq!(deaths[0].mesh_scale, Some(o.visual.mesh_scale));
                assert_eq!(deaths[0].height, o.bounds.max_height_above_position);
                assert!(deaths[0].direction.is_none());
                frame.frame.0 += 12;
                assert!(history.observe(1, &frame, &|_| false).is_empty());
                assert_eq!(
                    history.observe(1, &frame, &|_| true)[0].frame,
                    deaths[0].frame
                );
                assert!(history.observe(2, &frame, &|_| true).is_empty());
            })
            .unwrap()
            .join()
            .unwrap();
    }
}
