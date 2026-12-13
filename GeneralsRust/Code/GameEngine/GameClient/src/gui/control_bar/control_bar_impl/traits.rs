// Split from `gui/control_bar/control_bar.rs` dump. Included by `control_bar_impl/mod.rs`.

impl ControlBar {
    pub fn init(
        &mut self,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
        effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
    ) -> Result<(), Box<dyn Error>> {
        if self.native_hud { return Ok(()); }
        log::info!("Initializing Control Bar");
        self.ensure_generals_exp_layout(receiving_manager, effects);
        leftover_ensure_named_window(WIN_U_ATTACK, receiving_manager, effects);
        leftover_ensure_named_window(BUTTON_GENERAL, receiving_manager, effects);
        leftover_ensure_named_window(BUTTON_LARGE, receiving_manager, effects);
        leftover_ensure_named_window(CONTROL_BAR_PARENT, receiving_manager, effects);

        log::info!("Control Bar initialized successfully");
        Ok(())
    }

    pub fn update_tick(
        &mut self,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
        effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
    ) -> Result<(), Box<dyn Error>> {
        let delta_time = Duration::from_millis(33);
        self.update(delta_time, receiving_manager, effects)?;
        Ok(())
    }

    pub fn reset(
        &mut self,
        receiving_manager: &mut crate::gui::window_manager::WindowManager,
    ) -> Result<(), Box<dyn Error>> {
        log::info!("Resetting Control Bar");
        self.discard_pending_command_clicks();
        crate::gui::gui_callbacks::control_bar_popup_description::reset_build_tooltip_layout_owned(
            &mut self.tooltip,
            receiving_manager,
        );

        {
            let mut context = &mut self.context;
            *context = ControlBarContext::default();
        }

        self.button_states.clear();
        self.shortcut_animation.reset();
        self.build_queue_data.clear();
        self.presentation_production_images.clear();
        self.displayed_queue_count = 0;
        self.ui_dirty = false;
        self.flash_active = false;
        self.command_button_flash_counts.clear();
        self.control_bar_stage = ControlBarStage::Default;
        self.portrait_state = PortraitDisplayState::default();
        self.science_state = SciencePurchaseState::default();
        self.receiving_purchase_sciences = None;
        self.general_button_images = None;
        self.gen_star_flash = true;
        self.last_flashed_at_point_value = -1;
        self.radar_attack_glow_on = false;
        self.remaining_radar_attack_glow_frames = 0;
        self.science_layout_loaded = false;
        if self.rally_point_drawable_id != 0 {
            gamelogic::helpers::TheGameClient.destroy_drawable(self.rally_point_drawable_id);
        }
        self.rally_point_drawable_id = 0;
        self.default_control_bar_captured = false;
        // C++ resetControlBar calls hideSpecialPowerShortcut first
        // (ControlBar.cpp:1272) — hide with the layout name still bound so
        // the old game's GenPowersShortcutBar column cannot leak into the
        // next session.
        self.hide_special_power_shortcut(receiving_manager);
        self.special_power_shortcut_layout.clear();
        self.special_power_shortcuts.clear();
        self.special_power_shortcut_count = 0;
        self.receiving_shortcuts = None;
        // C++ resetControlBar re-runs switchToContext(CB_CONTEXT_NONE)
        // (ControlBar.cpp:1304), so re-arm the one-shot entry evaluation.
        self.ingame_entry_context_applied = false;
        self.radar_glow_window_enabled = true;
        self.displayed_construct_percent = -1.0;
        self.displayed_ocl_timer_seconds = 0;
        self.presentation_money = None;
        self.presentation_power = (0, 0);
        self.presentation_can_make.clear();
        self.presentation_build_costs.clear();
        self.presentation_buildable_hidden.clear();
        self.presentation_command_overrides.clear();
        self.presentation_unlocked_sciences.clear();
        self.presentation_science_ids = None;
        self.presentation_selected_player = None;
        self.presentation_selected_context = None;
        self.presentation_beacon_caption.clear();
        self.presentation_selected_objects.clear();
        #[cfg(test)]
        {
            self.last_science_transition_group = None;
        }
        self.last_displayed_money = -1;

        Ok(())
    }
}

impl Default for ControlBar {
    fn default() -> Self {
        Self::new()
    }
}

impl Default for ButtonState {
    fn default() -> Self {
        Self {
            enabled: true,
            visible: true,
            pressed: false,
            progress: 0.0,
            flash_time: None,
            availability: CommandAvailability::Available,
            check_like_active: false,
        }
    }
}
