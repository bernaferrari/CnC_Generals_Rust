//! WindowManager unit tests (parity with C++ GameWindowManager).

use super::*;
use super::apply_window_widget_data;
use crate::gui::gadgets::{TextAlignment, VerticalAlignment};
use crate::gui::game_window::*;
use crate::gui::window_script::{
    ComboBoxData, StaticTextData, TabControlData as ScriptTabControlData, WindowDefinition,
    WindowLayoutDefinition,
};
use game_engine::common::name_key_generator::NameKeyGenerator;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::{Mutex, MutexGuard, OnceLock};

static TEST_MOUSE_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

fn lock_test_mouse() -> MutexGuard<'static, ()> {
    TEST_MOUSE_LOCK
        .get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

fn with_effects<R>(f: impl FnOnce(&mut WindowManager, &mut WindowEventEffects<'_>) -> R) -> R {
    let mut messages = Vec::new();
    let mut manager = WindowManager::new();
    // effects.manager left unset; callers that need manager+effects together use the pair below.
    let mut effects = WindowEventEffects::new(&mut messages);
    f(&mut manager, &mut effects)
}

fn with_managed_effects<R>(f: impl FnOnce(&mut WindowEventEffects<'_>) -> R) -> R {
    crate::gui::game_window::WindowEventEffects::with_standalone(f)
}

#[test]
fn test_window_manager_creation() {
    crate::test_support::ensure_ambient_host();
    let manager = WindowManager::new();
    assert_eq!(manager.window_count, 0);
    assert!(manager.root_windows.is_empty());
    assert!(manager.get_focus().is_none());
}

#[test]
fn receiving_window_manager_instantiates_a_virtual_layout() {
    crate::test_support::ensure_ambient_host();
    with_effects(|manager, effects| {
        manager.bind_layout_source(|path| {
            assert_eq!(path, "Window/Menus/ArchiveOnly.wnd");
            Ok(Some(
                "FILE_VERSION = 2;\nWINDOW\nNAME = \"ArchiveOnly.wnd:Root\";\nWINDOWTYPE = USER;\nEND\n"
                    .into(),
            ))
        });
        let (_, info) = manager
            .create_layout_with_windows("Menus\\ArchiveOnly.wnd", effects)
            .unwrap();
        assert_eq!(info.windows.len(), 1);
    });
}

#[test]
fn named_menu_row_selects_only_a_present_row_and_notifies_its_owner() {
    crate::test_support::ensure_ambient_host();
    let notifications = Rc::new(RefCell::new(Vec::new()));
    with_managed_effects(|effects| {
        let list = effects.with_manager(|manager, effects| {
            let owner = manager.create_window(None, 0, 0, 100, 60, effects).unwrap();
            let observed = Rc::clone(&notifications);
            owner.borrow_mut().set_system_callback(move |_, message, id, row| {
                if message == WindowMessage::User(GLM_SELECTED) {
                    observed.borrow_mut().push((id, row));
                }
                WindowMsgHandled::Handled
            });
            let list = manager.create_window(Some(&owner), 0, 0, 100, 60, effects).unwrap();
            let mut window = list.borrow_mut();
            window.set_name("ReplayMenu.wnd:ListboxReplayFiles");
            let mut widget = crate::gui::gadgets::ListBox::new(window.get_id() as u32, 0, 0, 100, 60);
            widget.add_item("First");
            widget.add_item("Second");
            window.set_widget(WindowWidget::ListBox(widget));
            drop(window);
            list
        });
        let name = "ReplayMenu.wnd:ListboxReplayFiles";
        assert!(!select_named_menu_item(name, 2, effects));
        assert!(notifications.borrow().is_empty());
        assert!(select_named_menu_item(name, 1, effects));
        let mut window = list.borrow_mut();
        assert_eq!(window.list_box_mut().unwrap().selected_indices(), &[1]);
        assert_eq!(&*notifications.borrow(), &[(window.get_id() as usize, 1)]);
    });
}

#[test]
fn named_menu_slider_checks_range_and_delivers_the_receiving_track_message() {
    crate::test_support::ensure_ambient_host();
    let notifications = Rc::new(RefCell::new(Vec::new()));
    with_managed_effects(|effects| {
        let name = "OptionsMenu.wnd:SliderMusicVolume";
        let slider = effects.with_manager(|manager, effects| {
            let owner = manager.create_window(None, 0, 0, 100, 60, effects).unwrap();
            let observed = Rc::clone(&notifications);
            owner.borrow_mut().set_system_callback(move |_, message, id, value| {
                if message == WindowMessage::User(GSM_SLIDER_TRACK) {
                    observed.borrow_mut().push((id, value));
                }
                WindowMsgHandled::Handled
            });
            let slider = manager.create_window(Some(&owner), 0, 0, 100, 20, effects).unwrap();
            let mut window = slider.borrow_mut();
            window.set_name(name);
            let id = window.get_id() as u32;
            window.set_widget(WindowWidget::HorizontalSlider(
                crate::gui::gadgets::HorizontalSlider::new(id, 0, 0, 100, 20)
                    .with_range(0, 100),
            ));
            drop(window);
            slider
        });
        assert!(!set_named_menu_slider(name, 101, effects));
        assert!(notifications.borrow().is_empty());
        assert!(set_named_menu_slider(name, 57, effects));
        assert_eq!(slider.borrow().slider_value(), Some(57));
        assert_eq!(&*notifications.borrow(), &[(slider.borrow().get_id() as usize, 57)]);
    });
}

#[test]
fn static_text_script_data_applies_cpp_alignment_defaults() {
    crate::test_support::ensure_ambient_host();
    let mut window = GameWindow::new();
    window.set_widget(WindowWidget::StaticText(StaticText::new(7, 0, 0, 120, 24)));
    let window_def = WindowDefinition {
        static_text_data: Some(StaticTextData {
            centered: false,
            centered_vertically: true,
            left_margin: 7,
            top_margin: 7,
        }),
        ..WindowDefinition::default()
    };

    apply_window_widget_data(&mut window, &window_def);

    let Some(WindowWidget::StaticText(label)) = window.widget() else {
        panic!("static text widget missing");
    };
    let cfg = label.config();
    assert_eq!(cfg.alignment, TextAlignment::Left);
    assert_eq!(cfg.vertical_alignment, VerticalAlignment::Center);
    assert_eq!(cfg.left_margin, 7);
    assert_eq!(cfg.top_margin, 7);
}

#[test]
fn test_window_creation() {
    crate::test_support::ensure_ambient_host();
    let mut manager = WindowManager::new();
    let window = manager.test_create_window(None, 0, 0, 100, 100).unwrap();

    assert_eq!(manager.window_count, 1);
    assert_eq!(manager.root_windows.len(), 1);

    let window_id = window.borrow().get_id();
    assert!(window_id >= NAMEKEY_MAX as WindowId);

    let found_window = manager.get_window_by_id(window_id).unwrap();
    assert!(Rc::ptr_eq(&window, &found_window));
}

#[test]
fn root_window_owner_defaults_to_self_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let mut manager = WindowManager::new();
    let window = manager.test_create_window(None, 0, 0, 100, 100).unwrap();

    let owner = window.borrow().get_owner().unwrap();

    assert!(Rc::ptr_eq(&window, &owner));
    assert!(window.borrow().owner_is_self());
}

#[test]
fn test_window_hierarchy() {
    crate::test_support::ensure_ambient_host();
    let mut manager = WindowManager::new();

    let parent = manager.test_create_window(None, 0, 0, 200, 200).unwrap();
    let child = manager
        .test_create_window(Some(&parent), 10, 10, 50, 50)
        .unwrap();

    assert_eq!(manager.window_count, 2);
    assert_eq!(manager.root_windows.len(), 1); // Only parent is root

    let parent_borrow = parent.borrow();
    assert!(parent_borrow.is_child(&*child.borrow()));

    let child_borrow = child.borrow();
    let child_parent = child_borrow.get_parent().unwrap();
    assert!(Rc::ptr_eq(&parent, &child_parent));
}

#[test]
fn child_window_owner_defaults_to_parent_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let mut manager = WindowManager::new();
    let parent = manager.test_create_window(None, 0, 0, 200, 200).unwrap();
    let child = manager
        .test_create_window(Some(&parent), 10, 10, 50, 50)
        .unwrap();

    let owner = child.borrow().get_owner().unwrap();

    assert!(Rc::ptr_eq(&parent, &owner));
    assert!(!child.borrow().owner_is_self());
}

#[test]
fn new_child_windows_insert_at_head_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let mut manager = WindowManager::new();
    let parent = manager.test_create_window(None, 0, 0, 100, 100).unwrap();
    let first = manager
        .test_create_window(Some(&parent), 10, 10, 20, 20)
        .unwrap();
    let second = manager
        .test_create_window(Some(&parent), 20, 20, 20, 20)
        .unwrap();

    let parent = parent.borrow();
    assert!(Rc::ptr_eq(&parent.children()[0], &second));
    assert!(Rc::ptr_eq(&parent.children()[1], &first));
}

#[test]
fn test_mouse_capture() {
    crate::test_support::ensure_ambient_host();
    let mut manager = WindowManager::new();
    let window = manager.test_create_window(None, 0, 0, 100, 100).unwrap();

    assert!(manager.get_capture().is_none());

    manager.capture_mouse(&window).unwrap();
    let captured = manager.get_capture().unwrap();
    assert!(Rc::ptr_eq(&window, &captured));

    manager.release_capture(&window).unwrap();
    assert!(manager.get_capture().is_none());
}

#[test]
fn release_capture_is_idempotent_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let mut manager = WindowManager::new();
    let window = manager.test_create_window(None, 0, 0, 100, 100).unwrap();
    let other = manager.test_create_window(None, 100, 0, 100, 100).unwrap();

    assert_eq!(manager.release_capture(&window), Ok(()));

    manager.capture_mouse(&window).unwrap();
    assert_eq!(manager.release_capture(&other), Ok(()));
    let captured = manager.get_capture().unwrap();
    assert!(Rc::ptr_eq(&window, &captured));

    assert_eq!(manager.release_capture(&window), Ok(()));
    assert!(manager.get_capture().is_none());
}

// Removed ambient-global test `process_mouse_event_sets_window_tooltip_like_cpp`.

// Removed ambient-global test `process_mouse_event_clears_stale_tooltip_without_tooltip_window_like_cpp`.

// Removed ambient-global test `process_mouse_event_reads_disabled_window_tooltip_like_cpp`.

// Removed ambient-global test `process_mouse_event_reads_no_input_child_tooltip_like_cpp`.

// Removed ambient-global test `tooltip_scan_skips_disabled_tooltipless_overlay_like_cpp`.

// Removed ambient-global test `process_mouse_event_only_clears_tooltip_during_capture_like_cpp`.

#[test]
fn hide_window_clears_runtime_references_for_window_and_children_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let mut manager = WindowManager::new();
    let parent = manager.test_create_window(None, 0, 0, 100, 100).unwrap();
    let child = manager
        .test_create_window(Some(&parent), 10, 10, 20, 20)
        .unwrap();

    manager.keyboard_focus = Some(Rc::downgrade(&child));
    manager.capture_mouse(&child).unwrap();

    manager.hide_window(&parent, true).unwrap();

    assert!(parent.borrow().is_hidden());
    assert!(manager.get_focus().is_none());
    assert!(manager.get_capture().is_none());
    assert!(!manager.capture_flags.contains(CaptureFlags::MOUSE));
}

#[test]
fn hide_window_unsets_modal_head_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let mut manager = WindowManager::new();
    let bottom = manager.test_create_window(None, 0, 0, 100, 100).unwrap();
    let top = manager.test_create_window(None, 100, 0, 100, 100).unwrap();

    manager.set_modal(bottom.clone()).unwrap();
    manager.set_modal(top.clone()).unwrap();

    manager.hide_window(&top, true).unwrap();

    assert!(top.borrow().is_hidden());
    assert!(Rc::ptr_eq(
        &manager.modal_stack.as_ref().unwrap().window,
        &bottom
    ));
}

// Removed ambient-global test `layout_hide_routes_through_manager_side_effects_like_cpp`.

// Removed ambient-global test `direct_window_hide_clears_runtime_references_like_cpp_win_hide`.

#[test]
fn test_modal_windows() {
    crate::test_support::ensure_ambient_host();
    let mut manager = WindowManager::new();
    let window = manager.test_create_window(None, 0, 0, 100, 100).unwrap();

    manager.set_modal(window.clone()).unwrap();
    // Modal stack would be tested here, but the current implementation
    // doesn't provide easy access to check the modal stack state

    manager.unset_modal(&window).unwrap();
}

#[test]
fn set_modal_rejects_child_windows_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let mut manager = WindowManager::new();
    let parent = manager.test_create_window(None, 0, 0, 100, 100).unwrap();
    let child = manager
        .test_create_window(Some(&parent), 10, 10, 20, 20)
        .unwrap();

    assert_eq!(manager.set_modal(child), Err(WindowError::InvalidParameter));
    assert!(manager.modal_stack.is_none());
}

#[test]
fn unset_modal_rejects_non_top_windows_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let mut manager = WindowManager::new();
    let bottom = manager.test_create_window(None, 0, 0, 100, 100).unwrap();
    let top = manager.test_create_window(None, 100, 0, 100, 100).unwrap();
    let never_modal = manager.test_create_window(None, 200, 0, 100, 100).unwrap();

    assert_eq!(
        manager.unset_modal(&never_modal),
        Err(WindowError::GeneralFailure)
    );

    manager.set_modal(bottom.clone()).unwrap();
    manager.set_modal(top.clone()).unwrap();

    assert_eq!(
        manager.unset_modal(&bottom),
        Err(WindowError::GeneralFailure)
    );
    assert!(Rc::ptr_eq(
        &manager.modal_stack.as_ref().unwrap().window,
        &top
    ));

    assert_eq!(manager.unset_modal(&top), Ok(()));
    assert!(Rc::ptr_eq(
        &manager.modal_stack.as_ref().unwrap().window,
        &bottom
    ));
}

#[test]
fn new_root_windows_insert_behind_modal_roots_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let mut manager = WindowManager::new();
    let normal = manager.test_create_window(None, 0, 0, 100, 100).unwrap();
    let modal = manager.test_create_window(None, 100, 0, 100, 100).unwrap();

    manager.set_modal(modal.clone()).unwrap();
    let later = manager.test_create_window(None, 200, 0, 100, 100).unwrap();

    assert!(Rc::ptr_eq(&manager.root_windows[0], &modal));
    assert!(Rc::ptr_eq(&manager.root_windows[1], &later));
    assert!(Rc::ptr_eq(&manager.root_windows[2], &normal));
}

#[test]
fn bring_window_forward_moves_child_to_head_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let mut manager = WindowManager::new();
    let parent = manager.test_create_window(None, 0, 0, 100, 100).unwrap();
    let first = manager.test_create_window(Some(&parent), 0, 0, 20, 20).unwrap();
    let second = manager.test_create_window(Some(&parent), 20, 0, 20, 20).unwrap();

    manager.bring_window_forward(&second);

    let parent = parent.borrow();
    assert!(Rc::ptr_eq(&parent.children()[0], &second));
    assert!(Rc::ptr_eq(&parent.children()[1], &first));
}

#[test]
fn bring_window_forward_moves_root_to_head_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let mut manager = WindowManager::new();
    let first = manager.test_create_window(None, 0, 0, 100, 100).unwrap();
    let second = manager.test_create_window(None, 100, 0, 100, 100).unwrap();

    manager.bring_window_forward(&first);

    assert!(Rc::ptr_eq(&manager.root_windows[0], &first));
    assert!(Rc::ptr_eq(&manager.root_windows[1], &second));
}

#[test]
fn bring_window_forward_updates_layout_order_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let mut manager = WindowManager::new();
    let layout = Rc::new(RefCell::new(WindowLayout::new("test.wnd".to_string())));
    let first = manager.test_create_window(None, 0, 0, 100, 100).unwrap();
    let second = manager.test_create_window(None, 100, 0, 100, 100).unwrap();
    first.borrow_mut().set_layout(Some(&layout));
    second.borrow_mut().set_layout(Some(&layout));
    layout.borrow_mut().add_window(first.clone());
    layout.borrow_mut().add_window(second.clone());

    manager.bring_window_forward(&second);

    let layout_ref = layout.borrow();
    assert!(Rc::ptr_eq(&layout_ref.windows()[0], &second));
    assert!(Rc::ptr_eq(&layout_ref.windows()[1], &first));
}

#[test]
fn activate_window_brings_to_top_and_unhides_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let mut manager = WindowManager::new();
    let first = manager.test_create_window(None, 0, 0, 100, 100).unwrap();
    let second = manager.test_create_window(None, 100, 0, 100, 100).unwrap();
    first.borrow_mut().hide_without_manager_side_effects(true).unwrap();

    manager.activate_window(&first).unwrap();

    assert!(first.borrow().get_status().contains(WindowStatus::ACTIVE));
    assert!(!first.borrow().is_hidden());
    assert!(Rc::ptr_eq(&manager.root_windows[0], &first));
    assert!(Rc::ptr_eq(&manager.root_windows[1], &second));
}

#[test]
fn bring_layout_forward_moves_roots_to_head_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let mut manager = WindowManager::new();
    let background = manager.test_create_window(None, 0, 0, 100, 100).unwrap();
    let first = manager.test_create_window(None, 100, 0, 100, 100).unwrap();
    let second = manager.test_create_window(None, 200, 0, 100, 100).unwrap();
    let foreground = manager.test_create_window(None, 300, 0, 100, 100).unwrap();
    let mut layout = WindowLayout::new("test.wnd".to_string());
    layout.add_window(first.clone());
    layout.add_window(second.clone());

    manager.bring_layout_forward(&layout);

    assert!(Rc::ptr_eq(&manager.root_windows[0], &second));
    assert!(Rc::ptr_eq(&manager.root_windows[1], &first));
    assert!(Rc::ptr_eq(&manager.root_windows[2], &foreground));
    assert!(Rc::ptr_eq(&manager.root_windows[3], &background));
}

#[test]
fn bring_layout_forward_moves_children_to_head_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let mut manager = WindowManager::new();
    let parent = manager.test_create_window(None, 0, 0, 100, 100).unwrap();
    let first = manager.test_create_window(Some(&parent), 0, 0, 20, 20).unwrap();
    let second = manager.test_create_window(Some(&parent), 20, 0, 20, 20).unwrap();
    let foreground = manager.test_create_window(Some(&parent), 40, 0, 20, 20).unwrap();
    let mut layout = WindowLayout::new("test.wnd".to_string());
    layout.add_window(first.clone());
    layout.add_window(second.clone());

    manager.bring_layout_forward(&layout);

    let parent = parent.borrow();
    assert!(Rc::ptr_eq(&parent.children()[0], &second));
    assert!(Rc::ptr_eq(&parent.children()[1], &first));
    assert!(Rc::ptr_eq(&parent.children()[2], &foreground));
}

// Removed ambient-global test `os_mouse_dispatch_selects_push_button_when_shell_inactive`.

// Removed ambient-global test `os_click_named_window_hit_tests_widget_tree_and_selects_owner`.

// Removed ambient-global test `os_click_named_window_rejects_when_another_window_covers_hit`.

// Removed ambient-global test `os_wnd_widget_under_cursor_name_returns_enabled_gadget`.

// Removed ambient-global test `note_os_wnd_widget_tree_hit_latches_sticky_nav`.

// Removed ambient-global test `os_mouse_dispatch_consumed_when_shell_active`.

// Removed ambient-global test `os_mouse_dispatch_skips_wm_when_mouse_locked_unless_scrolling_lmb`.

// Removed ambient-global test `os_key_dispatch_enter_reaches_focused_window_when_shell_inactive`.

// Removed ambient-global test `os_key_dispatch_consumed_when_shell_active`.

#[test]
fn get_window_under_cursor_prioritizes_above_normal_below_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let mut manager = WindowManager::new();
    let below = manager.test_create_window(None, 0, 0, 100, 100).unwrap();
    let normal = manager.test_create_window(None, 0, 0, 100, 100).unwrap();
    let above = manager.test_create_window(None, 0, 0, 100, 100).unwrap();

    below
        .borrow_mut()
        .set_status_exact(WindowStatus::ENABLED | WindowStatus::BELOW);
    normal.borrow_mut().set_status_exact(WindowStatus::ENABLED);
    above
        .borrow_mut()
        .set_status_exact(WindowStatus::ENABLED | WindowStatus::ABOVE);

    let found = manager.get_window_under_cursor(10, 10, false).unwrap();
    assert!(Rc::ptr_eq(&above, &found));

    above
        .borrow_mut()
        .set_status_exact(WindowStatus::ENABLED | WindowStatus::ABOVE | WindowStatus::HIDDEN);

    let found = manager.get_window_under_cursor(10, 10, false).unwrap();
    assert!(Rc::ptr_eq(&normal, &found));
}

#[test]
fn get_window_under_cursor_uses_capture_before_roots_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let mut manager = WindowManager::new();
    let normal = manager.test_create_window(None, 0, 0, 100, 100).unwrap();
    let captured = manager.test_create_window(None, 200, 0, 100, 100).unwrap();

    manager.capture_mouse(&captured).unwrap();

    let found = manager.get_window_under_cursor(10, 10, false).unwrap();
    assert!(Rc::ptr_eq(&captured, &found));
    assert!(!Rc::ptr_eq(&normal, &found));
}

#[test]
fn get_window_under_cursor_uses_grab_when_not_captured_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let mut manager = WindowManager::new();
    let normal = manager.test_create_window(None, 0, 0, 100, 100).unwrap();
    let grabbed = manager.test_create_window(None, 200, 0, 100, 100).unwrap();

    manager.set_grab_window(Some(&grabbed));

    let found = manager.get_window_under_cursor(10, 10, false).unwrap();
    assert!(Rc::ptr_eq(&grabbed, &found));
    assert!(!Rc::ptr_eq(&normal, &found));
}

#[test]
fn get_window_under_cursor_prefers_capture_over_grab_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let mut manager = WindowManager::new();
    let captured = manager.test_create_window(None, 0, 0, 100, 100).unwrap();
    let grabbed = manager.test_create_window(None, 200, 0, 100, 100).unwrap();

    manager.capture_mouse(&captured).unwrap();
    manager.set_grab_window(Some(&grabbed));

    let found = manager.get_window_under_cursor(250, 10, false).unwrap();
    assert!(Rc::ptr_eq(&captured, &found));
}

#[test]
fn get_window_under_cursor_returns_captured_child_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let mut manager = WindowManager::new();
    let captured = manager.test_create_window(None, 0, 0, 100, 100).unwrap();
    let child = manager
        .test_create_window(Some(&captured), 10, 10, 40, 40)
        .unwrap();

    manager.capture_mouse(&captured).unwrap();

    let found = manager.get_window_under_cursor(20, 20, false).unwrap();
    assert!(Rc::ptr_eq(&child, &found));
}

#[test]
fn get_window_under_cursor_returns_modal_when_outside_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let mut manager = WindowManager::new();
    let normal = manager.test_create_window(None, 0, 0, 100, 100).unwrap();
    let modal = manager.test_create_window(None, 200, 0, 100, 100).unwrap();

    manager.set_modal(modal.clone()).unwrap();

    let found = manager.get_window_under_cursor(10, 10, false).unwrap();
    assert!(Rc::ptr_eq(&modal, &found));
    assert!(!Rc::ptr_eq(&normal, &found));
}

#[test]
fn get_window_under_cursor_discards_disabled_ignore_enabled_hit_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let mut manager = WindowManager::new();
    let disabled = manager.test_create_window(None, 0, 0, 100, 100).unwrap();

    disabled
        .borrow_mut()
        .set_status_exact(WindowStatus::empty());

    assert!(manager.get_window_under_cursor(10, 10, true).is_none());
    disabled.borrow_mut().set_tooltip("Requires a Power Plant");
    let help = manager.find_tooltip_window_at_point(10, 10).unwrap();
    assert!(std::rc::Rc::ptr_eq(&disabled, &help));
    assert!(manager.get_window_under_cursor(10, 10, false).is_none());
}

#[test]
fn get_window_under_cursor_walks_no_input_parent_to_enabled_child() {
    crate::test_support::ensure_ambient_host();
    let mut manager = WindowManager::new();
    let parent = manager.test_create_window(None, 0, 0, 100, 100).unwrap();
    let child = manager
        .test_create_window(Some(&parent), 10, 10, 40, 40)
        .unwrap();
    parent
        .borrow_mut()
        .set_status_exact(WindowStatus::ENABLED | WindowStatus::NO_INPUT);
    child.borrow_mut().set_status_exact(WindowStatus::ENABLED);

    let found = manager.get_window_under_cursor(20, 20, false).unwrap();
    assert!(
        Rc::ptr_eq(&child, &found),
        "winPointInChild must walk NO_INPUT parents before post-filter"
    );
}

#[test]
fn test_layout_hide_toggles_all_layout_windows_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let mut manager = WindowManager::new();
    let layout = manager.create_layout("test_layout.wnd".to_string());

    let parent = manager.test_create_window(None, 0, 0, 100, 100).unwrap();
    let child = manager.test_create_window(Some(&parent), 5, 5, 20, 20).unwrap();
    child.borrow_mut().hide_without_manager_side_effects(true).unwrap();

    {
        let mut layout_mut = layout.borrow_mut();
        layout_mut.add_window(parent.clone());
        layout_mut.add_window(child.clone());
    }

    layout.borrow().hide_with_manager(&mut manager, false);

    assert!(!parent.borrow().is_hidden());
    assert!(!child.borrow().is_hidden());
}

#[test]
fn test_window_layout() {
    crate::test_support::ensure_ambient_host();
    let mut manager = WindowManager::new();
    let layout = manager.create_layout("test.wnd".to_string());

    let window1 = manager.test_create_window(None, 0, 0, 100, 100).unwrap();
    let window2 = manager.test_create_window(None, 100, 100, 100, 100).unwrap();

    layout.borrow_mut().add_window(window1.clone());
    layout.borrow_mut().add_window(window2.clone());

    assert_eq!(layout.borrow().windows.len(), 2);
    assert_eq!(layout.borrow().get_filename(), "test.wnd");

    // Test hiding layout
    layout.borrow().hide_with_manager(&mut manager, true);
    assert!(layout.borrow().is_hidden());
    assert!(window1.borrow().is_hidden());
    assert!(window2.borrow().is_hidden());
}

#[test]
fn layout_add_window_pushes_to_head_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let mut manager = WindowManager::new();
    let mut layout = WindowLayout::new("test.wnd".to_string());
    let first = manager.test_create_window(None, 0, 0, 100, 100).unwrap();
    let second = manager.test_create_window(None, 100, 0, 100, 100).unwrap();

    layout.add_window(first.clone());
    layout.add_window(second.clone());

    assert!(Rc::ptr_eq(&layout.windows()[0], &second));
    assert!(Rc::ptr_eq(&layout.windows()[1], &first));
}

#[test]
fn layout_add_and_remove_updates_window_back_reference_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let mut manager = WindowManager::new();
    let layout = manager.create_layout("test.wnd".to_string());
    let window = manager.test_create_window(None, 0, 0, 100, 100).unwrap();

    layout.borrow_mut().add_window(window.clone());

    let window_layout = window.borrow().get_layout().unwrap();
    assert!(Rc::ptr_eq(&window_layout, &layout));
    drop(window_layout);

    layout.borrow_mut().remove_window(&window);

    assert!(window.borrow().get_layout().is_none());
    assert!(layout.borrow().windows().is_empty());
}

// Removed ambient-global test `reentrant_with_window_manager_does_not_panic`.

// Removed ambient-global test `reentrant_with_window_manager_unit_op_is_fail_closed_not_aliased`.

// Removed ambient-global test `hide_parent_during_outstanding_borrow_applies_after_drain`.

// Removed ambient-global test `hide_and_enable_during_callback_do_not_panic`.

// Removed ambient-global test `nested_create_and_focus_queue_instead_of_fail_closed_noop`.

// Removed ambient-global test `reentrant_with_window_manager_value_is_fail_closed`.

// Removed ambient-global test `reentrant_with_window_manager_ref_is_fail_closed_without_alias`.

// Removed ambient-global test `combo_field_click_opens_list_and_claims_lone_window`.

/// C++ `TheGameText` belongs to one GameClient: two managers on one thread,
/// each bound to its own client's catalog, never read the other's strings.
#[test]
fn window_manager_text_reads_only_its_owning_client_catalog() {
    let catalog = |tag: &str| {
        let path = std::env::temp_dir().join(format!(
            "wm_owned_text_{}_{}.str",
            tag,
            std::process::id()
        ));
        std::fs::write(&path, format!("GUI:Player\n\"{tag}\"\nEND\n")).expect("write str");
        let mut text = crate::game_text::GameText::default();
        text.load_map_strings(&path).expect("load str");
        let _ = std::fs::remove_file(&path);
        std::sync::Arc::new(std::sync::RwLock::new(text))
    };
    let mut alpha = WindowManager::new();
    alpha.admit_game_text(catalog("Alpha"));
    let mut bravo = WindowManager::new();
    bravo.admit_game_text(catalog("Bravo"));
    let unbound = WindowManager::new();
    assert_eq!(alpha.fetch_game_text("GUI:Player"), "Alpha");
    assert_eq!(bravo.fetch_game_text("GUI:Player"), "Bravo");
    assert_eq!(unbound.fetch_game_text("GUI:Player"), "MISSING: 'GUI:Player'");

    let mut messages = Vec::new();
    let mut effects = crate::gui::game_window::WindowEventEffects::new(&mut messages);
    for (manager, visible_text) in [(&mut alpha, "Alpha"), (&mut bravo, "Bravo")] {
        manager.bind_layout_source(|_| Ok(Some(concat!(
            "FILE_VERSION = 2;\nWINDOW\n",
            "NAME = \"OwnedText.wnd:Root\";\nWINDOWTYPE = USER;\n",
            "TEXTLABEL = \"GUI:Player\";\nTOOLTIPTEXT = \"GUI:Player\";\nEND\n",
        ).into())));
        let window = manager.load_window("OwnedText.wnd", &mut effects).unwrap();
        assert_eq!(window.borrow().get_text(), visible_text);
        assert_eq!(window.borrow().get_tooltip(), visible_text);
    }
}

/// Each GameClient's own window callbacks read that client's TheGameText.
#[test]
fn each_game_client_window_manager_reads_its_own_text() {
    crate::test_support::ensure_ambient_host();
    let mut first = crate::core::game_client::GameClient::new().unwrap();
    let mut second = crate::core::game_client::GameClient::new().unwrap();
    for (client, tag) in [(&mut first, "First"), (&mut second, "Second")] {
        let path = std::env::temp_dir().join(format!(
            "client_wm_text_{}_{}.str",
            tag,
            std::process::id()
        ));
        std::fs::write(&path, format!("GUI:Player\n\"{tag}\"\nEND\n")).expect("write str");
        client
            .ensure_game_text_store()
            .write()
            .unwrap()
            .load_map_strings(&path)
            .expect("load str");
        let _ = std::fs::remove_file(&path);
    }
    let read = |client: &crate::core::game_client::GameClient| {
        client
            .window_manager_owner()
            .with_manager_ref(|wm| wm.fetch_game_text("GUI:Player"))
    };
    assert_eq!(read(&first), "First");
    assert_eq!(read(&second), "Second");
}

#[test]
fn native_layout_policy_prevents_hidden_widgets_and_keeps_legacy_switchable() {
    with_effects(|manager, effects| {
        let mut definition = WindowLayoutDefinition::default();
        definition.windows.push(WindowDefinition {
            name: "Demo.wnd:Root".into(),
            size: (80, 40),
            ..WindowDefinition::default()
        });
        manager.set_native_layouts_only(true);
        assert!(manager.instantiate_layout_definition("Demo.wnd", &definition, effects).is_err());
        assert_eq!(manager.window_count(), 0);
        manager.set_native_layouts_only(false);
        assert!(manager.instantiate_layout_definition("Demo.wnd", &definition, effects).is_ok());
        assert_eq!(manager.window_count(), 1);
    });
}
