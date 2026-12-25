// LoadScreen.cpp single player prelude fixture cases; included in the original logical test module.

#[test]
fn single_player_campaign_images_match_cpp_side_mapping() {
    crate::test_support::ensure_ambient_host();
    let mut fixture = LoadScreenFixture::new();
    fixture.with_runtime(|runtime, presentation_pump, audio_trace| {
        let operation_windows = runtime.windows.clone();

        assert_eq!(
            single_player_campaign_images("USA"),
            Some(("MissionLoad_USA", "LoadingBar_ProgressCenter2"))
        );
        assert_eq!(
            single_player_campaign_images("gla"),
            Some(("MissionLoad_GLA", "LoadingBar_ProgressCenter3"))
        );
        assert_eq!(
            single_player_campaign_images("China"),
            Some(("MissionLoad_China", "LoadingBar_ProgressCenter1"))
        );
        assert_eq!(single_player_campaign_images("Challenge"), None);
    });
}

#[test]
fn nonblocking_campaign_presents_last_frame_then_background_before_audio() {
    crate::test_support::ensure_ambient_host();
    if matches!(
        crate::test_process::run_bounded(
            module_path!(),
            "nonblocking_campaign_presents_last_frame_then_background_before_audio"
        ),
        crate::test_process::TestProcess::ParentVerified
    ) {
        return;
    }
    let mut fixture = LoadScreenFixture::new();
    fixture.with_runtime(|runtime, presentation_pump, audio_trace| {
        let operation_windows = runtime.windows.clone();

        reset_single_player_load_screen_audio_state(runtime);
        clear_load_screen_presentation_pump();
        with_single_player_load_screen_state(
            |state| {
                state.prelude_state = LoadScreenPreludeState::Movie;
                state.movie_prelude_active = true;
                state.movie_label = "TraceCampaign".into();
            },
            runtime,
        );
        let (_, trace) = with_window_video_manager(runtime.videos(), |manager| {
            super::super::window_video_manager::load_movie_tests::insert(
                manager,
                usize::MAX,
                "TraceCampaign",
            )
        });
        begin_nonblocking_load_screen_prelude(LoadScreenKind::SinglePlayer, runtime);
        let observed = Rc::new(RefCell::new(Vec::new()));
        let hook_observed = observed.clone();
        let hook_trace = trace.clone();
        let hook_audio_trace = Rc::clone(&audio_trace);
        register_load_screen_presentation_pump(move || {
            let closed = hook_trace
                .lock()
                .unwrap()
                .iter()
                .any(|(op, _)| *op == "close");
            let ambient = hook_audio_trace
                .borrow()
                .iter()
                .any(|(name, _)| name == "LoadScreenAmbient");
            hook_observed.borrow_mut().push((closed, ambient));
        });
        assert_eq!(
            runtime.state.single_player.prelude_state,
            LoadScreenPreludeState::Movie
        );
        assert!(matches!(
            advance_load_screen_prelude_with_pump(
                LoadScreenKind::SinglePlayer,
                true,
                Some(&mut *presentation_pump),
                runtime
            )
            .unwrap(),
            LoadScreenPreludeStepResult::Pending {
                presentation_needed: true,
                ..
            }
        ));
        assert_eq!(
            runtime.state.single_player.prelude_state,
            LoadScreenPreludeState::Movie
        );
        pump_load_screen_prelude_presentation_with_pump(
            LoadScreenKind::SinglePlayer,
            Some(&mut *presentation_pump),
            runtime,
        )
        .unwrap();
        assert_eq!(
            runtime.state.single_player.prelude_state,
            LoadScreenPreludeState::Movie
        );
        assert!(matches!(
            advance_load_screen_prelude_with_pump(
                LoadScreenKind::SinglePlayer,
                true,
                Some(&mut *presentation_pump),
                runtime
            )
            .unwrap(),
            LoadScreenPreludeStepResult::Finished {
                outcome: LoadScreenPreludeOutcome::Complete,
                presentation_needed: false
            }
        ));
        assert_eq!(
            *observed.borrow(),
            vec![(false, false), (false, false), (true, false),]
        );
        assert_eq!(
            *trace.lock().unwrap(),
            vec![
                ("decompress", 0),
                ("render", 0),
                ("next", 0),
                ("decompress", 1),
                ("render", 1),
                ("next", 1),
                ("close", 2)
            ]
        );
        assert_eq!(
            with_single_player_load_screen_state(|state| state.prelude_state, runtime),
            LoadScreenPreludeState::Complete
        );
        clear_load_screen_presentation_pump();
        reset_single_player_load_screen_audio_state(runtime);
    });
}
