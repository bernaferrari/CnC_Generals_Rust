//! DoCommandButton and waypoint-button dispatch.
#![allow(unused_imports, unused_variables, dead_code, non_snake_case)]
use super::*;
use crate::command_system::{
    CommandResult, CommandType, DropTarget, GameCommand, GuardTarget, PowerTarget,
    SpecialPowerType, WeaponSlot, WeaponTarget,
};
use crate::game_logic::game_logic::AudioEventRequest;
use crate::game_logic::{
    AIState, GameLogic, KindOf, ObjectId, ObjectType, PendingSpecialAbility, Resources, Team,
    radar_notifications::RadarKind,
};
use crate::localization;
use crate::ui::audio::translate_audio_event;
use game_engine::common::ascii_string::AsciiString;
use glam::Vec3 as LogicCoord3D;
use glam::Vec3;
use log::{debug, warn};
use std::collections::{HashMap, HashSet};

impl<'a> CommandExecutor<'a> {
    fn authored_command_is_cpp_do_command_button(command: &str) -> bool {
        matches!(
            command.trim().to_ascii_uppercase().as_str(),
            "STOP"
                | "SWITCH_WEAPON"
                | "FIRE_WEAPON"
                | "OBJECT_UPGRADE"
                | "PLAYER_UPGRADE"
                | "UNIT_BUILD"
                | "DOZER_CONSTRUCT"
                | "HACK_INTERNET"
                | "SELL"
                | "ATTACK_MOVE"
                | "COMBATDROP"
                | "HIJACK_VEHICLE"
                | "CONVERT_TO_CARBOMB"
                | "SABOTAGE_BUILDING"
                | "SPECIAL_POWER"
                | "SPECIAL_POWER_FROM_SHORTCUT"
                | "SPECIAL_POWER_CONSTRUCT"
                | "SPECIAL_POWER_CONSTRUCT_FROM_SHORTCUT"
        )
    }

    /// Dispatch a supplied effective definition without interpreting its name.
    /// C++ Object::doCommandButton / doCommandButtonAtObject /
    /// doCommandButtonAtPosition (`Object.cpp:5395-5735`) dispatches on the
    /// parsed `Command` field.
    pub(crate) fn execute_authored_command_button(
        &mut self,
        units: &[ObjectId],
        definition: &game_engine::common::ini::ini_command_button::CommandButton,
        location: Option<Vec3>,
        target: Option<ObjectId>,
    ) -> generals_sim::GameLogicResult<CommandResult> {
        use game_engine::common::rts::WeaponSlotType;

        const COMMAND_OPTION_NEED_OBJECT_TARGET: u32 = 0x0000_000F;
        const NEED_TARGET_POS: u32 = 0x0000_0020;
        const ATTACK_OBJECTS_POSITION: u32 = 0x0000_1000;

        let command = definition.command.trim().to_ascii_uppercase();
        match command.as_str() {
            "STOP" => self.execute_stop(units),
            "SWITCH_WEAPON" => {
                if target.is_some() || location.is_some() {
                    return Ok(CommandResult::InvalidCommand);
                }
                let slot = match definition.weapon_slot {
                    WeaponSlotType::Primary => 0,
                    WeaponSlotType::Secondary => 1,
                    WeaponSlotType::Tertiary => 2,
                };
                // C++ Object.cpp:5421-5426: setWeaponLock(weaponSlot, LOCKED_PERMANENTLY)
                self.execute_set_weapon_lock(units, slot, 2)
            }
            "FIRE_WEAPON" => {
                let slot = match definition.weapon_slot {
                    WeaponSlotType::Primary => WeaponSlot::Primary,
                    WeaponSlotType::Secondary => WeaponSlot::Secondary,
                    WeaponSlotType::Tertiary => WeaponSlot::Tertiary,
                };
                let weapon_target = if let Some(tid) = target {
                    // C++ Object.cpp:5558-5588
                    if (definition.options_bits & COMMAND_OPTION_NEED_OBJECT_TARGET) == 0 {
                        return Ok(CommandResult::InvalidTarget);
                    }
                    if (definition.options_bits & ATTACK_OBJECTS_POSITION) != 0 {
                        let Some(pos) = self.game_logic.host_object(tid).map(|o| o.get_position()) else {
                            return Ok(CommandResult::InvalidTarget);
                        };
                        WeaponTarget::Location(pos)
                    } else {
                        WeaponTarget::Object(tid)
                    }
                } else if let Some(loc) = location {
                    // C++ Object.cpp:5678-5697
                    if (definition.options_bits & NEED_TARGET_POS) == 0 {
                        return Ok(CommandResult::InvalidLocation);
                    }
                    WeaponTarget::Location(loc)
                } else {
                    // C++ Object.cpp:5429-5444
                    if (definition.options_bits
                        & (COMMAND_OPTION_NEED_OBJECT_TARGET | NEED_TARGET_POS))
                        != 0
                    {
                        return Ok(CommandResult::InvalidCommand);
                    }
                    WeaponTarget::None
                };
                self.execute_weapon(units, &slot, definition.max_shots_to_fire, &weapon_target)
            }
            "OBJECT_UPGRADE" | "PLAYER_UPGRADE" => {
                // C++ Object.cpp:5447-5466
                if target.is_some() || location.is_some() || definition.upgrade.trim().is_empty() {
                    return Ok(CommandResult::InvalidCommand);
                }
                Ok(self.execute_queue_upgrade(units, &definition.upgrade))
            }
            "UNIT_BUILD" => {
                // C++ Object.cpp:5467-5476
                if target.is_some() || location.is_some() || definition.object.trim().is_empty() {
                    return Ok(CommandResult::InvalidCommand);
                }
                Ok(self.execute_queue_unit(units, &definition.object, 1))
            }
            "DOZER_CONSTRUCT" => {
                if target.is_some() || definition.object.trim().is_empty() {
                    return Ok(CommandResult::InvalidCommand);
                }
                if let Some(loc) = location {
                    // C++ Object.cpp:5674-5676: doCommandButtonAtPosition
                    self.execute_dozer_construct(units, &definition.object, loc, 0.0)
                } else {
                    // C++ Object.cpp:5468-5476: no-arg doCommandButton shares UNIT_BUILD arm
                    Ok(self.execute_queue_unit(units, &definition.object, 1))
                }
            }
            "HACK_INTERNET" => {
                // C++ Object.cpp:5477-5483
                if target.is_some() || location.is_some() {
                    return Ok(CommandResult::InvalidCommand);
                }
                self.execute_hack_internet(units)
            }
            "SELL" => {
                // C++ Object.cpp:5486-5488
                if target.is_some() || location.is_some() {
                    return Ok(CommandResult::InvalidCommand);
                }
                self.execute_sell_selected(units, self.current_player_id)
            }
            "ATTACK_MOVE" => {
                // C++ Object.cpp:5659-5665
                let Some(loc) = location else {
                    return Ok(CommandResult::InvalidLocation);
                };
                self.execute_attack_move(units, loc, definition.max_shots_to_fire)
            }
            "COMBATDROP" => {
                // C++ Object.cpp:5534-5539
                if let Some(tid) = target {
                    self.execute_combat_drop(units, &DropTarget::Object(tid))
                } else if let Some(loc) = location {
                    self.execute_combat_drop(units, &DropTarget::Location(loc))
                } else {
                    Ok(CommandResult::InvalidTarget)
                }
            }
            "HIJACK_VEHICLE" => {
                let Some(target) = target else {
                    return Ok(CommandResult::InvalidTarget);
                };
                self.execute_hijack(units, target)
            }
            "CONVERT_TO_CARBOMB" => {
                let Some(target) = target else {
                    return Ok(CommandResult::InvalidTarget);
                };
                self.execute_convert_carbomb(units, target)
            }
            "SABOTAGE_BUILDING" => {
                let Some(target) = target else {
                    return Ok(CommandResult::InvalidTarget);
                };
                self.execute_sabotage(units, target)
            }
            "SPECIAL_POWER"
            | "SPECIAL_POWER_FROM_SHORTCUT"
            | "SPECIAL_POWER_CONSTRUCT"
            | "SPECIAL_POWER_CONSTRUCT_FROM_SHORTCUT" => {
                let Some(template) = definition.special_power_template.as_deref() else {
                    return Ok(CommandResult::InvalidCommand);
                };
                let target = target
                    .map(PowerTarget::Object)
                    .or_else(|| location.map(PowerTarget::Location))
                    .unwrap_or(PowerTarget::None);
                let mut result = CommandResult::InvalidCommand;
                for &id in units {
                    let power = self.game_logic.host_object(id).and_then(|object| {
                        object
                            .thing()
                            .template
                            .special_power_modules
                            .iter()
                            .find(|module| module.special_power_template == template)
                            .and_then(|module| module.command_power.clone())
                    });
                    if let Some(power) = power {
                        result = if matches!(&target, PowerTarget::Location(_)) {
                            // Object::doCommandButtonAtPosition sets forced for CMD_FROM_SCRIPT.
                            self.execute_special_power_with_position_policy(
                                &[id],
                                &power,
                                &target,
                                true,
                            )?
                        } else {
                            self.execute_special_power(&[id], &power, &target)?
                        };
                    }
                }
                Ok(result)
            }
            _ => Ok(CommandResult::InvalidCommand),
        }
    }

    /// C++ AIGroup::groupDoCommandButtonUsingWaypoints residual.
    pub(crate) fn execute_do_command_button_using_waypoints(
        &mut self,
        units: &[ObjectId],
        button: &str,
        waypoints: &[Vec3],
    ) -> generals_sim::GameLogicResult<CommandResult> {
        use crate::command_system::{CommandType, command_type_from_button_name};

        if waypoints.is_empty() {
            return self.execute_do_command_button(units, button, None, None);
        }

        // C++ Object::doCommandButtonUsingWaypoints (Object.cpp:5737-5800):
        // require CAN_USE_WAYPOINTS; only GUI_COMMAND_SPECIAL_POWER with a
        // template acts. Unknown/AttackMove/Move/Guard must not invent a path.
        let definition = self.game_logic.command_definitions().find_command_button(button);
        let Some(definition) = definition else {
            return Ok(CommandResult::Success);
        };
        // C++ ControlBar.h: CAN_USE_WAYPOINTS = 0x00400000
        if !definition.options.can_use_waypoints
            && (definition.options_bits & 0x0040_0000) == 0
        {
            return Ok(CommandResult::Success);
        }
        let ct = command_type_from_button_name(button)
            .or_else(|| command_type_from_button_name(&definition.command));
        match ct {
            Some(CommandType::DoSpecialPower { .. })
            | Some(CommandType::DoSpecialPowerWithMetadata { .. }) => {
                // Authored special-power waypoint cast; reuse positional dispatch
                // at the final waypoint (script COMMAND_FIRED_BY_SCRIPT residual
                // is applied inside special-power admission).
                let last = *waypoints.last().unwrap();
                self.execute_do_command_button(units, button, Some(last), None)
            }
            _ => Ok(CommandResult::Success),
        }
    }

    /// C++ AIGroup::groupDoCommandButton / AtPosition / AtObject residual.
    pub(crate) fn execute_do_command_button(
        &mut self,
        units: &[ObjectId],
        button: &str,
        location: Option<Vec3>,
        target: Option<ObjectId>,
    ) -> generals_sim::GameLogicResult<CommandResult> {
        use crate::command_system::{
            CommandType, DropTarget, GuardTarget, ModifierKeys, PowerTarget,
            command_type_from_button_name,
        };

        if button.trim().is_empty() {
            return Ok(CommandResult::InvalidCommand);
        }
        // C++ Object.cpp:5395-5735 and AIUpdate.cpp:4826 dispatch on the
        // parsed `Command` field of the CommandButton, independently of the
        // button's definition name. Keep the immutable catalog borrow bounded
        // before executing commands.
        let definition = self
            .game_logic
            .command_definitions()
            .find_command_button(button);
        if let Some(definition) = definition {
            if Self::authored_command_is_cpp_do_command_button(&definition.command) {
                let result = self.execute_authored_command_button(
                    units,
                    &definition,
                    location,
                    target,
                )?;
                let is_special_power = matches!(
                    definition.command.trim().to_ascii_uppercase().as_str(),
                    "SPECIAL_POWER"
                        | "SPECIAL_POWER_FROM_SHORTCUT"
                        | "SPECIAL_POWER_CONSTRUCT"
                        | "SPECIAL_POWER_CONSTRUCT_FROM_SHORTCUT"
                );
                if !(is_special_power && result == CommandResult::InvalidCommand) {
                    return Ok(result);
                }
            }
        }
        let Some(mut ct) = command_type_from_button_name(button) else {
            return Ok(CommandResult::InvalidCommand);
        };

        match &mut ct {
            CommandType::MoveTo { destination, .. }
            | CommandType::AttackMoveTo { destination, .. }
            | CommandType::ForceMoveTo { destination }
            | CommandType::TightenToPosition { destination }
            | CommandType::OverrideSpecialPowerDestination {
                location: destination,
            } => {
                if let Some(loc) = location {
                    *destination = loc;
                }
            }
            CommandType::SetRallyPoint { location: loc } => {
                if let Some(p) = location {
                    *loc = p;
                }
            }
            CommandType::Guard { target: gt, .. } => {
                if let Some(tid) = target {
                    *gt = GuardTarget::Object(tid);
                } else if let Some(loc) = location {
                    *gt = GuardTarget::Position(loc);
                }
            }
            CommandType::Attack { target_id }
            | CommandType::ForceAttackObject { target_id }
            | CommandType::Enter { target_id }
            | CommandType::CaptureBuilding { target_id }
            | CommandType::Hijack { target_id }
            | CommandType::Repair { target_id }
            | CommandType::GetRepaired { target_id }
            | CommandType::GetHealed { target_id }
            | CommandType::Gather { target_id }
            | CommandType::SnipeVehicle { target_id } => {
                if let Some(tid) = target {
                    *target_id = tid;
                }
            }
            CommandType::ForceAttackGround { location: loc } => {
                if let Some(p) = location {
                    *loc = p;
                }
            }
            CommandType::DoSpecialPower { target: pt, .. } => {
                if let Some(tid) = target {
                    *pt = PowerTarget::Object(tid);
                } else if let Some(loc) = location {
                    *pt = PowerTarget::Location(loc);
                }
            }
            CommandType::CombatDrop { target: dt } => {
                if let Some(tid) = target {
                    *dt = DropTarget::Object(tid);
                } else if let Some(loc) = location {
                    *dt = DropTarget::Location(loc);
                }
            }
            CommandType::FollowWaypointPath { waypoints, .. } => {
                if let Some(loc) = location {
                    if waypoints.is_empty() {
                        waypoints.push(loc);
                    }
                }
            }
            CommandType::AttackArea { center, .. } => {
                if let Some(loc) = location {
                    *center = loc;
                }
            }
            CommandType::DozerConstruct { location: loc, .. } => {
                if let Some(p) = location {
                    *loc = p;
                }
            }
            _ => {}
        }

        let cmd = crate::command_system::GameCommand {
            command_type: ct,
            player_id: self.current_player_id,
            command_id: 0,
            timestamp: crate::platform::wall_time_now(),
            selected_units: units.to_vec(),
            modifier_keys: ModifierKeys::default(),
        };
        match self.execute_command(cmd) {
            Ok(r) => Ok(r),
            Err(error) => Err(generals_sim::GameLogicError::Configuration(error)),
        }
    }
}
