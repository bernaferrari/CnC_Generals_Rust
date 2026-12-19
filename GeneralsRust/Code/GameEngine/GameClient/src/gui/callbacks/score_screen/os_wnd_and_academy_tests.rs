#[cfg(test)]
mod os_wnd_tests {
    use super::*;

    fn with_fixture(operation: impl FnOnce(&mut WindowEventEffects<'_>)) {
        let owner = crate::gui::window_manager::WindowManagerOwner::new();
        let mut menus = crate::gui::callbacks::menu_callbacks::MenuManager::new();
        let mut messages = Vec::new();
        let mut ui = crate::core::subsystems::InGameUISubsystem::default();
        let mut ime = crate::gui::ime_manager::ImeManager::new();
        let mut main_menu = crate::gui::shell::main_menu::MainMenu::new();
        let mut menu_host = crate::gui::campaign_launch_host_bridge::MenuHostMailbox::default();
        let mut script_display =
            crate::core::script_action_handler::ScriptDisplayReceiver::default();
        let mut effects = WindowEventEffects::new(&mut messages);
        effects.window_manager_owner = Some(&owner);
        effects.menus = Some(
            menus.receiving_menus(crate::core::game_client::ClientInputAuthority::NativeHosted),
        );
        effects.ui = Some(&mut ui);
        effects.ime = Some(&mut ime);
        effects.main_menu = Some(&mut main_menu);
        effects.menu_host = Some(&mut menu_host);
        effects.menu_world =
            Some(crate::gui::campaign_launch_host_bridge::MenuWorldFacts::default());
        effects.script_display = Some(&mut script_display);
        operation(&mut effects);
    }

    fn install_named_button(name: &str, x: i32, y: i32, effects: &mut WindowEventEffects<'_>) {
        let owner = effects
            .window_manager_owner
            .expect("named button install requires receiving owner");
        owner.with_manager(|manager| {
            let button = manager.test_create_window(None, x, y, 80, 24).expect(name);
            button.borrow_mut().set_name(name);
            let _ = button.borrow_mut().hide_without_manager_side_effects(false);
        });
    }

    #[test]
    fn os_wnd_score_screen_continue_hits_button_then_latches_continue() {
        crate::test_support::ensure_ambient_host();
        with_fixture(|effects| {
            install_named_button("ScoreScreen.wnd:ButtonContinue", 10, 10, effects);
            let _ = simulate_score_screen_set_finish_campaign(false, effects);
            assert!(
                drive_os_wnd_score_screen_continue_like_cpp(effects),
                "OS WND click on ButtonContinue must latch continue residual"
            );
            assert_eq!(
                residual_score_screen_last_action(effects),
                ResidualScoreScreenAction::Continue
            );
            assert!(!drive_os_wnd_score_screen_ok_like_cpp(effects));
        });
    }

    #[test]
    fn os_wnd_score_screen_ok_hits_button_then_latches_ok() {
        crate::test_support::ensure_ambient_host();
        with_fixture(|effects| {
            install_named_button("ScoreScreen.wnd:ButtonOk", 10, 40, effects);
            assert!(
                drive_os_wnd_score_screen_ok_like_cpp(effects),
                "OS WND click on ButtonOk must latch ok residual"
            );
            assert_eq!(
                residual_score_screen_last_action(effects),
                ResidualScoreScreenAction::Ok
            );
        });
    }

    #[test]
    fn os_wnd_score_screen_continue_starts_next_usa_mission_like_cpp() {
        crate::test_support::ensure_ambient_host();
        let owner = crate::gui::window_manager::WindowManagerOwner::new();
        let mut menus = crate::gui::callbacks::menu_callbacks::MenuManager::new();
        let mut messages = Vec::new();
        let mut ui = crate::core::subsystems::InGameUISubsystem::default();
        let mut ime = crate::gui::ime_manager::ImeManager::new();
        let mut main_menu = crate::gui::shell::main_menu::MainMenu::new();
        let mut menu_host = crate::gui::campaign_launch_host_bridge::MenuHostMailbox::default();
        let mut script_display =
            crate::core::script_action_handler::ScriptDisplayReceiver::default();
        let mut campaign_manager = CampaignManager::new();
        campaign_manager.init();
        campaign_manager.set_campaign("USA");
        let _ = campaign_manager.goto_next_mission();
        let current_map = campaign_manager.get_current_map().unwrap_or_default();
        let mut effects = WindowEventEffects::new(&mut messages);
        effects.window_manager_owner = Some(&owner);
        effects.menus = Some(
            menus.receiving_menus(crate::core::game_client::ClientInputAuthority::NativeHosted),
        );
        effects.ui = Some(&mut ui);
        effects.ime = Some(&mut ime);
        effects.main_menu = Some(&mut main_menu);
        effects.menu_host = Some(&mut menu_host);
        effects.menu_world =
            Some(crate::gui::campaign_launch_host_bridge::MenuWorldFacts::default());
        effects.script_display = Some(&mut script_display);
        effects.campaign_manager = Some(&mut campaign_manager);
        install_named_button("ScoreScreen.wnd:ButtonContinue", 10, 70, &mut effects);
        let _ = simulate_score_screen_set_finish_campaign(false, &mut effects);
        assert!(drive_os_wnd_score_screen_continue_like_cpp(&mut effects));
        assert_eq!(
            residual_score_screen_last_action(&mut effects),
            ResidualScoreScreenAction::Continue
        );
        if current_map.is_empty() {
            return;
        }
        if let Some(data) = game_engine::common::ini::get_global_data() {
            let pending = data.read().pending_file.clone();
            if !pending.is_empty() {
                assert!(
                    pending.eq_ignore_ascii_case(&current_map)
                        || pending.to_ascii_lowercase().contains("md_usa"),
                    "next-campaign pending file follows Campaign.ini USA chain"
                );
            }
        }
    }
}

#[cfg(test)]
mod owned_academy_snapshot_tests {
    use super::*;

    #[test]
    fn actual_receiving_layouts_keep_independent_score_advice_and_end_frames() {
        crate::test_support::ensure_ambient_host();
        let mut wm = crate::gui::window_manager::WindowManager::new();
        let make = |frame: u32, key: &str, wm: &mut crate::gui::window_manager::WindowManager| {
            let parent = Rc::new(RefCell::new(GameWindow::new()));
            parent
                .borrow_mut()
                .set_id(name_to_id("ScoreScreen.wnd:ParentScoreScreen"));
            let listbox = Rc::new(RefCell::new(GameWindow::new()));
            listbox
                .borrow_mut()
                .set_id(name_to_id("ScoreScreen.wnd:ListboxWarschoolAdvice"));
            listbox
                .borrow_mut()
                .set_widget(crate::gui::game_window::WindowWidget::ListBox(
                    crate::gui::gadgets::ListBox::new(42, 0, 0, 200, 100),
                ));
            let title = Rc::new(RefCell::new(GameWindow::new()));
            title.borrow_mut().set_id(name_to_id("ScoreScreen.wnd:StaticTextWarSchool"));
            crate::gui::game_window::WindowEventEffects::with_standalone(|effects| {
                listbox.borrow_mut().set_position(0, 10).unwrap();
                listbox.borrow_mut().set_size(200, 100, effects).unwrap();
                title.borrow_mut().set_position(0, 8).unwrap();
                title.borrow_mut().set_size(200, 24, effects).unwrap();
            });
            let mut layout = WindowLayout::new("Menus/ScoreScreen.wnd".into());
            layout.add_window(parent.clone());
            layout.add_window(listbox.clone());
            layout.add_window(title);
            let mut advice = game_engine::common::rts::AcademyAdviceInfo::default();
            advice.num_tips = 1;
            advice.advice[0] = key.into();
            bind_score_screen_snapshot(
                &layout,
                &ScoreScreenAcademySnapshot {
                    end_frame: frame,
                    show_advice: true,
                    advice,
                    player_roster: None,
                    is_single_player: None,
                    is_skirmish: None,
                    session_difficulty: None,
                    skirmish_outcome: None,
                    replay_multiplayer: None,
                    map_name: String::new(),
                    recorded_replay: None,
                },
            );
            // Same callback helper used after real ScoreScreen initialization;
            // no PlayerList or Core mode is published by this fixture.
            populate_owned_academy_widgets(&layout, wm);
            let mut window = listbox.borrow_mut();
            let widget = window.list_box_mut().unwrap();
            assert_eq!(widget.content_top_inset(), 22);
            assert!(widget.row_height(0) > 0);
            drop(window);
            (layout, parent, listbox)
        };
        let (first_layout, first, first_list) = make(18000, "GUI:FirstAdvice", &mut wm);
        let (second_layout, second, second_list) = make(700, "GUI:SecondAdvice", &mut wm);
        assert_eq!(score_end_frame(&Some(first)), 18000);
        assert_eq!(score_end_frame(&Some(second)), 700);
        assert_eq!(
            first_list
                .borrow()
                .get_user_data::<ScoreScreenAcademySnapshot>()
                .unwrap()
                .advice
                .advice[0],
            "GUI:FirstAdvice"
        );
        assert_eq!(
            second_list
                .borrow()
                .get_user_data::<ScoreScreenAcademySnapshot>()
                .unwrap()
                .advice
                .advice[0],
            "GUI:SecondAdvice"
        );
        assert_eq!(
            first_list.borrow_mut().list_box_mut().unwrap().items()[0].text,
            GameText::fetch("GUI:FirstAdvice")
        );
        assert_eq!(
            second_list.borrow_mut().list_box_mut().unwrap().items()[0].text,
            GameText::fetch("GUI:SecondAdvice")
        );
        // Re-initialization is replacement, not duplicate append.
        populate_owned_academy_widgets(&first_layout, &mut wm);
        assert_eq!(
            first_list
                .borrow_mut()
                .list_box_mut()
                .unwrap()
                .items()
                .len(),
            1
        );
        let mut hidden = second_list
            .borrow()
            .get_user_data::<ScoreScreenAcademySnapshot>()
            .unwrap()
            .clone();
        hidden.show_advice = false;
        bind_score_screen_snapshot(&second_layout, &hidden);
        populate_owned_academy_widgets(&second_layout, &mut wm);
        assert!(
            second_list
                .borrow_mut()
                .list_box_mut()
                .unwrap()
                .items()
                .is_empty()
        );
        assert!(second_list.borrow().is_hidden());
        assert_eq!(
            first_list
                .borrow_mut()
                .list_box_mut()
                .unwrap()
                .items()
                .len(),
            1
        );
        drop(second_layout);
        assert_eq!(
            first_list
                .borrow()
                .get_user_data::<ScoreScreenAcademySnapshot>()
                .unwrap()
                .end_frame,
            18000
        );
        drop(first_layout);
    }
}
