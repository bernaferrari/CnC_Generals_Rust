use crate::commands::command::{Command, CommandType, command_builder};
use crate::commands::command_queue::{CommandPriority, QueuedCommand, get_command_queue_manager};
use crate::commands::selection::get_selection_manager;
use crate::common::{AsciiString, Int, NameKeyGenerator, ObjectID};
use crate::helpers::TheGameLogic;
use game_engine::common::rts::ActionManager as RtsActionManager;
use game_engine::common::rts::action_manager::{
    ActionExecutor, ActionType, Coord3D as ActionCoord3D,
};
use std::sync::{Arc, RwLock};

pub struct GameLogicActionExecutor;

impl GameLogicActionExecutor {
    pub fn install(manager: &mut RtsActionManager) {
        manager.set_action_executor(Arc::new(Self));
    }

    fn get_selection(player_id: Int) -> Vec<ObjectID> {
        let selection_manager = get_selection_manager();
        let Ok(manager) = selection_manager.read() else {
            return Vec::new();
        };
        manager
            .get_player_selection_ref(player_id)
            .map(|selection| selection.get_selected_objects())
            .unwrap_or_default()
    }

    fn queue_command(player_id: Int, command: Command) -> bool {
        let current_frame = TheGameLogic::get_frame();
        let queued = QueuedCommand::new(command, CommandPriority::Normal, current_frame);
        let queue_manager = get_command_queue_manager();
        let Ok(mut manager) = queue_manager.lock() else {
            log::warn!("ActionExecutor: unable to lock command queue");
            return false;
        };
        match manager.queue_player_command(player_id, queued) {
            Ok(()) => true,
            Err(err) => {
                log::warn!("ActionExecutor: queue failed: {}", err);
                false
            }
        }
    }

    fn to_coord3d(pos: ActionCoord3D) -> crate::common::Coord3D {
        crate::common::Coord3D::new(pos.x, pos.y, pos.z)
    }
}

impl ActionExecutor for GameLogicActionExecutor {
    fn execute(&self, player_index: u32, action: ActionType, _options: u32) -> bool {
        let player_id = player_index as Int;
        let selected = Self::get_selection(player_id);

        match action {
            ActionType::Move { target_pos } => {
                if selected.is_empty() {
                    return false;
                }
                let command = command_builder::create_move_to_position(
                    selected,
                    Self::to_coord3d(target_pos),
                    player_id,
                );
                Self::queue_command(player_id, command)
            }
            ActionType::Attack { target_id } => {
                if selected.is_empty() {
                    return false;
                }
                let command = command_builder::create_attack_object(selected, target_id, player_id);
                Self::queue_command(player_id, command)
            }
            ActionType::AttackMove { target_pos } => {
                if selected.is_empty() {
                    return false;
                }
                let mut command = Command::new(CommandType::DoAttackMoveTo);
                command.set_player_index(player_id);
                command.append_location_argument(Self::to_coord3d(target_pos));
                for object_id in &selected {
                    command.append_object_id_argument(*object_id);
                }
                Self::queue_command(player_id, command)
            }
            ActionType::Guard {
                target_pos,
                target_id,
            } => {
                if selected.is_empty() {
                    return false;
                }
                let mut command = if target_id.is_some() {
                    Command::new(CommandType::DoGuardObject)
                } else if target_pos.is_some() {
                    Command::new(CommandType::DoGuardPosition)
                } else {
                    return false;
                };
                command.set_player_index(player_id);
                if let Some(pos) = target_pos {
                    command.append_location_argument(Self::to_coord3d(pos));
                }
                if let Some(id) = target_id {
                    command.append_object_id_argument(id);
                }
                for object_id in &selected {
                    command.append_object_id_argument(*object_id);
                }
                Self::queue_command(player_id, command)
            }
            ActionType::Stop => {
                if selected.is_empty() {
                    return false;
                }
                let command = command_builder::create_stop_command(selected, player_id);
                Self::queue_command(player_id, command)
            }
            ActionType::Repair { target_id } => {
                if selected.is_empty() {
                    return false;
                }
                let mut command = Command::new(CommandType::DoRepair);
                command.set_player_index(player_id);
                command.append_object_id_argument(target_id);
                for object_id in &selected {
                    command.append_object_id_argument(*object_id);
                }
                Self::queue_command(player_id, command)
            }
            ActionType::Enter { container_id } => {
                if selected.is_empty() {
                    return false;
                }
                let mut command = Command::new(CommandType::Enter);
                command.set_player_index(player_id);
                command.append_object_id_argument(container_id);
                for object_id in &selected {
                    command.append_object_id_argument(*object_id);
                }
                Self::queue_command(player_id, command)
            }
            ActionType::Garrison { building_id } => {
                if selected.is_empty() {
                    return false;
                }
                let mut command = Command::new(CommandType::Enter);
                command.set_player_index(player_id);
                command.append_object_id_argument(building_id);
                for object_id in &selected {
                    command.append_object_id_argument(*object_id);
                }
                Self::queue_command(player_id, command)
            }
            ActionType::TransferSupplies { target_id } => {
                if selected.is_empty() {
                    return false;
                }
                let mut command = Command::new(CommandType::Dock);
                command.set_player_index(player_id);
                command.append_object_id_argument(target_id);
                for object_id in &selected {
                    command.append_object_id_argument(*object_id);
                }
                Self::queue_command(player_id, command)
            }
            ActionType::Build {
                building_type,
                position,
            } => {
                if selected.is_empty() {
                    return false;
                }
                let Some(template_name) = NameKeyGenerator::key_to_name(building_type) else {
                    log::warn!(
                        "ActionExecutor: unknown building template key {}",
                        building_type
                    );
                    return false;
                };
                let builder_id = selected[0];
                let mut command = Command::new(CommandType::DozerConstruct);
                command.set_player_index(player_id);
                command.append_object_id_argument(builder_id);
                command.append_location_argument(Self::to_coord3d(position));
                command.append_ascii_string_argument(AsciiString::from(template_name.as_str()));
                Self::queue_command(player_id, command)
            }
            ActionType::SpecialPower {
                power_type,
                target_pos,
                target_id,
            } => {
                use crate::common::INVALID_OBJECT_ID;
                use crate::object_creation_list::nuggets::INVALID_ANGLE;

                let options = 0;
                let source_id = INVALID_OBJECT_ID;
                let mut command = if target_pos.is_some() {
                    Command::new(CommandType::DoSpecialPowerAtLocation)
                } else if target_id.is_some() {
                    Command::new(CommandType::DoSpecialPowerAtObject)
                } else {
                    Command::new(CommandType::DoSpecialPower)
                };
                command.set_player_index(player_id);
                command.append_integer_argument(power_type as i32);
                if let Some(pos) = target_pos {
                    command.append_location_argument(Self::to_coord3d(pos));
                    command.append_real_argument(INVALID_ANGLE);
                    command.append_object_id_argument(INVALID_OBJECT_ID);
                    command.append_integer_argument(options);
                    command.append_object_id_argument(source_id);
                }
                if let Some(target) = target_id {
                    command.append_object_id_argument(target);
                    command.append_integer_argument(options);
                    command.append_object_id_argument(source_id);
                }
                if target_pos.is_none() && target_id.is_none() {
                    command.append_integer_argument(options);
                    command.append_object_id_argument(source_id);
                }
                Self::queue_command(player_id, command)
            }
        }
    }
}

pub fn get_rts_action_manager() -> Arc<RwLock<RtsActionManager>> {
    Arc::clone(crate::system::engine_stores::active_services().rts_actions())
}
