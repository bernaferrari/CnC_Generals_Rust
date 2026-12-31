pub(crate) struct HostAudio {
    #[cfg(feature = "game_client")]
    pub(super) menu_audio: super::menu_audio::NativeMenuAudioService,
    pub(crate) subsystem_audio_has_focus: bool,
}

pub(crate) struct EngineStartup {
    // Cancel the receiving worker before later engine fields are dropped.
    pub(crate) load_state: StartupLoadState,
    pub(crate) target_state: Option<GameState>,
    pub(crate) start_in_menu: bool,
    pub(crate) last_loading_title_update: Option<Instant>,
    pub(crate) last_reported_progress: f32,
    pub(crate) loading_phase: String,
    pub(crate) last_progress_change_at: Instant,
    pub(crate) last_stall_warning_at: Option<Instant>,
    pub(crate) stall_events: u32,
    pub(crate) max_stall_duration: Duration,
    pub(crate) health_summary_logged: bool,
    pub(crate) loading_overlay_active: bool,
    #[cfg(feature = "game_client")]
    pub(crate) active_load_screen: Option<game_client::gui::load_screen::LoadScreenKind>,
    pub(crate) fps_rollback: Option<super::fps_limiter::FpsLimiterState>,
}

pub(crate) struct ApplicationHost {
    /// Application archive service shared with actual loading workers. Mutable
    /// match state never belongs to this service.
    pub(crate) application_assets: Arc<std::sync::Mutex<crate::assets::manager::AssetManager>>,
    /// What the active mods' files looked like when they were last read.
    pub(super) mod_stamp: u64,
    /// Native subsystems share this engine's lifetime and are updated in C++ order.
    pub(crate) subsystem_manager: crate::subsystem_manager::SubsystemManager,
    pub(crate) window: Arc<HostWindow>,
    #[cfg(gpui_menu_native)]
    pub(super) gpui_menu: Option<super::gpui_menu_host::GpuiMenuHost>,
    #[allow(dead_code)] // C++ parity: stored for future command-line query access
    pub(crate) command_line: Arc<CommandLineArgs>,
    /// Mirrors the message processor's focus transition so subsystem callbacks
    /// remain transition-triggered while their manager stays engine-owned.
    pub(crate) subsystem_app_active: bool,
    pub(crate) is_windowed: bool,
    pub(super) native_display: super::native_display::NativeDisplayState,
}

pub(crate) struct RenderHost {
    // C++ SAGE equivalent rendering subsystems
    /// Host-owned WW3D engine (no process singleton).
    pub(crate) ww3d: ww3d_engine::SharedEngine,
    pub(crate) graphics_system: GraphicsSystem,
    pub(crate) render_pipeline: RenderPipeline,
    /// `-interpolate` command-line flag, read once at boot. Drives per-render
    /// alpha passed to the pipeline; off keeps collect byte-identical.
    pub(crate) render_interpolation: bool,
    /// Draw-module class names keyed by object template. Filled only when the
    /// asset manager actually has that definition, and cleared on world replace.
    pub(crate) draw_module_name_cache:
        std::cell::RefCell<HashMap<String, std::sync::Arc<Vec<String>>>>,
    /// Kind-name lists keyed by the KindOf bitset. The set does not change
    /// per object after spawn, so presents share one `Arc`.
    pub(crate) kind_name_cache: std::cell::RefCell<HashMap<u128, std::sync::Arc<Vec<String>>>>,
    /// Map-lifetime immutable terrain payload shared by presentation frames.
    ///
    /// C++ keeps its `WorldHeightMap` alive in `W3DTerrainVisual` for the map
    /// lifetime. This host cache mirrors that ownership boundary so handing a
    /// frame to the render pipeline does not clone the full height/blend data.
    pub(crate) presentation_terrain_cache: PresentationTerrainCache,
    /// True right after a `SimWorker` tick lands, ensuring Main refreshes `render_items`
    /// and `last_prepared_particles` once before launching the next tick.
    pub(in crate::cnc_game_engine) needs_scene_recollect: bool,
    /// Headless multi-instance runner only: skip the post-logic presentation
    /// build for frames that will not be rendered (see [`PresentationDefer`]).
    pub(crate) presentation_defer: PresentationDefer,
    /// Runtime-only identity epoch for direct host Drawable associations.
    ///
    /// Object IDs are reused by reset, map install, and restore.  This epoch is
    /// intentionally not part of a snapshot: C++ reconstructs Drawable
    /// associations and clears volatile shroud history at those boundaries.
    pub(crate) host_direct_visual_world_epoch: u64,
    #[cfg(feature = "game_client")]
    pub(crate) settled_drawables: SettledDrawables,
}

pub(crate) struct ClientControl {
    // Platform message handling
    pub(crate) message_processor: WindowMessageProcessor,
    #[cfg(not(feature = "game_client"))]
    pub(super) host_message_stream: game_engine::common::message_stream::MessageStream,
    // Game client — C++ parity: TheGameClient singleton, wired into Main's frame loop
    // for drawable updates and display draw. Full GameClient::update() OS-input path
    // is not used (Main owns input→commands); drawables always tick with the frame.
    #[cfg(feature = "game_client")]
    pub(crate) game_client: game_client::core::game_client::GameClient,
    /// ControlBar selection panel (portrait + health). Presentation-fed; WND load optional.
    #[cfg(feature = "game_client")]
    pub(crate) control_bar: game_client::gui::control_bar::ControlBar,
    /// Last presentation-overlaid UI state (selection health/minimap identity retained
    /// after render build so consumers are not dropped each frame).
    pub(crate) last_ui_state: Option<GameUIState>,
    /// Retail DIPLOMACY KEY_TAB residual panel.
    pub(crate) diplomacy_panel: crate::ui::DiplomacyPanel,
    /// Retail CHAT_EVERYONE / CHAT_ALLIES residual panel.
    pub(crate) chat_panel: crate::ui::ChatPanel,
    // UI system
    pub(crate) ui_manager: UIManager,
}

pub(crate) struct MatchTransition {
    // Game state machine - matches C++ GameEngine m_quitting and state management
    pub(crate) current_state: GameState,
    pub(crate) pending_state: Option<GameState>,
    /// Main campaign metadata/progression owner admitted from this engine's
    /// accepted user-data root. GameLogic receives immutable map contexts only.
    pub(crate) campaign_manager: crate::save_load::CampaignManager,
    /// Immutable victory rules resolved from this engine's ordered content sources.
    pub(crate) map_victory_rules: Arc<crate::game_logic::victory_conditions::MapVictoryRules>,
    /// Immutable engine definition input captured before startup map overrides.
    pub(crate) default_starting_cash: u32,
    pub(super) rejected_native_worlds: super::map_native_admission::RejectedNativeWorlds,
    /// Receiving application's last explicitly selected/requested map. C++
    /// stores this in process WritableGlobalData::map_name; Main keeps the
    /// fallback with its own startup and NewGame admissions instead.
    pub(crate) application_map_fallback: Option<String>,
    pub(super) last_new_game_identity: Option<super::dispatch::LastNewGameIdentity>,
    /// Parked UI match start waiting for the next Loading tick to call `load_map`.
    pub(crate) pending_match_start: Option<PendingMatchStart>,
    #[cfg(feature = "game_client")]
    pub(crate) source_new_game_background:
        Option<std::rc::Rc<std::cell::RefCell<game_client::gui::window_manager::WindowLayout>>>,
}

pub(crate) struct ShellSession {
    /// C++ shell layout admission latch for this app.
    pub(crate) shell_menu_active: bool, // C++ parity: Shell::push("Menus/MainMenu.wnd") / Shell::pop()
    /// Immutable application definitions/text; captured at content admission,
    /// never polled from shared registries by OS mouse/key dispatch.
    #[cfg(feature = "game_client")]
    pub(super) replay_menu_metadata: game_client::gui::shell::replay_menu::ReplayMenuMetadataPolicy,
    pub(crate) menu_loading_tick_accumulator: Duration,
    pub(crate) menu_loading_last_tick: Instant,
    pub(crate) active_menu_shell_hook: Option<&'static str>,
    // Model loading state
    pub(crate) pending_shell_model_prewarm: VecDeque<String>,
    pub(crate) menu_enter_frame: Option<u64>,
    pub(crate) shell_ui_enqueued_frame: Option<u64>,
    pub(crate) last_shell_prewarm_log: Option<Instant>,
    pub(crate) shell_prewarm_completion_logged: bool,
    /// How many Menu frames have rendered the full world scene so far.
    /// The first few Menu frames skip the world render to avoid a freeze while
    /// models/textures/terrain are loaded lazily for the first time.
    pub(crate) menu_world_frames_rendered: u32,
    pub(crate) last_slow_menu_tick_log: Option<Instant>,
}

#[derive(Default)]
pub(crate) struct SimulationDriver {
    /// Small immutable simulation metadata paired with `last_presentation_frame`.
    pub(in crate::cnc_game_engine) last_tick_meta:
        Option<std::sync::Arc<super::tick_meta::PublishedTickMeta>>,
    /// Ordered feedback messages from client/render back to the simulation owner.
    pub(in crate::cnc_game_engine) sim_feedback:
        std::collections::VecDeque<super::tick_meta::SimFeedback>,
    /// Last logical size requested while the simulation owned the camera.
    #[cfg(feature = "game_client")]
    pub(in crate::cnc_game_engine) pending_viewport_size: Option<(u32, u32)>,
    /// Simulation owner during real-time gameplay.
    pub(in crate::cnc_game_engine) sim_worker: Option<super::sim_worker::SimWorker>,
    /// Cached pre-resolved material observations delivered by `SimWorker` for
    /// the current frame so `host_prepare_presentation_materials` skips `GameLogic`.
    #[cfg(feature = "game_client")]
    pub(in crate::cnc_game_engine) pending_material_observations:
        Option<Result<Vec<super::presentation_materials::PreResolvedMaterialObservation>, String>>,
    /// Completed `SimWorker` tick recovered without fencing Metal, waiting to
    /// be attached after the next `GameLogic` step finishes overlapping submit.
    pub(in crate::cnc_game_engine) pending_published_tick:
        Option<Box<super::sim_worker::PublishedTick>>,
    /// Ordered terrain/audio/UI side effects recorded during an async `SimWorker` tick.
    pub(in crate::cnc_game_engine) pending_recorded_effects:
        Option<super::recorded_effects::RecordedEffectBatch>,
    /// Fixed-deadline 30 Hz scheduler target for the next `TickAndPublish` job.
    pub(in crate::cnc_game_engine) next_sim_tick_at: Option<Instant>,
    /// An exact logic tick the host must observe before simulation can advance.
    pub(in crate::cnc_game_engine) observe_sim_frame: Option<u32>,
}

#[derive(Default)]
pub(crate) struct ScreenEffects {
    /// Persistent heat, wetness, disturbance and scorch fed by presented
    /// frames and shared by every environmental consumer.
    pub(crate) world_environment: crate::presentation_frame::WorldEnvironment,
    #[cfg(feature = "game_client")]
    pub(crate) collapse_dust: super::collapse_dust::CollapseDustTracker,
    #[cfg(feature = "game_client")]
    pub(crate) crash_breakup: super::crash_breakup::CrashBreakupTracker,
    #[cfg(feature = "game_client")]
    pub(crate) gunfire: super::gunfire::GunfireTracker,
    /// Cached particle snapshot reused across interpolated frames while `SimWorker`
    /// owns `ParticleSystemManager`.
    #[cfg(feature = "game_client")]
    pub(super) last_prepared_particles:
        Option<crate::graphics::render_pipeline::NativeParticleFrame>,
    /// Draw-time gas evolves while the worker owns the next logic tick.
    /// It stays with the display through every worker handoff.
    #[cfg(feature = "game_client")]
    pub(super) gas_banks: game_client::effects::particle_renderer::GasBanks,
    /// Last logic frame whose step count was applied to client visuals.
    pub(crate) host_visual_logic_frame_applied: Option<u32>,
    /// Last logic frame applied to snow and Anim2D.
    pub(crate) host_snow_logic_frame_applied: Option<u32>,
    /// Menu/boot client cadence belongs to this engine, survives match reset,
    /// and has no snapshot representation (C++ SnowManager::reset keeps time).
    pub(super) host_snow_client_only_last_tick: Option<Instant>,
}

impl ScreenEffects {
    pub(super) fn reset_world(&mut self) {
        self.world_environment = Default::default();
        #[cfg(feature = "game_client")]
        {
            self.collapse_dust = Default::default();
            self.crash_breakup = Default::default();
            self.gunfire = Default::default();
            self.gas_banks = Default::default();
            self.last_prepared_particles = None;
        }
    }
}

pub(crate) struct SaveSession {
    #[cfg(all(feature = "game_client", not(target_arch = "wasm32")))]
    pub(super) save_capture: super::save_preview::SaveCapture,
    pub(crate) save_file_manager: SaveFileManager,
    pub(super) autosave_clock: super::autosave::AutosaveClock,
    /// Main owns Rust snapshot persistence, while PopupSaveLoad owns the retail
    /// WND interaction.  This latches installation of the small typed bridge
    /// between the two so a normal mouse-driven popup never writes Common's
    /// separate GameState snapshot by accident.
    /// A runtime acceptance command chooses a deterministic slot/display name
    /// before it drives the real "New Save Game" confirmation.  The WND only
    /// supplies the description for that pseudo-row, so consume these once the
    /// confirmed callback reaches Main's actual save authority.
    pub(crate) pending_popup_save_slot: Option<String>,
    pub(crate) pending_popup_save_display_name: Option<String>,
}

#[derive(Default)]
pub(crate) struct PublishedMatch {
    /// Host-owned match mode residual set after a successful match
    /// world start or restore.
    /// Prefer over live GameLogic::game_mode when presentation freeze is missing.
    pub(crate) game_mode: Option<GameMode>,
    /// Host-owned match map / local player / AI difficulty.
    pub(crate) map_name: Option<String>,
    pub(crate) local_player_id: Option<u32>,
    pub(crate) ai_difficulty: Option<crate::ai::AIDifficulty>,
    /// Host-owned sim timing (prefer over live GameLogic probes).
    pub(crate) visual_speed: Option<f32>,
    pub(crate) time_frozen: Option<bool>,
    pub(crate) total_play_time: Option<f32>,
    pub(crate) logic_frame: Option<u32>,
    pub(crate) logic_steps: Option<(u32, bool, f32)>,
    pub(crate) in_replay: Option<bool>,
    /// Host-owned shell/team residuals for presentation_or_boot peels.
    pub(crate) in_shell: Option<bool>,
    pub(crate) local_team: Option<crate::game_logic::Team>,
    /// Host-owned diplomacy / template / sciences.
    pub(crate) diplomacy_players: Option<Vec<crate::presentation_frame::PresentationPlayerInfo>>,
    pub(crate) known_template_names: Option<std::sync::Arc<Vec<String>>>,
    pub(crate) unlocked_sciences: Option<std::collections::HashMap<u32, Vec<String>>>,
    pub(crate) local_team_sample_pos: Option<[f32; 3]>,
    /// Host-owned match outcome (victory peels).
    pub(crate) over: Option<bool>,
    pub(crate) victory_label: Option<String>,
    /// Meaningful when `host_match_over == Some(true)`: None=draw, Some(id)=winner.
    pub(crate) victory_winner: Option<Option<u32>>,
    pub(crate) victory_summary: Option<crate::game_logic::VictorySummary>,
    /// Boot victory condition (single evaluate stamp).
    /// None = not stamped; Some(None) = no winner yet; Some(Some(cond)) = outcome.
    pub(crate) boot_victory_condition: Option<Option<crate::game_logic::VictoryCondition>>,
    /// Host-owned multiplayer (presentation dual-read peel).
    pub(crate) in_multiplayer: Option<bool>,
    /// Host-owned world bounds (min, max).
    pub(crate) world_bounds: Option<(glam::Vec3, glam::Vec3)>,
    /// Host-owned first-opponent (debug victory hotkey peel).
    pub(crate) first_opponent_id: Option<Option<u32>>,
}

#[derive(Default)]
pub(crate) struct LocalCommandFacts {
    /// Host-owned local train producers (barracks / other).
    pub(crate) local_barracks_ids: Option<Vec<crate::game_logic::ObjectId>>,
    pub(crate) local_producer_ids: Option<Vec<crate::game_logic::ObjectId>>,
    pub(crate) local_unfinished_producer_ids: Option<Vec<crate::game_logic::ObjectId>>,
    /// Host-owned selection (peels player_selected_objects boot dual-read).
    pub(crate) selected_ids: Option<Vec<crate::game_logic::ObjectId>>,
    /// Host-owned purchasable science residual per player.
    pub(crate) purchasable_sciences:
        Option<std::collections::HashMap<u32, std::collections::HashSet<String>>>,
    /// Host-owned local science purchase points.
    pub(crate) local_science_purchase_points: Option<i32>,
    /// Local supplies (presentation stamp; supplies floor peel).
    pub(crate) local_supplies: Option<u32>,
    /// Per-frame legal-build residual cache (construct pad scan peel).
    pub(crate) host_legal_build_cache_frame: Option<u32>,
    pub(crate) host_legal_build_cache:
        std::collections::HashMap<(crate::game_logic::Team, i32, i32, u64, u32), u32>,
}

#[derive(Default)]
pub(crate) struct ViewControls {
    // Camera system
    pub(in crate::cnc_game_engine) look_at_modes: super::mouse::LookAtHostModes,
    /// Retail SAVE_VIEW1..8 / VIEW_VIEW1..8 camera bookmark residual (F1-F8).
    pub(crate) view_bookmarks: [Option<Vec3>; 8],
    pub(crate) rotate_left_held: bool,
    pub(crate) rotate_right_held: bool,
    pub(crate) zoom_in_held: bool,
    pub(crate) zoom_out_held: bool,
    /// Retail TOGGLE_CAMERA_TRACKING_DRAWABLE.
    pub(crate) tracking_selection: bool,
}

pub(crate) struct HostFrameClock {
    /// The engine's own limiter. Its configured rate is captured after config,
    /// command-line and GameLOD admission; scripts and NewGame may only change
    /// this receiving engine's current rate and enabled bit.
    pub(super) render_limit: super::render_limit::RenderLimit,
    pub(crate) fps_limiter: super::fps_limiter::FpsLimiterState,
    pub(crate) fps_limiter_last_tick: Option<Instant>,
    pub(crate) frame_counter: u32,
    pub(crate) render_call_count: u32,
    pub(crate) fps: f32,
    pub(super) average_fps_tracker: super::run_loop::AverageFpsTracker,
    pub(crate) last_frame_timing: Option<FrameTiming>,
    /// Host-chosen logic delta per update. `None` (the `generals` run
    /// loop) feeds the measured frame time; the multi-instance host sets one
    /// logic frame (1/30 s) so each update steps the logic exactly once, as
    /// C++ GameEngine::update runs one TheGameLogic->UPDATE() per frame and
    /// paces frames with the FPS limit (GameEngine.cpp:732-752, 856-866).
    pub(crate) fixed_logic_step: Option<Duration>,
    pub(crate) frame_clock: FrameClock,
}

#[derive(Default)]
pub(crate) struct KeyState {
    // Input state
    pub(crate) keys_pressed: HashSet<Key>,
    pub(super) physical_keys: super::input::PhysicalPresses,
    /// CommandMap BEGIN/END_FORCEATTACK remap (C++ MetaEvent, not only Ctrl).
    pub(crate) meta_force_attack_held: bool,
    /// CommandMap BEGIN/END_FORCEMOVE remap.
    pub(crate) meta_force_move_held: bool,
}

#[derive(Default)]
pub(crate) struct OrderInput {
    #[cfg(feature = "game_client")]
    pub(super) pending_bar_inputs: Vec<super::control_bar_bridge::CapturedBarInput>,
    /// C++ sticky waypoint mode (Alt hold still works; Z toggles).
    pub(crate) sticky_waypoint_mode: bool,
    #[cfg(gpui_menu_native)]
    pub(super) build_plans: super::gpui_single_host::build_plans::BuildPlans,
    pub(super) planned_orders: super::modern_orders::PlannedOrders,
    pub(super) squad_care: super::squad_care::SquadCare,
    /// What the click under the pointer would set off, in words.
    #[cfg(feature = "game_client")]
    pub(super) told: std::cell::RefCell<Option<super::foresight::Told>>,
    /// What each unit is going through, and until when to go on saying so.
    #[cfg(feature = "game_client")]
    pub(super) plights: std::cell::RefCell<super::foresight::Plights>,
    pub(super) production_loops: super::modern_production::ProductionLoops,
    /// Sticky auto-attack (Ctrl+Shift+A): convert plain moves to attack-move.
    pub(crate) sticky_auto_attack: bool,
    pub(crate) pending_structure_placement: Option<PendingStructurePlacement>,
    /// C++ context command awaiting map click (AttackMove/Guard/SetRally residual).
    pub(crate) pending_map_command: Option<PendingMapCommand>,
    /// Carrier IDs admitted only from a successful physical right-click Gather
    /// command for the local player. `ReturningResources` drop-off events are
    /// matched against this set before they may latch physical evidence.
    pub(crate) physical_gather_carrier_ids: HashSet<ObjectId>,
    /// Physical Gather clicks awaiting their deferred command-phase acceptance
    /// event. Entries live only across the next logic-step command phase; exact
    /// command fingerprint matching keeps AI/injected Gather traffic out.
    pub(crate) pending_physical_gather_attempts: Vec<super::mouse::PhysicalGatherAttempt>,
}

#[derive(Default)]
pub(crate) struct PointerInput {
    pub(crate) mouse_position: (f32, f32),
    /// True after a real OS/inject cursor move. Boot default (0,0) must not
    /// edge-scroll the camera off the map (C++ uses the live Win32 cursor).
    pub(crate) mouse_cursor_seen: bool,
    pub(crate) mouse_world_position: Vec3,
    /// Last applied context cursor (avoid spam set_cursor).
    pub(crate) last_context_cursor: Option<&'static str>,
    /// C++ `GlobalData::m_useAlternateMouse`, consumed by Main's sole
    /// AuthorityOnly physical world-input path.  GameClient keeps its own
    /// legacy consumers; live Options updates cross the typed host bridge.
    pub(crate) use_alternate_mouse: bool,
    /// Physical event time and displayed view for deferred battlefield input.
    pub(super) host_input_at: Option<Instant>,
    pub(super) host_input_view: Option<glam::Mat4>,
    pub(crate) last_click_time: Option<Instant>,
    pub(crate) last_click_position: Option<(f32, f32)>,
    pub(crate) last_right_click_time: Option<Instant>,
    pub(crate) last_right_click_screen: Option<(f32, f32)>,
    pub(crate) left_click_release_behavior: LeftMouseReleaseBehavior,
    /// Physical provenance for a classic-layout LMB context gesture.  Both
    /// edges must be physical before the existing gameplay evidence path may
    /// treat its resulting command as player input.
    pub(crate) lmb_context_started_physically: bool,
    pub(crate) rmb_scroll_anchor: Option<(f32, f32)>,
    pub(crate) is_rmb_scrolling: bool,
    /// C++ OptionsMenu `MoveScrollAnchor` preference, consumed by Main's
    /// AuthorityOnly RMB camera drag path rather than legacy TheInGameUI.
    pub(crate) move_rmb_scroll_anchor: bool,
    /// C++ OptionsMenu `DrawScrollAnchor` preference. This is a transient
    /// presentation choice for Main's AuthorityOnly RMB drag overlay, never
    /// authoritative simulation or savegame state.
    pub(crate) draw_rmb_scroll_anchor: bool,
    /// Evidence-only provenance for the active RMB gesture. A gather proof
    /// requires the press and release to both be real OS mouse input; injected
    /// press/release pairs still execute normal gameplay but cannot qualify.
    pub(crate) rmb_scroll_started_physically: bool,
    /// C++ `SelectionTranslator::m_lastClick` / `m_deselectFeedbackAnchor` /
    /// `m_deselectDownCameraPosition` for the RMB click-vs-look-at gate.
    pub(crate) rmb_deselect_down_at: Option<Instant>,
    pub(crate) rmb_deselect_down_screen: Option<(f32, f32)>,
    pub(crate) rmb_deselect_down_camera: Option<Vec3>,
    pub(crate) is_mmb_rotating: bool,
    pub(crate) mmb_anchor: Option<(f32, f32)>,
    /// C++ `InGameUI::m_preventLeftClickDeselectionInAlternateMouseModeForOneClick`.
    pub(crate) prevent_left_click_deselection_in_alternate_mouse_mode_for_one_click: bool,
}

pub(crate) struct EvaPlayback {
    /// EVA LOWPOWER residual edge counter.
    pub(crate) last_eva_low_power_count: u32,
    pub(crate) last_eva_insufficient_funds_count: u32,
    pub(crate) last_eva_base_under_attack_count: u32,
    pub(crate) last_eva_ally_under_attack_count: u32,
    /// Native speaker and admission receipts owned by this engine.
    pub(super) eva_recipient: super::eva_delivery::EvaRecipient,
}

#[derive(Default)]
pub(crate) struct SelectionInput {
    /// A world left-button press is held, including below drag tolerance.
    pub(crate) is_dragging: bool,
    pub(crate) selection_start: Option<Vec3>,
    /// Screen-space drag origin for selection box overlay.
    pub(crate) selection_start_screen: Option<(f32, f32)>,
    /// C++ `SelectionTranslator::m_displayedMaxWarning` / `setDisplayedMaxWarning`.
    pub(crate) displayed_max_selection_warning: bool,
    // Game state
    pub(crate) selected_objects: Vec<ObjectId>,
    /// Last control-group digit select (group, logic frame) for the C++
    /// `now - m_lastGroupSelTime < 20` double-tap camera jump residual.
    pub(crate) last_control_group_select: Option<(u8, u32)>,
}

pub(crate) struct ReplayControls {
    /// Retail TOGGLE_FAST_FORWARD_REPLAY (TiVO fast mode).
    pub(crate) fast_forward: bool,
    pub(crate) seek_target: Option<u32>,
}

pub(crate) struct PauseState {
    pub(crate) game_paused: bool,
    /// C++ GameLogic::m_inputEnabledMemory / m_mouseVisibleMemory. They are
    /// captured only on the false→true pause edge; an unpause may re-enable
    /// input but must never re-enable input that scripts had already disabled.
    pub(crate) pause_input_enabled_memory: bool,
    pub(crate) pause_mouse_visible_memory: bool,
    /// Main has adopted a live GameClient QuitMenu WND as the active offline
    /// pause owner.  This is distinct from the legacy Rust PauseMenu state so
    /// a real ButtonReturn can resume only the pause it created.
    pub(crate) quit_menu_host_active: bool,
    /// Main's one active script popup owns the current pause.  This is kept
    /// separate from `game_paused`: a popup acknowledgement must never resume
    /// a PauseMenu, QuitMenu, load, or result pause it did not create.
    pub(crate) popup_host_pause_owned: bool,
    /// pauseMusic value captured when that popup-owned pause began.  C++
    /// clearPopupMessageData reuses the stored flag when unpausing.
    pub(crate) popup_host_pause_music: bool,
}

pub(crate) struct OverlayOptions {
    // UI state
    pub(crate) show_health_bars: bool,
    /// FPS counter (options game.show_fps).
    pub(crate) show_fps: bool,
    /// Draw movement path lines.
    pub(crate) show_move_lines: bool,
    /// Draw attack-order lines.
    pub(crate) show_attack_lines: bool,
}

#[derive(Default)]
pub(crate) struct InteractiveHost {
    pub(crate) headless: bool,
    /// Deterministic golden-frame capture request (renderer plan R0).
    pub(crate) golden_capture: Option<super::golden_capture::GoldenCapture>,
    /// True when `--runtime_host` is set (headless or windowed). Host cmds/status.
    pub(crate) active: bool,
    pub(super) update_timings: Option<super::runtime::RuntimeUpdateTimings>,
    pub(crate) base_ui_screen: Option<String>,
    pub(crate) ui_screen_override: Option<String>,
    /// Sticky: open_skirmish_menu / Skirmish UI was entered this host session.
    pub(crate) saw_skirmish_menu: bool,
    pub(crate) last_gameplay_cmd: String,
    pub(super) construction: Option<super::runtime::RuntimeHostConstruction>,
    /// Optional map input for the next campaign launch from the main menu.
    #[cfg(feature = "game_client")]
    pub(super) campaign_map_override: Option<String>,
    /// Real-person, windowed input evidence for the retail playable claim.
    /// Deliberately separate from `runtime_host_last_gameplay_cmd`.
    pub(crate) interactive_playability: InteractivePlayabilityEvidence,
    /// Host asked for an immediate screenshot (bridge/event-loop consumes).
    pub(crate) pending_capture: bool,
}

#[derive(Default)]
pub(crate) struct MatchOutcome {
    pub(crate) ingame_entered_at: Option<Instant>,
    pub(crate) match_over: bool,
    pub(crate) victory_summary: Option<VictorySummary>,
}
