// Characterization coverage for the mission script runtime and action dispatch.

#[cfg(test)]
mod tests {
    use generals_sim::scripting::events::TimedMediaKind;
    use super::*;
    use generals_sim::scripting::program::{
        Condition, ConditionType, Coord3D, OrCondition, Parameter, ParameterType, Script,
        ScriptAction, ScriptActionType, ScriptGroup, ScriptList,
    };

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
        let engine = crate::game_logic::detached_script_interpreter();
        // The C++ lookup returns zero for the missing audio event, so it is due now.
        assert!(engine.events().timed_media_complete(TimedMediaKind::Speech, "", 10, false, || 0.0));
        let mut tail = engine.capture_continuation(Vec::new());
        assert_eq!(tail.testing_speech, [(String::new(), 10)]);
        assert!(engine.events().timed_media_complete(TimedMediaKind::Speech, "", 10, true, || 0.0));
        assert!(engine.capture_continuation(Vec::new()).testing_speech.is_empty());
        // C++ 5-second audio length at30 logic FPS completes150 frames later.
        tail.testing_speech = vec![("Briefing".into(), 160)];
        engine.restore_archive_continuation(&tail);
        for frame in [10, 11, 159] {
            assert!(!engine.events().timed_media_complete(TimedMediaKind::Speech, "Briefing", frame, false, || 0.0));
        }
        assert!(engine.events().timed_media_complete(TimedMediaKind::Speech, "Briefing", 160, true, || 0.0));
        assert!(
            engine.capture_continuation(Vec::new()).testing_speech.is_empty(),
            "flush removes the completed speech tracker"
        );
    }

    #[test]
    fn has_finished_audio_uses_the_audio_length_not_one_frame() {
        let engine = crate::game_logic::detached_script_interpreter();
        assert!(engine.events().timed_media_complete(TimedMediaKind::Audio, "", 10, false, || 0.0));
        let mut tail = engine.capture_continuation(Vec::new());
        assert_eq!(tail.testing_audio, [(String::new(), 10)]);
        assert!(engine.events().timed_media_complete(TimedMediaKind::Audio, "", 10, true, || 0.0));
        assert!(engine.capture_continuation(Vec::new()).testing_audio.is_empty());
        tail.testing_audio = vec![("Boom".into(), 160)];
        engine.restore_archive_continuation(&tail);
        for frame in [10, 11, 159] {
            assert!(!engine.events().timed_media_complete(TimedMediaKind::Audio, "Boom", frame, false, || 0.0));
        }
        assert!(engine.events().timed_media_complete(TimedMediaKind::Audio, "Boom", 160, true, || 0.0));
        assert!(
            engine.capture_continuation(Vec::new()).testing_audio.is_empty(),
            "flush removes the completed audio tracker"
        );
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
                        .with_script_execution(|engine, _| {
                            assert_eq!(engine.frame().fade.mode, TFade::None);
                        })
                        .unwrap();
                }
                owner.initialize_scripts("ReceivingFadeProbe");
                owner
                    .with_script_execution(|engine, _| {
                        // ScriptEngine.cpp newMap: fade from black over33 logic
                        // frames; the loader delegates instead of owning a copy.
                        assert_eq!(engine.frame().fade.mode, TFade::Multiply);
                        assert_eq!(engine.frame().fade.value, 0.0);
                        let tail = engine.capture_continuation(Vec::new());
                        assert_eq!(tail.min_fade, 1.0);
                        assert_eq!(tail.max_fade, 0.0);
                        assert_eq!(tail.fade_frames_increase, 0);
                        assert_eq!(tail.fade_frames_hold, 0);
                        assert_eq!(tail.fade_frames_decrease, 33);
                        assert_eq!(tail.cur_fade_frame, 0);
                    })
                    .unwrap();
                peer.with_script_execution(|engine, _| {
                    assert_eq!(engine.frame().fade.mode, TFade::None);
                    assert_eq!(engine.capture_continuation(Vec::new()).fade_frames_decrease, 0);
                })
                .unwrap();
            },
        );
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
        let application = ApplicationChannels::new();
        let old_world = MissionScriptHooks::in_application(&application, Default::default());
        old_world.push_popup_message(popup("old popup"));
        let old_generation = old_world.drain_popup_message_requests()[0].popup_generation;

        let replacement_world = MissionScriptHooks::in_application(&application, Default::default());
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

    struct ScriptWindowUi {
        owner: game_client::gui::ui_state::UiOwner,
    }

    impl crate::game_logic::ScriptUiEffects for ScriptWindowUi {
        fn weather_visible(&mut self, _visible: bool) {}

        fn create_win_lose_window(
            &mut self,
            layout_filename: &str,
        ) -> generals_sim::GameLogicResult<()> {
            self.owner.update(|ui| ui.show_outcome_banner(layout_filename));
            Ok(())
        }

        fn destroy_win_lose_window(&mut self) -> generals_sim::GameLogicResult<()> {
            self.owner.update(|ui| ui.clear_outcome_banner());
            Ok(())
        }

        fn letterbox(
            &mut self,
            _camera: &mut crate::presentation_frame::camera::SessionCamera,
            _enabled: bool,
        ) {
        }
    }

    fn outcome_artwork(owner: &game_client::gui::ui_state::UiOwner) -> Option<String> {
        owner.with_manager(|ui| ui.outcome_banner().map(|banner| banner.artwork.to_string()))
    }

}
