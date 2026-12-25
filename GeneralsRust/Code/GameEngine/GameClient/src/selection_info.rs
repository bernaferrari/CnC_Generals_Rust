//! Selection info helpers for UI/context command decisions.

use crate::core::subsystems::InGameUISubsystem;
use game_engine::common::ini::ini_game_data::get_global_data;
use gamelogic::commands::selection::{SelectionInfo, get_selection_manager};
use generals_game_domain::primitives::ObjectID;
use glam::Vec3 as Coord3D;

fn selection_port(ui: &InGameUISubsystem) -> Option<gamelogic::helpers::ClientSelectionPort> {
    ui.logic_world()
        .map(gamelogic::helpers::ClientVisualHandle::new)
        .map(|handle| handle.selection_port())
}

