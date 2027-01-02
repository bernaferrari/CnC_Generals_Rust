//! Object::onCapture / defect / initial-capture-bonus C++ parity hooks.
//!
//! Child of `object` so private `Object` fields remain visible.


use super::*;

impl Object {
    /// C++ `newOwner->getScoreKeeper()->addObjectCaptured(this)`.
    pub(super) fn on_capture_award_score(&self, new_owner: &Option<Arc<RwLock<Player>>>) {
        if let Some(new_owner_arc) = new_owner
            && let Ok(mut owner_guard) = new_owner_arc.write() {
                owner_guard
                    .get_score_keeper_mut()
                    .add_object_captured_obj(self);
            }
    }

    /// C++ skirmish AI that captures a faction structure sells it immediately.
    pub(super) fn on_capture_sell_ai_faction_building(
        &self,
        owners_differ: bool,
        new_owner: &Option<Arc<RwLock<Player>>>,
    ) {
        if !owners_differ {
            return;
        }
        let Some(new_owner_arc) = new_owner else {
            return;
        };
        let is_skirmish = new_owner_arc
            .read()
            .ok()
            .map(|g| g.is_skirmish_ai_player())
            .unwrap_or(false);
        if !is_skirmish || !self.is_faction_structure() {
            return;
        }
        if let Some(mut assistant) =
            game_engine::common::system::build_assistant::get_build_assistant()
        {
            let object = game_engine::common::system::build_assistant::Object {
                id: self.get_id(),
                position: game_engine::common::system::build_assistant::Coord3D {
                    x: self.get_position().x,
                    y: self.get_position().y,
                    z: self.get_position().z,
                },
                orientation: self.get_orientation(),
                command_set: None,
            };
            assistant.sell_object(&object, crate::helpers::TheGameLogic::get_frame());
        }
    }

}
