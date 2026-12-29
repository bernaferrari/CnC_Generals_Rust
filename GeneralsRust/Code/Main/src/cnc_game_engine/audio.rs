#![allow(unused_imports, unused_variables, dead_code, non_snake_case)]
use super::*;
use rodio::buffer::SamplesBuffer;

const TONE_SAMPLE_RATE: rodio::SampleRate = rodio::SampleRate::new(44_100).expect("44_100 is non-zero");

impl CnCGameEngine {
    /// Move full resolved GameLogic requests into this engine's AudioManager
    /// after a completed logic step. The audio subsystem drains them next frame,
    /// preserving C++ GameEngine::update ordering and request metadata.
    pub(super) fn dispatch_game_logic_audio_events(&mut self) {
        let observer = self.receiving_audio_observer_target();
        let events = {
            let mut audio_service = super::native_audio_effects::NativeAudioService::receiving(
                &mut self.application.subsystem_manager,
            );
            self.game_logic.process_audio_events_with_receiving_audio(
                observer,
                audio_service.as_mut().map(|service| service.receiver()),
            )
        };
        self.queue_admitted_game_logic_audio(events);
    }

    pub(super) fn queue_admitted_game_logic_audio(
        &mut self,
        mut events: Vec<crate::game_logic::audio_dispatch_impl::AdmittedAudioRequest>,
    ) {
        // Suppress historical sounds before they can consume chatter pacing.
        // Forward seeks keep the live device, so its loops still need stops.
        if self.replay.seek_target.is_some() {
            events.retain_mut(
                crate::game_logic::audio_dispatch_impl::AdmittedAudioRequest::retain_during_seek,
            );
        }
        if let Some(audio) = self
            .application.subsystem_manager
            .get_mut::<crate::subsystem_manager::AudioManagerSubsystem>()
        {
            #[cfg(gpui_menu_native)]
            audio.set_battle_mix(self.application.gpui_menu.as_ref()
                .filter(|host| host.in_process_mode)
                .map_or(0, |host| host.play_value("BattleMix")));
            for event in events {
                #[cfg(gpui_menu_native)]
                if event.unit_response
                    && !event.is_playback_control()
                    && let Some(host) = self.application.gpui_menu.as_mut()
                    && !host.allow_unit_response(
                        self.render.host_direct_visual_world_epoch,
                        &event.event_type,
                        crate::platform::MonotonicInstant::now(),
                    )
                {
                    continue;
                }
                audio.queue_admitted_event(event);
            }
        }
    }

    pub(super) fn receiving_audio_observer_target(&self) -> Option<i32> {
        #[cfg(feature = "game_client")]
        {
            self.receiving_observer_look_at_player()
        }
        #[cfg(not(feature = "game_client"))]
        {
            None
        }
    }

    pub(super) fn queue_receiving_audio_event(
        &mut self,
        mut event: crate::game_logic::AudioEventRequest,
    ) {
        event.script_audio_policy = Some(self.game_logic.queued_audio_events.policy().clone());
        let observer = self.receiving_audio_observer_target();
        let locality = self
            .game_logic
            .receiving_audio_locality(observer, std::slice::from_ref(&event));
        let audio_owner = self
            .application.subsystem_manager
            .get::<crate::subsystem_manager::AudioManagerSubsystem>();
        let logic = &mut self.game_logic;
        let admitted = crate::game_logic::audio_dispatch_impl::admit_audio_request_with_info_lookup(
            event,
            locality.as_ref(),
            &mut |player, position| logic.receiving_audio_cell_shroud_clear(player, position),
            |name| audio_owner.and_then(|owner| owner.receiving_audio_event_info(name)),
        );
        if let (Some(mut event), Some(audio)) = (
            admitted,
            self.application.subsystem_manager
                .get_mut::<crate::subsystem_manager::AudioManagerSubsystem>(),
        ) {
            logic.bind_receiving_audio_object(&mut event);
            audio.queue_admitted_event(event);
        }
    }

    pub(super) fn toggle_pause(&mut self) -> Result<(), String> {
        // C++ has no dedicated pause screen: in-match pause is ESC /
        // MSG_META_OPTIONS -> ToggleQuitMenu (CommandXlat.cpp:3091-3094,
        // QuitMenu.cpp:260) — the pause is a side effect of the live
        // QuitMenu WND being visible. Route the host pause to that same
        // retail projection; the legacy software PauseMenu remains only as
        // the damaged-install fallback for a failed WND toggle.
        #[cfg(feature = "game_client")]
        if self.host_toggle_retail_quit_menu()? {
            info!(
                "Game {}",
                if self.pause.game_paused {
                    "PAUSED"
                } else {
                    "RESUMED"
                }
            );
            return Ok(());
        }

        self.host_set_paused(!self.pause.game_paused);

        info!(
            "Game {}",
            if self.pause.game_paused {
                "PAUSED"
            } else {
                "RESUMED"
            }
        );

        // Notify UI
        self.control.ui_manager.queue_event(if self.pause.game_paused {
            UIEvent::ChangeScreen(Screen::PauseMenu)
        } else {
            UIEvent::ChangeScreen(Screen::GameHUD)
        });

        Ok(())
    }

    pub(super) fn toggle_background_music(&mut self) {
        if let Some(audio) = self
            .application.subsystem_manager
            .get_mut::<crate::subsystem_manager::AudioManagerSubsystem>()
        {
            audio.toggle_music();
        }
    }

    /// Via `host_play_sound_effect`.
    pub(super) fn play_sound_effect(&mut self, sound_type: SoundType) {
        // Thin wrapper — UI SFX via host helper.
        self.host_play_sound_effect(sound_type);
    }

    pub(super) fn host_play_sound_effect(&mut self, sound_type: SoundType) {
        // Host UI SFX.
        // C++ `TheAudio->addAudioEvent` (`AudioManager::addAudioEvent`, GameAudio.cpp).
        // One play API: Common TheAudio / AudioManager when a live handle exists.
        // C++ CommandXlat.cpp:271-731 pickAndPlayUnitVoiceResponse — VoiceSelect /
        // VoiceMove / VoiceAttack from ThingTemplate. Never invent UnitSelect or
        // UnitCommand (those tokens are not in MiscAudio.ini / Voice.ini).
        let kind = match sound_type {
            SoundType::Select | SoundType::Command => return,
            SoundType::ConstructionComplete => "ConstructionComplete",
            SoundType::UnitReady => "UnitReady",
            SoundType::UpgradeComplete => "UpgradeComplete",
            SoundType::Hit => "WeaponHit",
            SoundType::Explosion => "Explosion",
            SoundType::Build => "BuildingComplete",
        };
        let audio = gamelogic::helpers::TheAudio::of(&self.game_logic.services.world_services);
        if crate::assets::audio::play_sound_through_the_audio(&audio, kind).is_some() {
            log::trace!("🔊 UI SFX via TheAudio: {kind}");
            return;
        }

        // Prefer presentation/host audio event residual when a frame is installed
        // (InGame path). Avoid dual synthetic rodio tones competing with event queue.
        if self.last_presentation_frame.is_some() {
            // Presentation path: leftover AudioManagerSubsystem queue only if
            // TheAudio produced no live handle. No GameLogic dual-write.
            let event = crate::game_logic::AudioEventRequest::new(kind);
            log::trace!("🔊 UI presentation audio: {}", event.event_type);
            self.queue_receiving_audio_event(event);
            return;
        }

        // Boot residual only — synthetic tones when no TheAudio handle.
        let output = match &self.sound.audio_output {
            Some(output) => output,
            None => {
                return;
            }
        };

        let sink = Player::connect_new(output.mixer());

        let (frequency, duration) = match sound_type {
            SoundType::Select | SoundType::Command => return,
            SoundType::ConstructionComplete => (900.0, 0.25),
            SoundType::UnitReady => (700.0, 0.2),
            SoundType::UpgradeComplete => (750.0, 0.22),
            SoundType::Hit => (300.0, 0.2),
            SoundType::Explosion => (150.0, 0.5),
            SoundType::Build => (1000.0, 0.3),
        };

        let sample_rate = TONE_SAMPLE_RATE.get();
        let samples: Vec<f32> = (0..(sample_rate as f32 * duration) as usize)
            .map(|i| {
                let t = i as f32 / sample_rate as f32;
                let envelope = 1.0 - (t / duration); // Fade out
                (t * frequency * 2.0 * std::f32::consts::PI).sin() * 0.2 * envelope
            })
            .collect();

        let source = SamplesBuffer::new(rodio::ChannelCount::MIN, TONE_SAMPLE_RATE, samples);
        sink.append(source);
        self.sound.sound_effects.push(sink);
    }

    pub(super) fn cleanup_sound_effects(&mut self) {
        self.sound.sound_effects.retain(|sink| !sink.empty());
    }

    /// C++ `GameEngine::update` `TheAudio->UPDATE()` (`GameEngine.cpp:736`).
    /// Live Common `AudioManager::update` drains AR_Play / fade / playing lists.
    pub(super) fn host_update_the_audio(&mut self) {
        self.publish_core_hud_camera_pose();
        // Temporary compatibility for attached sounds that still use Core's
        // spatial resolver. Device updates and EVA playback use
        // this application's explicitly borrowed service below.
        gamelogic::helpers::TheAudio::of(&self.game_logic.services.world_services).install_resolvers();
        let view = super::audio_view::CompletedAudioView::capture(&self.game_logic);
        let logic = &self.game_logic;
        if let Some(mut audio) =
            super::native_audio_effects::NativeAudioService::receiving(&mut self.application.subsystem_manager)
        {
            audio.update_with_view(logic, view.listener, &mut |position| view.is_on_screen(position));
        }
        // C++ GameEngine.cpp:738 TheGameClient->UPDATE() includes Eva::update
        // after TheAudio. Publish host frame first so Eva.cpp:271 is not 0.
        self.update_owned_eva();
    }

    /// C++ GameAudio.cpp:281-330: mic/listener from TheTacticalView camera.
    /// Outbound compatibility pose for remaining Core HUD/radar consumers.
    /// Native audio consumes CompletedAudioView directly and never reads this mirror.
    pub(super) fn publish_core_hud_camera_pose(&mut self) {
        #[cfg(feature = "game_client")]
        {
            use game_client::display::view::Point3;

            // Main camera is Y-up; GameClient View / C++ Coord3D is Z-up (X/Y ground).
            let target = Point3::new(
                self.game_logic.view.session_view.target.x,
                self.game_logic.view.session_view.target.z,
                self.game_logic.view.session_view.target.y,
            );
            // C++ look_to = Rotate_Z(angle) * (0,1,0) = (-sin(a), cos(a)).
            // Match heading of camera → look-at on the ground plane.
            let look_x = self.game_logic.view.session_view.target.x
                - self.game_logic.view.session_view.camera.camera_position.x;
            let look_y = self.game_logic.view.session_view.target.z
                - self.game_logic.view.session_view.camera.camera_position.z;
            let angle = f32::atan2(-look_x, look_y);
            let zoom = if self.game_logic.view.session_view.camera.camera_zoom.is_finite() {
                self.game_logic.view.session_view.camera.camera_zoom.max(0.05)
            } else {
                1.0
            };

            let session_view = &self.game_logic.view.session_view;
            self.control.game_client.get_view_mut(|view| {
                // Raw host pose write: no player-set scripted-camera cancels,
                // no per-frame init_height_for_map terrain rescan (ground
                // level stays with view init / map install). Pitch is
                // forwarded so HUD projections match the pitched render
                // camera instead of a flat view.
                view.sync_pose_from_host(
                    &target,
                    angle,
                    session_view.camera.camera_pitch_radians,
                    zoom,
                );
            });
        }
    }

    /// Native update borrows only immutable facts from the completed match frame.
    pub(super) fn update_owned_eva(&mut self) {
        #[cfg(feature = "game_client")]
        if let Some(pres) = self.last_presentation_frame.as_ref() {
            let player = pres
                .eva.context
                .local_player
                .as_ref()
                .map_or(-1, |p| p.index as i32);
            let facts = self
                .game_logic
                .receiving_audio_player_locality(self.receiving_audio_observer_target());
            let locality = crate::game_logic::audio_dispatch_impl::receiving_submission_locality(
                player,
                facts.as_ref(),
            );
            let logic = self.game_logic.host_mut();
            let random = &mut logic.view.session_view.client_random;
            let mut selection = crate::game_logic::SessionAudioSelection {
                logic: &logic.timing.logic_random,
                audio: &mut logic.view.session_view.audio_random,
            };
            let mut playback = super::native_audio_effects::NativeEvaPlayback {
                service: super::native_audio_effects::NativeAudioService::receiving(
                    &mut self.application.subsystem_manager,
                ),
                locality,
                selection: &mut selection,
            };
            self.voice.eva_recipient.speaker.update_with_playback(
                &pres.eva.context,
                &mut playback,
                &mut |lo, hi| random.next_int(lo, hi),
            );
        }
    }

}

#[cfg(test)]
mod tests {
    use crate::game_logic::audio_dispatch_impl::{
        AdmittedAudioRequest, admit_audio_request_with_info_lookup,
    };
    use crate::game_logic::{AudioEventRequest, GameLogic, ObjectId};
    use crate::presentation_frame::{PresentationEvent, PresentationFrame};
    use crate::subsystem_manager::{AudioManagerSubsystem, SubsystemManager};

    #[test]
    fn replay_seek_keeps_loop_stops_and_music_state_without_replaying_sounds() {
        let jet = ObjectId(7);
        let mut events: Vec<_> = [
            AudioEventRequest::new("RaptorAfterburner").with_object(jet).looping(),
            AudioEventRequest::new("MusicDisable"),
            AudioEventRequest::new("RaptorAfterburner").with_object(jet).stopping(),
            AudioEventRequest::new("TankExplosion"),
            AudioEventRequest::new("MusicEnable"),
        ]
        .into_iter()
        .map(|request| {
            admit_audio_request_with_info_lookup(request, None, &mut |_, _| true, |_| None)
                .expect("unrestricted audio")
        })
        .collect();
        events.retain_mut(AdmittedAudioRequest::retain_during_seek);
        let names: Vec<_> = events.iter().map(|e| e.event_type.as_str()).collect();
        assert_eq!(names, ["MusicDisable", "RaptorAfterburner", "MusicEnable"]);
        assert!(events[1].stop && events[1].object_loop_stop_only);
        assert_eq!(events[1].object_id, Some(jet));
    }

    #[test]
    fn observer_presentation_audio_uses_the_watched_players_directed_diplomacy() {
        use crate::game_logic::{Player, Team};
        use game_engine::common::audio::AudioLocalityRelationship;
        use game_engine::common::game_common::Relationship;
        let mut world = GameLogic::new();
        let mut spectator = Player::new(0, Team::USA, "Spectator", true);
        spectator.is_alive = false;
        let watched = Player::new(1, Team::China, "Watched", false);
        let mut source = Player::new(2, Team::GLA, "Source", false);
        source.set_map_relationship(1, Relationship::Allies);
        for player in [spectator, watched, source] {
            world.add_player(player);
        }
        let mut frame = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
        frame.events = vec![PresentationEvent::WeaponFireLoopStarted {
            unit: ObjectId(9),
            sound: "GunLoop".into(),
        }];
        let packet = frame.resolve_audio_events_from_logic(&world, Some(1));
        assert_eq!(packet.locality.local_player_index, 0);
        assert_eq!(
            packet.locality.players[&2].relationship_to_local,
            AudioLocalityRelationship::Allies,
        );
    }

    #[test]
    fn replay_seek_suppresses_presentation_starts_and_preserves_exact_weapon_stops() {
        let mut world = GameLogic::new();
        let mut frame = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
        frame.events = vec![
            PresentationEvent::WeaponFireLoopStarted {
                unit: ObjectId(9),
                sound: "GunLoop".into(),
            },
            PresentationEvent::WeaponFireLoopStopped {
                unit: ObjectId(7),
                sound: "GunLoop".into(),
            },
        ];
        let mut packet = frame.resolve_audio_events_from_logic(&world, None);
        assert_eq!(packet.events.len(), 2);
        packet.retain_seek_controls();
        let mut manager = SubsystemManager::new();
        AudioManagerSubsystem::install_test_queue(&mut manager);
        PresentationFrame::dispatch_pre_resolved_audio_events(
            manager.get_mut::<AudioManagerSubsystem>().unwrap(),
            packet,
        );
        let delivered = AudioManagerSubsystem::take_test_queue(&mut manager);
        assert_eq!(delivered.len(), 1);
        assert_eq!(delivered[0].object_id, Some(ObjectId(7)));
        assert_eq!(delivered[0].event_type, "GunLoop");
        assert!(delivered[0].stop && delivered[0].object_loop_stop_only);
    }
}
