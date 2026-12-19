use super::effects::ControlBarArrowTransition;
use super::fade::FadeTransition;
use super::text::{CountUpTransition, TextTypeTransition};
use super::*;
use crate::gui::window_manager::{CaptureFlags, TransitionWindowAccess};

fn with_access<R>(f: impl FnOnce(&mut TransitionWindowAccess<'_, '_>) -> R) -> R {
    let mut keyboard_focus = None;
    let mut modal_stack = None;
    let mut mouse_capture = None;
    let mut capture_flags = CaptureFlags::empty();
    let mut sounds = Vec::new();
    let mut access = TransitionWindowAccess::new(
        &[],
        &mut keyboard_focus,
        &mut modal_stack,
        &mut mouse_capture,
        &mut capture_flags,
        &mut sounds,
        None,
    );
    f(&mut access)
}

#[test]
fn transition_paint_respects_delegated_ancestors_and_leaves_unnamed_effects_alone() {
    crate::test_support::ensure_ambient_host();
    let root = Rc::new(RefCell::new(GameWindow::new()));
    root.borrow_mut().set_id(12);
    let button = Rc::new(RefCell::new(GameWindow::new()));
    button.borrow_mut().set_id(24);
    button.borrow_mut().set_parent(Some(&root));
    let mut fade = TransitionWindow::new();
    assert!(!fade.in_delegated_tree(&[12]));
    fade.win = Some(Rc::downgrade(&button));
    assert!(fade.in_delegated_tree(&[12]));
    assert!(fade.in_delegated_tree(&[24]));
    assert!(!fade.in_delegated_tree(&[36]));
    assert!(!fade.in_delegated_tree(&[]));
    root.borrow_mut().set_radar_draw_callback();
    assert!(!fade.in_delegated_tree(&[12]));
    assert!(fade.in_delegated_tree(&[12, 24]));
    fade.win = Some(Rc::downgrade(&root));
    assert!(fade.in_delegated_tree(&[12]));
}

#[test]
fn retired_shell_fade_releases_the_pending_group_but_unnamed_effects_still_step() {
    crate::test_support::ensure_ambient_host();
    let mut handler = GameWindowTransitionsHandler::new();
    let target = Rc::new(RefCell::new(GameWindow::new()));
    let mut fade = TransitionWindow::new();
    fade.win_name = "Menu.wnd:Parent".into();
    fade.win = Some(Rc::downgrade(&target));
    fade.transition = Some(Box::new(FadeTransition::new()));
    let mut outgoing = TransitionGroup::new();
    outgoing.add_window(fade);
    outgoing.direction_multiplier = -1;
    outgoing.current_frame = 3;
    let mut incoming = TransitionGroup::new();
    let mut arrow = TransitionWindow::new();
    arrow.transition = Some(Box::new(ControlBarArrowTransition::new()));
    incoming.add_window(arrow);
    handler.groups = vec![outgoing, incoming];
    handler.current_group = Some(0);
    handler.pending_group = Some(1);
    with_access(|access| {
        handler.update(access);
        assert_eq!(handler.current_group, Some(0));
        drop(target);
        handler.update(access);
        assert_eq!(handler.current_group, Some(1));
        handler.update(access);
        assert_eq!(handler.groups[1].current_frame, 1);
        assert!(!handler.is_finished());
    });
}

#[test]
fn fade_transition_finishes_on_last_forward_frame() {
    crate::test_support::ensure_ambient_host();
    let win = Rc::new(RefCell::new(GameWindow::new()));
    let mut transition = FadeTransition::new();
    with_access(|access| {
        transition.init(Some(win.clone()), (800, 600), access);
        transition.update(9, access);
        assert!(transition.is_finished());
    });
}

#[test]
fn fade_transition_is_not_finished_before_last_forward_frame() {
    crate::test_support::ensure_ambient_host();
    let win = Rc::new(RefCell::new(GameWindow::new()));
    let mut transition = FadeTransition::new();
    with_access(|access| {
        transition.init(Some(win.clone()), (800, 600), access);
        transition.update(8, access);
        assert!(!transition.is_finished());
    });
}

#[test]
fn fade_transition_reverse_finishes_on_zero_frame_only() {
    crate::test_support::ensure_ambient_host();
    let win = Rc::new(RefCell::new(GameWindow::new()));
    let mut transition = FadeTransition::new();
    with_access(|access| {
        transition.init(Some(win.clone()), (800, 600), access);
        transition.reverse(access);
        transition.update(9, access);
        assert!(!transition.is_finished());
        transition.update(0, access);
        assert!(transition.is_finished());
    });
}

#[test]
fn text_type_transition_keeps_window_text_on_init() {
    crate::test_support::ensure_ambient_host();
    let win = Rc::new(RefCell::new(GameWindow::new()));
    win.borrow_mut().set_text("  GUI:Back ").unwrap();
    let mut transition = TextTypeTransition::new();
    with_access(|access| {
        transition.init(Some(win), (800, 600), access);
    });
    assert_eq!(
        String::from_utf16_lossy(&transition.full_text_utf16),
        "  GUI:Back "
    );
}

#[test]
fn text_type_transition_advances_one_utf16_code_unit_per_frame() {
    // hq-e2s7dm — C++ UnicodeString::getCharAt indexes wchar_t units.
    crate::test_support::ensure_ambient_host();
    let win = Rc::new(RefCell::new(GameWindow::new()));
    // U+1F600 grin encodes as two UTF-16 units (surrogate pair).
    let grin = char::from_u32(0x1F600).unwrap();
    win.borrow_mut().set_text(&format!("A{grin}B")).unwrap();
    let mut transition = TextTypeTransition::new();
    with_access(|access| {
        transition.init(Some(win.clone()), (800, 600), access);
        assert_eq!(transition.full_text_utf16.len(), 4);
        assert_eq!(transition.frame_length, 4);
        transition.update(1, access);
        assert_eq!(transition.partial_text_utf16, [b'A' as u16]);
        transition.update(2, access);
        assert_eq!(transition.partial_text_utf16.len(), 2);
        assert!(
            (0xD800..=0xDBFF).contains(&transition.partial_text_utf16[1]),
            "second frame must admit the high surrogate alone"
        );
        let replacement = char::from_u32(0xFFFD).unwrap();
        assert_eq!(transition.partial_display_text(), format!("A{replacement}"));
        transition.update(3, access);
        assert_eq!(transition.partial_text_utf16.len(), 3);
        assert_eq!(transition.partial_display_text(), format!("A{grin}"));
        // C++ only concats while frame < m_frameLength; at frameLength the
        // real window is shown with the full string (last unit is not typed
        // into m_partialText).
        transition.update(4, access);
        assert_eq!(transition.partial_text_utf16.len(), 3);
    });
}

#[test]
fn count_up_leaves_unused_score_cells_hidden() {
    crate::test_support::ensure_ambient_host();
    let win = Rc::new(RefCell::new(GameWindow::new()));
    let mut transition = CountUpTransition::new();
    with_access(|access| {
        access.hide_window(&win, true);
        transition.init(Some(win.clone()), (800, 600), access);
        transition.update(0, access);
        assert!(transition.is_finished());
        assert!(win.borrow().is_hidden());
    });
}

#[test]
fn zero_duration_scores_reveal_their_value_on_the_delayed_frame() {
    crate::test_support::ensure_ambient_host();
    for value in ["0", "30", "99"] {
        let win = Rc::new(RefCell::new(GameWindow::new()));
        win.borrow_mut().set_text(value).unwrap();
        let mut transition = CountUpTransition::new();
        with_access(|access| {
            transition.init(Some(win.clone()), (800, 600), access);
            assert!(win.borrow().is_hidden());
            transition.update(0, access);
            assert!(transition.is_finished());
            assert!(!win.borrow().is_hidden());
            assert_eq!(win.borrow().get_text(), value);
        });
    }
}

#[test]
fn count_up_transition_keeps_numeric_text_after_localization() {
    crate::test_support::ensure_ambient_host();
    let win = Rc::new(RefCell::new(GameWindow::new()));
    win.borrow_mut().set_text("1234").unwrap();
    let mut transition = CountUpTransition::new();
    with_access(|access| {
        transition.init(Some(win), (800, 600), access);
    });
    assert_eq!(transition.full_text, "1234");
    assert_eq!(transition.int_value, 1234);
}
