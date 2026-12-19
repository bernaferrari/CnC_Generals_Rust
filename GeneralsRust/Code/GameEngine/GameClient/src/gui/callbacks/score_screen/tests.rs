#[cfg(test)]
mod tests {
    use super::*;

    fn campaign_with_final_movie(is_challenge_campaign: bool, movie: &str) -> Campaign {
        let mut campaign = Campaign::new();
        campaign.is_challenge_campaign = is_challenge_campaign;
        campaign.final_movie_name = movie.to_string();
        campaign
    }

    #[test]
    fn mission_save_description_formats_campaign_and_number_like_cpp() {
        crate::test_support::ensure_ambient_host();
        // C++ GameState.cpp:616-618 UnicodeString::format(GUI:MissionSave, label, n).
        assert_eq!(
            format_mission_save_description("%s Mission %d", "USA Campaign", 2),
            "USA Campaign Mission 2"
        );
        assert_eq!(
            format_mission_save_description("GUI:AutoSave", "China", 1),
            "GUI:AutoSave China 1"
        );
        let desc = current_mission_save_description(&crate::gui::campaign_manager::CampaignManager::new());
        assert!(
            !desc.contains("GUI:AutoSave") || desc.contains('1'),
            "between-mission save must not be bare GUI:AutoSave: {desc}"
        );
    }

    #[test]
    fn boss_superweapons_are_excluded_from_apocalypse_honor_lists() {
        // C++ ScoreScreen.cpp:1949-1960 counts only the 4 non-Boss templates per superweapon.
        assert!(!SUPERWEAPON_TEMPLATES_SCUD.contains(&"Boss_GLAScudStorm"));
        assert!(!SUPERWEAPON_TEMPLATES_SCUD.contains(&"Boss_ScudStorm"));
        assert!(!SUPERWEAPON_TEMPLATES_PPC.contains(&"Boss_ParticleCannonUplink"));
        assert!(!SUPERWEAPON_TEMPLATES_NUKE.contains(&"Boss_NuclearMissileLauncher"));
        assert_eq!(SUPERWEAPON_TEMPLATES_SCUD.len(), 4);
        assert_eq!(SUPERWEAPON_TEMPLATES_PPC.len(), 4);
        assert_eq!(SUPERWEAPON_TEMPLATES_NUKE.len(), 4);
    }

    #[test]
    fn final_victory_movie_includes_challenge_campaigns_like_cpp() {
        crate::test_support::ensure_ambient_host();
        let campaign = campaign_with_final_movie(true, "USACampaignVictory");

        assert_eq!(
            final_victory_movie_to_queue(&campaign, false),
            Some("USACampaignVictory".to_string())
        );
    }

    #[test]
    fn final_victory_movie_respects_empty_and_low_res_cases() {
        crate::test_support::ensure_ambient_host();
        let empty = campaign_with_final_movie(true, "");
        let normal = campaign_with_final_movie(false, "ChinaCampaignVictory");

        assert_eq!(final_victory_movie_to_queue(&empty, false), None);
        assert_eq!(final_victory_movie_to_queue(&normal, true), None);
    }

    #[test]
    fn esc_char_is_consumed_before_key_up_like_cpp() {
        crate::test_support::ensure_ambient_host();
        let mut window = GameWindow::new();

        assert_eq!(
            WindowEventEffects::with_standalone(|effects| score_screen_input(&mut window, WindowMessage::Char, KEY_ESC as WindowMsgData, 0, effects)),
            WindowMsgHandled::Handled
        );
        assert_eq!(
            WindowEventEffects::with_standalone(|effects| score_screen_input(&mut window, WindowMessage::Char, b'A' as WindowMsgData, 0, effects)),
            WindowMsgHandled::Ignored
        );
    }

    #[test]
    fn score_screen_system_consumes_destroy_like_cpp() {
        crate::test_support::ensure_ambient_host();
        let mut window = GameWindow::new();

        let mut emitted_messages = Vec::new();
        let mut effects = WindowEventEffects {
            cursor_mouse: None,
            control_bar_observation: None,
            menu_audio: None,
            input_provenance:
                crate::gui::control_bar::HostControlBarInputProvenance::InjectedOrUnknown,
            standalone_view: None,
            payloads: Default::default(),
            pending_window_callbacks: Default::default(),
            diplomacy_world: None,
            menus: None,
            ime: None,
            manager: None,
            script_display: None,
            window_videos: None,
            window_manager_owner: None,
            selected_window: None,
            lent_windows: Vec::new(),
            emitted_messages: &mut emitted_messages,
            pending_control_bar_clicks: None,
            campaign_manager: None,
            main_menu: None,
            menu_world: None,
            menu_host: None,
            client_frame: None,
            logic_frame: None,
            ui: None,
            pending_main_menu_actions: Vec::new(),
        };
        assert_eq!(
            score_screen_system(&mut window, WindowMessage::Destroy, 0, 0, &mut effects),
            WindowMsgHandled::Handled
        );
    }

    #[test]
    fn start_next_campaign_game_appends_msg_new_game_like_cpp() {
        crate::test_support::ensure_ambient_host();
        let owner = crate::gui::window_manager::WindowManagerOwner::new();
        let mut campaign_manager = CampaignManager::new();
        let campaign = campaign_manager.new_campaign("testcampaign".to_string());
        campaign.first_mission = "m1".to_string();
        campaign.new_mission("m1".to_string()).map_name = "maps/m1.map".to_string();
        campaign_manager.set_campaign("testcampaign");
        let mut emitted_messages = Vec::new();
        let mut menu_host = crate::gui::campaign_launch_host_bridge::MenuHostMailbox::default();
        let mut effects = WindowEventEffects::new(&mut emitted_messages);
        effects.window_manager_owner = Some(&owner);
        effects.campaign_manager = Some(&mut campaign_manager);
        effects.menu_world =
            Some(crate::gui::campaign_launch_host_bridge::MenuWorldFacts::default());
        effects.menu_host = Some(&mut menu_host);
        start_next_campaign_game(&mut effects);
        // Ownership bridge: score screen queues StartCampaign on the receiving
        // mailbox; Main drains it into MSG_NEW_GAME via campaign_message (same
        // as ChallengeMenu). Direct emit was the pre-bridge path.
        let requests = menu_host.take_requests();
        let start = requests.into_iter().find_map(|request| match request.into_parts().0 {
            crate::gui::campaign_launch_host_bridge::MenuHostRequest::StartCampaign {
                descriptor,
                source: crate::gui::campaign_launch_host_bridge::MenuLaunchSource::ScoreScreen,
                ..
            } => Some(descriptor),
            _ => None,
        });
        let descriptor = start.expect("score screen must queue StartCampaign on host mailbox");
        let message = crate::gui::campaign_launch_host_bridge::MenuHostMailbox::campaign_message(
            descriptor,
        );
        assert_eq!(
            message.get_type(),
            &GameMessageType::NewGame,
            "C++ startNextCampaignGame appends MSG_NEW_GAME, not prepare_new_game"
        );
        assert!(
            emitted_messages.is_empty(),
            "StartCampaign must not double-emit NewGame onto the effects stream"
        );
    }

    #[test]
    fn set_text_color_preserves_enabled_border_color_like_cpp() {
        crate::test_support::ensure_ambient_host();
        let window = Rc::new(RefCell::new(GameWindow::new()));
        window
            .borrow_mut()
            .set_enabled_text_colors(0x11223344, 0x55667788);

        set_text_color(&window, 0xaabbccdd);

        let window = window.borrow();
        assert_eq!(window.get_enabled_text_color(), 0xaabbccdd);
        assert_eq!(window.get_enabled_text_border_color(), 0x55667788);
    }

    #[test]
    fn next_campaign_leaves_score_screen_with_immediate_pop_like_cpp() {
        crate::test_support::ensure_ambient_host();
        #[derive(Default)]
        struct TestShellActions {
            events: Vec<&'static str>,
        }

        impl NextCampaignShellActions for TestShellActions {
            fn pop_score_screen_immediate(&mut self) {
                self.events.push("pop_immediate");
            }

            fn hide_shell_for_next_campaign(&mut self) {
                self.events.push("hide_shell");
            }
        }

        let mut shell = TestShellActions::default();

        leave_score_screen_for_next_campaign(&mut shell);

        assert_eq!(shell.events, ["pop_immediate", "hide_shell"]);
    }

    #[test]
    fn skirmish_honor_persist_skip_matches_cpp_sandbox_and_defeat() {
        crate::test_support::ensure_ambient_host();
        // Sandbox or undecided + still active → skip.
        assert!(should_skip_skirmish_honor_persist(true, false, true, true));
        assert!(should_skip_skirmish_honor_persist(
            false, false, false, true
        ));
        // Finished allied defeat while still watching AI → persist loss.
        assert!(!should_skip_skirmish_honor_persist(
            false, true, false, true
        ));
        // Dead local player always persists (even sandbox / undecided).
        assert!(!should_skip_skirmish_honor_persist(
            true, false, false, false
        ));
        // Real victory (not sandbox) persists.
        assert!(!should_skip_skirmish_honor_persist(
            false, false, true, true
        ));
    }

    #[test]
    fn campaign_side_row_skips_neutral_like_cpp() {
        crate::test_support::ensure_ambient_host();
        use game_engine::common::game_common::Relationship;
        assert!(include_in_campaign_side_row(true, Relationship::Allies));
        assert!(!include_in_campaign_side_row(true, Relationship::Enemies));
        assert!(!include_in_campaign_side_row(true, Relationship::Neutral));
        assert!(include_in_campaign_side_row(false, Relationship::Enemies));
        assert!(!include_in_campaign_side_row(false, Relationship::Allies));
        assert!(!include_in_campaign_side_row(false, Relationship::Neutral));
    }

    #[test]
    fn skirmish_blitz_honors_the_bound_completed_frame() {
        crate::test_support::ensure_ambient_host();
        fn bound(frame: u32) -> Option<Rc<RefCell<GameWindow>>> {
            let mut window = GameWindow::new();
            window.set_user_data(ScoreScreenAcademySnapshot {
                end_frame: frame,
                show_advice: false,
                advice: Default::default(),
                player_roster: None,
                is_single_player: None,
                is_skirmish: None,
                session_difficulty: None,
                skirmish_outcome: None,
                replay_multiplayer: None,
                map_name: String::new(),
                recorded_replay: None,
            });
            Some(Rc::new(RefCell::new(window)))
        }
        assert_eq!(score_end_frame(&bound(0)), 0);
        assert_eq!(score_end_frame(&bound(18_000)), 18_000);
        let minutes = score_end_frame(&bound(18_000)) / LOGICFRAMES_PER_SECOND / 60;
        assert_eq!(minutes, 10);
        assert!(minutes >= 5, "10-minute match must not award Blitz5");
        assert!(minutes >= 10, "10-minute match must not award Blitz10");
        let minutes = score_end_frame(&bound(8_999)) / LOGICFRAMES_PER_SECOND / 60;
        assert!(minutes < 5);
        assert!(minutes < 10);
    }

    #[test]
    fn war_school_academy_advice_is_fed_from_leftover() {
        crate::test_support::ensure_ambient_host();
        let mut stats = gamelogic::player::AcademyStats::new();
        let mut info = game_engine::common::rts::AcademyAdviceInfo::default();
        assert!(stats.calculate_academy_advice(&mut info));
        assert_eq!(
            info.advice.first().map(String::as_str),
            Some("ACADEMY:TryBuildingRadar")
        );

        stats.apply_live_notify_snapshot(true, 3, 1, true);
        info = game_engine::common::rts::AcademyAdviceInfo::default();
        assert!(stats.calculate_academy_advice(&mut info));
        assert_ne!(
            info.advice.first().map(String::as_str),
            Some("ACADEMY:TryBuildingRadar")
        );
    }
}
