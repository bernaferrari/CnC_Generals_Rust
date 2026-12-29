// Startup constructors for state with non-derivable defaults.

impl Default for PauseState {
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

impl EngineStartup {
    fn new(load_state: StartupLoadState, start_in_menu: bool) -> Self {
        Self {
            load_state,
            target_state: Some(if start_in_menu {
                GameState::Menu
            } else {
                GameState::InGame
            }),
            start_in_menu,
            last_loading_title_update: None,
            last_reported_progress: 0.0,
            loading_phase: DEFAULT_LOADING_PHASE.to_string(),
            last_progress_change_at: Instant::now(),
            last_stall_warning_at: None,
            stall_events: 0,
            max_stall_duration: Duration::ZERO,
            health_summary_logged: false,
            loading_overlay_active: false,
            #[cfg(feature = "game_client")]
            active_load_screen: None,
            fps_rollback: None,
        }
    }
}

impl ShellSession {
    fn capture_application() -> Self {
        Self {
            shell_menu_active: false,
            #[cfg(feature = "game_client")]
            replay_menu_metadata:
                game_client::gui::shell::replay_menu::ReplayMenuMetadataPolicy::capture_application(
                ),
            menu_loading_tick_accumulator: Duration::ZERO,
            menu_loading_last_tick: Instant::now(),
            active_menu_shell_hook: None,
            pending_shell_model_prewarm: VecDeque::new(),
            menu_enter_frame: None,
            shell_ui_enqueued_frame: None,
            last_shell_prewarm_log: None,
            shell_prewarm_completion_logged: false,
            menu_world_frames_rendered: 0,
            last_slow_menu_tick_log: None,
        }
    }
}

impl HostFrameClock {
    fn from_preferences(
        root: &Path,
        fps_limiter: super::super::fps_limiter::FpsLimiterState,
    ) -> Self {
        Self {
            render_limit: super::super::render_limit::RenderLimit::load(root),
            fps_limiter,
            fps_limiter_last_tick: None,
            frame_counter: 0,
            render_call_count: 0,
            fps: 0.0,
            average_fps_tracker: super::super::run_loop::AverageFpsTracker::new(),
            last_frame_timing: None,
            fixed_logic_step: None,
            frame_clock: FrameClock::new(),
        }
    }
}

impl Default for OverlayOptions {
    fn default() -> Self {
        Self {
            show_health_bars: true,
            show_fps: false,
            // Ctrl+F3 is the all-unit diagnostic. Normal movement uses
            // the selected unit's remaining route in modern_order_paths.
            show_move_lines: false,
            show_attack_lines: false,
        }
    }
}
