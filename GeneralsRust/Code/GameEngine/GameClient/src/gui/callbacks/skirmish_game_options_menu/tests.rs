use super::*;
use crate::message_stream::GameMessageType;

#[test]
fn skirmish_parent_focus_does_not_hilite_user_window() {
    crate::test_support::ensure_ambient_host();
    use crate::gui::{WindowMsgPayload, WindowState, pop_payload, push_payload};
    let mut window = GameWindow::new();
    window.set_system_callback_with_message_sink(|window, msg, d1, d2, effects| {
        skirmish_game_options_menu_system(window, msg, d1, d2, effects)
    });
    let mut emitted = Vec::new();
    let mut effects = WindowEventEffects::new(&mut emitted);
    let token = push_payload(&mut effects, WindowMsgPayload::Bool(false));
    assert_eq!(
        window.send_system_message(WindowMessage::InputFocus, 1, token, &mut effects),
        WindowMsgHandled::Handled
    );
    assert_eq!(
        pop_payload(&mut effects, token),
        Some(WindowMsgPayload::Bool(true))
    );
    assert!(!window.instance_data().state.contains(WindowState::HILITED));
}

#[test]
fn esc_char_is_consumed_before_key_up_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let mut window = GameWindow::new();

    assert_eq!(
        crate::gui::game_window::WindowEventEffects::with_standalone(|effects| skirmish_game_options_menu_input(
            &mut window,
            WindowMessage::Char,
            KEY_ESC as WindowMsgData,
            0,
        effects)),
        WindowMsgHandled::Handled
    );
    assert_eq!(
        crate::gui::game_window::WindowEventEffects::with_standalone(|effects| skirmish_game_options_menu_input(
            &mut window,
            WindowMessage::Char,
            b'A' as WindowMsgData,
            0,
        effects)),
        WindowMsgHandled::Ignored
    );
}

#[test]
fn map_picker_opens_and_closes_after_root_callbacks_release_their_windows() {
    use crate::gui::window_manager::WindowManagerOwner;

    crate::test_support::ensure_ambient_host();
    let owner = WindowManagerOwner::new();
    let select = name_to_id("SkirmishGameOptionsMenu.wnd:ButtonSelectMap");
    let back = name_to_id("SkirmishMapSelectMenu.wnd:ButtonBack");
    let root = owner.with_manager(|manager| {
        manager.bind_layout_source(|path| {
            assert_eq!(path, "Window/Menus/SkirmishMapSelectMenu.wnd");
            Ok(Some(concat!(
                "FILE_VERSION = 2;\n",
                "LAYOUTINIT = SkirmishMapSelectMenuInit;\n",
                "WINDOW\n",
                "NAME = \"SkirmishMapSelectMenu.wnd:SkrimishMapSelectMenuParent\";\n",
                "WINDOWTYPE = USER;\n",
                "SYSTEMCALLBACK = SkirmishMapSelectMenuSystem;\n",
                "END\n",
            ).into()))
        });
        manager.test_create_window(None, 0, 0, 240, 100).unwrap()
    });
    with_state_on_owner(Some(&owner), |state| state.button_select_map_id = select);
    let mut messages = Vec::new();
    let mut effects = WindowEventEffects::new(&mut messages);
    effects.window_manager_owner = Some(&owner);

    {
        let mut window = root.borrow_mut();
        assert_eq!(
            skirmish_game_options_menu_system(
                &mut window,
                WindowMessage::GadgetSelected,
                select as WindowMsgData,
                0,
                &mut effects,
            ),
            WindowMsgHandled::Handled,
        );
        assert!(owner.with_manager_ref(|manager| manager.root_window_count() == 1));
    }
    owner.complete_event_callbacks(&mut effects);
    let picker = owner.with_manager_ref(|manager| {
        assert_eq!(manager.root_window_count(), 2);
        manager
            .find_window_by_name("SkirmishMapSelectMenu.wnd:SkrimishMapSelectMenuParent")
            .unwrap()
    });
    owner.with_manager(|manager| {
        effects.with_receiving_manager(manager, |effects| {
            assert_eq!(
                picker.borrow_mut().send_system_message(
                    WindowMessage::GadgetSelected,
                    back as WindowMsgData,
                    0,
                    effects,
                ),
                WindowMsgHandled::Handled,
            );
        });
    });
    owner.complete_event_callbacks(&mut effects);
    assert!(with_skirmish_map_select_layout(
        |layout| layout.is_none(),
        Some(&owner),
    ));
}

#[test]
fn os_wnd_skirmish_start_hits_button_start_then_start_skirmish_game() {
    crate::test_support::ensure_ambient_host();
    let owner = crate::gui::window_manager::WindowManagerOwner::new();
    use std::io::Write;
    let dir = tempfile::tempdir().expect("tmpdir");
    let map_path = dir.path().join("TestSkirmish.map");
    std::fs::File::create(&map_path)
        .expect("map")
        .write_all(b"map")
        .unwrap();
    set_skirmish_menu_selected_map_on(Some(&owner), map_path.to_string_lossy().as_ref());
    owner.with_manager(|manager| {
        let start = manager
            .test_create_window(None, 20, 20, 80, 30)
            .expect("ButtonStart");
        start
            .borrow_mut()
            .set_name("SkirmishGameOptionsMenu.wnd:ButtonStart");
        let _ = start.borrow_mut().hide_without_manager_side_effects(false);
    });
    // Same-owner effects: named OS click reads the receiving window owner.
    let mut messages = Vec::new();
    let mut ui = crate::core::subsystems::InGameUISubsystem::default();
    let mut ime = crate::gui::ime_manager::ImeManager::new();
    let mut menus = crate::gui::callbacks::menu_callbacks::MenuManager::new();
    let mut effects = WindowEventEffects::new(&mut messages);
    effects.window_manager_owner = Some(&owner);
    effects.ui = Some(&mut ui);
    effects.ime = Some(&mut ime);
    effects.menus = Some(
        menus.receiving_menus(crate::core::game_client::ClientInputAuthority::NativeHosted),
    );
    effects.menu_world = Some(
        crate::gui::campaign_launch_host_bridge::MenuWorldFacts::default(),
    );
    effects.logic_frame = Some(0);
    assert!(
        drive_os_wnd_skirmish_start_like_cpp(&mut effects),
        "OS WND click on ButtonStart must run startPressed/start_skirmish_game"
    );
    owner.complete_event_callbacks(&mut effects);
    let saw_new_game = effects
        .emitted_messages
        .iter()
        .any(|message| message.get_type() == &GameMessageType::NewGame);
    assert!(saw_new_game, "ButtonStart must emit NewGame");
    assert!(!WindowEventEffects::with_standalone(|effects| {
        crate::gui::dispatch_os_click_named_window(
            "SkirmishGameOptionsMenu.wnd:ButtonStartMissing",
            effects,
        )
    }));
}
