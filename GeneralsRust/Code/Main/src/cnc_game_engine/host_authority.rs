#![allow(unused_imports, unused_variables, dead_code)]
#[cfg(feature = "renderer")]
use super::*;
use super::NativeCameraContinuation;
use super::runtime_world_stage::{HostRuntimeWorldStage, StagedHostRuntimeWorld};
use crate::save_load::{SaveFileManager, SaveFileType, SaveGameInfo};
use std::sync::Arc;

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
    #[cfg(feature = "renderer")]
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
    client_persist: restore_stage::StagedView,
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

/// Startup's worker owns admitted rules and script/filter results; the app
/// retains its actual view pose/HAG owner until subsequent map bootstrap.
fn admit_startup_candidate_view(
    previous: &mut crate::presentation_frame::SessionView,
    candidate: &mut crate::presentation_frame::SessionView,
) {
    let (candidate_visibility, candidate_visibility_delivered) =
        candidate.take_letterbox_visibility_output();
    let candidate_focus_previous = candidate.pending_focus_previous_target;
    let candidate_camera_settings = candidate.camera.settings;
    let candidate_camera_clip = candidate.camera.clip_policy;
    let candidate_camera_shake = candidate.camera.shake_policy;
    let candidate_camera_movement = candidate.camera.movement_policy;
    let candidate_camera_input = candidate.camera.input_policy;
    let candidate_scripted = std::mem::take(&mut candidate.scripted);
    let candidate_client_random = candidate.client_random.clone();
    inherit_window_view(previous, candidate);
    candidate.pending_letterbox_visibility = candidate_visibility;
    candidate.letterbox_visibility_delivered_since_present = candidate_visibility_delivered;
    candidate.pending_focus_previous_target = candidate_focus_previous;
    candidate.camera.settings = candidate_camera_settings;
    candidate.camera.clip_policy = candidate_camera_clip;
    candidate.camera.shake_policy = candidate_camera_shake;
    candidate.camera.movement_policy = candidate_camera_movement;
    candidate.camera.input_policy = candidate_camera_input;
    candidate.scripted = candidate_scripted;
    candidate.client_random = candidate_client_random;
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

/// The candidate can borrow a large logical snapshot and particle archive
/// while taking ownership of client state that may survive the commit.
struct RestoreArchive<'a> {
    snapshot: &'a crate::save_load::WorldSnapshot,
    save_info: SaveGameInfo,
    saved_game_mode: Option<i32>,
    campaign_state: Option<&'a game_engine::System::CampaignManagerXferState>,
    game_client_archive: Option<crate::save_load::snapshot::GameClientArchive>,
    terrain_visual_archive: Option<crate::save_load::snapshot::TerrainVisualArchive>,
    particle_system_archive: Option<&'a generals_particles::archive::ParticleSystemManagerArchive>,
}

/// The receiving window supplies the application and camera policy together.
/// Its live pose, viewport and effective map overrides stay untouched.
struct RestoreReceiver<'a> {
    services: &'a gamelogic::system::engine_stores::WorldServices,
    camera: &'a crate::presentation_frame::camera::SessionCamera,
}

impl<'a> RestoreReceiver<'a> {
    fn from_world(world: &'a crate::game_logic::GameLogic) -> Self {
        Self {
            services: &world.services.world_services,
            camera: &world.view.session_view.camera,
        }
    }
}

/// Resolve immutable definitions through their owning world. Keep only
/// values that can be supplied independently during map admission.
struct RestoreBaseline<'a> {
    source: &'a crate::game_logic::GameLogic,
    receiver: RestoreReceiver<'a>,
    templates: &'a std::collections::HashMap<String, crate::game_logic::ThingTemplate>,
    upgrade_definition_base: &'a game_engine::common::system::upgrade::UpgradeCenter,
    ocl: Arc<generals_sim::object_creation_list::ObjectCreationListDefinitions>,
    armor: Option<&'a Arc<generals_sim::armor::ArmorDefinitions>>,
    session_sell_percentage: f32,
    max_beacons_per_player: i32,
    static_lod_level: Option<game_engine::common::ini::ini_game_lod::StaticGameLODLevel>,
    dynamic_debris_skip_mask: u32,
}

impl<'a> RestoreBaseline<'a> {
    fn from_world(world: &'a crate::game_logic::GameLogic) -> Self {
        Self {
            source: world,
            receiver: RestoreReceiver::from_world(world),
            templates: &world.definitions.templates,
            upgrade_definition_base: &world.definitions.map_definitions.upgrade_definition_base,
            ocl: world.ocl_application_definitions(),
            armor: world.current_armor_definitions(),
            session_sell_percentage: world.rules.combat_rules.session_sell_percentage,
            max_beacons_per_player: world.rules.combat_rules.max_beacons_per_player,
            static_lod_level: world.current_static_lod_level(),
            dynamic_debris_skip_mask: world.current_dynamic_debris_skip_mask(),
        }
    }
}

impl SaveFileManager {
    fn reject_logical_restore_candidate(
        &mut self,
        mut world: crate::game_logic::GameLogic,
        reason: String,
    ) -> String {
        match world.destroy_all_objects_immediate_with_effects_checked(&mut Default::default()) {
            Ok(()) => reason,
            Err(failure) => {
                self.retain_rejected_logical_world(Box::new(world));
                format!("{reason}; logical candidate cleanup: {failure}")
            }
        }
    }
}

#[cfg(feature = "renderer")]
impl CnCGameEngine {
    /// Reserve the next receiving identity without touching the live world.
    #[inline]
    pub(super) fn next_native_world_epoch(&self) -> u64 {
        let next = self.render.host_direct_visual_world_epoch.wrapping_add(1);
        if next == 0 { 1 } else { next }
    }
    pub(super) fn commit_native_world_epoch(&mut self, epoch: u64) {
        debug_assert_eq!(epoch, self.next_native_world_epoch());
        #[cfg(feature = "game_client")]
        {
            self.control.control_bar.clear_observer_target_owned();
            self.orders.pending_button_orders.clear();
        }
        #[cfg(gpui_menu_native)]
        { self.orders.build_plans = Default::default(); }
        self.render.host_direct_visual_world_epoch = epoch;
        // Same-size reloads can have the same clock and different terrain.
        self.effects.reset_world();
        self.saves.autosave_clock = Default::default();
        self.application.native_display.reset_world(epoch);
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
                self.render.render_pipeline.borrow_native_draw_services(),
                &mut self.render.graphics_system,
                self.current_player_id,
                policy,
                &mut retirement,
                super::map_native_admission::receiving_candidate_audio(&self.application.subsystem_manager),
            )?
            .with_pristine_bones(self.application.application_assets.as_ref());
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

    fn reject_receiving_world_candidate(
        &mut self,
        mut world: crate::game_logic::GameLogic,
        mut candidate: super::map_native_admission::NativeMapCandidate,
    ) -> Result<(), String> {
        match self.discard_receiving_world_candidate(&mut world, &mut candidate) {
            Ok(()) => Ok(()),
            Err(reason) => {
                self.transition.rejected_native_worlds.retain(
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
            self.transition.rejected_native_worlds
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

    /// Intentional immutable GameLogic borrow boundary.
    /// Sole-authority surface honesty lock (apply_* + split-borrow adapters only).
    #[inline]
    pub(super) fn host_game_logic(&self) -> &crate::game_logic::GameLogic {
        self.game_logic.host()
    }

    /// Intentional mutable GameLogic borrow boundary.
    #[inline]
    pub(super) fn host_game_logic_mut(&mut self) -> &mut crate::game_logic::GameLogic {
        self.game_logic.host_mut()
    }
}

#[cfg(feature = "renderer")]
mod residuals;
#[cfg(feature = "renderer")]
mod native_install;
mod restore_stage;
#[cfg(feature = "renderer")]
mod save_load_ui;

#[cfg(all(test, feature = "renderer"))]
#[path = "host_authority/staged_restore_tests.rs"]
mod staged_restore_tests;

#[cfg(all(test, feature = "renderer"))]
#[path = "fixed_step_boundary_tests.rs"]
mod fixed_step_boundary_tests;

#[cfg(all(test, feature = "renderer"))]
#[path = "native_team_preflight_tests.rs"]
mod native_team_preflight_tests;

#[cfg(all(test, feature = "renderer"))]
#[path = "camera_rule_stage_tests.rs"]
mod camera_rule_stage_tests;

#[cfg(all(test, feature = "renderer"))]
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

#[cfg(all(test, feature = "renderer"))]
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
