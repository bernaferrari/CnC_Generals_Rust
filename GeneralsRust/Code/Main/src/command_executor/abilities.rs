//! Hijack, sabotage, demo, hack, disguise, and similar abilities.
use super::{AIState, CommandExecutor, CommandResult, ObjectId, PendingSpecialAbility};

impl<'a> CommandExecutor<'a> {
    pub(super) fn execute_hack_internet(
        &mut self,
        units: &[ObjectId],
    ) -> generals_sim::GameLogicResult<CommandResult> {
        let mut any = false;
        for &unit_id in units {
            if self.game_logic.start_hacker_internet_hack(unit_id)? {
                any = true;
            }
        }
        Ok(if any {
            // C++ CommandXlat.cpp:654-658 MSG_INTERNET_HACK → PerUnitSound VoiceHackInternet.
            self.game_logic.queue_picked_unit_voice(
                units,
                crate::game_logic::audio_dispatch_impl::UnitVoiceSlot::HackInternet,
            );
            CommandResult::Success
        } else {
            CommandResult::InvalidCommand
        })
    }
}

impl CommandExecutor<'_> {
    /// Only actors that accepted the approach may start an ability. Finish
    /// path assignment for the group before invoking any ability callbacks.
    pub(super) fn execute_approach(
        &mut self,
        units: &[ObjectId],
        ability: PendingSpecialAbility,
    ) -> generals_sim::GameLogicResult<CommandResult> {
        use PendingSpecialAbility::*;
        let Some(target) = self.game_logic.approach_target(ability) else {
            return Ok(CommandResult::InvalidTarget);
        };
        let (goal, radius, target_id) = (target.get_position(), target.display.selection_radius, target.id);
        let mut accepted = Vec::new();
        for &id in units {
            if !self.game_logic.approach_actor(id, ability) {
                continue;
            }
            // A sniper already in range need not path into an occupied cell.
            let in_range = matches!(ability, SnipeVehicle { .. })
                && self.game_logic.host_object(id).is_some_and(|unit| {
                    unit.pilot_snipe_range().is_some_and(|range| {
                        crate::game_logic::host_hero_abilities::snipe_in_killpilot_range(
                            range,
                            unit.get_position(),
                            unit.display.selection_radius,
                            goal,
                            radius,
                        )
                    })
                });
            if !self
                .game_logic
                .unit_command_stop_moving_order_target(id, Some(target_id))?
            {
                continue;
            }
            if in_range || !self.path_to_goal_with_state(id, goal, AIState::SpecialAbility)? {
                // Disguise can start anywhere even when no path can be built.
                if !in_range && !matches!(ability, DisguiseAsVehicle { .. }) {
                    continue;
                }
                if !self
                    .game_logic
                    .unit_command_set_ai_state(id, AIState::SpecialAbility)?
                {
                    continue;
                }
            }
            accepted.push(id);
        }
        if accepted.is_empty() {
            return Ok(CommandResult::InvalidCommand);
        }
        for &id in &accepted {
            self.game_logic
                .queue_pending_special_ability_with_effects(id, ability, &mut self.ui);
        }
        if matches!(ability, SnipeVehicle { .. }) {
            self.game_logic.queue_picked_unit_voice(
                &accepted,
                crate::game_logic::audio_dispatch_impl::UnitVoiceSlot::SnipePilot,
            );
        }
        Ok(CommandResult::Success)
    }

    pub(crate) fn execute_hijack(
        &mut self,
        units: &[ObjectId],
        target_id: ObjectId,
    ) -> generals_sim::GameLogicResult<CommandResult> {
        self.execute_approach(units, PendingSpecialAbility::Hijack { target_id })
    }

    pub(super) fn execute_sabotage(
        &mut self,
        units: &[ObjectId],
        target_id: ObjectId,
    ) -> generals_sim::GameLogicResult<CommandResult> {
        self.execute_approach(units, PendingSpecialAbility::Sabotage { target_id })
    }

    pub(crate) fn execute_convert_carbomb(
        &mut self,
        units: &[ObjectId],
        target_id: ObjectId,
    ) -> generals_sim::GameLogicResult<CommandResult> {
        self.execute_approach(units, PendingSpecialAbility::CarBomb { target_id })
    }

    #[cfg(test)]
    pub(super) fn execute_snipe_vehicle(
        &mut self,
        units: &[ObjectId],
        target_id: ObjectId,
    ) -> generals_sim::GameLogicResult<CommandResult> {
        self.execute_approach(units, PendingSpecialAbility::SnipeVehicle { target_id })
    }

    pub(super) fn execute_steal_cash_hack(
        &mut self,
        units: &[ObjectId],
        target_id: ObjectId,
    ) -> generals_sim::GameLogicResult<CommandResult> {
        self.execute_approach(units, PendingSpecialAbility::StealCashHack { target_id })
    }

    pub(super) fn execute_disable_vehicle_hack(
        &mut self,
        units: &[ObjectId],
        target_id: ObjectId,
    ) -> generals_sim::GameLogicResult<CommandResult> {
        self.execute_approach(
            units,
            PendingSpecialAbility::DisableVehicleHack { target_id },
        )
    }

    pub(super) fn execute_capture_building(
        &mut self,
        units: &[ObjectId],
        target_id: ObjectId,
    ) -> generals_sim::GameLogicResult<CommandResult> {
        self.execute_capture_building_for_power(units, target_id, None)
    }

    /// Capture authority used both by the ordinary RMB action and an explicit
    /// capture SpecialPower command.  The optional kind prevents a caller
    /// from asking a Ranger command button to silently fire a different
    /// capture module on the same selection.
    pub(super) fn execute_capture_building_for_power(
        &mut self,
        units: &[ObjectId],
        target_id: ObjectId,
        required_power: Option<crate::game_logic::CapturePowerKind>,
    ) -> generals_sim::GameLogicResult<CommandResult> {
        let building_pos = match self.game_logic.host_object(target_id) {
            Some(building) => building.get_position(),
            None => return Ok(CommandResult::InvalidTarget),
        };

        let mut any = false;
        for &unit_id in units {
            if unit_id == target_id {
                continue;
            }

            let Some(power) = self
                .game_logic
                .host_object(unit_id)
                .and_then(|unit| unit.thing().template.capture.power.special_power_type())
            else {
                continue;
            };
            if required_power.is_some_and(|required| {
                crate::game_logic::CapturePowerKind::from_special_power_type(&power) != required
            }) || !self
                .game_logic
                .can_unit_capture_building(unit_id, target_id, true)
            {
                continue;
            }

            // C++ `initiateIntentToDoSpecialPower` records a capture intent
            // and approaches the target, but does not begin ReloadTime until
            // `SpecialAbilityUpdate::startPreparation` in StartAbilityRange.
            if !self
                .game_logic
                .unit_command_begin_capture(unit_id, target_id)
            {
                continue;
            }
            // `assign_unit_path` quite correctly returns false when the
            // source is already at the target's center.  That is an accepted
            // C++ capture order, not a path failure: keep its target and
            // explicitly enter Capturing so the state machine can apply the
            // authored StartAbilityRange on the next logic tick.
            let already_at_target = self
                .game_logic
                .host_object(unit_id)
                .is_some_and(|unit| unit.get_position().distance(building_pos) <= 0.1);
            if self.path_to_goal_with_state(unit_id, building_pos, AIState::Capturing)?
                || already_at_target
            {
                any = true;
            } else {
                self.game_logic
                    .unit_command_stop_moving_order_target(unit_id, None)?;
                let _ = self
                    .game_logic
                    .unit_command_set_ai_state(unit_id, AIState::Idle);
            }
        }
        Ok(if any {
            CommandResult::Success
        } else {
            CommandResult::InvalidCommand
        })
    }

    /// Colonel Burton: detonate all remote charges planted by selected units.
    /// Matches C++ SPECIAL_REMOTE_CHARGES no-target path (detonate special object list).
    pub(super) fn execute_detonate_remote_demo_charges(
        &mut self,
        units: &[ObjectId],
    ) -> generals_sim::GameLogicResult<CommandResult> {
        let producers: Vec<ObjectId> = units
            .iter()
            .copied()
            .filter(|id| {
                self.game_logic
                    .host_object(*id)
                    .map(|u| u.is_alive())
                    .unwrap_or(false)
            })
            .collect();
        if producers.is_empty() {
            return Ok(CommandResult::InvalidCommand);
        }
        let detonated = self
            .game_logic
            .detonate_remote_demo_charges_with_effects(&producers, &mut self.ui)?;
        Ok(if detonated > 0 {
            CommandResult::Success
        } else {
            CommandResult::InvalidCommand
        })
    }

    /// Demo SuicideBomb: intentional SUICIDED PlusFire detonation.
    ///
    /// Fail-closed: requires SuicideBomb CommandSetUpgrade residual tag.
    pub(super) fn execute_demo_tertiary_suicide(
        &mut self,
        units: &[ObjectId],
    ) -> generals_sim::GameLogicResult<CommandResult> {
        let mut any = false;
        for &unit_id in units {
            if self
                .game_logic
                .issue_demo_tertiary_suicide_with_effects(unit_id, &mut self.ui)?
            {
                any = true;
            }
        }
        Ok(if any {
            CommandResult::Success
        } else {
            CommandResult::InvalidCommand
        })
    }

    /// Disable-building residual (DISABLED_HACKED).
    /// SpecialAbilityHackerDisableBuilding / SpecialAbilityMicrowaveDisableBuilding.
    pub(super) fn execute_hacker_disable_building(
        &mut self,
        units: &[ObjectId],
        target_id: ObjectId,
    ) -> CommandResult {
        let mut any = false;
        for &unit_id in units {
            // C++ ActionManager authority is module- and readiness-based.
            // Do not derive HDB from the Hacker basename, nor consume its
            // reload at click time: the typed channel does so in
            // SpecialAbilityUpdate::startPreparation.
            if !self
                .game_logic
                .can_unit_hacker_disable_building(unit_id, target_id, true)
            {
                continue;
            }
            if !self
                .game_logic
                .unit_command_begin_hacker_disable_building(unit_id, target_id)
            {
                continue;
            }
            self.game_logic.queue_pending_special_ability_with_effects(
                unit_id,
                PendingSpecialAbility::HackerDisableBuilding { target_id },
                &mut self.ui,
            );
            any = true;
        }

        if any {
            CommandResult::Success
        } else {
            CommandResult::InvalidCommand
        }
    }

    pub(super) fn execute_switch_weapons(
        &mut self,
        units: &[ObjectId],
        slot: u8,
    ) -> generals_sim::GameLogicResult<CommandResult> {
        // C++ GameLogicDispatch.cpp:583-590 MSG_SWITCH_WEAPONS:
        // currentlySelectedGroup->setWeaponLockForGroup(weaponSlot, LOCKED_PERMANENTLY).
        let result = self.execute_set_weapon_lock(units, slot, 2)?;
        if result == CommandResult::Success {
            // C++ CommandXlat.cpp:474-493 / ControlBarCommandProcessing.cpp:788-792
            // pickAndPlay PerUnitSound Voice*WeaponMode for the locked slot (skip=true).
            let voice = match slot {
                0 => Some(crate::game_logic::audio_dispatch_impl::UnitVoiceSlot::PrimaryWeaponMode),
                1 => {
                    Some(crate::game_logic::audio_dispatch_impl::UnitVoiceSlot::SecondaryWeaponMode)
                }
                2 => {
                    Some(crate::game_logic::audio_dispatch_impl::UnitVoiceSlot::TertiaryWeaponMode)
                }
                _ => None,
            };
            if let Some(voice) = voice {
                self.game_logic.queue_picked_unit_voice(units, voice);
            }
        }
        Ok(result)
    }

    pub(super) fn execute_toggle_overcharge(&mut self, units: &[ObjectId]) -> CommandResult {
        let mut any = false;
        for &unit_id in units {
            if self.game_logic.toggle_overcharge_object(unit_id) {
                any = true;
            }
        }
        if any {
            CommandResult::Success
        } else {
            CommandResult::InvalidCommand
        }
    }
}
