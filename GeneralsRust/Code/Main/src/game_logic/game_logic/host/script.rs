/// Scripted time, camera and viewport requests pending delivery.
pub(super) struct ScriptedView {
    pub(super) pending_camera_focus: Option<Vec3>,
    pub(super) visual_speed_multiplier: f32,
    pub(super) script_time_frozen_by_script: bool,
    pub(super) pending_script_fps_limit: Option<i32>,
    pub(super) pending_camera_zoom_reset: bool,
    pub(super) pending_camera_zoom_reset_duration: f32,
    pub(super) pending_camera_zoom_reset_ease_in: f32,
    pub(super) pending_camera_zoom_reset_ease_out: f32,
    pub(super) pending_camera_zoom: Option<CameraZoomRequest>,
    pub(super) pending_camera_pitch: Option<CameraPitchRequest>,
    pub(super) pending_camera_rotate: Option<CameraRotateRequest>,
    pub(super) pending_camera_look_toward: Option<CameraLookTowardWaypointRequest>,
    pub(super) pending_camera_slave_mode_enable: Option<CameraSlaveModeRequest>,
    pub(super) pending_camera_slave_mode_disable: bool,
    pub(super) pending_screen_shakes: Vec<ScreenShakeRequest>,
    pub(super) pending_camera_add_shakers: Vec<CameraAddShakerRequest>,
    pub(super) pending_popup_messages: Vec<ScriptPopupMessageRequest>,
    pub(super) pending_view_guardband: Option<ViewGuardbandRequest>,
    /// Persistent per-world view configuration; no global tactical View owns it.
    pub(super) native_view_guardband: [f32; 2],
    pub(super) pending_camera_bw_mode: Option<CameraBwModeRequest>,
    pub(super) pending_camera_motion_blur: Vec<CameraMotionBlurRequest>,
}

impl Default for ScriptedView {
    fn default() -> Self {
        Self {
            pending_camera_focus: None,
            visual_speed_multiplier: 1.0,
            script_time_frozen_by_script: false,
            pending_script_fps_limit: None,
            pending_camera_zoom_reset: false,
            pending_camera_zoom_reset_duration: 0.0,
            pending_camera_zoom_reset_ease_in: 0.0,
            pending_camera_zoom_reset_ease_out: 0.0,
            pending_camera_zoom: None,
            pending_camera_pitch: None,
            pending_camera_rotate: None,
            pending_camera_look_toward: None,
            pending_camera_slave_mode_enable: None,
            pending_camera_slave_mode_disable: false,
            pending_screen_shakes: Vec::new(),
            pending_camera_add_shakers: Vec::new(),
            pending_popup_messages: Vec::new(),
            pending_view_guardband: None,
            native_view_guardband: [0.; 2],
            pending_camera_bw_mode: None,
            pending_camera_motion_blur: Vec::new(),
        }
    }
}

impl ScriptedView {
    pub(super) fn reset_camera_requests(&mut self) {
        self.visual_speed_multiplier = 1.0;
        self.script_time_frozen_by_script = false;
        self.pending_script_fps_limit = None;
        self.pending_camera_zoom_reset = false;
        self.pending_camera_zoom_reset_duration = 0.0;
        self.pending_camera_zoom_reset_ease_in = 0.0;
        self.pending_camera_zoom_reset_ease_out = 0.0;
        self.pending_camera_zoom = None;
        self.pending_camera_pitch = None;
        self.pending_camera_rotate = None;
        self.pending_camera_look_toward = None;
        self.pending_camera_slave_mode_enable = None;
        self.pending_camera_slave_mode_disable = false;
        self.pending_screen_shakes.clear();
        self.pending_camera_add_shakers.clear();
        self.pending_popup_messages.clear();
        self.pending_view_guardband = None;
        self.native_view_guardband = [0.; 2];
        self.pending_camera_bw_mode = None;
        self.pending_camera_motion_blur.clear();
    }
}

/// Scripted display toggles, timers and superweapon visibility.
pub(super) struct ScriptedHud {
    pub(super) script_skybox_enabled: bool,
    pub(super) script_cameo_flash_count: HashMap<String, i32>,
    pub(super) script_named_timers: HashMap<String, (String, bool)>,
    pub(super) script_named_timer_display_shown: bool,
    pub(super) script_superweapon_display_enabled: bool,
    pub(super) script_superweapon_hidden_objects: HashSet<ObjectId>,
    /// C++ SuperweaponInfo::m_hiddenByScience latch (InGameUI.cpp:559).
    /// Presence means snapshotted at timer-create; `true` skips SuperweaponReady EVA
    /// and never clears, matching srj InGameUI.cpp:568-570.
    pub(super) eva_superweapon_science_hidden: HashMap<ObjectId, bool>,
}

impl Default for ScriptedHud {
    fn default() -> Self {
        Self {
            script_skybox_enabled: true,
            script_cameo_flash_count: HashMap::new(),
            script_named_timers: HashMap::new(),
            script_named_timer_display_shown: true,
            script_superweapon_display_enabled: true,
            script_superweapon_hidden_objects: HashSet::new(),
            eva_superweapon_science_hidden: HashMap::new(),
        }
    }
}

impl ScriptedHud {
    pub(super) fn reset(&mut self) {
        self.script_skybox_enabled = true;
        self.script_cameo_flash_count.clear();
        self.script_named_timers.clear();
        self.script_named_timer_display_shown = true;
        self.script_superweapon_display_enabled = true;
        self.script_superweapon_hidden_objects.clear();
        self.eva_superweapon_science_hidden.clear();
    }
}

/// Interpreter, hooks and script events owned by this match.
pub(crate) struct MatchScripts {
    /// Diagnostic only. Excluded from simulation decisions and saved state.
    pub(crate) mission_script_failures: u64,
    pub(crate) session_difficulty: Option<crate::ai::AIDifficulty>,
    /// Session-owned movable interpreter; execution passes a bounded borrowed
    /// interpreter explicitly to callbacks instead of publishing an active slot.
    pub(in crate::game_logic) session_scripts:
        Option<Box<crate::game_logic::script_execution::SessionScripts>>,
    /// Script input admission belongs to this session; presentation teardown
    /// is delivered separately to the driving interpreter's native service.
    pub(crate) script_input_enabled: bool,
    pub(crate) intro_movie_playing: bool,
    pub(crate) named_script_cache: generals_sim::scripting::named_objects::NamedScriptCache,
    pub(super) script_event_pump_in_flight: Arc<AtomicBool>,
    pub(super) loaded_script_lists: Vec<ScriptList>,
    pub(super) mission_scripts: Arc<MissionScriptHooks>,
    pub(super) script_broadcasts: Vec<ScriptBroadcast>,
    pub(super) new_script_messages: Vec<String>,
    /// Number transferred to presentation in this match. Queries never advance it.
    pub(super) published_script_messages: u64,
}

impl MatchScripts {
    pub(super) fn clear_script_events(&mut self) {
        self.script_event_pump_in_flight
            .store(false, Ordering::Release);
        self.loaded_script_lists.clear();
        self.script_broadcasts.clear();
        self.new_script_messages.clear();
        self.published_script_messages = 0;
    }
}

/// Caption, radar and media controls used by scripted sequences.
pub(super) struct Cinematics {
    pub(super) cinematic_letterbox: bool,
    pub(super) cinematic_text: Option<(String, f32)>,
    /// C++ FONT_NAME leftover (`Name - Size:N [Bold]`).
    pub(super) cinematic_font: Option<String>,
    pub(super) military_caption: Option<(String, f32)>,
    pub(super) radar_enabled: bool,
    pub(super) radar_forced: bool,
    pub(super) pending_music_stop: bool,
    pub(super) pending_movie: Option<String>,
    pub(super) pending_radar_movie: Option<String>,
}

impl Default for Cinematics {
    fn default() -> Self {
        Self {
            cinematic_letterbox: false,
            cinematic_text: None,
            cinematic_font: None,
            military_caption: None,
            radar_enabled: true,
            radar_forced: false,
            pending_music_stop: false,
            pending_movie: None,
            pending_radar_movie: None,
        }
    }
}

impl Cinematics {
    pub(super) fn reset(&mut self) {
        self.cinematic_letterbox = false;
        self.cinematic_text = None;
        self.cinematic_font = None;
        self.military_caption = None;
        self.radar_enabled = true;
        self.radar_forced = false;
        self.pending_music_stop = false;
        self.pending_movie = None;
        self.pending_radar_movie = None;
    }
}

/// Displayed objectives and their name index.
#[derive(Default)]
pub(super) struct MissionObjectives {
    pub(super) mission_objectives: Vec<ObjectiveDisplay>,
    pub(super) objective_lookup: HashMap<String, usize>,
}
