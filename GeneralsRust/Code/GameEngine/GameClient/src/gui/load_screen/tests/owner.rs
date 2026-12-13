// LoadScreen.cpp owner fixture cases; included in the original logical test module.

#[test]
fn peer_loading_state_and_retirement_are_independent() {
    crate::test_support::ensure_ambient_host();
    let mut owner = LoadScreenFixture::new();
    owner.with_runtime(|runtime, _, _| {
        runtime.state.single_player.movie_label = "owner-intro".into();
        runtime.state.multiplayer.player_lookup[3] = 5;
        {
            let mut peer = LoadScreenFixture::new();
            peer.with_runtime(|peer, _, _| {
                peer.state.single_player.movie_label = "peer-intro".into();
                peer.state.multiplayer.player_lookup[3] = 1;
                reset_multiplayer_load_screen_state(peer);
                assert_eq!(peer.state.multiplayer.player_lookup[3], -1);
            });
        }
        assert_eq!(runtime.state.single_player.movie_label, "owner-intro");
        assert_eq!(runtime.state.multiplayer.player_lookup[3], 5);
    });
}

#[test]
fn reset_visits_only_the_receiving_window_tree() {
    crate::test_support::ensure_ambient_host();
    let mut first = LoadScreenFixture::new();
    let mut second = LoadScreenFixture::new();
    let root_name = descriptor_for_kind(LoadScreenKind::Multiplayer).root;
    first.with_runtime(|first, _, _| {
        let windows = first.windows;
        windows.with_manager(|wm| {
            let root = wm
                .create_window(None, 0, 0, 100, 100, &mut first.effects)
                .unwrap();
            root.borrow_mut().set_name(root_name);
        });
        second.with_runtime(|second, _, _| {
            let windows = second.windows;
            windows.with_manager(|wm| {
                let root = wm
                    .create_window(None, 0, 0, 100, 100, &mut second.effects)
                    .unwrap();
                root.borrow_mut().set_name(root_name);
            });
            reset_load_screen(LoadScreenKind::Multiplayer, second);
            assert!(
                first
                    .windows
                    .with_manager_ref(|wm| wm.find_window_by_name(root_name).is_some())
            );
            assert!(
                second
                    .windows
                    .with_manager_ref(|wm| wm.find_window_by_name(root_name).is_none())
            );
        });
    });
}

#[test]
fn multiplayer_loading_screen_teardown_fades_receiving_music_once() {
    use game_engine::common::audio::game_audio::SoundPlaybackHook;
    use game_engine::common::audio::{AudioEventRts, AudioManager};
    use std::sync::{Arc, Mutex};

    struct FixtureOutput;
    impl SoundPlaybackHook for FixtureOutput {
        fn play(&self, _: &AudioEventRts) -> Result<(), String> {
            Ok(())
        }
        fn stop(&self, _: u32) {}
        fn pause(&self, _: u32) {}
        fn resume(&self, _: u32) {}
        fn is_playing(&self, _: u32) -> bool {
            true
        }
    }

    crate::test_support::ensure_ambient_host();
    let mixer = Arc::new(Mutex::new(AudioManager::with_playback_hook(Box::new(
        FixtureOutput,
    ))));
    let mixer_state = || {
        let mixer = mixer.lock().unwrap();
        (
            mixer.active_event_count(),
            mixer.fading_audio_count(),
            mixer.fading_frames(),
        )
    };
    let mut receiver = LoadScreenFixture::with_mixer(Arc::clone(&mixer));
    let mut peer = LoadScreenFixture::with_mixer(Arc::clone(&mixer));
    peer.with_runtime(|runtime, _, _| play_multiplayer_load_screen_music("Load_USA", runtime));
    receiver.with_runtime(|runtime, _, _| {
        let windows = runtime.windows;
        windows.with_manager(|wm| {
            for kind in [LoadScreenKind::Multiplayer, LoadScreenKind::GameSpy] {
                let root = wm
                    .create_window(None, 0, 0, 100, 100, &mut runtime.effects)
                    .unwrap();
                root.borrow_mut().set_name(descriptor_for_kind(kind).root);
            }
        });
        play_multiplayer_load_screen_music("Load_USA", runtime);
        assert_eq!(mixer_state(), (2, 0, 0));

        reset_load_screen(LoadScreenKind::GameSpy, runtime);
        runtime.effects.pump_menu_audio();
        assert_eq!(mixer_state(), (2, 0, 0));

        reset_load_screen(LoadScreenKind::Multiplayer, runtime);
        assert_eq!(mixer_state(), (2, 0, 0), "teardown doesn't pump audio");
        runtime.effects.play_menu_audio("Load_USA").unwrap();
        reset_load_screen(LoadScreenKind::Multiplayer, runtime);
        runtime.effects.pump_menu_audio();
        assert_eq!(
            mixer_state(),
            (2, 1, 1),
            "loading music must fade while peer and next track stay active"
        );
    });
}

#[test]
fn windowless_multiplayer_deployment_preserves_sparse_progress_without_a_root() {
    crate::test_support::ensure_ambient_host();
    let mut receiver = LoadScreenFixture::new();
    receiver.with_runtime(|runtime, _, _| {
        let context = LoadScreenInitContext {
            local_team_number: 3,
            local_general_portrait: None,
            local_template_name: "FactionChina".into(),
            slots: vec![
                load_screen_slot("CPU", "USA", 0, true, true),
                load_screen_slot("Empty", "GLA", 1, false, false),
                load_screen_slot("Guest", "China", 3, false, true),
            ],
            ..Default::default()
        };
        let view = begin_windowless_multiplayer_load(&context, runtime);
        assert_eq!(view.slots.len(), 2);
        assert_eq!(view.slots[1].player_name, "Guest");
        assert_eq!(view.local_general_portrait.as_deref(), Some("SNFactionLogoLg_China"));
        assert_eq!(runtime.state.multiplayer.local_player_id, 3);
        assert_eq!(runtime.state.multiplayer.player_lookup[3], 1);
        assert!(process_load_screen_progress(LoadScreenKind::Multiplayer, 3, 50., runtime));
        assert!(!process_load_screen_progress(LoadScreenKind::Multiplayer, 1, 50., runtime));
        runtime.windows.with_manager_ref(|windows| assert_eq!(windows.root_window_count(), 0));
        end_windowless_multiplayer_load(runtime);
        assert_eq!(runtime.state.multiplayer, MultiplayerLoadScreenState::default());
    });
}

#[test]
fn windowless_mission_deployment_preserves_campaign_art_and_never_builds_roots() {
    crate::test_support::ensure_ambient_host();
    let mut receiver = LoadScreenFixture::new();
    receiver.with_runtime(|runtime, _, _| {
        let manager = runtime.effects.campaign_manager.as_deref_mut().unwrap();
        manager.new_campaign("USA".into()).new_mission("Mission1".into());
        manager.set_campaign_and_mission("USA", "Mission1");
        for kind in [LoadScreenKind::SinglePlayer, LoadScreenKind::Challenge] {
            let briefing = begin_windowless_mission_load(kind, &Default::default(), runtime);
            if kind == LoadScreenKind::SinglePlayer {
                assert_eq!(briefing.background.as_deref(), Some("MissionLoad_USA"));
            }
            assert!(runtime.videos().host_loading());
            assert!(mission_movie_frame(kind, runtime).is_none());
            runtime.windows.with_manager_ref(|windows| assert_eq!(windows.root_window_count(), 0));
            end_windowless_mission_load(kind, runtime);
            assert!(!runtime.videos().host_loading());
        }
    });
}
