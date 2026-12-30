//! Split from `gui/game_window.rs` for module-size parity.
//! Observable window behavior is unchanged.

use crate::gui::gadgets::RadioButtonGroup;
use crate::gui::gadgets::Rect;
use crate::gui::gadgets::tabcontrol;
use crate::gui::shell::Color as ShellColor;

use super::prelude::*;
use super::*;

#[test]
fn undefined_window_color_matches_cpp_transparent_white_sentinel() {
    crate::test_support::ensure_ambient_host();
    assert_eq!(WIN_COLOR_UNDEFINED, 0x00FF_FFFF);
}

#[test]
fn window_instance_data_defaults_match_cpp_init() {
    crate::test_support::ensure_ambient_host();
    let data = WindowInstanceData::default();
    assert_eq!(data.tooltip_delay, -1);
    assert_eq!(data.enabled_draw_data[0].color, WIN_COLOR_UNDEFINED);
    assert_eq!(data.enabled_draw_data[0].border_color, WIN_COLOR_UNDEFINED);
    assert_eq!(data.enabled_text.color, WIN_COLOR_UNDEFINED);
    assert_eq!(data.disabled_text.color, WIN_COLOR_UNDEFINED);
    assert_eq!(data.hilite_text.color, WIN_COLOR_UNDEFINED);
}

#[test]
fn legacy_virtual_keys_map_to_gadget_key_codes_like_cpp() {
    crate::test_support::ensure_ambient_host();
    assert_eq!(map_keycode(0x21), KeyCode::PageUp);
    assert_eq!(map_keycode(0x22), KeyCode::PageDown);
    assert_eq!(map_keycode(0x23), KeyCode::End);
    assert_eq!(map_keycode(0x24), KeyCode::Home);
    assert_eq!(map_keycode(0x25), KeyCode::Left);
    assert_eq!(map_keycode(0x26), KeyCode::Up);
    assert_eq!(map_keycode(0x27), KeyCode::Right);
    assert_eq!(map_keycode(0x28), KeyCode::Down);
}

#[test]
fn static_text_label_system_messages_match_cpp() {
    crate::test_support::ensure_ambient_host();
    let mut payload_messages = Vec::new();
    let mut payload_manager = crate::gui::window_manager::WindowManager::new();
    let effects = &mut WindowEventEffects::new(&mut payload_messages);
    effects.manager = Some(&mut payload_manager);

    let mut window = GameWindow::new();
    window.set_widget(WindowWidget::StaticText(StaticText::new(7, 0, 0, 120, 24)));

    assert_eq!(
        with_payload(
            effects,
            WindowMsgPayload::Text("Mission Objective".to_string()),
            |effects, token| {
                window.send_system_message(WindowMessage::User(GGM_SET_LABEL), token, 0, effects)
            },
        ),
        WindowMsgHandled::Handled
    );
    assert_eq!(window.get_text(), "Mission Objective");
    assert_eq!(
        window.widget().and_then(|widget| match widget {
            WindowWidget::StaticText(static_text) => Some(static_text.text()),
            _ => None,
        }),
        Some("Mission Objective")
    );

    let token = push_payload(effects, WindowMsgPayload::Text(String::new()));
    assert_eq!(
        window.send_system_message(WindowMessage::User(GGM_GET_LABEL), 0, token, effects),
        WindowMsgHandled::Handled
    );
    assert_eq!(
        pop_payload(effects, token),
        Some(WindowMsgPayload::Text("Mission Objective".to_string()))
    );
}

#[test]
fn numeric_gadget_messages_reach_the_static_text_callback() {
    crate::test_support::ensure_ambient_host();
    let mut messages = Vec::new();
    let mut effects = WindowEventEffects::new(&mut messages);
    let mut window = GameWindow::new();
    window.set_widget(WindowWidget::StaticText(StaticText::new(7, 0, 0, 120, 24)));

    // Gadget.h starts GadgetGameMessage at 16384, below GWM_USER.
    let label = WindowMsgPayload::Text("Target acquired".into());
    let handled = with_payload(&mut effects, label.clone(), |effects, token| {
        window.send_system_message(WindowMessage::from(16_385), token, 0, effects)
    });
    assert_eq!(handled, WindowMsgHandled::Handled);
    let (handled, value) =
        with_payload_mut(&mut effects, WindowMsgPayload::None, |effects, token| {
            window.send_system_message(WindowMessage::from(16_386), 0, token, effects)
        });
    assert_eq!(handled, WindowMsgHandled::Handled);
    assert_eq!(value, Some(label));
}

#[test]
fn progress_bar_ignores_focus_and_only_accepts_progress_messages() {
    crate::test_support::ensure_ambient_host();
    let mut messages = Vec::new();
    let mut effects = WindowEventEffects::new(&mut messages);
    let mut manager = crate::gui::window_manager::WindowManager::new();
    let window = Rc::new(RefCell::new(GameWindow::new()));
    let bar = ProgressBar::new(8, 0, 0, 120, 24);
    window
        .borrow_mut()
        .set_widget(WindowWidget::ProgressBar(bar));

    manager.set_focus(Some(&window), &mut effects).unwrap();
    assert!(manager.get_focus().is_none());
    let mut window = window.borrow_mut();
    let result = with_payload(
        &mut effects,
        WindowMsgPayload::Text("Unexpected".into()),
        |effects, token| {
            window.send_system_message(WindowMessage::User(GGM_SET_LABEL), token, 0, effects)
        },
    );
    assert_eq!(result, WindowMsgHandled::Ignored);
    assert!(window.get_text().is_empty());

    for (input, expected) in [(50, 50), (-1, 50), (101, 50), (100, 100), (0, 0)] {
        let result = window.send_system_message(
            WindowMessage::from(16_432),
            input as WindowMsgData,
            0,
            &mut effects,
        );
        assert_eq!(result, WindowMsgHandled::Handled);
        assert_eq!(window.get_user_data::<i32>(), Some(&expected));
        assert_eq!(
            window.progress_bar_mut().unwrap().percentage(),
            expected as f32
        );
    }
}

#[test]
fn typed_text_payload_roundtrip_works() {
    crate::test_support::ensure_ambient_host();
    let mut payload_messages = Vec::new();
    let mut payload_manager = crate::gui::window_manager::WindowManager::new();
    let effects = &mut WindowEventEffects::new(&mut payload_messages);
    effects.manager = Some(&mut payload_manager);

    let mut window = GameWindow::new();
    window.set_widget(WindowWidget::StaticText(StaticText::new(8, 0, 0, 120, 24)));

    assert_eq!(
        with_payload(
            effects,
            WindowMsgPayload::Text("Zero Hour".to_string()),
            |effects, token| {
                window.send_system_message(WindowMessage::User(GGM_SET_LABEL), token, 0, effects)
            }
        ),
        WindowMsgHandled::Handled
    );
    assert_eq!(window.get_text(), "Zero Hour");

    let (handled, out) = with_payload_mut(
        effects,
        WindowMsgPayload::Text(String::new()),
        |effects, token| {
            window.send_system_message(WindowMessage::User(GGM_GET_LABEL), 0, token, effects)
        },
    );
    assert_eq!(handled, WindowMsgHandled::Handled);
    assert_eq!(out, Some(WindowMsgPayload::Text("Zero Hour".to_string())));
}

#[test]
fn write_input_focus_response_uses_payload_token_not_raw_ptr() {
    crate::test_support::ensure_ambient_host();
    let mut payload_messages = Vec::new();
    let mut payload_manager = crate::gui::window_manager::WindowManager::new();
    let effects = &mut WindowEventEffects::new(&mut payload_messages);
    effects.manager = Some(&mut payload_manager);

    let token = push_payload(effects, WindowMsgPayload::Bool(false));
    assert_eq!(
        dispatch_focus_response(effects, 1, token, true),
        WindowMsgHandled::Handled
    );
    assert_eq!(
        pop_payload(effects, token),
        Some(WindowMsgPayload::Bool(true))
    );

    let lose_token = push_payload(effects, WindowMsgPayload::Bool(true));
    assert_eq!(
        dispatch_focus_response(effects, 0, lose_token, false),
        WindowMsgHandled::Handled
    );
    assert_eq!(
        pop_payload(effects, lose_token),
        Some(WindowMsgPayload::Bool(true))
    );

    let mut window = GameWindow::new();
    window.set_widget(WindowWidget::CheckBox(CheckBox::new(31, 0, 0, 16)));
    let focus_token = push_payload(effects, WindowMsgPayload::Bool(false));
    assert_eq!(
        window.send_system_message(WindowMessage::InputFocus, 1, focus_token, effects),
        WindowMsgHandled::Handled
    );
    assert_eq!(
        pop_payload(effects, focus_token),
        Some(WindowMsgPayload::Bool(true))
    );
}

#[test]
fn static_text_input_focus_is_ignored_like_cpp_system_callback() {
    crate::test_support::ensure_ambient_host();
    let mut payload_messages = Vec::new();
    let mut payload_manager = crate::gui::window_manager::WindowManager::new();
    let effects = &mut WindowEventEffects::new(&mut payload_messages);
    effects.manager = Some(&mut payload_manager);

    let owner_seen = Rc::new(RefCell::new(Vec::new()));
    let owner = Rc::new(RefCell::new(GameWindow::new()));
    {
        let owner_seen = owner_seen.clone();
        owner
            .borrow_mut()
            .set_system_callback(move |_, msg, data1, data2| {
                owner_seen.borrow_mut().push((msg, data1, data2));
                WindowMsgHandled::Handled
            });
    }

    let token = push_payload(effects, WindowMsgPayload::Bool(true));
    let mut window = GameWindow::new();
    window.set_id(9);
    window.set_owner(Some(&owner));
    window.set_widget(WindowWidget::StaticText(StaticText::new(9, 0, 0, 120, 24)));

    assert_eq!(
        window.send_system_message(WindowMessage::InputFocus, 1, token, effects),
        WindowMsgHandled::Ignored
    );
    assert_eq!(
        pop_payload(effects, token),
        Some(WindowMsgPayload::Bool(true))
    );
    assert!(!window.instance_data().state.contains(WindowState::HILITED));
    assert!(owner_seen.borrow().is_empty());
}

#[test]
fn test_window_creation() {
    crate::test_support::ensure_ambient_host();
    let window = GameWindow::new();
    assert_eq!(window.get_id(), WINDOW_ID_INVALID);
    assert_eq!(window.get_size(), (0, 0));
    assert_eq!(window.get_position(), (0, 0));
    assert!(!window.is_enabled());
    assert!(!window.is_hidden());
}

#[test]
fn is_enabled_fail_closed_when_parent_mutably_borrowed() {
    crate::test_support::ensure_ambient_host();
    let parent = Rc::new(RefCell::new(GameWindow::new()));
    let child = Rc::new(RefCell::new(GameWindow::new()));

    parent.borrow_mut().enable(true).unwrap();
    {
        let mut child = child.borrow_mut();
        child.enable(true).unwrap();
        child.set_parent(Some(&parent));
    }

    let _parent_mut = parent.borrow_mut();
    assert!(
        !child.borrow().is_enabled(),
        "parent already mutably borrowed: fail-closed as not enabled, no RefCell alias"
    );
}

#[test]
fn text_length_counts_characters_like_cpp_unicode_string() {
    crate::test_support::ensure_ambient_host();
    let mut window = GameWindow::new();

    window.set_text("Aé中").unwrap();

    assert_eq!(window.get_text_length(), 3);
    assert_eq!(window.get_text().len(), 6);
}

#[test]
fn combo_box_dropdown_height_matches_cpp_font_formula() {
    crate::test_support::ensure_ambient_host();
    assert_eq!(GameWindow::combo_box_dropdown_height(3, 5, 14), 52);
    assert_eq!(GameWindow::combo_box_dropdown_height(7, 5, 14), 84);
    assert_eq!(GameWindow::combo_box_dropdown_height(0, 5, 14), 4);
}

#[test]
fn test_window_status_flags() {
    crate::test_support::ensure_ambient_host();
    let mut window = GameWindow::new();

    window.set_status(WindowStatus::ENABLED | WindowStatus::ACTIVE);
    assert!(window.get_status().contains(WindowStatus::ENABLED));
    assert!(window.get_status().contains(WindowStatus::ACTIVE));

    window.clear_status(WindowStatus::ENABLED);
    assert!(!window.get_status().contains(WindowStatus::ENABLED));
    assert!(window.get_status().contains(WindowStatus::ACTIVE));
}

#[test]
fn win_is_hidden_checks_only_own_status_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let parent = Rc::new(RefCell::new(GameWindow::new()));
    let child = Rc::new(RefCell::new(GameWindow::new()));
    child.borrow_mut().set_parent(Some(&parent));
    parent.borrow_mut().add_child(child.clone());

    parent.borrow_mut().hide_without_manager_side_effects(true).unwrap();
    assert!(parent.borrow().is_hidden());
    assert!(!child.borrow().is_hidden());

    parent.borrow_mut().hide_without_manager_side_effects(false).unwrap();
    assert!(!parent.borrow().is_hidden());
    assert!(!child.borrow().is_hidden());
}

#[test]
fn win_is_child_checks_full_parent_chain_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let parent = Rc::new(RefCell::new(GameWindow::new()));
    let child = Rc::new(RefCell::new(GameWindow::new()));
    let grandchild = Rc::new(RefCell::new(GameWindow::new()));
    let sibling = Rc::new(RefCell::new(GameWindow::new()));

    child.borrow_mut().set_parent(Some(&parent));
    parent.borrow_mut().add_child(child.clone());
    grandchild.borrow_mut().set_parent(Some(&child));
    child.borrow_mut().add_child(grandchild.clone());

    assert!(parent.borrow().is_child(&child.borrow()));
    assert!(parent.borrow().is_child(&grandchild.borrow()));
    assert!(child.borrow().is_child(&grandchild.borrow()));
    assert!(!parent.borrow().is_child(&parent.borrow()));
    assert!(!parent.borrow().is_child(&sibling.borrow()));
}

#[test]
fn checkbox_widget_sync_sets_selected_state_like_cpp_instance_data() {
    crate::test_support::ensure_ambient_host();
    let mut window = GameWindow::new();
    window.set_id(19);
    window.enable(true).unwrap();
    window.set_widget(WindowWidget::CheckBox(CheckBox::new(19, 0, 0, 16)));
    window.check_box_mut().unwrap().set_checked(true);
    window.sync_state_from_widget();

    assert!(matches!(
        window.widget(),
        Some(WindowWidget::CheckBox(checkbox)) if checkbox.is_checked()
    ));
    assert!(window.instance_data().state.contains(WindowState::SELECTED));
}

#[test]
fn input_focus_notifies_owner_and_updates_hilite_like_cpp_gadgets() {
    crate::test_support::ensure_ambient_host();
    let mut payload_messages = Vec::new();
    let mut payload_manager = crate::gui::window_manager::WindowManager::new();
    let effects = &mut WindowEventEffects::new(&mut payload_messages);
    effects.manager = Some(&mut payload_manager);

    let owner_seen = Rc::new(RefCell::new(Vec::new()));
    let owner = Rc::new(RefCell::new(GameWindow::new()));
    {
        let owner_seen = owner_seen.clone();
        owner
            .borrow_mut()
            .set_system_callback(move |_, msg, data1, data2| {
                owner_seen.borrow_mut().push((msg, data1, data2));
                WindowMsgHandled::Handled
            });
    }

    let mut window = GameWindow::new();
    window.set_id(31);
    window.set_owner(Some(&owner));
    window.set_widget(WindowWidget::CheckBox(CheckBox::new(31, 0, 0, 16)));

    let gain_token = push_payload(effects, WindowMsgPayload::Bool(false));
    assert_eq!(
        window.send_system_message(WindowMessage::InputFocus, 1, gain_token, effects),
        WindowMsgHandled::Handled
    );
    assert_eq!(
        pop_payload(effects, gain_token),
        Some(WindowMsgPayload::Bool(true))
    );
    assert!(window.instance_data().state.contains(WindowState::HILITED));

    let lose_token = push_payload(effects, WindowMsgPayload::Bool(true));
    assert_eq!(
        window.send_system_message(WindowMessage::InputFocus, 0, lose_token, effects),
        WindowMsgHandled::Handled
    );
    assert_eq!(
        pop_payload(effects, lose_token),
        Some(WindowMsgPayload::Bool(false))
    );
    assert!(!window.instance_data().state.contains(WindowState::HILITED));

    assert_eq!(
        owner_seen.borrow().as_slice(),
        &[
            (WindowMessage::User(GGM_FOCUS_CHANGE), 1, 31),
            (WindowMessage::User(GGM_FOCUS_CHANGE), 0, 31),
        ]
    );
}

#[test]
fn radio_input_focus_does_not_set_hilite_on_gain_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let mut payload_messages = Vec::new();
    let mut payload_manager = crate::gui::window_manager::WindowManager::new();
    let effects = &mut WindowEventEffects::new(&mut payload_messages);
    effects.manager = Some(&mut payload_manager);

    let owner_seen = Rc::new(RefCell::new(Vec::new()));
    let owner = Rc::new(RefCell::new(GameWindow::new()));
    {
        let owner_seen = owner_seen.clone();
        owner
            .borrow_mut()
            .set_system_callback(move |_, msg, data1, data2| {
                owner_seen.borrow_mut().push((msg, data1, data2));
                WindowMsgHandled::Handled
            });
    }

    let mut window = GameWindow::new();
    window.set_id(32);
    window.set_owner(Some(&owner));
    window.set_widget(WindowWidget::RadioButton(RadioButton::new(
        32,
        0,
        0,
        16,
        RadioButtonGroup::new(4),
    )));

    let gain_token = push_payload(effects, WindowMsgPayload::Bool(false));
    assert_eq!(
        window.send_system_message(WindowMessage::InputFocus, 1, gain_token, effects),
        WindowMsgHandled::Handled
    );
    assert_eq!(
        pop_payload(effects, gain_token),
        Some(WindowMsgPayload::Bool(true))
    );
    assert!(!window.instance_data().state.contains(WindowState::HILITED));

    window.set_hilite_state(true);
    let lose_token = push_payload(effects, WindowMsgPayload::Bool(false));
    assert_eq!(
        window.send_system_message(WindowMessage::InputFocus, 0, lose_token, effects),
        WindowMsgHandled::Handled
    );
    assert_eq!(
        pop_payload(effects, lose_token),
        Some(WindowMsgPayload::Bool(true))
    );
    assert!(!window.instance_data().state.contains(WindowState::HILITED));

    assert_eq!(
        owner_seen.borrow().as_slice(),
        &[
            (WindowMessage::User(GGM_FOCUS_CHANGE), 1, 32),
            (WindowMessage::User(GGM_FOCUS_CHANGE), 0, 32),
        ]
    );
}

#[test]
fn test_window_region() {
    crate::test_support::ensure_ambient_host();
    let region = WindowRegion::new(10, 20, 100, 200);
    assert_eq!(region.low.x, 10);
    assert_eq!(region.low.y, 20);
    assert_eq!(region.high.x, 110);
    assert_eq!(region.high.y, 220);
    assert_eq!(region.width(), 100);
    assert_eq!(region.height(), 200);

    assert!(region.contains_point(50, 100));
    assert!(!region.contains_point(5, 100));
    assert!(!region.contains_point(50, 250));
}

#[test]
fn test_user_data() {
    crate::test_support::ensure_ambient_host();
    let mut window = GameWindow::new();

    window.set_user_data(42i32);
    assert_eq!(window.get_user_data::<i32>(), Some(&42));
    assert_eq!(window.get_user_data::<String>(), None);

    window.set_user_data("test".to_string());
    assert_eq!(window.get_user_data::<String>(), Some(&"test".to_string()));
    assert_eq!(window.get_user_data::<i32>(), None);
}

#[test]
fn image_status_with_defined_color_does_not_emit_draw_rect_fill() {
    crate::test_support::ensure_ambient_host();
    // Regression windows: MainMenu.wnd:MainMenuParent, MainMenu.wnd:Logo,
    // MainMenu.wnd:MainMenuRuler are WIN_STATUS_IMAGE USER windows that
    // use default_draw_callback. IMAGE + defined color must not fill.
    for name in [
        "MainMenu.wnd:MainMenuParent",
        "MainMenu.wnd:Logo",
        "MainMenu.wnd:MainMenuRuler",
    ] {
        let ops = plan_w3d_game_win_default_draw(true, true, true, true);
        assert_eq!(
            ops,
            vec![W3dDefaultDrawOp::Image],
            "{name} IMAGE + defined color must not emit draw_rect fill"
        );
    }
    let ops = plan_w3d_game_win_default_draw(true, true, true, true);
    assert_eq!(ops, vec![W3dDefaultDrawOp::Image]);
    assert!(
        !ops.contains(&W3dDefaultDrawOp::ColorFill),
        "IMAGE + defined color must not emit draw_rect fill"
    );
    assert!(
        !ops.contains(&W3dDefaultDrawOp::ColorBorder),
        "IMAGE + defined border must not emit draw_rect_outline"
    );
}

#[test]
fn clamp_border_span_rejects_runaway_window_size() {
    crate::test_support::ensure_ambient_host();
    use super::window_impl_draw::{MAX_BORDER_SPAN, clamp_border_span};
    assert_eq!(clamp_border_span(-20), 0);
    assert_eq!(clamp_border_span(800), 800);
    assert_eq!(clamp_border_span(i32::MAX), MAX_BORDER_SPAN);
    assert!(
        MAX_BORDER_SPAN <= 4096,
        "border tiling must stay on-screen-scale"
    );
}

#[test]
fn image_status_missing_image_draws_nothing() {
    crate::test_support::ensure_ambient_host();
    let ops = plan_w3d_game_win_default_draw(true, true, true, false);
    assert!(
        ops.is_empty(),
        "IMAGE with missing mapped image must draw nothing, not a black rect"
    );
}

#[test]
fn non_image_status_emits_color_fill_and_border() {
    crate::test_support::ensure_ambient_host();
    let ops = plan_w3d_game_win_default_draw(false, true, true, false);
    assert_eq!(
        ops,
        vec![W3dDefaultDrawOp::ColorFill, W3dDefaultDrawOp::ColorBorder]
    );
}

#[test]
fn listbox_right_click_sends_right_click_struct_payload() {
    crate::test_support::ensure_ambient_host();
    let mut payload_messages = Vec::new();
    let mut payload_manager = crate::gui::window_manager::WindowManager::new();
    let effects = &mut WindowEventEffects::new(&mut payload_messages);
    effects.manager = Some(&mut payload_manager);

    let owner_seen = Rc::new(RefCell::new(Vec::new()));
    let owner = Rc::new(RefCell::new(GameWindow::new()));
    {
        let owner_seen = owner_seen.clone();
        owner
            .borrow_mut()
            .set_system_callback(move |_, msg, data1, data2| {
                owner_seen.borrow_mut().push((msg, data1, data2));
                WindowMsgHandled::Handled
            });
    }

    let mut window = GameWindow::new();
    window.set_id(3);
    window.enable(true).unwrap();
    window.set_owner(Some(&owner));
    window.set_position(10, 20).unwrap();
    window.set_size(120, 40, effects).unwrap();
    let mut listbox = ListBox::new(3, 0, 0, 120, 40);
    listbox.add_item("Alpha");
    listbox.add_item("Bravo");
    window.set_widget(WindowWidget::ListBox(listbox));
    window.set_cursor_position(5, 8).unwrap();

    assert_eq!(
        window.send_input_message(WindowMessage::RightUp, 0, 0, effects),
        WindowMsgHandled::Handled
    );
    let seen = owner_seen.borrow();
    assert_eq!(seen.len(), 2);
    assert_eq!(seen[0], (WindowMessage::User(GGM_FOCUS_CHANGE), 1, 3));
    assert_eq!(seen[1].0, WindowMessage::User(GLM_RIGHT_CLICKED));
    assert_eq!(seen[1].1, 3);
    match payload(effects, seen[1].2) {
        Some(WindowMsgPayload::RightClick(rc)) => {
            assert_eq!(rc.mouse_x, 15);
            assert_eq!(rc.mouse_y, 28);
        }
        other => panic!("expected RightClick payload, got {other:?}"),
    }
}

fn dispatch_focus_response(
    effects: &mut WindowEventEffects<'_>,
    data1: WindowMsgData,
    data2: WindowMsgData,
    wants_focus: bool,
) -> WindowMsgHandled {
    let mut window = GameWindow::new();
    window.set_system_callback(move |_, _, d1, d2| write_input_focus_response(d1, d2, wants_focus));
    window.send_system_message(WindowMessage::InputFocus, data1, data2, effects)
}

#[test]
fn nested_window_dispatch_restores_loans_and_payloads_after_unwind() {
    crate::test_support::ensure_ambient_host();
    let target = std::rc::Rc::new(std::cell::RefCell::new(GameWindow::new()));
    let mut sibling = GameWindow::new();
    let mut messages = Vec::new();
    let mut effects = WindowEventEffects::new(&mut messages);
    let token = push_payload(&mut effects, WindowMsgPayload::Bool(false));
    let mut borrowed = target.borrow_mut();
    effects.with_lent_window(&mut borrowed, |effects| {
        effects.with_lent_window(&mut sibling, |effects| {
            let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                effects.with_window_mut_and_effects(&target, |window, nested| {
                    assert!(std::ptr::eq(window, target.as_ptr()));
                    assert_eq!(nested.lent_windows.len(), 1);
                    assert!(replace_payload(nested, token, WindowMsgPayload::Bool(true)));
                    nested.queue_window_callback(PendingWindowCallback::ToggleDiplomacy);
                    panic!("interrupt nested dispatch");
                });
            }));
            assert!(panic.is_err());
            assert_eq!(effects.lent_windows.len(), 2);
            effects.with_window_mut(&target, |window| {
                assert!(std::ptr::eq(window, target.as_ptr()));
            });
        });
    });
    assert!(effects.lent_windows.is_empty());
    assert!(effects.has_pending_window_callbacks());
    assert!(matches!(pop_payload(&mut effects, token), Some(WindowMsgPayload::Bool(true))));
}
