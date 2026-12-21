#![allow(unused_imports, unused_variables, dead_code)]
use super::*;
use super::runtime_world_stage::{HostRuntimeWorldStage, StagedHostRuntimeWorld};

/// Private staging error preserves the actual failed logical owner. Public
/// SaveLoadError remains unchanged only AFTER the receiving owner retains it.
struct RestoreStagingFailure {
    reason: String,
    retained_logic: Option<Box<crate::game_logic::GameLogic>>,
}
impl RestoreStagingFailure {
    #[cfg(test)]
    fn as_str(&self) -> &str {
        &self.reason
    }
}
impl From<String> for RestoreStagingFailure {
    fn from(reason: String) -> Self {
        Self {
            reason,
            retained_logic: None,
        }
    }
}
impl From<&str> for RestoreStagingFailure {
    fn from(reason: &str) -> Self {
        reason.to_owned().into()
    }
}
impl std::fmt::Display for RestoreStagingFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(&self.reason, f)
    }
}
impl std::fmt::Debug for RestoreStagingFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RestoreStagingFailure")
            .field("reason", &self.reason)
            .field("retains_logic", &self.retained_logic.is_some())
            .finish()
    }
}
impl std::error::Error for RestoreStagingFailure {}

/// A decoded save restored into a private host `GameLogic` plus the exact
/// process-global runtime bundle that map loading touched while staging it.
/// The bundle stays opaque until the single combined commit boundary below.
struct StagedRestoreWorld {
    campaign_state: Option<game_engine::System::CampaignManagerXferState>,
    native_map: super::map_native_admission::NativeMapCandidate,
    logic: crate::game_logic::GameLogic,
    info: SaveGameInfo,
    runtime_world: StagedHostRuntimeWorld,
    #[cfg(test)]
    shroud: generals_sim::shroud::ShroudSnapshot,
    /// Renderer-owned Drawable state decoded with the logical world.  It is
    /// queued only after the staged world has committed, then validated
    /// against the first fresh presentation topology by RenderPipeline.
    client_drawables: crate::save_load::snapshot::ClientDrawableWorldSnapshot,
    /// Decoded client state stays detached until the candidate world commits.
    game_client_archive: Option<crate::save_load::snapshot::GameClientArchive>,
    /// Native terrain effects stay detached until this candidate commits.
    terrain_visual: Option<crate::save_load::snapshot::PreparedTerrainVisual>,
    /// Immutable successful source map configuration receipt; not a second owner.
    map_water_configuration: Option<generals_sim::terrain::WaterGridState>,
    client_persist: crate::save_load::snapshot::WorldRuntimeSnapshot,
    camera_continuation: Option<NativeCameraContinuation>,
    owns_session_camera: bool,
    /// Driving-instance C++ ADC RNG state words captured at save time.
    /// The commit boundary restores the staged instance from these words
    /// rather than leaving it on the game-start seed. `[0; 6]` marks a
    /// pre-v22 save: keep that stream.
    logic_rng_seed_words: [u32; 6],
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SaveLoadEntry {
    Authority,
    UserInterface,
}

/// A staging error leaves the old match intact. An error after world install
/// requires the C++ GameState load-failure reset before the menu can render.
#[derive(Debug)]
pub(super) enum HostLoadFailure {
    Staging(String),
    Committed(String),
}

impl HostLoadFailure {
    fn requires_match_reset(&self) -> bool {
        matches!(self, Self::Committed(_))
    }

    fn into_message(self) -> String {
        match self {
            Self::Staging(message) | Self::Committed(message) => message,
        }
    }
}

/// Keep the window's persistent view, but retain the loaded map's filter
/// and both its base and effective FX lists. At boot the outgoing window
/// has no FX catalog. During restore it can still contain another map's FX.
fn inherit_window_view(
    previous: &mut crate::presentation_frame::SessionView,
    candidate: &mut crate::presentation_frame::SessionView,
) {
    let mut view = std::mem::take(previous);
    #[cfg(feature = "game_client")]
    {
        view.filter = std::mem::take(&mut candidate.filter);
        view.fx = std::mem::take(&mut candidate.fx);
    }
    *candidate = view;
}

/// Transfer only after staged restore preflight. The receiving window's
/// viewport is captured before moving its old SessionView out of the world.
/// Saved cameras and legacy pose-only saves both retain that same viewport.
fn admit_staged_session_view(
    receiver: &mut crate::presentation_frame::SessionView,
    candidate: &mut crate::presentation_frame::SessionView,
    owns_session_camera: bool,
) {
    let receiving_viewport = receiver.camera.viewport;
    if !owns_session_camera {
        let candidate_focus_previous = candidate.pending_focus_previous_target;
        let candidate_camera_settings = candidate.camera.settings;
        let candidate_camera_clip = candidate.camera.clip_policy;
        let candidate_camera_shake = candidate.camera.shake_policy;
        let candidate_camera_movement = candidate.camera.movement_policy;
        let candidate_camera_input = candidate.camera.input_policy;
        let candidate_scripted = std::mem::take(&mut candidate.scripted);
        inherit_window_view(receiver, candidate);
        candidate.pending_focus_previous_target = candidate_focus_previous;
        candidate.camera.settings = candidate_camera_settings;
        candidate.camera.clip_policy = candidate_camera_clip;
        candidate.camera.shake_policy = candidate_camera_shake;
        candidate.camera.movement_policy = candidate_camera_movement;
        candidate.camera.input_policy = candidate_camera_input;
        candidate.scripted = candidate_scripted;
    } else {
        // Native saves can replace camera continuation. INI content still
        // belongs to the receiving application.
        candidate.definitions = std::mem::take(&mut receiver.definitions);
    }
    // View dimensions belong to the receiving window, never to a saved world.
    // V2 may replace the complete camera continuation but not its viewport.
    candidate.pending_letterbox_visibility.clear();
    candidate.letterbox_visibility_delivered_since_present = false;
    candidate.camera.viewport = receiving_viewport;
    candidate.camera.rebuild_projection();
}

#[cfg(test)]
#[path = "host_authority/restore_viewport_owner_tests.rs"]
mod restore_viewport_owner_tests;

/// Definitions and their actual numeric-name namespace travel together into
/// a detached saved-world candidate. This borrow cannot select another world.
#[derive(Clone, Copy)]
pub(super) struct RestoreTemplateCatalog<'a> {
    source_world: &'a crate::game_logic::GameLogic,
    body_damage_baseline: crate::game_logic::body_damage_rules::BodyDamagePolicy,
    damage_fx_base: &'a game_engine::common::ini::ini_damage_fx::DamageFXStore,
    #[cfg(feature = "game_client")]
    fx_baseline: Option<&'a game_client::fx_list::FXListStore>,
    power_bar_baseline: game_engine::common::ini::ini_game_data::PowerBarRules,
    body_auto_particle_baseline: &'a game_engine::common::ini::ini_game_data::BodyAutoParticleRules,
    session_sell_percentage: f32,
    max_beacons_per_player: i32,
    /// Receiving application's pristine Upgrade.ini catalog. Map parsing starts
    /// from this ordered namespace and reapplies the saved map's overrides.
    upgrade_definition_base: &'a game_engine::common::system::upgrade::UpgradeCenter,
    lighting_baseline: &'a crate::game_logic::lighting_rules::LightingContentRules,
    static_lod_level: Option<game_engine::common::ini::ini_game_lod::StaticGameLODLevel>,
    use_trees: bool,
    dynamic_debris_skip_mask: u32,
    roads_baseline: &'a game_engine::common::ini::ini_road::TerrainRoadCollection,
    combat_bonus_baseline: &'a game_engine::common::ini::ini_game_data::CombatBonusRules,
    tunnel_capacity_base: i32,
    templates: &'a std::collections::HashMap<String, crate::game_logic::ThingTemplate>,
    player_templates: &'a Option<game_engine::common::rts::player_template::PlayerTemplateStore>,
    multiplayer_definitions:
        &'a Option<Arc<game_engine::common::ini::ini_multiplayer::MultiplayerSettings>>,
    modules:
        &'a Option<game_engine::common::thing::receiving_module_content::ReceivingModuleContent>,
    object_definitions: &'a Option<crate::assets::ReceivingObjectDefinitions>,
    locomotors: &'a Option<game_engine::common::ini::ini_locomotor::LocomotorStore>,
    baseline: Option<&'a std::collections::HashMap<String, crate::game_logic::ThingTemplate>>,
}

impl<'a> RestoreTemplateCatalog<'a> {
    pub(super) fn from_world(world: &'a crate::game_logic::GameLogic) -> Self {
        Self {
            source_world: world,
            templates: &world.templates,
            modules: &world.receiving_module_content,
            player_templates: &world.player_template_definitions,
            multiplayer_definitions: &world.multiplayer_definitions,
            object_definitions: &world.receiving_object_definitions,
            locomotors: &world.locomotor_definition_base,
            baseline: world.receiving_template_baseline_map(),
            lighting_baseline: world.lighting_rules_baseline(),
            static_lod_level: world.current_static_lod_level(),
            use_trees: world.current_map_tree_setting(),
            dynamic_debris_skip_mask: world.current_dynamic_debris_skip_mask(),
            roads_baseline: world.terrain_road_baseline(),
            combat_bonus_baseline: world.combat_bonus_baseline(),
            tunnel_capacity_base: world.tunnel_capacity_base,
            body_damage_baseline: world.body_damage_baseline(),
            damage_fx_base: &world.damage_fx_base,
            #[cfg(feature = "game_client")]
            fx_baseline: world.fx_baseline(),
            power_bar_baseline: world.power_bar_baseline(),
            body_auto_particle_baseline: world.body_auto_particle_baseline(),
            session_sell_percentage: world.session_sell_percentage,
            max_beacons_per_player: world.max_beacons_per_player,
            upgrade_definition_base: &world.upgrade_definition_base,
        }
    }
}

impl CnCGameEngine {
    /// Reserve the next receiving identity without touching the live world.
    #[inline]
    pub(super) fn next_native_world_epoch(&self) -> u64 {
        let next = self.host_direct_visual_world_epoch.wrapping_add(1);
        if next == 0 { 1 } else { next }
    }
    pub(super) fn commit_native_world_epoch(&mut self, epoch: u64) {
        debug_assert_eq!(epoch, self.next_native_world_epoch());
        #[cfg(feature = "game_client")]
        {
            self.control_bar.clear_observer_target_owned();
            self.pending_bar_inputs.clear();
        }
        #[cfg(gpui_menu_native)]
        { self.build_plans = Default::default(); }
        self.host_direct_visual_world_epoch = epoch;
        // Same-size reloads can have the same clock and different terrain.
        self.world_environment = Default::default();
        self.autosave_clock = Default::default();
        self.native_display.reset_world(epoch);
    }
    #[cfg(feature = "game_client")]
    pub(super) fn discard_receiving_world_candidate(
        &mut self,
        world: &mut crate::game_logic::GameLogic,
        candidate: &mut super::map_native_admission::NativeMapCandidate,
    ) -> Result<(), String> {
        use crate::game_logic::NativeMapAdmission;
        if candidate.retirement_failed() {
            return Err("native candidate destructor previously failed; retry prohibited".into());
        }
        let policy = super::native_view_effects::receiving_native_drawable_policy_for(world);
        let mut retirement = game_client::core::game_client::NativeParticleRetirementService;
        let mut attempt = candidate
            .attempt(
                self.render_pipeline.borrow_native_draw_services(),
                &mut self.graphics_system,
                self.current_player_id,
                policy,
                &mut retirement,
                super::map_native_admission::receiving_candidate_audio(&self.subsystem_manager),
            )?
            .with_pristine_bones(self.application_assets.as_ref());
        world
            .destroy_all_objects_immediate_with_effects_checked(&mut attempt.effects())
            .map_err(|error| error.to_string())?;
        attempt.discard_attempt()
    }

    #[cfg(not(feature = "game_client"))]
    pub(super) fn discard_receiving_world_candidate(
        &mut self,
        world: &mut crate::game_logic::GameLogic,
        candidate: &mut super::map_native_admission::NativeMapCandidate,
    ) -> Result<(), String> {
        world
            .destroy_all_objects_immediate_with_effects_checked(&mut Default::default())
            .map_err(|error| error.to_string())?;
        // This build owns only the detached CPU/audio payload, no Drawable.
        *candidate = Default::default();
        Ok(())
    }

    fn reject_logical_restore_candidate(
        manager: &mut SaveFileManager,
        mut world: crate::game_logic::GameLogic,
        reason: String,
    ) -> String {
        match world.destroy_all_objects_immediate_with_effects_checked(&mut Default::default()) {
            Ok(()) => reason,
            Err(failure) => {
                manager.retain_rejected_logical_world(Box::new(world));
                format!("{reason}; logical candidate cleanup: {failure}")
            }
        }
    }
    fn reject_receiving_world_candidate(
        &mut self,
        mut world: crate::game_logic::GameLogic,
        mut candidate: super::map_native_admission::NativeMapCandidate,
    ) -> Result<(), String> {
        match self.discard_receiving_world_candidate(&mut world, &mut candidate) {
            Ok(()) => Ok(()),
            Err(reason) => {
                self.rejected_native_worlds.retain(
                    Some(Box::new(world)),
                    candidate,
                    reason.clone(),
                );
                Err(reason)
            }
        }
    }
    fn retain_staging_failure(
        &mut self,
        failure: RestoreStagingFailure,
        candidate: super::map_native_admission::NativeMapCandidate,
    ) -> String {
        let RestoreStagingFailure {
            reason,
            retained_logic,
        } = failure;
        if retained_logic.is_some() {
            self.rejected_native_worlds
                .retain(retained_logic, candidate, reason.clone());
        }
        reason
    }

    /// Begin a new transient direct-visual world identity.
    ///
    /// This is deliberately separate from durable world/save identity.  A
    /// successful world replacement reconstructs client Drawables, while a
    /// failed staged/load attempt must leave the active associations valid.
    #[inline]
    pub(super) fn host_advance_direct_visual_world_epoch(&mut self) {
        self.commit_native_world_epoch(self.next_native_world_epoch());
    }

    /// Wave 935/936: intentional immutable GameLogic borrow boundary.
    /// Wave 936: sole-authority surface honesty lock (apply_* + split-borrow adapters only).
    #[inline]
    pub(super) fn host_game_logic(&self) -> &crate::game_logic::GameLogic {
        &self.game_logic
    }

    /// Wave 935: intentional mutable GameLogic borrow boundary.
    #[inline]
    pub(super) fn host_game_logic_mut(&mut self) -> &mut crate::game_logic::GameLogic {
        &mut self.game_logic
    }
}

mod residuals;
mod restore_stage;
mod save_load_ui;

#[cfg(test)]
#[path = "host_authority/staged_restore_tests.rs"]
mod staged_restore_tests;

#[cfg(test)]
#[path = "fixed_step_boundary_tests.rs"]
mod fixed_step_boundary_tests;

#[cfg(test)]
#[path = "native_team_preflight_tests.rs"]
mod native_team_preflight_tests;

#[cfg(test)]
#[path = "camera_rule_stage_tests.rs"]
mod camera_rule_stage_tests;

#[cfg(test)]
#[path = "camera_startup_handoff_tests.rs"]
mod camera_startup_handoff_tests;

#[cfg(test)]
#[path = "host_authority/ocl_stage_tests.rs"]
mod ocl_stage_tests;

// Opt-in RuntimeHostBridge acceptance on the actual live Engine/window.
#[cfg(feature = "game_client")]
#[path = "host_authority/camera_window_gate.rs"]
mod camera_window_gate;

#[cfg(test)]
#[path = "host_authority/initial_skirmish_owner_tests.rs"]
mod initial_skirmish_owner_tests;

#[cfg(test)]
#[path = "host_authority/saved_mode_owner_tests.rs"]
mod saved_mode_owner_tests;

#[cfg(test)]
#[path = "host_authority/native_fade_owner_tests.rs"]
mod native_fade_owner_tests;

#[cfg(all(
    feature = "internal",
    feature = "game_client",
    not(target_arch = "wasm32")
))]
#[path = "host_authority/terminal_load_owner_probe.rs"]
pub(super) mod terminal_load_owner_probe;

#[cfg(all(
    feature = "internal",
    feature = "game_client",
    not(target_arch = "wasm32")
))]
#[path = "host_authority/reset_drawable_owner_probe.rs"]
pub(super) mod reset_drawable_owner_probe;
