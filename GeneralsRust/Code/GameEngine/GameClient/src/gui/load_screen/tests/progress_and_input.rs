// LoadScreen.cpp progress and input fixture cases; included in the original logical test module.

#[test]
fn multiplayer_process_progress_uses_cpp_player_lookup_mapping() {
    crate::test_support::ensure_ambient_host();
    let mut fixture = LoadScreenFixture::new();
    fixture.with_runtime(|runtime, presentation_pump, audio_trace| {
        let operation_windows = runtime.windows.clone();

        let owner = operation_windows.clone();
        (|| {
            reset_multiplayer_load_screen_state(runtime);
            let mut wm = WindowManager::new();
            create_multiplayer_slot_windows(
                &mut wm,
                "MultiplayerLoadScreen.wnd",
                3,
                &mut runtime.effects,
            );
            named_test_window(
                &mut wm,
                "MultiplayerLoadScreen.wnd:LocalGeneralPortrait",
                &mut runtime.effects,
            );
            named_test_window(
                &mut wm,
                "MultiplayerLoadScreen.wnd:LocalGeneralFeatures",
                &mut runtime.effects,
            );
            named_test_window(
                &mut wm,
                "MultiplayerLoadScreen.wnd:LocalGeneralName",
                &mut runtime.effects,
            );

            let context = LoadScreenInitContext {
                local_player_name: "Alice".to_string(),
                local_side_name: "USA".to_string(),
                local_template_name: "FactionAmerica".to_string(),
                local_general_name: "USA".to_string(),
                local_general_features: "USA".to_string(),
                local_general_portrait: None,
                local_load_screen_music: String::new(),
                local_team_number: 0,
                shell_game_did_mem_pass: true,
                map_name: None,
                start_positions: Vec::new(),
                slots: vec![
                    load_screen_slot("Alice", "USA", 0, false, true),
                    load_screen_slot("Empty", "GLA", 1, false, false),
                    load_screen_slot("Bob", "China", 2, false, true),
                ],
            };

            initialize_multiplayer_windows(&mut wm, "MultiplayerLoadScreen.wnd", &context, runtime);
            runtime.windows.with_manager(|receiving_wm| {
                *receiving_wm = wm;
            });

            assert!(process_load_screen_progress(
                LoadScreenKind::Multiplayer,
                2,
                62.0,
                runtime
            ));
            assert_eq!(
                progress_value("MultiplayerLoadScreen.wnd:ProgressLoad1", runtime),
                Some(0.62)
            );
            assert_eq!(
                progress_value("MultiplayerLoadScreen.wnd:ProgressLoad0", runtime),
                Some(0.0)
            );
            assert!(!process_load_screen_progress(
                LoadScreenKind::Multiplayer,
                1,
                30.0,
                runtime
            ));
        })();
    });
}

#[test]
fn multiplayer_update_without_lookup_does_not_fallback_to_slot_zero() {
    crate::test_support::ensure_ambient_host();
    let mut fixture = LoadScreenFixture::new();
    fixture.with_runtime(|runtime, presentation_pump, audio_trace| {
        let operation_windows = runtime.windows.clone();

        let owner = operation_windows.clone();
        (|| {
            reset_multiplayer_load_screen_state(runtime);
            let mut wm = WindowManager::new();
            create_multiplayer_slot_windows(
                &mut wm,
                "MultiplayerLoadScreen.wnd",
                2,
                &mut runtime.effects,
            );
            named_test_window(
                &mut wm,
                "MultiplayerLoadScreen.wnd:LocalGeneralPortrait",
                &mut runtime.effects,
            );
            named_test_window(
                &mut wm,
                "MultiplayerLoadScreen.wnd:LocalGeneralFeatures",
                &mut runtime.effects,
            );
            named_test_window(
                &mut wm,
                "MultiplayerLoadScreen.wnd:LocalGeneralName",
                &mut runtime.effects,
            );

            let context = LoadScreenInitContext {
                local_player_name: "Missing".to_string(),
                local_side_name: "USA".to_string(),
                local_template_name: "FactionAmerica".to_string(),
                local_general_name: "USA".to_string(),
                local_general_features: "USA".to_string(),
                local_general_portrait: None,
                local_load_screen_music: String::new(),
                local_team_number: 7,
                shell_game_did_mem_pass: true,
                map_name: None,
                start_positions: Vec::new(),
                slots: vec![load_screen_slot("Alice", "USA", 0, false, true)],
            };

            initialize_multiplayer_windows(&mut wm, "MultiplayerLoadScreen.wnd", &context, runtime);
            runtime.windows.with_manager(|receiving_wm| {
                *receiving_wm = wm;
            });

            update_load_screen_with_pump(
                LoadScreenKind::Multiplayer,
                41.0,
                Some(&mut *presentation_pump),
                runtime,
            )
            .unwrap();

            assert_eq!(
                progress_value("MultiplayerLoadScreen.wnd:ProgressLoad0", runtime),
                Some(0.0)
            );
        })();
    });
}

#[test]
fn set_progress_window_uses_cpp_progress_message_range_rules() {
    crate::test_support::ensure_ambient_host();
    let mut fixture = LoadScreenFixture::new();
    fixture.with_runtime(|runtime, presentation_pump, audio_trace| {
        let operation_windows = runtime.windows.clone();

        let mut wm = WindowManager::new();
        named_progress_test_window(
            &mut wm,
            "SinglePlayerLoadScreen.wnd:ProgressLoad",
            &mut runtime.effects,
        );

        set_progress_window(
            &mut wm,
            "SinglePlayerLoadScreen.wnd:ProgressLoad",
            37.9,
            &mut runtime.effects,
        );
        let progress = wm
            .find_window_by_name("SinglePlayerLoadScreen.wnd:ProgressLoad")
            .expect("progress");
        assert_eq!(
            progress
                .borrow_mut()
                .progress_bar_mut()
                .unwrap()
                .percentage(),
            37.0
        );

        set_progress_window(
            &mut wm,
            "SinglePlayerLoadScreen.wnd:ProgressLoad",
            138.4,
            &mut runtime.effects,
        );
        assert_eq!(
            progress
                .borrow_mut()
                .progress_bar_mut()
                .unwrap()
                .percentage(),
            37.0
        );

        set_progress_window(
            &mut wm,
            "SinglePlayerLoadScreen.wnd:ProgressLoad",
            -4.2,
            &mut runtime.effects,
        );
        assert_eq!(
            progress
                .borrow_mut()
                .progress_bar_mut()
                .unwrap()
                .percentage(),
            37.0
        );
    });
}

#[test]
fn update_load_screen_clears_cursor_tooltip_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let mut fixture = LoadScreenFixture::new();
    fixture.with_runtime(|runtime, presentation_pump, audio_trace| {
        let operation_windows = runtime.windows.clone();

        with_fixture_mouse(runtime, |mouse| {
            mouse.set_cursor_tooltip("Stale tooltip".to_string(), Some(0), None, None);
            assert_eq!(mouse.cursor_tooltip_state().tooltip_text, "Stale tooltip");
            assert!(!mouse.cursor_tooltip_state().is_tooltip_empty);
        });

        update_load_screen_with_pump(
            LoadScreenKind::SinglePlayer,
            50.0,
            Some(&mut *presentation_pump),
            runtime,
        )
        .unwrap();

        with_fixture_mouse(runtime, |mouse| {
            assert_eq!(mouse.cursor_tooltip_state().tooltip_text, "");
            assert!(mouse.cursor_tooltip_state().is_tooltip_empty);
        });
    });
}

#[test]
fn map_transfer_update_pumps_liteupdate_before_clearing_tooltip_like_cpp() {
    crate::test_support::ensure_ambient_host();
    if matches!(
        crate::test_process::run_bounded(
            module_path!(),
            "map_transfer_update_pumps_liteupdate_before_clearing_tooltip_like_cpp"
        ),
        crate::test_process::TestProcess::ParentVerified
    ) {
        return;
    }
    let mut fixture = LoadScreenFixture::new();
    fixture.with_runtime(|runtime, presentation_pump, audio_trace| {
        let operation_windows = runtime.windows.clone();

        let calls = Arc::new(AtomicUsize::new(0));
        let hook_calls = Arc::clone(&calls);
        clear_map_transfer_liteupdate_hook(runtime.state);
        register_map_transfer_liteupdate_hook(runtime.state, move |receiving_mouse| {
            hook_calls.fetch_add(1, Ordering::SeqCst);
            {
                let mouse = receiving_mouse.expect("fixture callback has actual Mouse");
                mouse.set_cursor_tooltip(
                    "Network pump touched tooltip".to_string(),
                    None,
                    None,
                    None,
                )
            }
        });

        update_load_screen_with_pump(
            LoadScreenKind::MapTransfer,
            0.0,
            Some(&mut *presentation_pump),
            runtime,
        )
        .unwrap();

        assert_eq!(calls.load(Ordering::SeqCst), 1);
        with_fixture_mouse(runtime, |mouse| {
            assert_eq!(mouse.cursor_tooltip_state().tooltip_text, "");
            assert!(mouse.cursor_tooltip_state().is_tooltip_empty);
        });
        clear_map_transfer_liteupdate_hook(runtime.state);
    });
}

#[test]
fn non_map_transfer_updates_do_not_pump_liteupdate() {
    crate::test_support::ensure_ambient_host();
    if matches!(
        crate::test_process::run_bounded(
            module_path!(),
            "non_map_transfer_updates_do_not_pump_liteupdate"
        ),
        crate::test_process::TestProcess::ParentVerified
    ) {
        return;
    }
    let mut fixture = LoadScreenFixture::new();
    fixture.with_runtime(|runtime, presentation_pump, audio_trace| {
        let operation_windows = runtime.windows.clone();

        let calls = Arc::new(AtomicUsize::new(0));
        let hook_calls = Arc::clone(&calls);
        clear_map_transfer_liteupdate_hook(runtime.state);
        register_map_transfer_liteupdate_hook(runtime.state, move |receiving_mouse| {
            hook_calls.fetch_add(1, Ordering::SeqCst);
        });

        update_load_screen_with_pump(
            LoadScreenKind::SinglePlayer,
            0.0,
            Some(&mut *presentation_pump),
            runtime,
        )
        .unwrap();

        assert_eq!(calls.load(Ordering::SeqCst), 0);
        clear_map_transfer_liteupdate_hook(runtime.state);
    });
}

