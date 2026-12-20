//! Command System Module.

pub mod ai_manager;
pub mod command;
#[path = "command_processor_impl/mod.rs"]
pub mod command_processor;
pub mod command_queue;
pub mod formation;
pub mod rts_command;
pub mod selection;
pub mod unit_command_queue;

pub use command::{
    Command, CommandArgumentDataType, CommandArgumentType, CommandType, CommandValidation,
    CommandValidator, DefaultCommandValidator, MAX_COMMAND_ARGUMENTS, command_builder,
};
pub use rts_command::{
    CursorMode, ModifierKeys, ObjectCapabilities, PlayerResources, ResourceCost, RtsCommand,
    RtsCommandCategory, RtsCommandContext, RtsCommandFactory, RtsCommandValidator,
};
pub use command_queue::{
    CommandExecutionState, CommandPriority, CommandQueue, CommandQueueManager,
    MAX_COMMANDS_PER_FRAME, MAX_COMMANDS_PER_PLAYER, PlayerCommandQueue, PlayerCommandQueueStats,
    QueuedCommand, get_command_queue_manager,
};
pub use command_processor::{AIManager, GameObject, ObjectManager, PlayerManager};
pub use selection::{
    ControlGroup, MAX_CONTROL_GROUPS, MAX_SELECTION_SIZE, ObjectInfo, ObjectKind, ObjectLookup,
    PlayerSelection, SelectedObject, SelectionCriteria, SelectionInfo, SelectionManager,
    SelectionType, get_selection_manager,
};
pub use formation::{
    Formation, FormationManager, FormationMovementOrder, FormationObjectLookup, FormationPosition,
    FormationSettings, FormationState, FormationTemplate, FormationType,
};

use std::sync::Arc;

/// Initialize the command system at game startup.
pub fn initialize_command_system(max_players: i32) -> Result<(), String> {
    {
        let queue_manager = get_command_queue_manager();
        let mut manager = queue_manager
            .lock()
            .map_err(|_| "Failed to lock command queue manager")?;
        for player_id in 0..max_players {
            if let Err(e) = manager.initialize_player(player_id) {
                let message = e.to_string();
                if message.contains("already initialized") {
                    continue;
                }
                return Err(format!("Failed to initialize player {}: {}", player_id, message));
            }
        }
    }

    {
        let selection_manager = get_selection_manager();
        let mut manager = selection_manager
            .write()
            .map_err(|_| "Failed to lock selection manager")?;
        let services = crate::system::engine_stores::active_services();
        manager.set_object_lookup(Arc::new(selection::ExactWorldObjectLookup::new(
            Arc::clone(services.object_registry()),
            Arc::clone(services.players()),
            services.team_factory().clone(),
        )));
        for player_id in 0..max_players {
            manager.initialize_player(player_id);
        }
    }

    Ok(())
}

/// Update the command system each frame.
pub fn update_command_system(
    current_frame: u32,
    formations: &mut FormationManager,
) -> Result<(), String> {
    {
        let selection_manager = get_selection_manager();
        let mut manager = selection_manager
            .write()
            .map_err(|_| "Failed to lock selection manager")?;
        manager.update(current_frame);
    }
    formations.update(current_frame);
    Ok(())
}

/// Convenience functions for common command operations.
pub mod commands {
    use super::*;
    use crate::common::{Coord3D, Int, ObjectID};

    pub fn move_objects_to_position(
        objects: Vec<ObjectID>,
        position: Coord3D,
        player_id: Int,
        current_frame: u32,
    ) -> Result<(), String> {
        let command = command_builder::create_move_to_position(objects, position, player_id);
        let queued_command = QueuedCommand::new(command, CommandPriority::Normal, current_frame);
        let queue_manager = get_command_queue_manager();
        let mut manager = queue_manager
            .lock()
            .map_err(|_| "Failed to lock command queue manager")?;
        manager
            .queue_player_command(player_id, queued_command)
            .map_err(|e| e.to_string())
    }

    pub fn attack_object(
        attackers: Vec<ObjectID>,
        target: ObjectID,
        player_id: Int,
        current_frame: u32,
    ) -> Result<(), String> {
        let command = command_builder::create_attack_object(attackers, target, player_id);
        let queued_command = QueuedCommand::new(command, CommandPriority::High, current_frame);
        let queue_manager = get_command_queue_manager();
        let mut manager = queue_manager
            .lock()
            .map_err(|_| "Failed to lock command queue manager")?;
        manager
            .queue_player_command(player_id, queued_command)
            .map_err(|e| e.to_string())
    }

    pub fn select_objects(
        objects: Vec<ObjectID>,
        player_id: Int,
        selection_type: SelectionType,
    ) -> Result<(), String> {
        let selection_manager = get_selection_manager();
        let mut manager = selection_manager
            .write()
            .map_err(|_| "Failed to lock selection manager")?;
        if let Some(player_selection) = manager.get_player_selection(player_id) {
            player_selection.select_objects(objects, selection_type);
            Ok(())
        } else {
            Err(format!("Player {} not initialized", player_id))
        }
    }

    pub fn create_formation(
        objects: Vec<ObjectID>,
        formation_type: &str,
        player_id: Int,
        formations: &mut FormationManager,
    ) -> Result<Option<u32>, String> {
        Ok(formations.create_formation(formation_type, objects, player_id))
    }
}
