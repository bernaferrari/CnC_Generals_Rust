/// Pure control-bar DTOs hoisted to `generals_presentation::client_dto`.
pub use generals_presentation::client_dto::{
    
    ClientControlBarCommandSetScan, 
    ClientControlBarObserverPlayerScan,
    ClientControlBarObserverRosterScan, 
    ClientControlBarProductionEntry, ClientControlBarProductionScan, ClientPlayerRankExperience,
    ClientPurchaseScienceButton, ClientPurchaseSciencePresentation,
};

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
            &mut *self.stores.client_visuals().cameo_flash_requests.lock(),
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
        let bridge = self.stores.control_bar_bridge().read().clone()?;
        let set1 = bridge.find_command_set_by_name(&names[0])?;
        let set3 = bridge.find_command_set_by_name(&names[1])?;
        let set8 = bridge.find_command_set_by_name(&names[2])?;
        let gameplay = self.stores.common().ini.gameplay_defs.read();
        let store = &gameplay.rts_science;
        Some(ClientPurchaseSciencePresentation {
            available_points: player.get_science_purchase_points(),
            rank1_buttons: Self::purchase_science_rows_for_set(&player, store, set1, 4),
            rank3_buttons: Self::purchase_science_rows_for_set(&player, store, set3, 15),
            rank8_buttons: Self::purchase_science_rows_for_set(&player, store, set8, 4),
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

    /// True when this exact world has a readable object with `id`.
    pub fn control_bar_object_exists(&self, id: ObjectID) -> bool {
        self.stores.object_registry().with_object(id, |_| ()).is_some()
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
                if let Ok(mut guard) = module.access()
                    && let Some(production) = guard.get_production_update_interface() {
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
            ClientControlBarProductionScan::default()
        })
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
}

impl generals_presentation::client_ports::ClientControlBarRosterQueryPort
    for ClientControlBarRosterPort
{
    fn local_player_index(&self) -> Option<crate::player::PlayerIndex> {
        Self::local_player_index(self)
    }

    fn logic_frame(&self) -> UnsignedInt {
        Self::logic_frame(self)
    }

    fn take_cameo_flash_requests(&self) -> Vec<(String, i32)> {
        Self::take_cameo_flash_requests(self)
    }

    fn game_mode(&self) -> Option<Int> {
        Self::game_mode(self)
    }

    fn is_replay_game(&self) -> Option<bool> {
        Self::is_replay_game(self)
    }

    fn is_multiplayer_game(&self) -> Option<bool> {
        Self::is_multiplayer_game(self)
    }

    fn script_is_game_ending(&self) -> bool {
        Self::script_is_game_ending(self)
    }

    fn local_player_is_active(&self) -> Option<bool> {
        Self::local_player_is_active(self)
    }

    fn local_shortcut_command_set(&self) -> Option<String> {
        Self::local_shortcut_command_set(self)
    }

    fn local_player_side_name(&self) -> Option<String> {
        Self::local_player_side_name(self)
    }

    fn local_shortcut_layout(&self) -> Option<(usize, String)> {
        Self::local_shortcut_layout(self)
    }

    fn local_player_rank_experience(&self) -> Option<ClientPlayerRankExperience> {
        Self::local_player_rank_experience(self)
    }

    fn purchase_science_presentation(&self) -> Option<ClientPurchaseSciencePresentation> {
        Self::purchase_science_presentation(self)
    }

    fn player_or_local_has_science(
        &self,
        player_index: crate::player::PlayerIndex,
        science: crate::common::science::ScienceType,
    ) -> Option<bool> {
        Self::player_or_local_has_science(self, player_index, science)
    }

    fn local_player_has_science(
        &self,
        science: crate::common::science::ScienceType,
    ) -> Option<bool> {
        Self::local_player_has_science(self, science)
    }

    fn local_player_has_completed_upgrade_mask(&self, mask_bits: u128) -> Option<bool> {
        Self::local_player_has_completed_upgrade_mask(self, mask_bits)
    }

    fn has_any_shortcut_special_power(&self) -> Option<bool> {
        Self::has_any_shortcut_special_power(self)
    }

    fn local_player_has_object_template(&self, template_name: &str) -> Option<bool> {
        Self::local_player_has_object_template(self, template_name)
    }

    fn local_player_object_ids_with_template(&self, template_name: &str) -> Option<Vec<ObjectID>> {
        Self::local_player_object_ids_with_template(self, template_name)
    }

    fn control_bar_object_exists(&self, id: ObjectID) -> bool {
        Self::control_bar_object_exists(self, id)
    }

    fn control_bar_command_set_scans(
        &self,
        object_ids: &[ObjectID],
    ) -> Vec<ClientControlBarCommandSetScan> {
        Self::control_bar_command_set_scans(self, object_ids)
    }

    fn control_bar_production_scan(&self, id: ObjectID) -> Option<ClientControlBarProductionScan> {
        Self::control_bar_production_scan(self, id)
    }

    fn control_bar_cancel_production(&self, id: ObjectID, production_id: UnsignedInt) -> bool {
        Self::control_bar_cancel_production(self, id, production_id)
    }

    fn control_bar_observer_roster_scan(&self) -> Option<ClientControlBarObserverRosterScan> {
        Self::control_bar_observer_roster_scan(self)
    }
}
