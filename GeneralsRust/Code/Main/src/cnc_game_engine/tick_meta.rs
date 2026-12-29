//! Immutable per-tick simulation metadata and ordered client-to-sim feedback
//! queue used to decouple `GameClient` / `RenderPipeline` from live `GameLogic`.
use super::CnCGameEngine;
use crate::game_logic::{GameLogic, ObjectId};
use game_engine::common::audio::AudioSubmissionLocality;
use game_engine::common::fast_hash::FxHashMap;
use game_engine::common::ini::TimeOfDay;
use std::sync::Arc;
use crate::platform::MonotonicInstant as Instant;

/// Ordered side-effect / acknowledgment message sent from the main/render
/// thread back to the simulation owner.
///
/// In single-threaded mode `drain_sim_feedback` applies these immediately at
/// phase boundaries; when `SimWorker` is enabled the exact same enum crosses a
/// channel and drains at the start of each simulation tick.
#[derive(Debug, Clone)]
pub(in crate::cnc_game_engine) enum SimFeedback {
    #[cfg(feature = "game_client")]
    AckSecondMaterialPass { object_id: ObjectId, expected: f32 },
    SetTimeOfDay(TimeOfDay),
    CancelLookAt,
    AdmitHostGhostDraws(
        Vec<crate::game_logic::game_logic::world_objects::fog_ghosts::CommittedHostGhostDraw>,
    ),
}

/// Small immutable simulation snapshot accompanying each published
/// `PresentationFrame` so the client shell, drawable sync, and decoupled
/// renderer never borrow `GameLogic`.
#[derive(Clone)]
pub(in crate::cnc_game_engine) struct PublishedTickMeta {
    pub epoch: u64,
    pub frame: u32,
    pub completed_at: Instant,
    pub paused: bool,
    pub time_frozen: bool,
    pub draw_icon_ui: bool,
    pub lighting: crate::game_logic::lighting_rules::LightingContentRules,
    pub weather_is_snowy: bool,
    pub promotion_template: Option<String>,
    pub supply_box_value: i32,
    pub object_hotkey_group: FxHashMap<u32, i8>,
    pub beacon_captions: FxHashMap<ObjectId, String>,
    audio_locality_by_player: FxHashMap<i32, AudioSubmissionLocality>,
    pub default_audio_locality: AudioSubmissionLocality,
    pub letterbox_visibility: Vec<bool>,
    pub letterbox_delivered_synchronously: bool,
    pub radar_terrain_average_z: f32,
    pub radar_owner_identity: Arc<()>,
    #[cfg(feature = "game_client")]
    pub visual_time: Result<game_client::core::game_client::NativeVisualTime, String>,
    #[cfg(feature = "game_client")]
    pub drawable_policy: game_client::core::game_client::ReceivingDrawablePolicy,
    #[cfg(feature = "game_client")]
    pub terrain_logic: Arc<std::sync::RwLock<gamelogic::terrain::TerrainLogic>>,
    #[cfg(feature = "game_client")]
    pub particle_grid: Option<Arc<crate::game_logic::pathfinding::PathfindingGrid>>,
    #[cfg(feature = "game_client")]
    pub waypoint_paths_selected:
        Vec<crate::presentation_frame::waypoint_overlay::WaypointOverlayPath>,
}

#[cfg(feature = "game_client")]
impl PublishedTickMeta {
    pub(super) fn audio_locality(&self, player: i32) -> Option<AudioSubmissionLocality> {
        if player == -1 {
            Some(self.default_audio_locality)
        } else {
            self.audio_locality_by_player.get(&player).copied()
        }
    }

    pub(super) fn take_letterbox_output(meta: &mut Arc<Self>) -> (Vec<bool>, bool) {
        if meta.letterbox_visibility.is_empty() && !meta.letterbox_delivered_synchronously {
            return (Vec::new(), false);
        }
        let meta = Arc::make_mut(meta);
        (
            std::mem::take(&mut meta.letterbox_visibility),
            std::mem::take(&mut meta.letterbox_delivered_synchronously),
        )
    }

    pub(super) fn has_render_snapshot(&self) -> bool {
        // The grid and waypoint paths are captured together, including
        // for maps with an empty grid and no selected waypoints.
        self.particle_grid.is_some()
    }
}

/// Draw the lowest numbered control group when an object belongs to several.
pub(super) fn hotkey_groups(logic: &GameLogic, player_id: u32) -> FxHashMap<u32, i8> {
    let Some(player) = logic.get_player(player_id) else {
        return FxHashMap::default();
    };
    let squads = &player.hotkey_squads;
    let capacity = squads.iter().map(Vec::len).sum();
    let mut groups = FxHashMap::with_capacity_and_hasher(capacity, Default::default());
    for (group, ids) in (0_i8..).zip(squads) {
        for id in ids {
            groups.entry(id.0).or_insert(group);
        }
    }
    groups
}

pub(super) fn promotion_template(logic: &GameLogic) -> Option<&str> {
    logic.rules.motion_rules.enhanced().then_some(
        logic
            .view
            .session_view
            .definitions
            .rules
            .animation_name
            .as_str(),
    )
}

/// Standalone metadata capture callable from either the main thread or `SimWorker`.
pub(in crate::cnc_game_engine) fn capture_published_tick_meta_from_logic(
    logic: &mut GameLogic,
    pres: &crate::presentation_frame::PresentationFrame,
    epoch: u64,
    current_player_id: u32,
    game_paused: bool,
    include_decoupled_render_snapshots: bool,
    #[cfg(feature = "game_client")]
    cached_particle_grid: Option<Arc<crate::game_logic::pathfinding::PathfindingGrid>>,
) -> PublishedTickMeta {
    let mut audio_locality_by_player = FxHashMap::default();
    for player in &pres.players {
        let id = player.id as i32;
        audio_locality_by_player
            .entry(id)
            .or_insert_with(|| logic.receiving_audio_locality_for_player(id));
    }
    for direct in &pres.poses.direct_host_drawables {
        let player = direct
            .object
            .owner_player_id
            .map(|owner| owner as i32)
            .unwrap_or(-1);
        audio_locality_by_player
            .entry(player)
            .or_insert_with(|| logic.receiving_audio_locality_for_player(player));
    }
    let default_audio_locality = audio_locality_by_player
        .remove(&-1)
        .unwrap_or_else(|| logic.receiving_audio_locality_for_player(-1));
    let object_hotkey_group = hotkey_groups(logic, current_player_id);
    let promotion_template = promotion_template(logic).map(str::to_owned);

    #[cfg(feature = "game_client")]
    let time_frozen = super::native_visual_time::simulation_frozen(logic, game_paused);
    #[cfg(not(feature = "game_client"))]
    let time_frozen = game_paused;

    #[cfg(feature = "game_client")]
    let visual_time = super::native_visual_time::observe_receiving(logic, game_paused, None);
    #[cfg(feature = "game_client")]
    let drawable_policy = super::native_view_effects::receiving_native_drawable_policy_for(logic);

    let (letterbox_visibility, letterbox_delivered_synchronously) = logic
        .view.session_view
        .take_letterbox_visibility_output();

    let radar_terrain_average_z = logic.radar().terrain_average_z();
    let radar_owner_identity = logic.radar().owner_identity();

    #[cfg(feature = "game_client")]
    let (particle_grid, waypoint_paths_selected) = if include_decoupled_render_snapshots {
        // Reuse the cached `Arc<PathfindingGrid>` unless its wall count changed
        // (avoids cloning the entire grid every tick while SimWorker overlaps render).
        let grid = cached_particle_grid
            .filter(|g| g.wall_piece_count() == logic.pathfinding_system.grid.wall_piece_count())
            .unwrap_or_else(|| Arc::new(logic.pathfinding_system.grid.clone()));
        (
            Some(grid),
            crate::presentation_frame::waypoint_overlay::capture(logic, true, None),
        )
    } else {
        (None, Vec::new())
    };
    #[cfg(not(feature = "game_client"))]
    let _ = include_decoupled_render_snapshots;

    PublishedTickMeta {
        epoch,
        frame: logic.timing.frame,
        completed_at: Instant::now(),
        paused: logic.is_paused(),
        time_frozen,
        draw_icon_ui: logic.get_draw_icon_ui(),
        lighting: logic.lighting_rules().clone(),
        weather_is_snowy: logic.weather_state().is_snowy(),
        promotion_template,
        supply_box_value: logic.supply_box_value(),
        object_hotkey_group,
        beacon_captions: logic.mission.beacons.beacon_client.captions_snapshot(),
        audio_locality_by_player,
        default_audio_locality,
        letterbox_visibility,
        letterbox_delivered_synchronously,
        radar_terrain_average_z,
        radar_owner_identity,
        #[cfg(feature = "game_client")]
        visual_time,
        #[cfg(feature = "game_client")]
        drawable_policy,
        #[cfg(feature = "game_client")]
        terrain_logic: Arc::clone(logic.services.world_services.terrain()),
        #[cfg(feature = "game_client")]
        particle_grid,
        #[cfg(feature = "game_client")]
        waypoint_paths_selected,
    }
}

/// Apply an ordered batch of `SimFeedback` directly to a `GameLogic` instance.
pub(in crate::cnc_game_engine) fn apply_sim_feedback_item(
    logic: &mut GameLogic,
    item: SimFeedback,
) {
    match item {
        #[cfg(feature = "game_client")]
        SimFeedback::AckSecondMaterialPass {
            object_id,
            expected,
        } => {
            if let Some(object) = logic.host_object_mut(object_id) {
                object.acknowledge_second_material_pass(expected);
            }
        }
        SimFeedback::SetTimeOfDay(time_of_day) => {
            logic.set_receiving_time_of_day(time_of_day);
        }
        SimFeedback::CancelLookAt => {
            logic.player_camera_look_at_cancellation().cancel();
        }
        SimFeedback::AdmitHostGhostDraws(draws) => {
            logic.admit_host_ghost_draws(draws);
        }
    }
}

impl CnCGameEngine {
    /// Both simulation admission and retained draws require the same publication.
    /// A replacement map can reuse frame numbers, and a freshly seeded frame
    /// can precede the first capture of terrain and particle data.
    #[cfg(feature = "game_client")]
    pub(super) fn published_render_meta(&self) -> Option<&Arc<PublishedTickMeta>> {
        let frame = self.last_presentation_frame.as_ref()?;
        self.simulation.last_tick_meta.as_ref().filter(|meta| {
            meta.epoch == self.render.host_direct_visual_world_epoch
                && meta.frame == frame.frame.0
                && meta.has_render_snapshot()
        })
    }

    pub(in crate::cnc_game_engine) fn capture_published_tick_meta(
        &mut self,
        pres: &crate::presentation_frame::PresentationFrame,
    ) -> PublishedTickMeta {
        // The very first host publication must be usable while the next
        // step owns GameLogic. Waiting for a worker publication here would
        // make the full worker depend on a second publish-only worker tick.
        #[cfg(feature = "game_client")]
        let prepare_draw = self.full_tick_requested()
            && self.transition.current_state == super::GameState::InGame
            && self.live_multiplayer.is_none()
            && self.replay.seek_target.is_none()
            && self.host.golden_capture.is_none();
        #[cfg(not(feature = "game_client"))]
        let prepare_draw = false;
        capture_published_tick_meta_from_logic(
            &mut self.game_logic,
            pres,
            self.render.host_direct_visual_world_epoch,
            self.current_player_id,
            self.pause.game_paused,
            prepare_draw,
            #[cfg(feature = "game_client")]
            self.simulation.last_tick_meta.as_ref()
                .filter(|m| m.epoch == self.render.host_direct_visual_world_epoch)
                .and_then(|m| m.particle_grid.clone()),
        )
    }

    pub(in crate::cnc_game_engine) fn push_sim_feedback(&mut self, feedback: SimFeedback) {
        self.simulation.sim_feedback.push_back(feedback);
    }

    pub(in crate::cnc_game_engine) fn drain_sim_feedback(&mut self) {
        if self.simulation.sim_worker.as_ref().is_some_and(|w| w.is_in_flight()) {
            return;
        }
        while let Some(item) = self.simulation.sim_feedback.pop_front() {
            apply_sim_feedback_item(&mut self.game_logic, item);
        }
    }
}
