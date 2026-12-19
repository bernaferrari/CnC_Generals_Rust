//! Command bar border colors, queue display accessors, selection update, and button state refresh.

use super::*;

impl ControlBar {
    // ---------------------------------------------------------------------------
    // Command bar border colors
    // C++ ControlBar.cpp:2361-2397, 2887-2893
    // ---------------------------------------------------------------------------

    pub fn set_command_bar_border_colors(
        &mut self,
        build: Option<u32>,
        action: Option<u32>,
        upgrade: Option<u32>,
        system: Option<u32>,
    ) {
        self.border_colors.build = build;
        self.border_colors.action = action;
        self.border_colors.upgrade = upgrade;
        self.border_colors.system = system;
    }

    pub fn get_border_color_for_type(
        &self,
        border_type: CommandButtonMappedBorderType,
    ) -> Option<u32> {
        match border_type {
            CommandButtonMappedBorderType::Build => self.border_colors.build,
            CommandButtonMappedBorderType::Upgrade => self.border_colors.upgrade,
            CommandButtonMappedBorderType::Action => self.border_colors.action,
            CommandButtonMappedBorderType::System => self.border_colors.system,
            CommandButtonMappedBorderType::None => None,
        }
    }

    // ---------------------------------------------------------------------------
    // Build queue display helpers
    // C++ ControlBar.cpp:2832-2870
    // ---------------------------------------------------------------------------

    pub fn get_displayed_construct_percent(&self) -> f32 {
        self.displayed_construct_percent
    }

    pub fn get_displayed_ocl_timer_seconds(&self) -> u32 {
        self.displayed_ocl_timer_seconds
    }

    pub fn get_displayed_queue_count(&self) -> usize {
        self.displayed_queue_count
    }

    // ---------------------------------------------------------------------------
    // Communicator hide
    // C++ ControlBar.cpp:2897-2902
    // ---------------------------------------------------------------------------

    pub fn hide_communicator(
        &mut self,
        hide: bool,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
    ) {
        if let Some(window) =
            receiving_manager.find_window_by_name("ControlBar.wnd:PopupCommunicator")
        {
            let _ = receiving_manager.hide_window(&window, hide);
        }
    }

    // ---------------------------------------------------------------------------
    // Selection update (external entry point)
    // ---------------------------------------------------------------------------

    pub fn update_for_selection(
        &mut self,
        selected_objects: Vec<u32>,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
        effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        {
            let mut context = &mut self.context;
            context.selected_objects = selected_objects;
        }
        self.mark_ui_dirty();
        self.update(Duration::from_millis(33), receiving_manager, effects)?;
        self.apply_pending_control_bar_stage(receiving_manager, effects);
        Ok(())
    }

    /// Install the receiving frame's selection before the next ControlBar update.
    pub fn admit_presentation_selection(&mut self, local_player_id: u32, selected_objects: Vec<u32>) {
        self.context.player_id = local_player_id;
        self.context.selected_objects = selected_objects;
        self.mark_ui_dirty();
    }

    pub fn set_observer_mode(&mut self, observer: bool) {
        self.observer_mode = observer;
        self.mark_ui_dirty();
    }

    pub(super) fn refresh_button_states(&mut self, context: &ControlBarContext, player_id: u32) {
        let mut refreshed = HashMap::new();
        for button in &context.available_commands {
            let mut state = self
                .button_states
                .get(&button.command_name)
                .cloned()
                .unwrap_or_default();
            state.visible = true;
            refreshed.insert(button.command_name.clone(), state);
        }

        let crate_has = |science: ScienceType| -> bool {
            if let Some(ids) = &self.presentation_science_ids {
                return ids.contains(&science);
            }
            if let Some(port) = self.control_bar_roster_port() {
                // Keep the legacy get_player(player_id).or_else(local_player)
                // precedence, but evaluate both branches in the owning world.
                return port
                    .player_or_local_has_science(player_id as PlayerIndex, science)
                    .unwrap_or(false);
            }
            // Ownerless compatibility harness fallback.
            logic_player_list()
                .read()
                .ok()
                .and_then(|list| {
                    list.get_player(player_id as PlayerIndex)
                        .cloned()
                        .or_else(|| list.get_local_player().cloned())
                })
                .and_then(|arc| arc.read().ok().map(|p| p.has_science(science)))
                .unwrap_or(false)
        };

        for (name, state) in refreshed.iter_mut() {
            if let Some(button) = context
                .available_commands
                .iter()
                .find(|b| &b.command_name == name)
            {
                if let Some(&first_id) = context.selected_objects.first() {
                    match self.get_command_availability(button, first_id, player_id) {
                        Ok(availability) => {
                            state.availability = availability;
                            state.enabled = matches!(
                                availability,
                                CommandAvailability::Available | CommandAvailability::Active
                            );
                            state.check_like_active = availability == CommandAvailability::Active;
                        }
                        Err(_) => {
                            state.enabled = false;
                            state.availability = CommandAvailability::Restricted;
                        }
                    }
                }
                if matches!(button.command_type, CommandType::QueueUpgrade)
                    && !command_button_science_vec_owned(
                        &crate_has,
                        &self.science_state.unlocked_sciences,
                        &button.sciences_ids,
                        &button.sciences,
                    )
                {
                    state.enabled = false;
                    state.availability = CommandAvailability::Restricted;
                }
            }
        }

        self.button_states = refreshed;
    }

    pub fn get_context(&self) -> &ControlBarContext {
        &self.context
    }

    pub fn get_build_queue_data(&self) -> &[BuildQueueEntry] {
        &self.build_queue_data
    }

    pub fn get_button_state(&self, command_name: &str) -> Option<&ButtonState> {
        self.button_states.get(command_name)
    }

    pub fn command_availability(&self, command_name: &str) -> Option<CommandAvailability> {
        self.button_states
            .get(command_name)
            .map(|state| state.availability)
    }

    pub fn is_ui_dirty(&self) -> bool {
        self.ui_dirty
    }

    pub fn get_current_state(&self) -> ControlBarState {
        self.context.current_state
    }
}
