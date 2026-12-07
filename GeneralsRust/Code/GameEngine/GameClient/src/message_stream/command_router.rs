/*
**  Command & Conquer Generals Zero Hour(tm)
**  Routes processed GameMessages into the GameLogic command system.
*/

use glam::{IVec2, Vec3};
use log::warn;
use thiserror::Error;

use gamelogic::commands::command::Command;
use game_engine::common::message_stream::CommandType;
use gamelogic::commands::command_queue::{
    CommandPriority, QueuedCommand, get_command_queue_manager,
};
use game_engine::common::ascii_string::AsciiString;
use generals_game_domain::primitives::{
    Coord3D as LogicCoord3D, IRegion2D as LogicRegion2D, Int, ObjectID,
};

use super::game_message::{
    Coord3D, GameMessage, GameMessageArgumentType, GameMessageType, IRegion2D,
};

/// Convert messages into crate GameLogic commands and also deliver them to
/// the receiving client's host authority (C++ Recorder.cpp:415 → TheCommandList).
pub fn route_commands_to_gamelogic(
    client: &crate::core::game_client::GameClient,
    messages: Vec<GameMessage>,
    current_frame: u32,
) -> Result<usize, CommandRoutingError> {
    // Replay / CommandList survivors must reach the receiving authority even
    // when the crate queue is unused under AuthorityOnly.
    if !messages.is_empty() {
        if let Some(host) = client.host_command_authority() {
            host(&messages);
        }
    }

    let mut pending = Vec::with_capacity(messages.len());

    for message in messages {
        let message_type = message.get_type().clone();
        // C++ CommandXlat.cpp:5151: MSG_FRAME_TICK is per-frame stream
        // bookkeeping consumed by the translators. It never converts to a
        // GameLogic command and must not warn every logic frame.
        if matches!(message_type, GameMessageType::FrameTick(_)) {
            continue;
        }
        if let Some(command) = convert_game_message(&message) {
            pending.push((command, message_type, message.get_player_index()));
        } else {
            warn!("No GameLogic mapping for message {:?}", message.get_type());
        }
    }

    if pending.is_empty() {
        return Ok(0);
    }

    if let Some(port) = client.command_ingress_port() {
        let count = pending.len();
        let queued = pending
            .into_iter()
            .map(|(command, message_type, player_id)| {
                (
                    player_id,
                    QueuedCommand::new(command, determine_priority(&message_type), current_frame),
                )
            })
            .collect();
        port.queue_player_commands(queued)
            .map_err(|err| CommandRoutingError::QueueError(err.to_string()))?;
        return Ok(count);
    }

    let mut routed = 0;

    // Ownerless compatibility harnesses have no receiving world. Keep the
    // documented active-world fallback for those callers only; production
    // clients enter through the exact port above.
    let queue_manager = get_command_queue_manager();
    let mut manager = queue_manager
        .lock()
        .map_err(|_| CommandRoutingError::QueueLock)?;

    for (command, message_type, player_id) in pending {
        let priority = determine_priority(&message_type);
        let queued = QueuedCommand::new(command, priority, current_frame);
        manager
            .queue_player_command(player_id, queued)
            .map_err(|err| CommandRoutingError::QueueError(err.to_string()))?;
        routed += 1;
    }

    Ok(routed)
}

/// Errors that can occur while routing commands to the legacy command queue.
#[derive(Debug, Error)]
pub enum CommandRoutingError {
    #[error("Command queue lock poisoned")]
    QueueLock,
    #[error("Failed to queue command: {0}")]
    QueueError(String),
}

fn determine_priority(message_type: &GameMessageType) -> CommandPriority {
    use GameMessageType::*;

    match message_type {
        DoStop | DoScatter => CommandPriority::Critical,
        DoAttackObject(_)
        | DoForceAttackObject(_)
        | DoForceAttackGround(_)
        | DoGuardObject(_, _)
        | DoGuardPosition(_, _)
        | DoSpecialPower(_, _, _)
        | DoSpecialPowerAtObject(_, _, _, _)
        | DoSpecialPowerAtLocation(_, _, _, _, _, _)
        | DoWeaponAtLocation(_, _)
        | DoWeaponAtObject(_, _)
        | ConvertToCarbomb(_, _)
        | CaptureBuilding(_, _)
        | DisableVehicleHack(_, _)
        | DisableBuildingHack(_, _)
        | StealCashHack(_, _)
        | SnipeVehicle(_, _) => CommandPriority::High,
        AreaSelection(_)
        | CreateSelectedGroup(_, _)
        | CreateSelectedGroupNoSound(_, _)
        | DestroySelectedGroup(_)
        | RemoveFromSelectedGroup(_)
        | CreateTeamSlot(_)
        | SelectTeamSlot(_)
        | AddTeamSlot(_) => CommandPriority::Low,
        _ => CommandPriority::Normal,
    }
}

fn convert_game_message(message: &GameMessage) -> Option<Command> {
    use GameMessageType::*;

    let player = message.get_player_index();

    match message.get_type() {
        ClearGameData => Some(basic_command(CommandType::ClearGameData, player)),
        NewGame => {
            let mut command = basic_command(CommandType::NewGame, player);
            append_integer_message_arguments(message, &mut command);
            Some(command)
        }
        CreateSelectedGroup(create_new, objects) => {
            let mut command = Command::new(CommandType::CreateSelectedGroup);
            command.set_player_index(player);
            command.append_boolean_argument(*create_new);
            for object_id in objects {
                command.append_object_id_argument(*object_id);
            }
            Some(command)
        }
        CreateSelectedGroupNoSound(create_new, objects) => {
            let mut command = Command::new(CommandType::CreateSelectedGroupNoSound);
            command.set_player_index(player);
            command.append_boolean_argument(*create_new);
            for object_id in objects {
                command.append_object_id_argument(*object_id);
            }
            Some(command)
        }
        DestroySelectedGroup(_team_id) => {
            Some(basic_command(CommandType::DestroySelectedGroup, player))
        }
        RemoveFromSelectedGroup(objects) => {
            let mut command = Command::new(CommandType::RemoveFromSelectedGroup);
            command.set_player_index(player);
            for object_id in objects {
                command.append_object_id_argument(*object_id);
            }
            Some(command)
        }
        Exit(unit) => Some(single_object_command(CommandType::Exit, *unit, player)),
        Evacuate => Some(basic_command(CommandType::Evacuate, player)),
        EvacuateAtLocation(coord) => {
            let mut command = basic_command(CommandType::Evacuate, player);
            command.append_location_argument(to_logic_coord(coord));
            Some(command)
        }
        ExecuteRailedTransport => Some(basic_command(CommandType::ExecuteRailedTransport, player)),
        DoAttackSquad(units) => Some(list_object_command(
            CommandType::DoAttackSquad,
            units,
            player,
        )),
        DoMoveTo(coord) => {
            let mut command = Command::new(CommandType::DoMoveTo);
            command.set_player_index(player);
            command.append_location_argument(to_logic_coord(coord));
            Some(command)
        }
        DoAttackMoveTo(coord) => {
            let mut command = Command::new(CommandType::DoAttackMoveTo);
            command.set_player_index(player);
            command.append_location_argument(to_logic_coord(coord));
            Some(command)
        }
        DoForceMoveTO(coord) => {
            let mut command = Command::new(CommandType::DoForceMoveTo);
            command.set_player_index(player);
            command.append_location_argument(to_logic_coord(coord));
            Some(command)
        }
        AddWaypoint(coord) => {
            let mut command = Command::new(CommandType::AddWaypoint);
            command.set_player_index(player);
            command.append_location_argument(to_logic_coord(coord));
            Some(command)
        }
        DoForceAttackGround(coord) => {
            let mut command = Command::new(CommandType::DoForceAttackGround);
            command.set_player_index(player);
            command.append_location_argument(to_logic_coord(coord));
            Some(command)
        }
        DoAttackObject(target) => {
            // C++ MSG_DO_ATTACK_OBJECT carries only the enemy object id and applies to the
            // currently selected group.
            let mut command = Command::new(CommandType::DoAttackObject);
            command.set_player_index(player);
            command.append_object_id_argument(*target);
            Some(command)
        }
        DoForceAttackObject(target) => {
            // C++ MSG_DO_FORCE_ATTACK_OBJECT carries only the enemy object id and applies to the
            // currently selected group.
            let mut command = Command::new(CommandType::DoForceAttackObject);
            command.set_player_index(player);
            command.append_object_id_argument(*target);
            Some(command)
        }
        DoGuardPosition(coord, guard_mode) => {
            let mut command = Command::new(CommandType::DoGuardPosition);
            command.set_player_index(player);
            command.append_location_argument(to_logic_coord(coord));
            command.append_integer_argument(*guard_mode as Int);
            Some(command)
        }
        DoGuardObject(target, guard_mode) => {
            let mut command = Command::new(CommandType::DoGuardObject);
            command.set_player_index(player);
            command.append_object_id_argument(*target);
            command.append_integer_argument(*guard_mode as Int);
            Some(command)
        }
        SetRallyPoint(object, coord) => {
            let mut command = Command::new(CommandType::SetRallyPoint);
            command.set_player_index(player);
            command.append_object_id_argument(*object);
            command.append_location_argument(to_logic_coord(coord));
            Some(command)
        }
        DoStop => Some(basic_command(CommandType::DoStop, player)),
        DoScatter => Some(basic_command(CommandType::DoScatter, player)),
        MetaBeginPathBuild => Some(basic_command(CommandType::MetaBeginPathBuild, player)),
        MetaEndPathBuild => Some(basic_command(CommandType::MetaEndPathBuild, player)),
        AreaSelection(region) => {
            let mut command = Command::new(CommandType::AreaSelection);
            command.set_player_index(player);
            command.append_pixel_region_argument(to_logic_region(region));
            Some(command)
        }
        CreateTeamSlot(slot) => Some(basic_command(map_team_slot_create(*slot)?, player)),
        SelectTeamSlot(slot) => Some(basic_command(map_team_slot_select(*slot)?, player)),
        AddTeamSlot(slot) => Some(basic_command(map_team_slot_add(*slot)?, player)),
        PlaceBeacon(coord) => {
            let mut command = Command::new(CommandType::PlaceBeacon);
            command.set_player_index(player);
            command.append_location_argument(to_logic_coord(coord));
            Some(command)
        }
        RemoveBeacon(coord) => {
            let mut command = Command::new(CommandType::RemoveBeacon);
            command.set_player_index(player);
            command.append_location_argument(to_logic_coord(coord));
            Some(command)
        }
        SetBeaconText(coord, text) => {
            let mut command = Command::new(CommandType::SetBeaconText);
            command.set_player_index(player);
            command.append_location_argument(to_logic_coord(coord));
            command.append_ascii_string_argument(AsciiString::from(text.as_str()));
            Some(command)
        }
        SetReplayCamera(coord, angle, zoom) => {
            // C++ LookAtXlat.cpp:464-469 records six arguments in fixed order:
            // location, angle, pitch, zoom, cursor integer, mouse pixel. The
            // logic-side dispatch (GameLogicDispatch.cpp:1807-1823) reads all
            // of them, so the conversion must forward the full argument list;
            // the enum payload only carries position/angle/zoom.
            let mut command = Command::new(CommandType::SetReplayCamera);
            command.set_player_index(player);
            command.append_location_argument(to_logic_coord(coord));
            let real_arg = |index: usize, fallback: f32| match message.get_argument(index) {
                Some(GameMessageArgumentType::Real(value)) => *value,
                _ => fallback,
            };
            command.append_real_argument(real_arg(1, *angle));
            command.append_real_argument(real_arg(2, 0.0));
            command.append_real_argument(real_arg(3, *zoom));
            if let Some(GameMessageArgumentType::Integer(cursor)) = message.get_argument(4) {
                command.append_integer_argument(*cursor);
            }
            if let Some(GameMessageArgumentType::Pixel(pixel)) = message.get_argument(5) {
                command.append_pixel_argument(IVec2::new(pixel.x, pixel.y));
            }
            Some(command)
        }
        ClearInGamePopupMessage => {
            Some(basic_command(CommandType::ClearInGamePopupMessage, player))
        }
        DozerConstruct(building_type, coord, angle) => {
            let mut command = Command::new(CommandType::DozerConstruct);
            command.set_player_index(player);
            command.append_integer_argument(*building_type as Int);
            command.append_location_argument(to_logic_coord(coord));
            command.append_real_argument(*angle);
            Some(command)
        }
        DozerConstructLine(building_type, start, end, angle) => {
            let mut command = Command::new(CommandType::DozerConstructLine);
            command.set_player_index(player);
            command.append_integer_argument(*building_type as Int);
            command.append_location_argument(to_logic_coord(start));
            command.append_real_argument(*angle);
            command.append_location_argument(to_logic_coord(end));
            Some(command)
        }
        DozerCancelConstruct(object) => Some(single_object_command(
            CommandType::DozerCancelConstruct,
            *object,
            player,
        )),
        Sell(object) => Some(single_object_command(CommandType::Sell, *object, player)),
        CombatDropAtLocation(coord) => {
            let mut command = Command::new(CommandType::CombatDropAtLocation);
            command.set_player_index(player);
            command.append_location_argument(to_logic_coord(coord));
            Some(command)
        }
        CombatDropAtObject(target) => Some(single_object_command(
            CommandType::CombatDropAtObject,
            *target,
            player,
        )),
        // C++ GameLogicDispatch.cpp: these commands act on the currently selected group and
        // carry only the target object ID.
        GetRepaired(facility) => Some(selection_target_command(
            CommandType::GetRepaired,
            *facility,
            player,
        )),
        GetHealed(facility) => Some(selection_target_command(
            CommandType::GetHealed,
            *facility,
            player,
        )),
        DoRepair(target) => Some(selection_target_command(
            CommandType::DoRepair,
            *target,
            player,
        )),
        ResumeConstruction(building) => Some(selection_target_command(
            CommandType::ResumeConstruction,
            *building,
            player,
        )),
        Enter(_unit, container) => Some(selection_target_command(
            CommandType::Enter,
            *container,
            player,
        )),
        Dock(dock_target) => Some(selection_target_command(
            CommandType::Dock,
            *dock_target,
            player,
        )),
        DoWeapon(weapon_id) => Some(integer_command(
            CommandType::DoWeapon,
            *weapon_id as Int,
            player,
        )),
        DoWeaponAtLocation(weapon_id, coord) => {
            let mut command = Command::new(CommandType::DoWeaponAtLocation);
            command.set_player_index(player);
            command.append_integer_argument(*weapon_id as Int);
            command.append_location_argument(to_logic_coord(coord));
            Some(command)
        }
        DoWeaponAtObject(weapon_id, target) => {
            let mut command = Command::new(CommandType::DoWeaponAtObject);
            command.set_player_index(player);
            command.append_integer_argument(*weapon_id as Int);
            command.append_object_id_argument(*target);
            Some(command)
        }
        DoSpecialPower(power_id, options, source) => {
            let mut command = Command::new(CommandType::DoSpecialPower);
            command.set_player_index(player);
            command.append_integer_argument(*power_id as Int);
            command.append_integer_argument(*options as Int);
            command.append_object_id_argument(*source);
            Some(command)
        }
        DoSpecialPowerAtLocation(power_id, coord, angle, object_in_way, options, source) => {
            let mut command = Command::new(CommandType::DoSpecialPowerAtLocation);
            command.set_player_index(player);
            command.append_integer_argument(*power_id as Int);
            command.append_location_argument(to_logic_coord(coord));
            command.append_real_argument(*angle);
            command.append_object_id_argument(*object_in_way);
            command.append_integer_argument(*options as Int);
            command.append_object_id_argument(*source);
            Some(command)
        }
        DoSpecialPowerAtObject(power_id, target, options, source) => {
            let mut command = Command::new(CommandType::DoSpecialPowerAtObject);
            command.set_player_index(player);
            command.append_integer_argument(*power_id as Int);
            command.append_object_id_argument(*target);
            command.append_integer_argument(*options as Int);
            command.append_object_id_argument(*source);
            Some(command)
        }
        DoSpecialPowerOverrideDestination(coord, power_type, source) => {
            let mut command = Command::new(CommandType::DoSpecialPowerOverrideDestination);
            command.set_player_index(player);
            command.append_location_argument(to_logic_coord(coord));
            command.append_integer_argument(*power_type as Int);
            command.append_object_id_argument(*source);
            Some(command)
        }
        PurchaseScience(id) => Some(integer_command(
            CommandType::PurchaseScience,
            *id as Int,
            player,
        )),
        QueueUpgrade(id) => Some(integer_command(
            CommandType::QueueUpgrade,
            *id as Int,
            player,
        )),
        CancelUpgrade(id) => Some(integer_command(
            CommandType::CancelUpgrade,
            *id as Int,
            player,
        )),
        QueueUnitCreate(template_id, production_id) => {
            let mut command = Command::new(CommandType::QueueUnitCreate);
            command.set_player_index(player);
            command.append_integer_argument(*template_id as Int);
            command.append_integer_argument(*production_id as Int);
            Some(command)
        }
        CancelUnitCreate(id) => Some(integer_command(
            CommandType::CancelUnitCreate,
            *id as Int,
            player,
        )),
        DoSalvage(coord) => {
            let mut command = Command::new(CommandType::DoSalvage);
            command.set_player_index(player);
            command.append_location_argument(to_logic_coord(coord));
            Some(command)
        }
        InternetHack => Some(basic_command(CommandType::InternetHack, player)),
        DoCheer => Some(basic_command(CommandType::DoCheer, player)),
        ToggleOvercharge => Some(basic_command(CommandType::ToggleOvercharge, player)),
        SwitchWeapons(slot) => {
            let mut command = Command::new(CommandType::SwitchWeapons);
            command.set_player_index(player);
            command.append_integer_argument(*slot as i32);
            Some(command)
        }
        ConvertToCarbomb(_, target) => Some(selection_target_command(
            CommandType::ConvertToCarbomb,
            *target,
            player,
        )),
        CaptureBuilding(_, target) => Some(selection_target_command(
            CommandType::CaptureBuilding,
            *target,
            player,
        )),
        DisableVehicleHack(_, target) => Some(selection_target_command(
            CommandType::DisableVehicleHack,
            *target,
            player,
        )),
        StealCashHack(_, target) => Some(selection_target_command(
            CommandType::StealCashHack,
            *target,
            player,
        )),
        DisableBuildingHack(_, target) => Some(selection_target_command(
            CommandType::DisableBuildingHack,
            *target,
            player,
        )),
        SnipeVehicle(_, target) => Some(selection_target_command(
            CommandType::SnipeVehicle,
            *target,
            player,
        )),
        SelfDestruct(target_player) => {
            let mut command = basic_command(CommandType::SelfDestruct, player);
            command.append_integer_argument(*target_player as Int);
            Some(command)
        }
        CreateFormation(units) => {
            let mut command = basic_command(CommandType::CreateFormation, player);
            for unit in units {
                command.append_object_id_argument(*unit);
            }
            Some(command)
        }
        LogicCRC(crc) => {
            let mut command = basic_command(CommandType::LogicCrc, player);
            command.append_integer_argument(*crc as Int);
            Some(command)
        }
        SetMineClearingDetail(detail) => {
            let mut command = basic_command(CommandType::SetMineClearingDetail, player);
            command.append_integer_argument(*detail as Int);
            Some(command)
        }
        EnableRetaliationMode(target_player, enabled) => {
            let mut command = basic_command(CommandType::EnableRetaliationMode, player);
            command.append_integer_argument(*target_player as Int);
            command.append_boolean_argument(*enabled);
            Some(command)
        }
        _ => None,
    }
}

fn basic_command(cmd_type: CommandType, player: Int) -> Command {
    let mut command = Command::new(cmd_type);
    command.set_player_index(player);
    command
}

fn single_object_command(cmd_type: CommandType, object: ObjectID, player: Int) -> Command {
    let mut command = Command::new(cmd_type);
    command.set_player_index(player);
    command.append_object_id_argument(object);
    command
}

fn double_object_command(
    cmd_type: CommandType,
    first: ObjectID,
    second: ObjectID,
    player: Int,
) -> Command {
    let mut command = Command::new(cmd_type);
    command.set_player_index(player);
    command.append_object_id_argument(first);
    command.append_object_id_argument(second);
    command
}

fn selection_target_command(cmd_type: CommandType, target: ObjectID, player: Int) -> Command {
    const INVALID_OBJECT_ID: ObjectID = 0xFFFF_FFFF;

    let mut command = Command::new(cmd_type);
    command.set_player_index(player);
    command.append_object_id_argument(INVALID_OBJECT_ID);
    command.append_object_id_argument(target);
    command
}

fn integer_command(cmd_type: CommandType, value: Int, player: Int) -> Command {
    let mut command = Command::new(cmd_type);
    command.set_player_index(player);
    command.append_integer_argument(value);
    command
}

fn list_object_command(cmd_type: CommandType, objects: &[ObjectID], player: Int) -> Command {
    let mut command = Command::new(cmd_type);
    command.set_player_index(player);
    for object in objects {
        command.append_object_id_argument(*object);
    }
    command
}

fn map_team_slot_create(slot: u8) -> Option<CommandType> {
    match slot {
        0 => Some(CommandType::CreateTeam0),
        1 => Some(CommandType::CreateTeam1),
        2 => Some(CommandType::CreateTeam2),
        3 => Some(CommandType::CreateTeam3),
        4 => Some(CommandType::CreateTeam4),
        5 => Some(CommandType::CreateTeam5),
        6 => Some(CommandType::CreateTeam6),
        7 => Some(CommandType::CreateTeam7),
        8 => Some(CommandType::CreateTeam8),
        9 => Some(CommandType::CreateTeam9),
        _ => None,
    }
}

fn map_team_slot_select(slot: u8) -> Option<CommandType> {
    match slot {
        0 => Some(CommandType::SelectTeam0),
        1 => Some(CommandType::SelectTeam1),
        2 => Some(CommandType::SelectTeam2),
        3 => Some(CommandType::SelectTeam3),
        4 => Some(CommandType::SelectTeam4),
        5 => Some(CommandType::SelectTeam5),
        6 => Some(CommandType::SelectTeam6),
        7 => Some(CommandType::SelectTeam7),
        8 => Some(CommandType::SelectTeam8),
        9 => Some(CommandType::SelectTeam9),
        _ => None,
    }
}

fn map_team_slot_add(slot: u8) -> Option<CommandType> {
    match slot {
        0 => Some(CommandType::AddTeam0),
        1 => Some(CommandType::AddTeam1),
        2 => Some(CommandType::AddTeam2),
        3 => Some(CommandType::AddTeam3),
        4 => Some(CommandType::AddTeam4),
        5 => Some(CommandType::AddTeam5),
        6 => Some(CommandType::AddTeam6),
        7 => Some(CommandType::AddTeam7),
        8 => Some(CommandType::AddTeam8),
        9 => Some(CommandType::AddTeam9),
        _ => None,
    }
}

fn to_logic_coord(coord: &Coord3D) -> LogicCoord3D {
    Vec3::new(coord.x, coord.y, coord.z)
}

fn append_integer_message_arguments(message: &GameMessage, command: &mut Command) {
    for i in 0..message.get_argument_count() {
        if let Some(GameMessageArgumentType::Integer(value)) = message.get_argument(i) {
            command.append_integer_argument(*value);
        }
    }
}

fn to_logic_region(region: &IRegion2D) -> LogicRegion2D {
    let lo = IVec2::new(region.x, region.y);
    let hi = IVec2::new(region.x + region.width, region.y + region.height);
    LogicRegion2D::new(lo, hi)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gamelogic::commands::command::CommandArgumentType;

    #[test]
    fn convert_evacuate_without_location_uses_basic_command() {
        crate::test_support::ensure_ambient_host();
        let msg = GameMessage::with_player(GameMessageType::Evacuate, 3);
        let command = convert_game_message(&msg).expect("evacuate should route");

        assert_eq!(command.get_type(), CommandType::Evacuate);
        assert_eq!(command.get_argument_count(), 0);
        assert!(command.get_argument(0).is_none());
        assert_eq!(command.get_player_index(), 3);
    }

    #[test]
    fn convert_evacuate_with_location_appends_location_argument() {
        crate::test_support::ensure_ambient_host();
        let target = Coord3D::new(12.0, 34.0, 5.0);
        let msg = GameMessage::with_player(GameMessageType::EvacuateAtLocation(target), 7);
        let command = convert_game_message(&msg).expect("targeted evacuate should route");

        assert_eq!(command.get_type(), CommandType::Evacuate);
        assert_eq!(command.get_player_index(), 7);
        match command.get_argument(0) {
            Some(CommandArgumentType::Location(location)) => {
                assert_eq!(location.x, 12.0);
                assert_eq!(location.y, 34.0);
                assert_eq!(location.z, 5.0);
            }
            other => panic!("expected location argument, got {other:?}"),
        }
    }

    #[test]
    fn convert_queue_unit_create_preserves_production_id_argument() {
        crate::test_support::ensure_ambient_host();
        let msg = GameMessage::with_player(GameMessageType::QueueUnitCreate(1234, 77), 3);
        let command = convert_game_message(&msg).expect("queue unit create should route");

        assert_eq!(command.get_type(), CommandType::QueueUnitCreate);
        assert_eq!(command.get_player_index(), 3);
        assert_eq!(command.get_argument_count(), 2);
        match command.get_argument(0) {
            Some(CommandArgumentType::Integer(template_id)) => assert_eq!(*template_id, 1234),
            other => panic!("expected template id argument, got {other:?}"),
        }
        match command.get_argument(1) {
            Some(CommandArgumentType::Integer(production_id)) => assert_eq!(*production_id, 77),
            other => panic!("expected production id argument, got {other:?}"),
        }
    }

    #[test]
    fn convert_special_power_override_destination_preserves_legacy_argument_layout() {
        crate::test_support::ensure_ambient_host();
        let target = Coord3D::new(4.5, 8.25, 1.0);
        let msg = GameMessage::with_player(
            GameMessageType::DoSpecialPowerOverrideDestination(target, 11, 23),
            5,
        );
        let command = convert_game_message(&msg).expect("override destination should route");

        assert_eq!(
            command.get_type(),
            CommandType::DoSpecialPowerOverrideDestination
        );
        assert_eq!(command.get_player_index(), 5);
        assert_eq!(command.get_argument_count(), 3);

        match command.get_argument(0) {
            Some(CommandArgumentType::Location(location)) => {
                assert_eq!(location.x, 4.5);
                assert_eq!(location.y, 8.25);
                assert_eq!(location.z, 1.0);
            }
            other => panic!("expected location argument, got {other:?}"),
        }
        match command.get_argument(1) {
            Some(CommandArgumentType::Integer(power_type)) => assert_eq!(*power_type, 11),
            other => panic!("expected power type argument, got {other:?}"),
        }
        match command.get_argument(2) {
            Some(CommandArgumentType::ObjectID(source)) => assert_eq!(*source, 23),
            other => panic!("expected source object argument, got {other:?}"),
        }
    }

    #[test]
    fn route_commands_delivers_set_replay_camera_to_host_authority() {
        crate::test_support::ensure_ambient_host();
        // C++ Recorder.cpp:415 appends playback commands to TheCommandList;
        // AuthorityOnly must not drop them on the crate-only queue.
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen_for_sink = seen.clone();
        let mut client = crate::core::game_client::GameClient::new().unwrap();
        client.set_host_command_authority(Some(std::sync::Arc::new(move |messages| {
            seen_for_sink
                .lock()
                .expect("host sink mutex")
                .extend(messages.iter().map(|m| m.get_type().clone()));
        })));

        let pos = Coord3D::new(10.0, 2.0, 4.0);
        let msg = GameMessage::with_player(GameMessageType::SetReplayCamera(pos, 0.3, 1.2), 1);
        let _ = route_commands_to_gamelogic(&client, vec![msg], 12);

        let types = seen.lock().expect("host sink mutex");
        assert!(
            types
                .iter()
                .any(|ty| matches!(ty, GameMessageType::SetReplayCamera(..))),
            "host authority must receive MSG_SET_REPLAY_CAMERA"
        );
    }

    #[test]
    fn route_commands_skips_frame_tick_without_queuing_or_warning() {
        crate::test_support::ensure_ambient_host();
        // C++ CommandXlat.cpp:5151 treats MSG_FRAME_TICK as expected stream
        // bookkeeping: consumed by the translators, never a routed command.
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen_for_sink = seen.clone();
        let mut client = crate::core::game_client::GameClient::new().unwrap();
        client.set_host_command_authority(Some(std::sync::Arc::new(move |messages| {
            seen_for_sink
                .lock()
                .expect("host sink mutex")
                .extend(messages.iter().map(|m| m.get_type().clone()));
        })));

        let msg = GameMessage::with_player(GameMessageType::FrameTick(42), 0);
        let routed = route_commands_to_gamelogic(&client, vec![msg], 7).expect("frame tick routing");
        assert_eq!(
            routed, 0,
            "FrameTick is stream bookkeeping and must not queue a command"
        );

        let types = seen.lock().expect("host sink mutex");
        assert!(
            types
                .iter()
                .any(|ty| matches!(ty, GameMessageType::FrameTick(42))),
            "host authority must still receive FrameTick for replay parity"
        );
    }

    fn command_world(
        initialize_player: bool,
    ) -> (
        std::sync::Arc<gamelogic::system::engine_stores::WorldServices>,
        gamelogic::helpers::ClientVisualHandle,
    ) {
        let world = gamelogic::system::engine_stores::new_world_services();
        let handle = gamelogic::helpers::ClientVisualHandle::new(world.clone());
        if initialize_player {
            handle
                .command_ingress_port()
                .initialize_player(1)
                .expect("initialize exact-world player queue");
        }
        (world, handle)
    }

    #[test]
    fn command_routing_exact_world_queues_owner_with_foreign_active() {
        crate::test_support::ensure_ambient_host();
        let (_owner_world, owner) = command_world(true);
        let (foreign_world, foreign) = command_world(true);
        let mut client = crate::core::game_client::GameClient::new().unwrap();
        client.bind_visual_world(owner.clone());

        let routed = gamelogic::system::engine_stores::with_world_services(&foreign_world, || {
            route_commands_to_gamelogic(
                &client,
                vec![GameMessage::with_player(GameMessageType::DoStop, 1)],
                12,
            )
        })
        .expect("route owner command");

        assert_eq!(routed, 1);
        assert_eq!(
            owner
                .command_ingress_port()
                .player_command_stats(1)
                .expect("owner stats")
                .total_queued,
            1,
            "the receiving client's bound world must own the queued command"
        );
        assert_eq!(
            foreign
                .command_ingress_port()
                .player_command_stats(1)
                .expect("foreign stats")
                .total_queued,
            0,
            "the process-active foreign world must not receive the command"
        );
    }

    #[test]
    fn command_routing_exact_world_empty_owner_queue_fails_closed() {
        crate::test_support::ensure_ambient_host();
        let (_owner_world, owner) = command_world(false);
        let (foreign_world, foreign) = command_world(true);
        let mut client = crate::core::game_client::GameClient::new().unwrap();
        client.bind_visual_world(owner);

        let result = gamelogic::system::engine_stores::with_world_services(&foreign_world, || {
            route_commands_to_gamelogic(
                &client,
                vec![GameMessage::with_player(GameMessageType::DoStop, 1)],
                12,
            )
        });

        assert!(
            matches!(result, Err(CommandRoutingError::QueueError(_))),
            "an uninitialized owner queue must fail closed, got {result:?}"
        );
        assert_eq!(
            foreign
                .command_ingress_port()
                .player_command_stats(1)
                .expect("foreign stats")
                .total_queued,
            0,
            "failure in the owner queue must not fall through to the foreign active queue"
        );
    }

    #[test]
    fn routing_uses_receiving_clients_callback_after_moves_and_peer_drop() {
        crate::test_support::ensure_ambient_host();
        let first_seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let second_seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut first = crate::core::game_client::GameClient::new().unwrap();
        let mut second = crate::core::game_client::GameClient::new().unwrap();
        let first_sink = first_seen.clone();
        first.set_host_command_authority(Some(std::sync::Arc::new(move |messages| {
            first_sink.lock().unwrap().extend(messages.iter().map(|m| m.get_player_index()));
        })));
        let second_sink = second_seen.clone();
        second.set_host_command_authority(Some(std::sync::Arc::new(move |messages| {
            second_sink.lock().unwrap().extend(messages.iter().map(|m| m.get_player_index()));
        })));

        let tick = || GameMessage::with_player(GameMessageType::FrameTick(42), 7);
        route_commands_to_gamelogic(&first, vec![tick()], 42).unwrap();
        let second = Box::new(second);
        route_commands_to_gamelogic(&second, vec![tick()], 42).unwrap();
        let first = Box::new(first);
        route_commands_to_gamelogic(&first, vec![tick()], 42).unwrap();
        drop(second);
        route_commands_to_gamelogic(&first, vec![tick()], 42).unwrap();

        assert_eq!(*first_seen.lock().unwrap(), vec![7, 7, 7]);
        assert_eq!(*second_seen.lock().unwrap(), vec![7]);
    }
}
