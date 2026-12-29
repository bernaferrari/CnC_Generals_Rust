//! Owned effect adapters and ordered replay batches for running
//! `GameLogic::begin_native_logic_tick` on `SimWorker`.
//!
//! Design invariants:
//! - Zero process statics: every adapter and batch is owned by a single tick job.
//! - Real `NativeRendererViewEffects` runs directly on `SimWorker` because
//!   `NativeDrawableWorld`, `NativeDrawWorld`, and `GraphicsSystem` are all `Send`.
//! - Terrain writes, audio receipts/queued events, and UI mutations are recorded
//!   strictly in simulation order and replayed once on the main thread when the
//!   tick lands.

use super::CnCGameEngine;
use crate::game_logic::{
    AmbientAudioRetryObservation, NativeAudioEffects, NativeTerrainEffects,
    NativeTerrainUnitMove, ScriptPopupMessageRequest, ScriptUiEffects,
    audio_dispatch_impl::AdmittedAudioRequest,
};
use crate::lock_or_recover;
use game_engine::common::audio::{
    AudioEventInfo, AudioEventRts, AudioInstance, AudioManager, AudioSubmissionLocality,
    audio_event_rts::AudioEventSelection, script_policy::ScriptAudioPolicy,
};
use game_engine::common::message_stream::ReceivingRankScienceUi;
use generals_sim::scripting::world::ScriptAudioRequest;
use generals_sim::terrain::{TerrainHeightChange, WaterGridState};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// A blast can start hundreds of identical death sounds. Only share file
/// probes within this tick. Each event still consumes its own random draws,
/// applies policy and reaches the mixer in the original order.
struct TickAudioSelection<'a> {
    source: &'a mut dyn AudioEventSelection,
    files: &'a mut HashMap<String, bool>,
}

impl AudioEventSelection for TickAudioSelection<'_> {
    fn index(&mut self, logical: bool, count: usize) -> usize {
        self.source.index(logical, count)
    }

    fn real(&mut self, low: f32, high: f32) -> f32 {
        self.source.real(low, high)
    }

    fn localized_file_exists(&mut self, path: &str) -> bool {
        if let Some(&found) = self.files.get(path) {
            return found;
        }
        let found = self.source.localized_file_exists(path);
        self.files.insert(path.to_owned(), found);
        found
    }
}

/// Owned twin of `NativeAudioService` usable on `SimWorker`.
pub(in crate::cnc_game_engine) struct SimAudioAdapter {
    device: Arc<Mutex<AudioManager>>,
    instance: AudioInstance,
    localized_files: HashMap<String, bool>,
    existing_receipts: Vec<u32>,
    pub(crate) new_receipts: Vec<u32>,
    pub(crate) queued_events: Vec<AdmittedAudioRequest>,
}

impl SimAudioAdapter {
    pub(in crate::cnc_game_engine) fn new(
        device: Arc<Mutex<AudioManager>>,
        instance: AudioInstance,
        existing_receipts: Vec<u32>,
    ) -> Self {
        Self {
            device,
            instance,
            localized_files: HashMap::new(),
            existing_receipts,
            new_receipts: Vec::new(),
            queued_events: Vec::new(),
        }
    }

    fn is_playback_receipt(handle: u32) -> bool {
        (1000..0xFFFF_FFF0).contains(&handle)
    }

    fn record(&mut self, handle: u32) {
        if Self::is_playback_receipt(handle) {
            self.existing_receipts.push(handle);
            self.new_receipts.push(handle);
        }
    }

    pub(in crate::cnc_game_engine) fn audio_parts(
        &self,
    ) -> (Arc<Mutex<AudioManager>>, AudioInstance) {
        (Arc::clone(&self.device), self.instance.clone())
    }

    pub(in crate::cnc_game_engine) fn take_outputs(&mut self) -> (Vec<u32>, Vec<AdmittedAudioRequest>) {
        self.localized_files.clear();
        // record() already made each receipt visible to subsequent requests.
        // Only ownership of the newly recorded batch moves to the host.
        (std::mem::take(&mut self.new_receipts), std::mem::take(&mut self.queued_events))
    }
}

#[cfg(all(test, feature = "game_client"))]
#[test]
fn burst_shares_only_localization_checks_until_the_next_tick() {
    use game_engine::common::audio::audio_event_rts::ST_GLOBAL;

    #[derive(Default)]
    struct Probe {
        paths: Vec<String>,
        choices: usize,
        draws: usize,
    }
    impl AudioEventSelection for Probe {
        fn index(&mut self, _: bool, _: usize) -> usize {
            self.choices += 1;
            0
        }
        fn real(&mut self, low: f32, _: f32) -> f32 {
            self.draws += 1;
            low
        }
        fn localized_file_exists(&mut self, path: &str) -> bool {
            self.paths.push(path.to_owned());
            path.contains("attack")
        }
    }

    let mut manager = AudioManager::new();
    manager.init();
    manager.register_audio_event_info(AudioEventInfo {
        audio_name: "Burst".into(),
        type_field: ST_GLOBAL,
        sounds: vec!["impact".into()],
        attack_sounds: vec!["attack".into()],
        decay_sounds: vec!["decay".into()],
        ..Default::default()
    });
    let mut audio = SimAudioAdapter::new(
        Arc::new(Mutex::new(manager)),
        AudioInstance::default(),
        Vec::new(),
    );
    let mut probe = Probe::default();
    let play = |audio: &mut SimAudioAdapter, probe: &mut Probe| {
        audio.submit_fx_sound(
            "Burst", None, None, &AudioSubmissionLocality::without_player(), probe,
            &ScriptAudioPolicy::default(),
        ).unwrap();
    };
    play(&mut audio, &mut probe);
    let first = probe.paths.clone();
    assert_eq!(first.len(), 3);
    let rng = (probe.choices, probe.draws);
    assert!(rng.0 >= 2 && rng.1 >= 3);
    play(&mut audio, &mut probe);
    assert_eq!(probe.paths, first);
    assert_eq!((probe.choices, probe.draws), (2 * rng.0, 2 * rng.1));
    audio.take_outputs();
    play(&mut audio, &mut probe);
    assert_eq!(probe.paths[3..], first);
}

#[cfg(test)]
#[test]
fn resuming_audio_does_not_reinsert_the_previous_ticks_receipts() {
    let mut audio = SimAudioAdapter::new(
        Arc::new(Mutex::new(AudioManager::new())),
        AudioInstance::default(),
        vec![1000],
    );
    audio.record(1001);
    audio.record(0);
    assert_eq!(audio.take_outputs().0, [1001]);
    audio.record(1002);
    assert_eq!(audio.take_outputs().0, [1002]);
    assert!(audio.take_outputs().0.is_empty());
    assert_eq!(audio.existing_receipts, [1000, 1001, 1002]);
}

impl NativeAudioEffects for SimAudioAdapter {
    fn audio_event_info(&self, name: &str) -> Option<AudioEventInfo> {
        self.device
            .lock()
            .ok()?
            .find_audio_event_info(name)
            .map(|info| (*info).clone())
    }

    fn needs_external_music_receipts(&self, track: &str) -> bool {
        self.device.lock().map_or(true, |device| {
            device.has_other_music_handle(track, &self.existing_receipts)
        })
    }

    fn music_track_completed(
        &mut self,
        track: &str,
        number_of_times: i32,
        additional_handles: &[u32],
    ) -> Result<bool, String> {
        let device = self
            .device
            .lock()
            .map_err(|_| "receiving native music device poisoned".to_owned())?;
        Ok(
            device.has_owned_music_track_completed(track, number_of_times, &self.existing_receipts)
                || device.has_owned_music_track_completed(
                    track,
                    number_of_times,
                    additional_handles,
                ),
        )
    }

    fn accepts_audio_device(&self, device: &Arc<Mutex<AudioManager>>) -> bool {
        Arc::ptr_eq(device, &self.device)
    }

    fn ambient_retry_frames(&mut self) -> Option<u32> {
        self.device
            .lock()
            .ok()
            .map(|device| device.get_audio_settings().drawable_ambient_frames)
    }

    fn ambient_retry_observation(
        &mut self,
        object_id: u32,
        name: &str,
    ) -> Option<AmbientAudioRetryObservation> {
        let device = self.device.lock().ok()?;
        let is_playing = device.is_owned_named_event_playing_for_object(
            object_id,
            name,
            &self.existing_receipts,
        );
        let is_permanent = (!is_playing).then(|| {
            device
                .find_audio_event_info(name)
                .map(|info| info.is_permanent_sound())
                .unwrap_or(true)
        });
        Some(AmbientAudioRetryObservation {
            is_playing,
            is_permanent,
        })
    }

    fn script_audio(
        &mut self,
        request: ScriptAudioRequest<'_>,
        policy: &ScriptAudioPolicy,
        additional_handles: &[u32],
    ) -> Result<(), String> {
        match request {
            ScriptAudioRequest::SetVolume { .. } => {
                for event in &mut self.queued_events {
                    event.refresh_script_bus(policy.volumes);
                }
            }
            ScriptAudioRequest::Pause(_) => self.queued_events.retain(|event| event.stop),
            _ => {}
        }
        let mut owned = self.existing_receipts.clone();
        owned.extend_from_slice(additional_handles);
        let mut device = lock_or_recover(&self.device);
        match request {
            ScriptAudioRequest::StopMusic { fade } => device.stop_music_for_handles(&owned, fade),
            ScriptAudioRequest::SetVolume { .. } => {
                device.refresh_owned_script_volumes(&owned, policy.volumes)
            }
            ScriptAudioRequest::NamedVolume { name, volume } if !name.is_empty() && volume != -1. => {
                device.adjust_owned_playing_volume(&owned, name, volume)
            }
            ScriptAudioRequest::NamedVolume { .. } => {}
            ScriptAudioRequest::RemoveNamed(name) => {
                device.remove_owned_playing_audio(name, &owned)
            }
            ScriptAudioRequest::RemoveDisabled => device.remove_owned_disabled_audio(&owned),
            ScriptAudioRequest::Pause(affect) => device.pause_owned_audio(&owned, affect),
            ScriptAudioRequest::Resume(affect) => device.resume_owned_audio(&owned, affect),
        }
        Ok(())
    }

    fn submit_selected_audio(
        &mut self,
        event: &AudioEventRts,
        locality: &AudioSubmissionLocality,
        selection: &mut dyn AudioEventSelection,
        policy: &ScriptAudioPolicy,
    ) -> Result<(), String> {
        let handle = {
            let mut device = lock_or_recover(&self.device);
            let mut selection = TickAudioSelection {
                source: selection,
                files: &mut self.localized_files,
            };
            let Some(mut prepared) =
                device.prepare_audio_event_for_instance(event, &mut selection, &self.instance)?
            else {
                return Ok(());
            };
            prepared.admit_script_policy(policy);
            device.add_prepared_audio_event_with_locality(&prepared, locality)
        };
        self.record(handle);
        Ok(())
    }

    fn add_prepared_audio_event(
        &mut self,
        event: &AudioEventRts,
        locality: &AudioSubmissionLocality,
    ) {
        let handle = lock_or_recover(&self.device)
            .add_prepared_audio_event_for_instance(event, locality, &self.instance);
        self.record(handle);
    }

    #[cfg(feature = "game_client")]
    fn submit_fx_sound(
        &mut self,
        name: &str,
        position: Option<&glam::Vec3>,
        player: Option<i32>,
        locality: &AudioSubmissionLocality,
        selection: &mut dyn AudioEventSelection,
        policy: &ScriptAudioPolicy,
    ) -> Result<(), String> {
        let handle = {
            let mut audio = lock_or_recover(&self.device);
            game_client::fx_list::submit_sound_fx_with_policy(
                name,
                position,
                player,
                &mut audio,
                Some(&self.instance),
                locality,
                &mut TickAudioSelection {
                    source: selection,
                    files: &mut self.localized_files,
                },
                policy,
            )?
        };
        self.record(handle);
        Ok(())
    }

    #[cfg(feature = "game_client")]
    fn native_ambient(
        &mut self,
    ) -> Option<&mut dyn game_client::drawable::drawable::NativeAmbientAudio> {
        Some(self)
    }

    fn add_audio_event(&mut self, event: &AudioEventRts, locality: &AudioSubmissionLocality) {
        let handle = lock_or_recover(&self.device)
            .add_audio_event_for_instance(event, locality, &self.instance);
        self.record(handle);
    }
}

#[cfg(feature = "game_client")]
impl game_client::drawable::drawable::NativeAmbientAudio for SimAudioAdapter {
    fn restart_ambient(
        &mut self,
        drawable: &mut game_client::drawable::drawable::BasicDrawable,
        state: generals_sim::object::BodyDamageType,
        time_of_day: game_client::system::TimeOfDay,
        _instance: &AudioInstance,
        locality: &AudioSubmissionLocality,
        policy: &ScriptAudioPolicy,
    ) -> Result<(), String> {
        let mut audio = lock_or_recover(&self.device);
        drawable.start_ambient_sound_for_state_with_audio_policy(
            state,
            time_of_day,
            false,
            &mut audio,
            &self.instance,
            locality,
            Some(policy),
        )
    }
}

/// Ordered terrain write emitted during a `SimWorker` logic tick.
pub(in crate::cnc_game_engine) enum RecordedTerrainOp {
    UnitMoved {
        unit: NativeTerrainUnitMove,
        frame: u32,
    },
    OversizeTerrain(i32),
    RemoveForConstruction {
        position: [f32; 3],
        major: f32,
        minor: f32,
        is_box: bool,
        angle: f32,
    },
    PlacementBib {
        object: u32,
        transform: glam::Mat4,
        major: f32,
        minor: f32,
        is_box: bool,
    },
    RetainPlacementBibs(Vec<u32>),
    ClearPlacementBibs,
    AddWaterVelocity {
        x: f32,
        y: f32,
        velocity: f32,
        preferred_height: f32,
    },
    AddScorch {
        location: [f32; 3],
        radius: f32,
        kind: i32,
    },
    AcceptedHeight(TerrainHeightChange),
    AcceptedHeights(Vec<TerrainHeightChange>),
    WaterState(WaterGridState),
}

/// Records all write-only `NativeTerrainEffects` calls in exact simulation order.
#[cfg(feature = "game_client")]
#[derive(Default)]
pub(in crate::cnc_game_engine) struct RecordedTerrainEffects<'a> {
    pub(crate) trees: Option<&'a mut game_client::terrain::TreeStand>,
    pub(crate) ops: Vec<RecordedTerrainOp>,
}

#[cfg(feature = "game_client")]
impl NativeTerrainEffects for RecordedTerrainEffects<'_> {
    fn simulation_trees(&mut self) -> Option<&mut game_client::terrain::TreeStand> {
        self.trees.as_deref_mut()
    }

    fn unit_moved(&mut self, unit: NativeTerrainUnitMove, frame: u32) {
        if let Some(trees) = self.simulation_trees() {
            trees.unit_moved(unit.tree_collision_unit(), frame);
        } else {
            self.ops.push(RecordedTerrainOp::UnitMoved { unit, frame });
        }
    }

    fn oversize_terrain(&mut self, amount: i32) {
        self.ops.push(RecordedTerrainOp::OversizeTerrain(amount));
    }

    fn remove_for_construction(
        &mut self,
        position: [f32; 3],
        major: f32,
        minor: f32,
        is_box: bool,
        angle: f32,
    ) {
        if let Some(trees) = self.simulation_trees() {
            game_client::terrain::terrain_visual::TerrainVisualImpl::clear_construction_trees(
                trees, position, major, minor, is_box, angle,
            );
        }
        self.ops.push(RecordedTerrainOp::RemoveForConstruction {
            position,
            major,
            minor,
            is_box,
            angle,
        });
    }

    fn placement_bib(
        &mut self,
        object: u32,
        transform: glam::Mat4,
        major: f32,
        minor: f32,
        is_box: bool,
    ) {
        self.ops.push(RecordedTerrainOp::PlacementBib {
            object,
            transform,
            major,
            minor,
            is_box,
        });
    }

    fn retain_placement_bibs(&mut self, owners: &[u32]) {
        self.ops
            .push(RecordedTerrainOp::RetainPlacementBibs(owners.to_vec()));
    }

    fn clear_placement_bibs(&mut self) {
        self.ops.push(RecordedTerrainOp::ClearPlacementBibs);
    }

    fn add_water_velocity(&mut self, x: f32, y: f32, velocity: f32, preferred_height: f32) {
        self.ops.push(RecordedTerrainOp::AddWaterVelocity {
            x,
            y,
            velocity,
            preferred_height,
        });
    }

    fn add_scorch(&mut self, location: [f32; 3], radius: f32, kind: i32) {
        self.ops.push(RecordedTerrainOp::AddScorch {
            location,
            radius,
            kind,
        });
    }

    fn accepted_height(&mut self, change: TerrainHeightChange) {
        self.ops.push(RecordedTerrainOp::AcceptedHeight(change));
    }

    fn accepted_heights(&mut self, changes: &[TerrainHeightChange]) {
        self.ops
            .push(RecordedTerrainOp::AcceptedHeights(changes.to_vec()));
    }

    fn water_state(&mut self, state: &WaterGridState) {
        self.ops.push(RecordedTerrainOp::WaterState(state.clone()));
    }
}

/// Ordered UI mutation emitted during a `SimWorker` logic tick.
pub(in crate::cnc_game_engine) enum RecordedUiOp {
    RankScienceEvent(ReceivingRankScienceUi),
    AddNamedTimer {
        name: String,
        text: String,
        countdown: bool,
    },
    RemoveNamedTimer(String),
    ShowNamedTimerDisplay(bool),
    ObserveNamedTimerCounters(HashMap<String, i32>),
    CameoFlash {
        command_button_name: String,
        flash_count: i32,
    },
    HudMessage {
        text: String,
        logic_frame: u32,
    },
    PopupMessage(ScriptPopupMessageRequest),
    AdmitCommandHintClientFrame(Option<u32>),
    CommandHint {
        attack: bool,
        position: glam::Vec3,
        source: u32,
        eligible: bool,
    },
    SetCampaignVictorious(bool),
    MarkControlBarDirty,
    WeatherVisible(bool),
    CreateWinLoseWindow(String),
    DestroyWinLoseWindow,
    CloseGameWindows,
    FlushWindowCallbacks,
    Letterbox {
        enabled: bool,
        replay: bool,
        game_ending: bool,
    },
}

/// Records `ScriptUiEffects` mutations on `SimWorker` using immutable snapshots
/// for the rare read queries (`game_text`, `placement_preview_pending`, menu audio receipts).
pub(in crate::cnc_game_engine) struct RecordedUiEffects {
    #[cfg(feature = "game_client")]
    game_text: Arc<std::sync::RwLock<game_client::game_text::GameText>>,
    placement_preview_pending: bool,
    menu_audio_device: Option<Arc<Mutex<AudioManager>>>,
    menu_audio_receipts: Vec<u32>,
    pub(crate) ops: Vec<RecordedUiOp>,
}

impl RecordedUiEffects {
    pub(in crate::cnc_game_engine) fn new(
        #[cfg(feature = "game_client")]
        game_text: Arc<std::sync::RwLock<game_client::game_text::GameText>>,
        placement_preview_pending: bool,
        menu_audio_device: Option<Arc<Mutex<AudioManager>>>,
        menu_audio_receipts: Vec<u32>,
    ) -> Self {
        Self {
            #[cfg(feature = "game_client")]
            game_text,
            placement_preview_pending,
            menu_audio_device,
            menu_audio_receipts,
            ops: Vec::new(),
        }
    }
}

impl ScriptUiEffects for RecordedUiEffects {
    fn game_text(&mut self, key: &str) -> generals_sim::GameLogicResult<String> {
        #[cfg(feature = "game_client")]
        {
            Ok(crate::write_or_recover(&self.game_text).fetch_owned(key))
        }
        #[cfg(not(feature = "game_client"))]
        {
            let _ = key;
            Err(generals_sim::GameLogicError::Configuration(
                "script text requires receiving GameText".into(),
            ))
        }
    }

    fn rank_science_event(&mut self, event: ReceivingRankScienceUi) {
        self.ops.push(RecordedUiOp::RankScienceEvent(event));
    }

    fn visit_owned_menu_audio_receipts(
        &self,
        visit: &mut dyn FnMut(&Arc<Mutex<AudioManager>>, &[u32]),
    ) {
        if let Some(device) = &self.menu_audio_device {
            visit(device, &self.menu_audio_receipts);
        }
    }

    fn add_named_timer(&mut self, name: &str, text: &str, countdown: bool) {
        self.ops.push(RecordedUiOp::AddNamedTimer {
            name: name.to_owned(),
            text: text.to_owned(),
            countdown,
        });
    }

    fn remove_named_timer(&mut self, name: &str) {
        self.ops
            .push(RecordedUiOp::RemoveNamedTimer(name.to_owned()));
    }

    fn show_named_timer_display(&mut self, show: bool) {
        self.ops.push(RecordedUiOp::ShowNamedTimerDisplay(show));
    }

    fn observe_named_timer_counters(&mut self, counters: HashMap<String, i32>) {
        self.ops
            .push(RecordedUiOp::ObserveNamedTimerCounters(counters));
    }

    fn cameo_flash(&mut self, command_button_name: &str, flash_count: i32) {
        self.ops.push(RecordedUiOp::CameoFlash {
            command_button_name: command_button_name.to_owned(),
            flash_count,
        });
    }

    fn hud_message(&mut self, text: &str, logic_frame: u32) {
        self.ops.push(RecordedUiOp::HudMessage {
            text: text.to_owned(),
            logic_frame,
        });
    }

    fn placement_preview_pending(&self) -> bool {
        self.placement_preview_pending
    }

    fn popup_message(
        &mut self,
        popup: &ScriptPopupMessageRequest,
    ) -> generals_sim::GameLogicResult<()> {
        self.ops.push(RecordedUiOp::PopupMessage(popup.clone()));
        Ok(())
    }

    fn admit_command_hint_client_frame(&mut self, frame: Option<u32>) {
        self.ops
            .push(RecordedUiOp::AdmitCommandHintClientFrame(frame));
    }

    fn command_hint(&mut self, attack: bool, position: glam::Vec3, source: u32, eligible: bool) {
        self.ops.push(RecordedUiOp::CommandHint {
            attack,
            position,
            source,
            eligible,
        });
    }

    fn set_campaign_victorious(&mut self, victorious: bool) -> generals_sim::GameLogicResult<()> {
        self.ops
            .push(RecordedUiOp::SetCampaignVictorious(victorious));
        Ok(())
    }

    fn mark_control_bar_dirty(&mut self) {
        self.ops.push(RecordedUiOp::MarkControlBarDirty);
    }

    fn has_cinematic_input(&self) -> bool {
        false
    }

    fn weather_visible(&mut self, visible: bool) {
        self.ops.push(RecordedUiOp::WeatherVisible(visible));
    }

    fn create_win_lose_window(
        &mut self,
        layout_filename: &str,
    ) -> generals_sim::GameLogicResult<()> {
        self.ops
            .push(RecordedUiOp::CreateWinLoseWindow(layout_filename.to_owned()));
        Ok(())
    }

    fn destroy_win_lose_window(&mut self) -> generals_sim::GameLogicResult<()> {
        self.ops.push(RecordedUiOp::DestroyWinLoseWindow);
        Ok(())
    }

    fn close_game_windows(&mut self) -> generals_sim::GameLogicResult<()> {
        self.ops.push(RecordedUiOp::CloseGameWindows);
        Ok(())
    }

    fn flush_window_callbacks(&mut self) -> generals_sim::GameLogicResult<()> {
        self.ops.push(RecordedUiOp::FlushWindowCallbacks);
        Ok(())
    }

    fn letterbox(
        &mut self,
        _camera: &mut crate::presentation_frame::camera::SessionCamera,
        enabled: bool,
        replay: bool,
        _upgrade_source: game_engine::common::thing::receiving_module_content::UpgradeTooltipSource<
            '_,
        >,
        game_ending: bool,
    ) {
        self.ops.push(RecordedUiOp::Letterbox {
            enabled,
            replay,
            game_ending,
        });
    }
}

#[cfg(all(test, feature = "game_client"))]
#[test]
fn worker_terrain_borrows_live_trees_and_defers_render_writes_in_order() {
    let mut trees = game_client::terrain::TreeStand::default();
    let source = std::ptr::from_ref(&trees);
    let mut recorder = RecordedTerrainEffects { trees: Some(&mut trees), ops: Vec::new() };
    assert_eq!(source, std::ptr::from_ref(recorder.simulation_trees().unwrap()));
    recorder.oversize_terrain(3);
    recorder.oversize_terrain(1);
    assert!(matches!(recorder.ops.as_slice(),
        [RecordedTerrainOp::OversizeTerrain(3), RecordedTerrainOp::OversizeTerrain(1)]));
}

/// Complete ordered batch of side effects recorded during one `SimWorker` tick.
#[derive(Default)]
pub(in crate::cnc_game_engine) struct RecordedEffectBatch {
    pub(crate) terrain_ops: Vec<RecordedTerrainOp>,
    #[cfg(feature = "game_client")]
    pub(crate) surface_impacts: Vec<generals_sim::environment::blast::SurfaceImpact>,
    #[cfg(feature = "game_client")]
    pub(crate) retire_tracks: Vec<generals_presentation::draw::NativeTerrainTrackBinding>,
    pub(crate) ui_ops: Vec<RecordedUiOp>,
    pub(crate) audio_receipts: Vec<u32>,
    pub(crate) audio_queued_events: Vec<AdmittedAudioRequest>,
}

#[cfg(feature = "game_client")]
impl RecordedEffectBatch {
    /// Account for the large terrain payloads as well as the operation arrays.
    pub(super) fn queued_bytes(&self) -> usize {
        use std::mem::size_of_val;
        let mut bytes = size_of_val(self.terrain_ops.as_slice())
            + size_of_val(self.surface_impacts.as_slice())
            + self.surface_impacts.iter().map(|hit| hit.extra_bytes()).sum::<usize>()
            + size_of_val(self.retire_tracks.as_slice())
            + size_of_val(self.ui_ops.as_slice())
            + size_of_val(self.audio_receipts.as_slice())
            + size_of_val(self.audio_queued_events.as_slice());
        for op in &self.terrain_ops {
            bytes += match op {
                RecordedTerrainOp::AcceptedHeights(rows) => size_of_val(rows.as_slice()),
                RecordedTerrainOp::RetainPlacementBibs(ids) => size_of_val(ids.as_slice()),
                RecordedTerrainOp::WaterState(state) => {
                    state.height_deltas.capacity() * size_of::<((i32, i32), f32)>()
                        + state.mesh_motion.capacity()
                            * size_of::<((i32, i32), generals_sim::terrain::WaterGridMeshMotion)>()
                }
                _ => 0,
            };
        }
        bytes
    }
}

impl CnCGameEngine {
    /// Replay terrain, audio receipts/events, and UI mutations on the main thread
    /// strictly in the order emitted by `SimWorker`.
    pub(in crate::cnc_game_engine) fn replay_recorded_effects(
        &mut self,
        batch: RecordedEffectBatch,
    ) {
        #[cfg(feature = "game_client")]
        self.effects.world_environment.enqueue_impacts(batch.surface_impacts);
        // 1. Terrain writes and deferred track retirements strictly in order.
        #[cfg(feature = "game_client")]
        if (!batch.terrain_ops.is_empty() || !batch.retire_tracks.is_empty())
            && let Some(terrain) = self.render.render_pipeline.native_terrain_mut()
        {
            for binding in &batch.retire_tracks {
                let _ = terrain.retire_terrain_track(binding);
            }
            for op in batch.terrain_ops {
                match op {
                    RecordedTerrainOp::UnitMoved { unit, frame } => {
                        NativeTerrainEffects::unit_moved(terrain, unit, frame);
                    }
                    RecordedTerrainOp::OversizeTerrain(amount) => {
                        NativeTerrainEffects::oversize_terrain(terrain, amount);
                    }
                    RecordedTerrainOp::RemoveForConstruction {
                        position,
                        major,
                        minor,
                        is_box,
                        angle,
                    } => {
                        terrain.clear_construction_props(position, major, minor, is_box, angle);
                    }
                    RecordedTerrainOp::PlacementBib {
                        object,
                        transform,
                        major,
                        minor,
                        is_box,
                    } => {
                        NativeTerrainEffects::placement_bib(
                            terrain, object, transform, major, minor, is_box,
                        );
                    }
                    RecordedTerrainOp::RetainPlacementBibs(owners) => {
                        NativeTerrainEffects::retain_placement_bibs(terrain, &owners);
                    }
                    RecordedTerrainOp::ClearPlacementBibs => {
                        NativeTerrainEffects::clear_placement_bibs(terrain);
                    }
                    RecordedTerrainOp::AddWaterVelocity {
                        x,
                        y,
                        velocity,
                        preferred_height,
                    } => {
                        NativeTerrainEffects::add_water_velocity(
                            terrain,
                            x,
                            y,
                            velocity,
                            preferred_height,
                        );
                    }
                    RecordedTerrainOp::AddScorch {
                        location,
                        radius,
                        kind,
                    } => {
                        NativeTerrainEffects::add_scorch(terrain, location, radius, kind);
                    }
                    RecordedTerrainOp::AcceptedHeight(change) => {
                        NativeTerrainEffects::accepted_height(terrain, change);
                    }
                    RecordedTerrainOp::AcceptedHeights(changes) => {
                        NativeTerrainEffects::accepted_heights(terrain, &changes);
                    }
                    RecordedTerrainOp::WaterState(state) => {
                        NativeTerrainEffects::water_state(terrain, &state);
                    }
                }
            }
        }

        // 2. Audio receipts and queued script-bus events.
        if !batch.audio_receipts.is_empty() || !batch.audio_queued_events.is_empty() {
            if let Some(audio) = self
                .application.subsystem_manager
                .get_mut::<crate::subsystem_manager::AudioManagerSubsystem>()
            {
                audio.extend_audio_receipts_and_queued(batch.audio_receipts, Vec::new());
            }
        }

        self.queue_admitted_game_logic_audio(batch.audio_queued_events);

        // 3. UI mutations strictly in order through `NativeScriptUi`.
        #[cfg(feature = "game_client")]
        if !batch.ui_ops.is_empty() {
            let receiving_callback_observation = self.receiving_control_bar_callback_observation();
            let window_manager_owner = self.control.game_client.window_manager_owner();
            let mut script_window_messages = Vec::new();
            let (
                client_frame,
                snow,
                _presence,
                command_hints,
                script_window_effects,
                script_window_stream,
                script_game_text,
            ) = self
                .control.game_client
                .split_frame_snow_drawable_script_ui_and_hints(&mut script_window_messages);
            let mut ui = super::control_bar_viewport::NativeScriptUi::new(
                snow,
                &mut self.control.control_bar,
                window_manager_owner,
            )
            .with_game_text(script_game_text)
            .with_window_effects(
                {
                    let mut effects = script_window_effects;
                    effects.admit_control_bar_callback_observation(receiving_callback_observation);
                    effects
                },
                script_window_stream,
            )
            .with_command_hints(command_hints, client_frame.frame())
            .with_menu_audio_receipts(&self.sound.menu_audio);
            for op in batch.ui_ops {
                match op {
                    RecordedUiOp::RankScienceEvent(event) => ui.rank_science_event(event),
                    RecordedUiOp::AddNamedTimer {
                        name,
                        text,
                        countdown,
                    } => ui.add_named_timer(&name, &text, countdown),
                    RecordedUiOp::RemoveNamedTimer(name) => ui.remove_named_timer(&name),
                    RecordedUiOp::ShowNamedTimerDisplay(show) => ui.show_named_timer_display(show),
                    RecordedUiOp::ObserveNamedTimerCounters(counters) => {
                        ui.observe_named_timer_counters(counters)
                    }
                    RecordedUiOp::CameoFlash {
                        command_button_name,
                        flash_count,
                    } => ui.cameo_flash(&command_button_name, flash_count),
                    RecordedUiOp::HudMessage { text, logic_frame } => {
                        ui.hud_message(&text, logic_frame)
                    }
                    RecordedUiOp::PopupMessage(popup) => {
                        if let Err(error) = ui.popup_message(&popup) {
                            log::warn!("Recorded popup replay failed: {error}");
                        }
                    }
                    RecordedUiOp::AdmitCommandHintClientFrame(frame) => {
                        ui.admit_command_hint_client_frame(frame);
                    }
                    RecordedUiOp::CommandHint {
                        attack,
                        position,
                        source,
                        eligible,
                    } => ui.command_hint(attack, position, source, eligible),
                    RecordedUiOp::SetCampaignVictorious(victorious) => {
                        if let Err(error) = ui.set_campaign_victorious(victorious) {
                            log::warn!("Recorded campaign victory replay failed: {error}");
                        }
                    }
                    RecordedUiOp::MarkControlBarDirty => ui.mark_control_bar_dirty(),
                    RecordedUiOp::WeatherVisible(visible) => ui.weather_visible(visible),
                    RecordedUiOp::CreateWinLoseWindow(layout) => {
                        if let Err(error) = ui.create_win_lose_window(&layout) {
                            log::warn!("Recorded create_win_lose_window replay failed: {error}");
                        }
                    }
                    RecordedUiOp::DestroyWinLoseWindow => {
                        if let Err(error) = ui.destroy_win_lose_window() {
                            log::warn!("Recorded destroy_win_lose_window replay failed: {error}");
                        }
                    }
                    RecordedUiOp::CloseGameWindows => {
                        if let Err(error) = ui.close_game_windows() {
                            log::warn!("Recorded close_game_windows replay failed: {error}");
                        }
                    }
                    RecordedUiOp::FlushWindowCallbacks => {
                        if let Err(error) = ui.flush_window_callbacks() {
                            log::warn!("Recorded flush_window_callbacks replay failed: {error}");
                        }
                    }
                    RecordedUiOp::Letterbox {
                        enabled,
                        replay,
                        game_ending,
                    } => {
                        let mut dummy_cam = crate::presentation_frame::camera::SessionCamera::default();
                        let upgrade_observer = self.game_logic.receiving_upgrade_tooltip_observer();
                        let upgrade_source = game_client::gui::gui_callbacks::control_bar_popup_description::UpgradeTooltipSource::Receiving(&upgrade_observer);
                        ui.letterbox(&mut dummy_cam, enabled, replay, upgrade_source, game_ending);
                    }
                }
            }
        }
    }
}
