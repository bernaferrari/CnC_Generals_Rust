//! Capture and restore live side-script state through its receiving owner.
use crate::game_logic::GameLogic;
use crate::save_load::{SaveLoadError, SaveLoadResult};
use generals_sim::scripting::side_scripts::SideScriptContinuation;

fn invalid(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("side script continuation: {error}"))
}

pub(super) fn capture(world: &GameLogic) -> SaveLoadResult<SideScriptContinuation> {
    let interpreter = world
        .script_interpreter()
        .ok_or_else(|| invalid("missing script owner"))?;
    interpreter.sides().capture().map_err(invalid)
}

pub(super) fn prepare_from_snapshot<'a>(
    snapshot: &'a super::WorldSnapshot,
    world: &GameLogic,
) -> SaveLoadResult<Option<&'a SideScriptContinuation>> {
    let Some(saved) = &snapshot.lifecycle_footers.side_script_lists else {
        return Ok(None);
    };
    let interpreter = world
        .script_interpreter()
        .ok_or_else(|| invalid("missing receiver"))?;
    interpreter.sides().validate(saved).map_err(invalid)?;
    Ok(Some(saved))
}

pub(super) fn restore(saved: &SideScriptContinuation, world: &GameLogic) -> SaveLoadResult<()> {
    let interpreter = world
        .script_interpreter()
        .ok_or_else(|| invalid("missing receiver"))?;
    interpreter.sides().restore(saved).map_err(invalid)
}
