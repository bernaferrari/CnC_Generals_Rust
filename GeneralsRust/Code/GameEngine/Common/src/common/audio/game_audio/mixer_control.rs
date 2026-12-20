//! Mixer volume/mute/focus/listener controls, playback dispatch, and stop/pause/resume operations.

use super::*;

impl AudioManager {
    pub fn remove_audio_event(&mut self, audio_event: AudioHandle) {
        if audio_event == AHSV_STOP_THE_MUSIC_FADE {
            // C++ MilesAudioManager::stopAudioEvent (MilesAudioManager.cpp:885-907)
            // pushes AT_Music onto m_fadingAudio instead of releasing immediately.
            self.begin_music_fade();
            return;
        }
        if audio_event == AHSV_STOP_THE_MUSIC {
            if let Some(music_mgr) = &mut self.music_manager {
                music_mgr.remove_audio_event(audio_event);
            }
            self.release_fading_audio();
            let music_handles: Vec<AudioHandle> = self
                .active_audio_events
                .iter()
                .filter_map(|(handle, event)| {
                    event
                        .get_audio_event_info()
                        .filter(|info| info.sound_type == AudioType::Music)
                        .map(|_| *handle)
                })
                .collect();
            for handle in music_handles {
                self.active_audio_events.shift_remove(&handle);
                let _ = self.playback_recipient.with_hook(|hook| hook.stop(handle));
            }
            return;
        }

        if audio_event == AHSV_ERROR
            || audio_event == AHSV_NOT_FOR_LOCAL
            || audio_event == AHSV_MUTED
        {
            return;
        }

        if audio_event < AHSV_FIRST_HANDLE {
            return;
        }

        self.active_audio_events.shift_remove(&audio_event);
        let request = AudioRequest::new_with_handle(RequestType::Stop, audio_event);
        self.append_audio_request(request);
    }

    pub fn is_currently_playing(&self, audio_event: AudioHandle) -> bool {
        if audio_event < 1000 {
            return false;
        }

        self.playback_recipient
            .with_hook(|hook| hook.is_playing(audio_event))
            .unwrap_or(false)
    }

    /// Live Drawable::update ambient restart: is this object-owned event still
    /// in `active_audio_events`? `processPlayingList` volume-cull removes it.
    pub fn is_named_event_playing_for_object(&self, object_id: u32, event_name: &str) -> bool {
        if object_id == 0 || event_name.is_empty() {
            return false;
        }
        self.active_audio_events
            .values()
            .any(|event| event.get_event_name() == event_name && event.get_object_id() == object_id)
    }

    /// Same observation, limited to playback receipts admitted by one
    /// receiving session. The shared device may contain peers with identical
    /// object ids and event names.
    pub fn is_owned_named_event_playing_for_object(
        &self,
        object_id: u32,
        event_name: &str,
        receipts: &[AudioHandle],
    ) -> bool {
        if object_id == 0 || event_name.is_empty() {
            return false;
        }
        self.active_audio_events.iter().any(|(handle, event)| {
            receipts.contains(handle)
                && event.get_event_name() == event_name
                && event.get_object_id() == object_id
        })
    }

    /// Test hook: pretend Miles is still playing this object-owned event.
    pub fn test_insert_active_named_event(&mut self, object_id: u32, event_name: &str) {
        let mut event = AudioEventRts::with_event_name(event_name);
        event.set_object_id(object_id);
        event.set_playing_handle(1001);
        self.active_audio_events.insert(1001, event);
    }

    /// Install a playing event for a hardware-free integration fixture.
    #[doc(hidden)]
    pub fn test_insert_active_audio_event(&mut self, event: AudioEventRts) {
        self.active_audio_events.insert(event.get_playing_handle(), event);
    }

    pub fn set_audio_event_enabled(&mut self, event_to_affect: String, enable: Bool) {
        let volume = if enable { -1.0 } else { 0.0 };
        self.set_audio_event_volume_override(event_to_affect, volume);
    }

    pub fn set_audio_event_volume_override(&mut self, event_to_affect: String, new_volume: Real) {
        if event_to_affect.is_empty() {
            self.adjusted_volumes.clear();
            return;
        }

        // C++ parity: live playing sounds are adjusted when setting an explicit override.
        if new_volume != -1.0 {
            self.adjust_volume_of_playing_audio(&event_to_affect, new_volume);
        }

        // Find existing adjustment
        for (name, volume) in &mut self.adjusted_volumes {
            if *name == event_to_affect {
                if new_volume == -1.0 {
                    // Remove the adjustment - we'll handle this after the loop
                } else {
                    *volume = new_volume;
                    return;
                }
            }
        }

        // Remove adjustment if new_volume is -1.0
        if new_volume == -1.0 {
            self.adjusted_volumes
                .retain(|(name, _)| *name != event_to_affect);
        } else {
            // Add new adjustment
            self.adjusted_volumes.push((event_to_affect, new_volume));
        }
    }

    pub fn is_on(&self, which_to_get: AudioAffect) -> Bool {
        if affect_has(which_to_get, AudioAffect::Music) {
            self.music_on
        } else if affect_has(which_to_get, AudioAffect::Sound) {
            self.sound_on
        } else if affect_has(which_to_get, AudioAffect::Sound3D) {
            self.sound_3d_on
        } else {
            self.speech_on
        }
    }

    pub fn set_on(&mut self, turn_on: Bool, which_to_affect: AudioAffect) {
        if affect_has(which_to_affect, AudioAffect::Music) {
            self.music_on = turn_on;
        }
        if affect_has(which_to_affect, AudioAffect::Sound) {
            self.sound_on = turn_on;
        }
        if affect_has(which_to_affect, AudioAffect::Sound3D) {
            self.sound_3d_on = turn_on;
        }
        if affect_has(which_to_affect, AudioAffect::Speech) {
            self.speech_on = turn_on;
        }
    }

    pub fn set_volume(&mut self, volume: Real, which_to_affect: AudioAffect) {
        let system_setting = affect_has(which_to_affect, AudioAffect::SystemSetting);

        if affect_has(which_to_affect, AudioAffect::Music) {
            if system_setting {
                self.system_music_volume = volume;
            } else {
                self.script_music_volume = volume;
            }
            self.music_volume = self.script_music_volume * self.system_music_volume;
        }

        if affect_has(which_to_affect, AudioAffect::Sound) {
            if system_setting {
                self.system_sound_volume = volume;
            } else {
                self.script_sound_volume = volume;
            }
            self.sound_volume = self.script_sound_volume * self.system_sound_volume;
        }

        if affect_has(which_to_affect, AudioAffect::Sound3D) {
            if system_setting {
                self.system_sound_3d_volume = volume;
            } else {
                self.script_sound_3d_volume = volume;
            }
            self.sound_3d_volume = self.script_sound_3d_volume * self.system_sound_3d_volume;
        }

        if affect_has(which_to_affect, AudioAffect::Speech) {
            if system_setting {
                self.system_speech_volume = volume;
            } else {
                self.script_speech_volume = volume;
            }
            self.speech_volume = self.script_speech_volume * self.system_speech_volume;
        }

        self.volume_has_changed = true;
    }

    pub fn get_volume(&self, which_to_get: AudioAffect) -> Real {
        if affect_has(which_to_get, AudioAffect::Music) {
            self.music_volume
        } else if affect_has(which_to_get, AudioAffect::Sound) {
            self.sound_volume
        } else if affect_has(which_to_get, AudioAffect::Sound3D) {
            self.sound_3d_volume
        } else {
            self.speech_volume
        }
    }

    /// C++ `MilesAudioManager` slider snapshot used by `getEffectiveVolume`.
    pub fn miles_volume_sliders(&self) -> MilesVolumeSliders {
        MilesVolumeSliders {
            music_volume: self.music_volume,
            speech_volume: self.speech_volume,
            sound_volume: self.sound_volume,
            sound_3d_volume: self.sound_3d_volume,
            global_min_range: self.audio_settings.global_min_range as f32,
            global_max_range: self.audio_settings.global_max_range as f32,
        }
    }

    pub(super) fn event_volume_sliders(&self, event: &AudioEventRts) -> MilesVolumeSliders {
        let Some(owner) = event.owned_script_volumes else {
            return self.miles_volume_sliders();
        };
        MilesVolumeSliders {
            music_volume: self.system_music_volume * owner.music,
            speech_volume: self.system_speech_volume * owner.speech,
            sound_volume: self.system_sound_volume * owner.sound,
            sound_3d_volume: self.system_sound_3d_volume * owner.sound_3d,
            global_min_range: self.audio_settings.global_min_range as f32,
            global_max_range: self.audio_settings.global_max_range as f32,
        }
    }

    /// C++ `MilesAudioManager::getEffectiveVolume`.
    pub fn get_effective_volume(&self, event: &AudioEventRts) -> Real {
        miles_get_effective_volume(
            event,
            &self.listener_position,
            &self.event_volume_sliders(event),
        )
    }

    pub fn set_3d_volume_adjustment(&mut self, volume_adjustment: Real) {
        self.sound_3d_volume =
            volume_adjustment * self.script_sound_3d_volume * self.system_sound_3d_volume;

        // Clamp
        self.sound_3d_volume = self.sound_3d_volume.clamp(0.0, 1.0);

        if !self.has_3d_sensitive_streams_playing() {
            self.volume_has_changed = true;
        }
    }

    pub fn set_listener_position(
        &mut self,
        new_listener_pos: &Coord3D,
        new_listener_orientation: &Coord3D,
    ) {
        self.listener_position = *new_listener_pos;
        self.listener_orientation = *new_listener_orientation;
        if let Some(sound_mgr) = &mut self.sound_manager {
            sound_mgr.set_listener_position(new_listener_pos);
        }
        let _ = self.playback_recipient.with_hook(|hook| {
            hook.set_listener_position(new_listener_pos);
            hook.set_listener_orientation(new_listener_orientation);
        });
    }

    pub fn get_listener_position(&self) -> &Coord3D {
        &self.listener_position
    }

    pub fn get_listener_orientation(&self) -> &Coord3D {
        &self.listener_orientation
    }

    pub fn get_disallow_speech(&self) -> Bool {
        self.disallow_speech
    }

    pub fn set_disallow_speech(&mut self, disallow_speech: Bool) {
        self.disallow_speech = disallow_speech;
    }

    pub(super) fn speech_locked(&self, event: &AudioEventRts) -> bool {
        if event.receiving_instance.is_none() {
            return self.disallow_speech;
        }
        self.active_audio_events.values().any(|playing| {
            event.shares_instance_with(playing)
                && playing.get_uninterruptable()
                && playing.get_audio_event_info().is_some_and(|info| info.sound_type == AudioType::Streaming)
        })
    }

    /// C++ `MilesAudioManager::stopAllSpeech` (MilesAudioManager.cpp:1243-1260)
    /// `releasePlayingAudio` hard-stops AT_Streaming and erases the playing entry.
    pub fn stop_all_speech(&mut self) {
        self.stop_selected_speech(|_| true);
    }

    fn stop_selected_speech(&mut self, selected: impl Fn(&AudioEventRts) -> bool) {
        let handles: Vec<AudioHandle> = self
            .active_audio_events
            .iter()
            .filter_map(|(handle, event)| {
                selected(event).then_some(event)?
                    .get_audio_event_info()
                    .filter(|info| info.sound_type == AudioType::Streaming)
                    .map(|_| *handle)
            })
            .collect();
        for handle in handles {
            self.release_playing_handle(handle);
        }
    }

    pub(super) fn notify_sample_completion_if_effect(&mut self, event: &AudioEventRts) {
        if !event
            .get_audio_event_info()
            .is_some_and(|info| info.sound_type == AudioType::SoundEffect)
        {
            return;
        }
        if let Some(sound_mgr) = &mut self.sound_manager {
            if event.is_positional_audio() {
                sound_mgr.notify_of_3d_sample_completion();
            } else {
                sound_mgr.notify_of_2d_sample_completion();
            }
        }
    }

    /// C++ `MilesAudioManager::stopAudioEvent` sets `m_requestStop` so Decay can play.
    pub(super) fn stop_playing_handle(&mut self, handle: AudioHandle) {
        if let Some(event) = self.active_audio_events.get_mut(&handle) {
            event.set_request_stop(true);
            return;
        }
        let _ = self.playback_recipient.with_hook(|hook| hook.stop(handle));
    }

    /// C++ `MilesAudioManager::releasePlayingAudio` — hard-stop the sample and drop it.
    pub(super) fn release_playing_handle(&mut self, handle: AudioHandle) {
        if handle < AHSV_FIRST_HANDLE {
            return;
        }
        if let Some(event) = self.active_audio_events.shift_remove(&handle) {
            self.notify_sample_completion_if_effect(&event);
        }
        let _ = self.playback_recipient.with_hook(|hook| hook.stop(handle));
    }

    pub(super) fn play_audio_event(
        &mut self,
        mut event: AudioEventRts,
        visible: &mut dyn FnMut(&Coord3D) -> bool,
    ) {
        let Some(info) = event.get_audio_event_info() else {
            self.report_play_failure(
                event.get_event_name(),
                "playAudioEvent: unresolved event info",
            );
            return;
        };
        let sound_type = info.sound_type;
        let uninterruptable = event.get_uninterruptable();

        if sound_type == AudioType::Streaming && uninterruptable {
            self.stop_selected_speech(|playing| event.shares_instance_with(playing));
        }

        let handle_to_kill = event.get_handle_to_kill();
        if handle_to_kill != 0 && self.active_audio_events.get(&handle_to_kill)
            .is_some_and(|playing| event.shares_instance_with(playing))
        {
            // C++ playAudioEvent handleToKill (MilesAudioManager.cpp:735-813)
            // releasePlayingAudio hard-stops the channel before reuse.
            self.release_playing_handle(handle_to_kill);
        }

        if sound_type == AudioType::SoundEffect && !self.sample_slot_available(&event) {
            // C++ getFirst2D/3DSample empty → killLowestPrioritySoundImmediately.
            if !self.kill_lowest_priority_sound_immediately(&event) {
                return;
            }
        }

        event.playback_sliders = Some(self.event_volume_sliders(&event));
        let hook_result = self.playback_recipient.with_hook(|hook| {
            hook.play_with_visibility(&event, playback_visibility(&event, visible))
        });
        let play_ok = match hook_result {
            Some(Ok(())) | None => true,
            Some(Err(msg)) => {
                self.report_play_failure(event.get_event_name(), &msg);
                false
            }
        };
        if !play_ok {
            return;
        }

        if sound_type == AudioType::Streaming && uninterruptable && event.receiving_instance.is_none() {
            self.set_disallow_speech(true);
        }

        if sound_type == AudioType::Music {
            self.current_music_track = event.get_event_name().to_string();
        } else if sound_type == AudioType::SoundEffect {
            if let Some(sound_mgr) = &mut self.sound_manager {
                if event.is_positional_audio() {
                    sound_mgr.notify_of_3d_sample_start();
                } else {
                    sound_mgr.notify_of_2d_sample_start();
                }
            }
        }

        self.track_active_event(&event);
    }

    /// C++ `MilesAudioManager::friend_forcePlayAudioEventRTS` (2971-3017).
    /// Mission-briefing force-play at the speech slider volume.
    pub fn friend_force_play_audio_event_rts(&mut self, event_to_play: &AudioEventRts) {
        #[cfg(all(target_arch = "wasm32", target_os = "unknown", feature = "browser-audio"))]
        if self.browser_audio_content.is_some()
            && (event_to_play.get_is_logical_audio() || event_to_play.needs_ambient_audio_owner())
        {
            self.report_play_failure(
                event_to_play.get_event_name(),
                "browser audio requires a receiving audio owner",
            );
            return;
        }
        let mut event = event_to_play.clone();
        if event.get_audio_event_info().is_none() {
            if let Some(info) = self.find_audio_event_info(event.get_event_name()) {
                event.set_audio_event_info(info);
            }
        }
        let Some(info) = event.get_audio_event_info() else {
            self.report_play_failure(
                event_to_play.get_event_name(),
                "friend_forcePlayAudioEventRTS: unresolved event info",
            );
            return;
        };
        match info.sound_type {
            AudioType::Music if !self.is_on(AudioAffect::Music) => return,
            AudioType::SoundEffect
                if !self.is_on(AudioAffect::Sound) || !self.is_on(AudioAffect::Sound3D) =>
            {
                return;
            }
            AudioType::Streaming if !self.is_on(AudioAffect::Speech) => return,
            _ => {}
        }

        let paths = self.audio_paths();
        event.generate_filename_with_settings(&paths, &mut self.audio_random);
        event.generate_play_info_with_settings(&paths, &mut self.audio_random);
        if info.is_authored_silence() {
            return;
        }
        for (name, volume) in &self.adjusted_volumes {
            if *name == event.get_event_name() {
                event.set_volume(*volume);
                break;
            }
        }

        // C++ applies event.getVolume() * speech slider once on the raw HAUDIO.
        // RodioPlaybackHook::play already multiplies via miles_get_effective_volume.
        let handle = self.allocate_new_handle();
        event.set_playing_handle(handle);

        event.playback_sliders = Some(self.event_volume_sliders(&event));
        let hook_result = self.playback_recipient.with_hook(|hook| hook.play(&event));
        let play_ok = match hook_result {
            Some(Ok(())) | None => true,
            Some(Err(msg)) => {
                self.report_play_failure(event.get_event_name(), &msg);
                false
            }
        };
        if play_ok {
            self.audio_force_played.push(event);
        }
    }

    pub fn force_played_count(&self) -> usize {
        self.audio_force_played.len()
    }

    pub fn force_played_volume(&self) -> Option<Real> {
        self.audio_force_played
            .last()
            .map(AudioEventRts::get_volume)
    }

    pub fn get_zoom_volume(&self) -> Real {
        self.zoom_volume
    }

    pub fn allocate_new_handle(&mut self) -> AudioHandle {
        let handle = self.audio_handle_pool;
        self.audio_handle_pool = self.audio_handle_pool.wrapping_add(1);
        handle
    }

    pub fn lose_focus(&mut self) {
        // Save current volumes and set to 0
        self.saved_values = Some([
            self.system_music_volume,
            self.system_sound_volume,
            self.system_sound_3d_volume,
            self.system_speech_volume,
        ]);

        self.system_music_volume = 0.0;
        self.system_sound_volume = 0.0;
        self.system_sound_3d_volume = 0.0;
        self.system_speech_volume = 0.0;
        self.music_volume = self.script_music_volume * self.system_music_volume;
        self.sound_volume = self.script_sound_volume * self.system_sound_volume;
        self.sound_3d_volume = self.script_sound_3d_volume * self.system_sound_3d_volume;
        self.speech_volume = self.script_speech_volume * self.system_speech_volume;
        self.volume_has_changed = true;
    }

    pub fn regain_focus(&mut self) {
        if let Some(saved) = self.saved_values.take() {
            self.system_music_volume = saved[0];
            self.system_sound_volume = saved[1];
            self.system_sound_3d_volume = saved[2];
            self.system_speech_volume = saved[3];
            self.music_volume = self.script_music_volume * self.system_music_volume;
            self.sound_volume = self.script_sound_volume * self.system_sound_volume;
            self.sound_3d_volume = self.script_sound_3d_volume * self.system_sound_3d_volume;
            self.speech_volume = self.script_speech_volume * self.system_speech_volume;
            self.volume_has_changed = true;
        }
    }

    pub fn pause_audio(&mut self, which: AudioAffect) {
        let handles: Vec<AudioHandle> = self
            .active_audio_events
            .values()
            .filter(|event| event_matches_audio_affect(event, which))
            .map(|event| event.get_playing_handle())
            .collect();

        let _ = self.playback_recipient.with_hook(|hook| {
            for handle in handles {
                hook.pause(handle);
            }
        });

        // C++ MilesAudioManager::pauseAudio (MilesAudioManager.cpp:569-583)
        // erases pending AR_Play requests so they cannot fire after resume.
        self.audio_requests
            .retain(|request| request.request != RequestType::Play);
    }

    pub fn resume_audio(&mut self, which: AudioAffect) {
        let handles: Vec<AudioHandle> = self
            .active_audio_events
            .values()
            .filter(|event| event_matches_audio_affect(event, which))
            .map(|event| event.get_playing_handle())
            .collect();

        if self
            .playback_recipient
            .with_hook(|hook| {
                for handle in handles {
                    hook.resume(handle);
                }
            })
            .is_some()
        {
            return;
        }

        if affect_has(which, AudioAffect::SoundEffects) || affect_has(which, AudioAffect::All) {
            if let Some(sound_mgr) = &mut self.sound_manager {
                sound_mgr.reset();
                sound_mgr.update();
            }
        }
    }

    /// C++ `MilesAudioManager::stopAudio` (MilesAudioManager.cpp:471-524).
    /// Sets playing entries stopped; `processPlayingList` releases them. Here
    /// we release immediately so paused Rodio sinks cannot stay as zombies.
    pub fn stop_audio(&mut self, which: AudioAffect) {
        let handles: Vec<AudioHandle> = self
            .active_audio_events
            .values()
            .filter(|event| event_matches_audio_affect(event, which))
            .map(|event| event.get_playing_handle())
            .collect();
        for handle in handles {
            self.release_playing_handle(handle);
        }
    }

    pub fn translate_speaker_type_to_unsigned_int(&self, speaker_type: &str) -> UnsignedInt {
        for (i, &speaker) in SPEAKER_TYPES.iter().enumerate() {
            if speaker == speaker_type {
                return i as UnsignedInt;
            }
        }
        0
    }

    pub fn translate_unsigned_int_to_speaker_type(
        &self,
        speaker_type: UnsignedInt,
    ) -> &'static str {
        let index = speaker_type as usize;
        if index < SPEAKER_TYPES.len() {
            SPEAKER_TYPES[index]
        } else {
            SPEAKER_TYPES[0]
        }
    }

    /// Get the number of 2D samples configured
    pub fn get_num_2d_samples(&self) -> Int {
        self.audio_settings.sample_count_2d
    }

    /// Get the number of 3D samples configured
    pub fn get_num_3d_samples(&self) -> Int {
        self.audio_settings.sample_count_3d
    }
}
