// Characterization coverage for the mission script runtime and action dispatch.

#[cfg(test)]
mod tests {
    use super::*;
    use generals_sim::scripting::program::{
        Condition, ConditionType, Coord3D, OrCondition, Parameter, ParameterType, Script,
        ScriptAction, ScriptActionType, ScriptGroup, ScriptList,
    };
    use gamelogic::scripting::engine::{
        ScriptEngine, ScriptEngineHandle, get_script_engine, initialize_script_engine,
    };

    #[test]
    fn poisoned_notification_queue_preserves_existing_and_next_handler_actions() {
        let hooks = MissionScriptHooks::new();
        let handler = MissionScriptActionHandler::new(hooks.clone());
        handler.set_radar_forced(true).unwrap();
        hooks.poison_notifications_for_test();
        handler.set_radar_forced(false).unwrap();
        assert_eq!(hooks.drain_radar_forced_updates(), vec![true, false]);
        assert!(hooks.drain_radar_forced_updates().is_empty());
        assert!(!hooks.notifications.is_poisoned());
    }

    #[test]
    fn poisoned_notification_queue_recovers_grouped_camera_drain_and_clear() {
        let hooks = MissionScriptHooks::new();
        hooks.push_camera_move(Vec3::new(1.0, 2.0, 3.0));
        hooks.push_camera_move_home();
        hooks.queue_warehouse_set_value("Depot", 700);
        hooks.poison_notifications_for_test();
        let focus = hooks.take_camera_focus_requests();
        assert_eq!(focus.moves, vec![Vec3::new(1.0, 2.0, 3.0)]);
        assert_eq!(focus.move_home.len(), 1);
        assert!(hooks.take_camera_focus_requests().moves.is_empty());
        hooks.poison_notifications_for_test();
        hooks.clear_warehouse_set_values();
        assert!(hooks.drain_warehouse_set_values().is_empty());
        hooks.queue_warehouse_set_value("Depot", 900);
        assert_eq!(
            hooks.drain_warehouse_set_values(),
            vec![("Depot".into(), 900)]
        );
    }

    #[test]
    fn poisoned_notification_queue_is_local_to_its_hooks() {
        let first = MissionScriptHooks::new();
        let second = MissionScriptHooks::new();
        first.queue_warehouse_set_value("Depot", 100);
        second.queue_warehouse_set_value("Depot", 200);
        first.poison_notifications_for_test();
        assert!(!second.notifications.is_poisoned());
        assert_eq!(
            second.drain_warehouse_set_values(),
            vec![("Depot".into(), 200)]
        );
        assert_eq!(
            first.drain_warehouse_set_values(),
            vec![("Depot".into(), 100)]
        );
    }

    #[test]
    fn handler_forwards_camera_pitch_rotate_and_mod_requests() {
        let hooks = MissionScriptHooks::new();
        let handler = MissionScriptActionHandler::new(hooks.clone());

        handler
            .set_camera_pitch(1.25, 2.0, 0.5, 0.25)
            .expect("pitch action should succeed");
        handler
            .rotate_camera(0.5, 3.0, 0.2, 0.4)
            .expect("rotate action should succeed");
        handler
            .camera_mod_set_final_zoom(0.8, 0.3, 0.1)
            .expect("camera mod final zoom should succeed");
        handler
            .camera_mod_set_final_pitch(1.1, 0.25, 0.15)
            .expect("camera mod final pitch should succeed");
        handler
            .camera_mod_freeze_time()
            .expect("camera mod freeze time should succeed");
        handler
            .camera_mod_freeze_angle()
            .expect("camera mod freeze angle should succeed");
        handler
            .camera_mod_set_final_speed_multiplier(4)
            .expect("camera mod final speed multiplier should succeed");
        handler
            .camera_mod_set_rolling_average(6)
            .expect("camera mod rolling average should succeed");
        handler
            .set_visual_speed_multiplier(3)
            .expect("visual speed multiplier should succeed");
        handler.freeze_time().expect("freeze time should succeed");
        handler
            .unfreeze_time()
            .expect("unfreeze time should succeed");
        handler
            .set_fps_limit(120)
            .expect("set fps limit should succeed");

        let pitch = hooks.drain_camera_pitch_requests();
        assert_eq!(pitch.len(), 1);
        assert!((pitch[0].pitch - 1.25).abs() < f32::EPSILON);
        assert!((pitch[0].duration_seconds - 2.0).abs() < f32::EPSILON);
        assert!((pitch[0].ease_in_seconds - 0.5).abs() < f32::EPSILON);
        assert!((pitch[0].ease_out_seconds - 0.25).abs() < f32::EPSILON);

        let rotate = hooks.drain_camera_rotate_requests();
        assert_eq!(rotate.len(), 1);
        assert!((rotate[0].rotations - 0.5).abs() < f32::EPSILON);
        assert!((rotate[0].duration_seconds - 3.0).abs() < f32::EPSILON);
        assert!((rotate[0].ease_in_seconds - 0.2).abs() < f32::EPSILON);
        assert!((rotate[0].ease_out_seconds - 0.4).abs() < f32::EPSILON);

        let final_zoom = hooks.drain_camera_mod_final_zoom_requests();
        assert_eq!(final_zoom.len(), 1);
        assert!((final_zoom[0].zoom - 0.8).abs() < f32::EPSILON);
        assert!((final_zoom[0].ease_in - 0.3).abs() < f32::EPSILON);
        assert!((final_zoom[0].ease_out - 0.1).abs() < f32::EPSILON);

        let final_pitch = hooks.drain_camera_mod_final_pitch_requests();
        assert_eq!(final_pitch.len(), 1);
        assert!((final_pitch[0].pitch - 1.1).abs() < f32::EPSILON);
        assert!((final_pitch[0].ease_in - 0.25).abs() < f32::EPSILON);
        assert!((final_pitch[0].ease_out - 0.15).abs() < f32::EPSILON);

        let timing = hooks.take_camera_timing_requests();
        assert!(timing.freeze_camera_time);
        assert_eq!(timing.final_speed.unwrap().multiplier, 4);
        assert_eq!(timing.rolling_average.unwrap().frames, 6);
        assert_eq!(timing.visual_speed.unwrap().multiplier, 3);
        assert_eq!(timing.freeze_script_time, Some(false));
        assert_eq!(timing.fps_limit.unwrap().fps, 120);
        let freeze_angle = hooks.drain_camera_mod_freeze_angle_requests();
        assert_eq!(freeze_angle.len(), 1);

        let drained = hooks.take_camera_timing_requests();
        assert!(!drained.freeze_camera_time);
        assert!(drained.final_speed.is_none());
        assert!(drained.rolling_average.is_none());
        assert!(drained.visual_speed.is_none());
        assert!(drained.freeze_script_time.is_none());
        assert!(drained.fps_limit.is_none());
    }

    #[test]
    fn handler_forwards_oversize_terrain_requests() {
        let hooks = MissionScriptHooks::new();
        let handler = MissionScriptActionHandler::new(hooks.clone());

        handler
            .oversize_terrain(2)
            .expect("oversize terrain request should succeed");
        handler
            .oversize_terrain(0)
            .expect("reset oversize terrain request should succeed");

        let requests = hooks.drain_oversize_terrain_requests();
        assert_eq!(requests, vec![2, 0]);
    }

    #[test]
    fn handler_forwards_border_shroud_requests() {
        let hooks = MissionScriptHooks::new();
        let handler = MissionScriptActionHandler::new(hooks.clone());

        handler
            .set_border_shroud_level(32)
            .expect("set_border_shroud_level should succeed");
        handler
            .set_border_shroud_level(128)
            .expect("set_border_shroud_level should succeed");

        let requests = hooks.drain_border_shroud_levels();
        assert_eq!(requests, vec![32, 128]);
    }

    #[test]
    fn handler_forwards_military_caption_duration_as_milliseconds() {
        let hooks = MissionScriptHooks::new();
        let handler = MissionScriptActionHandler::new(hooks.clone());

        handler
            .military_caption("SCRIPT:Briefing", 2500)
            .expect("military caption request should succeed");

        let captions = hooks.drain_military_captions();
        assert_eq!(captions.len(), 1);
        assert_eq!(captions[0].text, "SCRIPT:Briefing");
        assert_eq!(captions[0].duration_ms, 2500);
    }

    #[test]
    fn speech_subtitle_label_matches_cpp_dialogevent_shape() {
        assert_eq!(
            speech_subtitle_label("USA01Intro"),
            "DIALOGEVENT:USA01IntroSubtitle"
        );
    }

    #[test]
    fn speech_subtitle_requires_displayable_localized_text() {
        assert_eq!(
            speech_subtitle_label_if_displayable("Briefing", |label| {
                assert_eq!(label, "DIALOGEVENT:BriefingSubtitle");
                Some("Commander online".to_string())
            }),
            Some("DIALOGEVENT:BriefingSubtitle".to_string())
        );
        assert_eq!(
            speech_subtitle_label_if_displayable("Briefing", |_| None),
            None
        );
        assert_eq!(
            speech_subtitle_label_if_displayable("Briefing", |_| Some(String::new())),
            None
        );
        assert_eq!(
            speech_subtitle_label_if_displayable("Briefing", |_| Some("* hidden".to_string())),
            None
        );
    }

    #[test]
    fn has_finished_speech_uses_audio_length_not_one_frame() {
        let engine = gamelogic::scripting::engine::ScriptEngine::new_in_published_world().unwrap();
        // The C++ lookup returns zero for the missing audio event, so it is due now.
        assert!(engine.is_speech_complete_at_frame("", false, 10));
        let mut tail = engine.snapshot_xfer_tail();
        assert_eq!(tail.testing_speech, [(String::new(), 10)]);
        assert!(engine.is_speech_complete_at_frame("", true, 10));
        assert!(engine.snapshot_xfer_tail().testing_speech.is_empty());
        // C++ 5-second audio length at30 logic FPS completes150 frames later.
        tail.testing_speech = vec![("Briefing".into(), 160)];
        engine.restore_xfer_tail(&tail);
        for frame in [10, 11, 159] {
            assert!(!engine.is_speech_complete_at_frame("Briefing", false, frame));
        }
        assert!(engine.is_speech_complete_at_frame("Briefing", true, 160));
        assert!(
            engine.snapshot_xfer_tail().testing_speech.is_empty(),
            "flush removes the completed speech tracker"
        );
    }

    #[test]
    fn has_finished_audio_uses_the_audio_length_not_one_frame() {
        let engine = gamelogic::scripting::engine::ScriptEngine::new_in_published_world().unwrap();
        assert!(engine.is_audio_complete_at_frame("", false, 10));
        let mut tail = engine.snapshot_xfer_tail();
        assert_eq!(tail.testing_audio, [(String::new(), 10)]);
        assert!(engine.is_audio_complete_at_frame("", true, 10));
        assert!(engine.snapshot_xfer_tail().testing_audio.is_empty());
        tail.testing_audio = vec![("Boom".into(), 160)];
        engine.restore_xfer_tail(&tail);
        for frame in [10, 11, 159] {
            assert!(!engine.is_audio_complete_at_frame("Boom", false, frame));
        }
        assert!(engine.is_audio_complete_at_frame("Boom", true, 160));
        assert!(
            engine.snapshot_xfer_tail().testing_audio.is_empty(),
            "flush removes the completed audio tracker"
        );
    }

    #[test]
    fn has_finished_video_uses_explicit_completion_list() {
        let engine = ScriptEngine::new_in_published_world().unwrap();
        let hooks = MissionScriptHooks::new();
        let handler = MissionScriptActionHandler::new(hooks);
        assert!(!engine.is_video_complete("IntroMovie", false));
        handler.movie_play_fullscreen("IntroMovie").unwrap();
        assert!(
            !engine.is_video_complete("IntroMovie", false),
            "playing or stopping a movie does not manufacture the source notification"
        );
        engine.notify_of_completed_video("IntroMovie");
        assert!(engine.is_video_complete("IntroMovie", true));
        assert!(!engine.is_video_complete("IntroMovie", false));
    }

    #[test]
    fn handler_forwards_radar_force_updates() {
        let hooks = MissionScriptHooks::new();
        let handler = MissionScriptActionHandler::new(hooks.clone());

        handler
            .set_radar_forced(true)
            .expect("radar force request should succeed");
        handler
            .set_radar_forced(false)
            .expect("radar revert request should succeed");

        assert_eq!(hooks.drain_radar_forced_updates(), vec![true, false]);
        assert!(hooks.drain_radar_forced_updates().is_empty());
    }

    #[test]
    fn zoom_camera_preserves_script_ease_parameters() {
        let hooks = MissionScriptHooks::new();
        let handler = MissionScriptActionHandler::new(hooks.clone());

        handler
            .zoom_camera(0.65, 4.0, 1.5, 1.0)
            .expect("zoom action should succeed");

        let zoom = hooks.drain_camera_zoom_requests();
        assert_eq!(zoom.len(), 1);
        assert!((zoom[0].zoom - 0.65).abs() < f32::EPSILON);
        assert!((zoom[0].duration_seconds - 4.0).abs() < f32::EPSILON);
        assert!((zoom[0].ease_in_seconds - 1.5).abs() < f32::EPSILON);
        assert!((zoom[0].ease_out_seconds - 1.0).abs() < f32::EPSILON);
    }

    #[test]
    fn new_map_fade_starts_on_receiving_interpreter_only() {
        crate::game_logic::game_logic::pose_owner_tests::isolated_at(
            module_path!(),
            "new_map_fade_starts_on_receiving_interpreter_only",
            || {
                use generals_sim::scripting::frame::TFade;
                let mut owner = crate::game_logic::GameLogic::new();
                let mut peer = crate::game_logic::GameLogic::new();
                for world in [&mut owner, &mut peer] {
                    world
                        .with_owned_script_engine(|engine, _| {
                            assert_eq!(engine.get_fade(), TFade::None);
                        })
                        .unwrap();
                }
                owner.initialize_scripts("ReceivingFadeProbe");
                owner
                    .with_owned_script_engine(|engine, _| {
                        // ScriptEngine.cpp newMap: fade from black over33 logic
                        // frames; the loader delegates instead of owning a copy.
                        assert_eq!(engine.get_fade(), TFade::Multiply);
                        assert_eq!(engine.get_fade_value(), 0.0);
                        let tail = engine.snapshot_xfer_tail();
                        assert_eq!(tail.min_fade, 1.0);
                        assert_eq!(tail.max_fade, 0.0);
                        assert_eq!(tail.fade_frames_increase, 0);
                        assert_eq!(tail.fade_frames_hold, 0);
                        assert_eq!(tail.fade_frames_decrease, 33);
                        assert_eq!(tail.cur_fade_frame, 0);
                    })
                    .unwrap();
                peer.with_owned_script_engine(|engine, _| {
                    assert_eq!(engine.get_fade(), TFade::None);
                    assert_eq!(engine.snapshot_xfer_tail().fade_frames_decrease, 0);
                })
                .unwrap();
            },
        );
    }

    #[test]
    fn handler_forwards_setup_and_look_toward_requests() {
        let hooks = MissionScriptHooks::new();
        let handler = MissionScriptActionHandler::new(hooks.clone());

        handler
            .setup_camera(10.0, 20.0, 30.0, 0.7, 1.1, 40.0, 50.0, 60.0)
            .expect("setup camera should succeed");
        handler
            .camera_look_toward_object(42, 3.0, 1.5, 0.4, 0.6)
            .expect("look toward object should succeed");
        handler
            .camera_look_toward_waypoint(100.0, 200.0, 5.0, 2.0, 0.5, 0.25, true)
            .expect("look toward waypoint should succeed");
        handler
            .camera_mod_look_toward(70.0, 80.0, 90.0)
            .expect("camera mod look toward should succeed");
        handler
            .camera_mod_final_look_toward(15.0, 25.0, 35.0)
            .expect("camera mod final look toward should succeed");
        handler
            .move_camera_to_selection()
            .expect("move camera to selection should succeed");
        handler
            .camera_move_home()
            .expect("camera move home should succeed");
        handler
            .camera_set_default(0.75, 12.0, 1.8)
            .expect("camera set default should succeed");
        handler
            .camera_enable_slave_mode("CineCameraRig", "CameraBone")
            .expect("camera enable slave mode should succeed");
        handler
            .camera_disable_slave_mode()
            .expect("camera disable slave mode should succeed");
        handler
            .screen_shake(3)
            .expect("screen shake should succeed");
        handler
            .camera_add_shaker_at(5.0, 6.0, 7.0, 8.5, 2.5, 90.0)
            .expect("camera add shaker should succeed");
        handler
            .camera_follow_object(77, true)
            .expect("camera follow should succeed");
        handler
            .stop_camera_follow()
            .expect("camera stop follow should succeed");

        let setup = hooks.drain_camera_setup_requests();
        assert_eq!(setup.len(), 1);
        assert_eq!(setup[0].position, Vec3::new(10.0, 30.0, 20.0));
        assert!((setup[0].zoom - 0.7).abs() < f32::EPSILON);
        assert!((setup[0].pitch - 1.1).abs() < f32::EPSILON);
        assert_eq!(setup[0].look_toward, Vec3::new(40.0, 60.0, 50.0));

        let object = hooks.drain_camera_look_toward_object_requests();
        assert_eq!(object.len(), 1);
        assert_eq!(object[0].object_id, 42);
        assert!((object[0].duration_seconds - 3.0).abs() < f32::EPSILON);
        assert!((object[0].hold_seconds - 1.5).abs() < f32::EPSILON);
        assert!((object[0].ease_in_seconds - 0.4).abs() < f32::EPSILON);
        assert!((object[0].ease_out_seconds - 0.6).abs() < f32::EPSILON);

        let waypoint = hooks.drain_camera_look_toward_waypoint_requests();
        assert_eq!(waypoint.len(), 1);
        assert_eq!(waypoint[0].position, Vec3::new(100.0, 5.0, 200.0));
        assert!((waypoint[0].duration_seconds - 2.0).abs() < f32::EPSILON);
        assert!((waypoint[0].ease_in_seconds - 0.5).abs() < f32::EPSILON);
        assert!((waypoint[0].ease_out_seconds - 0.25).abs() < f32::EPSILON);
        assert!(waypoint[0].reverse_rotation);

        let mod_look = hooks.drain_camera_mod_look_toward_requests();
        assert_eq!(mod_look.len(), 1);
        assert_eq!(mod_look[0].position, Vec3::new(70.0, 90.0, 80.0));

        let mod_final_look = hooks.drain_camera_mod_final_look_toward_requests();
        assert_eq!(mod_final_look.len(), 1);
        assert_eq!(mod_final_look[0].position, Vec3::new(15.0, 35.0, 25.0));

        let move_to_selection = hooks.drain_camera_move_to_selection_requests();
        assert_eq!(move_to_selection.len(), 1);

        // ScriptActions.cpp leaves doCameraMoveHome empty.
        assert!(hooks.drain_camera_move_home_requests().is_empty());

        let set_default = hooks.drain_camera_set_default_requests();
        assert_eq!(set_default.len(), 1);
        assert!((set_default[0].pitch - 0.75).abs() < f32::EPSILON);
        assert!((set_default[0].angle - 12.0).abs() < f32::EPSILON);
        assert!((set_default[0].max_height - 1.8).abs() < f32::EPSILON);

        let slave_enable = hooks.drain_camera_slave_mode_enable_requests();
        assert_eq!(slave_enable.len(), 1);
        assert_eq!(slave_enable[0].thing_template_name, "CineCameraRig");
        assert_eq!(slave_enable[0].bone_name, "CameraBone");
        let slave_disable = hooks.drain_camera_slave_mode_disable_requests();
        assert_eq!(slave_disable.len(), 1);

        let screen_shakes = hooks.drain_screen_shake_requests();
        assert_eq!(screen_shakes.len(), 1);
        assert_eq!(screen_shakes[0].intensity, 3);

        let shakers = hooks.drain_camera_add_shaker_requests();
        assert_eq!(shakers.len(), 1);
        assert_eq!(shakers[0].position, Vec3::new(5.0, 7.0, 6.0));
        assert!((shakers[0].amplitude - 8.5).abs() < f32::EPSILON);
        assert!((shakers[0].duration_seconds - 2.5).abs() < f32::EPSILON);
        assert!((shakers[0].radius - 90.0).abs() < f32::EPSILON);

        let follows = hooks.drain_camera_follows();
        assert_eq!(follows.len(), 2);
        assert_eq!(follows[0].object_id, 77);
        assert!(follows[0].snap_to_unit);
        assert_eq!(follows[1].object_id, 0);
        assert!(!follows[1].snap_to_unit);
    }

    #[test]
    fn music_track_completion_is_not_immediate_and_respects_flush() {
        let hooks = MissionScriptHooks::new();
        let handler = MissionScriptActionHandler::new(hooks.clone());

        assert!(
            !handler.has_music_track_completed("TrackA", 1),
            "unknown / unplayed tracks stay false (C++ Miles loop count)"
        );

        handler
            .music_set_track("TrackA", false, false)
            .expect("music set track should succeed");
        assert!(
            !handler.has_music_track_completed("TrackA", 1),
            "track should not complete on the next frame without Miles loop count"
        );

        assert!(
            !handler.has_music_track_completed("TrackA", 1),
            "one logic frame is not a Miles loop completion"
        );
    }

    #[test]
    fn stop_music_does_not_fail_open_music_complete() {
        let hooks = MissionScriptHooks::new();
        let handler = MissionScriptActionHandler::new(hooks.clone());

        handler
            .music_set_track("TrackB", false, false)
            .expect("music set track should succeed");
        assert!(
            !handler.has_music_track_completed("TrackB", 1),
            "newly started track should be incomplete before stop"
        );

        handler.stop_music().expect("stop music should succeed");
        assert!(
            !handler.has_music_track_completed("TrackB", 1),
            "stop music does not mark hasMusicTrackCompleted; unplayed stays false"
        );
    }

    #[test]
    fn music_set_track_queues_named_track_on_the_audio() {
        // C++ ScriptActions::doMusicTrackChange → TheAudio->addAudioEvent(track).
        // Live GAME_SHELL uses MissionScriptActionHandler, which previously only
        // noted the name and never queued AR_Play.
        // TheAudio belongs to the GameEngine of the script's world.
        let world = gamelogic::system::engine_stores::active_services();
        let common = std::sync::Arc::clone(world.common());
        let manager = game_engine::common::common_services::with_common_services(&common, || {
            game_engine::common::audio::game_audio::get_global_audio_manager().unwrap_or_else(
                game_engine::common::audio::game_audio::initialize_global_audio_manager,
            )
        });
        let before = {
            let guard = manager.lock().expect("THE_AUDIO lock");
            (
                guard.pending_play_request_count(),
                guard.get_music_track_name(),
            )
        };

        if let Ok(mut guard) = manager.lock() {
            if guard.find_audio_event_info("ShellMapMusic").is_none() {
                guard.register_audio_event_info(game_engine::common::audio::AudioEventInfo {
                    sound_type: game_engine::common::audio::AudioType::Music,
                    control: 0,
                    audio_name: "ShellMapMusic".to_string(),
                    volume: 0.8,
                    sounds_morning: Vec::new(),
                    sounds: Vec::new(),
                    sounds_night: Vec::new(),
                    sounds_evening: Vec::new(),
                    attack_sounds: Vec::new(),
                    decay_sounds: Vec::new(),
                    pitch_shift_min: 1.0,
                    pitch_shift_max: 1.0,
                    volume_shift: 0.0,
                    min_volume: 0.0,
                    limit: 0,
                    loop_count: 1,
                    delay_min: 0.0,
                    delay_max: 0.0,
                    filename: String::new(),
                    sound_type_field: game_engine::common::audio::AudioType::Music,
                    type_field: 0,
                    priority: game_engine::common::audio::AudioPriority::Normal,
                    min_distance: 25.0,
                    max_distance: 1000.0,
                    low_pass_freq: 1.0,
                    is_level_specific: false,
                    sounds_authored: false,
                });
            }
        }

        let hooks = MissionScriptHooks::new();
        let handler = MissionScriptActionHandler::new(hooks).in_world(&world);
        handler
            .music_set_track("ShellMapMusic", false, true)
            .expect("MUSIC_SET_TRACK must succeed");

        let after = {
            let guard = manager.lock().expect("THE_AUDIO lock");
            (
                guard.pending_play_request_count(),
                guard.get_music_track_name(),
            )
        };
        assert!(
            after.0 > before.0 || after.1 == "ShellMapMusic",
            "MUSIC_SET_TRACK must queue TheAudio AR_Play for the script track (before={before:?}, after={after:?})"
        );
        assert_eq!(
            after.1, "ShellMapMusic",
            "TheAudio music name must be the script track, not a leftover"
        );
    }

    #[test]
    fn music_set_track_does_not_broadcast_track_name() {
        // C++ ScriptActions::doMusicTrackChange has no TheInGameUI->message.
        let hooks = MissionScriptHooks::new();
        let handler = MissionScriptActionHandler::new(hooks.clone());
        handler
            .music_set_track("ShellMapMusic", false, true)
            .expect("MUSIC_SET_TRACK must succeed");
        let messages = hooks.drain_messages();
        assert!(
            messages.iter().all(|m| !m.contains("Music track:")),
            "MUSIC_SET_TRACK must not broadcast Music track: name: {messages:?}"
        );
    }

    #[test]
    fn handler_forwards_weather_visibility_requests() {
        let hooks = MissionScriptHooks::new();
        let handler = MissionScriptActionHandler::new(hooks.clone());

        handler
            .set_weather_visible(false)
            .expect("set weather visible should succeed");
        handler
            .set_weather_visible(true)
            .expect("set weather visible should succeed");

        assert_eq!(hooks.drain_weather_visibility_updates(), vec![false, true]);
    }

    #[test]
    fn popup_generation_remains_unique_across_replaced_hook_instances() {
        let popup = |message: &str| ScriptPopupMessageRequest {
            message: message.to_string(),
            x_percent: 50,
            y_percent: 50,
            width: 40,
            pause: false,
            pause_music: false,
            popup_generation: 0,
        };

        // A map load replaces GameLogic and its MissionScriptHooks. The
        // live-only token must therefore not restart at one per hook object.
        let old_world = MissionScriptHooks::new();
        old_world.push_popup_message(popup("old popup"));
        let old_generation = old_world.drain_popup_message_requests()[0].popup_generation;

        let replacement_world = MissionScriptHooks::new();
        replacement_world.push_popup_message(popup("replacement popup"));
        let replacement_generation =
            replacement_world.drain_popup_message_requests()[0].popup_generation;

        assert_ne!(old_generation, 0);
        assert_ne!(replacement_generation, 0);
        assert_ne!(
            old_generation, replacement_generation,
            "a stale old-world acknowledgement must not ABA-match the replacement world"
        );
    }

    #[test]
    fn handler_forwards_popup_guardband_motion_blur_and_ui_display_requests() {
        let hooks = MissionScriptHooks::new();
        let handler = MissionScriptActionHandler::new(hooks.clone());

        handler
            .popup_message("Incoming transmission", 35, 55, 420, true, false)
            .expect("popup message should succeed");
        handler
            .resize_view_guardband(1.25, 0.75)
            .expect("resize view guardband should succeed");
        handler
            .set_camera_bw_mode(true, 24)
            .expect("set camera bw mode should succeed");
        handler
            .set_skybox_enabled(false)
            .expect("set skybox enabled should succeed");
        handler
            .camera_motion_blur(false, true)
            .expect("camera motion blur should succeed");
        handler
            .camera_motion_blur_jump(10.0, 20.0, 30.0, false)
            .expect("camera motion blur jump should succeed");
        handler
            .camera_motion_blur_follow(8)
            .expect("camera motion blur follow should succeed");
        handler
            .camera_motion_blur_end_follow()
            .expect("camera motion blur end follow should succeed");
        handler
            .cameo_flash("Command_ConstructChinaBarracks", 7)
            .expect("cameo flash should succeed");
        handler
            .add_named_timer("TimerA", "Launch Window", true)
            .expect("add named timer should succeed");
        handler
            .remove_named_timer("TimerA")
            .expect("remove named timer should succeed");
        handler
            .show_named_timer_display(true)
            .expect("show named timer display should succeed");
        handler
            .set_superweapon_display_enabled_by_script(false)
            .expect("set superweapon display enabled should succeed");
        handler
            .hide_object_superweapon_display_by_script(77)
            .expect("hide object superweapon display should succeed");
        handler
            .show_object_superweapon_display_by_script(77)
            .expect("show object superweapon display should succeed");

        let popups = hooks.drain_popup_message_requests();
        assert_eq!(popups.len(), 1);
        assert_eq!(popups[0].message, "Incoming transmission");
        assert_eq!(popups[0].x_percent, 35);
        assert_eq!(popups[0].y_percent, 55);
        assert_eq!(popups[0].width, 420);
        assert!(popups[0].pause);
        assert!(!popups[0].pause_music);

        let view = hooks.take_camera_view_requests();
        let guardbands = view.guardbands;
        assert_eq!(
            guardbands,
            vec![ViewGuardbandRequest {
                x_bias: 1.25,
                y_bias: 0.75
            }]
        );

        let bw = view.bw_modes;
        assert_eq!(
            bw,
            vec![CameraBwModeRequest {
                enabled: true,
                frames: 24
            }]
        );

        assert_eq!(view.skybox_enabled, vec![false]);

        let blur = view.motion_blur;
        assert_eq!(blur.len(), 4);
        assert_eq!(
            blur[0],
            CameraMotionBlurRequest::Basic {
                zoom_in: false,
                saturate: true
            }
        );
        assert_eq!(
            blur[1],
            CameraMotionBlurRequest::Jump {
                position: Vec3::new(10.0, 30.0, 20.0),
                saturate: false
            }
        );
        assert_eq!(blur[2], CameraMotionBlurRequest::Follow { amount: 8 });
        assert_eq!(blur[3], CameraMotionBlurRequest::EndFollow);

        let cameo = hooks.drain_cameo_flash_requests();
        assert_eq!(cameo.len(), 1);
        assert_eq!(
            cameo[0].command_button_name,
            "Command_ConstructChinaBarracks"
        );
        assert_eq!(cameo[0].flash_count, 7);

        let timers = hooks.drain_named_timer_mutations();
        assert_eq!(
            timers,
            vec![
                NamedTimerMutation::Add {
                    name: "TimerA".to_string(),
                    text: "Launch Window".to_string(),
                    countdown: true
                },
                NamedTimerMutation::Remove {
                    name: "TimerA".to_string()
                }
            ]
        );
        assert_eq!(hooks.drain_named_timer_display_updates(), vec![true]);
        assert_eq!(
            hooks.drain_superweapon_display_enabled_updates(),
            vec![false]
        );
        assert_eq!(
            hooks.drain_superweapon_object_display_mutations(),
            vec![
                SuperweaponObjectDisplayMutation::Hide { object_id: 77 },
                SuperweaponObjectDisplayMutation::Show { object_id: 77 }
            ]
        );
    }

    struct ScriptWindowUi {
        owner: game_client::gui::window_manager::WindowManagerOwner,
    }

    impl crate::game_logic::ScriptUiEffects for ScriptWindowUi {
        fn weather_visible(&mut self, _visible: bool) {}

        fn create_win_lose_window(
            &mut self,
            layout_filename: &str,
        ) -> generals_sim::GameLogicResult<()> {
            game_client::gui::game_window::WindowEventEffects::with_standalone(|effects| {
                self.owner.with_manager(|manager| {
                    manager.create_script_message_window(layout_filename, effects)
                });
            });
            Ok(())
        }

        fn destroy_win_lose_window(&mut self) -> generals_sim::GameLogicResult<()> {
            game_client::gui::game_window::WindowEventEffects::with_standalone(|effects| {
                self.owner.with_manager(|manager| {
                    manager.destroy_script_message_window_with_effects(effects)
                });
            });
            Ok(())
        }

        fn letterbox(
            &mut self,
            _camera: &mut crate::presentation_frame::camera::SessionCamera,
            _enabled: bool,
            _replay: bool,
            _upgrade_source: game_engine::common::thing::receiving_module_content::UpgradeTooltipSource<'_>,
            _game_ending: bool,
        ) {
        }
    }

    fn win_lose_layout_is_open(
        owner: &game_client::gui::window_manager::WindowManagerOwner,
        root_name: &str,
        child_name: &str,
    ) -> bool {
        owner.with_manager(|wm| {
            wm.find_window_by_name(root_name).is_some()
                || wm.find_window_by_name(child_name).is_some()
        })
    }

    /// The licensed retail WND payloads are not present in this source tree.
    /// Bind the two authored layout names this action can load as minimal
    /// virtual fixtures, preserving the real filename-to-window parsing path.
    fn bind_win_lose_layout_fixtures(
        owner: &game_client::gui::window_manager::WindowManagerOwner,
    ) {
        owner.with_manager(|manager| {
            manager.bind_layout_source(|path| {
                let name = match path {
                    "Window/Menus/Victorious.wnd" => "Victorious.wnd:Victorious",
                    "Window/Menus/Defeat.wnd" => "Defeat.wnd:Defeat",
                    _ => return Ok(None),
                };
                Ok(Some(format!(
                    "FILE_VERSION = 2;\nWINDOW\nNAME = \"{name}\";\nWINDOWTYPE = USER;\nEND\n"
                )))
            });
        });
    }

    #[test]
    fn host_create_win_lose_window_loads_victorious_and_defeat_layouts() {
        // C++ ScriptActions.cpp:204/228 TheWindowManager->winCreateFromScript
        // ("Menus/Victorious.wnd" / "Menus/Defeat.wnd"). Live host handler must
        // not stay the ScriptActionHandler default no-op.
        let hooks = MissionScriptHooks::new();
        let handler = MissionScriptActionHandler::new(hooks.clone());
        let owner = game_client::gui::window_manager::WindowManagerOwner::new();
        bind_win_lose_layout_fixtures(&owner);
        let mut ui = ScriptWindowUi {
            owner: owner.clone(),
        };
        let _ = handler.destroy_win_lose_window();
        hooks
            .deliver_win_lose_window_actions(&mut ui)
            .expect("initial destroy callback");

        handler
            .create_win_lose_window("Menus/Victorious.wnd")
            .expect("create Victorious.wnd");
        hooks
            .deliver_win_lose_window_actions(&mut ui)
            .expect("deliver Victorious.wnd");
        assert!(
            win_lose_layout_is_open(&owner, "Victorious.wnd:", "Victorious.wnd:Victorious"),
            "host MissionScriptActionHandler must load Menus/Victorious.wnd"
        );

        handler
            .create_win_lose_window("Menus/Defeat.wnd")
            .expect("create Defeat.wnd");
        hooks
            .deliver_win_lose_window_actions(&mut ui)
            .expect("deliver Defeat.wnd");
        assert!(
            win_lose_layout_is_open(&owner, "Defeat.wnd:Defeat", "Defeat.wnd:DefeatImage"),
            "host MissionScriptActionHandler must load Menus/Defeat.wnd"
        );
        assert!(
            !win_lose_layout_is_open(&owner, "Victorious.wnd:", "Victorious.wnd:Victorious"),
            "creating Defeat.wnd must destroy the prior Victorious.wnd"
        );

        handler
            .destroy_win_lose_window()
            .expect("destroy Defeat.wnd");
        hooks
            .deliver_win_lose_window_actions(&mut ui)
            .expect("deliver destroy Defeat.wnd");
        assert!(
            !win_lose_layout_is_open(&owner, "Defeat.wnd:Defeat", "Defeat.wnd:DefeatImage"),
            "destroy_win_lose_window must remove the tracked message window"
        );
    }

    #[test]
    fn fresh_script_handlers_destroy_only_the_receiving_clients_same_id_window() {
        let first_hooks = MissionScriptHooks::new();
        let second_hooks = MissionScriptHooks::new();
        let first_owner = game_client::gui::window_manager::WindowManagerOwner::new();
        let second_owner = game_client::gui::window_manager::WindowManagerOwner::new();
        bind_win_lose_layout_fixtures(&first_owner);
        bind_win_lose_layout_fixtures(&second_owner);
        let mut first_ui = ScriptWindowUi {
            owner: first_owner.clone(),
        };
        let mut second_ui = ScriptWindowUi {
            owner: second_owner.clone(),
        };

        MissionScriptActionHandler::new(first_hooks.clone())
            .create_win_lose_window("Menus/Victorious.wnd")
            .unwrap();
        MissionScriptActionHandler::new(second_hooks.clone())
            .create_win_lose_window("Menus/Victorious.wnd")
            .unwrap();
        first_hooks
            .deliver_win_lose_window_actions(&mut first_ui)
            .unwrap();
        second_hooks
            .deliver_win_lose_window_actions(&mut second_ui)
            .unwrap();

        let first_id = first_owner.with_manager(|manager| {
            manager
                .find_window_by_name("Victorious.wnd:Victorious")
                .expect("first Victorious window")
                .borrow()
                .get_id()
        });
        let second_id = second_owner.with_manager(|manager| {
            manager
                .find_window_by_name("Victorious.wnd:Victorious")
                .expect("second Victorious window")
                .borrow()
                .get_id()
        });
        assert_eq!(first_id, second_id, "separate clients can reuse a WindowId");

        MissionScriptActionHandler::new(first_hooks.clone())
            .destroy_win_lose_window()
            .unwrap();
        first_hooks
            .deliver_win_lose_window_actions(&mut first_ui)
            .unwrap();
        assert!(!win_lose_layout_is_open(
            &first_owner,
            "Victorious.wnd:",
            "Victorious.wnd:Victorious"
        ));
        assert!(win_lose_layout_is_open(
            &second_owner,
            "Victorious.wnd:",
            "Victorious.wnd:Victorious"
        ));
    }

    #[test]
    fn live_script_engine_victory_opens_victorious_wnd_via_host_handler() {
        // C++ ScriptActions::doVictory ScriptActions.cpp:191-209.
        initialize_script_engine().expect("script engine should initialize");
        let hooks = MissionScriptHooks::new();
        let owner = game_client::gui::window_manager::WindowManagerOwner::new();
        bind_win_lose_layout_fixtures(&owner);
        let mut ui = ScriptWindowUi {
            owner: owner.clone(),
        };
        let handler: Arc<dyn ScriptActionHandler> =
            Arc::new(MissionScriptActionHandler::new(hooks.clone()));
        if let Ok(mut guard) = get_script_engine().write() {
            if let Some(engine) = guard.as_mut() {
                engine.set_action_handler(Some(Arc::clone(&handler)));
                engine.close_windows(false);
                engine.create_win_lose_window("Menus/Victorious.wnd");
                assert_eq!(
                    engine.current_win_lose_window().as_deref(),
                    Some("Menus/Victorious.wnd")
                );
            }
        }
        hooks
            .deliver_win_lose_window_actions(&mut ui)
            .expect("deliver live ScriptEngine window callbacks");
        assert!(
            win_lose_layout_is_open(&owner, "Victorious.wnd:", "Victorious.wnd:Victorious"),
            "live ScriptEngine + host handler must materialise Victorious.wnd"
        );
        handler.destroy_win_lose_window().unwrap();
        hooks
            .deliver_win_lose_window_actions(&mut ui)
            .expect("destroy live ScriptEngine window");
    }

    #[test]
    fn live_quick_victory_starts_timer_then_posts_clear_game_data() {
        // C++ ScriptActions.cpp:169-176 doQuickVictory → startQuickEndGameTimer.
        // ScriptEngine.cpp:5514-5518 expiry appends MSG_CLEAR_GAME_DATA.
        use game_engine::common::message_stream::{GameMessageType, get_message_stream};
        use generals_sim::scripting::program::ScriptAction;
        use generals_sim::scripting::driver::ScriptExecutionDriver;

        // The receiving side of closeWindows: C++ GameLogic::closeWindows
        // iterates this game's window list; a headless receiver has none.
        struct QuickVictoryDriver;
        impl ScriptExecutionDriver for QuickVictoryDriver {
            fn after_action(&mut self) -> generals_sim::GameLogicResult<()> {
                Ok(())
            }
            fn close_game_windows(&mut self) -> Option<generals_sim::GameLogicResult<()>> {
                Some(Ok(()))
            }
        }

        initialize_script_engine().expect("script engine should initialize");
        let hooks = MissionScriptHooks::new();
        let handler: Arc<dyn ScriptActionHandler> =
            Arc::new(MissionScriptActionHandler::new(hooks));
        {
            let stream = get_message_stream();
            let mut stream = stream.write().unwrap_or_else(|e| e.into_inner());
            stream.clear_messages();
        }
        if let Ok(mut guard) = get_script_engine().write() {
            if let Some(engine) = guard.as_mut() {
                engine.set_action_handler(Some(Arc::clone(&handler)));
                engine.close_windows(false);
                engine.set_campaign_victorious(false);
            }
        }

        if let Ok(guard) = get_script_engine().read() {
            if let Some(engine) = guard.as_ref() {
                engine
                    .friend_execute_action_with_driver_checked(
                        &ScriptAction::new(ScriptActionType::Quickvictory),
                        None,
                        generals_sim::scripting::context::ScriptContext::at_frame(0),
                        &mut QuickVictoryDriver,
                    )
                    .expect("QuickVictory should execute");
            }
        }

        {
            let engine = get_script_engine();
            let guard = engine.read().expect("script engine");
            let engine = guard.as_ref().expect("initialized");
            assert!(
                engine.is_game_ending(),
                "C++ startQuickEndGameTimer must arm m_endGameTimer"
            );
            assert!(
                engine.is_campaign_victorious(),
                "C++ ScriptActions.cpp:175 SetVictorious(TRUE)"
            );
        }

        if let Ok(mut guard) = get_script_engine().write() {
            if let Some(engine) = guard.as_mut() {
                engine
                    .update()
                    .expect("one-frame quick-end timer should expire");
            }
        }

        let stream = get_message_stream();
        let stream = stream.read().unwrap_or_else(|e| e.into_inner());
        assert!(
            stream.contains_message_of_type(&GameMessageType::ClearGameData),
            "timer expiry must append MSG_CLEAR_GAME_DATA (ScriptEngine.cpp:5518)"
        );
        let _ = handler.destroy_win_lose_window();
    }

    #[test]
    fn reset_camera_to_forwards_scripted_ease() {
        let hooks = MissionScriptHooks::new();
        let handler = MissionScriptActionHandler::new(hooks.clone());
        handler
            .reset_camera_to(10.0, 20.0, 3.0, 2.0, 0.4, 0.6)
            .expect("reset");
        let resets = hooks.drain_camera_resets();
        assert_eq!(resets.len(), 1);
        assert_eq!(resets[0].duration_seconds, 2.0);
        assert_eq!(resets[0].ease_in_seconds, 0.4);
        assert_eq!(resets[0].ease_out_seconds, 0.6);
        assert_eq!(resets[0].position, Vec3::new(10.0, 3.0, 20.0));
    }
}
