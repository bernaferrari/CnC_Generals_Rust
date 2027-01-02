// Split from `gui/control_bar/control_bar.rs` dump. Included by `control_bar_impl/mod.rs`.

impl ControlBar {
    /// Admit the immutable mapped-image definitions for this receiving UI.
    pub fn set_receiving_cameo_images(
        &mut self,
        images: &game_engine::common::ini::ini_mapped_image::OwnedMappedImages,
    ) {
        self.receiving_cameo_images = Some(images.clone());
    }

    /// A restored match gets its own copy of the original interface artwork.
    pub fn fresh_ui_image_collection(&self) -> Option<crate::display::image::ImageCollection> {
        self.receiving_cameo_images
            .as_ref()
            .map(crate::display::image::ImageCollection::from_owned_mapped_images)
    }



    /// Admit immutable UI definitions from the driving match before its input/
    /// frame operation. Cloned templates retain identity; no live game state
    /// is mirrored or discovered through a singleton.
    pub fn set_receiving_upgrade_definitions(
        &mut self,
        catalog: &UpgradeCenter,
        actions: Option<
            Arc<game_engine::common::thing::receiving_module_content::ReceivingActionDefinitions>,
        >,
    ) {
        self.receiving_upgrade_catalog = Some(catalog.clone());
        self.receiving_upgrade_actions = actions;
    }

    /// Bind this bar to its owning world: the CommandButton/CommandSet
    /// catalog and that world's resolved ControlBar bridge.
    pub fn bind_logic_owner(
        &mut self,
        definitions: Option<game_engine::common::ini::command_definitions::CommandDefinitions>,
        bridge: Option<std::sync::Arc<gamelogic::control_bar::ControlBarBridge>>,
    ) {
        self.command_definitions = definitions;
        self.control_bar_bridge = bridge;
    }

    /// Bind the world whose logic drives this bar; `None` unbinds it.
    pub fn bind_logic_world(
        &mut self,
        world: Option<&std::sync::Arc<gamelogic::system::engine_stores::WorldServices>>,
    ) {
        self.logic_world = world.map(std::sync::Arc::downgrade);
    }

    /// Narrow local/observer player status input fed by this bar's bound
    /// world. An unbound bar returns `None` and callers keep the legacy
    /// active-roster path so ownerless harness behavior is unchanged.
    pub(crate) fn player_status_port(
        &self,
    ) -> Option<gamelogic::helpers::ClientPlayerStatusPort> {
        self.logic_world
            .as_ref()
            .and_then(std::sync::Weak::upgrade)
            .map(|world| gamelogic::helpers::ClientVisualHandle::new(world).player_status_port())
    }

    /// Narrow local-player roster input fed by this bar's bound world. An
    /// unbound bar returns `None` and callers keep the documented legacy
    /// active-roster fallback used by ownerless harnesses.
    pub(crate) fn control_bar_roster_port(
        &self,
    ) -> Option<gamelogic::helpers::ClientControlBarRosterPort> {
        self.logic_world
            .as_ref()
            .and_then(std::sync::Weak::upgrade)
            .map(|world| gamelogic::helpers::ClientVisualHandle::new(world).control_bar_roster_port())
    }

    /// Plain exact-world contain/occupant facts for structure-inventory UI.
    /// The boolean records whether this bar is bound to an owner world at all:
    /// a bound-but-empty owner must not fall through to the process-active
    /// OBJECT_REGISTRY compatibility path.
    pub(crate) fn exact_control_bar_inventory_facts(
        &self,
        obj_id: u32,
    ) -> (
        bool,
        Option<generals_presentation::client_dto::ClientControlBarObjectScan>,
        Option<Vec<generals_presentation::client_dto::ClientControlBarOccupantScan>>,
    ) {
        let Some(port) = self.control_bar_roster_port() else {
            return (false, None, None);
        };
        (
            true,
            port.control_bar_object_scan(obj_id),
            port.control_bar_contained_occupants(obj_id),
        )
    }

    /// Exact observer roster for this bar's owning world. The boolean is
    /// true whenever the bar is bound, including when the scan fails closed;
    /// ownerless harnesses alone may use the legacy process-active fallback.
    pub(crate) fn exact_control_bar_observer_roster(
        &self,
    ) -> (
        bool,
        Option<super::control_bar_observer::NativeObserverRoster>,
    ) {
        let Some(port) = self.control_bar_roster_port() else {
            return (false, None);
        };
        let scan = port.control_bar_observer_roster_scan();
        (
            true,
            scan.as_ref()
                .map(super::control_bar_observer::native_roster_from_exact_scan),
        )
    }

    /// Observer target for this bar's owning world. A bar-owned native target
    /// wins; otherwise the target published into this world's client-visual
    /// state is used. The process-active legacy ingress is not consulted.
    pub(crate) fn exact_observer_target_index(&self) -> Option<i32> {
        if let Some(index) = self.context.observer_look_at_player {
            return Some(index);
        }
        self.logic_world
            .as_ref()
            .and_then(std::sync::Weak::upgrade)
            .and_then(|world| {
                let port = gamelogic::helpers::ClientVisualHandle::new(world)
                    .observer_target_port();
                generals_presentation::client_ports::ClientObserverTargetStatePort::observer_look_at(
                    &port,
                )
            })
    }

    /// C++ `TheGameLogic->getFrame()` for this bar's owning world. The legacy
    /// process-active read remains only for ownerless harnesses.
    pub(crate) fn control_bar_logic_frame(&self) -> u32 {
        self.control_bar_roster_port()
            .map(|port| {
                generals_presentation::client_ports::ClientControlBarRosterQueryPort::logic_frame(
                    &port,
                )
            })
            .unwrap_or_else(TheGameLogic::get_frame)
    }

    /// C++ `TheGameLogic->getGameMode()` for this bar's owning world.
    pub(crate) fn control_bar_game_mode(&self) -> i32 {
        self.control_bar_roster_port()
            .and_then(|port| {
                generals_presentation::client_ports::ClientControlBarRosterQueryPort::game_mode(
                    &port,
                )
            })
            .unwrap_or_else(TheGameLogic::get_game_mode)
    }

    /// C++ `TheGameLogic->isInReplayGame()` for this bar's owning world.
    pub(crate) fn control_bar_is_replay_game(&self) -> bool {
        self.control_bar_roster_port()
            .and_then(|port| {
                generals_presentation::client_ports::ClientControlBarRosterQueryPort::is_replay_game(
                    &port,
                )
            })
            .unwrap_or_else(TheGameLogic::is_in_replay_game)
    }

    /// C++ `TheScriptEngine->isGameEnding()` for this bar's owning world.
    pub(crate) fn control_bar_script_game_ending(&self) -> bool {
        self.control_bar_roster_port()
            .map(|port| {
                generals_presentation::client_ports::ClientControlBarRosterQueryPort::script_is_game_ending(
                    &port,
                )
            })
            .unwrap_or_else(gamelogic::helpers::TheScriptEngine::is_game_ending)
    }

    /// The owning world's resolved ControlBar catalog; an unbound bar has none.
    pub fn control_bar_bridge(&self) -> Option<std::sync::Arc<gamelogic::control_bar::ControlBarBridge>> {
        self.control_bar_bridge.clone()
    }

    pub fn command_definitions(&self) -> Option<&game_engine::common::ini::command_definitions::CommandDefinitions> {
        self.command_definitions.as_ref()
    }

    /// This bar's own INI CommandButton catalog view.
    pub(crate) fn ini_buttons(
        &self,
    ) -> Option<game_engine::common::ini::command_definitions::ButtonsRef<'_>> {
        self.command_definitions.as_ref().map(|definitions| definitions.buttons())
    }

    pub fn new() -> Self {
        Self {
            receiving_upgrade_catalog: None,
            receiving_cameo_images: None,
            receiving_upgrade_actions: None,
            command_definitions: None,
            control_bar_bridge: None,
            logic_world: None,
            context: ControlBarContext::default(),
            button_states: HashMap::new(),
            observer_mode: false,
            ui_dirty: false,
            build_queue_data: Vec::new(),
            presentation_production_images: HashMap::new(),
            displayed_queue_count: 0,
            current_frame: 0,
            command_button_flash_counts: HashMap::new(),
            flash_active: false,
            control_bar_stage: ControlBarStage::Default,
            portrait_state: PortraitDisplayState::default(),
            science_state: SciencePurchaseState::default(),
            receiving_purchase_sciences: None,
            native_position: NativeHudPosition::Bottom,
            rally_point_drawable_id: 0,
            receiving_shortcuts: None,
            presentation_radar_count: 0,
            presentation_radar_disabled: false,
            presentation_queued_upgrades: Vec::new(),
            presentation_primary_command_set: String::new(),
            presentation_command_overrides: Default::default(),
            presentation_command_set_names: Vec::new(),
            shared_unit_production: false,
            presentation_max_garrison: 0,
            presentation_garrisoned_count: 0,
            presentation_occupants: Vec::new(),
            presentation_under_construction: false,
            presentation_sold: false,
            presentation_selection_controllable: true,
            presentation_selected_context: None,
            presentation_selected_objects: HashMap::new(),
            presentation_construction_percent: 0.0,
            presentation_ocl_timer_seconds: 0,
            presentation_money: None,
            presentation_can_make: Vec::new(),
            presentation_build_costs: Vec::new(),
            presentation_buildable_hidden: Vec::new(),
            presentation_unlocked_sciences: Vec::new(),
            presentation_science_ids: None,
            presentation_selected_player: None,
            presentation_availability: PresentationAvailabilityResidual::default(),

        }
    }

    /// C++ `ScriptActions::doCameoFlash`: resolve the canonical button, set its
    /// client-side flash count, and enable ControlBar flashing.
    pub fn start_cameo_flash(&mut self, command_button_name: &str, flash_count: i32) {
        let Some(button) = self.leftover_command_button_by_name(command_button_name) else {
            log::warn!("ScriptActions::doCameoFlash can't find cameo '{command_button_name}'");
            return;
        };
        self.command_button_flash_counts
            .insert(button.command_name, flash_count.max(0));
        self.flash_active = true;
    }

    /// Seed never-before-seen presentation residuals for frame-only consumers.
    /// Live script delivery owns subsequent countdowns; a persistent snapshot must
    /// not reset the mutable client-side count every frame.
    pub fn apply_presentation_cameo_flashes(&mut self, flashes: &[(String, i32)]) {
        for (command_button_name, flash_count) in flashes {
            if *flash_count <= 0
                || self
                    .command_button_flash_counts
                    .contains_key(command_button_name)
            {
                continue;
            }
            self.start_cameo_flash(command_button_name, *flash_count);
        }
    }

    /// C++ ControlBar.cpp:1438-1470 — consume CommandButton flash counts and
    /// pulse WIN_STATUS_FLASHING every tenth client frame.
    fn update_flash_buttons(
        &mut self,
        client_frame: u32,
    ) {
        if !self.flash_active {
            return;
        }

        if client_frame % 10 == 0 {
            for command in self.context.available_commands.iter().take(MAX_COMMANDS_PER_SET) {
                if let Some(count) = self.command_button_flash_counts.get_mut(&command.command_name)
                    && *count > 0
                {
                    *count -= 1;
                }
            }
            self.flash_active = self.command_button_flash_counts.values().any(|count| *count > 0);
        }
        return;
    }

    // ---------------------------------------------------------------------------
    // markUIDirty / onDrawableSelected / onDrawableDeselected
    // C++ ControlBar.cpp:114-1617
    // ---------------------------------------------------------------------------

    /// Mark the UI dirty so context is re-evaluated on next update.
    /// C++: ControlBar::markUIDirty()
    pub fn mark_ui_dirty(&mut self) {
        self.ui_dirty = true;
    }

    /// C++ InGameUI::areSelectedObjectsControllable residual from live host.
    pub fn sync_selection_controllable_from_presentation(&mut self, controllable: bool) {
        self.presentation_selection_controllable = controllable;
    }

    /// Bind selection facts to this bar's receiving presentation frame.
    pub fn apply_presentation_selected_context(&mut self, facts: SelectedContextFacts) {
        self.presentation_selected_context = Some(facts);
    }

    /// Bind the selected beacon caption from the receiving presentation frame.
    pub fn apply_presentation_selected_objects(&mut self, facts: Vec<SelectedObjectCommandFacts>) {
        self.presentation_selected_objects = facts
            .into_iter()
            .map(|facts| (facts.object_id, facts))
            .collect();
    }

    // ---------------------------------------------------------------------------
    // update - main per-frame update
    // C++ ControlBar.cpp:1359-1580
    // ---------------------------------------------------------------------------

    /// Main update loop. Mirrors C++ ControlBar::update().
    pub fn update(
        &mut self,
        roster: Option<&super::control_bar_observer::NativeObserverRoster>,
        game_ending: bool,
        effects: &mut UiEffects<'_>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        self.apply_live_hook_events(game_ending, effects);

        self.current_frame =
            roster.map_or_else(|| self.control_bar_logic_frame(), |roster| roster.frame);
        if let Some(port) = self.control_bar_roster_port() {
            for (command_button_name, flash_count) in port.take_cameo_flash_requests() {
                self.start_cameo_flash(&command_button_name, flash_count);
            }
        }

        if self.observer_mode {
            if roster.is_some_and(|roster| self.observer_target_owned(roster).is_none()) {
                self.clear_observer_target_owned();
            }
            return Ok(());
        }

        if self.science_state.is_visible {
            if self.ui_dirty {
                self.populate_purchase_science();
            }
            self.update_context_purchase_science();
        }

        let flash_frame = effects.client_frame.unwrap_or(self.current_frame);
        self.update_flash_buttons(flash_frame);

        if self.ui_dirty {
            self.evaluate_context_ui(effects)?;
            self.ui_dirty = false;
        }

        let current_state = self.context.current_state;
        if current_state == ControlBarState::MultiSelect {
            return self.update_context_multi_select();
        }
        let Some(&first_id) = self.context.selected_objects.first() else {
            return Ok(());
        };
        let receiving_frame = self.presentation_selected_context.is_some();
        let registry_exists = !receiving_frame
            && if let Some(port) = self.control_bar_roster_port() {
                port.control_bar_object_exists(first_id)
            } else {
                OBJECT_REGISTRY
                    .get_object(first_id)
                    .map(|arc| arc.read().is_ok())
                    .unwrap_or(false)
            };
        if !receiving_frame && !registry_exists {
            if !self.portrait_state.is_visible || self.portrait_state.selected_count == 0 {
                self.switch_to_context(ControlBarState::None, effects)?;
            } else if current_state == ControlBarState::Command {
                self.update_context_command(effects)?;
            }
            return Ok(());
        }

        match current_state {
            ControlBarState::Command => self.update_context_command(effects)?,
            ControlBarState::StructureInventory => {
                self.update_context_structure_inventory(effects.ui_mut())?;
            }
            _ => {}
        }

        let context = self.context.clone();
        self.refresh_button_states(&context, context.player_id);
        set_live_control_bar_observer_look_at(self.observer_target_index_owned(), effects.ui_mut());
        Ok(())
    }
















    /// Supply this frame's local cash for command prices.
    pub fn apply_presentation_money(&mut self, supplies: i32) {
        self.presentation_money = Some(supplies.max(0));
    }

    pub fn apply_production_quotes<'a>(
        &mut self,
        cameos: impl Iterator<Item = (&'a str, u32, Option<u32>)>,
    ) {
        self.presentation_can_make.clear();
        self.presentation_build_costs.clear();
        for (name, status, cost) in cameos {
            self.presentation_can_make.push((name.to_owned(), status));
            self.presentation_build_costs.push(cost);
        }
    }

    pub fn apply_presentation_buildable_hidden(&mut self, names: Vec<String>) {
        self.presentation_buildable_hidden = names;
    }

    /// C++ CommandSet::getCommandButton applies the owning world's slot override.
    pub fn apply_presentation_command_overrides(
        &mut self,
        overrides: &generals_sim::command::ControlBarOverrides,
    ) {
        self.presentation_command_overrides = overrides.clone();
    }

    /// The live host supplies this game's local player sciences.
    pub fn apply_presentation_science_hide_names(&mut self, names: &[String]) {
        self.presentation_unlocked_sciences = names.to_vec();
    }

    /// Install the exact science identities supplied by this frame's owner.
    pub fn apply_presentation_science_ids(&mut self, sciences: Option<&[ScienceType]>) {
        self.presentation_science_ids = sciences.map(|ids| ids.into());
    }

    /// Install the controlling player of this frame's selected object.
    pub fn apply_presentation_selected_player(&mut self, owner: Option<SelectedPlayerFacts>) {
        self.presentation_selected_player = owner;
    }

    pub fn presentation_can_make(&self) -> &[(String, u32)] {
        &self.presentation_can_make
    }

    /// Frozen host CanMake input, copied into the bound window command payload.
    fn presentation_quote(&self, template: &str) -> (Option<u32>, Option<u32>) {
        self.presentation_can_make
            .iter()
            .enumerate()
            .find(|(_, (name, _))| name.eq_ignore_ascii_case(template))
            .map(|(i, (_, status))| (Some(*status), self.presentation_build_costs[i]))
            .unwrap_or_default()
    }












    fn apply_live_hook_events(&mut self, game_ending: bool, effects: &mut UiEffects<'_>) {
        let events = drain_live_control_bar_events(effects.ui_mut());
        if events.ui_dirty {
            self.mark_ui_dirty();
        }
        if events.hide_purchase_science {
            self.hide_purchase_science();
        }
        if events.toggle_purchase_science {
            self.toggle_purchase_science(game_ending);
        }
    }


    /// C++ InGameUI.cpp:4116 — first selected drawable's isLocallyControlled.
    fn first_selected_is_controllable(&self, obj_id: u32) -> bool {
        if let Some(facts) = self.presentation_selected_context {
            return facts.controllable;
        }
        if let Some(port) = self.control_bar_roster_port() {
            if let Some(scan) = port.control_bar_object_scan(obj_id) {
                return scan.locally_controlled;
            }
            return self.presentation_selection_controllable;
        }
        if let Some(obj_arc) = OBJECT_REGISTRY.get_object(obj_id) {
            if let Ok(obj) = obj_arc.read() {
                return obj.is_locally_controlled();
            }
        }
        self.presentation_selection_controllable
    }

    fn first_selected_is_beacon(&self, obj_id: u32) -> bool {
        if let Some(facts) = self.presentation_selected_context {
            return facts.beacon;
        }
        if let Some(port) = self.control_bar_roster_port() {
            if let Some(scan) = port.control_bar_object_scan(obj_id) {
                if Self::presentation_name_is_beacon(&scan.template_name)
                    || Self::presentation_name_is_beacon(&scan.command_set_name)
                {
                    return true;
                }
            }
        } else if let Some(obj_arc) = OBJECT_REGISTRY.get_object(obj_id) {
            if let Ok(obj) = obj_arc.read() {
                if Self::presentation_name_is_beacon(obj.get_template_name())
                    || Self::presentation_name_is_beacon(obj.get_command_set_string())
                {
                    return true;
                }
            }
        }
        if Self::presentation_name_is_beacon(&self.presentation_primary_command_set)
            || Self::presentation_name_is_beacon(&self.portrait_state.portrait_image)
        {
            return true;
        }
        crate::presentation_translator_residual::translator_catalog_entry(obj_id)
            .map(|entry| {
                Self::presentation_name_is_beacon(&entry.template_name)
                    || Self::presentation_name_is_beacon(&entry.command_set_name)
            })
            .unwrap_or(false)
    }

    /// C++ evaluateContextUI: only NEUTRAL garrisonable containers peek past NONE.
    fn non_controllable_neutral_garrison_peek(&self, obj_id: u32) -> bool {
        if let Some(facts) = self.presentation_selected_context {
            return facts.neutral_garrison;
        }
        if let Some(port) = self.control_bar_roster_port() {
            if let Some(scan) = port.control_bar_object_scan(obj_id) {
                return scan.contain.as_ref().is_some_and(|contain| {
                    contain.contain_max > 0
                        && contain.garrisonable
                        && scan.neutral_to_local_player
                });
            }
            return false;
        }
        if let Some(obj_arc) = OBJECT_REGISTRY.get_object(obj_id) {
            if let Ok(obj) = obj_arc.read() {
                let Some(contain) = obj.get_contain() else {
                    return false;
                };
                let Ok(contain) = contain.lock() else {
                    return false;
                };
                if contain.get_contain_max() <= 0 || !contain.is_garrisonable() {
                    return false;
                }
                drop(contain);
                let player_list = logic_player_list();
                let local_index = player_list
                    .read()
                    .ok()
                    .map(|list| list.get_local_player_index())
                    .unwrap_or(generals_game_domain::primitives::PLAYER_INDEX_INVALID);
                let obj_player_id =
                    obj.get_controlling_player_id().unwrap_or(0xFFFF) as PlayerIndex;
                let local_arc = player_list
                    .read()
                    .ok()
                    .and_then(|list| list.get_player(local_index).cloned());
                let obj_player = player_list
                    .read()
                    .ok()
                    .and_then(|list| list.get_player(obj_player_id).cloned());
                if let (Some(local_arc), Some(obj_player)) = (local_arc, obj_player) {
                    if let (Ok(local_guard), Ok(obj_guard)) = (local_arc.read(), obj_player.read())
                    {
                        return local_guard.get_relationship(&obj_guard)
                            == game_engine::common::game_common::Relationship::Neutral;
                    }
                }
                return false;
            }
        }
        let catalog = crate::presentation_translator_residual::translator_catalog_entry(obj_id);
        let garrisonable = self.presentation_max_garrison > 0
            || catalog
                .as_ref()
                .map(|entry| entry.max_garrison > 0)
                .unwrap_or(false);
        if !garrisonable {
            return false;
        }
        catalog
            .map(|entry| entry.team_name.eq_ignore_ascii_case("Neutral"))
            .unwrap_or(false)
    }

    // ---------------------------------------------------------------------------
    // evaluateContextUI - determine what context to show
    // C++ ControlBar.cpp:1689-1888
    // ---------------------------------------------------------------------------

    fn evaluate_context_ui(
        &mut self,
        effects: &mut UiEffects<'_>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        self.ui_dirty = false;
        // ControlBar.cpp:1698 checks the actual window. GenExpFade hides it
        // for eight frames even though the player has requested it open.
        // Reopening on a dirty frame would restart that fade indefinitely.

        let mut context = std::mem::take(&mut self.context);

        if context.selected_objects.is_empty() {
            context.current_state = ControlBarState::None;
            context.available_commands.clear();
            context.construction_queue.clear();
            self.build_queue_data.clear();
            self.displayed_queue_count = 0;
            self.portrait_state = PortraitDisplayState::default();
            // C++ switchToContext(CB_CONTEXT_NONE) hides CP_COMMAND plus every
            // other context parent (ControlBar.cpp:2128-2137). Retail shows no
            // command grid and no tab labels until a real context owns them —
            // never a DEFAULT-stage reveal of all 14 authored ();
            self.context = context;
            return Ok(());
        }

        // C++ ControlBar.cpp:1716-1778 — non-local selection is CB_CONTEXT_NONE
        // except controlling-player beacon template and NEUTRAL garrisonable peek.
        if let Some(&first_id) = context.selected_objects.first() {
            if !self.first_selected_is_controllable(first_id) {
                let peek_neutral_garrison = self.non_controllable_neutral_garrison_peek(first_id);
                let is_beacon = self.first_selected_is_beacon(first_id);
                if is_beacon {
                    context.current_state = ControlBarState::Beacon;
                } else {
                    context.current_state = ControlBarState::None;
                    context.available_commands.clear();
                    context.construction_queue.clear();
                    self.build_queue_data.clear();
                    self.displayed_queue_count = 0;
                    self.presentation_primary_command_set.clear();
                    self.presentation_command_set_names.clear();
                }
                if !peek_neutral_garrison {
                    if is_beacon {
                        self.rebuild_command_buttons(&mut context)?;
                    }
                    self.context = context;
                    return Ok(());
                }
            }
        }

        let multi_select = context.selected_objects.len() > 1;
        let single_drawable_id = if multi_select {
            None
        } else {
            context.selected_objects.first().copied()
        };

        if multi_select {
            context.current_state = ControlBarState::MultiSelect;
            self.rebuild_command_buttons(&mut context)?;
            self.context = context;
            return Ok(());
        }

        let Some(obj_id) = single_drawable_id else {
            context.current_state = ControlBarState::None;
            self.context = context;
            return Ok(());
        };

        if let Some(facts) = self.presentation_selected_context {
            // The frozen frame belongs to this session. A same-ID Core object
            // or translator entry may belong to another session.
            context.current_state = if self.presentation_under_construction {
                ControlBarState::UnderConstruction
            } else if facts.garrisonable && self.presentation_primary_command_set.is_empty() {
                ControlBarState::StructureInventory
            } else if self.presentation_ocl_timer_seconds > 0 {
                ControlBarState::OclTimer
            } else if !self.presentation_primary_command_set.is_empty() {
                ControlBarState::Command
            } else if facts.beacon {
                ControlBarState::Beacon
            } else {
                ControlBarState::None
            };
            if matches!(
                context.current_state,
                ControlBarState::Command | ControlBarState::StructureInventory
            ) {
            }
            if context.current_state != ControlBarState::None {
                self.rebuild_command_buttons(&mut context)?;
            }
            self.context = context;
            return Ok(());
        }

        // Exact owner-world object scan. C++ evaluateContextUI reads the selected
        // object in the game instance that owns this control bar
        // (ControlBar.cpp:1689-1888). When this bar is bound, a missing
        // owner-world object fails closed; it must not be satisfied by a same-ID
        // object in a process-active foreign world. Ownerless harnesses keep the
        // compatibility registry and presentation residuals below.
        if let Some(port) = self.control_bar_roster_port() {
            let Some(scan) = port.control_bar_object_scan(obj_id) else {
                context.current_state = ControlBarState::None;
                self.context = context;
                return Ok(());
            };

            if scan.sold {
                context.current_state = ControlBarState::None;
            } else if scan.under_construction {
                context.current_state = ControlBarState::UnderConstruction;
            } else if self.presentation_ocl_timer_seconds > 0 {
                context.current_state = ControlBarState::OclTimer;
            } else {
                let has_command_set = !scan.command_set_name.is_empty();
                let has_garrisonable_contain = scan
                    .contain
                    .as_ref()
                    .map(|contain| contain.displayed_on_control_bar)
                    .unwrap_or(false);
                if has_garrisonable_contain && !has_command_set {
                    context.current_state = ControlBarState::StructureInventory;
                } else if has_command_set {
                    if Self::presentation_name_is_beacon(&scan.template_name)
                        || Self::presentation_name_is_beacon(&scan.command_set_name)
                    {
                        context.current_state = ControlBarState::Beacon;
                    } else {
                        context.current_state = ControlBarState::Command;
                    }
                } else if Self::presentation_name_is_beacon(&scan.template_name) {
                    context.current_state = ControlBarState::Beacon;
                } else {
                    context.current_state = ControlBarState::None;
                }
            }

            self.build_queue_data.clear();
            self.displayed_queue_count = 0;
            self.update_portrait_for_object(obj_id);

            if matches!(
                context.current_state,
                ControlBarState::Command
                    | ControlBarState::MultiSelect
                    | ControlBarState::StructureInventory
            ) {
            }

            self.rebuild_command_buttons(&mut context)?;

            if context.current_state == ControlBarState::Command {
                self.populate_build_queue(&mut context, obj_id, effects)?;
            }

            self.context = context;
            return Ok(());
        }

        let Some(obj_arc) = OBJECT_REGISTRY.get_object(obj_id) else {
            // Presentation-only selection residual (host path, no dual-world registry).
            // Wave 1033/1034: C++ OBJECT_STATUS_SOLD / UNSELECTABLE residual — clear bar.
            // Wave 1070: destroyed/masked residual also clears dual-world ControlBar.
            let catalog_entry =
                crate::presentation_translator_residual::translator_catalog_entry(obj_id);
            let catalog_sold =
                self.presentation_sold || catalog_entry.as_ref().map(|e| e.sold).unwrap_or(false);
            // Wave 1034: unselectable residual also clears dual-world ControlBar.
            let catalog_unselectable = catalog_entry
                .as_ref()
                .map(|e| e.unselectable)
                .unwrap_or(false);
            let catalog_destroyed = catalog_entry.as_ref().map(|e| e.destroyed).unwrap_or(false);
            let catalog_masked = catalog_entry.as_ref().map(|e| e.masked).unwrap_or(false);
            if catalog_sold || catalog_unselectable || catalog_destroyed || catalog_masked {
                context.current_state = ControlBarState::None;
                context.available_commands.clear();
                context.construction_queue.clear();
                self.build_queue_data.clear();
                self.displayed_queue_count = 0;
                // Wave 1078: clear OCL/garrison dual residuals with unusable selection.
                // Wave 1079: also clear primary command-set residual (beacon/command).
                // Wave 1080: clear under-construction dual residual with unusable selection.
                self.presentation_ocl_timer_seconds = 0;
                self.presentation_max_garrison = 0;
                self.presentation_garrisoned_count = 0;
                self.presentation_primary_command_set.clear();
                self.presentation_under_construction = false;
                self.presentation_construction_percent = 0.0;
                self.context = context;
                return Ok(());
            }
            // Wave 1028: seed under-construction residual from catalog when freeze unset.
            if !self.presentation_under_construction {
                if let Some(entry) =
                    crate::presentation_translator_residual::translator_catalog_entry(obj_id)
                {
                    // Wave 1080: skip UC/garrison seed for unusable dual catalog entries.
                    let usable = !entry.destroyed
                        && !entry.sold
                        && !entry.disabled
                        && !entry.unselectable
                        && !entry.masked;
                    if usable && entry.under_construction {
                        self.presentation_under_construction = true;
                        self.presentation_construction_percent = entry.construction_percent;
                    }
                    // Wave 1030: seed garrison residual from catalog when freeze unset.
                    if usable && self.presentation_max_garrison == 0 && entry.max_garrison > 0 {
                        self.presentation_max_garrison = entry.max_garrison as usize;
                        self.presentation_garrisoned_count = entry.occupant_count as usize;
                    }
                    // Wave 1031: seed OCL timer residual from catalog.
                    // Wave 1078: skip OCL seed for unusable dual catalog entries.
                    if !entry.destroyed
                        && !entry.sold
                        && !entry.disabled
                        && !entry.unselectable
                        && !entry.masked
                        && self.presentation_ocl_timer_seconds == 0
                        && entry.ocl_timer_seconds > 0
                    {
                        self.presentation_ocl_timer_seconds = entry.ocl_timer_seconds;
                    }
                }
            } else if self.presentation_max_garrison == 0 {
                if let Some(entry) =
                    crate::presentation_translator_residual::translator_catalog_entry(obj_id)
                {
                    // Wave 1081: skip inventory seed for unusable dual catalog entries.
                    if !entry.destroyed
                        && !entry.sold
                        && !entry.disabled
                        && !entry.unselectable
                        && !entry.masked
                        && entry.max_garrison > 0
                    {
                        self.presentation_max_garrison = entry.max_garrison as usize;
                        self.presentation_garrisoned_count = entry.occupant_count as usize;
                    }
                }
            }
            if self.presentation_under_construction {
                context.current_state = ControlBarState::UnderConstruction;
            } else if self.presentation_ocl_timer_seconds > 0 {
                // Wave 1031: C++ CB_CONTEXT_OCL_TIMER residual (after UC, before inventory/command).
                context.current_state = ControlBarState::OclTimer;
            } else if self.presentation_max_garrison > 0
                && self.presentation_primary_command_set.is_empty()
            {
                context.current_state = ControlBarState::StructureInventory;
            } else if self.portrait_state.is_visible
                || !self.presentation_primary_command_set.is_empty()
            {
                // Wave 1032: beacon residual wins over generic Command when freeze says BEACON.
                if Self::presentation_name_is_beacon(&self.presentation_primary_command_set)
                    || Self::presentation_name_is_beacon(&self.portrait_state.portrait_image)
                {
                    context.current_state = ControlBarState::Beacon;
                } else {
                    context.current_state = ControlBarState::Command;
                }
            } else if let Some(entry) =
                crate::presentation_translator_residual::translator_catalog_entry(obj_id)
            {
                // Wave 1027/1032: catalog residual when presentation freezes not yet stamped.
                // Wave 1079: unusable dual catalog residual fail-closed for beacon/command.
                if entry.destroyed
                    || entry.sold
                    || entry.disabled
                    || entry.unselectable
                    || entry.masked
                {
                    context.current_state = ControlBarState::None;
                } else if Self::presentation_name_is_beacon(&entry.template_name)
                    || Self::presentation_name_is_beacon(&entry.command_set_name)
                {
                    context.current_state = ControlBarState::Beacon;
                    if self.presentation_primary_command_set.is_empty()
                        && !entry.command_set_name.is_empty()
                    {
                        self.presentation_primary_command_set = entry.command_set_name.clone();
                    }
                } else if !entry.command_set_name.is_empty() || entry.selectable {
                    context.current_state = ControlBarState::Command;
                    if self.presentation_primary_command_set.is_empty()
                        && !entry.command_set_name.is_empty()
                    {
                        self.presentation_primary_command_set = entry.command_set_name.clone();
                    }
                } else {
                    context.current_state = ControlBarState::None;
                }
            } else {
                context.current_state = ControlBarState::None;
            }
            if matches!(
                context.current_state,
                ControlBarState::Command
                    | ControlBarState::MultiSelect
                    | ControlBarState::StructureInventory
            ) {
            }
            if context.current_state != ControlBarState::None {
                self.rebuild_command_buttons(&mut context)?;
            }
            self.context = context;
            return Ok(());
        };
        let Ok(obj) = obj_arc.read() else {
            context.current_state = ControlBarState::None;
            self.context = context;
            return Ok(());
        };

        if obj.test_status(generals_sim::object::ObjectStatusTypes::Sold) {
            drop(obj);
            context.current_state = ControlBarState::None;
            self.context = context;
            return Ok(());
        }

        let under_construction = obj.test_status(generals_sim::object::ObjectStatusTypes::UnderConstruction);

        if under_construction {
            drop(obj);
            context.current_state = ControlBarState::UnderConstruction;
        } else if self.presentation_ocl_timer_seconds > 0 {
            // Wave 1031: presentation/host OCL timer residual (C++ OCLUpdate module path).
            drop(obj);
            context.current_state = ControlBarState::OclTimer;
        } else {
            let has_command_set = !obj.get_command_set_string().is_empty();

            let has_garrisonable_contain = obj
                .get_contain()
                .and_then(|contain| contain.lock().ok().map(|c| c.is_displayed_on_control_bar()))
                .unwrap_or(false);

            if has_garrisonable_contain && !has_command_set {
                drop(obj);
                context.current_state = ControlBarState::StructureInventory;
            } else if has_command_set {
                // Wave 1032: C++ beacon template residual before generic Command.
                let template_name = obj.get_template_name().to_string();
                let cmd_set = obj.get_command_set_string().to_string();
                drop(obj);
                if Self::presentation_name_is_beacon(&template_name)
                    || Self::presentation_name_is_beacon(&cmd_set)
                {
                    context.current_state = ControlBarState::Beacon;
                } else {
                    context.current_state = ControlBarState::Command;
                }
            } else {
                let template_name = obj.get_template_name().to_string();
                drop(obj);
                // Wave 1032: C++ CB_CONTEXT_BEACON when template matches beacon (no command set).
                if Self::presentation_name_is_beacon(&template_name) {
                    context.current_state = ControlBarState::Beacon;
                } else {
                    context.current_state = ControlBarState::None;
                }
            }
        }

        self.build_queue_data.clear();
        self.displayed_queue_count = 0;
        self.update_portrait_for_object(obj_id);

        if matches!(
            context.current_state,
            ControlBarState::Command
                | ControlBarState::MultiSelect
                | ControlBarState::StructureInventory
        ) {
        }

        self.rebuild_command_buttons(&mut context)?;

        if context.current_state == ControlBarState::Command {
            self.populate_build_queue(&mut context, obj_id, effects)?;
        }

        self.context = context;

        Ok(())
    }
}

impl ControlBar {



}
