use super::*;
use crate::fow_rendering::ProjectedShroudSnapshot;
/// Explicit application service retained for the legacy late model-key lookup.
#[derive(Clone, Default)]
pub(crate) struct PresentationAssetOwner(pub(crate) Option<std::sync::Arc<std::sync::Mutex<crate::assets::AssetManager>>>);

impl std::fmt::Debug for PresentationAssetOwner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PresentationAssetOwner").finish_non_exhaustive()
    }
}

impl PartialEq for PresentationAssetOwner {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (Some(a), Some(b)) => std::sync::Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        }
    }
}

/// The receiving world's bridge handle; frames compare it by owner identity
/// (like `CommandDefinitions`), never by content.
#[derive(Debug, Clone, Default)]
pub(crate) struct FrameControlBarBridge(
    pub(crate) Option<std::sync::Arc<gamelogic::control_bar::ControlBarBridge>>,
);

impl PartialEq for FrameControlBarBridge {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (Some(a), Some(b)) => std::sync::Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        }
    }
}

/// The index belongs to precisely one version of the published rows. Keep
/// both ends for imported frames with repeated IDs: find() observes the first,
/// while audio and selection historically collected into maps (last wins).
type IdIndex = game_engine::common::fast_hash::FxHashMap<ObjectId, (usize, usize)>;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(transparent)]
struct PublishedRows {
    rows: Vec<RenderableObject>,
    #[serde(skip)]
    index: std::sync::OnceLock<std::sync::Arc<IdIndex>>,
    #[serde(skip)]
    representatives: std::sync::OnceLock<std::sync::Arc<[usize]>>,
    /// Valid only for these exact rows. Ownership can change without
    /// changing any of the IDs or templates checked by inherit_index.
    #[serde(skip)]
    ownerless: std::sync::OnceLock<bool>,
}

/// Copies share both rows and lookups until a replay or editor mutates the list.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct FrameObjects(std::sync::Arc<PublishedRows>);

impl PartialEq for FrameObjects {
    fn eq(&self, other: &Self) -> bool {
        self.0.rows == other.0.rows
    }
}

impl FrameObjects {
    pub(super) fn all_ownerless(&self) -> bool {
        *self.0.ownerless.get_or_init(|| {
            self.iter().all(|object| object.owner_player_id.is_none())
        })
    }

    pub(super) fn into_unique_rows(self) -> Option<Vec<RenderableObject>> {
        std::sync::Arc::into_inner(self.0).map(|published| published.rows)
    }

    pub(super) fn inherit_index(&self, previous: &Self) {
        if self.len() != previous.len() {
            return;
        }
        let mut same_templates = true;
        for (a, b) in self.iter().zip(previous) {
            if a.id != b.id {
                return;
            }
            same_templates &= a.is_unit == b.is_unit && a.is_structure == b.is_structure
                && a.template_name == b.template_name;
        }
        if let Some(index) = previous.0.index.get() {
            let _ = self.0.index.set(index.clone());
        }
        if same_templates && let Some(rows) = previous.0.representatives.get() {
            let _ = self.0.representatives.set(rows.clone());
        }
    }

    /// The renderer only needs one actor of each type to discover materials.
    /// Keep first occurrence order so capped admission stays deterministic.
    pub(crate) fn model_representatives(&self) -> &[usize] {
        self.0.representatives.get_or_init(|| {
            let mut seen = game_engine::common::fast_hash::FxHashMap::default();
            self.iter().enumerate().filter_map(|(i, row)| {
                ((row.is_unit || row.is_structure)
                    && seen.insert(row.template_name.as_str(), ()).is_none()).then_some(i)
            }).collect()
        })
    }

    fn index_by_id(&self) -> &IdIndex {
        self.0.index.get_or_init(|| {
            let mut index = IdIndex::with_capacity_and_hasher(self.len(), Default::default());
            for (i, row) in self.iter().enumerate() {
                index.entry(row.id).or_insert((i, i)).1 = i;
            }
            std::sync::Arc::new(index)
        })
    }

    pub fn by_id(&self, id: ObjectId) -> Option<&RenderableObject> {
        self.index_by_id().get(&id).map(|&(first, _)| &self[first])
    }

    pub(super) fn last_by_id(&self, id: ObjectId) -> Option<&RenderableObject> {
        self.index_by_id().get(&id).map(|&(_, last)| &self[last])
    }

    pub(crate) fn matching(&self, id: ObjectId, mut accept: impl FnMut(&RenderableObject) -> bool) -> Option<&RenderableObject> {
        let &(first, last) = self.index_by_id().get(&id)?;
        self[first..=last].iter().find(|o| o.id == id && accept(o))
    }
}

impl std::ops::Deref for FrameObjects {
    type Target = Vec<RenderableObject>;

    fn deref(&self) -> &Self::Target {
        &self.0.rows
    }
}

impl std::ops::DerefMut for FrameObjects {
    fn deref_mut(&mut self) -> &mut Self::Target {
        let published = std::sync::Arc::make_mut(&mut self.0);
        published.index.take();
        published.representatives.take();
        published.ownerless.take();
        &mut published.rows
    }
}

impl From<Vec<RenderableObject>> for FrameObjects {
    fn from(rows: Vec<RenderableObject>) -> Self {
        Self(std::sync::Arc::new(PublishedRows { rows, ..Default::default() }))
    }
}

impl FromIterator<RenderableObject> for FrameObjects {
    fn from_iter<I: IntoIterator<Item = RenderableObject>>(iter: I) -> Self {
        Vec::from_iter(iter).into()
    }
}

impl IntoIterator for FrameObjects {
    type Item = RenderableObject;
    type IntoIter = std::vec::IntoIter<RenderableObject>;

    fn into_iter(self) -> Self::IntoIter {
        std::sync::Arc::unwrap_or_clone(self.0).rows.into_iter()
    }
}

impl<'a> IntoIterator for &'a FrameObjects {
    type Item = &'a RenderableObject;
    type IntoIter = std::slice::Iter<'a, RenderableObject>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl<'a> IntoIterator for &'a mut FrameObjects {
    type Item = &'a mut RenderableObject;
    type IntoIter = std::slice::IterMut<'a, RenderableObject>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter_mut()
    }
}

// UpgradeCenter shares its immutable catalog and detaches on an INI override.
#[cfg(gpui_menu_native)]
#[derive(Clone, Default, Debug)]
pub(crate) struct HudDefinitions {
    pub upgrades: game_engine::common::system::upgrade::UpgradeCenter,
    pub sciences: Option<std::sync::Arc<game_engine::common::rts::science::ScienceNameFacts>>,
}

#[cfg(gpui_menu_native)]
impl PartialEq for HudDefinitions {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self.upgrades.get_all_upgrades(), other.upgrades.get_all_upgrades())
            && self.sciences.as_ref().map(std::sync::Arc::as_ptr)
                == other.sciences.as_ref().map(std::sync::Arc::as_ptr)
    }
}

#[derive(Clone)]
pub(crate) struct PresentationTemplates {
    pub count: usize,
    pub names: std::sync::Arc<Vec<String>>,
    #[cfg(gpui_menu_native)]
    pub hud: std::sync::Arc<std::collections::HashMap<String, HudTemplate>>,
}

#[cfg(gpui_menu_native)]
#[derive(Debug, PartialEq)]
pub(crate) struct HudTemplate {
    pub label: String,
    pub image: Option<String>,
    pub energy: Option<i32>,
    pub seconds: f32,
    /// Buildings to own first: one of every group.
    pub needs: Vec<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PresentationFrame {
    /// Static display facts from the same template version as this scene.
    #[cfg(gpui_menu_native)]
    #[serde(skip)]
    pub(crate) hud_definitions: HudDefinitions,
    #[cfg(gpui_menu_native)]
    #[serde(skip)]
    pub(crate) hud_templates: std::sync::Arc<std::collections::HashMap<String, HudTemplate>>,
    #[serde(skip)]
    pub(crate) asset_owner: PresentationAssetOwner,
    /// Session decisions captured once per publication, including the target
    /// birth for scripted camera attachment. The actual bone is sampled at draw.
    #[serde(skip)]
    pub(crate) use_shadow_decals: bool,
    #[serde(skip)]
    pub(crate) occluded_luminance: Option<f32>,
    #[cfg(feature = "game_client")]
    #[serde(skip)]
    pub(crate) camera_attachment: Option<Result<crate::game_logic::NativeSlaveSource, &'static str>>,
    /// Local display preferences are never part of a recorded match.
    #[serde(skip)]
    pub(crate) health_bars: HealthBars,
    #[serde(skip)]
    pub(crate) high_contrast: bool,
    /// Render-scoped memo of pure per-frame derivations (see `RenderMemo`).
    #[serde(skip)]
    pub(crate) render_memo: super::render_memo::RenderMemo,
    /// Immutable receiving display scene; GPU submission never selects a live scene.
    #[cfg(feature = "game_client")]
    #[serde(skip)]
    pub(crate) dynamic_lights: Vec<game_client::fx_list::DisplayDynamicLight>,

    pub frame: LogicFrame,
    #[serde(skip)]
    pub(crate) control_bar_overrides:
        generals_sim::command::ControlBarOverrides,
    /// The receiving world's CommandButton/CommandSet catalog (C++ that
    /// engine's `TheControlBar` definitions; map INI overrides included).
    #[serde(skip)]
    pub(crate) command_definitions:
        Option<game_engine::common::ini::command_definitions::CommandDefinitions>,
    /// The receiving world's resolved ControlBar catalog (its bridge slot).
    #[serde(skip)]
    pub(crate) control_bar_bridge: FrameControlBarBridge,
    /// Frozen C++ disabled-state callbacks from the receiving body owner.
    #[serde(skip)]
    pub(crate) disable_audio_receipts:
        Vec<crate::game_logic::host_disable_timers_log::HostDisableAudioEvent>,
    #[serde(skip)]
    pub(crate) money_audio_receipts: Vec<crate::game_logic::host_economy_log::HostMoneyAudioEvent>,
    /// Withdraw/deposit event names in the owning engine's MiscAudio.
    pub(crate) money_audio_event_names: [String; 2],
    /// Native ModelDraw scale components, bound to the exact admitted actor.
    #[serde(skip)]
    pub(crate) native_ghost_scale_sources: std::collections::HashMap<
        ObjectId,
        crate::game_logic::game_logic::world_objects::fog_ghosts::HostGhostScaleSource,
    >,
    /// Exact session-owned ghost scene; render collection never selects an
    /// ambient ghost manager. This native sidecar is not serialized.
    #[cfg(feature = "game_client")]
    #[serde(skip)]
    pub(crate) w3d_ghost_scene: Option<game_client::render_bridge::FrozenGhostSceneFrame>,
    /// Host sim clock (seconds) for UI time readout.
    pub total_play_time_seconds: f32,
    /// Host AI difficulty (save metadata).
    pub ai_difficulty: crate::ai::AIDifficulty,
    /// Host game mode (restart/save metadata).
    pub game_mode: crate::game_logic::GameMode,
    pub objects: FrameObjects,
    /// Completed poses for actors whose orientation needs more than yaw. This is
    /// a presentation copy, never a second writable simulation transform.
    #[serde(skip)]
    pub(crate) object_poses: std::collections::HashMap<ObjectId, super::FrozenObjectPose>,
    /// Direct Object-to-Drawable sources for deferred death and rubble visuals.
    /// GameClient owns the transient bindings.
    #[serde(skip)]
    pub direct_host_drawables: Vec<PresentationDirectHostDrawable>,
    #[cfg(feature = "game_client")]
    #[serde(skip)]
    pub(crate) surface_motion: super::terrain_motion::SurfaceMotion,
    #[cfg(feature = "game_client")]
    #[serde(skip)]
    pub(crate) host_physics_visuals: physics_visual_host::FrozenHostPhysicsVisuals,
    /// Full native Draw science membership; transient immutable receiving facts.
    #[serde(skip)]
    pub(crate) receiving_science_player: Option<
        std::sync::Arc<generals_presentation::draw::ReceivingSciencePlayer>,
    >,
    pub local_player_id: u32,
    /// C++ ControlBar beacon button decision from the receiving player and teams.
    #[cfg(feature = "game_client")]
    #[serde(skip)]
    pub local_beacon_button_enabled: Option<bool>,
    /// Local player team frozen at snapshot time (selection/hotkey residual).
    /// Prefer this over live `GameLogic::get_player` dual-reads when a frame is installed.
    pub local_team: Team,
    /// Host team base / command-center pose residual for camera snap proximity.
    pub local_team_base_position: Option<Vec3>,
    /// Full player roster frozen at snapshot time (defeat/alliance UI residual).
    pub players: Vec<PresentationPlayerInfo>,
    pub local_supplies: u32,
    /// Player facts read by GPUI while the worker owns the next world.
    #[cfg(gpui_menu_native)]
    #[serde(default)]
    pub(crate) local_earned: u32,
    #[cfg(gpui_menu_native)]
    #[serde(default)]
    pub(crate) local_groups: [Vec<crate::game_logic::ObjectId>; 10],
    pub local_power: i32,
    /// Host Player::power_produced (energy bar numerator side).
    pub local_power_produced: i32,
    /// Host Player::power_consumed (energy bar demand side).
    pub local_power_consumed: i32,
    pub local_color_rgb: (u8, u8, u8),
    /// Local player still alive.
    pub local_is_alive: bool,
    /// Radar provider count (CommandCenter / RadarVan).
    pub local_radar_count: i32,
    /// Script/power radar disable.
    pub local_radar_disabled: bool,
    /// GLA cash bounty percent (0..1).
    pub local_cash_bounty_percent: f32,
    /// C++ Player::m_rankLevel (1-based).
    pub local_rank_level: u32,
    /// C++ Player::m_skillPoints (GeneralsExperience).
    pub local_skill_points: i32,
    /// C++ Player::m_sciencePurchasePoints.
    pub local_science_purchase_points: i32,
    /// ControlBar rank progress residual 0..100
    /// (`(skill - levelDown) * 100 / (levelUp - levelDown)`).
    pub local_rank_progress_percent: i32,
    /// Unlocked science names in sorted order.
    pub local_unlocked_sciences: Vec<String>,
    /// Exact purchase-button rows, frozen from the receiving local player.
    #[cfg(feature = "game_client")]
    #[serde(skip)]
    pub(crate) purchase_science:
        [Vec<game_client::gui::control_bar::control_bar::ScienceButtonState>; 3],
    /// Science facts of each possible selected-object controller in this frame.
    #[cfg(feature = "game_client")]
    #[serde(skip)]
    pub(crate) selected_players: std::collections::HashMap<
        u32,
        game_client::gui::control_bar::control_bar::SelectedPlayerFacts,
    >,
    #[cfg(feature = "game_client")]
    #[serde(skip)]
    pub(crate) receiving_shortcuts: game_client::gui::control_bar::ReceivingShortcutSnapshot,
    /// Eligible selection portraits for this viewer. An entry may have no authored art.
    #[cfg(feature = "game_client")]
    #[serde(skip)]
    pub(crate) selected_portraits: game_engine::common::fast_hash::FxHashMap<ObjectId, Option<String>>,
    /// Authored ButtonImage names for units queued by selected local producers.
    #[cfg(feature = "game_client")]
    #[serde(skip)]
    pub(crate) selected_production_images: std::collections::HashMap<String, String>,
    /// Inventory portraits include hidden passengers, owned by this frame.
    #[serde(skip)]
    pub(crate) inventory_occupants:
        std::collections::HashMap<u32, generals_presentation::hud::StructureInventoryOccupant>,
    #[serde(skip)]
    pub(crate) disabled_only_underpowered: std::collections::HashSet<u32>,
    /// InGameUI PublicTimer superweapon countdown (local player).
    /// Fail-closed: not full font flash / multi-CC SW map / script hide.
    pub superweapon_timers: Vec<PresentationSuperweaponTimer>,
    /// Air drops and exposed bases, as everybody hears of them.
    #[serde(default)]
    pub notices: super::notices::MatchNotices,
    /// Selected producer CanMake residual cameos (ControlBar HelpBox feed).
    pub can_make_cameos: Vec<PresentationCanMakeCameo>,
    /// A builder at work can be given its next site.
    #[serde(default)]
    pub builders_queue: bool,
    /// Selected producer object id residual for can_make_cameos.
    pub can_make_producer_id: Option<u32>,
    /// C++ getCommandAvailability restrict-A (dock/battle plan/overcharge).
    #[serde(default)]
    pub restrict_a: PresentationRestrictA,
    #[serde(skip)]
    pub(crate) selected_restrict_a: std::collections::HashMap<ObjectId, PresentationRestrictA>,

    /// Queued upgrade template names in sorted order.
    pub local_queued_upgrades: Vec<String>,
    /// Live player completed upgrade names in sorted order.
    pub local_completed_upgrades: Vec<String>,
    pub selected: Vec<ObjectId>,
    pub events: Vec<PresentationEvent>,
    pub match_over: bool,
    pub victory_label: Option<String>,
    /// Players defeated this evaluate (C++ defeat notification queue).
    pub defeated_player_ids: Vec<u32>,
    /// Alliance state-change residual from victory evaluate.
    pub alliance_events: Vec<crate::game_logic::AllianceNotification>,
    /// Host VictorySummary (mission/duration/player results).
    /// Fail-closed: stats tables frozen at evaluate; not live re-aggregate.
    /// Skipped in serde (Duration/player payload is host snapshot residual only).
    #[serde(skip)]
    pub victory_summary: Option<crate::game_logic::VictorySummary>,
    /// Live beacon objects and position-only replay markers.
    pub beacons: Vec<Vec3>,
    /// Beacons placed this frame (HUD bloom residual).
    pub new_beacons: Vec<Vec3>,
    /// Active script broadcast texts.
    pub script_messages: Vec<String>,
    /// New script messages this frame.
    pub new_script_messages: Vec<String>,
    /// Cinematic letterbox.
    pub cinematic_letterbox: bool,
    /// Cinematic overlay text.
    pub cinematic_text: Option<String>,
    /// Remaining lifetime for cinematic text (ms residual).
    pub cinematic_text_remaining_ms: Option<i32>,
    /// C++ FONT_NAME leftover (`Name - Size:N [Bold]`).
    #[serde(default)]
    pub cinematic_font: Option<String>,
    /// Military caption.
    pub military_caption: Option<String>,
    /// Remaining lifetime for military caption (ms residual).
    pub military_caption_remaining_ms: Option<i32>,
    /// Effective radar available (forced || enabled && has_radar).
    pub radar_ui_enabled: bool,
    /// Script radar forced.
    pub radar_forced: bool,
    /// Mission objectives (ObjectiveDisplay clone).
    pub objectives: Vec<crate::ui::objectives::ObjectiveDisplay>,
    /// Pending script movie name.
    pub pending_movie: Option<String>,
    /// Pending radar movie name.
    pub pending_radar_movie: Option<String>,
    /// Pending music-stop request.
    pub pending_music_stop: bool,
    /// Pending popup message texts (fail-closed layout).
    pub pending_popup_messages: Vec<PresentationPopupMessage>,
    /// Script time-freeze.
    pub script_time_frozen: bool,
    /// Script camera time-freeze.
    pub script_camera_time_frozen: bool,
    /// Combined simulation freeze.
    pub time_frozen_for_simulation: bool,
    /// Host visual speed (render/update timing).
    pub visual_speed_multiplier: f32,
    /// Script default camera max height.
    pub script_default_camera_max_height: f32,
    /// Script default camera pitch.
    pub script_default_camera_pitch: f32,
    /// Pending script FPS limit.
    pub script_fps_limit: Option<i32>,
    /// Persistent owning-view guardband configuration (x,y world-space bias).
    pub view_guardband: Option<(f32, f32)>,
    /// Pending camera focus.
    pub camera_focus: Option<[f32; 3]>,
    pub camera_focus_previous_target: Option<[f32; 3]>,
    /// Compatibility position observation; admitted follow uses exact frozen identity/facts.
    pub camera_follow_position: Option<[f32; 3]>,
    /// Receiving lock identity, never inferred from a coincident world position.
    #[serde(skip)]
    pub(crate) camera_follow_object_id: Option<ObjectId>,
    #[serde(skip)]
    pub(crate) camera_follow_facts: Option<follow::FollowTargetFacts>,
    /// Pending BW mode (enabled, frames).
    pub camera_bw_mode: Option<(bool, i32)>,
    /// Pending camera shaker (epicenter xyz, amplitude, duration, radius).
    pub camera_shakers: Vec<([f32; 3], f32, f32, f32)>,
    /// Pending camera motion-blur request count.
    pub camera_motion_blur_count: usize,
    pub camera_motion_blur: Vec<crate::game_logic::mission_scripts::CameraMotionBlurRequest>,
    /// Pending camera zoom (zoom, duration).
    pub camera_zoom: Option<(f32, f32)>,
    pub camera_zoom_reset: bool,
    /// RESET_CAMERA duration in seconds. 0 = snap (legacy).
    #[serde(default)]
    pub camera_zoom_reset_duration: f32,
    /// RESET_CAMERA ease-in/out seconds.
    #[serde(default)]
    pub camera_zoom_reset_ease: (f32, f32),
    /// CAMERA_ZOOM ease-in/out seconds.
    #[serde(default)]
    pub camera_zoom_ease: (f32, f32),
    /// Pending camera pitch (pitch, duration).
    pub camera_pitch: Option<(f32, f32)>,
    /// CAMERA_PITCH ease-in/out seconds.
    #[serde(default)]
    pub camera_pitch_ease: (f32, f32),
    /// Pending camera rotate (rotations, duration).
    pub camera_rotate: Option<(f32, f32)>,
    /// ROTATE_CAMERA ease-in/out seconds.
    #[serde(default)]
    pub camera_rotate_ease: (f32, f32),
    /// Pending look-toward.
    pub camera_look_toward: Option<[f32; 3]>,
    /// Seconds remaining for the pending look-toward rotate (0 = snap).
    #[serde(default)]
    pub camera_look_toward_duration: f32,
    /// LOOK_TOWARD ease-in/out seconds.
    #[serde(default)]
    pub camera_look_toward_ease: (f32, f32),
    /// LOOK_TOWARD_WAYPOINT reverseRotation — long-way yaw (±2π).
    #[serde(default)]
    pub camera_look_toward_reverse_rotation: bool,
    /// LOCK_TETHER play radius. None means LOCK_FOLLOW.
    #[serde(default)]
    pub camera_tether_play: Option<f32>,
    /// Pending slave-mode enable (template, bone).
    pub camera_slave_enable: Option<(String, String)>,
    pub camera_slave_disable: bool,
    /// Active script named timers (name, text, countdown).
    pub named_timers: Vec<(String, String, bool)>,
    /// Cameo flash (button, count).
    pub cameo_flash: Vec<(String, i32)>,
    /// Pending screen-shake intensities.
    pub screen_shakes: Vec<i32>,
    /// Script skybox enable.
    pub script_skybox_enabled: bool,
    /// Superweapon display enable.
    pub superweapon_display_enabled: bool,
    /// Named-timer display shown.
    pub named_timer_display_shown: bool,
    /// Hidden superweapon object ids.
    pub superweapon_hidden_objects: Vec<u32>,
    /// Shell-map FOW bypass (`GameLogic::isInShellGame`) frozen at snapshot time.
    /// When true, unit FOW is forced fully visible and never-explored skip is off.
    /// EVA residual counters frozen at snapshot (C++ Eva message queue deltas).
    #[serde(skip)]
    pub(crate) eva_delivery: crate::game_logic::host_eva_log::EvaDelivery,
    #[cfg(feature = "game_client")]
    #[serde(skip)]
    pub(crate) eva_context: game_client::eva::EvaFrameContext,
    pub eva_low_power_count: u32,
    pub eva_insufficient_funds_count: u32,
    pub eva_base_under_attack_count: u32,
    pub eva_ally_under_attack_count: u32,
    pub fow_shell_bypass: bool,
    /// Host replay-mode (`GameLogic::isInReplayGame`) frozen at
    /// snapshot time for FPS-limit / TiVO residual without live dual-read.
    pub in_replay_game: bool,
    /// Host fixed-step catch-up (`steps_run`) frozen at snapshot
    /// for runtime status without live dual-read mid-frame.
    pub logic_steps_run: u32,
    /// Host fixed-step budget residual frozen at snapshot.
    pub logic_steps_budget_hit: bool,
    /// Host fixed-step accumulator (seconds) frozen at snapshot.
    pub logic_steps_accumulated_seconds: f32,
    /// Host ThingTemplate name keys frozen for train/UI
    /// contains checks without dual-reading live `GameLogic::templates` mid-frame.
    /// Sorted; capped. Fail-closed: not full template body freeze / playable_claim.
    pub known_template_names: std::sync::Arc<Vec<String>>,
    /// Only visible air is copied. None selects Classic's authored burst trail.
    #[cfg(feature = "game_client")]
    #[serde(skip)]
    pub(crate) airborne: Option<generals_sim::environment::atmosphere::Atmosphere>,
    /// Active visible impacts on the same clock as their gameplay damage.
    #[cfg(feature = "game_client")]
    #[serde(skip)]
    pub(crate) nuclear_bursts: Vec<game_client::effects::particle_renderer::NuclearBurst>,
    /// Compact local-player cell-grid FOW for terrain overlay / minimap texture.
    /// Frozen at build so GPU upload does not re-query shroud mid-render.
    /// Fail-closed: not full SAGE dirty-rect / multi-layer shroud streaming.
    pub fow_grid: PresentationFowGrid,
    /// Source-shaped terrain shroud projection texture, frozen from `fow_grid`
    /// with its own border, origin, R8 levels, and tint metadata.  Renderer
    /// passes consume this owned value; they must not query live GameLogic/FOW.
    #[serde(default)]
    pub projected_shroud: ProjectedShroudSnapshot,
    /// Active combat particle systems from host registry (observe path for client).
    pub particle_systems: Vec<PresentationParticleSystem>,
    /// Active Patriot assist / BinaryDataStream lasers + Line3D segments.
    /// Frozen so WGPU laser segment pack does not re-read live host mid-render.
    /// Fail-closed: not full SegLineRenderer GPU texture draw.
    pub laser_beams: Vec<PresentationLaserBeam>,
    /// W3DLaserDraw / Tracer / Rope scene lines frozen from the client RenderBridge.
    /// Fail-closed: packed through the existing LaserSegmentUpload line path.
    #[serde(default)]
    pub scene_lines: Vec<PresentationSceneLine>,
    /// C++ `W3DStatusCircle` fullscreen fade overlay.
    #[serde(default)]
    pub camera_fade: PresentationCameraFade,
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
    /// World/environment identity for lighting/shell/bounds/heightmap.
    /// Prefer this over live `GameLogic` during GPU collect/execute.
    pub world_env: PresentationWorldEnv,
    // Reserved positions and field names in the serialized frame.
    #[serde(default)]
    pub(crate) gameworld_overlay_stamped: usize,
    #[serde(default)]
    pub(crate) gameworld_appended: usize,
    #[serde(default)]
    pub(crate) gameworld_rebuilt: usize,
    #[serde(default)]
    pub(crate) gameworld_primary_objects: bool,
    /// Authored FX-list sounds frozen from the producing session with the frame.
    #[serde(default)]
    pub(crate) fx_sound_names: std::collections::BTreeMap<String, Vec<String>>,
}

impl PresentationFrame {
    #[cfg(feature = "game_client")]
    pub(crate) fn has_airborne_effects(&self) -> bool {
        !self.nuclear_bursts.is_empty()
            || self
                .airborne
                .as_ref()
                .is_some_and(|air| air.parcels().iter().any(|p| p.visible_cloud()))
    }

    /// Project frozen HUD-facing values into the shared presentation contract.
    ///
    /// This borrows the already frozen values: UI application cannot re-read simulation state, and
    /// the aggregate's flat serde field order is unchanged.
    pub fn hud_read_model(&self) -> generals_presentation::PresentationHudFrame<'_> {
        generals_presentation::PresentationHudFrame {
            total_play_time_seconds: self.total_play_time_seconds,
            local_player_id: self.local_player_id,
            local_team: self.local_team,
            players: &self.players,
            selected: &self.selected,
            local_supplies: self.local_supplies,
            local_power: self.local_power,
            local_power_produced: self.local_power_produced,
            local_power_consumed: self.local_power_consumed,
            local_color_rgb: self.local_color_rgb,
            local_is_alive: self.local_is_alive,
            local_radar_count: self.local_radar_count,
            local_radar_disabled: self.local_radar_disabled,
            radar_ui_enabled: self.radar_ui_enabled,
            radar_forced: self.radar_forced,
            superweapon_timers: &self.superweapon_timers,
            objectives: &self.objectives,
            pending_popup_messages: &self.pending_popup_messages,
        }
    }
}

impl PresentationFrame {
    /// Lookup snapshot FOW for an object (local player). None if not on the frame.
    pub fn fow_for_object(&self, id: ObjectId) -> Option<ObjectVisibility> {
        self.objects.by_id(id)
            .map(|o| o.fow_visibility)
    }

    /// Local-player cell-grid FOW frozen on this frame (terrain / minimap).
    #[inline]
    pub fn fow_grid(&self) -> &PresentationFowGrid {
        &self.fow_grid
    }

    /// Source-shaped W3D shroud projection input frozen for this presentation
    /// frame.  This is the only shroud texture source that renderer material
    /// passes may consume.
    #[inline]
    pub fn projected_shroud(&self) -> &ProjectedShroudSnapshot {
        &self.projected_shroud
    }

    /// Projection input eligible for terrain/object shroud material passes.
    /// Shell maps and inactive/corrupt snapshots fail open exactly like the
    /// existing terrain overlay path; callers must not retain a prior texture.
    #[inline]
    pub fn terrain_projected_shroud(&self) -> Option<&ProjectedShroudSnapshot> {
        (self.terrain_fow_overlay_active() && self.projected_shroud.is_uploadable())
            .then_some(&self.projected_shroud)
    }

    /// R8 terrain FOW texture from the snapshot only (no live shroud lock).
    ///
    /// Returns `None` when the grid is inactive (fail-open: skip overlay upload)
    /// or when shell bypass already forces fully visible cells that need no darkening.
    /// Callers that always want bytes can use `fow_grid().to_r8_texture()` directly.
    pub fn terrain_fow_r8(&self) -> Option<Vec<u8>> {
        if !self.fow_grid.active {
            return None;
        }
        let r8 = self.fow_grid.to_r8_texture();
        if r8.is_empty() { None } else { Some(r8) }
    }

    /// True when terrain FOW overlay should darken from the presentation grid.
    ///
    /// Shell bypass and inactive grids are fail-open (no overlay).
    pub fn terrain_fow_overlay_active(&self) -> bool {
        self.fow_grid.active && !self.fow_shell_bypass
    }

    /// Active combat particle systems on this frame (host registry snapshot).
    pub fn active_particle_systems(&self) -> impl Iterator<Item = &PresentationParticleSystem> {
        self.particle_systems.iter().filter(|p| p.active)
    }

    /// True when at least one combat particle system is registered and active.
    pub fn has_active_particles(&self) -> bool {
        self.particle_systems.iter().any(|p| p.active)
    }

    /// Laser beams frozen on this frame.
    pub fn laser_beams(&self) -> &[PresentationLaserBeam] {
        &self.laser_beams
    }

    /// Floating texts frozen on this frame.
    pub fn floating_texts(&self) -> &[PresentationFloatingText] {
        &self.floating_texts
    }

    /// Floating texts still visible at the requested logic frame.
    pub fn active_floating_texts_at(&self, logic_frame: u32) -> Vec<&PresentationFloatingText> {
        self.floating_texts
            .iter()
            .filter(|t| t.is_active_at(logic_frame))
            .collect()
    }

    /// True when at least one floating text is frozen on this frame.
    pub fn has_floating_texts(&self) -> bool {
        !self.floating_texts.is_empty()
    }

    /// World animations frozen on this frame.
    pub fn world_anims(&self) -> &[PresentationWorldAnim] {
        &self.world_anims
    }

    /// True when at least one world anim is frozen on this frame.
    pub fn has_world_anims(&self) -> bool {
        !self.world_anims.is_empty()
    }

}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum HealthBars {
    #[default]
    Selected,
    Damaged,
    Always,
    Hover,
}

impl PresentationFrame {
    /// Mirror a click before the next command phase. Selection changes neither
    /// identity, template nor owner, so all three row indexes remain valid.
    /// Imported snapshots can have extra selected flags or repeated IDs.
    pub(crate) fn mirror_selection(
        frame: &mut std::sync::Arc<Self>,
        ids: Vec<ObjectId>,
    ) {
        use game_engine::common::fast_hash::FxHashSet;
        use std::sync::Arc;

        let many = (ids.len() > 1).then(|| ids.iter().copied().collect::<FxHashSet<_>>());
        let selected = |id| match &many {
            Some(set) => set.contains(&id),
            None => ids.first() == Some(&id),
        };
        let first_change = frame.objects.iter().position(|row| row.selected != selected(row.id));
        if let Some(first) = first_change {
            let frame = Arc::make_mut(frame);
            let rows = &mut Arc::make_mut(&mut frame.objects.0).rows;
            for row in &mut rows[first..] {
                let next = selected(row.id);
                // DerefMut detaches the full render payload from the drawable
                // and previous snapshots. Only pay for a real transition.
                if row.selected != next {
                    row.selected = next;
                }
            }
        }
        if frame.selected != ids {
            Arc::make_mut(frame).selected = ids;
        }
    }

    /// Only change the display snapshot. Never identify disguised units or
    /// concealed garrisons by their true relationship to the local player.
    pub(crate) fn apply_display_preferences(
        &mut self,
        bars: i32,
        high_contrast: bool,
        reduce_motion: bool,
    ) {
        self.health_bars = match bars {
            1 => HealthBars::Damaged,
            2 => HealthBars::Always,
            3 => HealthBars::Hover,
            _ => HealthBars::Selected,
        };
        self.high_contrast = high_contrast;
        if !high_contrast && !reduce_motion {
            return;
        }
        let local_player_id = self.local_player_id;
        let players = self.players.as_slice();
        let local_active_alliance = high_contrast
            .then(|| {
                players
                    .iter()
                    .find(|player| player.id == local_player_id)
                    .filter(|player| player.is_alive)
                    .map(|player| player.alliance_team)
            })
            .flatten();
        let mut last_owner: Option<(u32, Option<[f32; 4]>)> = None;
        let mut apply_to = |object: &mut RenderableObject| {
            if high_contrast
                && object.team != crate::game_logic::Team::Neutral
                && !object.stealth.disguised
                && object.occupants.stealth_garrison_occupant_count == 0
                && let Some(owner_player_id) = object.owner_player_id
            {
                let tint = if owner_player_id == local_player_id {
                    Some([0.10, 0.56, 1.0, 1.])
                } else if let Some(local_alliance) = local_active_alliance {
                    match last_owner {
                        Some((cached_id, cached_tint)) if cached_id == owner_player_id => {
                            cached_tint
                        }
                        _ => {
                            let resolved = players
                                .iter()
                                .find(|player| player.id == owner_player_id)
                                .filter(|player| player.is_alive)
                                .map(|owner| {
                                    if local_alliance >= 0
                                        && local_alliance == owner.alliance_team
                                    {
                                        [0.20, 0.90, 0.92, 1.]
                                    } else {
                                        [1., 0.48, 0.05, 1.]
                                    }
                                });
                            last_owner = Some((owner_player_id, resolved));
                            resolved
                        }
                    }
                } else {
                    None
                };
                if let Some(color) = tint && object.team_color != color {
                    object.team_color = color;
                }
            }
            if reduce_motion && (object.selection.flash_remaining != 0 || object.selection.flash_color.is_some()) {
                object.selection.flash_remaining = 0;
                object.selection.flash_color = None;
            }
        };
        for object in &mut self.objects {
            apply_to(object);
        }
        // A retained Drawable may outlive its gameplay row. Its own disguise
        // state must govern its tint even when an ordinary row still exists.
        for drawable in &mut self.direct_host_drawables {
            apply_to(&mut drawable.object);
        }
    }
}
