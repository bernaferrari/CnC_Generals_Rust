use super::*;

#[test]
fn purchase_science_art_tracks_late_layout_and_faction_changes() {
    use crate::display::image::{ICoord2D, Image, get_mapped_image_collection};

    crate::test_support::ensure_ambient_host();
    let schemes = game_engine::common::ini::get_control_bar_scheme_manager().unwrap();
    let original = schemes.read().clone();
    for (side, name) in [("TestGLA", "TestGLAPowers"), ("TestUSA", "TestUSAPowers")] {
        let mut image = Image::with_name(name);
        image.set_image_size(ICoord2D::new(392, 430));
        get_mapped_image_collection().write().add_image(image);
        schemes.write().new_control_bar_scheme(format!("{side}8x6"))
            .indicators.power_purchase_image = name.into();
    }
    let mut bar = ControlBar::new();
    let mut manager = WindowManager::new();
    manager.set_screen_size(1344, 756);
    crate::gui::game_window::WindowEventEffects::with_standalone(|effects| {
        bar.apply_control_bar_scheme_for_side("TestGLA", &mut manager, effects);
        bar.ensure_generals_exp_layout(&mut manager, effects);
        let parent = manager.find_window_by_name(GEN_EXP_PARENT).unwrap();
        let check = |name: &str, size| {
            let window = parent.borrow();
            assert!(window.is_hidden());
            assert!(window.get_status().contains(crate::gui::game_window::WindowStatus::IMAGE));
            let art = window.instance_data().enabled_draw_data[0].image.as_ref().unwrap();
            assert_eq!(art.name, name);
            assert_eq!(window.get_size(), size);
        };
        check("TestGLAPowers", (658, 541));
        let origin = parent.borrow().get_position();
        manager.set_screen_size(1024, 720);
        bar.apply_control_bar_scheme_for_side("TestUSA", &mut manager, effects);
        check("TestUSAPowers", (501, 516));
        assert_eq!(parent.borrow().get_position(), origin);
        apply_purchase_science_art("AbsentPowers", (1., 1.), &mut manager, effects);
        assert!(parent.borrow().instance_data().enabled_draw_data[0].image.is_none());
        assert_eq!(parent.borrow().get_size(), (501, 516));
    });
    *schemes.write() = original;
    for name in ["TestGLAPowers", "TestUSAPowers"] {
        get_mapped_image_collection().write().remove_image(name);
    }
}

#[test]
fn purchase_science_rank_batch_keeps_first_case_insensitive_tree_match() {
    crate::test_support::ensure_ambient_host();
    let owner = crate::gui::window_manager::WindowManagerOwner::new();
    crate::gui::game_window::WindowEventEffects::with_standalone(|effects| {
        owner.with_manager(|manager| {
            let parent = manager.create_window(None, 0, 0, 100, 100, effects).unwrap();
            let canonical = "GeneralsExpPoints.wnd:ButtonRank3Number10";
            let mut make = |name: &str| {
                let window = manager
                    .create_window(Some(&parent), 0, 0, 10, 10, effects)
                    .unwrap();
                window.borrow_mut().set_name(name);
                manager.hide_window(&window, false).unwrap();
                window
            };
            let first_candidate = make(canonical);
            let second_candidate = make("generalsexppoints.wnd:buttonrank3number10");
            let distinct = make("GeneralsExpPoints.wnd:ButtonRank1Number0");
            let padded = make("GeneralsExpPoints.wnd:ButtonRank1Number00");
            let expected = manager.find_window_by_name(canonical).unwrap();
            let other = if std::rc::Rc::ptr_eq(&expected, &first_candidate) {
                second_candidate
            } else {
                first_candidate
            };

            let windows = purchase_science_windows(manager);
            ControlBar::new().leftover_apply_purchase_science_windows(manager);
            assert!(std::rc::Rc::ptr_eq(windows[1][10].as_ref().unwrap(), &expected));
            assert!(std::rc::Rc::ptr_eq(windows[0][0].as_ref().unwrap(), &distinct));
            assert!(expected.borrow().is_hidden());
            assert!(distinct.borrow().is_hidden());
            assert!(!other.borrow().is_hidden());
            assert!(!padded.borrow().is_hidden());
            assert!(windows[2].iter().all(Option::is_none));
        });
    });
}

#[test]
fn science_vec_restricted_until_host_or_crate_owns() {
    crate::test_support::ensure_ambient_host();
    // C++ ControlBarCommand.cpp:1219-1261
    let required_ids = [42];
    let required_names = vec!["SCIENCE_StealthFighter".to_string()];
    assert!(!command_button_science_vec_owned(
        |_| false,
        &[],
        &required_ids,
        &required_names
    ));
    assert!(command_button_science_vec_owned(
        |st| st == 42,
        &[],
        &required_ids,
        &required_names
    ));
    assert!(command_button_science_vec_owned(
        |_| false,
        &["SCIENCE_StealthFighter".to_string()],
        &required_ids,
        &required_names
    ));
}

#[test]
fn promotion_refresh_preserves_capture_until_the_cameo_disappears() {
    crate::test_support::ensure_ambient_host();
    let mut manager = WindowManager::new();
    let mut bar = ControlBar::new();
    crate::gui::game_window::WindowEventEffects::with_standalone(|effects| {
        let button = manager.create_window(None, 0, 0, 32, 32, effects).unwrap();
        button.borrow_mut().set_name("GeneralsExpPoints.wnd:ButtonRank1Number0");
        bar.science_state.rank1_buttons = vec![ScienceButtonState {
            command_name: "Command_Promotion".into(),
            science_type: SCIENCE_INVALID,
            is_hidden: false,
            is_enabled: true,
            is_purchased: false,
        }];
        bar.leftover_apply_purchase_science_windows(&mut manager);
        manager.capture_mouse(&button).unwrap();
        bar.leftover_apply_purchase_science_windows(&mut manager);
        assert!(Rc::ptr_eq(&manager.get_capture().unwrap(), &button));
        bar.science_state.rank1_buttons.clear();
        bar.leftover_apply_purchase_science_windows(&mut manager);
        assert!(manager.get_capture().is_none());
        assert!(button.borrow().is_hidden());
    });
}

#[test]
fn promotion_fade_finishes_even_when_every_frame_refreshes_the_context() {
    crate::test_support::ensure_ambient_host();
    let owner = crate::gui::window_manager::WindowManagerOwner::new();
    let mut bar = ControlBar::new();
    crate::gui::game_window::WindowEventEffects::with_standalone(|effects| {
        owner.with_manager(|manager| {
            manager.init_with_transition_ini_for_test(
                "WindowTransition GenExpFade\nWindow\nWinName = GeneralsExpPoints.wnd:GenExpParent\nStyle = WINFADE\nFrameDelay = 0\nEND\nFireOnce = Yes\nEND",
            );
            // GameWindowTransitions.h:486-496 and FadeTransition::update:
            // init hides at 0, frames 1..=9 draw the fade, END (10) reveals.
            for opening in 0..2 {
                bar.toggle_purchase_science_receiving(false, manager, effects);
                assert!(leftover_window_is_hidden(GEN_EXP_PARENT, manager));
                for frame in 1..=10 {
                    bar.mark_ui_dirty();
                    bar.evaluate_context_ui(manager, effects).unwrap();
                    manager.update(effects);
                    assert!(bar.science_state.is_visible);
                    assert_eq!(
                        leftover_window_is_hidden(GEN_EXP_PARENT, manager),
                        frame < 10,
                        "opening {opening}, frame {frame}"
                    );
                }
                bar.toggle_purchase_science_receiving(false, manager, effects);
                assert!(leftover_window_is_hidden(GEN_EXP_PARENT, manager));
                assert!(!bar.science_state.is_visible);

                if opening == 0 {
                    // Interrupt an opening just before END. Its final update
                    // must not reopen the panel or consume the next opening.
                    bar.toggle_purchase_science_receiving(false, manager, effects);
                    for _ in 1..=9 {
                        manager.update(effects);
                    }
                    bar.toggle_purchase_science_receiving(false, manager, effects);
                    for _ in 0..10 {
                        manager.update(effects);
                        assert!(leftover_window_is_hidden(GEN_EXP_PARENT, manager));
                        assert!(!bar.science_state.is_visible);
                    }
                }
            }
        });
    });
}

#[test]
fn native_promotions_use_receiving_rank_state_without_constructing_a_layout() {
    crate::test_support::ensure_ambient_host();
    let owner = crate::gui::window_manager::WindowManagerOwner::new();
    let mut bar = ControlBar::new();
    bar.set_native_hud(true);
    bar.apply_receiving_purchase_sciences([vec![ScienceButtonState {
        command_name: "First".into(),
        science_type: SCIENCE_INVALID,
        is_hidden: false,
        is_enabled: true,
        is_purchased: false,
    }], vec![], vec![]]);
    crate::gui::game_window::WindowEventEffects::with_standalone(|effects| {
        owner.with_manager(|manager| {
            bar.sync_rank_progress_from_presentation(52, 10, 3, 2, manager);
            bar.toggle_purchase_science_receiving(false, manager, effects);
            assert!(bar.get_science_state().is_visible);
            assert_eq!(bar.get_science_state().rank1_buttons[0].command_name, "First");
            assert_eq!(bar.get_science_state().available_points, 2);
            assert!(leftover_find_window(GEN_EXP_PARENT, manager).is_none());
            assert!(bar.last_science_transition_group.is_none());
            bar.toggle_purchase_science_receiving(false, manager, effects);
            assert!(!bar.get_science_state().is_visible);
            bar.set_native_hud(false);
            bar.show_purchase_science_receiving(false, manager, effects);
            assert!(leftover_find_window(GEN_EXP_PARENT, manager).is_some());
        });
    });
}

#[test]
fn show_purchase_science_unhides_gen_exp_parent_and_sets_fade() {
    crate::test_support::ensure_ambient_host();
    // C++ ControlBar.cpp:2918-2933 showPurchaseScience — winHide(FALSE)
    // on GeneralsExpPoints.wnd:GenExpParent + setGroup("GenExpFade").
    let owner = crate::gui::window_manager::WindowManagerOwner::new();
    let mut bar = ControlBar::new();
    crate::gui::game_window::WindowEventEffects::with_standalone(|effects| {
        owner.with_manager(|receiving_manager| {
            bar.show_purchase_science(receiving_manager, effects);
            assert!(
                leftover_find_window(GEN_EXP_PARENT, receiving_manager).is_some(),
                "showPurchaseScience must bind GeneralsExpPoints.wnd:GenExpParent"
            );
            assert!(
                !leftover_window_is_hidden(GEN_EXP_PARENT, receiving_manager),
                "showPurchaseScience must winHide(FALSE) GenExpParent"
            );
        });
    });
    assert!(bar.science_state.is_visible);
    assert_eq!(bar.last_science_transition_group.take(), Some("GenExpFade"));

    owner.with_manager(|receiving_manager| {
        bar.hide_purchase_science(receiving_manager);
        assert!(
            leftover_window_is_hidden(GEN_EXP_PARENT, receiving_manager),
            "hidePurchaseScience must winHide(TRUE) GenExpParent"
        );
    });
    assert!(!bar.science_state.is_visible);
}

#[test]
fn promotion_star_acknowledges_unspent_points_until_another_notification() {
    crate::test_support::ensure_ambient_host();
    let owner = crate::gui::window_manager::WindowManagerOwner::new();
    let mut bar = ControlBar::new();
    let world = gamelogic::system::engine_stores::new_world_services();
    bar.bind_logic_world(Some(&world));
    crate::gui::game_window::WindowEventEffects::with_standalone(|effects| {
        owner.with_manager(|manager| {
            let button = manager.create_window(None, 0, 0, 64, 24, effects).unwrap();
            button.borrow_mut().set_name(BUTTON_GENERAL);
            let image = |name: &str| crate::gui::game_window::Image {
                name: name.into(),
                width: 64,
                height: 24,
            };
            bar.general_button_images = Some([image("Normal"), image("Highlight")]);
            let displayed = || {
                button
                    .borrow()
                    .get_enabled_draw_data(0)
                    .unwrap()
                    .image
                    .unwrap()
                    .name
            };

            bar.update_star_image(manager);
            bar.sync_rank_progress_from_presentation(25, 100, 1, 1, manager);
            bar.current_frame = LOGICFRAMES_PER_SECOND / 2;
            bar.update_star_image(manager);
            assert_eq!(displayed(), "Normal");
            bar.current_frame += 1;
            bar.update_star_image(manager);
            assert_eq!(displayed(), "Highlight");

            bar.show_purchase_science_receiving(false, manager, effects);
            for _ in 0..2 {
                bar.sync_rank_progress_from_presentation(25, 100, 1, 1, manager);
                bar.update_star_image(manager);
                assert_eq!(displayed(), "Normal");
                bar.hide_purchase_science(manager);
            }

            bar.on_receiving_player_rank_or_points_changed(manager, effects.ui_mut(), 2);
            bar.update_star_image(manager);
            assert_eq!(displayed(), "Highlight");
            bar.on_receiving_player_rank_or_points_changed(manager, effects.ui_mut(), 1);
            bar.update_star_image(manager);
            assert_eq!(displayed(), "Normal");
            bar.sync_rank_progress_from_presentation(25, 100, 1, 1, manager);
            bar.update_star_image(manager);
            assert_eq!(displayed(), "Normal");
        });
    });
}

#[test]
fn progress_bar_experience_uses_live_host_skill() {
    crate::test_support::ensure_ambient_host();
    // C++ ControlBar::updateContextPurchaseScience from live local skill.
    let owner = crate::gui::window_manager::WindowManagerOwner::new();
    let mut bar = ControlBar::new();
    owner.with_manager(|receiving_manager| {
        bar.sync_rank_progress_from_presentation(50, 1150, 2, 3, receiving_manager);
    });
    assert_eq!(bar.science_state.live_rank_progress_percent, Some(50));
    assert!((bar.science_state.experience_progress - 0.5).abs() < 0.001);
    assert_eq!(bar.science_state.available_points, 3);
    assert_eq!(bar.science_state.rank_level, 2);
    assert_eq!(bar.science_state.live_skill_points, Some(1150));
}

#[test]
fn generals_button_and_alt_g_toggle_purchase_science_window() {
    crate::test_support::ensure_ambient_host();
    // C++ ControlBarCallback.cpp:396-399 ButtonGeneral → togglePurchaseScience.
    // Host Alt+G routes through TheControlBar::toggle_purchase_science.
    let owner = crate::gui::window_manager::WindowManagerOwner::new();
    let mut bar = ControlBar::new();
    crate::gui::game_window::WindowEventEffects::with_standalone(|effects| {
        owner.with_manager(|receiving_manager| {
            bar.on_generals_button(receiving_manager, effects);
            assert!(!leftover_window_is_hidden(GEN_EXP_PARENT, receiving_manager));
            bar.on_generals_button(receiving_manager, effects);
            assert!(leftover_window_is_hidden(GEN_EXP_PARENT, receiving_manager));
        });
    });
}

#[test]
fn leftover_authored_rect_table_covers_cpp_bound_windows() {
    crate::test_support::ensure_ambient_host();
    // Retail ControlBar.wnd 800x600 rects for the ControlBar.cpp:1054-1225
    // bind names; bottom-right exclusive per WindowManager parse.
    assert_eq!(
        leftover_authored_rect("ControlBar.wnd:MoneyDisplay"),
        Some((360, 437, 439, 456))
    );
    assert_eq!(
        leftover_authored_rect("ControlBar.wnd:ButtonCommand14"),
        Some((553, 545, 603, 589))
    );
    // GeneralsExpPoints windows keep the hidden stub fallback.
    assert_eq!(
        leftover_authored_rect("GeneralsExpPoints.wnd:GenExpParent"),
        None
    );
}

#[test]
fn leftover_ensure_named_window_places_authored_windows_visible() {
    crate::test_support::ensure_ambient_host();
    // Table hit: authored geometry + SHOWN (audit-1 quick win 3) instead
    // of the blind (0,0,200,200) hidden stub.
    let mut wm = crate::gui::window_manager::WindowManager::new();
    let name = "ControlBar.wnd:UnitUpgrade3";
    crate::gui::game_window::WindowEventEffects::with_standalone(|effects| {
        leftover_ensure_named_window(name, &mut wm, effects);
    });
    let win = leftover_find_window(name, &mut wm).expect("UnitUpgrade3 authored fallback");
    let (shown, pos, size) = {
        let w = win.borrow();
        (!w.is_hidden(), w.get_position(), w.get_size())
    };
    assert!(shown, "authored fallback must be SHOWN");
    assert!(size.0 > 0 && size.1 > 0, "authored fallback must be sized");
    assert!(
        pos.0 >= 0 && pos.1 >= 0 && pos.0 < 2000 && pos.1 < 2000,
        "authored fallback must be positioned, got {pos:?}"
    );

    // Table miss keeps the fail-closed hidden stub.
    crate::gui::game_window::WindowEventEffects::with_standalone(|effects| {
        leftover_ensure_named_window("ControlBar.wnd:LeftoverStubProbe", &mut wm, effects);
    });
    let stub = leftover_find_window("ControlBar.wnd:LeftoverStubProbe", &mut wm).expect("stub fallback");
    let stub = stub.borrow();
    assert!(stub.is_hidden(), "non-table names keep the hidden stub");
    assert_eq!(stub.get_size(), (200, 200));
}
