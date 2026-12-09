//! Runtime CRC/Xfer and pending command storage; field order matches the existing port.

use super::{ChinookAIUpdate, ChinookFlightStatus};
use crate::ai::states::AICommandParmsStorage;
use crate::ai::{AiCommandParams, AiCommandType, CommandSourceType};
use crate::common::{Coord3D, INVALID_ID};


fn chinook_flight_status_from_i32(value: i32) -> ChinookFlightStatus {
    match value {
        0 => ChinookFlightStatus::TakingOff,
        2 => ChinookFlightStatus::DoingCombatDrop,
        3 => ChinookFlightStatus::Landing,
        4 => ChinookFlightStatus::Landed,
        _ => ChinookFlightStatus::Flying,
    }
}

fn chinook_default_command_storage() -> AICommandParmsStorage {
    AICommandParmsStorage {
        cmd: AiCommandType::NoCommand,
        cmd_source: CommandSourceType::FromAi,
        pos: Coord3D::ZERO,
        obj: INVALID_ID,
        other_obj: INVALID_ID,
        team_name: String::new(),
        coords: Vec::new(),
        waypoint: None,
        polygon: None,
        int_value: 0,
        damage: crate::damage::DamageInfo::new(),
        command_button: None,
        command_button_name: String::new(),
        path: None,
    }
}

fn chinook_command_storage_from_params(params: &AiCommandParams) -> AICommandParmsStorage {
    let mut storage = chinook_default_command_storage();
    storage.cmd = params.cmd;
    storage.cmd_source = params.cmd_source;
    storage.pos = params.pos;
    storage.obj = params.obj.unwrap_or(INVALID_ID);
    storage.other_obj = params.other_obj.unwrap_or(INVALID_ID);
    storage.team_name = params.team.clone().unwrap_or_default();
    storage.coords = params.coords.clone();
    storage.int_value = params.int_value;
    storage
}

fn chinook_command_params_from_storage(storage: &AICommandParmsStorage) -> AiCommandParams {
    let mut params = AiCommandParams::new(storage.cmd, storage.cmd_source);
    params.pos = storage.pos;
    if storage.obj != INVALID_ID {
        params.obj = Some(storage.obj);
    }
    if storage.other_obj != INVALID_ID {
        params.other_obj = Some(storage.other_obj);
    }
    if !storage.team_name.is_empty() {
        params.team = Some(storage.team_name.clone());
    }
    params.coords = storage.coords.clone();
    params.waypoint = storage.waypoint.as_ref().map(|waypoint| waypoint.id);
    params.polygon = storage.polygon.as_ref().map(|polygon| polygon.get_id());
    params.int_value = storage.int_value;
    params
}
