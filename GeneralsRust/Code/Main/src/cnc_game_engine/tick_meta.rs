//! Immutable per-tick simulation metadata and ordered client-to-sim feedback
//! queue used to decouple `GameClient` / `RenderPipeline` from live `GameLogic`.
use super::CnCGameEngine;
use crate::game_logic::{GameLogic, ObjectId};
use crate::platform::MonotonicInstant as Instant;
use crate::presentation_frame::{PresentationFrame, ScenePublication};
use game_engine::common::audio::AudioSubmissionLocality;
use game_engine::common::fast_hash::FxHashMap;
use game_engine::common::ini::TimeOfDay;
use std::sync::Arc;

/// Ordered side-effect / acknowledgment message sent from the main/render
/// thread back to the simulation owner.
///
/// In single-threaded mode `drain_sim_feedback` applies these immediately at
/// phase boundaries; when `SimWorker` is enabled the exact same enum crosses a
/// channel and drains at the start of each simulation tick.
#[derive(Debug, Clone)]
pub(in crate::cnc_game_engine) enum SimFeedback {
    #[cfg(feature = "game_client")]
    AckSecondMaterialPass {
        object_id: ObjectId,
        expected: f32,
    },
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
    publication: Arc<ScenePublication>,
    viewer: u32,
    #[cfg(feature = "game_client")]
    pub(super) materials: Option<super::presentation_materials::MaterialBatch>,
    #[cfg(feature = "game_client")]
    pub visual_time: Result<game_client::core::game_client::NativeVisualTime, String>,
    #[cfg(feature = "game_client")]
    pub drawable_policy: game_client::core::game_client::ReceivingDrawablePolicy,
    #[cfg(feature = "game_client")]
    pub terrain: Option<Arc<super::native_frame_receiver::PublishedTerrain>>,
    #[cfg(feature = "game_client")]
    pub waypoint_paths: crate::presentation_frame::waypoint_overlay::WaypointSnapshot,
}

impl PublishedTickMeta {
    /// Multiple match instances and even two captures of the same world can
    /// share a frame number. The publication survives Arc::make_mut on the
    /// client frame without retaining a roster or a live simulation.
    pub(super) fn matches(&self, frame: &PresentationFrame, epoch: u64) -> bool {
        self.epoch == epoch
            && self.frame == frame.frame.0
            && self.viewer == frame.local.player_id
            && Arc::ptr_eq(&self.publication, &frame.publication)
    }
}

#[cfg(feature = "game_client")]
impl PublishedTickMeta {
    pub(super) fn radar_owner(&self) -> &Arc<()> {
        &self.publication.radar_owner
    }

    pub(super) fn take_materials(
        meta: &mut Arc<Self>,
        frame: &PresentationFrame,
        epoch: u64,
    ) -> Option<super::presentation_materials::MaterialBatch> {
        if !meta.matches(frame, epoch) {
            return None;
        }
        meta.materials.as_ref()?;
        Arc::make_mut(meta).materials.take()
    }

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
        self.terrain.is_some()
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
) -> Result<PublishedTickMeta, String> {
    // Validate before draining one-shot UI output.
    if pres.frame.0 != logic.timing.frame
        || pres.local.player_id != current_player_id
        || !Arc::ptr_eq(
            &pres.publication.radar_owner,
            &logic.radar().owner_identity(),
        )
    {
        return Err("Cannot publish native metadata for a different scene, viewer or tick".into());
    }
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

    let (letterbox_visibility, letterbox_delivered_synchronously) =
        logic.view.session_view.take_letterbox_visibility_output();

    let radar_terrain_average_z = logic.radar().terrain_average_z();

    #[cfg(feature = "game_client")]
    let waypoint_paths = if include_decoupled_render_snapshots {
        crate::presentation_frame::waypoint_overlay::WaypointSnapshot::capture(
            logic,
            pres.objects.iter().map(|object| object.id),
        )
    } else {
        Default::default()
    };
    #[cfg(not(feature = "game_client"))]
    let _ = include_decoupled_render_snapshots;

    Ok(PublishedTickMeta {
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
        publication: Arc::clone(&pres.publication),
        viewer: current_player_id,
        #[cfg(feature = "game_client")]
        materials: None,
        #[cfg(feature = "game_client")]
        visual_time,
        #[cfg(feature = "game_client")]
        drawable_policy,
        #[cfg(feature = "game_client")]
        terrain: include_decoupled_render_snapshots.then(|| {
            Arc::new(super::native_frame_receiver::PublishedTerrain::capture(
                logic,
            ))
        }),
        #[cfg(feature = "game_client")]
        waypoint_paths,
    })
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
            meta.matches(frame, self.render.host_direct_visual_world_epoch)
                && meta.has_render_snapshot()
        })
    }

    pub(in crate::cnc_game_engine) fn capture_published_tick_meta(
        &mut self,
        pres: &crate::presentation_frame::PresentationFrame,
    ) -> Result<PublishedTickMeta, String> {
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
        )
    }

    pub(in crate::cnc_game_engine) fn push_sim_feedback(&mut self, feedback: SimFeedback) {
        self.simulation.sim_feedback.push_back(feedback);
    }

    pub(in crate::cnc_game_engine) fn drain_sim_feedback(&mut self) {
        if self
            .simulation
            .sim_worker
            .as_ref()
            .is_some_and(|w| w.is_in_flight())
        {
            return;
        }
        while let Some(item) = self.simulation.sim_feedback.pop_front() {
            apply_sim_feedback_item(&mut self.game_logic, item);
        }
    }
}

#[cfg(all(test, feature = "game_client"))]
#[test]
fn published_waypoint_overlay_keeps_the_receiving_worlds_enemy_goal() {
    use crate::game_logic::{KindOf, Player, Team, ThingTemplate};
    use crate::presentation_frame::{PresentationFrame, waypoint_overlay};
    use glam::Vec3;

    fn publish(goal: Vec3) -> (ObjectId, PublishedTickMeta) {
        let mut world = GameLogic::new();
        for (index, team) in [(0, Team::USA), (1, Team::China)] {
            let mut player = Player::new(index, team, "Player", index == 0);
            player.alliance_team = index as i32;
            world.add_player(player);
        }
        assert!(world.select_local_player(Some(0)));
        let mut spawn = |name: &str, team, owner, position, kind| {
            let mut template = ThingTemplate::new(name);
            template.set_health(100.0);
            template.add_kind_of(kind);
            world.definitions.templates.insert(name.into(), template);
            let id = world.create_object(name, team, position).unwrap();
            let actor = world.host_object_mut(id).unwrap();
            actor.owner_player_id = Some(owner);
            actor.sensors.vision.vision_range = 60.;
            id
        };
        let outpost = spawn(
            "Listener",
            Team::USA,
            0,
            Vec3::ZERO,
            KindOf::RevealsEnemyPaths,
        );
        let enemy = spawn("Opponent", Team::China, 1, Vec3::X, KindOf::Vehicle);
        world.selection.selected_objects = vec![outpost];
        world
            .host_object_mut(enemy)
            .unwrap()
            .unit_ai_runtime
            .set_machine_goal_position(goal);
        let frame = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
        let expected = waypoint_overlay::capture(&world, false, Some(enemy));
        assert_eq!(expected.len(), 1);
        let meta =
            capture_published_tick_meta_from_logic(&mut world, &frame, 1, 0, false, true).unwrap();
        assert_eq!(meta.waypoint_paths.paths(false, Some(enemy)), expected);
        (enemy, meta)
    }

    let (enemy, first) = publish(Vec3::X * 40.);
    let (peer_enemy, peer) = publish(Vec3::Z * 70.);
    assert_eq!(enemy, peer_enemy);
    for (meta, goal) in [(&first, Vec3::X * 40.), (&peer, Vec3::Z * 70.)] {
        assert!(meta.waypoint_paths.paths(false, None).is_empty());
        assert_eq!(
            meta.waypoint_paths.paths(false, Some(enemy))[0].goals,
            [goal]
        );
    }
}

#[cfg(all(test, feature = "game_client"))]
#[test]
fn worker_materials_only_drain_for_their_own_publication() {
    let mut world = GameLogic::new();
    let mut peer = GameLogic::new();
    let frame = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
    let next = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
    let capture = |logic: &mut GameLogic, viewer| {
        capture_published_tick_meta_from_logic(logic, &frame, 1, viewer, false, true)
    };
    assert!(capture(&mut peer, 0).is_err());
    assert!(capture(&mut world, 1).is_err());
    let mut meta = capture(&mut world, 0).unwrap();
    meta.materials = Some(Ok(Vec::new()));
    let mut meta = Arc::new(meta);
    assert!(PublishedTickMeta::take_materials(&mut meta, &next, 1).is_none());
    assert!(PublishedTickMeta::take_materials(&mut meta, &frame, 2).is_none());
    assert!(matches!(
        PublishedTickMeta::take_materials(&mut meta, &frame, 1),
        Some(Ok(_))
    ));
    assert!(PublishedTickMeta::take_materials(&mut meta, &frame, 1).is_none());
}
