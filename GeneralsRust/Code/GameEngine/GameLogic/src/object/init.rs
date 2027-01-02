//! Object init / team-switch / difficulty helpers (C++ Object.cpp).
//!
//! `init_object` stays the single post-ctor hook; extra C++ sequence lives
//! here so `object_lifecycle.rs` only dispatches.


use super::*;

impl Object {

    /// C++ `TheInGameUI->objectChangedTeam`.
    pub(super) fn notify_team_switch_side_effects(
        &mut self,
        old_player_id: Option<i32>,
        new_player_id: Option<i32>,
    ) {
        let old_index = old_player_id.unwrap_or(-1);
        let new_index = new_player_id.unwrap_or(-1);
        if old_index != new_index {
            crate::helpers::TheInGameUI::object_changed_team(self.owning_world_services().as_deref(), self.id, old_index, new_index);
        }
    }
}
