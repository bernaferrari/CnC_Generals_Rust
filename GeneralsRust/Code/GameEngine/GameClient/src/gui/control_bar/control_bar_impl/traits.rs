// Reset and defaults. Included by `control_bar_impl/mod.rs`.

impl ControlBar {
    /// Forget the previous match. Definitions, the bound world and the local
    /// display preferences stay.
    pub fn reset(&mut self) -> Result<(), Box<dyn Error>> {
        log::info!("Resetting Control Bar");
        if self.rally_point_drawable_id != 0 {
            gamelogic::helpers::TheGameClient.destroy_drawable(self.rally_point_drawable_id);
        }
        self.rally_point_drawable_id = 0;
        self.context = ControlBarContext::default();
        self.button_states.clear();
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
        self.receiving_shortcuts = None;
        self.presentation_money = None;
        self.presentation_can_make.clear();
        self.presentation_build_costs.clear();
        self.presentation_buildable_hidden.clear();
        self.presentation_command_overrides.clear();
        self.presentation_unlocked_sciences.clear();
        self.presentation_science_ids = None;
        self.presentation_selected_player = None;
        self.presentation_selected_context = None;
        self.presentation_selected_objects.clear();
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
            progress: 0.0,
            availability: CommandAvailability::Available,
            check_like_active: false,
        }
    }
}
