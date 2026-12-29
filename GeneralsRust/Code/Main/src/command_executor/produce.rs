//! Unit production queue and cancel.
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
    // === Production Commands ===

    pub(super) fn execute_queue_unit(
        &mut self,
        units: &[ObjectId],
        template_name: &str,
        quantity: u32,
    ) -> CommandResult {
        let mut queued = false;
        for &unit_id in units {
            for _ in 0..quantity {
                if !self.game_logic.enqueue_production_with_effects(
                    unit_id,
                    template_name.to_string(),
                    &mut self.ui,
                ) {
                    // No tick can release a bay, grant funds, or finish a
                    // prerequisite between attempts on the same producer.
                    // Emit one rejection and try the next factory.
                    break;
                }
                queued = true;
            }
        }
        if queued {
            CommandResult::Success
        } else {
            CommandResult::InvalidCommand
        }
    }

    pub(super) fn execute_cancel_unit(
        &mut self,
        units: &[ObjectId],
        template_name: &str,
    ) -> CommandResult {
        // Resolve empty name → unit production head residual (not PRODUCTION_UPGRADE).
        let resolved = if template_name.trim().is_empty() {
            units.iter().find_map(|&unit_id| {
                self.game_logic.host_object(unit_id).and_then(|obj| {
                    obj.work.building_data.as_ref().and_then(|b| {
                        b.production_queue
                            .iter()
                            .find(|i| !i.is_upgrade())
                            .map(|i| i.template_name.clone())
                    })
                })
            })
        } else {
            Some(template_name.to_string())
        };
        let Some(template_name) = resolved.filter(|s| !s.trim().is_empty()) else {
            return CommandResult::InvalidCommand;
        };
        let mut cancelled = false;
        for &unit_id in units {
            if self
                .game_logic
                .cancel_production(unit_id, template_name.clone())
            {
                cancelled = true;
            }
        }
        if cancelled {
            CommandResult::Success
        } else {
            CommandResult::InvalidCommand
        }
    }

    /// Cancel the exact production-queue slot admitted by the Control Bar.
    ///
    /// C++ `MSG_CANCEL_UNIT_CREATE` executes only from the logic-frame command
    /// list and resolves the clicked production identity inside
    /// `ProductionUpdate`; the host stores queue entries without stable retail
    /// production IDs, so the admitted positional identity is resolved here at
    /// command execution rather than at input time.
    pub(super) fn execute_cancel_production_at_index(
        &mut self,
        units: &[ObjectId],
        queue_index: u32,
    ) -> CommandResult {
        let queue_index = usize::try_from(queue_index).unwrap_or(usize::MAX);
        let mut cancelled = false;
        for &unit_id in units {
            if self
                .game_logic
                .cancel_production_at_index(unit_id, queue_index)
            {
                cancelled = true;
            }
        }
        if cancelled {
            CommandResult::Success
        } else {
            CommandResult::InvalidCommand
        }
    }

    pub(super) fn execute_promote_queued_unit(
        &mut self,
        units: &[ObjectId],
        index: u32,
        depth: u32,
        earlier: &str,
        later: &str,
    ) -> CommandResult {
        use crate::game_logic::GameMode;
        let [producer] = units else { return CommandResult::InvalidCommand };
        if !matches!(self.game_logic.game_mode(), GameMode::SinglePlayer | GameMode::Skirmish | GameMode::Replay)
            || self.game_logic.airfield_parking_capacity(*producer).is_some()
        {
            return CommandResult::InvalidCommand;
        }
        let moved = self.game_logic.host_object_mut(*producer)
            .filter(|o| o.owner_player_id == Some(self.current_player_id) && o.is_alive() && !o.status.sold)
            .and_then(|o| o.work.building_data.as_mut())
            .is_some_and(|b| b.promote_waiting_unit(index as usize, depth as usize, earlier, later));
        if moved { CommandResult::Success } else { CommandResult::InvalidCommand }
    }

    /// Pause or resume authoritative production when the logic-frame command
    /// executes.  This is a host extension with no retail C++ message, but its
    /// world-state effect follows the same player-command boundary.
    pub(super) fn execute_set_production_paused(
        &mut self,
        units: &[ObjectId],
        paused: bool,
    ) -> CommandResult {
        let mut changed = false;
        for &unit_id in units {
            if self.game_logic.set_production_paused(unit_id, paused) {
                changed = true;
            }
        }
        if changed {
            CommandResult::Success
        } else {
            CommandResult::InvalidCommand
        }
    }
}
