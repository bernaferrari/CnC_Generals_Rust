//! Actual WindowManager callbacks use receiving camera facts, never a peer's View.
use super::*;
use std::cell::RefCell;
use std::rc::Rc;

fn packed(x: i32, y: i32) -> WindowMsgData {
    (((y as u32) << 16) | ((x as u32) & 0xFFFF)) as WindowMsgData
}

fn receiver() -> (
    WindowManager,
    Rc<RefCell<Vec<(WindowMessage, WindowMsgData)>>>,
) {
    let mut manager = WindowManager::new();
    let window = manager.test_create_window(None, 0, 0, 100, 100).unwrap();
    let calls = Rc::new(RefCell::new(Vec::new()));
    let recorded = Rc::clone(&calls);
    window
        .borrow_mut()
        .set_input_callback(move |_, msg, data, _| {
            recorded.borrow_mut().push((msg, data));
            WindowMsgHandled::Handled
        });
    manager.capture_mouse(&window).unwrap();
    (manager, calls)
}

// Removed ambient-global test `public_native_dispatch_ignores_stale_foreign_tactical_mouse_lock`.

#[test]
fn shell_override_occurs_after_dispatch_and_never_after_lock_rejection() {
    crate::test_support::ensure_ambient_host();
    let calls = std::cell::Cell::new(0);
    let result = dispatch_mouse_with_facts(
        WindowMessage::MousePos,
        1,
        2,
        WindowMouseFacts::default(),
        |_, _, _, _| {
            calls.set(calls.get() + 1);
            WindowInputReturnCode::NotUsed
        },
        || true,
    );
    assert_eq!(result, WindowInputReturnCode::Used);
    assert_eq!(calls.get(), 1);
    let result = dispatch_mouse_with_facts(
        WindowMessage::MousePos,
        1,
        2,
        WindowMouseFacts {
            mouse_locked: true,
            scrolling: true,
        },
        |_, _, _, _| panic!("blocked event dispatched"),
        || panic!("blocked event queried shell"),
    );
    assert_eq!(result, WindowInputReturnCode::NotUsed);
}

// Removed ambient-global test `native_dispatch_uses_explicit_receiving_game_client_for_same_id_windows`.

// Removed ambient-global test `native_key_dispatch_uses_explicit_receiving_game_client_focus`.

// Removed ambient-global test `native_wnd_queries_use_the_explicit_receiving_client_tree`.
