/// C++ `CommandAvailability` reduced to plain values for the client control bar.
///
/// The enum order and names mirror `ControlBarCommand.cpp`; presentation maps
/// `NotReady` plus the inverse-clock percent separately because C++ draws that
/// clock as a side effect of availability evaluation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClientControlBarCommandAvailability {
    Hidden,
    Restricted,
    NotReady,
    CantAfford,
    Available,
    Active,
}

/// Upgrade facts copied from the client catalog into one owner-world query.
/// No `UpgradeTemplate` or catalog object crosses the logic/client boundary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientControlBarUpgradeInput {
    pub name: String,
    pub upgrade_type: crate::upgrade::UpgradeType,
    pub cost: Int,
    pub mask_bits: u128,
}

/// Command-button facts needed by `ControlBar::getCommandAvailability`.
///
/// C++ reads the button's immutable CommandButton.ini fields while evaluating
/// mutable object/player/module state. GameClient already owns those immutable
/// fields; this input carries only their plain values into the owning world.
#[derive(Clone, Debug, PartialEq)]
pub struct ClientControlBarCommandInput {
    pub command_type: crate::commands::command::CommandType,
    /// Exact GUI token (`DOZER_CONSTRUCT`, `UNIT_BUILD`, `PLAYER_UPGRADE`,
    /// `OBJECT_UPGRADE`, ...), needed because several GUI commands share one
    /// network `CommandType` in Rust.
    pub gui_command: String,
    pub options: u32,
    pub weapon_slot: crate::weapon::WeaponSlotType,
    pub sciences: Vec<crate::common::science::ScienceType>,
    /// Exact `Upgrade =` token. Owner worlds resolve this name in their own
    /// UpgradeCenter; `upgrade` is only the client-copied fallback for
    /// minimal harnesses whose owner catalog is not populated.
    pub upgrade_name: String,
    pub upgrade: Option<ClientControlBarUpgradeInput>,
    pub special_power: String,
    pub object_template_name: String,
    /// `(resource name, cost)` pairs parsed from the command button. Only the
    /// positive cash/money costs are used by C++ availability.
    pub purchase_cost: Vec<(String, Int)>,
}

/// Result of one owner-world `getCommandAvailability` evaluation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClientControlBarCommandAvailabilityResult {
    pub availability: ClientControlBarCommandAvailability,
    /// C++ `GadgetButtonDrawInverseClock` percent for fire-weapon and
    /// special-power `COMMAND_NOT_READY` results.
    pub inverse_clock_percent: Option<u8>,
}

/// Production queue entry snapshot for the client control bar.
///
/// C++ `ControlBar::populateBuildQueue` reads `ProductionUpdateInterface`
/// queue entries through the selected object. Only plain UI values cross the
/// logic/client boundary; the object, module, and production queue stay in
/// the owning world.
#[derive(Clone, Debug, PartialEq)]
pub struct ClientControlBarProductionEntry {
    pub template_name: String,
    pub production_type: generals_game_domain::primitives::ProductionType,
    pub progress: Real,
    pub cost: Int,
    pub build_time: UnsignedInt,
    pub queue_index: usize,
}

/// Production-module scan for one object in one admitted logic world.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClientControlBarProductionScan {
    /// C++ production interface presence. This is intentionally not "queue is
    /// nonempty": ControlBarCommand.cpp tests the interface before deciding
    /// whether the build-queue context owns the portrait.
    pub has_production_interface: bool,
    pub queue_size: usize,
    pub first_progress: Option<Real>,
    pub entries: Vec<ClientControlBarProductionEntry>,
}

/// Contain/garrison scan for one object in one admitted logic world.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClientControlBarContainScan {
    pub displayed_on_control_bar: bool,
    pub garrisonable: bool,
    pub max_capacity: usize,
    pub contain_max: Int,
    pub contain_count: UnsignedInt,
    pub pip_max: Int,
    pub pip_full: Int,
    pub contained_object_ids: Vec<ObjectID>,
}

/// Selected-object scan used by the exact-world control bar.
///
/// C++ `ControlBar::evaluateContextUI`, `setPortraitByObject`,
/// `populateStructureInventory`, and `populateMultiSelect` inspect the same
/// selected object through the game instance that owns the UI. This snapshot
/// carries only the plain values those branches consume. `locally_controlled`
/// is evaluated by comparing the object's controlling player ID with this
/// world's local player index (Object.cpp:1667-1672), never by asking a
/// process-active player list.
#[derive(Clone, Debug, PartialEq)]
pub struct ClientControlBarObjectScan {
    pub object_id: ObjectID,
    pub template_name: String,
    pub command_set_name: String,
    pub controlling_player_id: Option<UnsignedInt>,
    pub locally_controlled: bool,
    pub neutral_to_local_player: bool,
    pub sold: bool,
    pub under_construction: bool,
    pub ignored_in_gui: bool,
    pub show_portrait_when_controlled: bool,
    pub disabled_unmanned: bool,
    pub veterancy_level: VeterancyLevel,
    pub contain: Option<ClientControlBarContainScan>,
}

/// Occupant scan for structure-inventory portraits.
#[derive(Clone, Debug, PartialEq)]
pub struct ClientControlBarOccupantScan {
    pub object_id: ObjectID,
    pub template_name: String,
    pub button_image: String,
    pub veterancy_level: VeterancyLevel,
    pub can_rappel: bool,
}

/// Multi-select command-set scan for one selected object.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientControlBarCommandSetScan {
    pub object_id: ObjectID,
    pub ignored_in_gui: bool,
    pub sold: bool,
    pub command_set_name: String,
}

/// Plain rank/experience facts for the client control bar. No Player,
/// ScienceStore, CommandSet, or catalog object crosses the GameClient boundary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientPlayerRankExperience {
    pub skill_points: i32,
    pub skill_points_level_down: i32,
    pub skill_points_level_up: i32,
    pub rank_level: i32,
    pub science_purchase_points: i32,
    /// C++ `((skill - levelDown) * 100) / (levelUp - levelDown)` from
    /// ControlBar::updateContextPurchaseScience. A degenerate empty rank
    /// catalog reports 0 rather than dividing by zero in Rust.
    pub progress_percent: i32,
}

/// One evaluated purchase-science command row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientPurchaseScienceButton {
    pub command_name: String,
    pub science_type: crate::common::science::ScienceType,
    pub is_hidden: bool,
    pub is_enabled: bool,
    pub is_purchased: bool,
}

/// C++ `ControlBar::populatePurchaseScience` reduced to rows and scalar facts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientPurchaseSciencePresentation {
    pub available_points: i32,
    pub rank1_buttons: Vec<ClientPurchaseScienceButton>,
    pub rank3_buttons: Vec<ClientPurchaseScienceButton>,
    pub rank8_buttons: Vec<ClientPurchaseScienceButton>,
}

/// One observer-roster player scanned inside one admitted logic world.
///
/// C++ `ControlBar::populateObserverList` and
/// `ControlBar::populateObserverInfoWindow` read Player display/template,
/// money/energy, ScoreKeeper, and `Player::countObjects` values directly
/// (`ControlBarObserver.cpp:186-319`). This scan keeps Player and Object
/// access inside the owning world; only plain presentation values cross into
/// GameClient.
#[derive(Clone, Debug, PartialEq)]
pub struct ClientControlBarObserverPlayerScan {
    pub index: crate::player::PlayerIndex,
    pub observer: bool,
    pub human: bool,
    pub display_name: String,
    pub color: Color,
    pub enabled_image: String,
    pub flag_water_mark: String,
    pub money: Int,
    pub power_produced: Int,
    pub power_consumed: Int,
    pub num_units: Int,
    pub num_buildings: Int,
    pub units_killed: Int,
    pub units_lost: Int,
}

/// Observer roster/plain scalar input scanned from one admitted logic world.
///
/// `multiplayer` preserves the legacy Rust fallback's `GameLogic` game-mode
/// input for ownerless/headless clients. The fully admitted native Main path
/// separately supplies Recorder/GameInfo metadata through its receiving
/// roster; no such metadata is invented here.
#[derive(Clone, Debug, PartialEq)]
pub struct ClientControlBarObserverRosterScan {
    pub players: Vec<ClientControlBarObserverPlayerScan>,
    pub multiplayer: bool,
    pub frame: UnsignedInt,
}

/// Narrow control-bar roster/player lookup input pinned to one admitted logic
/// world.
///
/// C++ ControlBar shortcut and select-all paths read the local Player and then
/// scan that Player's team-member objects (`ControlBar.cpp`,
/// `ControlBarCommandProcessing.cpp`). This port keeps every Player, Team, and
/// Object lookup inside the captured world. Only booleans, counts, template
/// names, upgrade-mask bits, and object IDs cross into GameClient. Missing
/// local-player or roster data fails closed rather than consulting the
/// process-active player list.
#[derive(Clone)]
pub struct ClientControlBarRosterPort {
    stores: Arc<crate::system::engine_stores::WorldServices>,
}

impl ClientControlBarRosterPort {
    pub(crate) fn new(stores: Arc<crate::system::engine_stores::WorldServices>) -> Self {
        Self { stores }
    }

    /// This world's local player index, or `None` when no local player is set.
    pub fn local_player_index(&self) -> Option<crate::player::PlayerIndex> {
        let index = self
            .stores
            .players()
            .read()
            .ok()?
            .get_local_player_index();
        (index >= 0).then_some(index)
    }

    /// C++ `TheGameLogic->getFrame()` for this captured world. The value is
    /// scalar and safe to cross into presentation code.
    pub fn logic_frame(&self) -> UnsignedInt {
        self.stores.logic_frame()
    }

    /// Drain this world's queued script cameo-flash effects for its bound
    /// ControlBar. Ownership stays in the captured world; no process-wide UI
    /// runtime is consulted.
    pub fn take_cameo_flash_requests(&self) -> Vec<(String, i32)> {
        std::mem::take(
            &mut *self
                .stores
                .client_visuals()
                .cameo_flash_requests
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
        )
    }

    /// C++ `TheGameLogic->getGameMode()` for this captured world.
    pub fn game_mode(&self) -> Option<Int> {
        self.stores
            .game_logic_mutex()
            .lock()
            .ok()
            .map(|logic| logic.get_game_mode())
    }

    /// C++ `TheGameLogic->isInReplayGame()` for this captured world.
    pub fn is_replay_game(&self) -> Option<Bool> {
        self.game_mode()
            .map(|mode| mode == crate::system::game_logic::GAME_REPLAY)
    }

    /// C++ `TheGameLogic->isInMultiplayerGame()` for this captured world.
    pub fn is_multiplayer_game(&self) -> Option<Bool> {
        self.stores
            .game_logic_mutex()
            .lock()
            .ok()
            .map(|logic| logic.is_in_multiplayer_game())
    }

    /// C++ `TheScriptEngine->isGameEnding()` for this captured world. A world
    /// without an initialized script engine is not ending, matching the legacy
    /// accessor's false fallback.
    pub fn script_is_game_ending(&self) -> Bool {
        self.stores
            .scripts()
            .engine()
            .read()
            .ok()
            .and_then(|slot| slot.as_ref().map(|engine| engine.is_game_ending()))
            .unwrap_or(false)
    }

    fn with_local_player<R>(&self, f: impl FnOnce(&crate::player::Player) -> R) -> Option<R> {
        let index = self.local_player_index()?;
        let player = self.stores.players().read().ok()?.get_player(index)?.clone();
        let player = player.read().ok()?;
        Some(f(&player))
    }

    fn shortcut_ready_frame(
        object: &crate::object::Object,
        power: &dyn crate::modules::SpecialPowerModuleInterface,
        current_frame: UnsignedInt,
    ) -> UnsignedInt {
        let shared_ready_frame = power
            .get_special_power_template_full()
            .filter(|template| template.is_shared_n_sync())
            .and_then(|template| {
                object.with_controlling_player_mut(|player| {
                    player.get_or_start_special_power_ready_frame(&template)
                })
            });
        let mut ready_frame = power.get_ready_frame_with_owner_state(
            object.is_disabled(),
            current_frame,
            shared_ready_frame,
        );
        #[cfg(any(debug_assertions, feature = "internal", feature = "allow_debug_cheats"))]
        if TheGlobalData::get()
            .map(|global| !global.get_special_power_uses_delay())
            .unwrap_or(false)
        {
            ready_frame = 0;
        }
        if object.is_disabled() {
            ready_frame = UnsignedInt::MAX - 10;
        }
        ready_frame
    }

    /// Whether this world's local player exists and is active.
    pub fn local_player_is_active(&self) -> Option<bool> {
        self.with_local_player(|player| player.is_player_active())
    }

    /// The shortcut command-set name of this world's local player template.
    pub fn local_shortcut_command_set(&self) -> Option<String> {
        self.with_local_player(|player| {
            player
                .get_player_template()
                .map(|template| template.get_special_power_shortcut_command_set().to_string())
        })
        .flatten()
    }

    /// C++ `Player::getSide` for this world's local player. The client uses
    /// the result for `ControlBarSchemeManager::setControlBarSchemeByPlayer`.
    pub fn local_player_side_name(&self) -> Option<String> {
        self.with_local_player(|player| player.get_side().clone())
    }

    /// C++ local-template shortcut layout facts
    /// (`getSpecialPowerShortcutButtonCount`, `getSpecialPowerShortcutWinName`).
    pub fn local_shortcut_layout(&self) -> Option<(usize, String)> {
        self.with_local_player(|player| {
            player.get_player_template().map(|template| {
                (
                    template.get_special_power_shortcut_button_count().max(0) as usize,
                    template.get_special_power_shortcut_win_name().to_string(),
                )
            })
        })
        .flatten()
    }

    /// C++ rank/experience getters used by
    /// `ControlBar::updateContextPurchaseScience` (ControlBar.cpp).
    pub fn local_player_rank_experience(&self) -> Option<ClientPlayerRankExperience> {
        self.with_local_player(|player| {
            let skill_points = player.get_skill_points();
            let level_down = player.get_skill_points_level_down();
            let level_up = player.get_skill_points_level_up();
            let denominator = level_up.wrapping_sub(level_down);
            let progress_percent = if denominator == 0 {
                0
            } else {
                skill_points.wrapping_sub(level_down).wrapping_mul(100) / denominator
            };
            ClientPlayerRankExperience {
                skill_points,
                skill_points_level_down: level_down,
                skill_points_level_up: level_up,
                rank_level: player.get_rank_level(),
                science_purchase_points: player.get_science_purchase_points(),
                progress_percent,
            }
        })
    }

    fn purchase_science_rows_for_set(
        player: &crate::player::Player,
        store: &game_engine::common::rts::science::ScienceStore,
        set: &crate::command_button::CommandSet,
        row_count: usize,
    ) -> Vec<ClientPurchaseScienceButton> {
        const SCRIPT_ONLY_OPTION: u32 = 0x00080000;
        let placeholder = |is_hidden: bool| ClientPurchaseScienceButton {
            command_name: String::new(),
            science_type: game_engine::common::rts::science::SCIENCE_INVALID,
            is_hidden,
            is_enabled: false,
            is_purchased: false,
        };
        let mut rows = Vec::with_capacity(row_count);
        for index in 0..row_count {
            let Some(command) = set.get_command_button(index) else {
                // The C++ UI has fixed rank windows: an absent slot hides that
                // slot without shifting later slots upward.
                rows.push(placeholder(true));
                continue;
            };
            if (command.get_options_bits() & SCRIPT_ONLY_OPTION) != 0 {
                rows.push(placeholder(true));
                continue;
            }
            let Some(status) = command.evaluate_science_requirement_with_store(store, player) else {
                rows.push(placeholder(false));
                continue;
            };
            // C++ ControlBar.cpp populatePurchaseScience branches in this
            // exact order: script-disabled first, script-hidden second, then
            // normal prereq/cost/purchase/root-prereq evaluation. In
            // particular the generic purchase predicate's `cost > 0` rule is
            // not part of this UI enable test.
            let mut is_hidden = false;
            let mut is_enabled = false;
            let mut is_purchased = false;
            if status.disabled {
                // Already disabled by default; no additional state is set.
            } else if status.hidden {
                is_hidden = true;
            } else {
                is_enabled = !status.owned
                    && status.prereqs_met
                    && status.cost <= status.purchase_points;
                is_purchased = status.owned;
                is_hidden = !status.root_prereqs_met;
            }
            rows.push(ClientPurchaseScienceButton {
                command_name: command.get_name().to_string(),
                science_type: status.science,
                is_hidden,
                is_enabled,
                is_purchased,
            });
        }
        rows
    }

    /// C++ `ControlBar::populatePurchaseScience`: resolve the local player's
    /// template rank command sets, read this world's ScienceStore and evaluate
    /// hidden/enabled/purchased row state entirely in the owning logic world.
    /// Missing player/template/catalog data fails closed (`None`).
    pub fn purchase_science_presentation(&self) -> Option<ClientPurchaseSciencePresentation> {
        let index = self.local_player_index()?;
        let player = self.stores.players().read().ok()?.get_player(index)?.clone();
        let player = player.read().ok()?;
        let template = player.get_player_template()?;
        let names = [
            template.get_purchase_science_command_set_rank1().to_string(),
            template.get_purchase_science_command_set_rank3().to_string(),
            template.get_purchase_science_command_set_rank8().to_string(),
        ];
        if names.iter().any(String::is_empty) {
            return None;
        }
        let bridge = self.stores.control_bar_bridge().read().ok()?.clone()?;
        let set1 = bridge.find_command_set_by_name(&names[0])?;
        let set3 = bridge.find_command_set_by_name(&names[1])?;
        let set8 = bridge.find_command_set_by_name(&names[2])?;
        let store = self.stores.common().ini.rts_science.read();
        Some(ClientPurchaseSciencePresentation {
            available_points: player.get_science_purchase_points(),
            rank1_buttons: Self::purchase_science_rows_for_set(&player, &store, set1, 4),
            rank3_buttons: Self::purchase_science_rows_for_set(&player, &store, set3, 15),
            rank8_buttons: Self::purchase_science_rows_for_set(&player, &store, set8, 4),
        })
    }

    /// C++ `Player::hasScience` for `player_index`, falling back to the local
    /// player exactly as the legacy control-bar refresh path did. Both lookups
    /// are confined to this world's PlayerList.
    pub fn player_or_local_has_science(
        &self,
        player_index: crate::player::PlayerIndex,
        science: crate::common::science::ScienceType,
    ) -> Option<bool> {
        let players = self.stores.players().read().ok()?;
        let player = players
            .get_player(player_index)
            .cloned()
            .or_else(|| players.get_local_player().cloned())?;
        drop(players);
        let player = player.read().ok()?;
        Some(player.has_science(science))
    }

    /// C++ `Player::hasScience` for this world's local player.
    pub fn local_player_has_science(&self, science: crate::common::science::ScienceType) -> Option<bool> {
        self.with_local_player(|player| player.has_science(science))
    }

    /// C++ `Player::hasUpgradeComplete` reduced to plain mask bits before it
    /// crosses the client boundary. GameClient supplies the bits of the
    /// catalog template it already holds; no UpgradeTemplate object crosses.
    pub fn local_player_has_completed_upgrade_mask(&self, mask_bits: u128) -> Option<bool> {
        self.with_local_player(|player| {
            (player.get_completed_upgrade_mask().bits() & mask_bits) != 0
        })
    }

    /// C++ `Player::hasAnyShortcutSpecialPower`, evaluated in C++
    /// `Player::iterateObjects` roster order for this world's local player.
    /// Order does not affect this boolean, but using the roster is what makes
    /// ownership exact when several same-index worlds are live.
    pub fn has_any_shortcut_special_power(&self) -> Option<bool> {
        let index = self.local_player_index()?;
        let roster = self.stores.player_roster();
        let mut found = false;
        roster.iterate_player_objects_in_cpp_order(index, |_id, object| {
            if found
                || object.test_status(crate::common::ObjectStatusTypes::UnderConstruction)
                || object.test_status(crate::common::ObjectStatusTypes::Sold)
                || object.is_effectively_dead()
                || !object.has_any_special_power()
            {
                return;
            }
            let mut handle = match object.find_any_shortcut_special_power_module_interface() {
                Some(handle) => handle,
                None => return,
            };
            let mut lease = match handle.access() {
                Ok(lease) => lease,
                Err(_) => return,
            };
            if lease
                .get_special_power_module_interface_const()
                .map(|power| !power.is_script_only())
                .unwrap_or(false)
            {
                found = true;
            }
        })?;
        Some(found)
    }

    /// C++ `Player::countReadyShortcutSpecialPowersOfType` for this world's
    /// local player. The scan follows exact roster/team/member order and the
    /// C++ shared-N-sync branch; only the count crosses the client boundary.
    pub fn count_ready_shortcut_special_powers(
        &self,
        power_type: crate::object::special_power_types::SpecialPowerType,
    ) -> Option<Int> {
        let index = self.local_player_index()?;
        let roster = self.stores.player_roster();
        let current_frame = self.stores.logic_frame();
        let mut count = 0;
        roster.iterate_player_objects_in_cpp_order(index, |_id, object| {
            if object.test_status(crate::common::ObjectStatusTypes::UnderConstruction)
                || object.test_status(crate::common::ObjectStatusTypes::Sold)
                || object.is_effectively_dead()
                || !object.has_special_power(power_type)
            {
                return;
            }
            let mut handle = match object.find_special_power_module_interface(power_type) {
                Some(handle) => handle,
                None => return,
            };
            let mut lease = match handle.access() {
                Ok(lease) => lease,
                Err(_) => return,
            };
            let Some(power) = lease.get_special_power_module_interface_const() else {
                return;
            };
            if power.is_script_only() {
                return;
            }
            let is_shared_n_sync = power
                .get_special_power_template_full()
                .map(|template| template.is_shared_n_sync())
                .unwrap_or(false);
            // C++ doCountSpecialPowersReady caps shared-N-sync powers after
            // the first ready one; they do not stack on the shortcut button.
            if is_shared_n_sync && count == 1 {
                return;
            }
            if Self::shortcut_ready_frame(object, power, current_frame) < current_frame {
                count += 1;
            }
        })?;
        Some(count)
    }

    /// C++ `Player::findMostReadyShortcutSpecialPowerOfType`, exact-world form.
    /// The first object whose ready frame is before this world's logic frame
    /// wins immediately; otherwise the lowest future ready frame wins.
    pub fn most_ready_shortcut_object(
        &self,
        power_type: crate::object::special_power_types::SpecialPowerType,
    ) -> Option<ObjectID> {
        let index = self.local_player_index()?;
        let roster = self.stores.player_roster();
        let current_frame = self.stores.logic_frame();
        let mut best: Option<(ObjectID, UnsignedInt)> = None;
        let mut found_ready_now = false;
        roster.iterate_player_objects_in_cpp_order(index, |id, object| {
            if found_ready_now {
                return;
            }
            if object.test_status(crate::common::ObjectStatusTypes::UnderConstruction)
                || object.test_status(crate::common::ObjectStatusTypes::Sold)
                || object.is_effectively_dead()
                || !object.has_special_power(power_type)
            {
                return;
            }
            let mut handle = match object.find_special_power_module_interface(power_type) {
                Some(handle) => handle,
                None => return,
            };
            let mut lease = match handle.access() {
                Ok(lease) => lease,
                Err(_) => return,
            };
            let Some(power) = lease.get_special_power_module_interface_const() else {
                return;
            };
            if power.is_script_only() {
                return;
            }
            let ready_frame = Self::shortcut_ready_frame(object, power, current_frame);
            if ready_frame < current_frame {
                best = Some((id, ready_frame));
                found_ready_now = true;
            } else if best
                .as_ref()
                .is_none_or(|(_, best_frame)| ready_frame < *best_frame)
            {
                best = Some((id, ready_frame));
            }
        })?;
        best.map(|(id, _)| id)
    }

    /// C++ `Player::findAnyExistingObjectWithThingTemplate` for this world's
    /// local player. Equivalence is the template-name equivalence used by the
    /// Rust ThingTemplate implementation; object/template handles stay inside
    /// the logic world.
    pub fn local_player_has_object_template(&self, template_name: &str) -> Option<bool> {
        let index = self.local_player_index()?;
        let template = TheThingFactory::find_template_in(self.stores.common(), template_name)?;
        let roster = self.stores.player_roster();
        let mut found = false;
        roster.iterate_player_objects_in_cpp_order(index, |_id, object| {
            if found
                || object.test_status(crate::common::ObjectStatusTypes::UnderConstruction)
                || object.test_status(crate::common::ObjectStatusTypes::Sold)
                || object.is_effectively_dead()
            {
                return;
            }
            if object.get_template().is_equivalent_to(template.as_ref()) {
                found = true;
            }
        })?;
        Some(found)
    }

    /// Object IDs used by C++ `GUI_COMMAND_SELECT_ALL_UNITS_OF_TYPE`, in exact
    /// C++ player/team/member visitation order. C++ accepts any member whose
    /// template is equivalent; it intentionally does not apply the dead /
    /// under-construction / sold filters used by availability scans.
    pub fn local_player_object_ids_with_template(
        &self,
        template_name: &str,
    ) -> Option<Vec<ObjectID>> {
        let index = self.local_player_index()?;
        let template = TheThingFactory::find_template_in(self.stores.common(), template_name)?;
        let roster = self.stores.player_roster();
        let mut ids = Vec::new();
        roster.iterate_player_objects_in_cpp_order(index, |id, object| {
            if object.get_template().is_equivalent_to(template.as_ref()) {
                ids.push(id);
            }
        })?;
        Some(ids)
    }

    fn object_relationship_to_local(&self, object_player_id: Option<UnsignedInt>) -> Option<Relationship> {
        let local_index = self.local_player_index()?;
        let object_index = object_player_id? as crate::player::PlayerIndex;
        let players = self.stores.players().read().ok()?;
        let local = players.get_player(local_index).cloned()?;
        let other = players.get_player(object_index).cloned()?;
        drop(players);
        let local = local.read().ok()?;
        let other = other.read().ok()?;
        Some(local.get_relationship(&other))
    }

    /// Scan one object in exactly this world for control-bar context,
    /// inventory, portrait, and multi-select decisions. Missing objects and
    /// poisoned compatibility locks fail closed; no process-active registry
    /// or object is consulted.
    pub fn control_bar_object_scan(&self, id: ObjectID) -> Option<ClientControlBarObjectScan> {
        let object = self.stores.object_registry().get_object(id)?;
        let object = object.read().ok()?;
        let controlling_player_id = object.get_controlling_player_id();
        let local_index = self.local_player_index();
        let locally_controlled = controlling_player_id
            .map(|controller| Some(controller as crate::player::PlayerIndex) == local_index)
            .unwrap_or(false);
        let neutral_to_local_player = matches!(
            self.object_relationship_to_local(controlling_player_id),
            Some(Relationship::Neutral)
        );
        let contain = object.get_contain().and_then(|contain| {
            contain.lock().ok().map(|guard| {
                let (pip_max, pip_full, _) = guard.get_container_pips_to_show();
                ClientControlBarContainScan {
                    displayed_on_control_bar: guard.is_displayed_on_control_bar(),
                    garrisonable: guard.is_garrisonable(),
                    max_capacity: guard.get_max_capacity(),
                    contain_max: guard.get_contain_max(),
                    contain_count: guard.get_contain_count(),
                    pip_max,
                    pip_full,
                    contained_object_ids: guard.get_contained_objects().into_owned(),
                }
            })
        });
        Some(ClientControlBarObjectScan {
            object_id: id,
            template_name: object.get_template_name().to_string(),
            command_set_name: object.get_command_set_string().to_string(),
            controlling_player_id,
            locally_controlled,
            neutral_to_local_player,
            sold: object.test_status(crate::common::ObjectStatusTypes::Sold),
            under_construction: object
                .test_status(crate::common::ObjectStatusTypes::UnderConstruction),
            ignored_in_gui: object.is_kind_of(KindOf::IgnoredInGui),
            show_portrait_when_controlled: object
                .is_kind_of(KindOf::ShowPortraitWhenControlled),
            disabled_unmanned: object
                .is_disabled_by_type(DisabledType::DisabledUnmanned),
            veterancy_level: object.get_veterancy_level(),
            contain,
        })
    }

    /// True when this exact world has a readable object with `id`.
    pub fn control_bar_object_exists(&self, id: ObjectID) -> bool {
        self.stores.object_registry().with_object(id, |_| ()).is_some()
    }

    /// Occupant portraits resolved in this object's own world. Occupants that
    /// are absent from the same registry keep their ID with empty visual data,
    /// matching the legacy caller's fail-closed placeholder behavior.
    pub fn control_bar_contained_occupants(
        &self,
        container_id: ObjectID,
    ) -> Option<Vec<ClientControlBarOccupantScan>> {
        let scan = self.control_bar_object_scan(container_id)?;
        let ids = scan.contain?.contained_object_ids;
        let mut occupants = Vec::with_capacity(ids.len());
        for id in ids {
            let occupant = self
                .stores
                .object_registry()
                .with_object(id, |object| ClientControlBarOccupantScan {
                    object_id: id,
                    template_name: object.get_template_name().to_string(),
                    // The logic ThingTemplate trait does not expose cached UI art;
                    // GameClient resolves this exact template name through its
                    // immutable image catalog. Keeping the field empty preserves
                    // the legacy fail-closed placeholder when no art resolves.
                    button_image: String::new(),
                    veterancy_level: object.get_veterancy_level(),
                    can_rappel: object.is_kind_of(KindOf::CanRappel),
                })
                .unwrap_or(ClientControlBarOccupantScan {
                    object_id: id,
                    template_name: String::new(),
                    button_image: String::new(),
                    veterancy_level: VeterancyLevel::Regular,
                    can_rappel: false,
                });
            occupants.push(occupant);
        }
        Some(occupants)
    }

    /// Command-set facts for the multi-select intersection scan, resolved in
    /// this world for each requested ID. Missing/unreadable objects are
    /// omitted exactly as the legacy registry scan omitted them.
    pub fn control_bar_command_set_scans(
        &self,
        object_ids: &[ObjectID],
    ) -> Vec<ClientControlBarCommandSetScan> {
        object_ids
            .iter()
            .filter_map(|&id| {
                self.stores.object_registry().with_object(id, |object| {
                    ClientControlBarCommandSetScan {
                        object_id: id,
                        ignored_in_gui: object.is_kind_of(KindOf::IgnoredInGui),
                        sold: object.test_status(crate::common::ObjectStatusTypes::Sold),
                        command_set_name: object.get_command_set_string().to_string(),
                    }
                })
            })
            .collect()
    }

    /// Production-module scan for one object in exactly this world. `None`
    /// means the object itself is missing/unreadable; `has_production_interface`
    /// distinguishes an existing non-producer from a producer.
    pub fn control_bar_production_scan(
        &self,
        id: ObjectID,
    ) -> Option<ClientControlBarProductionScan> {
        self.stores.object_registry().with_object(id, |object| {
            for mut module in object.get_behavior_modules() {
                if let Ok(mut guard) = module.access() {
                    if let Some(production) = guard.get_production_update_interface() {
                        let entries = production
                            .get_queue_entries()
                            .into_iter()
                            .map(|entry| {
                                let progress = entry.progress();
                                ClientControlBarProductionEntry {
                                    template_name: entry.template_name,
                                    production_type: entry.production_type,
                                    progress,
                                    cost: entry.cost,
                                    build_time: entry.build_time,
                                    queue_index: entry.queue_index,
                                }
                            })
                            .collect::<Vec<_>>();
                        return ClientControlBarProductionScan {
                            has_production_interface: true,
                            queue_size: production.get_queue_size(),
                            first_progress: Some(production.get_production_progress()),
                            entries,
                        };
                    }
                }
            }
            ClientControlBarProductionScan::default()
        })
    }

    /// Pause/resume the first production interface on exactly this world's object.
    pub fn control_bar_set_production_paused(&self, id: ObjectID, paused: bool) -> bool {
        self.stores
            .object_registry()
            .with_object(id, |object| {
                for mut module in object.get_behavior_modules() {
                    let Ok(mut guard) = module.access() else {
                        continue;
                    };
                    let Some(production) = guard.get_production_update_interface() else {
                        continue;
                    };
                    if paused {
                        production.pause_production();
                    } else {
                        production.resume_production();
                    }
                    return true;
                }
                false
            })
            .unwrap_or(false)
    }

    /// Cancel one production queue index on exactly this world's object.
    pub fn control_bar_cancel_production(&self, id: ObjectID, production_id: UnsignedInt) -> bool {
        self.stores
            .object_registry()
            .with_object(id, |object| {
                let queue_index = production_id as usize;
                for mut module in object.get_behavior_modules() {
                    let Ok(mut guard) = module.access() else {
                        continue;
                    };
                    let Some(production) = guard.get_production_update_interface() else {
                        continue;
                    };
                    let _ = production.cancel_production(queue_index);
                    return true;
                }
                false
            })
            .unwrap_or(false)
    }

    const CONTROL_BAR_MAX_BUILD_QUEUE_BUTTONS: usize = 9;
    const CONTROL_BAR_NEED_UPGRADE: u32 = 0x00000040;
    const CONTROL_BAR_NOT_QUEUEABLE: u32 = 0x00010000;
    const CONTROL_BAR_IGNORES_UNDERPOWERED: u32 = 0x00100000;
    const CONTROL_BAR_USES_MINE_CLEARING_WEAPONSET: u32 = 0x00200000;
    const CONTROL_BAR_MUST_BE_STOPPED: u32 = 0x00800000;
    const CONTROL_BAR_OPTION_ONE: u32 = 0x00002000;
    const CONTROL_BAR_OPTION_TWO: u32 = 0x00004000;
    const CONTROL_BAR_OPTION_THREE: u32 = 0x00008000;

    fn control_bar_input_upgrade_template(
        input: &ClientControlBarUpgradeInput,
    ) -> crate::upgrade::UpgradeTemplate {
        let mut template = crate::upgrade::UpgradeTemplate::new(AsciiString::from(input.name.as_str()));
        template.set_upgrade_type(input.upgrade_type);
        template.set_cost(input.cost);
        template.friend_set_upgrade_mask(crate::upgrade::UpgradeMask::from_bits_retain(input.mask_bits));
        template
    }


    fn control_bar_resolved_upgrade_template(
        &self,
        input: &ClientControlBarCommandInput,
    ) -> Option<crate::upgrade::UpgradeTemplate> {
        if input.upgrade_name.is_empty() {
            return None;
        }
        if let Some(template) = self
            .stores
            .common()
            .system
            .upgrade_center_lifetime
            .read()
            .ok()
            .and_then(|center| center.find_upgrade(input.upgrade_name.as_str()))
        {
            return Some((*template).clone());
        }
        input
            .upgrade
            .as_ref()
            .map(Self::control_bar_input_upgrade_template)
    }

    fn control_bar_resolved_portrait_upgrade_template(
        &self,
        input: &ClientControlBarUpgradeInput,
    ) -> Option<crate::upgrade::UpgradeTemplate> {
        if input.name.is_empty() {
            return None;
        }
        if let Some(template) = self
            .stores
            .common()
            .system
            .upgrade_center_lifetime
            .read()
            .ok()
            .and_then(|center| center.find_upgrade(input.name.as_str()))
        {
            return Some((*template).clone());
        }
        Some(Self::control_bar_input_upgrade_template(input))
    }

    /// C++ `ControlBar::setPortraitByObject` upgrade completion test for one
    /// authored cameo: object `hasUpgrade` first, then the controlling player's
    /// `hasUpgradeComplete` (ControlBar.cpp:2618-2654). Only the boolean
    /// crosses into GameClient; the object, player, and upgrade template stay
    /// in this owning world. The client-copied mask input is used only when a
    /// minimal owner world has no catalog copy, matching the documented
    /// ownerless harness compatibility pattern.
    pub fn control_bar_portrait_upgrade_complete(
        &self,
        id: ObjectID,
        input: &ClientControlBarUpgradeInput,
    ) -> Option<bool> {
        let object = self.stores.object_registry().get_object(id)?;
        let object = object.read().ok()?;
        let upgrade = self.control_bar_resolved_portrait_upgrade_template(input)?;
        if object.has_upgrade(&upgrade) {
            return Some(true);
        }
        let player_complete = object
            .get_controlling_player()
            .and_then(|player| {
                player
                    .read()
                    .ok()
                    .map(|player| player.has_upgrade_complete(&upgrade))
            })
            .unwrap_or(false);
        Some(player_complete)
    }

    fn control_bar_with_production<R>(
        object: &crate::object::Object,
        f: impl FnOnce(&dyn crate::modules::ProductionUpdateInterface) -> R,
    ) -> Option<R> {
        let mut behavior = object.get_production_update_interface()?;
        let mut guard = behavior.access().ok()?;
        let production = guard.get_production_update_interface()?;
        Some(f(production))
    }

    fn control_bar_command_evaluable_when_disabled(
        command_type: crate::commands::command::CommandType,
    ) -> bool {
        use crate::commands::command::CommandType;
        matches!(
            command_type,
            CommandType::Sell
                | CommandType::Evacuate
                | CommandType::Exit
                | CommandType::RemoveBeacon
                | CommandType::SetRallyPoint
                | CommandType::DoStop
                | CommandType::SwitchWeapons
        )
    }

    fn control_bar_player(
        stores: &Arc<crate::system::engine_stores::WorldServices>,
        object: &crate::object::Object,
        fallback_player_index: crate::player::PlayerIndex,
    ) -> Option<Arc<RwLock<crate::player::Player>>> {
        let index = object
            .get_controlling_player_id()
            .map(|id| id as crate::player::PlayerIndex)
            .unwrap_or(fallback_player_index);
        let players = stores.players().read().ok()?;
        players.get_player(index).cloned()
    }

    fn control_bar_player_is_computer(player: &Arc<RwLock<crate::player::Player>>) -> bool {
        player
            .read()
            .map(|player| player.get_player_type() == crate::player::PlayerType::Computer)
            .unwrap_or(false)
    }

    /// C++ ControlBarCommand.cpp:1112-1122 / 1170-1178. The template lookup is
    /// deliberately in this world's Common ThingFactory namespace.
    fn control_bar_buildable_hidden(
        &self,
        object_template_name: &str,
        player: &Arc<RwLock<crate::player::Player>>,
    ) -> bool {
        if object_template_name.is_empty() {
            return false;
        }
        let Some(template) = TheThingFactory::find_template_in(self.stores.common(), object_template_name) else {
            return false;
        };
        let Some(status) = template.get_buildable_status() else {
            return false;
        };
        match status {
            game_engine::common::thing::BuildableStatus::No => true,
            game_engine::common::thing::BuildableStatus::OnlyByAi => {
                !Self::control_bar_player_is_computer(player)
            }
            _ => false,
        }
    }

    fn control_bar_required_sciences_owned(
        player: &Arc<RwLock<crate::player::Player>>,
        sciences: &[crate::common::science::ScienceType],
    ) -> bool {
        let Ok(player) = player.read() else {
            return false;
        };
        sciences.iter().all(|science| player.has_science(*science))
    }

    fn control_bar_active_battle_plan(
        object: &crate::object::Object,
    ) -> Option<crate::object::behavior::battle_plan_update::BattlePlanStatus> {
        for mut module in object.get_behavior_modules() {
            let Ok(guard) = module.access() else {
                continue;
            };
            if let Some(plan) = guard
                .as_any()
                .downcast_ref::<crate::object::behavior::battle_plan_update::BattlePlanUpdateModule>()
            {
                return Some(plan.active_battle_plan());
            }
        }
        None
    }

    fn control_bar_hacking_packing_or_unpacking(object: &crate::object::Object) -> bool {
        let Some(ai) = object.get_ai() else {
            return false;
        };
        let Ok(mut guard) = ai.lock() else {
            return false;
        };
        guard
            .get_hack_internet_ai_update_interface()
            .map(|hack| hack.is_hacking_packing_or_unpacking())
            .unwrap_or(false)
    }


    fn control_bar_dozer_ai_present(object: &crate::object::Object) -> bool {
        let Some(ai) = object.get_ai_update_interface() else {
            return false;
        };
        let Ok(mut guard) = ai.lock() else {
            return false;
        };
        guard.get_dozer_ai_update_interface_mut().is_some()
    }

    /// C++ `getRappellerCount` for `GUI_COMMAND_COMBATDROP`, evaluated wholly
    /// through the already owner-scoped object registry.
    fn control_bar_rappeller_count(&self, object: &crate::object::Object) -> usize {
        let Some(contain) = object.get_contain() else {
            return 0;
        };
        let Ok(guard) = contain.lock() else {
            return 0;
        };
        let ids: Vec<_> = guard.get_contained_objects().into_owned();
        drop(guard);
        ids.into_iter()
            .filter(|&id| {
                self.stores
                    .object_registry()
                    .with_object(id, |inner| inner.is_kind_of(KindOf::CanRappel))
                    .unwrap_or(false)
            })
            .count()
    }

    /// C++ `Weapon::getPercentReadyToFire` evaluated at a frame supplied by
    /// this owning world. This is a pure read; unlike the legacy zero-argument
    /// weapon helper it cannot publish or consult another world's clock.
    fn control_bar_weapon_percent_ready_at(
        weapon: &crate::weapon::Weapon,
        current_frame: UnsignedInt,
    ) -> f32 {
        match weapon.peek_status_at(current_frame) {
            crate::weapon::WeaponStatus::ReadyToFire => 1.0,
            crate::weapon::WeaponStatus::OutOfAmmo | crate::weapon::WeaponStatus::PreAttack => 0.0,
            crate::weapon::WeaponStatus::BetweenFiringShots
            | crate::weapon::WeaponStatus::ReloadingClip => {
                let ready_frame = weapon.get_possible_next_shot_frame();
                if current_frame >= ready_frame {
                    return 1.0;
                }
                let reload_started = weapon.get_last_reload_started_frame();
                let total_time = ready_frame.saturating_sub(reload_started);
                if total_time == 0 {
                    1.0
                } else {
                    current_frame.saturating_sub(reload_started) as f32 / total_time as f32
                }
            }
        }
    }

    fn control_bar_fire_weapon_availability(
        object: &crate::object::Object,
        input: &ClientControlBarCommandInput,
        current_frame: UnsignedInt,
    ) -> ClientControlBarCommandAvailabilityResult {
        use crate::commands::command::CommandType;
        let _ = CommandType::FireWeapon;
        if object.get_ai_update_interface().is_none() {
            return ClientControlBarCommandAvailabilityResult {
                availability: ClientControlBarCommandAvailability::Restricted,
                inverse_clock_percent: None,
            };
        }
        let weapon = object.get_weapon_in_weapon_slot(input.weapon_slot);
        if let Some(weapon) = weapon {
            if weapon.get_clip_reload_time(object.get_id()) == 0 {
                return ClientControlBarCommandAvailabilityResult {
                    availability: ClientControlBarCommandAvailability::Available,
                    inverse_clock_percent: None,
                };
            }
            let next = weapon.get_possible_next_shot_frame();
            let status = weapon.peek_status_at(current_frame);
            if status != crate::weapon::WeaponStatus::ReadyToFire
                || next == current_frame
                || next == current_frame.saturating_sub(1)
            {
                let inverse_clock_percent = (status == crate::weapon::WeaponStatus::ReloadingClip)
                    .then(|| {
                        (Self::control_bar_weapon_percent_ready_at(&weapon, current_frame) * 100.0)
                            .clamp(0.0, 100.0) as u8
                    });
                return ClientControlBarCommandAvailabilityResult {
                    availability: ClientControlBarCommandAvailability::NotReady,
                    inverse_clock_percent,
                };
            }
            return ClientControlBarCommandAvailabilityResult {
                availability: ClientControlBarCommandAvailability::Available,
                inverse_clock_percent: None,
            };
        }
        if (input.options & Self::CONTROL_BAR_USES_MINE_CLEARING_WEAPONSET) != 0
            && !object.test_weapon_set_flag(crate::weapon::WeaponSetType::MineClearingDetail)
        {
            return ClientControlBarCommandAvailabilityResult {
                availability: ClientControlBarCommandAvailability::Available,
                inverse_clock_percent: None,
            };
        }
        ClientControlBarCommandAvailabilityResult {
            availability: ClientControlBarCommandAvailability::Restricted,
            inverse_clock_percent: None,
        }
    }

    fn control_bar_special_power_update_in_use(
        object: &crate::object::Object,
        common_power_type: crate::common::types::SpecialPowerType,
        probe: &crate::command_button::CommandButton,
    ) -> bool {
        for mut module in object.get_behavior_modules() {
            let Ok(mut guard) = module.access() else {
                continue;
            };
            let matches = guard
                .as_any()
                .downcast_ref::<crate::object::behavior::special_ability_update::SpecialAbilityUpdateModule>()
                .and_then(|update| update.special_power_type())
                .map(|power_type| power_type == common_power_type)
                .unwrap_or(false);
            if !matches {
                continue;
            }
            if let Some(update) = guard.get_special_power_update_interface() {
                return update.is_power_currently_in_use(Some(probe));
            }
        }
        false
    }

    fn control_bar_special_power_availability(
        &self,
        object: &crate::object::Object,
        input: &ClientControlBarCommandInput,
    ) -> ClientControlBarCommandAvailabilityResult {
        if input.special_power.is_empty() {
            return ClientControlBarCommandAvailabilityResult {
                availability: ClientControlBarCommandAvailability::Restricted,
                inverse_clock_percent: None,
            };
        }
        let current_frame = self.stores.logic_frame();
        let Some((ready, percent, template)) = object.with_special_power_module_interface_by_name(
            input.special_power.as_str(),
            |power| {
                let ready_frame = Self::shortcut_ready_frame(object, power, current_frame);
                let ready = current_frame >= ready_frame;
                let percent = if ready {
                    1.0
                } else {
                    power
                        .get_special_power_template_full()
                        .map(|template| {
                            let reload_time = template.get_reload_time() as f32;
                            if reload_time > 0.0 {
                                1.0 - ready_frame.saturating_sub(current_frame) as f32 / reload_time
                            } else {
                                0.0
                            }
                        })
                        .unwrap_or(0.0)
                };
                (ready, percent, power.get_special_power_template_full())
            },
        ) else {
            // C++ emits DEBUG_CRASH for a missing module and then falls through
            // to COMMAND_AVAILABLE.
            return ClientControlBarCommandAvailabilityResult {
                availability: ClientControlBarCommandAvailability::Available,
                inverse_clock_percent: None,
            };
        };
        if !ready {
            return ClientControlBarCommandAvailabilityResult {
                availability: ClientControlBarCommandAvailability::NotReady,
                inverse_clock_percent: Some((percent * 100.0).clamp(0.0, 100.0) as u8),
            };
        }
        if let Some(template) = template.clone() {
            let power_type_value = template.get_special_power_type() as u32;
            if let Some(common_power_type) = crate::common::types::SpecialPowerType::from_u32(power_type_value) {
                let probe = crate::command_button::CommandButton::availability_probe(
                    input.options,
                    Some(template.clone()),
                );
                if Self::control_bar_special_power_update_in_use(object, common_power_type, &probe) {
                    return ClientControlBarCommandAvailabilityResult {
                        availability: ClientControlBarCommandAvailability::Restricted,
                        inverse_clock_percent: None,
                    };
                }
            }
            if template.get_special_power_type()
                == crate::object::special_power_types::SpecialPowerType::ChangeBattlePlans
            {
                // C++ compares the update's desired-plan command option with
                // the button option bits (`getCommandOption() & getOptions()`),
                // not the currently active transition state.
                let command_option = object.get_behavior_modules().into_iter().find_map(|mut module| {
                    let guard = module.access().ok()?;
                    guard
                        .as_any()
                        .downcast_ref::<crate::object::behavior::battle_plan_update::BattlePlanUpdateModule>()
                        .map(|plan| plan.battle_plan_command_option().bits())
                });
                if command_option
                    .map(|bits| bits & input.options != 0)
                    .unwrap_or(false)
                {
                    return ClientControlBarCommandAvailabilityResult {
                        availability: ClientControlBarCommandAvailability::Active,
                        inverse_clock_percent: None,
                    };
                }
            }
        }
        ClientControlBarCommandAvailabilityResult {
            availability: ClientControlBarCommandAvailability::Available,
            inverse_clock_percent: None,
        }
    }

    fn control_bar_switch_weapon_availability(
        &self,
        input: &ClientControlBarCommandInput,
        selected_object_ids: &[ObjectID],
    ) -> ClientControlBarCommandAvailability {
        let primary_id = selected_object_ids.first().copied().unwrap_or(INVALID_ID);
        let primary_has_slot = self
            .stores
            .object_registry()
            .with_object(primary_id, |object| {
                object.get_weapon_in_weapon_slot(input.weapon_slot).is_some()
            })
            .unwrap_or(false);
        if !primary_has_slot {
            return ClientControlBarCommandAvailability::Restricted;
        }
        for &id in selected_object_ids {
            let locally_controlled_and_other_slot = self
                .stores
                .object_registry()
                .with_object(id, |object| {
                    object.is_locally_controlled()
                        && object
                            .get_current_weapon()
                            .map(|(_, slot)| slot != input.weapon_slot)
                            .unwrap_or(false)
                })
                .unwrap_or(false);
            if locally_controlled_and_other_slot {
                return ClientControlBarCommandAvailability::Available;
            }
        }
        ClientControlBarCommandAvailability::Active
    }

    #[allow(clippy::too_many_arguments)]
    fn control_bar_command_availability_scoped(
        &self,
        object_id: ObjectID,
        fallback_player_index: crate::player::PlayerIndex,
        selected_object_ids: &[ObjectID],
        input: &ClientControlBarCommandInput,
        force_disabled_evaluation: bool,
    ) -> Option<ClientControlBarCommandAvailabilityResult> {
        use crate::commands::command::CommandType;
        // C++ ControlBarCommand.cpp:997-1008: shortcut special-power buttons
        // do not evaluate the initially selected object. They first redirect
        // to the local player's most-ready object carrying that power type;
        // no such object means COMMAND_HIDDEN before every other gate.
        let mut object_id = object_id;
        if input.gui_command.eq_ignore_ascii_case("SPECIAL_POWER_FROM_SHORTCUT")
            || input
                .gui_command
                .eq_ignore_ascii_case("SPECIAL_POWER_CONSTRUCT_FROM_SHORTCUT")
        {
            let power_type = self
                .stores
                .special_power_store()
                .read()
                .ok()
                .and_then(|store| {
                    store
                        .find_special_power_template(input.special_power.as_str())
                        .map(|template| template.get_special_power_type())
                })?;
            object_id = self.most_ready_shortcut_object(power_type)?;
        }
        let object_arc = self.stores.object_registry().get_object(object_id)?;
        let object = object_arc.read().ok()?;
        let player = Self::control_bar_player(&self.stores, &object, fallback_player_index)?;

        // C++ ControlBarCommand.cpp:1032-1078 common gates.
        if object.test_script_status_bit(crate::common::ObjectScriptStatusBit::ScriptDisabled)
            || object.test_script_status_bit(crate::common::ObjectScriptStatusBit::ScriptUnderpowered)
        {
            return Some(ClientControlBarCommandAvailabilityResult {
                availability: ClientControlBarCommandAvailability::Hidden,
                inverse_clock_percent: None,
            });
        }
        if object.is_disabled_by_type(DisabledType::DisabledUnmanned) {
            return Some(ClientControlBarCommandAvailabilityResult {
                availability: ClientControlBarCommandAvailability::Hidden,
                inverse_clock_percent: None,
            });
        }
        if object.has_single_use_command_been_used() {
            return Some(ClientControlBarCommandAvailabilityResult {
                availability: ClientControlBarCommandAvailability::Restricted,
                inverse_clock_percent: None,
            });
        }
        if (input.options & Self::CONTROL_BAR_MUST_BE_STOPPED) != 0 && object.is_moving() {
            return Some(ClientControlBarCommandAvailabilityResult {
                availability: ClientControlBarCommandAvailability::Restricted,
                inverse_clock_percent: None,
            });
        }

        let mut disabled = object.is_disabled();
        if disabled
            && (input.options & Self::CONTROL_BAR_IGNORES_UNDERPOWERED) != 0
            && object
                .get_disabled_flags()
                .test(DisabledType::DisabledUnderpowered)
            && object.get_disabled_flags().bits().count_ones() == 1
        {
            disabled = false;
        }
        if disabled && !force_disabled_evaluation {
            if !Self::control_bar_command_evaluable_when_disabled(input.command_type) {
                if matches!(input.command_type, CommandType::DozerConstruct | CommandType::QueueUnitCreate)
                    && self.control_bar_buildable_hidden(input.object_template_name.as_str(), &player)
                {
                    return Some(ClientControlBarCommandAvailabilityResult {
                        availability: ClientControlBarCommandAvailability::Hidden,
                        inverse_clock_percent: None,
                    });
                }
                return Some(ClientControlBarCommandAvailabilityResult {
                    availability: ClientControlBarCommandAvailability::Restricted,
                    inverse_clock_percent: None,
                });
            }
        }

        if (input.options & Self::CONTROL_BAR_NEED_UPGRADE) != 0 {
            if let Some(upgrade) = self.control_bar_resolved_upgrade_template(input) {
                let has_upgrade = match upgrade.get_upgrade_type() {
                    crate::upgrade::UpgradeType::Player => player
                        .read()
                        .map(|player| player.has_upgrade_complete(&upgrade))
                        .unwrap_or(false),
                    crate::upgrade::UpgradeType::Object => object.has_upgrade(&upgrade),
                };
                if !has_upgrade {
                    return Some(ClientControlBarCommandAvailabilityResult {
                        availability: ClientControlBarCommandAvailability::Restricted,
                        inverse_clock_percent: None,
                    });
                }
            }
        }

        let production_present = Self::control_bar_with_production(&object, |_| ()).is_some();
        let production_count = Self::control_bar_with_production(&object, |production| {
            production.get_queue_size()
        })
        .unwrap_or(0);
        let first_production = Self::control_bar_with_production(&object, |production| {
            production.is_producing() || production.get_queue_size() > 0
        })
        .unwrap_or(false);
        if production_present
            && first_production
            && (input.options & Self::CONTROL_BAR_NOT_QUEUEABLE) != 0
        {
            return Some(ClientControlBarCommandAvailabilityResult {
                availability: ClientControlBarCommandAvailability::Restricted,
                inverse_clock_percent: None,
            });
        }
        let queue_maxed = production_present
            && production_count == Self::CONTROL_BAR_MAX_BUILD_QUEUE_BUTTONS;

        let plain = |availability| ClientControlBarCommandAvailabilityResult {
            availability,
            inverse_clock_percent: None,
        };
        let result = match input.command_type {
            CommandType::DozerConstruct => {
                if self.control_bar_buildable_hidden(input.object_template_name.as_str(), &player) {
                    ClientControlBarCommandAvailability::Hidden
                } else if !object.is_kind_of(KindOf::Dozer)
                    || !Self::control_bar_dozer_ai_present(&object)
                    || object.is_dozer_task_pending()
                {
                    ClientControlBarCommandAvailability::Restricted
                } else if input.object_template_name.is_empty() {
                    ClientControlBarCommandAvailability::Restricted
                } else {
                    let template = TheThingFactory::find_template_in(
                        self.stores.common(),
                        input.object_template_name.as_str(),
                    );
                    let Some(template) = template else {
                        return Some(plain(ClientControlBarCommandAvailability::Restricted));
                    };
                    let (can_build, can_afford) = player
                        .read()
                        .map(|player| {
                            (
                                player.can_build_template(template.as_ref()),
                                player.get_money().can_afford(
                                    template.calc_cost_to_build(Some(&*player)),
                                ),
                            )
                        })
                        .unwrap_or((false, false));
                    if !can_build || !can_afford {
                        ClientControlBarCommandAvailability::Restricted
                    } else {
                        ClientControlBarCommandAvailability::Available
                    }
                }
            }
            CommandType::QueueUnitCreate => {
                if self.control_bar_buildable_hidden(input.object_template_name.as_str(), &player) {
                    ClientControlBarCommandAvailability::Hidden
                } else if queue_maxed {
                    ClientControlBarCommandAvailability::Restricted
                } else if input.object_template_name.is_empty() {
                    ClientControlBarCommandAvailability::Restricted
                } else {
                    let template = TheThingFactory::find_template_in(
                        self.stores.common(),
                        input.object_template_name.as_str(),
                    );
                    let Some(template) = template else {
                        return Some(plain(ClientControlBarCommandAvailability::Restricted));
                    };
                    let (can_build, calc_affordable) = player
                        .read()
                        .map(|player| {
                            (
                                player.can_build_template(template.as_ref()),
                                player.get_money().can_afford(
                                    template.calc_cost_to_build(Some(&*player)),
                                ),
                            )
                        })
                        .unwrap_or((false, false));
                    // C++ also asks BuildAssistant::canMakeUnit for maxed-out,
                    // parking-place, and money denial. Player::canBuild and the
                    // exact template cost cover those same owner-world facts in
                    // the Rust port; a separate backend is not always installed
                    // for headless owner worlds. CommandButton PurchaseCost is
                    // science UI data and is not part of this C++ availability
                    // branch.
                    if !can_build || !calc_affordable {
                        ClientControlBarCommandAvailability::Restricted
                    } else {
                        ClientControlBarCommandAvailability::Available
                    }
                }
            }
            CommandType::QueueUpgrade => {
                if queue_maxed {
                    ClientControlBarCommandAvailability::Restricted
                } else if let Some(upgrade) = self.control_bar_resolved_upgrade_template(input) {
                    let object_upgrade = input.gui_command.eq_ignore_ascii_case("OBJECT_UPGRADE")
                        || (!input.gui_command.eq_ignore_ascii_case("PLAYER_UPGRADE")
                            && upgrade.get_upgrade_type() == crate::upgrade::UpgradeType::Object);
                    if object_upgrade && !production_present {
                        ClientControlBarCommandAvailability::Restricted
                    } else if object_upgrade {
                        let queued = Self::control_bar_with_production(&object, |production| {
                            production.is_upgrade_in_queue(upgrade.get_name().as_str())
                        })
                        .unwrap_or(false);
                        if object.has_upgrade(&upgrade) || queued || !object.affected_by_upgrade(&upgrade) {
                            ClientControlBarCommandAvailability::CantAfford
                        } else {
                            let can_afford = player
                                .read()
                                .map(|player| player.get_money().can_afford(upgrade.get_cost()))
                                .unwrap_or(false);
                            if !can_afford
                                || !Self::control_bar_required_sciences_owned(&player, &input.sciences)
                            {
                                ClientControlBarCommandAvailability::Restricted
                            } else {
                                ClientControlBarCommandAvailability::Available
                            }
                        }
                    } else {
                        let (completed, in_production, can_afford) = player
                            .read()
                            .map(|player| {
                                (
                                    player.has_upgrade_complete(&upgrade),
                                    player.has_upgrade_in_production(&upgrade),
                                    player.get_money().can_afford(upgrade.get_cost()),
                                )
                            })
                            .unwrap_or((false, false, false));
                        if completed || in_production {
                            ClientControlBarCommandAvailability::CantAfford
                        } else if !can_afford
                            || !Self::control_bar_required_sciences_owned(&player, &input.sciences)
                        {
                            ClientControlBarCommandAvailability::Restricted
                        } else {
                            ClientControlBarCommandAvailability::Available
                        }
                    }
                } else {
                    ClientControlBarCommandAvailability::Restricted
                }
            }
            CommandType::Sell => {
                if object.is_script_unsellable() {
                    ClientControlBarCommandAvailability::Hidden
                } else if object.is_disabled_by_type(DisabledType::DisabledSubdued) {
                    ClientControlBarCommandAvailability::Restricted
                } else {
                    ClientControlBarCommandAvailability::Available
                }
            }
            CommandType::Evacuate => {
                if !object.has_contained_objects()
                    || object.is_disabled_by_type(DisabledType::DisabledSubdued)
                {
                    ClientControlBarCommandAvailability::Restricted
                } else {
                    ClientControlBarCommandAvailability::Available
                }
            }
            CommandType::Exit => {
                if object.is_disabled_by_type(DisabledType::DisabledSubdued) {
                    ClientControlBarCommandAvailability::Restricted
                } else {
                    ClientControlBarCommandAvailability::Available
                }
            }
            CommandType::FireWeapon => {
                return Some(Self::control_bar_fire_weapon_availability(
                    &object,
                    input,
                    self.stores.logic_frame(),
                ));
            }
            CommandType::DoSpecialPower => {
                return Some(self.control_bar_special_power_availability(&object, input));
            }
            CommandType::ToggleOvercharge => {
                if object
                    .with_overcharge_behavior_interface(|overcharge| overcharge.is_overcharge_active())
                    .unwrap_or(false)
                {
                    ClientControlBarCommandAvailability::Active
                } else {
                    ClientControlBarCommandAvailability::Available
                }
            }
            CommandType::SwitchWeapons => {
                let primary_only = [object_id];
                let scan_ids = if selected_object_ids.is_empty() {
                    &primary_only[..]
                } else {
                    selected_object_ids
                };
                return Some(plain(self.control_bar_switch_weapon_availability(input, scan_ids)));
            }
            CommandType::InternetHack => {
                if Self::control_bar_hacking_packing_or_unpacking(&object) {
                    ClientControlBarCommandAvailability::Restricted
                } else {
                    ClientControlBarCommandAvailability::Available
                }
            }
            CommandType::CombatDropAtLocation | CommandType::CombatDropAtObject => {
                if self.control_bar_rappeller_count(&object) == 0 {
                    ClientControlBarCommandAvailability::Restricted
                } else {
                    ClientControlBarCommandAvailability::Available
                }
            }
            CommandType::ExecuteRailedTransport => {
                let dock_open = object
                    .with_dock_update_interface(|dock| dock.is_dock_open().unwrap_or(false))
                    .unwrap_or(false);
                if dock_open {
                    ClientControlBarCommandAvailability::Available
                } else {
                    ClientControlBarCommandAvailability::Restricted
                }
            }
            CommandType::DoStop => {
                if (input.options & Self::CONTROL_BAR_OPTION_ONE) == 0 {
                    ClientControlBarCommandAvailability::Available
                } else {
                    use crate::object::behavior::battle_plan_update::BattlePlanStatus;
                    match Self::control_bar_active_battle_plan(&object) {
                        Some(BattlePlanStatus::Bombardment) | None => {
                            ClientControlBarCommandAvailability::Available
                        }
                        _ => ClientControlBarCommandAvailability::Restricted,
                    }
                }
            }
            CommandType::MetaSelectMatchingUnits => ClientControlBarCommandAvailability::Available,
            _ => ClientControlBarCommandAvailability::Available,
        };
        Some(plain(result))
    }

    fn control_bar_observer_object_counts(
        &self,
        player_index: crate::player::PlayerIndex,
    ) -> Option<(Int, Int)> {
        const KINDOF_SCORE: u128 = 1u128 << 35;
        const KINDOF_STRUCTURE: u128 = 1u128 << 7;
        const KINDOF_SCORE_CREATE: u128 = 1u128 << 36;
        const KINDOF_SCORE_DESTROY: u128 = 1u128 << 37;
        let roster = self.stores.player_roster();
        let mut units = 0;
        let mut buildings = 0;
        roster.iterate_player_objects_in_cpp_order(player_index, |_id, object| {
            if object.is_kind_of_multi(KINDOF_SCORE, KINDOF_STRUCTURE) {
                units += 1;
            }
            for required in [
                KINDOF_SCORE | KINDOF_STRUCTURE,
                KINDOF_SCORE_CREATE | KINDOF_STRUCTURE,
                KINDOF_SCORE_DESTROY | KINDOF_STRUCTURE,
            ] {
                if object.is_kind_of_multi(required, 0) {
                    buildings += 1;
                }
            }
        })?;
        Some((units, buildings))
    }

    /// C++ `ControlBar::populateObserverList` /
    /// `ControlBar::populateObserverInfoWindow` roster input, evaluated wholly
    /// in this owning world (`ControlBarObserver.cpp:186-319`). Player object
    /// counts follow C++ `Player::countObjects` through the same
    /// team-prototype/team/member roster traversal used by
    /// `Player::iterateObjects` (`Player.cpp:1766-1817`), never the
    /// process-active object registry. Missing players/locks fail closed as
    /// `None`; an empty owner is an authoritative empty roster.
    pub fn control_bar_observer_roster_scan(
        &self,
    ) -> Option<ClientControlBarObserverRosterScan> {
        let player_handles = self
            .stores
            .players()
            .read()
            .ok()?
            .iter()
            .cloned()
            .collect::<Vec<_>>();
        let multiplayer = self.is_multiplayer_game().unwrap_or(false);
        let frame = self.logic_frame();
        let mut players = Vec::with_capacity(player_handles.len());
        for handle in player_handles {
            let mut scan = {
                let player = handle.read().ok()?;
                let energy = player.get_energy();
                let score_keeper = player.get_score_keeper();
                ClientControlBarObserverPlayerScan {
                    index: player.get_player_index(),
                    observer: player.is_player_observer(),
                    human: player.get_player_type() == crate::player::PlayerType::Human,
                    display_name: player.get_player_display_name().clone(),
                    color: player.get_player_color(),
                    enabled_image: player
                        .get_player_template()
                        .map(|template| template.get_enabled_image().to_string())
                        .unwrap_or_default(),
                    flag_water_mark: player
                        .get_player_template()
                        .map(|template| template.get_flag_water_mark().to_string())
                        .unwrap_or_default(),
                    money: player.get_money().count_money() as Int,
                    power_produced: energy.production(),
                    power_consumed: energy.consumption(),
                    num_units: 0,
                    num_buildings: 0,
                    units_killed: score_keeper.get_total_units_destroyed(),
                    units_lost: score_keeper.get_total_units_lost(),
                }
            };
            let (units, buildings) = self.control_bar_observer_object_counts(scan.index)?;
            scan.num_units = units;
            scan.num_buildings = buildings;
            players.push(scan);
        }
        Some(ClientControlBarObserverRosterScan {
            players,
            multiplayer,
            frame,
        })
    }

    /// Evaluate C++ `ControlBar::getCommandAvailability` wholly inside this
    /// port's owning world.
    ///
    /// This is the exact-world replacement for GameClient's legacy reads of
    /// `OBJECT_REGISTRY`, `logic_player_list()`, and `TheThingFactory` in
    /// `impl_command_context.rs`. Immutable CommandButton fields arrive as
    /// plain input values; mutable object, player, production, weapon,
    /// special-power, contain, dock, battle-plan, and upgrade state is read
    /// only from `self.stores` while that world is scoped. The return value is
    /// plain presentation data. Missing objects or controlling players fail
    /// closed as `None` rather than consulting a process-active foreign world.
    ///
    /// C++ evidence: `ControlBarCommand.cpp:1032-1514` (common hidden/
    /// restricted gates, disabled graying with the single-flag
    /// `IGNORES_UNDERPOWERED` exception, `NEED_UPGRADE`, `NOT_QUEUEABLE`, and
    /// the per-command switch).
    pub fn control_bar_command_availability(
        &self,
        object_id: ObjectID,
        fallback_player_index: crate::player::PlayerIndex,
        selected_object_ids: &[ObjectID],
        input: &ClientControlBarCommandInput,
    ) -> Option<ClientControlBarCommandAvailabilityResult> {
        crate::system::engine_stores::with_world_services(&self.stores, || {
            self.control_bar_command_availability_scoped(
                object_id,
                fallback_player_index,
                selected_object_ids,
                input,
                false,
            )
        })
    }

    /// Dispatch a command button to each selected object in exactly this
    /// world. Only the count of objects that were resolved and received the
    /// legacy dispatch crosses into GameClient.
    pub fn control_bar_do_command_button_on_objects(
        &self,
        object_ids: &[ObjectID],
        button_name: &str,
        source: crate::common::CommandSourceType,
    ) -> usize {
        let mut applied = 0usize;
        for &id in object_ids {
            let received = self
                .stores
                .object_registry()
                .with_object_mut(id, |object| {
                    let _ = object.do_command_button(button_name, source);
                })
                .is_some();
            if received {
                applied += 1;
            }
        }
        applied
    }
}
