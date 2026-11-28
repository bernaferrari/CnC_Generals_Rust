//! AI orders issued by an authored script on the driving match.

use super::driver::ScriptExecutionDriver;
use super::interpreter::ScriptInterpreter;
use super::program::{ScriptAction, ScriptActionType};
use super::world::{ScriptAiPlayerRequest, ScriptOwnerQuery};
use super::{ScriptActionResult, ScriptError};

enum AiPlayerAction {
    Defense { flank: bool, specific: bool },
    BuildSupplyCenter,
    BuildNearest,
    BuildUpgrade,
    FireSpecialPower,
    RepairNamed,
    SelectSkillset,
    SetTeamDelay,
}

impl AiPlayerAction {
    fn from_opcode(opcode: ScriptActionType) -> Option<Self> {
        use ScriptActionType::*;
        Some(match opcode {
            SkirmishBuildBaseDefenseFront
            | SkirmishBuildBaseDefenseFlank
            | SkirmishBuildStructureFront
            | SkirmishBuildStructureFlank => Self::Defense {
                flank: matches!(
                    opcode,
                    SkirmishBuildBaseDefenseFlank | SkirmishBuildStructureFlank
                ),
                specific: matches!(
                    opcode,
                    SkirmishBuildStructureFront | SkirmishBuildStructureFlank
                ),
            },
            AiPlayerBuildSupplyCenter => Self::BuildSupplyCenter,
            AiPlayerBuildTypeNearestTeam => Self::BuildNearest,
            AiPlayerBuildUpgrade => Self::BuildUpgrade,
            SkirmishFireSpecialPowerAtMostCost => Self::FireSpecialPower,
            PlayerRepairNamedStructure => Self::RepairNamed,
            PlayerSelectSkillset => Self::SelectSkillset,
            SetBaseConstructionSpeed => Self::SetTeamDelay,
            _ => return None,
        })
    }
}

impl ScriptInterpreter {
    pub(super) fn try_execute_receiving_ai_player_action(
        &self,
        action: &ScriptAction,
        world: &mut dyn ScriptExecutionDriver,
    ) -> Result<Option<ScriptActionResult>, ScriptError> {
        if !world.uses_receiving_script_bindings() {
            return Ok(None);
        }
        self.dispatch_ai_player_action(
            action,
            world,
            || self.current_player(),
            |world, _, name, current| world.script_player_name_token(name, current),
            |world, request| {
                execute_on_receiving_ai(world, request).ok_or_else(|| {
                    ScriptError::ExecutionFailed(format!(
                        "Receiving match did not supply an AI handler for {:?}",
                        action.action_type,
                    ))
                })
            },
        )
    }

    /// Decode once for both the installed simulation and standalone callers.
    /// The caller supplies its player-name binding and synchronous effect.
    pub fn dispatch_ai_player_action(
        &self,
        action: &ScriptAction,
        world: &mut dyn ScriptExecutionDriver,
        binding_current_player: impl FnOnce() -> Option<String>,
        resolve_player: impl FnOnce(
            &mut dyn ScriptExecutionDriver,
            ScriptActionType,
            &str,
            Option<&str>,
        ) -> ScriptOwnerQuery<Option<String>>,
        apply: impl FnOnce(
            &mut dyn ScriptExecutionDriver,
            ScriptAiPlayerRequest<'_>,
        ) -> Result<ScriptActionResult, ScriptError>,
    ) -> Result<Option<ScriptActionResult>, ScriptError> {
        let opcode = action.action_type;
        let Some(command) = AiPlayerAction::from_opcode(opcode) else {
            return Ok(None);
        };
        let parameter = |slot| {
            action
                .get_parameter(slot)
                .ok_or_else(|| ScriptError::missing_parameter(slot))
        };
        if let AiPlayerAction::Defense { flank, specific } = command {
            // ScriptActions.cpp:1118–1138 uses the interpreter's current player.
            let structure = specific
                .then(|| parameter(0).map(|p| p.get_string()))
                .transpose()?;
            let current = binding_current_player();
            return apply(
                world,
                ScriptAiPlayerRequest::BaseDefense {
                    player: current.as_deref().unwrap_or_default(),
                    structure,
                    flank,
                },
            )
            .map(Some);
        }

        // A failed player lookup is inert before the remaining operands are read.
        let token = parameter(0)?.get_string();
        let binding_current_player = binding_current_player();
        let player = match resolve_player(world, opcode, token, binding_current_player.as_deref()) {
            ScriptOwnerQuery::Present(Some(player)) => player,
            ScriptOwnerQuery::Present(None) | ScriptOwnerQuery::Missing => {
                return Ok(Some(ScriptActionResult::Success));
            }
            ScriptOwnerQuery::Unavailable => {
                return Err(ScriptError::ExecutionFailed(format!(
                    "Receiving match did not supply a player lookup for {opcode:?}",
                )));
            }
        };
        let player = player.as_str();
        let supply_current_player;
        let request = match command {
            AiPlayerAction::BuildSupplyCenter => {
                let building = parameter(1)?.get_string();
                let cash = parameter(2)?.get_int();
                supply_current_player = self.current_player();
                ScriptAiPlayerRequest::BuildSupplyCenter {
                    player,
                    building,
                    cash,
                    current_player: supply_current_player.as_deref(),
                }
            }
            AiPlayerAction::BuildNearest => ScriptAiPlayerRequest::BuildNearest {
                player,
                building: parameter(1)?.get_string(),
                team: parameter(2)?.get_string(),
                calling: self.calling_team(),
                condition: self.condition_team(),
            },
            AiPlayerAction::BuildUpgrade => ScriptAiPlayerRequest::BuildUpgrade {
                player,
                upgrade: parameter(1)?.get_string(),
            },
            AiPlayerAction::FireSpecialPower => ScriptAiPlayerRequest::FireSpecialPower {
                player,
                power: parameter(1)?.get_string(),
            },
            AiPlayerAction::RepairNamed => ScriptAiPlayerRequest::RepairNamed {
                player,
                structure: parameter(1)?.get_string(),
            },
            AiPlayerAction::SelectSkillset => ScriptAiPlayerRequest::SelectSkillset {
                player,
                script_skillset: parameter(1)?.get_int(),
            },
            AiPlayerAction::SetTeamDelay => ScriptAiPlayerRequest::SetTeamDelay {
                player,
                seconds: parameter(1)?.get_int(),
            },
            AiPlayerAction::Defense { .. } => unreachable!("handled before player lookup"),
        };
        apply(world, request).map(Some)
    }
}

pub fn execute_on_receiving_ai(
    world: &mut dyn ScriptExecutionDriver,
    request: ScriptAiPlayerRequest<'_>,
) -> Option<ScriptActionResult> {
    if let Err(error) = world.ai_player(request)? {
        log::warn!("Scripted AI player action {request:?} failed: {error}");
    }
    Some(ScriptActionResult::Success)
}
