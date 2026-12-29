//! Borrow the existing application audio service only at a native operation root.
//! No lock spans a simulation walk: legacy callbacks may submit other audio.
use game_engine::common::audio::audio_event_rts::AudioType;
use game_engine::common::audio::{AudioEventRts, AudioInstance, AudioManager, AudioSubmissionLocality};
use std::sync::{Arc, Mutex};

use crate::lock_or_recover;

impl super::CnCGameEngine {
    pub(super) fn play_receiving_ui_cue(&mut self, name: &str, player: Option<u32>) {
        use crate::game_logic::NativeAudioEffects;

        let player = player.map_or(-1, |id| id as i32);
        let world = self.game_logic.host_mut();
        let locality = world.receiving_audio_locality_for_player(player);
        if let Some(mut audio) = NativeAudioService::receiving(&mut self.application.subsystem_manager) {
            let mut event = AudioEventRts::with_event_name(name);
            event.set_player_index(player);
            let mut selection = crate::game_logic::SessionAudioSelection {
                logic: &world.timing.logic_random,
                audio: &mut world.view.session_view.audio_random,
            };
            if let Err(error) = audio.submit_selected_audio(
                &event,
                &locality,
                &mut selection,
                world.queued_audio_events.policy(),
            ) {
                log::debug!("Could not submit receiving UI cue {name:?}: {error}");
            }
        }
    }
}

pub(crate) struct NativeAudioService<'a> {
    device: &'a Arc<Mutex<AudioManager>>,
    instance: &'a AudioInstance,
    receipts: &'a mut Vec<u32>,
    queued_events: &'a mut Vec<crate::game_logic::audio_dispatch_impl::AdmittedAudioRequest>,
}
impl<'a> NativeAudioService<'a> {
    pub(crate) fn receiving(
        subsystems: &'a mut crate::subsystem_manager::SubsystemManager,
    ) -> Option<Self> {
        let (device, instance, receipts, queued_events) = subsystems
            .get_mut::<crate::subsystem_manager::AudioManagerSubsystem>()?
            .receiving_audio_parts()?;
        Some(Self {
            device,
            instance,
            receipts,
            queued_events,
        })
    }
    fn is_playback_receipt(handle: u32) -> bool {
        (1000..0xFFFF_FFF0).contains(&handle)
    }

    fn record(&mut self, handle: u32) {
        if Self::is_playback_receipt(handle) {
            self.receipts.push(handle);
        }
    }

    /// ScriptEngine.cpp:9290–9307 restarts the saved track for the local player.
    fn resume_saved_music(
        &mut self,
        world: &mut crate::game_logic::GameLogic,
    ) -> Result<(), String> {
        // Loading music is issued by MenuAudio, outside the script receipts.
        // Complete the handoff even if this save has no playable track.
        let mut device = self
            .device
            .lock()
            .map_err(|_| "receiving native music device poisoned".to_owned())?;
        device.stop_music_for_instance(self.instance);
        let Some((interpreter, player)) = world.script_interpreter().zip(world.local_player_id())
        else {
            return Ok(());
        };
        let track = interpreter.current_track_name();
        if track.is_empty() {
            return Ok(());
        }

        let locality = world.receiving_audio_locality_for_player(player as i32);
        let mut selection = crate::game_logic::SessionAudioSelection {
            logic: &world.timing.logic_random,
            audio: &mut world.view.session_view.audio_random,
        };
        let Some(info) = device
            .find_audio_event_info(&track)
            .filter(|info| info.sound_type == AudioType::Music)
        else {
            log::warn!("Saved music track {track:?} is unavailable on the receiving device");
            return Ok(());
        };
        let mut event = AudioEventRts::with_event_name(&track);
        event.admit_instance(self.instance);
        event.set_player_index(player as i32);
        event.set_volume(info.volume);
        event.set_audio_event_info(info);
        let Some(mut event) = device.prepare_audio_event_with_selection(&event, &mut selection)?
        else {
            return Ok(());
        };
        event.admit_script_policy(world.queued_audio_events.policy());
        let handle = device.add_prepared_audio_event_with_locality(&event, &locality);
        drop(device);
        if Self::is_playback_receipt(handle) {
            log::info!("Restoring saved music {track:?} for player {player} (handle {handle})");
        } else {
            log::debug!("Saved music {track:?} was not admitted (status {handle})");
        }
        self.record(handle);
        Ok(())
    }

    pub(super) fn receiver(&mut self) -> &mut dyn crate::game_logic::NativeAudioEffects {
        self
    }

    pub(super) fn update_with_view(
        &mut self,
        world: &crate::game_logic::GameLogic,
        observation: game_engine::common::audio::game_audio::AudioViewObservation,
        visible: &mut dyn FnMut(&game_engine::common::audio::audio_event_rts::Coord3D) -> bool,
    ) {
        if let Ok(mut device) = self.device.lock() {
            device.refresh_receiving_object_audio_positions(self.receipts, |id, identity| {
                let object = world.host_object(crate::game_logic::ObjectId(id))?;
                if identity.as_ptr() != Arc::as_ptr(&object.display.visual_draw_identity_token) {
                    return None;
                }
                let position = object.get_position();
                Some((
                    game_engine::common::audio::audio_event_rts::Coord3D {
                        x: position.x,
                        y: position.z,
                        z: position.y,
                    },
                    object.owner_player_id.map_or(-1, |player| player as i32),
                ))
            });
            let local_player = world.local_player_id();
            device.update_with_receiving_view(observation, visible, self.instance, &mut |position| {
                local_player.is_none_or(|player| {
                    world.receiving_audio_cell_shroud_clear(
                        player as i32,
                        glam::Vec3::new(position.x, position.z, position.y),
                    )
                })
            });
        }
    }
}

/// EVA keeps its playback handle in the receiving speaker. The shared device
/// remains a real native service, while admission and receipts belong here.
#[cfg(feature = "game_client")]
pub(super) struct NativeEvaPlayback<'a> {
    pub(super) service: Option<NativeAudioService<'a>>,
    pub(super) locality: AudioSubmissionLocality,
    pub(super) selection:
        &'a mut dyn game_engine::common::audio::audio_event_rts::AudioEventSelection,
}

#[cfg(feature = "game_client")]
impl game_client::eva::EvaPlayback for NativeEvaPlayback<'_> {
    fn is_playing(&mut self, handle: u32) -> bool {
        if handle == 0 {
            return false;
        }
        self.service.as_ref().is_some_and(|service| {
            service
                .device
                .lock()
                .ok()
                .is_some_and(|audio| audio.is_currently_playing(handle))
        })
    }

    fn play_speech(&mut self, event: &AudioEventRts) -> u32 {
        let Some(service) = self.service.as_mut() else {
            return 0;
        };
        // EVA owns a non-positional speech event; its player and flags are
        // copied into the receiving device's event without a global resolver.
        let mut speech = AudioEventRts::with_event_name(event.get_event_name());
        if event.player_index >= 0 {
            speech.set_player_index(event.player_index);
        }
        speech.set_should_fade(event.should_fade());
        speech.set_is_logical_audio(event.get_is_logical_audio());
        speech.set_uninterruptable(event.is_uninterruptable());
        speech.admit_instance(service.instance);
        if event.has_caller_volume() {
            speech.set_volume(event.volume);
        }
        let handle = {
            let Ok(mut device) = service.device.lock() else {
                return 0;
            };
            if let Some(info) = device.find_audio_event_info(speech.get_event_name()) {
                speech.set_audio_event_info(info);
            }
            device.add_audio_event_with_locality_and_selection(
                &speech,
                &self.locality,
                self.selection,
            )
        };
        service.record(handle);
        handle
    }
}
impl crate::game_logic::NativeAudioEffects for NativeAudioService<'_> {
    fn audio_event_info(&self, name: &str) -> Option<game_engine::common::audio::AudioEventInfo> {
        self.device
            .lock()
            .ok()?
            .find_audio_event_info(name)
            .map(|info| (*info).clone())
    }

    fn needs_external_music_receipts(&self, track: &str) -> bool {
        self.device.lock().map_or(true, |device| {
            device.has_other_music_handle(track, self.receipts)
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
        Ok(device.has_owned_music_track_completed(track, number_of_times, self.receipts)
            || device.has_owned_music_track_completed(track, number_of_times, additional_handles))
    }

    fn accepts_audio_device(&self, device: &Arc<Mutex<AudioManager>>) -> bool {
        Arc::ptr_eq(device, self.device)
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
    ) -> Option<crate::game_logic::AmbientAudioRetryObservation> {
        let device = self.device.lock().ok()?;
        let is_playing =
            device.is_owned_named_event_playing_for_object(object_id, name, self.receipts);
        let is_permanent = (!is_playing).then(|| {
            device
                .find_audio_event_info(name)
                .map(|info| info.is_permanent_sound())
                .unwrap_or(true)
        });
        Some(crate::game_logic::AmbientAudioRetryObservation {
            is_playing,
            is_permanent,
        })
    }

    fn script_audio(
        &mut self,
        request: generals_sim::scripting::world::ScriptAudioRequest<'_>,
        policy: &game_engine::common::audio::script_policy::ScriptAudioPolicy,
        additional_handles: &[u32],
    ) -> Result<(), String> {
        use generals_sim::scripting::world::ScriptAudioRequest as Request;
        match request {
            Request::SetVolume { .. } => {
                for event in &mut *self.queued_events {
                    event.refresh_script_bus(policy.volumes);
                }
            }
            Request::Pause(_) => self.queued_events.retain(|event| event.stop),
            _ => {}
        }
        let mut owned = self.receipts.clone();
        owned.extend_from_slice(additional_handles);
        let mut device = lock_or_recover(self.device);
        match request {
            Request::StopMusic { fade } => device.stop_music_for_handles(&owned, fade),
            Request::SetVolume { .. } => {
                device.refresh_owned_script_volumes(&owned, policy.volumes)
            }
            Request::NamedVolume { name, volume } if !name.is_empty() && volume != -1. => {
                device.adjust_owned_playing_volume(&owned, name, volume)
            }
            Request::NamedVolume { .. } => {}
            Request::RemoveNamed(name) => device.remove_owned_playing_audio(name, &owned),
            Request::RemoveDisabled => device.remove_owned_disabled_audio(&owned),
            Request::Pause(affect) => device.pause_owned_audio(&owned, affect),
            Request::Resume(affect) => device.resume_owned_audio(&owned, affect),
        }
        Ok(())
    }

    fn submit_selected_audio(
        &mut self,
        event: &AudioEventRts,
        locality: &AudioSubmissionLocality,
        selection: &mut dyn game_engine::common::audio::audio_event_rts::AudioEventSelection,
        policy: &game_engine::common::audio::script_policy::ScriptAudioPolicy,
    ) -> Result<(), String> {
        let handle = {
            let mut device = lock_or_recover(self.device);
            let Some(mut prepared) = device.prepare_audio_event_for_instance(event, selection, self.instance)?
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
        let handle = lock_or_recover(self.device)
            .add_prepared_audio_event_for_instance(event, locality, self.instance);
        self.record(handle);
    }

    #[cfg(feature = "game_client")]
    fn submit_fx_sound(
        &mut self,
        name: &str,
        position: Option<&glam::Vec3>,
        player: Option<i32>,
        locality: &AudioSubmissionLocality,
        selection: &mut dyn game_engine::common::audio::audio_event_rts::AudioEventSelection,
        policy: &game_engine::common::audio::script_policy::ScriptAudioPolicy,
    ) -> Result<(), String> {
        let handle = {
            let mut audio = lock_or_recover(self.device);
            game_client::fx_list::submit_sound_fx_with_policy(
                name, position, player, &mut audio, Some(self.instance), locality, selection, policy,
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
        let handle = lock_or_recover(self.device)
            .add_audio_event_for_instance(event, locality, self.instance);
        self.record(handle);
    }
}

#[derive(Clone)]
enum PendingScriptAudio {
    StopMusic(bool),
    SetVolume(f32, generals_game_domain::audio::AudioAffect),
    Named(String, f32),
    Remove(String),
    RemoveDisabled,
    Pause(generals_game_domain::audio::AudioAffect),
    Resume(generals_game_domain::audio::AudioAffect),
}
impl PendingScriptAudio {
    fn capture(request: generals_sim::scripting::world::ScriptAudioRequest<'_>) -> Self {
        use generals_sim::scripting::world::ScriptAudioRequest as R;
        match request {
            R::StopMusic { fade } => Self::StopMusic(fade),
            R::SetVolume { volume, affect } => Self::SetVolume(volume, affect),
            R::NamedVolume { name, volume } => Self::Named(name.to_owned(), volume),
            R::RemoveNamed(name) => Self::Remove(name.to_owned()),
            R::RemoveDisabled => Self::RemoveDisabled,
            R::Pause(affect) => Self::Pause(affect),
            R::Resume(affect) => Self::Resume(affect),
        }
    }
    fn borrowed(&self) -> generals_sim::scripting::world::ScriptAudioRequest<'_> {
        use generals_sim::scripting::world::ScriptAudioRequest as R;
        match self {
            Self::StopMusic(fade) => R::StopMusic { fade: *fade },
            Self::SetVolume(volume, affect) => R::SetVolume {
                volume: *volume,
                affect: *affect,
            },
            Self::Named(name, volume) => R::NamedVolume {
                name,
                volume: *volume,
            },
            Self::Remove(name) => R::RemoveNamed(name),
            Self::RemoveDisabled => R::RemoveDisabled,
            Self::Pause(affect) => R::Pause(*affect),
            Self::Resume(affect) => R::Resume(*affect),
        }
    }
}
enum PendingAudioOutput {
    Event(AudioEventRts, AudioSubmissionLocality, bool),
    Script(
        PendingScriptAudio,
        game_engine::common::audio::script_policy::ScriptAudioPolicy,
    ),
}
/// Outputs of detached map construction. Rejection drops them; the accepted
/// world install admits them once, before the next real audio update.
#[derive(Default)]
pub(super) struct PendingNativeAudio {
    events: Vec<PendingAudioOutput>,
    fx_device: Option<Arc<Mutex<AudioManager>>>,
}
impl PendingNativeAudio {
    /// Admit constructor audio and the ScriptEngine's post-load cue at commit.
    pub(super) fn admit_after_restore(
        self,
        world: &mut crate::game_logic::GameLogic,
        mut audio: Option<&mut NativeAudioService<'_>>,
    ) -> Result<(), String> {
        world.finish_saved_snapshot_admission()?;
        self.admit_to_live(audio.as_deref_mut())?;
        if let Some(audio) = audio {
            audio.resume_saved_music(world)?;
        }
        Ok(())
    }

    pub(super) fn capture_sound_service(&mut self, device: Option<Arc<Mutex<AudioManager>>>) {
        self.fx_device = device;
    }

    pub(super) fn clear(&mut self) {
        self.events.clear();
    }
    pub(super) fn admit_to_live(
        mut self,
        audio: Option<&mut NativeAudioService<'_>>,
    ) -> Result<(), String> {
        if let Some(audio) = audio {
            if let Some(device) = &self.fx_device {
                assert!(
                    Arc::ptr_eq(device, audio.device),
                    "candidate audio belongs to its captured receiving device"
                );
            }
            self.deliver_to(audio.receiver())?;
        } else if !self.events.is_empty() {
            return Err("accepted native audio output has no receiving device".into());
        }
        Ok(())
    }
    pub(super) fn deliver_to(
        &mut self,
        audio: &mut dyn crate::game_logic::NativeAudioEffects,
    ) -> Result<(), String> {
        for output in self.events.drain(..) {
            match output {
                PendingAudioOutput::Event(event, locality, true) => {
                    audio.add_prepared_audio_event(&event, &locality)
                }
                PendingAudioOutput::Event(event, locality, false) => {
                    audio.add_audio_event(&event, &locality)
                }
                PendingAudioOutput::Script(command, policy) => {
                    audio.script_audio(command.borrowed(), &policy, &[])?
                }
            }
        }
        Ok(())
    }
}
impl crate::game_logic::NativeAudioEffects for PendingNativeAudio {
    fn music_track_completed(
        &mut self,
        _track: &str,
        _number_of_times: i32,
        _additional_handles: &[u32],
    ) -> Result<bool, String> {
        // Detached construction has admitted no playing music to the live device.
        Ok(false)
    }

    fn submit_selected_audio(
        &mut self,
        event: &AudioEventRts,
        locality: &AudioSubmissionLocality,
        selection: &mut dyn game_engine::common::audio::audio_event_rts::AudioEventSelection,
        policy: &game_engine::common::audio::script_policy::ScriptAudioPolicy,
    ) -> Result<(), String> {
        let Some(device) = &self.fx_device else {
            return Ok(());
        };
        let device = lock_or_recover(device);
        if let Some(mut event) = device.prepare_audio_event_with_selection(event, selection)? {
            event.admit_script_policy(policy);
            self.events
                .push(PendingAudioOutput::Event(event, *locality, true));
        }
        Ok(())
    }

    fn script_audio(
        &mut self,
        request: generals_sim::scripting::world::ScriptAudioRequest<'_>,
        policy: &game_engine::common::audio::script_policy::ScriptAudioPolicy,
        _additional_handles: &[u32],
    ) -> Result<(), String> {
        if self.fx_device.is_none() {
            return Ok(());
        }
        self.events.push(PendingAudioOutput::Script(
            PendingScriptAudio::capture(request),
            policy.clone(),
        ));
        Ok(())
    }

    #[cfg(feature = "game_client")]
    fn submit_fx_sound(
        &mut self,
        name: &str,
        position: Option<&glam::Vec3>,
        player: Option<i32>,
        locality: &AudioSubmissionLocality,
        selection: &mut dyn game_engine::common::audio::audio_event_rts::AudioEventSelection,
        policy: &game_engine::common::audio::script_policy::ScriptAudioPolicy,
    ) -> Result<(), String> {
        if name.is_empty() || name == "NoSound" {
            return Ok(());
        }
        // A native build may intentionally have no available audio device.
        // Never discover another application's replacement mixer here.
        let Some(service) = self.fx_device.as_ref() else {
            return Ok(());
        };
        let mut event = AudioEventRts::with_event_name(name);
        if let Some(position) = position {
            event.set_position(&game_engine::common::audio::audio_event_rts::Coord3D {
                x: position.x,
                y: position.y,
                z: position.z,
            });
        }
        if let Some(player) = player {
            event.set_player_index(player);
        }
        let audio = lock_or_recover(service);
        if let Some(mut event) = audio.prepare_audio_event_with_selection(&event, selection)? {
            event.admit_script_policy(policy);
            self.events
                .push(PendingAudioOutput::Event(event, *locality, true));
        }
        Ok(())
    }

    fn add_audio_event(&mut self, event: &AudioEventRts, locality: &AudioSubmissionLocality) {
        self.events
            .push(PendingAudioOutput::Event(event.clone(), *locality, false));
    }
}

#[cfg(feature = "game_client")]
impl game_client::drawable::drawable::NativeAmbientAudio for NativeAudioService<'_> {
    fn restart_ambient(
        &mut self,
        drawable: &mut game_client::drawable::drawable::BasicDrawable,
        state: generals_sim::object::BodyDamageType,
        time_of_day: game_client::system::TimeOfDay,
        _instance: &AudioInstance,
        locality: &AudioSubmissionLocality,
        policy: &game_engine::common::audio::script_policy::ScriptAudioPolicy,
    ) -> Result<(), String> {
        // Only local stop/select/admit touches the mixer; native model-condition
        // callback traversal has completed before this loan is acquired.
        let mut audio = lock_or_recover(self.device);
        drawable.start_ambient_sound_for_state_with_audio_policy(
            state,
            time_of_day,
            false,
            &mut audio,
            self.instance,
            locality,
            Some(policy),
        )
    }
}

#[cfg(test)]
mod music_completion_tests {
    use super::*;
    use crate::game_logic::NativeAudioEffects;
    use game_engine::common::audio::audio_event_rts::{AudioEventInfo, AudioType};
    use game_engine::common::audio::game_audio::SoundPlaybackHook;
    use game_engine::common::audio::script_policy::ScriptAudioPolicy;
    use generals_sim::scripting::world::ScriptAudioRequest;

    /// Shared hardware stand-in: every handle loops twice, handle order decides nothing.
    struct LoopingBackend;
    impl SoundPlaybackHook for LoopingBackend {
        fn play(&self, _: &AudioEventRts) -> Result<(), String> {
            Ok(())
        }
        fn stop(&self, _: u32) {}
        fn pause(&self, _: u32) {}
        fn resume(&self, _: u32) {}
        fn is_playing(&self, _: u32) -> bool {
            true
        }
        fn music_loop_count(&self, _: u32) -> i32 {
            2
        }
    }

    #[derive(Default)]
    struct MusicPlaybackLog {
        starts: Vec<u32>,
        stops: Vec<u32>,
        gains: Vec<(u32, f32)>,
        resumes: Vec<u32>,
    }

    struct RecordingBackend(Arc<Mutex<MusicPlaybackLog>>);

    impl SoundPlaybackHook for RecordingBackend {
        fn play(&self, event: &AudioEventRts) -> Result<(), String> {
            let mut log = self.0.lock().unwrap();
            let handle = event.get_playing_handle();
            log.starts.push(handle);
            if let Some(sliders) = event.playback_slider_observation()
                && event.get_audio_event_info().is_some_and(|info| info.sound_type == AudioType::Music)
            {
                log.gains.push((handle, sliders.music_volume));
            }
            Ok(())
        }

        fn set_sink_volume(&self, handle: u32, volume: f32) {
            self.0.lock().unwrap().gains.push((handle, volume));
        }

        fn stop(&self, handle: u32) {
            self.0.lock().unwrap().stops.push(handle);
        }

        fn pause(&self, _: u32) {}
        fn resume(&self, handle: u32) {
            self.0.lock().unwrap().resumes.push(handle);
        }
        fn is_playing(&self, _: u32) -> bool {
            true
        }
    }

    fn recording_manager() -> (AudioManager, Arc<Mutex<MusicPlaybackLog>>) {
        let playback = Arc::new(Mutex::new(MusicPlaybackLog::default()));
        let mut manager =
            AudioManager::with_playback_hook(Box::new(RecordingBackend(Arc::clone(&playback))));
        manager.init();
        (manager, playback)
    }

    fn recording_device() -> (Arc<Mutex<AudioManager>>, Arc<Mutex<MusicPlaybackLog>>) {
        let (mut manager, playback) = recording_manager();
        for (name, sound_type) in [
            ("Shell", AudioType::Music),
            ("Game_USA_11", AudioType::Music),
            ("GUIClick", AudioType::SoundEffect),
        ] {
            manager.register_audio_event_info(AudioEventInfo {
                audio_name: name.into(),
                sound_type,
                volume: 1.,
                ..Default::default()
            });
        }
        (Arc::new(Mutex::new(manager)), playback)
    }

    #[test]
    fn authored_delay_checks_current_shroud_on_its_receiving_world() {
        use crate::game_logic::{GameLogic, NativeAudioEffects, Player, Team};
        use game_engine::common::audio::audio_event_rts::{AudioSelectionStreams, Coord3D};
        use game_engine::common::audio::game_audio::AudioViewObservation;
        use game_engine::common::audio::{ST_SHROUDED, ST_WORLD};

        let player = 1;
        let cell = glam::Vec3::new(12., 18., 4.);
        let host_position = glam::Vec3::new(cell.x, cell.z, cell.y);
        let make_world = || {
            let mut world = GameLogic::new();
            world.add_player(Player::new(player, Team::USA, "Local", true));
            assert!(world.select_local_player(Some(player)));
            let mut shroud = world.services.world_services.shroud().lock().unwrap();
            shroud.init_shroud_grid(128., 128.);
            shroud.do_shroud_reveal(&cell, 32., 1 << player);
            drop(shroud);
            world
        };
        let first = make_world();
        let peer = make_world();
        let (mut manager, playback) = recording_manager();
        manager.register_audio_event_info(AudioEventInfo {
            audio_name: "DelayedWorldCue".into(),
            type_field: ST_WORLD | ST_SHROUDED,
            sounds: vec!["DelayedWorldCue.wav".into()],
            volume: 1.,
            max_distance: 100.,
            delay_min: 40.,
            delay_max: 40.,
            ..Default::default()
        });
        let device = Arc::new(Mutex::new(manager));
        let first_instance = AudioInstance::default();
        let peer_instance = AudioInstance::default();
        let (mut first_receipts, mut peer_receipts) = (Vec::new(), Vec::new());
        let (mut first_queued, mut peer_queued) = (Vec::new(), Vec::new());
        let mut first_audio = NativeAudioService {
            device: &device,
            instance: &first_instance,
            receipts: &mut first_receipts,
            queued_events: &mut first_queued,
        };
        let mut peer_audio = NativeAudioService {
            device: &device,
            instance: &peer_instance,
            receipts: &mut peer_receipts,
            queued_events: &mut peer_queued,
        };
        let mut cue = AudioEventRts::with_event_name("DelayedWorldCue");
        cue.set_position(&Coord3D { x: cell.x, y: cell.y, z: cell.z });
        let submit = |world: &GameLogic, audio: &mut NativeAudioService<'_>| {
            let clear = world.receiving_audio_cell_shroud_clear(player as i32, host_position);
            assert!(clear);
            let locality = world.receiving_audio_locality_for_player(player as i32)
                .with_position_shroud_clear(Some(clear));
            let mut selection = AudioSelectionStreams {
                logic: &mut game_engine::common::random_value::RandomState::default(),
                audio: &mut Default::default(),
            };
            audio.submit_selected_audio(&cue, &locality, &mut selection, &ScriptAudioPolicy::default())
                .unwrap();
            *audio.receipts.last().expect("an admitted cue has a playback receipt")
        };
        let first_handle = submit(&first, &mut first_audio);
        let peer_handle = submit(&peer, &mut peer_audio);
        assert_ne!(first_handle, peer_handle);
        assert_eq!(device.lock().unwrap().pending_play_request_count(), 2);
        let observation = AudioViewObservation {
            ground_position: Coord3D::default(),
            heading: 0.,
            camera_position: Coord3D::default(),
            ground_height: 0.,
        };

        first_audio.update_with_view(&first, observation, &mut |_| true);
        assert!(playback.lock().unwrap().starts.is_empty());
        first.services.world_services.shroud().lock().unwrap().undo_shroud_reveal(&cell, 32., 1 << player);
        assert!(!first.receiving_audio_cell_shroud_clear(player as i32, host_position));
        assert!(peer.receiving_audio_cell_shroud_clear(player as i32, host_position));

        first_audio.update_with_view(&first, observation, &mut |_| true);
        assert!(playback.lock().unwrap().starts.is_empty(), "the now-hidden world must not play");
        assert!(!device.lock().unwrap().contains_audio_handle(first_handle));
        assert!(device.lock().unwrap().contains_audio_handle(peer_handle));

        peer_audio.update_with_view(&peer, observation, &mut |_| true);
        assert!(playback.lock().unwrap().starts.is_empty(), "the peer keeps its own deadline");
        peer_audio.update_with_view(&peer, observation, &mut |_| true);
        assert_eq!(playback.lock().unwrap().starts, [peer_handle]);
    }

    fn submit_music_fixture(service: &mut NativeAudioService<'_>, name: &str, fade_in: bool) -> u32 {
        use game_engine::common::audio::audio_event_rts::AudioSelectionStreams;
        let mut selection = AudioSelectionStreams {
            logic: &mut game_engine::common::random_value::RandomState::default(),
            audio: &mut Default::default(),
        };
        let mut event = AudioEventRts::with_event_name(name);
        event.set_should_fade(fade_in);
        service
            .submit_selected_audio(
                &event,
                &crate::game_logic::audio_dispatch_impl::receiving_submission_locality(-1, None),
                &mut selection,
                &ScriptAudioPolicy::default(),
            )
            .unwrap();
        *service.receipts.last().unwrap()
    }

    #[test]
    fn music_hotkey_mutes_only_this_listener_and_keeps_pauses_and_pending_effects() {
        use crate::subsystem_manager::AudioManagerSubsystem;
        use generals_game_domain::audio::AudioAffect;

        let (device, playback) = recording_device();
        let mut audio = AudioManagerSubsystem::new();
        audio.bind_common_audio_device(Arc::clone(&device));
        let own = audio.audio_instance().clone();
        let peer = AudioInstance::default();
        let play = |name: &str, instance: &AudioInstance| {
            device.lock().unwrap().add_audio_event_for_instance(
                &AudioEventRts::with_event_name(name),
                &AudioSubmissionLocality::without_player(),
                instance,
            )
        };
        let track = play("Shell", &own);
        let other = play("Shell", &peer);
        {
            let mut mixer = device.lock().unwrap();
            mixer.process_request_list();
            mixer.pause_owned_audio(&[track], AudioAffect::Music);
        }
        let click = play("GUIClick", &own);
        audio.toggle_music();
        let next = play("Game_USA_11", &own);
        {
            let mut mixer = device.lock().unwrap();
            mixer.process_request_list();
            mixer.adjust_owned_playing_volume(&[track], "Shell", 0.4);
        }
        let gain = |id| {
            playback.lock().unwrap().gains.iter().rev()
                .find(|(handle, _)| *handle == id).unwrap().1
        };
        assert_eq!(gain(track), 0.);
        assert_eq!(gain(next), 0.);
        assert!(gain(other) > 0.);
        assert!(playback.lock().unwrap().starts.contains(&click));
        audio.toggle_music();
        assert!(gain(track) > 0. && gain(next) > 0.);
        let log = playback.lock().unwrap();
        assert!(log.resumes.is_empty() && log.stops.is_empty());
        assert_eq!(log.gains.iter().filter(|(id, _)| *id == other).count(), 1);
    }

    #[test]
    fn music_hotkey_and_queued_controls_respect_disabled_channels() {
        use crate::subsystem_manager::AudioManagerSubsystem;
        use generals_game_domain::audio::AudioAffect;

        let (device, _) = recording_device();
        let mut audio = AudioManagerSubsystem::new();
        audio.bind_common_audio_device(Arc::clone(&device));
        let own = audio.audio_instance().clone();
        let muted = || device.lock().unwrap().music_muted_for_instance(&own);
        let queue = |audio: &mut AudioManagerSubsystem, name: &str| {
            audio.queue_event(crate::game_logic::AudioEventRequest::new(name));
            audio.update_receiving_audio(None, &mut Default::default()).unwrap();
        };
        queue(&mut audio, "MusicDisable");
        assert!(muted());
        queue(&mut audio, "MusicEnable");
        assert!(!muted());
        audio.apply_startup_channel_flags(true, false, true, true, true);
        audio.toggle_music();
        assert!(!muted());
        audio.apply_startup_channel_flags(true, true, true, true, true);
        device.lock().unwrap().set_on(false, AudioAffect::Music);
        audio.toggle_music();
        queue(&mut audio, "MusicEnable");
        assert!(!device.lock().unwrap().is_on(AudioAffect::Music));
        assert!(!muted());
    }

    #[test]
    fn receiving_engine_audio_reset_retires_every_producer_on_the_shared_mixer() {
        use crate::subsystem_manager::{AudioManagerSubsystem, SubsystemInterface, SubsystemManager};

        let (device, playback) = recording_device();
        let mut subsystems = SubsystemManager::new();
        let mut owner = AudioManagerSubsystem::new();
        owner.bind_common_audio_device(Arc::clone(&device));
        let instance = owner.audio_instance().clone();
        subsystems.add_subsystem(owner);

        let semantic = submit_music_fixture(
            &mut NativeAudioService::receiving(&mut subsystems).unwrap(),
            "GUIClick",
            false,
        );
        let peer = AudioInstance::default();
        let locality =
            crate::game_logic::audio_dispatch_impl::receiving_submission_locality(-1, None);
        let (direct, menu, peer_playing, old_pending, peer_pending) = {
            let mut mixer = device.lock().unwrap();
            let mut play = |name, owner| {
                mixer.add_audio_event_for_instance(
                    &AudioEventRts::with_event_name(name),
                    &locality,
                    owner,
                )
            };
            let direct = play("GUIClick", &instance);
            let menu = play("Shell", &instance);
            let peer_playing = play("Shell", &peer);
            mixer.process_request_list();
            mixer.queue_music_fade_for_instance(&instance);
            mixer.process_request_list();
            assert_eq!(mixer.fading_audio_count(), 1);
            let old_pending = mixer.add_audio_event_for_instance(
                &AudioEventRts::with_event_name("Game_USA_11"), &locality, &instance,
            );
            let peer_pending = mixer.add_audio_event_for_instance(
                &AudioEventRts::with_event_name("Game_USA_11"), &locality, &peer,
            );
            (direct, menu, peer_playing, old_pending, peer_pending)
        };

        let owner = subsystems.get_mut::<AudioManagerSubsystem>().unwrap();
        owner.reset().unwrap();
        let mut mixer = device.lock().unwrap();
        for handle in [semantic, direct, menu, old_pending] {
            assert!(!mixer.contains_audio_handle(handle), "outgoing audio {handle} survived reset");
        }
        for handle in [peer_playing, peer_pending] {
            assert!(mixer.contains_audio_handle(handle), "peer lost audio {handle}");
        }
        mixer.process_request_list();
        let playback = playback.lock().unwrap();
        assert!(playback.starts.contains(&peer_pending));
        assert!(!playback.starts.contains(&old_pending));
        assert!(playback.stops.contains(&semantic));
        assert!(playback.stops.contains(&direct));
        assert!(playback.stops.contains(&menu));
        assert!(!playback.stops.contains(&peer_playing));
    }

    #[test]
    fn restored_audio_replays_the_saved_track_once_for_the_receiving_world() {
        use crate::game_logic::{GameLogic, Player, Team};
        use crate::save_load::{SnapshotBuilder, snapshot::decode_bincode_world_snapshot};
        use crate::subsystem_manager::{AudioManagerSubsystem, SubsystemInterface, SubsystemManager};

        let (device, playback) = recording_device();
        let mut subsystems = SubsystemManager::new();
        let mut owner = AudioManagerSubsystem::new();
        owner.bind_common_audio_device(Arc::clone(&device));
        subsystems.add_subsystem(owner);
        let mut audio = NativeAudioService::receiving(&mut subsystems).unwrap();
        let mut peer_receipts = Vec::new();
        let mut peer_queued = Vec::new();
        let mut peer = NativeAudioService {
            device: &device,
            instance: &AudioInstance::default(),
            receipts: &mut peer_receipts,
            queued_events: &mut peer_queued,
        };
        let old_music = submit_music_fixture(&mut audio, "Game_USA_11", false);
        let peer_music = submit_music_fixture(&mut peer, "Game_USA_11", false);
        let old_click = submit_music_fixture(&mut audio, "GUIClick", false);
        device.lock().unwrap().process_request_list();
        let queued_music = submit_music_fixture(&mut audio, "Shell", false);

        // The real map admits the receiving Team prototypes before loading
        // their saved roster.
        let world_with_player = || {
            let mut world = GameLogic::new();
            world.add_player(Player::new(5, Team::USA, "Saved local player", true));
            assert!(world.select_local_player(Some(5)));
            world
        };
        let mut source = world_with_player();
        source
            .script_interpreter()
            .unwrap()
            .set_current_track_name("Game_USA_11".into());
        source
            .queued_audio_events
            .set_named_volume("Game_USA_11", 0.55);
        let builder = SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).unwrap();
        let bytes = generals_save::codec::encode(&snapshot).unwrap();
        let snapshot = decode_bincode_world_snapshot(&bytes).unwrap();
        let mut world = world_with_player();
        builder.restore_from_snapshot(&snapshot, &mut world).unwrap();
        assert!(world.select_local_player(Some(5)));
        assert_eq!(
            world.script_interpreter().unwrap().current_track_name(),
            "Game_USA_11"
        );
        let logic_seed = world.timing.logic_random.seed_words();
        let pending_map_music = || {
            let mut pending = PendingNativeAudio::default();
            pending.capture_sound_service(Some(Arc::clone(&device)));
            pending.add_audio_event(
                &AudioEventRts::with_event_name("Shell"),
                &crate::game_logic::audio_dispatch_impl::receiving_submission_locality(-1, None),
            );
            pending
        };

        assert!(pending_map_music()
            .admit_after_restore(&mut world, Some(&mut audio))
            .is_err());
        assert!(playback.lock().unwrap().stops.is_empty());
        assert_eq!(
            device.lock().unwrap().pending_play_request_count_for("Shell"),
            1
        );

        world.begin_saved_snapshot_admission().unwrap();
        subsystems.get_mut::<AudioManagerSubsystem>().unwrap().reset().unwrap();
        let mut audio = NativeAudioService::receiving(&mut subsystems).unwrap();
        // LoadScreen.cpp starts its own track after reset and queues a fade
        // during teardown. Its handles never enter the script receipt list.
        let loading = {
            let mut mixer = device.lock().unwrap();
            let locality = crate::game_logic::audio_dispatch_impl::receiving_submission_locality(-1, None);
            let loading = mixer.add_audio_event_for_instance(
                &AudioEventRts::with_event_name("Shell"), &locality, audio.instance,
            );
            mixer.process_request_list();
            mixer.queue_music_fade_for_instance(audio.instance);
            loading
        };
        pending_map_music()
            .admit_after_restore(&mut world, Some(&mut audio))
            .unwrap();
        assert!(pending_map_music()
            .admit_after_restore(&mut world, Some(&mut audio))
            .is_err());
        assert_eq!(world.timing.logic_random.seed_words(), logic_seed);
        // Restored ambient follows ScriptEngine's music in the mixer queue.
        let ambient = submit_music_fixture(&mut audio, "GUIClick", false);
        let mut mixer = device.lock().unwrap();
        let resumed = {
            let mut pending = mixer.pending_play_events();
            let event = pending.next().expect("the saved song was queued");
            assert_eq!(event.get_event_name(), "Game_USA_11");
            assert_eq!(event.get_player_index(), 5);
            assert_eq!(event.get_volume(), 0.55);
            assert_eq!(pending.next().unwrap().get_playing_handle(), ambient);
            assert!(pending.next().is_none(), "only restored audio should remain queued");
            event.get_playing_handle()
        };
        assert!(![old_music, peer_music, old_click, queued_music].contains(&resumed));
        mixer.process_request_list();
        let played = playback.lock().unwrap();
        assert_eq!(mixer.fading_audio_count(), 0);
        assert_eq!(played.starts, [old_music, peer_music, old_click, loading, resumed, ambient]);
        assert_eq!(played.stops, [old_music, old_click, queued_music, loading]);
    }

    #[test]
    fn silent_restore_retires_fading_and_queued_loading_music_only() {
        use crate::game_logic::{GameLogic, Player, Team};
        let (device, playback) = recording_device();
        let instance = AudioInstance::default();
        let mut world = GameLogic::new();
        world.add_player(Player::new(5, Team::USA, "Local", true));
        assert!(world.select_local_player(Some(5)));
        assert!(world.script_interpreter().unwrap().current_track_name().is_empty());
        let locality = crate::game_logic::audio_dispatch_impl::receiving_submission_locality(-1, None);
        let (loading, click) = {
            let mut mixer = device.lock().unwrap();
            let loading = mixer.add_audio_event_for_instance(
                &AudioEventRts::with_event_name("Shell"), &locality, &instance,
            );
            mixer.process_request_list();
            mixer.queue_music_fade_for_instance(&instance);
            mixer.process_request_list();
            assert_eq!(mixer.fading_audio_count(), 1);
            mixer.add_audio_event_for_instance(
                &AudioEventRts::with_event_name("Game_USA_11"), &locality, &instance,
            );
            let click = mixer.add_audio_event_for_instance(
                &AudioEventRts::with_event_name("GUIClick"), &locality, &instance,
            );
            (loading, click)
        };
        NativeAudioService {
            device: &device,
            instance: &instance,
            receipts: &mut Vec::new(),
            queued_events: &mut Vec::new(),
        }
        .resume_saved_music(&mut world)
        .unwrap();
        let mut mixer = device.lock().unwrap();
        mixer.process_request_list();
        assert_eq!(mixer.fading_audio_count(), 0);
        let played = playback.lock().unwrap();
        assert_eq!(played.starts, [loading, click]);
        assert_eq!(played.stops, [loading]);
    }

    #[test]
    fn script_music_replacement_cancels_only_its_unstarted_track() {
        // ShellMapMD's Unshroud and Set Music actions both run before the
        // startup mixer phase. A peer can have its own identically named track.
        for fade in [true, false] {
            let (device, playback) = recording_device();
            let mut receipts = Vec::new();
            let mut queued_events = Vec::new();
            let mut service = NativeAudioService {
                device: &device,
                instance: &AudioInstance::default(),
                receipts: &mut receipts,
                queued_events: &mut queued_events,
            };
            let mut peer_receipts = Vec::new();
            let mut peer_events = Vec::new();
            let mut peer = NativeAudioService {
                device: &device,
                instance: &AudioInstance::default(),
                receipts: &mut peer_receipts,
                queued_events: &mut peer_events,
            };
            let policy = ScriptAudioPolicy::default();
            service
                .script_audio(ScriptAudioRequest::StopMusic { fade: false }, &policy, &[])
                .unwrap();
            let shell = submit_music_fixture(&mut service, "Shell", false);
            let peer_shell = submit_music_fixture(&mut peer, "Shell", false);
            let click = submit_music_fixture(&mut service, "GUIClick", false);
            assert_ne!(shell, peer_shell);
            assert_ne!(shell, click);
            service
                .script_audio(ScriptAudioRequest::StopMusic { fade }, &policy, &[])
                .unwrap();
            let incoming = submit_music_fixture(&mut service, "Game_USA_11", true);

            let mut audio = device.lock().unwrap();
            assert_eq!(
                audio
                    .pending_play_events()
                    .map(AudioEventRts::get_playing_handle)
                    .collect::<Vec<_>>(),
                [peer_shell, click, incoming],
            );
            assert_eq!(audio.fading_audio_count(), 0);
            audio.process_request_list();
            let played = playback.lock().unwrap();
            assert_eq!(played.starts, [peer_shell, click, incoming]);
            assert!(played.stops.is_empty());
        }
    }

    #[test]
    fn script_music_replacement_keeps_an_active_tracks_fade_duration() {
        let (device, playback) = recording_device();
        let mut receipts = Vec::new();
        let mut queued_events = Vec::new();
        let mut service = NativeAudioService {
            device: &device,
            instance: &AudioInstance::default(),
            receipts: &mut receipts,
            queued_events: &mut queued_events,
        };
        let shell = submit_music_fixture(&mut service, "Shell", false);
        device.lock().unwrap().process_request_list();
        assert_eq!(playback.lock().unwrap().starts, [shell]);

        service
            .script_audio(
                ScriptAudioRequest::StopMusic { fade: true },
                &ScriptAudioPolicy::default(),
                &[],
            )
            .unwrap();
        let incoming = submit_music_fixture(&mut service, "Game_USA_11", true);
        let mut audio = device.lock().unwrap();
        let fade_frames = audio.get_audio_settings().fade_audio_frames;
        let observation = game_engine::common::audio::game_audio::AudioViewObservation {
            ground_position: Default::default(),
            heading: 0.,
            camera_position: Default::default(),
            ground_height: 0.,
        };
        assert_eq!(audio.fading_audio_count(), 1);
        for frame in 1..=fade_frames {
            audio.update_with_view(observation, &mut |_| true);
            assert_eq!(audio.fading_frames(), frame);
        }
        assert!(playback.lock().unwrap().stops.is_empty());
        audio.update_with_view(observation, &mut |_| true);
        assert_eq!(audio.fading_audio_count(), 0);
        let played = playback.lock().unwrap();
        assert_eq!(played.starts, [shell, incoming]);
        assert_eq!(played.stops, [shell]);
    }

    #[test]
    #[ignore = "requires mounted Zero Hour content"]
    fn mounted_shellmap_startup_starts_only_the_last_script_music_track() {
        use game_engine::common::ini::INI;

        let install = crate::fixture_content::retail_content_root()
            .join("Command & Conquer Generals Zero Hour/Data");
        let mut files = crate::assets::ArchiveFileSystem::new();
        files.set_local_search_roots(Vec::new());
        for archive in ["INIZH.big", "MapsZH.big"] {
            files.load_big_file(install.join(archive)).unwrap();
        }

        let (mut manager, playback) = recording_manager();
        for path in ["Data/INI/Default/Music.ini", "Data/INI/Music.ini"] {
            if let Some(bytes) = files.read_optional_definition_source(path).unwrap() {
                INI::new()
                    .with_inline_source(&String::from_utf8_lossy(&bytes), |ini| {
                        ini.parse_current_file_into_audio(&mut manager)
                    })
                    .unwrap();
            }
        }
        for track in ["Shell", "Game_USA_11"] {
            assert!(manager.get_audio_event_info(track).is_some(), "{track}");
        }
        let device = Arc::new(Mutex::new(manager));
        let map_path = tempfile::tempdir().unwrap();
        let shell_map = map_path.path().join("ShellMapMD.map");
        std::fs::write(
            &shell_map,
            files
                .read_optional_definition_source("Maps/ShellMapMD/ShellMapMD.map")
                .unwrap()
                .unwrap(),
        )
        .unwrap();

        let mut world = crate::game_logic::GameLogic::new();
        assert!(world.load_map(shell_map.to_str().unwrap()));
        let mut receipts = Vec::new();
        let mut queued_events = Vec::new();
        let mut audio = NativeAudioService {
            device: &device,
            instance: &AudioInstance::default(),
            receipts: &mut receipts,
            queued_events: &mut queued_events,
        };
        world.tick_logic_frame_with_script_effects(
            1.0 / 30.0,
            None,
            Some(1),
            crate::game_logic::ScriptPresentationEffects {
                audio: Some(&mut audio),
                ..Default::default()
            },
            |_| {},
            |_| {},
        );
        assert!(receipts.len() >= 2, "both startup scripts must submit audio");

        let mut audio = device.lock().unwrap();
        let music: Vec<_> = audio
            .pending_play_events()
            .filter(|event| {
                event
                    .get_audio_event_info()
                    .is_some_and(|info| info.sound_type == AudioType::Music)
            })
            .map(|event| (event.get_playing_handle(), event.get_event_name()))
            .collect();
        assert_eq!(music.len(), 1, "{music:?}");
        assert_eq!(music[0].1, "Game_USA_11");
        let incoming = music[0].0;
        audio.process_request_list();
        let played = playback.lock().unwrap();
        assert!(played.starts.contains(&incoming));
        assert!(!played.starts.contains(&receipts[0]));
        assert!(played.stops.is_empty());
    }

    /// MilesAudioManager.cpp:1370-1385 sweeps the playing list; a
    /// receiving session may only observe music it was issued a receipt for.
    #[test]
    fn music_completion_only_observes_the_receiving_sessions_receipts() {
        let mut manager = AudioManager::with_playback_hook(Box::new(LoopingBackend));
        let info = std::sync::Arc::new(AudioEventInfo {
            audio_name: "SharedMusic".into(),
            sound_type: AudioType::Music,
            ..Default::default()
        });
        let handles = [1001u32, 1002];
        for handle in handles {
            let mut event = AudioEventRts::with_event_name("SharedMusic");
            event.set_playing_handle(handle);
            event.set_audio_event_info(info.clone());
            manager.test_insert_active_audio_event(event);
        }
        let device = Arc::new(Mutex::new(manager));
        let mut queued = Vec::new();
        let mut mine = vec![handles[0]];
        let mut service = NativeAudioService {
            device: &device,
            instance: &AudioInstance::default(),
            receipts: &mut mine,
            queued_events: &mut queued,
        };
        assert!(!service.needs_external_music_receipts("MissingMusic"));
        assert!(service.needs_external_music_receipts("SharedMusic"));
        assert_eq!(service.music_track_completed("SharedMusic", 2, &[]), Ok(true));
        assert_eq!(service.music_track_completed("SharedMusic", 3, &[]), Ok(false));
        assert_eq!(service.music_track_completed("OtherMusic", 0, &[]), Ok(false));
        let mut none = Vec::new();
        let mut queued_peer = Vec::new();
        let mut peer = NativeAudioService {
            device: &device,
            instance: &AudioInstance::default(),
            receipts: &mut none,
            queued_events: &mut queued_peer,
        };
        assert_eq!(peer.music_track_completed("SharedMusic", 1, &[]), Ok(false));
        assert_eq!(
            peer.music_track_completed("SharedMusic", 1, &[handles[1]]),
            Ok(true)
        );
    }
}
