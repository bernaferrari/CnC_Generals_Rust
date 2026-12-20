//! Audio request queue processing, sample checks, and pending/active/fading inspection.

use super::*;

impl AudioManager {
    pub fn allocate_audio_request(&self, use_audio_event: Bool) -> AudioRequest {
        let mut request = AudioRequest::default();
        request.use_pending_event = use_audio_event;
        request.requires_check_for_sample = false;
        request
    }

    pub fn append_audio_request(&mut self, request: AudioRequest) {
        self.audio_requests.push(request);
    }

    /// C++ `MilesAudioManager::processRequestList` (MilesAudioManager.cpp:2218-2238).
    pub fn process_request_list(&mut self) {
        self.process_request_list_with_visibility(&mut legacy_audio_visibility, None);
    }

    pub(super) fn process_request_list_with_visibility(
        &mut self,
        visible: &mut dyn FnMut(&Coord3D) -> bool,
        mut receiving: Option<ReceivingAudioPlayback<'_>>,
    ) {
        let mut i = 0;
        while i < self.audio_requests.len() {
            // The device can serve several sessions. Only the receiving session
            // can advance the delay and provide its current listener and shroud.
            if receiving.as_ref().is_some_and(|receiver| {
                self.audio_requests[i].get_pending_event().is_some_and(|event| {
                    event.receiving_instance.is_some() && !event.belongs_to_instance(receiver.instance)
                })
            }) {
                i += 1;
                continue;
            }
            if !self.should_process_request_this_frame(&self.audio_requests[i]) {
                self.adjust_request(i);
                i += 1;
                continue;
            }
            let missing_info_name = self.audio_requests[i]
                .get_pending_event()
                .and_then(|event| {
                    event
                        .get_audio_event_info()
                        .is_none()
                        .then(|| event.get_event_name().to_string())
                });
            if let Some(name) = missing_info_name {
                if let Some(info) = self.find_audio_event_info(&name) {
                    if let Some(event) = self.audio_requests[i].get_pending_event_mut() {
                        event.set_audio_event_info(info);
                    }
                }
            }

            if self.audio_requests[i].requires_check_for_sample() {
                let pending = self.audio_requests[i].get_pending_event();
                // A menu-only device pump may complete a timer, but the
                // receiving world must decide whether this sample can play.
                if receiving.is_none() && pending.is_some_and(|event| {
                    event.receiving_instance.is_some()
                        && event.is_positional_audio()
                        && event.get_audio_event_info().is_some_and(|info| {
                            info.sound_type == AudioType::SoundEffect
                                && info.type_field & super::super::audio_event_rts::ST_SHROUDED != 0
                                && info.type_field & ST_GLOBAL == 0
                                && info.priority != AudioPriority::Critical
                        })
                }) {
                    i += 1;
                    continue;
                }
                if let Some(probe) = &mut pending.cloned() {
                    let can_play = match &mut receiving {
                        Some(receiver) if probe.belongs_to_instance(receiver.instance) => {
                            self.check_event_can_play_now(probe, Some(receiver.shroud_clear))
                        }
                        _ => self.check_event_can_play_now(probe, None),
                    };
                    if !can_play {
                        self.audio_requests.remove(i);
                        continue;
                    }
                    if let Some(pending) = self.audio_requests[i].get_pending_event_mut() {
                        pending.set_handle_to_kill(probe.get_handle_to_kill());
                    }
                }
            }

            let request = self.audio_requests.remove(i);
            self.process_request(request, visible);
        }
    }

    /// C++ `MilesAudioManager::shouldProcessRequestThisFrame` (2483-2487).
    fn should_process_request_this_frame(&self, request: &AudioRequest) -> bool {
        if !request.use_pending_event {
            return true;
        }
        request
            .get_pending_event()
            .is_none_or(|event| event.get_delay() < MSEC_PER_LOGICFRAME_REAL)
    }

    /// C++ `MilesAudioManager::adjustRequest` (2491-2498).
    fn adjust_request(&mut self, index: usize) {
        let Some(request) = self.audio_requests.get_mut(index) else {
            return;
        };
        if !request.use_pending_event {
            return;
        }
        if let Some(event) = request.get_pending_event_mut() {
            event.decrement_delay(MSEC_PER_LOGICFRAME_REAL);
        }
        request.set_requires_check_for_sample(true);
    }

    /// C++ `MilesAudioManager::checkForSample` (2502-2519) + `canPlayNow` limit check.
    fn check_for_sample(&self, request: &AudioRequest) -> bool {
        if !request.use_pending_event {
            return true;
        }
        let Some(event) = request.get_pending_event() else {
            return true;
        };
        let mut probe = event.clone();
        self.check_event_can_play_now(&mut probe, None)
    }

    fn check_event_can_play_now(
        &self,
        event: &mut AudioEventRts,
        shroud_clear: Option<&mut dyn FnMut(&Coord3D) -> bool>,
    ) -> bool {
        let Some(info) = event.get_audio_event_info() else {
            return true;
        };
        if info.sound_type != AudioType::SoundEffect {
            return true;
        }
        let queries = self.play_now_queries(event, false);
        if let Some(sound_mgr) = &self.sound_manager {
            sound_mgr.can_play_now_checked_lazy(
                event,
                &queries,
                &mut |event| self.does_violate_limit(event),
                shroud_clear,
            )
        } else {
            self.does_violate_limit(event);
            true
        }
    }

    pub(super) fn play_now_queries(&self, event: &AudioEventRts, violates_limit: bool) -> PlayNowAudioQueries {
        let object_id = event.get_object_id();
        PlayNowAudioQueries {
            object_playing_voice: object_id != 0 && self.is_object_playing_voice_for(event),
            playing_lower_priority: self.is_playing_lower_priority(event),
            playing_already: self.is_playing_already(event),
            violates_limit,
        }
    }

    /// C++ `MilesAudioManager::processRequest` (2916-2935).
    fn process_request(
        &mut self,
        request: AudioRequest,
        visible: &mut dyn FnMut(&Coord3D) -> bool,
    ) {
        match request.request {
            RequestType::Stop => {
                if let Some(owner) = request.music_fade_owner() {
                    self.begin_queued_music_fade(owner);
                } else if let Some(handle) = request.get_handle() {
                    self.stop_playing_handle(handle);
                }
            }
            RequestType::Play => {
                if let Some(event) = request.take_pending_event() {
                    self.play_audio_event(event, visible);
                }
            }
            RequestType::Pause => {
                if let Some(handle) = request.get_handle() {
                    let _ = self.playback_recipient.with_hook(|hook| {
                        hook.pause(handle);
                    });
                }
            }
        }
    }

    pub fn pending_play_delay(&self) -> Option<Real> {
        self.audio_requests.iter().find_map(|request| {
            (request.request == RequestType::Play)
                .then(|| request.get_pending_event().map(AudioEventRts::get_delay))
                .flatten()
        })
    }

    /// Remove all audio requests from the queue
    pub fn remove_all_audio_requests(&mut self) {
        self.audio_requests.clear();
    }

    /// Actual pending AR_Play outputs in admission order, without copying or draining.
    pub fn pending_play_events(&self) -> impl Iterator<Item = &AudioEventRts> {
        self.audio_requests
            .iter()
            .filter(|request| request.request == RequestType::Play)
            .filter_map(AudioRequest::get_pending_event)
    }

    pub fn pending_play_request_count(&self) -> usize {
        self.audio_requests
            .iter()
            .filter(|request| request.request == RequestType::Play)
            .count()
    }

    /// Queued AR_Play request count for a single event name (diagnostic
    /// seam: did TheAudio accept this event?).
    pub fn pending_play_request_count_for(&self, event_name: &str) -> usize {
        self.audio_requests
            .iter()
            .filter(|request| {
                request.request == RequestType::Play
                    && request
                        .get_pending_event()
                        .is_some_and(|event| event.get_event_name() == event_name)
            })
            .count()
    }

    pub fn fading_audio_count(&self) -> usize {
        self.fading_audio.len()
    }

    pub fn volume_has_changed_flag(&self) -> bool {
        self.volume_has_changed
    }

    pub fn fading_frames(&self) -> UnsignedInt {
        self.fading_audio
            .first()
            .map(|fade| fade.frames_faded)
            .unwrap_or(0)
    }

    pub fn force_notify_completion_for_test(&mut self, handle: AudioHandle) -> bool {
        let Some(mut event) = self.active_audio_events.shift_remove(&handle) else {
            return false;
        };
        let restarted = self.notify_of_audio_completion(&mut event);
        if restarted {
            self.active_audio_events.insert(handle, event);
        }
        restarted
    }

    pub fn active_event_mut_for_test(&mut self, handle: AudioHandle) -> Option<&mut AudioEventRts> {
        self.active_audio_events.get_mut(&handle)
    }

    pub fn insert_playing_event_for_test(&mut self, event: AudioEventRts) {
        self.track_active_event(&event);
    }

    pub fn active_event_count(&self) -> usize {
        self.active_audio_events.len()
    }

    pub fn active_event_loop_count(&self, handle: AudioHandle) -> Option<Int> {
        self.active_audio_events
            .get(&handle)
            .map(|event| event.get_loop_count())
    }

    pub fn active_event_portion(&self, handle: AudioHandle) -> Option<PortionToPlay> {
        self.active_audio_events
            .get(&handle)
            .map(|event| event.get_next_play_portion())
    }

    pub(super) fn track_active_event(&mut self, event: &AudioEventRts) {
        let handle = event.get_playing_handle();
        if handle >= AHSV_FIRST_HANDLE {
            self.active_audio_events.insert(handle, event.clone());
        }
    }

    pub(super) fn purge_inactive_events(&mut self) {
        let _ = self.playback_recipient.with_hook(|hook| {
            self.active_audio_events
                .retain(|handle, _| hook.is_playing(*handle));
        });
    }
}
