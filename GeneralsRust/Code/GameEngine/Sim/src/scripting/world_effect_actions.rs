//! Immediate team, containment, and session effects authored in ScriptActions.cpp.

use super::driver::ScriptExecutionDriver;
use super::interpreter::ScriptInterpreter;
use super::program::{ScriptAction, ScriptActionType};
use super::special_power_actions::NamedSpecialPowerCountdown;
use super::world::{
    HostScriptGarrisonEnterExitRequest as Garrison, ScriptNamedCommand, ScriptNamedRuntimeRequest,
    ScriptOwnerQuery, ScriptPlayerTeamRelationship, ScriptRenderPolicy, ScriptTeamRelationship,
    ScriptWaterRequest, TeamPolicyChange,
};
use super::{ScriptActionResult, ScriptError};
use crate::GameLogicResult;
use game_engine::common::game_common::{LOGICFRAMES_PER_SECONDS_REAL, Relationship};

/// Authored REL_ENEMY, REL_NEUTRAL and REL_FRIEND ordinals.
pub fn relationship_from_script_value(value: i32) -> Relationship {
    match value {
        0 => Relationship::Enemies,
        2 => Relationship::Allies,
        _ => Relationship::Neutral,
    }
}

pub fn script_hulk_lifetime_frames(action: &ScriptAction) -> Result<i32, ScriptError> {
    let parameter = action
        .get_parameter(0)
        .ok_or_else(|| ScriptError::missing_parameter(0))?;
    // ScriptActions.cpp:6029–6037 uses Real seconds. The integer form is
    // also accepted by existing Rust script authors.
    let real = parameter.get_real();
    let seconds = if real != 0.0 {
        real
    } else {
        parameter.get_int() as f32
    };
    let frames = seconds * LOGICFRAMES_PER_SECONDS_REAL;
    if !seconds.is_finite() || (frames as f64) > i32::MAX as f64 {
        return Err(ScriptError::InvalidParameterType(
            "HULK lifetime must be finite and representable in logic frames".into(),
        ));
    }
    Ok(if seconds < 0.0 { -1 } else { frames as i32 })
}

impl ScriptRenderPolicy {
    /// Decode ScriptActions.cpp:6536–6541 and :7451–7453.
    pub fn decode(action: &ScriptAction) -> Result<Option<Self>, ScriptError> {
        let parameter = || {
            action
                .get_parameter(0)
                .ok_or_else(|| ScriptError::missing_parameter(0))
        };
        Ok(Some(match action.action_type {
            ScriptActionType::OptionsSetParticleCapMode => {
                Self::DynamicLod(parameter()?.get_int() != 0)
            }
            ScriptActionType::SetInfantryLightingOverride => {
                Self::InfantryLightScale(parameter()?.get_real())
            }
            ScriptActionType::ResetInfantryLightingOverride => Self::InfantryLightScale(-1.0),
            _ => return Ok(None),
        }))
    }
}

impl ScriptInterpreter {
    /// Apply an effect in the receiving world. `None` leaves the standalone
    /// compatibility implementation responsible for the action.
    pub fn try_execute_world_effect_action(
        &self,
        action: &ScriptAction,
        world: &mut dyn ScriptExecutionDriver,
    ) -> Result<Option<ScriptActionResult>, ScriptError> {
        use ScriptActionType::*;

        if let Some(request) = NamedSpecialPowerCountdown::decode(action)? {
            return Ok(acknowledge_named_effect(
                world.named_special_power_countdown(request, self.script_object_id()),
                action.action_type,
            ));
        }
        if let Some(policy) = ScriptRenderPolicy::decode(action)? {
            return finish_world_effect(world.set_render_policy(policy));
        }

        let parameter = |slot| {
            action
                .get_parameter(slot)
                .ok_or_else(|| ScriptError::missing_parameter(slot))
        };
        let name = |slot| parameter(slot).map(|value| value.get_string());
        let int = |slot| parameter(slot).map(|value| value.get_int());
        let real = |slot| parameter(slot).map(|value| value.get_real());
        let relation = || int(2).map(relationship_from_script_value);

        let kind = action.get_action_type();
        let result = match kind {
            TeamAvailableForRecruitment
            | TeamIncreasePriority
            | TeamDecreasePriority
            | TeamApplyAttackPrioritySet => {
                let team = name(0)?;
                let change = match kind {
                    TeamAvailableForRecruitment => TeamPolicyChange::Recruitable(int(1)? != 0),
                    TeamApplyAttackPrioritySet => TeamPolicyChange::AttackPriority(name(1)?),
                    _ => TeamPolicyChange::ProductionPriority { success: kind == TeamIncreasePriority },
                };
                world.team_policy(team, change, self)
            }
            TeamSetState => world.set_team_state(
                name(0)?,
                name(1)?,
                self.calling_team(),
                self.condition_team(),
            ),
            TeamMergeIntoTeam => world.merge_team(
                name(0)?,
                name(1)?,
                self.calling_team(),
                self.condition_team(),
            ),
            TeamTransferToPlayer => world.team_transfer(
                name(0)?,
                name(1)?,
                self.current_player().as_deref(),
                self.calling_team(),
                self.condition_team(),
            ),
            TeamCaptureNearestUnownedFactionUnit => world
                .team_capture_nearest_unowned_faction_unit(
                    name(0)?,
                    self.calling_team(),
                    self.condition_team(),
                ),
            TeamLoadTransports => {
                world.team_load_transports(name(0)?, self.calling_team(), self.condition_team())
            }
            WaterChangeHeight => world.water(ScriptWaterRequest::SetHeight {
                name: name(0)?,
                height: real(1)?,
            }),
            WaterChangeHeightOverTime => world.water(ScriptWaterRequest::OverTime {
                name: name(0)?,
                height: real(1)?,
                seconds: real(2)?,
                damage: real(3)?,
            }),
            SetCaveIndex => {
                return Ok(world
                    .set_named_cave_index(name(0)?, int(1)?, self.script_object_id())
                    .map(|()| ScriptActionResult::Success));
            }
            ScriptingOverrideHulkLifetime => {
                world.override_hulk_lifetime(script_hulk_lifetime_frames(action)?)
            }
            CommandbarRemoveButtonObjecttype | CommandbarAddButtonObjecttypeSlot => {
                let button = name(0)?;
                let template = name(1)?;
                let slot = (kind == CommandbarAddButtonObjecttypeSlot)
                    .then(|| int(2))
                    .transpose()?;
                world.command_bar_override(button, template, slot)
            }
            NamedHideSpecialPowerDisplay | NamedShowSpecialPowerDisplay => {
                return Ok(acknowledge_named_effect(
                    world.named_superweapon_display(
                        name(0)?,
                        kind == NamedShowSpecialPowerDisplay,
                        self.script_object_id(),
                    ),
                    kind,
                ));
            }
            TeamExitAll => {
                world.team_exit_all(name(0)?, self.calling_team(), self.condition_team())
            }
            TeamWaitForNotContainedAll | TeamWaitForNotContainedPartial => {
                let contained = world.team_contained(
                    name(0)?,
                    self.calling_team(),
                    self.condition_team(),
                    kind == TeamWaitForNotContainedAll,
                );
                return Ok(match contained {
                    ScriptOwnerQuery::Present(true) => Some(ScriptActionResult::Pending(1.0)),
                    ScriptOwnerQuery::Present(false) | ScriptOwnerQuery::Missing => {
                        Some(ScriptActionResult::Success)
                    }
                    ScriptOwnerQuery::Unavailable => None,
                });
            }
            NamedEnterNamed | NamedExitAll => {
                let unit = name(0)?;
                let request = if kind == NamedEnterNamed {
                    ScriptNamedCommand::Enter {
                        unit,
                        target: name(1)?,
                    }
                } else {
                    ScriptNamedCommand::Evacuate { unit }
                };
                world.named_command(request, self.script_object_id())
            }
            NamedApplyAttackPrioritySet => {
                world.named_attack_priority(name(0)?, name(1)?, self.script_object_id())
            }
            NamedSetEvacLeftOrRight => world.named_evac_disposition(
                name(0)?,
                action.get_parameter(1).map_or(0, |value| value.get_int()),
                self.script_object_id(),
            ),
            WarehouseSetValue => {
                world.named_warehouse_value(name(0)?, int(1)?, self.script_object_id())
            }
            NamedTransferOwnershipPlayer | NamedFireWeaponFollowingWaypointPath => {
                let unit = name(0)?;
                let target = name(1)?;
                let request = if kind == NamedTransferOwnershipPlayer {
                    ScriptNamedRuntimeRequest::TransferOwnership {
                        unit,
                        player: target,
                    }
                } else {
                    ScriptNamedRuntimeRequest::FireWeaponPath { unit, path: target }
                };
                world.named_runtime(request, self.script_object_id())
            }
            PlayerSetOverrideRelationToTeam | PlayerRemoveOverrideRelationToTeam => {
                let player = name(0)?;
                let team = name(1)?;
                let request = if kind == PlayerSetOverrideRelationToTeam {
                    ScriptPlayerTeamRelationship::Set {
                        player,
                        team,
                        relationship: relation()?,
                    }
                } else {
                    ScriptPlayerTeamRelationship::Remove { player, team }
                };
                world.player_team_relationship_override(
                    request,
                    self.calling_team(),
                    self.condition_team(),
                )
            }
            TeamSetOverrideRelationToTeam
            | TeamRemoveOverrideRelationToTeam
            | TeamSetOverrideRelationToPlayer
            | TeamRemoveOverrideRelationToPlayer
            | TeamRemoveAllOverrideRelations => {
                use ScriptTeamRelationship as Request;
                let source = name(0)?;
                let request = match kind {
                    TeamSetOverrideRelationToTeam => Request::SetTeam {
                        source,
                        target: name(1)?,
                        relationship: relation()?,
                    },
                    TeamRemoveOverrideRelationToTeam => Request::RemoveTeam {
                        source,
                        target: name(1)?,
                    },
                    TeamSetOverrideRelationToPlayer => Request::SetPlayer {
                        source,
                        target: name(1)?,
                        relationship: relation()?,
                    },
                    TeamRemoveOverrideRelationToPlayer => Request::RemovePlayer {
                        source,
                        target: name(1)?,
                    },
                    _ => Request::RemoveAll { source },
                };
                world.team_relationship_override(
                    request,
                    self.calling_team(),
                    self.condition_team(),
                )
            }
            NamedGarrisonSpecificBuilding
            | NamedGarrisonNearestBuilding
            | NamedExitBuilding
            | TeamEnterNamed
            | TeamGarrisonSpecificBuilding
            | ExitSpecificBuilding
            | TeamGarrisonNearestBuilding
            | TeamExitAllBuildings
            | PlayerGarrisonAllBuildings
            | PlayerExitAllBuildings => {
                let first = name(0)?.to_owned();
                let request = match kind {
                    NamedGarrisonSpecificBuilding => Garrison::NamedGarrisonSpecific {
                        unit: first,
                        building: name(1)?.to_owned(),
                    },
                    NamedGarrisonNearestBuilding => Garrison::NamedGarrisonNearest { unit: first },
                    NamedExitBuilding => Garrison::NamedExitBuilding { unit: first },
                    TeamEnterNamed => Garrison::TeamEnter {
                        team: first,
                        dest: name(1)?.to_owned(),
                    },
                    TeamGarrisonSpecificBuilding => Garrison::TeamGarrisonSpecific {
                        team: first,
                        building: name(1)?.to_owned(),
                    },
                    ExitSpecificBuilding => Garrison::ExitSpecificBuilding { building: first },
                    TeamGarrisonNearestBuilding => Garrison::TeamGarrisonNearest { team: first },
                    TeamExitAllBuildings => Garrison::TeamExitAllBuildings { team: first },
                    PlayerGarrisonAllBuildings => Garrison::PlayerGarrisonAll { player: first },
                    _ => Garrison::PlayerExitAll { player: first },
                };
                world.garrison_request(
                    request,
                    self.script_object_id(),
                    self.calling_team(),
                    self.condition_team(),
                )
            }
            OptionsSetDrawiconUiMode => world.set_draw_icon_ui(int(0)? != 0),
            OptionsSetOcclusionMode => world.set_show_behind_building_markers(int(0)? != 0),
            ObjectAllowBonuses => {
                let enable = int(0)? != 0;
                return Ok(world.set_object_difficulty_bonus(enable).map(|()| {
                    // CPP6339–6350 updates existing bodies before recording the rule.
                    self.frame_mut().objects_should_receive_difficulty_bonus = enable;
                    ScriptActionResult::Success
                }));
            }
            EvaSetEnabledDisabled | EnableScoring | DisableScoring => {
                let applied = if kind == EvaSetEnabledDisabled {
                    world.eva_enabled(int(0)? != 0)
                } else {
                    world.scoring_enabled(kind == EnableScoring)
                };
                return Ok(match applied {
                    ScriptOwnerQuery::Present(()) | ScriptOwnerQuery::Missing => {
                        Some(ScriptActionResult::Success)
                    }
                    ScriptOwnerQuery::Unavailable => None,
                });
            }
            _ => return Ok(None),
        };
        finish_world_effect(result)
    }
}

fn finish_world_effect(
    result: Option<GameLogicResult<()>>,
) -> Result<Option<ScriptActionResult>, ScriptError> {
    result
        .map(|result| {
            result
                .map(|()| ScriptActionResult::Success)
                .map_err(|error| ScriptError::ExecutionFailed(error.to_string()))
        })
        .transpose()
}

fn acknowledge_named_effect(
    result: Option<crate::GameLogicResult<()>>,
    kind: ScriptActionType,
) -> Option<ScriptActionResult> {
    if let Err(error) = result? {
        log::warn!("Named script action {kind:?} failed: {error}");
    }
    Some(ScriptActionResult::Success)
}
