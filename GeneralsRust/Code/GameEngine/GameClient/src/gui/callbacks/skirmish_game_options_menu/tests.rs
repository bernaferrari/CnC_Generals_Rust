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
fn physical_start_dispatch_launches_only_receiving_owner() {
    use crate::gui::gadgets::PushButton;
    use crate::gui::window_manager::{
        dispatch_os_mouse_to_window_manager_for_owner, WindowManagerOwner, WindowMouseFacts,
    };
    use crate::gui::window_script::WindowDefinition;
    use std::io::Write;

    crate::test_support::ensure_ambient_host();
    let dir = tempfile::tempdir().unwrap();
    let map_path = dir.path().join("physical_start.map");
    std::fs::File::create(&map_path).unwrap().write_all(b"map").unwrap();
    let map = map_path.to_string_lossy().into_owned();
    let first = WindowManagerOwner::new();
    let peer = WindowManagerOwner::new();
    let button_id = name_to_id("SkirmishGameOptionsMenu.wnd:ButtonStart");
    let first_selections = Rc::new(std::cell::Cell::new(0));
    let peer_selections = Rc::new(std::cell::Cell::new(0));
    for (owner, selections) in [(&first, &first_selections), (&peer, &peer_selections)] {
        let selections = Rc::clone(selections);
        owner.with_manager(|manager| {
            let parent = manager.test_create_window(None, 0, 0, 200, 100).unwrap();
            parent.borrow_mut().set_system_callback_with_message_sink(
                move |window, msg, data1, data2, effects| {
                    if msg == WindowMessage::GadgetSelected && data1 as i32 == button_id {
                        selections.set(selections.get() + 1);
                    }
                    skirmish_game_options_menu_system(window, msg, data1, data2, effects)
                },
            );
            let button = manager
                .test_create_window_with_id(Some(&parent), 10, 10, 80, 30, button_id)
                .unwrap();
            button.borrow_mut().set_widget(crate::gui::WindowWidget::PushButton(
                PushButton::new(button_id as u32, 0, 0, 80, 30),
            ));
            manager.bind_window_callbacks(
                &mut button.borrow_mut(),
                &WindowDefinition {
                    input_callback: "GadgetPushButtonInput".into(),
                    ..Default::default()
                },
            );
        });
        with_state_on_owner(Some(owner), |state| {
            state.button_start_id = button_id;
            state.slider_game_speed_id = name_to_id("SkirmishGameOptionsMenu.wnd:SliderGameSpeed");
            state.selected_map = Some(map.clone());
        });
    }
    with_state_on_owner(Some(&peer), |state| {
        state.selected_map = Some("Maps/Peer/Peer.map".into());
    });
    let mut messages = Vec::new();
    let mut effects = WindowEventEffects::new(&mut messages);
    effects.window_manager_owner = Some(&first);
    effects.menu_world = Some(Default::default());
    for msg in [WindowMessage::LeftDown, WindowMessage::LeftUp] {
        assert_eq!(
            dispatch_os_mouse_to_window_manager_for_owner(
                &first, msg, 15, 15, WindowMouseFacts::default(), &mut effects,
            ),
            crate::gui::game_window::WindowInputReturnCode::Used,
        );
    }
    assert_eq!(first_selections.get(), 1);
    assert_eq!(peer_selections.get(), 0);
    assert_eq!(
        effects.emitted_messages.iter()
            .filter(|message| message.get_type() == &GameMessageType::NewGame)
            .count(),
        1,
    );
    let launch = effects.emitted_messages.iter()
        .find_map(|message| message.skirmish_launch())
        .expect("physical start must carry its receiving lobby");
    assert_eq!(launch.map, map);
    with_state_on_owner(Some(&first), |state| assert!(state.button_pushed));
    with_state_on_owner(Some(&peer), |state| {
        assert!(!state.button_pushed);
        assert_eq!(state.selected_map.as_deref(), Some("Maps/Peer/Peer.map"));
    });
    assert!(!skirmish_button_pushed(&peer));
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
