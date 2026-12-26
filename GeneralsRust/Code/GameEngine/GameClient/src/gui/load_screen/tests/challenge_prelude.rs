// LoadScreen.cpp challenge prelude fixture cases; included in the original logical test module.

#[test]
fn challenge_postlude_audio_fires_once_and_selects_opponent_taunt() {
    crate::test_support::ensure_ambient_host();
    let mut fixture = LoadScreenFixture::new();
    fixture.with_runtime(|runtime, presentation_pump, audio_trace| {
        let operation_windows = runtime.windows.clone();

        cache_challenge_test_personas(runtime);

        assert_eq!(
            challenge_taunt_sound(
                &with_challenge_load_screen_state(|state| state.opponent.clone().unwrap(), runtime),
                0
            ),
            Some("OpponentTaunt1")
        );
        assert_eq!(
            challenge_taunt_sound(
                &with_challenge_load_screen_state(|state| state.opponent.clone().unwrap(), runtime),
                4
            ),
            Some("OpponentTaunt2")
        );
        let sparse_taunts = ChallengePersonaText {
            taunt_sounds: [
                String::new(),
                "SparseOpponentTaunt2".to_string(),
                String::new(),
            ],
            ..ChallengePersonaText::default()
        };
        assert_eq!(challenge_taunt_sound(&sparse_taunts, 0), Some(""));
        assert_eq!(
            challenge_taunt_sound(&sparse_taunts, 1),
            Some("SparseOpponentTaunt2")
        );
        assert_eq!(challenge_taunt_sound(&sparse_taunts, 2), Some(""));

        finish_challenge_load_screen_audio_postlude(runtime);
        let first = with_challenge_load_screen_state(
            |state| {
                (
                    state.postlude_audio_played,
                    state.high_spec_prelude_active,
                    state.ambient_loop_handle.clone(),
                )
            },
            runtime,
        );
        assert!(first.0);
        assert!(!first.1);

        finish_challenge_load_screen_audio_postlude(runtime);
        let second =
            with_challenge_load_screen_state(|state| state.ambient_loop_handle.clone(), runtime);
        assert_eq!(second, first.2);
    });
}

#[test]
fn challenge_frame_activation_matches_cpp_teletype_gates() {
    crate::test_support::ensure_ambient_host();
    let mut fixture = LoadScreenFixture::new();
    fixture.with_runtime(|runtime, presentation_pump, audio_trace| {
        let operation_windows = runtime.windows.clone();

        cache_challenge_test_personas(runtime);
        let mut wm = WindowManager::new();
        challenge_test_windows(&mut wm, &mut runtime.effects);

        activate_challenge_pieces_frame_windows(&mut wm, FRAME_TITLES_START, runtime);
        for name in CHALLENGE_BIO_LABEL_WINDOWS {
            let window = wm.find_window_by_name(name).expect(name);
            assert!(!window.borrow().is_hidden(), "{name}");
        }
        for name in CHALLENGE_BIO_ENTRY_WINDOWS {
            let window = wm.find_window_by_name(name).expect(name);
            assert!(window.borrow().is_hidden(), "{name}");
        }

        activate_challenge_pieces_frame_windows(&mut wm, FRAME_TELETYPE_START, runtime);
        for name in CHALLENGE_BIO_ENTRY_WINDOWS {
            let window = wm.find_window_by_name(name).expect(name);
            let window = window.borrow();
            assert!(!window.is_hidden(), "{name}");
            assert_eq!(window.get_text(), "");
        }

        activate_challenge_pieces_frame_windows(&mut wm, FRAME_TELETYPE_START + 1, runtime);
        assert_eq!(
            wm.find_window_by_name("ChallengeLoadScreen.wnd:BioNameEntryLeft")
                .expect("left name")
                .borrow()
                .get_text(),
            ""
        );

        activate_challenge_pieces_frame_windows(&mut wm, FRAME_TELETYPE_START + 2, runtime);
        assert_eq!(
            wm.find_window_by_name("ChallengeLoadScreen.wnd:BioNameEntryLeft")
                .expect("left name")
                .borrow()
                .get_text(),
            "G"
        );
        assert_eq!(
            wm.find_window_by_name("ChallengeLoadScreen.wnd:BioBirthplaceEntryRight")
                .expect("right rank")
                .borrow()
                .get_text(),
            "P"
        );
    });
}

