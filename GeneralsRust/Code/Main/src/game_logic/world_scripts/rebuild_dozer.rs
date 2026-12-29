//! Host scripts `impl GameLogic` — `rebuild_dozer`.
//! Child of `world_scripts` (itself a child of `game_logic.rs`).
//! capture / sell / dozer / rebuild holes / sole benefactor
//!
//! Submodules under `rebuild_dozer/` own cohesive parts of this domain:
//! - `capture`: unmanned reclaim/recrew, tunnel capture, object capture, and passenger ejection.
//! - `capture_modules`: INI-ordered `Object::onCapture` module dispatch.
//! - `dozer_tasks`: dock geometry/clearance, construction resume, worker supply exit, and bored repair/mine clear.
//! - `rebuild_holes`: GLA rebuild-hole spawn, worker respawn, reconstruction restart, and bomb transfer.
//! - `selling`: structure selling lifecycle, container selling ejection, refunds, and snapshot list.
#![allow(unused_imports, non_snake_case)]
use super::super::*;
use crate::game_logic::world_objects::ObjectCapture;

mod capture;
mod capture_modules;
pub(in crate::game_logic) mod dozer_tasks;
mod rebuild_holes;
mod selling;

impl GameLogic {
    /// Complete the immediate exit after the container's removal callbacks.
    /// Return false only if moving the rider invalidated its original identity.
    /// Capture skips that rider while selling counts every requested exit.
    fn finish_passenger_ejection(
        &mut self,
        uid: ObjectId,
        i: usize,
        pos: glam::Vec3,
        tree_move_frame: u32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        use generals_game_domain::math::PortableMath as _;

        if let Some(unit) = self.objects.get_mut(&uid) {
            let angle = (uid.0 as f32 + i as f32 * 1.11) * 0.7;
            let offset = glam::Vec3::new(angle.p_cos(), 0.0, angle.p_sin()) * 10.0;
            unit.stop_moving(&mut crate::game_logic::ObjectAudio::queue(
                &mut self.queued_audio_events,
            ));
            if !self.set_owned_object_position_with_effects(
                uid,
                pos + offset,
                tree_move_frame,
                effects,
            ) {
                return false;
            }
            let unit = self
                .objects
                .get_mut(&uid)
                .expect("position callback preserves this birth");
            unit.clear_target(&mut crate::game_logic::ObjectAudio::queue(
                &mut self.queued_audio_events,
            ));
            let containment_actor_id = unit.id;
            Self::set_owned_containment_in_parts(
                &mut self.objects,
                &mut self.partition_manager,
                &mut self.roster.ai_groups,
                &mut self.pathfinding_system,
                containment_actor_id,
                None,
                true,
            );
            let unit = self
                .objects
                .get_mut(&containment_actor_id)
                .expect("containment operation preserves this birth");
            unit.set_ai_state(
                AIState::Idle,
                self.timing.frame,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
            );
            unit.set_status_moving(false);
            unit.set_status_attacking(false);
        }
        true
    }
}
