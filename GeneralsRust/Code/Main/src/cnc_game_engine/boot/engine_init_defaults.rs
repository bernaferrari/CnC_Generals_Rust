// Component defaults used when constructing the owning type.

impl Default for crate::cnc_game_engine::types::SimulationDriver {
    fn default() -> Self {
        Self {
            last_tick_meta: None,
            sim_feedback: std::collections::VecDeque::new(),
            sim_worker: None,
            #[cfg(feature = "game_client")]
            pending_material_observations: None,
            pending_published_tick: None,
            pending_recorded_effects: None,
            next_sim_tick_at: None,
            observe_sim_frame: None,
        }
    }
}

impl Default for crate::cnc_game_engine::types::KeyState {
    fn default() -> Self {
        Self {
            keys_pressed: HashSet::new(),
            physical_keys: Default::default(),
            meta_force_attack_held: false,
            meta_force_move_held: false,
        }
    }
}

impl Default for crate::cnc_game_engine::types::OrderInput {
    fn default() -> Self {
        Self {
            #[cfg(feature = "game_client")]
            pending_bar_inputs: Vec::new(),
            sticky_waypoint_mode: false,
            #[cfg(gpui_menu_native)]
            build_plans: Default::default(),
            planned_orders: Default::default(),
            squad_care: Default::default(),
            #[cfg(feature = "game_client")]
            told: Default::default(),
            #[cfg(feature = "game_client")]
            plights: Default::default(),
            production_loops: Default::default(),
            sticky_auto_attack: false,
            pending_structure_placement: None,
            pending_map_command: None,
            physical_gather_carrier_ids: HashSet::new(),
            pending_physical_gather_attempts: Vec::new(),
        }
    }
}

impl Default for crate::cnc_game_engine::types::ViewControls {
    fn default() -> Self {
        Self {
            look_at_modes: super::super::mouse::LookAtHostModes::default(),
            view_bookmarks: [None; 8],
            rotate_left_held: false,
            rotate_right_held: false,
            zoom_in_held: false,
            zoom_out_held: false,
            tracking_selection: false,
        }
    }
}

impl Default for crate::cnc_game_engine::types::PauseState {
    fn default() -> Self {
        Self {
            game_paused: false,
            pause_input_enabled_memory: true,
            pause_mouse_visible_memory: true,
            quit_menu_host_active: false,
            popup_host_pause_owned: false,
            popup_host_pause_music: false,
        }
    }
}
