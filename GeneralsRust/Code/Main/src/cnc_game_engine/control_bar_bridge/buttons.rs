//! Validate button intent against the current presentation before emitting an order.
use super::*;
use crate::command_system::{PowerTarget, SpecialPowerType, special_power_type_from_template_name};

/// Data common to immediate and target-bearing button publications.
pub(super) struct Button {
    pub(super) name: String,
    pub(super) kind: LegacyCommandType,
    pub(super) options: u32,
    pub(super) slot: Option<u32>,
    pub(super) shots: Option<i32>,
    pub(super) player: u32,
    pub(super) selection: Vec<u32>,
}

struct CommandSelection {
    units: Vec<ObjectId>,
    shortcut: bool,
}

impl Button {
    fn prepare(&self, engine: &mut CnCGameEngine, placing: bool) -> bool {
        if !engine.host_control_bar_is_local_player(self.player) {
            return false;
        }
        if !placing && engine.orders.pending_structure_placement.is_some() {
            engine.cancel_structure_placement_from_ui();
        }
        true
    }

    /// Shortcut powers retain the player's current selection. For ordinary
    /// buttons, grey single-use commands before mirroring the vetted selection.
    fn admit(
        &self,
        engine: &mut CnCGameEngine,
        power: Option<&str>,
        allow_empty: bool,
    ) -> Result<CommandSelection, &'static str> {
        if let Some(power) = power
            && let Some(source) =
                engine
                    .game_logic
                    .shortcut_command_source(self.player, &self.name, power)?
        {
            return Ok(CommandSelection {
                units: vec![source],
                shortcut: true,
            });
        }
        let units = engine.local_bar_units(&self.selection);
        if units.is_empty() && !allow_empty {
            return Err("command has no local selectable selection");
        }
        if !units.is_empty() {
            engine.host_mark_single_use_command_if_needed(self.options, units.iter().copied());
            engine.host_set_selection(self.player, units.clone());
        }
        Ok(CommandSelection {
            units,
            shortcut: false,
        })
    }

    pub(super) fn direct(
        self,
        engine: &mut CnCGameEngine,
        object: Option<String>,
        sciences: Vec<String>,
        power: Option<String>,
        occupant: Option<u32>,
    ) -> Result<(), &'static str> {
        if !self.prepare(engine, false) {
            return Ok(());
        }
        match self.kind {
            LegacyCommandType::PurchaseScience => {
                let science_name = sciences
                    .into_iter()
                    .find(|name| {
                        !name.trim().is_empty()
                            && engine
                                .host_game_logic()
                                .player_can_purchase_science(self.player, name)
                    })
                    .ok_or("science button has no purchasable exact science")?;
                engine.queue_bar_command(
                    self.player,
                    Vec::new(),
                    HostCommand::PurchaseScience { science_name },
                );
                return Ok(());
            }
            LegacyCommandType::MetaSelectMatchingUnits => {
                return engine.select_matching_bar_units(self.player, object.as_deref());
            }
            _ => {}
        }

        let mut units = self
            .admit(engine, power.as_deref(), allows_empty_selection(self.kind))?
            .units;
        // MSG_EXIT identifies a single occupant. It precedes any power attached
        // to the button and must never be interpreted as MSG_EVACUATE.
        let command = if self.kind == LegacyCommandType::Exit {
            units = vec![engine.bar_exit_occupant(occupant)?];
            HostCommand::Exit
        } else if let Some(power_name) = power.as_deref() {
            self.immediate_power(engine, power_name, &units)?
        } else if self.kind == LegacyCommandType::DoAttackObject {
            // ControlBarCommandProcessing.cpp:799-808 forwards the slot and
            // shot budget for targetless FIRE_WEAPON. Demo has its own order.
            if self
                .name
                .eq_ignore_ascii_case("Demo_Command_TertiarySuicide")
            {
                HostCommand::DemoTertiarySuicide
            } else {
                targetless_weapon_command(self.slot, self.shots)?
            }
        } else {
            match direct_action(self.kind, &self.name, self.slot)? {
                DirectAction::Queue(command) => command,
                DirectAction::CancelConstruction => HostCommand::DozerCancelConstruct {
                    object_id: *units
                        .first()
                        .ok_or("construction cancellation requires a local selection")?,
                },
                DirectAction::ArmUnitAbility(ability) => {
                    engine.arm_pending_unit_ability(ability);
                    return Ok(());
                }
            }
        };
        engine.queue_bar_command(self.player, units, command);
        Ok(())
    }

    fn immediate_power(
        &self,
        engine: &CnCGameEngine,
        name: &str,
        units: &[ObjectId],
    ) -> Result<HostCommand, &'static str> {
        let key = power_key(name);
        if key.contains("remotecharge") && power_key(&self.name).contains("detonate") {
            return Ok(HostCommand::DetonateRemoteDemoCharges);
        }
        let power_type = if key == "specialabilitychangebattleplans" {
            battle_plan_from_options(self.options)
                .ok_or("battle-plan button has no single retail option bit")?
        } else {
            engine.admit_bar_power(name, units)?
        };
        Ok(HostCommand::DoSpecialPower {
            power_type,
            target: PowerTarget::None,
        })
    }

    pub(super) fn target(
        self,
        engine: &mut CnCGameEngine,
        target: HostControlBarTarget,
        physical: bool,
    ) -> Result<(), &'static str> {
        use HostControlBarTarget::*;
        let placing = matches!(target, DozerConstruct { .. } | SpecialPowerConstruct { .. });
        if !self.prepare(engine, placing) {
            return Ok(());
        }
        match target {
            Generic => {
                let action = generic_target_action(
                    self.kind,
                    &self.name,
                    self.slot,
                    self.options,
                    self.shots,
                )?;
                let allow_empty = matches!(action, TargetAction::PlaceBeacon);
                let selected = self.admit(engine, None, allow_empty)?;
                return engine.arm_bar_target(self.player, selected.units, action);
            }
            SpecialPower {
                special_power_name, ..
            } => {
                return self.arm_special_power(engine, special_power_name);
            }
            DozerConstruct { template_name } => {
                let selected = self.admit(engine, None, false)?;
                if template_name.trim().is_empty() {
                    return Err("dozer construction has no template name");
                }
                let dozer = selected
                    .units
                    .into_iter()
                    .find(|id| engine.ui_object_is_dozer(*id))
                    .ok_or("dozer construction requires a local live dozer or worker")?;
                if !engine.can_arm_bar_placement(dozer, &template_name) {
                    return Ok(());
                }
                engine.begin_structure_placement_from_ui(&template_name);
            }
            SpecialPowerConstruct {
                special_power_name,
                template_name,
                from_shortcut,
                ..
            } => {
                let power = from_shortcut.then_some(special_power_name.as_str());
                let selected = self.admit(engine, power, false)?;
                if !self.place_special_power(
                    engine,
                    &selected.units,
                    &special_power_name,
                    &template_name,
                )? {
                    return Ok(());
                }
            }
        }
        engine.note_bar_construction(physical);
        Ok(())
    }

    fn arm_special_power(
        self,
        engine: &mut CnCGameEngine,
        special_power_name: String,
    ) -> Result<(), &'static str> {
        let selected = self.admit(engine, Some(&special_power_name), false)?;
        if power_key(&special_power_name) == "specialabilityboobytrap" {
            engine.arm_pending_unit_ability(PendingUnitAbility::PlantBoobyTrap);
            return Ok(());
        }
        let power_type = engine.admit_bar_power(&special_power_name, &selected.units)?;
        let cursor = CnCGameEngine::radius_cursor_type_for_special_power(&power_type);
        let order = if selected.shortcut {
            PendingMapCommand::ShortcutSpecialPower {
                power_type,
                command_name: self.name,
                power_name: special_power_name,
                options: self.options,
            }
        } else {
            PendingMapCommand::SpecialPower(power_type)
        };
        engine.arm_bar_cursor(order, cursor);
        Ok(())
    }

    fn place_special_power(
        &self,
        engine: &mut CnCGameEngine,
        units: &[ObjectId],
        power: &str,
        template: &str,
    ) -> Result<bool, &'static str> {
        if template.trim().is_empty() {
            return Err("special-power construction has no target template");
        }
        if special_power_type_from_template_name(power).is_none() {
            return Err("special-power construction has no exact host power mapping");
        }
        let producer = *units
            .first()
            .ok_or("special-power construction has no receiving producer")?;
        if !engine.can_arm_bar_placement(producer, template) {
            return Ok(false);
        }
        engine.begin_structure_placement_from_ui_for_source(template, producer);
        if !engine.game_logic.arm_special_power_construction(
            producer,
            &self.name,
            power,
            self.options,
            template,
        ) {
            engine.cancel_structure_placement_from_ui();
            return Err("special-power construction button is not admitted for this producer");
        }
        Ok(true)
    }
}

impl CnCGameEngine {
    fn select_matching_bar_units(
        &mut self,
        player: u32,
        template: Option<&str>,
    ) -> Result<(), &'static str> {
        let name = template
            .filter(|name| !name.trim().is_empty())
            .ok_or("select-matching-units lacks an exact template name")?;
        let frame = self
            .last_presentation_frame
            .as_ref()
            .ok_or("select-matching-units requires an in-game presentation frame")?;
        let team = frame.local_team();
        let selected: Vec<_> = frame
            .objects
            .iter()
            .filter(|object| {
                object.team == team
                    && object.template_name.eq_ignore_ascii_case(name)
                    && UnitControlSystem::presentation_is_selectable(object)
            })
            .map(|object| object.id)
            .collect();
        if selected.is_empty() {
            return Err("select-matching-units found no local selectable matches");
        }
        self.host_set_selection(player, selected);
        Ok(())
    }

    // GameLogicDispatch.cpp:978-1004 uses m_containData.objectID for MSG_EXIT.
    fn bar_exit_occupant(&self, occupant: Option<u32>) -> Result<ObjectId, &'static str> {
        let id = ObjectId(
            occupant
                .filter(|id| *id != 0)
                .ok_or("EXIT requires occupant object id")?,
        );
        self.last_presentation_frame
            .as_ref()
            .and_then(|frame| {
                frame
                    .objects
                    .matching(id, |row| !row.destroyed && row.team == frame.local_team())
            })
            .map(|row| row.id)
            .ok_or("EXIT occupant is not a live local unit")
    }

    fn admit_bar_power(
        &self,
        name: &str,
        units: &[ObjectId],
    ) -> Result<SpecialPowerType, &'static str> {
        let power = special_power_type_from_template_name(name)
            .ok_or("unmapped exact SpecialPower name")?;
        if power == SpecialPowerType::HackerDisableBuilding
            && !self.host_control_bar_selection_has_ready_hacker_disable(units)
        {
            return Err("Hacker Disable Building requires a ready paired module");
        }
        Ok(power)
    }

    // ControlBarCommandProcessing.cpp:222-247 must report the original
    // CanMake message and EVA before either placement mode is entered.
    fn can_arm_bar_placement(&mut self, producer: ObjectId, template: &str) -> bool {
        let result = self.game_logic.can_make_unit_for_place(producer, template);
        !self.report_placement_can_make_failure(result)
    }

    fn note_bar_construction(&mut self, physical: bool) {
        self.host
            .interactive_playability
            .note_control_bar_construct_arm(self.host_control_bar_evidence_eligible(physical));
    }

    fn arm_bar_cursor(&mut self, order: PendingMapCommand, cursor: &str) {
        self.orders.pending_map_command = Some(order);
        self.arm_radius_cursor_for_pending(cursor);
    }

    fn arm_bar_target(
        &mut self,
        player: u32,
        units: Vec<ObjectId>,
        action: TargetAction,
    ) -> Result<(), &'static str> {
        use PendingMapCommand as Map;
        let (order, cursor) = match action {
            TargetAction::Weapon(weapon) => {
                // The retail option, never a button spelling, queues the detail
                // order before MSG_DO_WEAPON_AT_LOCATION.
                let clearing = weapon.uses_mine_clearing_weapon_set();
                if clearing {
                    self.queue_bar_command(
                        player,
                        units,
                        HostCommand::SetMineClearingDetail { enabled: true },
                    );
                }
                (
                    Map::Weapon(weapon),
                    if clearing {
                        "CLEARMINES"
                    } else {
                        "ATTACK_DAMAGE_AREA"
                    },
                )
            }
            TargetAction::UnitAbility(ability) => {
                self.arm_pending_unit_ability(ability);
                return Ok(());
            }
            TargetAction::AttackMove => {
                self.toggle_attack_move_from_ui();
                return Ok(());
            }
            TargetAction::Guard(mode) => (Map::Guard(mode), "GUARD_AREA"),
            TargetAction::SetRallyPoint => (Map::SetRallyPoint, "FRIENDLY_SPECIALPOWER"),
            TargetAction::CombatDrop(drop) => (Map::CombatDrop(drop), "COMBATDROP"),
            TargetAction::PlaceBeacon => {
                if !crate::command_executor::host_local_player_can_place_beacon(
                    &self.game_logic,
                    player,
                ) {
                    return Err("place beacon is disabled at MaxBeaconsPerPlayer");
                }
                (Map::PlaceBeacon, "RADAR")
            }
        };
        self.arm_bar_cursor(order, cursor);
        Ok(())
    }
}
