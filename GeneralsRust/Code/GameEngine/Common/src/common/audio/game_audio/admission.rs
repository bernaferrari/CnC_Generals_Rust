//! Event submission, variation preparation, and admission checks on `AudioManager`.

use super::*;

impl AudioManager {
    /// Add an audio event to be played
    pub fn add_audio_event(&mut self, event_to_add: &AudioEventRts) -> AudioHandle {
        self.add_audio_event_with_submission(event_to_add, AudioSubmission::Ambient(None))
    }

    /// Submit a sound with a fixed position and player from the receiving FX world.
    pub fn add_static_fx_audio_in(
        &mut self,
        event: &AudioEventRts,
        common: &crate::common::common_services::CommonServices,
    ) -> AudioHandle {
        use super::super::audio_event_rts::{AudioSelectionStreams, OwnerType};
        use crate::common::common_services::ReceivingLogicRandom;

        if !matches!(event.get_owner_type(), OwnerType::Positional | OwnerType::Invalid) {
            return AHSV_ERROR;
        }

        let mut audio = std::mem::take(&mut self.audio_random);
        let handle = self.add_audio_event_with_submission_and_selection(
            event,
            AudioSubmission::StaticFx(common),
            &mut AudioSelectionStreams {
                logic: &mut ReceivingLogicRandom::new(common),
                audio: &mut audio,
            },
            false,
            None,
        );
        self.audio_random = audio;
        handle
    }

    /// Submit from an already-borrowed object. C++ reads the owner's player
    /// during shouldPlayLocally; the driving simulation supplies that same
    /// fact without an ambient lookup of its write-locked object. Queued audio
    /// keeps the original object ID and its dynamic position/owner resolution.
    pub fn add_audio_event_for_player(
        &mut self,
        event_to_add: &AudioEventRts,
        owner_player_index: Int,
    ) -> AudioHandle {
        self.add_audio_event_with_submission(
            event_to_add,
            AudioSubmission::Ambient(Some(owner_player_index)),
        )
    }

    /// Admit an event using facts already captured from its driving instance.
    /// The queued event retains its original object and player identity.
    pub fn add_audio_event_with_locality(
        &mut self,
        event_to_add: &AudioEventRts,
        locality: &AudioSubmissionLocality,
    ) -> AudioHandle {
        self.add_audio_event_with_submission(event_to_add, AudioSubmission::Explicit(locality))
    }

    /// FX admission through receiving player facts and sound-selection streams.
    pub fn add_audio_event_with_locality_and_selection(
        &mut self,
        event_to_add: &AudioEventRts,
        locality: &AudioSubmissionLocality,
        selection: &mut dyn super::super::audio_event_rts::AudioEventSelection,
    ) -> AudioHandle {
        self.add_audio_event_with_submission_and_selection(
            event_to_add,
            AudioSubmission::Explicit(locality),
            selection,
            false,
            None,
        )
    }

    pub fn add_audio_event_with_policy(
        &mut self,
        event: &AudioEventRts,
        locality: &AudioSubmissionLocality,
        selection: &mut dyn super::super::audio_event_rts::AudioEventSelection,
        policy: &super::super::script_policy::ScriptAudioPolicy,
        prepared: bool,
    ) -> AudioHandle {
        self.add_audio_event_with_submission_and_selection(
            event,
            AudioSubmission::Explicit(locality),
            selection,
            prepared,
            Some(policy),
        )
    }

    pub fn add_audio_event_for_instance(
        &mut self,
        event: &AudioEventRts,
        locality: &AudioSubmissionLocality,
        instance: &AudioInstance,
    ) -> AudioHandle {
        self.add_audio_event_with_submission(event, AudioSubmission::Receiving(locality, instance))
    }

    fn add_audio_event_with_submission(
        &mut self,
        event_to_add: &AudioEventRts,
        submission: AudioSubmission<'_>,
    ) -> AudioHandle {
        #[cfg(all(target_arch = "wasm32", target_os = "unknown", feature = "browser-audio"))]
        if self.browser_audio_content.is_some() && event_to_add.get_is_logical_audio() {
            self.report_play_failure(event_to_add.get_event_name(), "browser audio requires the receiving logical random stream");
            return AHSV_ERROR;
        }
        let mut audio_random = std::mem::take(&mut self.audio_random);
        let handle = self.add_audio_event_with_submission_and_selection(
            event_to_add,
            submission,
            &mut super::super::audio_event_rts::AmbientAudioSelection(&mut audio_random),
            false,
            None,
        );
        self.audio_random = audio_random;
        handle
    }

    /// Resolve variation at the originating callback without publishing a play
    /// request. A detached native map keeps this owned event until commit.
    pub fn prepare_audio_event_with_selection(
        &self,
        event: &AudioEventRts,
        selection: &mut dyn super::super::audio_event_rts::AudioEventSelection,
    ) -> Result<Option<AudioEventRts>, String> {
        self.prepare_audio_event(event, selection, None)
    }

    pub fn prepare_audio_event_for_instance(
        &self,
        event: &AudioEventRts,
        selection: &mut dyn super::super::audio_event_rts::AudioEventSelection,
        instance: &AudioInstance,
    ) -> Result<Option<AudioEventRts>, String> {
        self.prepare_audio_event(event, selection, Some(instance))
    }

    fn prepare_audio_event(
        &self,
        event: &AudioEventRts,
        selection: &mut dyn super::super::audio_event_rts::AudioEventSelection,
        instance: Option<&AudioInstance>,
    ) -> Result<Option<AudioEventRts>, String> {
        let mut event = event.clone();
        if let Some(instance) = instance {
            event.admit_instance(instance);
        }
        let sound_type = if let Some(info) = event.get_audio_event_info() {
            info.sound_type
        } else {
            let info = self
                .find_audio_event_info(event.get_event_name())
                .ok_or_else(|| {
                    format!("unknown receiving FX sound '{}'", event.get_event_name())
                })?;
            let sound_type = info.sound_type;
            event.set_volume(info.volume);
            event.set_audio_event_info(info);
            sound_type
        };
        let enabled = match sound_type {
            AudioType::Music => self.is_on(AudioAffect::Music),
            AudioType::SoundEffect => {
                self.is_on(AudioAffect::Sound) && self.is_on(AudioAffect::Sound3D)
            }
            AudioType::Streaming => self.is_on(AudioAffect::Speech) && !self.speech_locked(&event),
        };
        if !enabled {
            return Ok(None);
        }
        let paths = self.audio_paths();
        event.generate_filename_with_selection(&paths, selection);
        event.generate_play_info_with_selection(&paths, selection);
        Ok(Some(event))
    }
    /// Admit an already selected event without another instance's random draw.
    pub fn add_prepared_audio_event_with_locality(
        &mut self,
        event: &AudioEventRts,
        locality: &AudioSubmissionLocality,
    ) -> AudioHandle {
        self.add_prepared_audio_event(event, AudioSubmission::Explicit(locality))
    }

    pub fn add_prepared_audio_event_for_instance(
        &mut self,
        event: &AudioEventRts,
        locality: &AudioSubmissionLocality,
        instance: &AudioInstance,
    ) -> AudioHandle {
        self.add_prepared_audio_event(event, AudioSubmission::Receiving(locality, instance))
    }

    fn add_prepared_audio_event(
        &mut self,
        event: &AudioEventRts,
        submission: AudioSubmission<'_>,
    ) -> AudioHandle {
        let mut audio_random = std::mem::take(&mut self.audio_random);
        let handle = self.add_audio_event_with_submission_and_selection(
            event,
            submission,
            &mut super::super::audio_event_rts::AmbientAudioSelection(&mut audio_random),
            true,
            None,
        );
        self.audio_random = audio_random;
        handle
    }

    pub(super) fn add_audio_event_with_submission_and_selection(
        &mut self,
        event_to_add: &AudioEventRts,
        submission: AudioSubmission<'_>,
        selection: &mut dyn super::super::audio_event_rts::AudioEventSelection,
        prepared: bool,
        policy: Option<&super::super::script_policy::ScriptAudioPolicy>,
    ) -> AudioHandle {
        if event_to_add.get_event_name().is_empty() || event_to_add.get_event_name() == "NoSound" {
            return AHSV_NO_SOUND;
        }

        #[cfg(all(target_arch = "wasm32", target_os = "unknown", feature = "browser-audio"))]
        if self.browser_audio_content.is_some()
            && (matches!(submission, AudioSubmission::Ambient(_) | AudioSubmission::StaticFx(_))
                || (prepared && event_to_add.get_is_logical_audio())
                || event_to_add.needs_ambient_audio_owner())
        {
            self.report_play_failure(
                event_to_add.get_event_name(),
                "browser audio requires explicit locality and a receiving audio owner",
            );
            return AHSV_ERROR;
        }

        let mut audio_event = event_to_add.clone();
        if let AudioSubmission::Receiving(_, instance) = submission {
            audio_event.admit_instance(instance);
        }
        if let AudioSubmission::Receiving(locality, _) | AudioSubmission::Explicit(locality) =
            submission
        {
            audio_event.receiving_shroud_clear = locality.position_shroud_clear;
        }
        if audio_event.get_audio_event_info().is_none() {
            if let Some(info) = self.find_audio_event_info(event_to_add.get_event_name()) {
                audio_event.set_audio_event_info(info);
            }
        }

        let Some(resolved_info) = audio_event.get_audio_event_info() else {
            // C++ addAudioEvent returns AHSV_Error for unknown names
            // (GameAudio.cpp:393-395); report once so a silent event name is
            // visible in the log instead of a dropped handle.
            let name = audio_event.get_event_name();
            let reason = "addAudioEvent: event name unresolved";
            match submission {
                AudioSubmission::StaticFx(common) => {
                    report_play_failure_once_in(common, name, reason);
                }
                _ => self.report_play_failure(name, reason),
            }
            return AHSV_ERROR;
        };
        let sound_type = resolved_info.sound_type;
        let authored_silence = resolved_info.is_authored_silence();
        #[cfg(all(target_arch = "wasm32", target_os = "unknown", feature = "browser-audio"))]
        if self.browser_audio_content.is_some()
            && !authored_silence
            && audio_event.receiving_shroud_clear.is_none()
            && audio_event.is_positional_audio()
            && (resolved_info.type_field & super::super::audio_event_rts::ST_SHROUDED) != 0
            && (resolved_info.type_field & ST_GLOBAL) == 0
            && resolved_info.priority != AudioPriority::Critical
        {
            self.report_play_failure(audio_event.get_event_name(), "browser audio requires a receiving shroud observation for this sound");
            return AHSV_ERROR;
        }

        // Check if audio type is enabled
        match sound_type {
            AudioType::Music => {
                if !self.is_on(AudioAffect::Music) {
                    return AHSV_NO_SOUND;
                }
            }
            AudioType::SoundEffect => {
                if !self.is_on(AudioAffect::Sound) || !self.is_on(AudioAffect::Sound3D) {
                    return AHSV_NO_SOUND;
                }
            }
            AudioType::Streaming => {
                if !self.is_on(AudioAffect::Speech) {
                    return AHSV_NO_SOUND;
                }
            }
        }

        // Check if we're disallowing speech
        if sound_type == AudioType::Streaming && self.speech_locked(&audio_event) {
            return AHSV_NO_SOUND;
        }

        let handle = self.allocate_new_handle();
        audio_event.set_playing_handle(handle);
        let paths = self.audio_paths();
        if !prepared {
            audio_event.generate_filename_with_selection(&paths, selection);
            // C++ GameAudio.cpp:424 writes the chosen index back onto the caller's event.
            event_to_add.set_playing_audio_index(audio_event.get_playing_audio_index());
            audio_event.generate_play_info_with_selection(&paths, selection);
        }

        // Match Miles' empty-filename handling, after consuming the event's play-info draws.
        if authored_silence {
            return AHSV_NO_SOUND;
        }

        if let Some(policy) = policy {
            audio_event.owned_script_volumes = Some(policy.volumes);
            if let Some(volume) = policy.override_for(audio_event.get_event_name()) {
                audio_event.set_volume(volume);
            }
        } else if audio_event.owned_script_volumes.is_none() {
            for (name, volume) in &self.adjusted_volumes {
                if *name == audio_event.get_event_name() {
                    audio_event.set_volume(*volume);
                    break;
                }
            }
        }

        if !audio_event.get_uninterruptable()
            && !match submission {
                AudioSubmission::Ambient(owner_player_index) => {
                    self.should_play_locally_for_player(&audio_event, owner_player_index)
                }
                AudioSubmission::StaticFx(common) => {
                    self.should_play_locally_for_player_in(&audio_event, None, Some(common))
                }
                AudioSubmission::Explicit(locality) | AudioSubmission::Receiving(locality, _) => {
                    locality.should_play_locally(&resolved_info)
                }
            }
        {
            return AHSV_NOT_FOR_LOCAL;
        }

        // Check if volume is too low
        if audio_event.get_volume() < self.audio_settings.min_volume {
            return AHSV_MUTED;
        }
        // C++ AudioManager::addAudioEvent then MusicManager/SoundManager queue AR_Play
        // (GameMusic.cpp:70-75, GameSounds.cpp:114-121). Miles processRequestList
        // honors delay and checkForSample before playAudioEvent.
        if sound_type != AudioType::Music {
            let queries = self.play_now_queries(&audio_event, false);
            let allowed = if let Some(sound_mgr) = &self.sound_manager {
                let common = match submission {
                    AudioSubmission::StaticFx(common) => Some(common),
                    _ => None,
                };
                let mut receiving_shroud = |pos: &Coord3D| {
                    let resolver = common.and_then(|common| {
                        common.system.audio_hooks.lock().shroud_resolver.clone()
                    });
                    resolver.is_none_or(|resolver| resolver.is_position_visible_to_local_player(pos))
                };
                sound_mgr.can_play_now_checked_lazy(
                    &mut audio_event,
                    &queries,
                    &mut |event| self.does_violate_limit(event),
                    common.map(|_| &mut receiving_shroud as &mut dyn FnMut(&Coord3D) -> bool),
                )
            } else {
                !self.does_violate_limit(&mut audio_event)
            };
            if !allowed {
                return AHSV_NO_SOUND;
            }
        }

        let request = AudioRequest::new_with_event(RequestType::Play, audio_event);
        self.append_audio_request(request);
        handle
    }
}
