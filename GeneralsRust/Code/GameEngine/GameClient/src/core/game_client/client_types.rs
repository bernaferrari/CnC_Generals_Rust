// Client state and loaded-map handle.

/// Tracks the currently loaded map asset
#[derive(Debug, Clone)]
struct LoadedMap {
    name: String,
    handle: AssetHandle,
}

/// Which receiving runtime owns player-camera input. Main handles native raw
/// events and held-key steps directly; attaching Core LookAt as well would
/// execute the same camera action twice against the native world.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ClientInputAuthority {
    #[default]
    StandaloneCore,
    NativeHosted,
}
impl ClientInputAuthority {
    const fn runs_core_look_at(self) -> bool {
        matches!(self, Self::StandaloneCore)
    }
}

/// Consolidated per-`GameClient` definition and residual stores whose handles
/// are not required verbatim as `Arc<std::sync::RwLock<T>>` by sealed modules.
pub struct ClientStoreDefs {
    mapped_image_collection: crate::display::image::ImageCollection,
    weather_setting: Option<crate::snow::WeatherSetting>,
    translator_presentation_residual:
        crate::presentation_translator_residual::TranslatorPresentationResidual,
}

impl Default for ClientStoreDefs {
    fn default() -> Self {
        Self {
            mapped_image_collection: crate::display::image::ImageCollection::new(),
            weather_setting: None,
            translator_presentation_residual:
                crate::presentation_translator_residual::TranslatorPresentationResidual::default(),
        }
    }
}

pub(crate) struct ClientUi {
    ui_renderer: Option<crate::gui::UIRenderer>,
    /// Composition, target and candidate state belong to this client only.
    pub(crate) ime: crate::gui::ime_manager::ImeManager,
    /// The single native WND tree owned for this client's lifetime.
    window_manager_owner: crate::gui::window_manager::WindowManagerOwner,
    pub(crate) prepare_background_layout:
        Option<std::rc::Rc<std::cell::RefCell<crate::gui::WindowLayout>>>,
    receiving_ui_images: Option<crate::display::image::ImageCollection>,
    draw_group_info:
        Option<std::sync::Arc<std::sync::RwLock<crate::draw_group_info::DrawGroupInfo>>>,
    header_template_manager: Option<
        std::sync::Arc<std::sync::Mutex<crate::gui::header_template::HeaderTemplateManager>>,
    >,
    font_library: Option<std::sync::Arc<std::sync::Mutex<crate::gui::font::FontLibrary>>>,
}

pub(crate) struct ClientShell {
    pub(crate) campaign_manager: crate::gui::campaign_manager::CampaignManager,
    pub(crate) menu_host: crate::gui::campaign_launch_host_bridge::MenuHostMailbox,
    pub(crate) main_menu: crate::gui::shell::main_menu::MainMenu,
    pub(crate) menu_manager: crate::gui::callbacks::menu_callbacks::MenuManager,
    /// C++ shell-game load-screen first-load latch for this receiving client.
    shell_game_first_load: bool,
    host_startup_notice: Option<(String, Instant)>,
    startup_shell_image_reported: std::collections::HashSet<String>,
    // Immutable lifetime identity, retained by an outstanding cross-crate continuation.
    shell_owner: std::sync::Arc<()>,
    shell_generation: u64,
    startup_sizzle_pending: bool,
}

impl Default for ClientShell {
    fn default() -> Self {
        Self {
            campaign_manager: crate::gui::campaign_manager::CampaignManager::new(),
            menu_host: crate::gui::campaign_launch_host_bridge::MenuHostMailbox::default(),
            main_menu: crate::gui::shell::main_menu::MainMenu::new(),
            menu_manager: crate::gui::callbacks::menu_callbacks::MenuManager::new(),
            shell_game_first_load: true,
            host_startup_notice: None,
            startup_shell_image_reported: std::collections::HashSet::new(),
            shell_owner: std::sync::Arc::new(()),
            shell_generation: 0,
            startup_sizzle_pending: false,
        }
    }
}

#[derive(Default)]
pub(crate) struct ClientScripts {
    pub(crate) display: crate::core::script_action_handler::ScriptDisplayReceiver,
    pub(crate) runtime: crate::core::script_action_runtime::ScriptActionRuntime,
}

struct ClientInput {
    message_stream: crate::message_stream::message_stream::MessageStream,
    /// Fixed at inert construction; never inferred from a global registry.
    authority: ClientInputAuthority,
    host_command_authority: Option<
        std::sync::Arc<dyn Fn(&[crate::message_stream::game_message::GameMessage]) + Send + Sync>,
    >,
    /// Only registrations installed here. Hosts can add their own to the same stream.
    translator_ids: Vec<game_engine::common::message_stream::TranslatorID>,
    command_translator: Option<Arc<dyn CommandTranslator>>,
    message_dispatcher: Arc<GameClientMessageDispatcher>,
}

#[derive(Default)]
struct ClientLoading {
    load_screen_runtime: crate::gui::load_screen::LoadScreenRuntime,
    load_screen_messages: Vec<crate::message_stream::game_message::GameMessage>,
    map_cache_manager: Option<std::sync::Arc<std::sync::Mutex<crate::map_util::MapCache>>>,
    loaded_map: Option<LoadedMap>,
}

pub(crate) struct ClientEnvironment {
    /// Current lighting facts copied from the GameLogic that drives this client.
    pub(crate) time_of_day: i32,
    pub(crate) weather_is_snowy: bool,
    pub(crate) force_models_to_follow_time_of_day: bool,
    pub(crate) force_models_to_follow_weather: bool,
    /// Effective lighting admitted by the driving game instance.
    lighting: game_engine::common::ini::ini_game_data::LightingContentRules,
}

impl Default for ClientEnvironment {
    fn default() -> Self {
        Self {
            time_of_day: 2,
            weather_is_snowy: false,
            force_models_to_follow_time_of_day: false,
            force_models_to_follow_weather: true,
            lighting: Default::default(),
        }
    }
}

#[derive(Default)]
struct ClientEffects {
    command_hints: crate::gui::command_hints::CommandHintState,
    owned_world_animations: OwnedWorldAnimations,
    snow_manager: Option<std::sync::Arc<std::sync::Mutex<crate::snow::SnowManager>>>,
    smudge_manager: Option<std::sync::Arc<std::sync::Mutex<crate::system::smudge::SmudgeManager>>>,
    snow: crate::snow::SnowManager,
    snow_definition: crate::snow::WeatherSetting,
    snow_base_definition: crate::snow::WeatherSetting,
}

struct ClientLocalization {
    game_text_store: std::sync::Arc<std::sync::RwLock<crate::game_text::GameText>>,
    global_language_data:
        Option<std::sync::Arc<std::sync::RwLock<crate::global_language::GlobalLanguageData>>>,
    language_filter:
        Option<std::sync::Arc<std::sync::RwLock<crate::language_filter::LanguageFilter>>>,
}

pub(crate) struct ClientRendering {
    /// C++ `TheTerrainVisual` GPU impl — owned per receiving client (was process lazy_static).
    pub(crate) terrain_visual_gpu: std::sync::Arc<
        parking_lot::Mutex<Option<crate::terrain::terrain_visual::TerrainVisualImpl>>,
    >,
    render_bridge_next_line_id: std::sync::atomic::AtomicU64,
    asset_id_counter: std::sync::atomic::AtomicU64,
    supply_and_tech_images:
        Option<std::sync::Arc<std::sync::Mutex<crate::map_util::TechAndSupplyImages>>>,
    /// DrawIconUI admitted from the driving Main session before native draw.
    receiving_draw_icon_ui: bool,
    drawable_icon_camera: Option<crate::drawable::drawable::DrawableIconCamera>,
    last_visual_time_frame: u32,
    /// Display-phase admission belongs to this receiving Client, independently
    /// of any peer with the same frame number. Not serialized, like C++ static lastFrame.
    last_native_draw_frame: u32,
    native_particle_capability_gaps: Vec<NativeParticleCapabilityGap>,
    /// Last live InGameUI postDraw / icon-UI submit residual (present path).
    last_live_ingame_hud_draw: LiveInGameHudDrawCounts,
    /// Renderer/cache state belongs to this client, never an active process slot.
    render_bridge: crate::render_bridge::RenderBridge,
}

impl Default for ClientRendering {
    fn default() -> Self {
        Self {
            terrain_visual_gpu: std::sync::Arc::new(parking_lot::Mutex::new(None)),
            render_bridge_next_line_id: std::sync::atomic::AtomicU64::new(1),
            asset_id_counter: std::sync::atomic::AtomicU64::new(1),
            supply_and_tech_images: None,
            receiving_draw_icon_ui: true,
            drawable_icon_camera: None,
            last_visual_time_frame: u32::MAX,
            // C++ W3DDisplay initializes lastFrame to ~0; reset does not clear it.
            last_native_draw_frame: u32::MAX,
            native_particle_capability_gaps: Vec::new(),
            last_live_ingame_hud_draw: LiveInGameHudDrawCounts::default(),
            render_bridge: crate::render_bridge::RenderBridge::new(),
        }
    }
}

#[derive(Default)]
struct UiDrawCounts {
    win_draw_image_commands: std::sync::atomic::AtomicUsize,
    shipped_ui_draw_commands: std::sync::atomic::AtomicUsize,
    text_entry_draw_cnt: std::sync::atomic::AtomicU8,
}

#[derive(Default)]
struct ClientMedia {
    window_videos: crate::gui::window_video_manager::ClientWindowVideos,
    movie_install_root: Option<std::path::PathBuf>,
    video_player_slot: Option<crate::video_player::VideoPlayerHandle>,
}

pub(crate) struct ClientAudio {
    /// Application audio service handed in by the native host. Drawable
    /// retirement appends stops to this service's existing request queue.
    pub(crate) native_audio_device:
        Option<std::sync::Arc<std::sync::Mutex<game_engine::common::audio::AudioManager>>>,
    /// Cue admission identity shared by the engine's receiving audio producers.
    pub(crate) native_audio_instance: game_engine::common::audio::AudioInstance,
    /// C++ GameAudio random stream (`GameAudioRandomValue`) for this instance.
    pub(crate) random: game_engine::common::random_value::RandomState,
    standalone: Option<StandalonePlayback>,
}

/// A hosted client uses the host's device. A standalone client has one playback
/// stack only when the platform audio device could be opened.
struct StandalonePlayback {
    event_queue: AudioEventQueue,
    music: MusicSystem,
    speech: SpeechSystem,
    engine: AudioEngine,
}

impl StandalonePlayback {
    fn open() -> Option<Self> {
        let engine = AudioEngine::new().ok()?;
        Some(Self {
            event_queue: AudioEventQueue::new(256),
            music: MusicSystem::new(),
            speech: SpeechSystem::new(),
            engine,
        })
    }

    fn update(&mut self) {
        for request in self.event_queue.drain() {
            use crate::audio::AudioRequest;
            match request {
                AudioRequest::Play { event, .. } => {
                    let _ = self.engine.play_event(&event.event_name, event.position);
                }
                // The standalone backend currently implements pause as stop.
                AudioRequest::Pause { handle } | AudioRequest::Stop { handle } => {
                    self.engine.stop_event(handle);
                }
            }
        }
        self.music.update(&mut self.engine);
        self.speech.update(&mut self.engine);
    }
}

#[derive(Default)]
struct ClientCaptions {
    /// Last presentation military caption applied (avoid per-frame re-push).
    military_caption: Option<String>,
    /// Last presentation remaining_ms (detect leftover re-fire / re-arm).
    military_caption_remaining_ms: Option<i32>,
    /// Last presentation cinematic text applied (avoid per-frame re-push).
    cinematic_text: Option<String>,
    /// Last presentation remaining_ms (detect leftover re-fire / re-arm).
    cinematic_remaining_ms: Option<i32>,
    /// C++ `Display::m_cinematicFont` residual (script font name).
    cinematic_overlay_font: Option<String>,
    /// C++ `Display::m_cinematicTextFrames` — decremented per rendered frame.
    cinematic_overlay_frames: u32,
}

struct ClientShadows {
    // Shadow system — mirrors C++ ShadowManager per-object shadow table
    map: std::collections::HashMap<ObjectID, Shadow>,
    enabled: bool,
}

impl Default for ClientShadows {
    fn default() -> Self {
        Self {
            map: std::collections::HashMap::new(),
            enabled: true,
        }
    }
}

struct ClientTiming {
    rendered_object_count: u32,
    last_update_time: Instant,
    target_frame_duration: Duration,
}

impl Default for ClientTiming {
    fn default() -> Self {
        Self {
            rendered_object_count: 0,
            last_update_time: Instant::now(),
            target_frame_duration: Duration::from_millis(33),
        }
    }
}

/// Owns the presentation, input, and playback state of one game session.
pub struct GameClient {
    pub(crate) ui: ClientUi,
    pub(crate) shell: ClientShell,
    pub(crate) scripts: ClientScripts,
    pub(crate) draw_schedule: crate::display::client_draw_schedule::ClientDrawScheduleState,
    input: ClientInput,
    media: ClientMedia,
    loading: ClientLoading,
    frame: u32,
    pub(crate) environment: ClientEnvironment,
    effects: ClientEffects,
    client_stores: Option<std::sync::Arc<parking_lot::RwLock<ClientStoreDefs>>>,
    localization: ClientLocalization,
    /// C++ `TheTacticalView` — owned per receiving client.
    pub(crate) tactical_view: crate::display::view::View,
    pub(crate) render: ClientRendering,
    draw_counts: UiDrawCounts,
    local_player_id: i32,
    pub(crate) audio: ClientAudio,
    /// Presentation companion for the driving GameLogic instance. Bound by
    /// the engine only when a world becomes active, never by construction.
    visual_world: Option<gamelogic::helpers::ClientVisualHandle>,
    captions: ClientCaptions,
    /// Drawable inventory for this receiving GameClient. The process-global
    /// manager remains only for standalone compatibility callers.
    drawable_manager: crate::drawable::DrawableManager,
    /// Wave 984 host residual: flash contained presentation drawables on select.
    host_contained_flash_queue: Vec<u32>,
    /// C++ GameClient random stream (`GameClientRandomValue`), owned by this
    /// presentation instance rather than process-wide CommonServices.
    pub(crate) client_random: game_engine::common::random_value::RandomState,
    // Drawable management
    pub(crate) drawables: crate::core::scene_access::SceneOwner<NativeDrawableWorld>,
    // Projected handles belong to the tick. Keep the last resolved overlay
    // for interpolated displays, separate from per-frame terrain decals.
    pub(crate) radius_snapshot: Vec<crate::effects::decals::DecalRenderItem>,
    /// Drawable snapshot IDs in successful archive visitation order.
    /// `None` means no completed restore is awaiting Drawable postprocessing.
    pub(crate) pending_drawable_post_process_order:
        Option<Vec<crate::drawable::drawable::DrawableId>>,
    network_bridge: Option<NetworkBridgeHandle>,
    // Subsystems
    subsystem_manager: SubsystemManager,
    shadows: ClientShadows,
    timing: ClientTiming,
    initialized: bool,
}

/// Borrowed native window-input driver. The receiving client supplies its identities.
pub type NativeWindowInputDriver<'a> = dyn FnMut(
        &crate::gui::window_manager::WindowManagerOwner,
        &mut crate::gui::campaign_manager::CampaignManager,
        &mut crate::gui::shell::main_menu::MainMenu,
        &mut crate::gui::campaign_launch_host_bridge::MenuHostMailbox,
        &mut crate::gui::callbacks::menu_callbacks::MenuCallbackRecipients<'_>,
        &mut crate::core::script_action_handler::ScriptDisplayReceiver,
        &mut crate::gui::window_video_manager::ClientWindowVideos,
        &mut crate::gui::ime_manager::ImeManager,
        &mut crate::core::subsystems::InGameUISubsystem,
        Option<&mut crate::input::Mouse>,
        game_engine::common::message_stream::WindowInputDispatch,
        &mut Vec<crate::message_stream::game_message::GameMessage>,
    ) -> Option<game_engine::common::message_stream::WindowInputDispatchResult>
    + 'a;
