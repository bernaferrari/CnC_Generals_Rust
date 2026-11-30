//! Selection info helpers for UI/context command decisions.

use crate::core::subsystems::InGameUISubsystem;
use game_engine::common::ini::ini_game_data::get_global_data;
use gamelogic::commands::selection::{
    SelectionContextOptions, SelectionInfo, get_selection_manager,
};
use generals_game_domain::primitives::ObjectID;
use glam::Vec3 as Coord3D;

fn selection_port(ui: &InGameUISubsystem) -> Option<gamelogic::helpers::ClientSelectionPort> {
    ui.logic_world()
        .map(gamelogic::helpers::ClientVisualHandle::new)
        .map(|handle| handle.selection_port())
}

fn build_context_options(ui: &InGameUISubsystem) -> SelectionContextOptions {
    let use_alternate_mouse = get_global_data()
        .map(|data| data.read().use_alternate_mouse)
        .unwrap_or(false);
    SelectionContextOptions {
        force_attack_mode: ui.is_in_force_attack_mode(),
        force_move_mode: ui.is_in_force_move_to_mode(),
        use_alternate_mouse,
        prefer_selection_mode: ui.is_in_prefer_selection_mode(),
    }
}

/// Fetch selection info for the local player in the receiving UI's bound world.
pub fn get_selection_info(
    ui: &InGameUISubsystem,
    player_id: i32,
) -> Option<SelectionInfo> {
    if player_id < 0 {
        return None;
    }
    selection_port(ui)?.selection_info(player_id)
}

/// Fetch selection info through the process-active manager.
///
/// This explicit ownerless entry point exists only for compatibility harnesses
/// that have no receiving UI/world to bind. Production UI code must call
/// [`get_selection_info`] with its subsystem so the receiving world wins.
pub fn get_selection_info_ownerless(player_id: i32) -> Option<SelectionInfo> {
    if player_id < 0 {
        return None;
    }
    let manager = get_selection_manager();
    let manager = manager.read().ok()?;
    let selection = manager.get_player_selection_ref(player_id)?;
    Some(selection.get_selection_info())
}

/// Compute selection info for a new selection set in the receiving UI's bound world.
pub fn get_selection_info_for_new_selection(
    ui: &InGameUISubsystem,
    player_id: i32,
    newly_selected: &[ObjectID],
) -> Option<SelectionInfo> {
    if player_id < 0 {
        return None;
    }
    selection_port(ui)?.selection_info_for_new_selection(player_id, newly_selected)
}

/// Compute selection info through the process-active manager.
///
/// This explicit ownerless entry point exists only for compatibility harnesses
/// that have no receiving UI/world to bind. Production UI code must call
/// [`get_selection_info_for_new_selection`] with its subsystem.
pub fn get_selection_info_for_new_selection_ownerless(
    player_id: i32,
    newly_selected: &[ObjectID],
) -> Option<SelectionInfo> {
    if player_id < 0 {
        return None;
    }
    let manager = get_selection_manager();
    let manager = manager.read().ok()?;
    let selection = manager.get_player_selection_ref(player_id)?;
    Some(selection.get_selection_info_for_new_selection(newly_selected))
}

/// Decide whether a context command should fire instead of selection change.
pub fn context_command_for_new_selection<E>(
    ui: &InGameUISubsystem,
    newly_selected: &[ObjectID],
    selection_is_point: bool,
    evaluate_context_command: E,
) -> bool
where
    E: Fn(ObjectID, Coord3D) -> bool,
{
    let player_id = ui.local_player_id();
    if player_id < 0 {
        return false;
    }
    let options = build_context_options(ui);
    if let Some(port) = selection_port(ui) {
        return port
            .context_command_for_new_selection(
                player_id,
                newly_selected,
                selection_is_point,
                options,
                evaluate_context_command,
            )
            .unwrap_or(false);
    }

    // Ownerless compatibility harness: preserve the legacy active-world lookup.
    let manager = get_selection_manager();
    let manager = match manager.read() {
        Ok(manager) => manager,
        Err(_) => return false,
    };
    let Some(selection) = manager.get_player_selection_ref(player_id) else {
        return false;
    };
    selection.context_command_for_new_selection(
        newly_selected,
        selection_is_point,
        options,
        evaluate_context_command,
    )
}
