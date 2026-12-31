#[derive(Debug, Clone, PartialEq)]
pub struct HudAssets {
    /// Static display facts from the same template version as this scene.
    #[cfg(gpui_menu_native)]
    pub(crate) hud_definitions: HudDefinitions,
    #[cfg(gpui_menu_native)]
    pub(crate) hud_templates: std::sync::Arc<std::collections::HashMap<String, HudTemplate>>,
    pub(crate) control_bar_overrides: generals_sim::command::ControlBarOverrides,
    /// The receiving world's CommandButton/CommandSet catalog (C++ that
    /// engine's `TheControlBar` definitions; map INI overrides included).
    pub(crate) command_definitions:
        Option<game_engine::common::ini::command_definitions::CommandDefinitions>,
    /// The receiving world's resolved ControlBar catalog (its bridge slot).
    pub(crate) control_bar_bridge: FrameControlBarBridge,
    /// Host ThingTemplate name keys frozen for train/UI
    /// contains checks without dual-reading live `GameLogic::templates` mid-frame.
    /// Sorted; capped. Fail-closed: not full template body freeze / playable_claim.
    pub known_template_names: std::sync::Arc<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SceneSettings {
    pub(crate) asset_owner: PresentationAssetOwner,
    /// Session decisions captured once per publication, including the target
    /// birth for scripted camera attachment. The actual bone is sampled at draw.
    pub(crate) use_shadow_decals: bool,
    pub(crate) occluded_luminance: Option<f32>,
    #[cfg(feature = "game_client")]
    pub(crate) camera_attachment:
        Option<Result<crate::game_logic::NativeSlaveSource, &'static str>>,
    /// Frozen GameData gate from the publishing application (Drawable.cpp:3834).
    pub(crate) hide_object_health: bool,
    /// Local display preferences are never part of a recorded match.
    pub(crate) health_bars: HealthBars,
    pub(crate) high_contrast: bool,
    /// Render-scoped memo of pure per-frame derivations (see `RenderMemo`).
    pub(crate) render_memo: super::render_memo::RenderMemo,
    /// Native ModelDraw scale components, bound to the exact admitted actor.
    pub(crate) native_ghost_scale_sources: std::collections::HashMap<
        ObjectId,
        crate::game_logic::game_logic::world_objects::fog_ghosts::HostGhostScaleSource,
    >,
    /// Exact session-owned ghost scene; render collection never selects an
    /// ambient ghost manager. This native sidecar is not serialized.
    #[cfg(feature = "game_client")]
    pub(crate) w3d_ghost_scene: Option<game_client::render_bridge::FrozenGhostSceneFrame>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct FrameAudio {
    /// Frozen C++ disabled-state callbacks from the receiving body owner.
    pub(crate) disable_audio_receipts:
        Vec<crate::game_logic::host_disable_timers_log::HostDisableAudioEvent>,
    pub(crate) money_audio_receipts: Vec<crate::game_logic::host_economy_log::HostMoneyAudioEvent>,
    /// Withdraw/deposit event names in the owning engine's MiscAudio.
    pub(crate) money_audio_event_names: [String; 2],
    /// Authored FX-list sounds frozen from the producing session with the frame.
    pub(crate) fx_sound_names: std::collections::BTreeMap<String, Vec<String>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PublishedSession {
    /// Host sim clock (seconds) for UI time readout.
    pub total_play_time_seconds: f32,
    /// Host AI difficulty (save metadata).
    pub ai_difficulty: crate::ai::AIDifficulty,
    /// Host game mode (restart/save metadata).
    pub game_mode: crate::game_logic::GameMode,
    pub match_over: bool,
    pub victory_label: Option<String>,
    /// Players defeated this evaluate (C++ defeat notification queue).
    pub defeated_player_ids: Vec<u32>,
    /// Alliance state-change residual from victory evaluate.
    pub alliance_events: Vec<crate::game_logic::AllianceNotification>,
    /// Host VictorySummary (mission/duration/player results).
    /// Fail-closed: stats tables frozen at evaluate; not live re-aggregate.
    /// Skipped in serde (Duration/player payload is host snapshot residual only).
    pub victory_summary: Option<crate::game_logic::VictorySummary>,
    /// Host replay-mode (`GameLogic::isInReplayGame`) frozen at
    /// snapshot time for FPS-limit / TiVO residual without live dual-read.
    pub in_replay_game: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FramePoses {
    /// Completed poses for actors whose orientation needs more than yaw. This is
    /// a presentation copy, never a second writable simulation transform.
    pub(crate) object_poses: std::collections::HashMap<ObjectId, super::FrozenObjectPose>,
    /// Direct Object-to-Drawable sources for deferred death and rubble visuals.
    /// GameClient owns the transient bindings.
    pub direct_host_drawables: Vec<PresentationDirectHostDrawable>,
    #[cfg(feature = "game_client")]
    pub(crate) surface_motion: super::terrain_motion::SurfaceMotion,
    #[cfg(feature = "game_client")]
    pub(crate) host_physics_visuals: physics_visual_host::FrozenHostPhysicsVisuals,
}

impl FramePoses {
    pub(crate) fn enhanced_physics(&self) -> bool {
        #[cfg(feature = "game_client")]
        {
            self.host_physics_visuals.enhanced
        }
        #[cfg(not(feature = "game_client"))]
        {
            false
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct LocalPlayerView {
    /// Full native Draw science membership; transient immutable receiving facts.
    pub(crate) receiving_science_player:
        Option<std::sync::Arc<generals_presentation::draw::ReceivingSciencePlayer>>,
    pub player_id: u32,
    /// C++ ControlBar beacon button decision from the receiving player and teams.
    #[cfg(feature = "game_client")]
    pub beacon_button_enabled: Option<bool>,
    /// Local player team frozen at snapshot time (selection/hotkey residual).
    /// Prefer this over live `GameLogic::get_player` dual-reads when a frame is installed.
    pub team: Team,
    /// Host team base / command-center pose residual for camera snap proximity.
    pub team_base_position: Option<Vec3>,
    pub supplies: u32,
    /// Player facts read by GPUI while the worker owns the next world.
    #[cfg(gpui_menu_native)]
    pub(crate) earned: u32,
    #[cfg(gpui_menu_native)]
    pub(crate) groups: [Vec<crate::game_logic::ObjectId>; 10],
    pub power: i32,
    /// Host Player::power_produced (energy bar numerator side).
    pub power_produced: i32,
    /// Host Player::power_consumed (energy bar demand side).
    pub power_consumed: i32,
    pub color_rgb: (u8, u8, u8),
    /// Local player still alive.
    pub is_alive: bool,
    /// Radar provider count (CommandCenter / RadarVan).
    pub radar_count: i32,
    /// Script/power radar disable.
    pub radar_disabled: bool,
    /// GLA cash bounty percent (0..1).
    pub cash_bounty_percent: f32,
    /// C++ Player::m_rankLevel (1-based).
    pub rank_level: u32,
    /// C++ Player::m_skillPoints (GeneralsExperience).
    pub skill_points: i32,
    /// C++ Player::m_sciencePurchasePoints.
    pub science_purchase_points: i32,
    /// ControlBar rank progress residual 0..100
    /// (`(skill - levelDown) * 100 / (levelUp - levelDown)`).
    pub rank_progress_percent: i32,
    /// Unlocked science names in sorted order.
    pub unlocked_sciences: Vec<String>,
    /// Queued upgrade template names in sorted order.
    pub queued_upgrades: Vec<String>,
    /// Live player completed upgrade names in sorted order.
    pub completed_upgrades: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SelectionCommands {
    /// Exact purchase-button rows, frozen from the receiving local player.
    pub(crate) purchase_science: [Vec<generals_presentation::command::ScienceButtonState>; 3],
    /// Science facts of each possible selected-object controller in this frame.
    #[cfg(feature = "game_client")]
    pub(crate) selected_players: std::collections::HashMap<
        u32,
        game_client::gui::control_bar::control_bar::SelectedPlayerFacts,
    >,
    #[cfg(feature = "game_client")]
    pub(crate) receiving_shortcuts: game_client::gui::control_bar::ReceivingShortcutSnapshot,
    /// Eligible selection portraits for this viewer. An entry may have no authored art.
    #[cfg(feature = "game_client")]
    pub(crate) selected_portraits:
        game_engine::common::fast_hash::FxHashMap<ObjectId, Option<String>>,
    /// Authored ButtonImage names for units queued by selected local producers.
    #[cfg(feature = "game_client")]
    pub(crate) selected_production_images: std::collections::HashMap<String, String>,
    /// Inventory portraits include hidden passengers, owned by this frame.
    pub(crate) inventory_occupants:
        std::collections::HashMap<u32, generals_presentation::hud::StructureInventoryOccupant>,
    pub(crate) disabled_only_underpowered: std::collections::HashSet<u32>,
    /// Selected producer CanMake residual cameos (ControlBar HelpBox feed).
    pub can_make_cameos: Vec<PresentationCanMakeCameo>,
    /// A builder at work can be given its next site.
    pub builders_queue: bool,
    /// Selected producer object id residual for can_make_cameos.
    pub can_make_producer_id: Option<u32>,
    /// C++ getCommandAvailability restrict-A (dock/battle plan/overcharge).
    pub restrict_a: PresentationRestrictA,
    pub(crate) selected_restrict_a: std::collections::HashMap<ObjectId, PresentationRestrictA>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct HudIndicators {
    /// InGameUI PublicTimer superweapon countdown (local player).
    /// Fail-closed: not full font flash / multi-CC SW map / script hide.
    pub superweapon_timers: Vec<PresentationSuperweaponTimer>,
    /// Effective radar available (forced || enabled && has_radar).
    pub radar_ui_enabled: bool,
    /// Script radar forced.
    pub radar_forced: bool,
    /// Active script named timers (name, text, countdown).
    pub named_timers: Vec<(String, String, bool)>,
    /// Cameo flash (button, count).
    pub cameo_flash: Vec<(String, i32)>,
    /// Superweapon display enable.
    pub superweapon_display_enabled: bool,
    /// Named-timer display shown.
    pub named_timer_display_shown: bool,
    /// Hidden superweapon object ids.
    pub superweapon_hidden_objects: Vec<u32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MissionMessages {
    /// Air drops and exposed bases, as everybody hears of them.
    pub notices: super::notices::MatchNotices,
    /// Live beacon objects and position-only replay markers.
    pub beacons: Vec<Vec3>,
    /// Beacons placed this frame (HUD bloom residual).
    pub new_beacons: Vec<Vec3>,
    /// Active script broadcast texts.
    pub script_messages: Vec<String>,
    /// Exclusive end of this batch in the live world's notification stream.
    /// A worker can prepend missed messages without changing this position.
    pub(super) script_message_end: Option<u64>,
    /// Exclusive end of the live radar stream. Archives have no delivery cursor.
    pub(super) radar_message_end: Option<std::num::NonZeroU64>,
    /// New script messages this frame.
    pub new_script_messages: Vec<String>,
    /// Mission objectives (ObjectiveDisplay clone).
    pub objectives: Vec<generals_presentation::ObjectiveDisplay>,
    /// Pending script movie name.
    pub pending_movie: Option<String>,
    /// Pending radar movie name.
    pub pending_radar_movie: Option<String>,
    /// Pending music-stop request.
    pub pending_music_stop: bool,
    /// Pending popup message texts (fail-closed layout).
    pub pending_popup_messages: Vec<PresentationPopupMessage>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FrameCaptions {
    /// Cinematic letterbox.
    pub cinematic_letterbox: bool,
    /// Cinematic overlay text.
    pub cinematic_text: Option<String>,
    /// Remaining lifetime for cinematic text (ms residual).
    pub cinematic_text_remaining_ms: Option<i32>,
    /// C++ FONT_NAME leftover (`Name - Size:N [Bold]`).
    pub cinematic_font: Option<String>,
    /// Military caption.
    pub military_caption: Option<String>,
    /// Remaining lifetime for military caption (ms residual).
    pub military_caption_remaining_ms: Option<i32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FrameTimingInfo {
    /// Script time-freeze.
    pub script_time_frozen: bool,
    /// Script camera time-freeze.
    pub script_camera_time_frozen: bool,
    /// Combined simulation freeze.
    pub time_frozen_for_simulation: bool,
    /// Host visual speed (render/update timing).
    pub visual_speed_multiplier: f32,
    /// Pending script FPS limit.
    pub script_fps_limit: Option<i32>,
    /// Host fixed-step catch-up (`steps_run`) frozen at snapshot
    /// for runtime status without live dual-read mid-frame.
    pub logic_steps_run: u32,
    /// Host fixed-step budget residual frozen at snapshot.
    pub logic_steps_budget_hit: bool,
    /// Host fixed-step accumulator (seconds) frozen at snapshot.
    pub logic_steps_accumulated_seconds: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CameraDirectives {
    /// Script default camera max height.
    pub script_default_camera_max_height: f32,
    /// Script default camera pitch.
    pub script_default_camera_pitch: f32,
    /// Persistent owning-view guardband configuration (x,y world-space bias).
    pub view_guardband: Option<(f32, f32)>,
    /// Pending camera focus.
    pub focus: Option<[f32; 3]>,
    pub focus_previous_target: Option<[f32; 3]>,
    /// Compatibility position observation; admitted follow uses exact frozen identity/facts.
    pub follow_position: Option<[f32; 3]>,
    pub(crate) follow_facts: Option<follow::FollowTargetFacts>,
    /// Pending BW mode (enabled, frames).
    pub bw_mode: Option<(bool, i32)>,
    /// Pending camera shaker (epicenter xyz, amplitude, duration, radius).
    pub shakers: Vec<([f32; 3], f32, f32, f32)>,
    /// Pending camera motion-blur request count.
    pub motion_blur_count: usize,
    pub motion_blur: Vec<crate::game_logic::mission_scripts::CameraMotionBlurRequest>,
    /// Pending camera zoom (zoom, duration).
    pub zoom: Option<(f32, f32)>,
    pub zoom_reset: bool,
    /// RESET_CAMERA duration in seconds. 0 = snap (legacy).
    pub zoom_reset_duration: f32,
    /// RESET_CAMERA ease-in/out seconds.
    pub zoom_reset_ease: (f32, f32),
    /// CAMERA_ZOOM ease-in/out seconds.
    pub zoom_ease: (f32, f32),
    /// Pending camera pitch (pitch, duration).
    pub pitch: Option<(f32, f32)>,
    /// CAMERA_PITCH ease-in/out seconds.
    pub pitch_ease: (f32, f32),
    /// Pending camera rotate (rotations, duration).
    pub rotate: Option<(f32, f32)>,
    /// ROTATE_CAMERA ease-in/out seconds.
    pub rotate_ease: (f32, f32),
    /// LOCK_TETHER play radius. None means LOCK_FOLLOW.
    pub tether_play: Option<f32>,
    /// Pending slave-mode enable (template, bone).
    pub slave_enable: Option<(String, String)>,
    pub slave_disable: bool,
    /// Pending screen-shake intensities.
    pub screen_shakes: Vec<i32>,
    /// C++ `W3DStatusCircle` fullscreen fade overlay.
    pub fade: PresentationCameraFade,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct CameraLookToward {
    /// Pending look-toward.
    pub position: Option<[f32; 3]>,
    /// Seconds remaining for the pending look-toward rotate (0 = snap).
    pub duration: f32,
    /// LOOK_TOWARD ease-in/out seconds.
    pub ease: (f32, f32),
    /// LOOK_TOWARD_WAYPOINT reverseRotation — long-way yaw (±2π).
    pub reverse_rotation: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FrameEffects {
    /// Script skybox enable.
    pub script_skybox_enabled: bool,
    /// Only visible air is copied. None selects Classic's authored burst trail.
    #[cfg(feature = "game_client")]
    pub(crate) airborne: Option<generals_sim::environment::atmosphere::Atmosphere>,
    /// Active visible impacts on the same clock as their gameplay damage.
    #[cfg(feature = "game_client")]
    pub(crate) nuclear_bursts: Vec<game_client::effects::particle_renderer::NuclearBurst>,
    /// Active combat particle systems from host registry (observe path for client).
    pub particle_systems: Vec<PresentationParticleSystem>,
    /// Active Patriot assist / BinaryDataStream lasers + Line3D segments.
    /// Frozen so WGPU laser segment pack does not re-read live host mid-render.
    /// Fail-closed: not full SegLineRenderer GPU texture draw.
    pub laser_beams: Vec<PresentationLaserBeam>,
    /// W3DLaserDraw / Tracer / Rope scene lines frozen from the client RenderBridge.
    /// Fail-closed: packed through the existing LaserSegmentUpload line path.
    pub scene_lines: Vec<PresentationSceneLine>,
    /// C++ ProjectileStreamUpdate residual trails.
    pub projectile_streams: Vec<PresentationProjectileStream>,
    /// In-flight combat projectiles frozen from host CombatSystem.
    /// Fail-closed: not full W3D projectile draw / trail mesh.
    pub projectiles: Vec<PresentationProjectile>,
    /// InGameUI floating cash / caption texts frozen from host residual registries.
    /// Fail-closed: not full DisplayString GPU / Unicode GameText draw.
    pub floating_texts: Vec<PresentationFloatingText>,
    /// InGameUI world animations (MoneyPickUp Anim2D residual) frozen from host.
    /// Fail-closed: not full Anim2DCollection GPU draw.
    pub world_anims: Vec<PresentationWorldAnim>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct EvaAnnouncements {
    /// Shell-map FOW bypass (`GameLogic::isInShellGame`) frozen at snapshot time.
    /// When true, unit FOW is forced fully visible and never-explored skip is off.
    /// EVA residual counters frozen at snapshot (C++ Eva message queue deltas).
    pub(crate) delivery: crate::game_logic::host_eva_log::EvaDelivery,
    #[cfg(feature = "game_client")]
    pub(crate) context: game_client::eva::EvaFrameContext,
    pub low_power_count: u32,
    pub insufficient_funds_count: u32,
    pub base_under_attack_count: u32,
    pub ally_under_attack_count: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FrameVisibility {
    /// Compact local-player cell-grid FOW for terrain overlay / minimap texture.
    /// Frozen at build so GPU upload does not re-query shroud mid-render.
    /// Fail-closed: not full SAGE dirty-rect / multi-layer shroud streaming.
    pub fow_grid: PresentationFowGrid,
    /// Source-shaped terrain shroud projection texture, frozen from `fow_grid`
    /// with its own border, origin, R8 levels, and tint metadata.  Renderer
    /// passes consume this owned value; they must not query live GameLogic/FOW.
    pub projected_shroud: ProjectedShroudSnapshot,
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(test, derive(Default))]
pub(crate) struct ScenePublication {
    /// Runtime identity for the map which produced these observations. This
    /// token survives client-side edits but never keeps the map alive.
    pub(crate) radar_owner: std::sync::Arc<()>,
    // Reserved positions and field names in the serialized frame.
    pub(crate) overlay_stamped: usize,
    pub(crate) appended: usize,
    pub(crate) rebuilt: usize,
    pub(crate) primary_objects: bool,
}

impl From<Option<&crate::game_logic::mission_scripts::CameraLookTowardWaypointRequest>>
    for CameraLookToward
{
    fn from(
        request: Option<&crate::game_logic::mission_scripts::CameraLookTowardWaypointRequest>,
    ) -> Self {
        let Some(request) = request else {
            return Self::default();
        };
        Self {
            position: Some([request.position.x, request.position.y, request.position.z]),
            duration: request.duration_seconds,
            ease: (request.ease_in_seconds, request.ease_out_seconds),
            reverse_rotation: request.reverse_rotation,
        }
    }
}

impl FrameCaptions {
    pub(super) fn freeze(logic: &crate::game_logic::GameLogic) -> Self {
        Self {
            cinematic_letterbox: logic.cinematic_letterbox(),
            cinematic_text: logic.cinematic_text().map(str::to_owned),
            cinematic_text_remaining_ms: logic.cinematic_text_remaining_ms(),
            cinematic_font: logic.cinematic_font().map(str::to_owned),
            military_caption: logic.military_caption_text().map(str::to_owned),
            military_caption_remaining_ms: logic.military_caption_remaining_ms(),
        }
    }
}
impl FrameTimingInfo {
    pub(super) fn freeze(logic: &crate::game_logic::GameLogic) -> Self {
        let steps = logic.fixed_step_diagnostics();
        Self {
            script_time_frozen: logic.is_script_time_frozen(),
            script_camera_time_frozen: logic.is_script_camera_time_frozen(),
            time_frozen_for_simulation: logic.is_time_frozen_for_simulation(),
            visual_speed_multiplier: logic.visual_speed_multiplier(),
            script_fps_limit: logic.peek_pending_script_fps_limit(),
            logic_steps_run: steps.steps_run as u32,
            logic_steps_budget_hit: steps.budget_hit,
            logic_steps_accumulated_seconds: steps.accumulated_time_seconds,
        }
    }
}
impl CameraDirectives {
    pub(super) fn freeze(
        logic: &crate::game_logic::GameLogic,
        camera_fade: PresentationCameraFade,
    ) -> Self {
        let zoom = logic.peek_pending_camera_zoom();
        let pitch = logic.peek_pending_camera_pitch();
        let rotate = logic.peek_pending_camera_rotate();
        Self {
            script_default_camera_max_height: logic.script_default_camera_max_height(),
            script_default_camera_pitch: logic.script_default_camera_pitch(),
            view_guardband: {
                let [x, y] = logic.native_view_guardband();
                Some((x, y))
            },
            focus: logic.peek_pending_camera_focus().map(|p| [p.x, p.y, p.z]),
            focus_previous_target: logic
                .view
                .session_view
                .pending_focus_previous_target
                .map(|p| p.to_array()),
            follow_facts: super::follow_facts::freeze(logic),
            follow_position: logic
                .peek_camera_follow_target_position()
                .map(|p| [p.x, p.y, p.z]),
            bw_mode: logic
                .peek_pending_camera_bw_mode()
                .map(|m| (m.enabled, m.frames)),
            shakers: logic
                .peek_pending_camera_add_shakers()
                .iter()
                .map(|s| {
                    (
                        [s.position.x, s.position.y, s.position.z],
                        s.amplitude,
                        s.duration_seconds,
                        s.radius,
                    )
                })
                .take(8)
                .collect(),
            motion_blur_count: logic.peek_pending_camera_motion_blur_count(),
            motion_blur: logic.peek_pending_camera_motion_blur().to_vec(),
            zoom: zoom.map(|z| (z.zoom, z.duration_seconds)),
            zoom_reset: logic.peek_pending_camera_zoom_reset(),
            zoom_reset_duration: logic.peek_pending_camera_zoom_reset_duration(),
            zoom_reset_ease: logic.peek_pending_camera_zoom_reset_ease(),
            zoom_ease: zoom
                .map(|z| (z.ease_in_seconds, z.ease_out_seconds))
                .unwrap_or((0.0, 0.0)),
            pitch: pitch.map(|p| (p.pitch, p.duration_seconds)),
            pitch_ease: pitch
                .map(|p| (p.ease_in_seconds, p.ease_out_seconds))
                .unwrap_or((0.0, 0.0)),
            rotate: rotate.map(|r| (r.rotations, r.duration_seconds)),
            rotate_ease: rotate
                .map(|r| (r.ease_in_seconds, r.ease_out_seconds))
                .unwrap_or((0.0, 0.0)),
            tether_play: logic.peek_camera_tether_play(),
            slave_enable: logic
                .peek_pending_camera_slave_enable()
                .map(|s| (s.thing_template_name.clone(), s.bone_name.clone())),
            slave_disable: logic.peek_pending_camera_slave_disable(),
            screen_shakes: logic
                .peek_pending_screen_shakes()
                .iter()
                .map(|s| s.intensity)
                .take(8)
                .collect(),
            fade: camera_fade,
        }
    }
}
