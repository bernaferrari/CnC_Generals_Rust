impl CnCGameEngine {
    /// C++ `TheInGameUI->getGUICommand()` option bits, or `None` when no
    /// GUI command is armed (force-attack then uses current-selection pick).
    pub(super) fn host_armed_gui_command_options(&self) -> Option<u32> {
        if let Some(kind) = self.orders.pending_map_command.as_ref() {
            return Some(kind.command_option_bits().unwrap_or(0));
        }
        #[cfg(feature = "game_client")]
        {
            if let Some(pending) = self
                .control.game_client
                .in_game_ui_subsystem()
                .expect("receiving InGameUI initialized")
                .get_pending_command()
            {
                return Some(pending.options);
            }
            if let Some(pending) = self
                .control.game_client
                .in_game_ui_subsystem()
                .expect("receiving InGameUI initialized")
                .get_pending_special_power()
            {
                return Some(pending.options);
            }
        }
        None
    }

    /// C++ `ControlBarCallback.cpp:251-261`: the radar executes an armed
    /// special power only when its button requires a target position.  Other
    /// armed GUI commands are deliberately not radar context commands.
    pub(super) fn pending_minimap_special_power_accepts_position(&self) -> bool {
        let Some(kind) = self.orders.pending_map_command.as_ref() else {
            return false;
        };
        matches!(
            kind,
            PendingMapCommand::SpecialPower(_) | PendingMapCommand::ShortcutSpecialPower { .. }
        ) && (self.pending_command_option_bits(kind) & Self::NEED_TARGET_POS) != 0
    }

    /// Prime the immutable host-side barrel-topology catalogue for every
    /// Object template actually present in a freshly loaded world.
    ///
    /// C++ asks each live Drawable for its current W3DModelDraw barrel count
    /// immediately before a shot. Main keeps GameLogic and WGPU ownership
    /// separate, so models are allowed to enter the shared AssetManager only
    /// at this successful world boundary; simulation then uses a cache-only
    /// query keyed by the current exact ModelCondition state. We prewarm all
    /// finite source Condition/Transition states for active templates so a
    /// later FIRING/DAMAGED/upgrade transition never opens an archive from a
    /// fixed combat step.
    fn prewarm_host_weapon_barrel_topologies_for_loaded_world(&mut self) {
        let template_names: Vec<String> = self
            .game_logic
            .host_objects()
            .registered_values()
            .map(|object| object.identity.template_name.trim())
            .filter(|name| !name.is_empty())
            .map(ToOwned::to_owned)
            .collect();
        if template_names.is_empty() {
            return;
        }
        let active_selections: Vec<(String, u128)> = self
            .game_logic
            .host_objects()
            .registered_values()
            .filter_map(|object| {
                let name = object.identity.template_name.trim();
                (!name.is_empty()).then(|| (name.to_string(), object.model_condition_bits))
            })
            .collect();

        let Ok(mut manager) = self.application.application_assets.lock() else {
            warn!("Weapon barrel topology prewarm skipped: asset manager mutex poisoned");
            return;
        };

        let source_stats =
            manager.prewarm_weapon_barrel_topology_models_for_objects(template_names.iter());
        let active_stats =
            manager.prewarm_weapon_barrel_topologies_for_object_conditions(active_selections);
        if source_stats.requested != 0 || active_stats.requested != 0 {
            debug!(
                "Prewarmed host W3D barrel topology: source requested={} hits={} resolved={} missing={}; active requested={} hits={} resolved={} missing={}",
                source_stats.requested,
                source_stats.cache_hits,
                source_stats.resolved,
                source_stats.missing,
                active_stats.requested,
                active_stats.cache_hits,
                active_stats.resolved,
                active_stats.missing,
            );
        }
    }

    pub(super) fn commit_pending_map_command(
        &mut self,
        location: glam::Vec3,
        target_object: Option<crate::game_logic::ObjectId>,
    ) {
        let Some(kind) = self.orders.pending_map_command.clone() else {
            return;
        };
        let player_id = self.current_player_id;
        // C++ resolves shortcut sources again when a target is chosen. This
        // is independent of the UI selection and rejects a vanished source.
        let selected = if let PendingMapCommand::ShortcutSpecialPower {
            command_name,
            power_name,
            ..
        } = &kind
        {
            match self
                .game_logic
                .shortcut_command_source(player_id, command_name, power_name)
            {
                Ok(Some(source)) => vec![source],
                Ok(None) | Err(_) => return,
            }
        } else {
            self.ui_selected_ids(player_id)
        };
        let allows_empty = matches!(kind, PendingMapCommand::PlaceBeacon);
        if selected.is_empty() && !allows_empty {
            return;
        }
        // C++ CommandXlat.cpp:1505-1629 — NEED_TARGET_* relationship nulls the
        // object; invalid DO_COMMAND leaves the GUI command armed.
        let filtered_target = self.filter_pending_map_target(&kind, target_object);
        if !self.pending_map_command_currently_valid(&kind, filtered_target) {
            // C++ CommandXlat.cpp:1505-1629 — invalid DO_COMMAND stays armed.
            return;
        }
        // Repeated Shift-clicks extend the same attack-move or repair
        // sequence. A normal click or explicit cancellation leaves targeting.
        let repeat = self.modern_shift_order() && matches!(kind,
            PendingMapCommand::AttackMove | PendingMapCommand::UnitAbility(PendingUnitAbility::Repair)
        );
        if !repeat {
            let _ = self.orders.pending_map_command.take();
            if let Some(ui) = self.control.game_client.in_game_ui_subsystem_mut() {
                ui.clear_attack_move_to_mode();
            }
            self.clear_radius_cursor_overlays();
        }
        // C++ GUICommandTranslator.cpp:471-473: keep selection for one
        // alternate-mouse blank LMB after a completed non-context GUI command.
        self.host_set_prevent_left_click_deselection(true);

        let command_type = match kind {
            PendingMapCommand::AttackMove => crate::command_system::CommandType::AttackMoveTo {
                destination: location,
                max_shots: -1,
            },
            PendingMapCommand::Guard(mode) => {
                if let Some(tid) = filtered_target {
                    crate::command_system::CommandType::Guard {
                        target: crate::command_system::GuardTarget::Object(tid),
                        mode,
                    }
                } else {
                    crate::command_system::CommandType::Guard {
                        target: crate::command_system::GuardTarget::Position(location),
                        mode,
                    }
                }
            }
            PendingMapCommand::SetRallyPoint => {
                crate::command_system::CommandType::SetRallyPoint { location }
            }
            PendingMapCommand::CombatDrop(combat_drop) => {
                let Some(command) = resolve_pending_combat_drop_command(
                    combat_drop.clone(),
                    location,
                    filtered_target,
                ) else {
                    self.orders.pending_map_command = Some(PendingMapCommand::CombatDrop(combat_drop));
                    return;
                };
                command
            }
            PendingMapCommand::SpecialPower(power_type)
            | PendingMapCommand::ShortcutSpecialPower { power_type, .. } => {
                let target = if let Some(tid) = filtered_target {
                    crate::command_system::PowerTarget::Object(tid)
                } else {
                    crate::command_system::PowerTarget::Location(location)
                };
                crate::command_system::CommandType::DoSpecialPower { power_type, target }
            }
            PendingMapCommand::Weapon(weapon) => {
                resolve_pending_weapon_command(weapon, location, filtered_target)
            }
            PendingMapCommand::PlaceBeacon => crate::command_system::CommandType::PlaceBeacon {
                location,
                text: String::new(),
            },
            PendingMapCommand::UnitAbility(ability) => {
                let Some(tid) = filtered_target else {
                    self.orders.pending_map_command = Some(PendingMapCommand::UnitAbility(ability));
                    return;
                };
                match ability {
                    PendingUnitAbility::Hijack => {
                        crate::command_system::CommandType::Hijack { target_id: tid }
                    }
                    PendingUnitAbility::Sabotage => {
                        crate::command_system::CommandType::Sabotage { target_id: tid }
                    }
                    PendingUnitAbility::CaptureBuilding => {
                        crate::command_system::CommandType::CaptureBuilding { target_id: tid }
                    }
                    PendingUnitAbility::SnipeVehicle => {
                        crate::command_system::CommandType::SnipeVehicle { target_id: tid }
                    }
                    PendingUnitAbility::PlantTimedDemoCharge => {
                        crate::command_system::CommandType::PlantTimedDemoCharge { target_id: tid }
                    }
                    PendingUnitAbility::PlantRemoteDemoCharge => {
                        crate::command_system::CommandType::PlantRemoteDemoCharge { target_id: tid }
                    }
                    PendingUnitAbility::StealCashHack => {
                        crate::command_system::CommandType::StealCashHack { target_id: tid }
                    }
                    PendingUnitAbility::DisableVehicleHack => {
                        crate::command_system::CommandType::DisableVehicleHack { target_id: tid }
                    }
                    PendingUnitAbility::HackerDisableBuilding => {
                        crate::command_system::CommandType::HackerDisableBuilding { target_id: tid }
                    }
                    PendingUnitAbility::DisguiseAsVehicle => {
                        crate::command_system::CommandType::DisguiseAsVehicle { target_id: tid }
                    }
                    PendingUnitAbility::PlantBoobyTrap => {
                        crate::command_system::CommandType::PlantBoobyTrap { target_id: tid }
                    }
                    PendingUnitAbility::ConvertToCarbomb => {
                        crate::command_system::CommandType::ConvertToCarbomb { target_id: tid }
                    }
                    PendingUnitAbility::Repair => {
                        crate::command_system::CommandType::Repair { target_id: tid }
                    }
                }
            }
        };
        self.host_admit_user_command(crate::command_system::GameCommand {
            command_type,
            player_id,
            command_id: 0,
            timestamp: crate::platform::wall_time_now(),
            selected_units: selected,
            modifier_keys: crate::command_system::ModifierKeys::default(),
        });
    }

    const NEED_TARGET_ENEMY_OBJECT: u32 = 0x0000_0001;
    const NEED_TARGET_NEUTRAL_OBJECT: u32 = 0x0000_0002;
    const NEED_TARGET_ALLY_OBJECT: u32 = 0x0000_0004;
    const NEED_TARGET_POS: u32 = 0x0000_0020;
    const NEED_OBJECT_TARGET: u32 = Self::NEED_TARGET_ENEMY_OBJECT
        | Self::NEED_TARGET_NEUTRAL_OBJECT
        | Self::NEED_TARGET_ALLY_OBJECT;

    fn filter_pending_map_target(
        &self,
        kind: &PendingMapCommand,
        target_object: Option<crate::game_logic::ObjectId>,
    ) -> Option<crate::game_logic::ObjectId> {
        let Some(tid) = target_object else {
            return None;
        };
        let options = self.pending_command_option_bits(kind);
        if options & Self::NEED_OBJECT_TARGET == 0 {
            return Some(tid);
        }
        if self.pending_target_relationship_allowed(options, tid) {
            Some(tid)
        } else {
            None
        }
    }

    fn pending_command_option_bits(&self, kind: &PendingMapCommand) -> u32 {
        if let Some(bits) = kind.command_option_bits() {
            return bits;
        }
        match kind {
            PendingMapCommand::SpecialPower(power) => special_power_pending_options(power),
            PendingMapCommand::UnitAbility(_) => {
                Self::NEED_TARGET_ENEMY_OBJECT
                    | Self::NEED_TARGET_NEUTRAL_OBJECT
                    | Self::NEED_TARGET_ALLY_OBJECT
            }
            _ => 0,
        }
    }

    fn pending_target_relationship_allowed(
        &self,
        options: u32,
        target: crate::game_logic::ObjectId,
    ) -> bool {
        let needs_enemy = options & Self::NEED_TARGET_ENEMY_OBJECT != 0;
        let needs_neutral = options & Self::NEED_TARGET_NEUTRAL_OBJECT != 0;
        let needs_ally = options & Self::NEED_TARGET_ALLY_OBJECT != 0;
        if !(needs_enemy || needs_neutral || needs_ally) {
            return true;
        }
        if let Some(hint) = self.presentation_target_hint(target) {
            if needs_enemy && hint.is_enemy_of_local {
                return true;
            }
            if needs_ally && hint.is_friendly_of_local {
                return true;
            }
            if needs_neutral && hint.is_neutral {
                return true;
            }
            return false;
        }
        if let Some(obj) = self.game_logic.host_object(target) {
            let local_team = self
                .last_presentation_frame
                .as_ref()
                .map(|f| f.local.team)
                .or(self.match_view.local_team)
                .unwrap_or(obj.team);
            if needs_ally && obj.team == local_team {
                return true;
            }
            if needs_neutral && obj.team == crate::game_logic::Team::Neutral {
                return true;
            }
            if needs_enemy && obj.team != local_team && obj.team != crate::game_logic::Team::Neutral
            {
                return true;
            }
        }
        false
    }

    fn pending_map_command_currently_valid(
        &self,
        kind: &PendingMapCommand,
        filtered_target: Option<crate::game_logic::ObjectId>,
    ) -> bool {
        let options = self.pending_command_option_bits(kind);
        let needs_object = options & Self::NEED_OBJECT_TARGET != 0;
        let needs_pos = options & Self::NEED_TARGET_POS != 0;
        match kind {
            PendingMapCommand::UnitAbility(_) => filtered_target.is_some(),
            PendingMapCommand::SpecialPower(_)
            | PendingMapCommand::ShortcutSpecialPower { .. }
            | PendingMapCommand::Weapon(_) => {
                if needs_object && !needs_pos {
                    filtered_target.is_some()
                } else {
                    true
                }
            }
            _ => true,
        }
    }

    pub(super) fn host_command_xlat_multiplayer_meta(&self) -> bool {
        self.host_is_in_multiplayer_game() && !self.presentation_or_boot_in_replay_game()
    }
}
