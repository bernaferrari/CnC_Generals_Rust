use super::*;
use crate::gui::callbacks::menu_callbacks::MenuManager;

#[test]
fn close_while_button_is_lent_to_the_communicator_parent() {
    crate::test_support::ensure_ambient_host();
    let mut menus = MenuManager::new();
    let mut manager = WindowManager::new();
    let root = manager.test_create_window_with_id(None, 0, 0, 200, 100, 1).unwrap();
    let close = manager.test_create_window_with_id(Some(&root), 110, 60, 80, 30, 2).unwrap();
    let mut messages = Vec::new();
    let mut effects = WindowEventEffects::new(&mut messages);
    effects.menus = Some(menus.receiving_menus(ClientInputAuthority::NativeHosted));
    effects.with_diplomacy(|owner| {
        owner.ui.window = Some(root.clone());
        owner.active = true;
    });
    manager.enable_window_with_selected(&root, true, None).unwrap();
    effects.with_lent_window(&mut close.borrow_mut(), |effects| {
        hide_selected(true, &mut manager, effects, Some(&mut root.borrow_mut())).unwrap();
    });
    assert!(root.borrow().is_hidden());
    assert!(!root.borrow().is_enabled());
    assert!(!close.borrow().is_enabled());
}

#[test]
fn same_ids_retire_only_the_receiving_layout_and_keep_briefing() {
    crate::test_support::ensure_ambient_host();
    let mut first = MenuManager::new();
    let mut peer = MenuManager::new();
    let mut first_manager = WindowManager::new();
    let mut peer_manager = WindowManager::new();
    let mut a_messages = Vec::new();
    let mut b_messages = Vec::new();
    let mut a = WindowEventEffects::new(&mut a_messages);
    let mut b = WindowEventEffects::new(&mut b_messages);
    a.menus = Some(first.receiving_menus(ClientInputAuthority::NativeHosted));
    b.menus = Some(peer.receiving_menus(ClientInputAuthority::NativeHosted));
    let id = NameKeyGenerator::name_to_key("Diplomacy.wnd:Root") as i32;
    let first_window = first_manager
        .test_create_window_with_id(None, 0, 0, 100, 100, id)
        .unwrap();
    let peer_window = peer_manager
        .test_create_window_with_id(None, 0, 0, 100, 100, id)
        .unwrap();
    for (effects, window, label) in [
        (&mut a, &first_window, "SCRIPT:First"),
        (&mut b, &peer_window, "SCRIPT:Peer"),
    ] {
        let layout = Rc::new(RefCell::new(WindowLayout::new("Diplomacy.wnd".into())));
        layout.borrow_mut().set_self_handle(&layout);
        layout.borrow_mut().add_window(window.clone());
        effects.with_diplomacy(|owner| {
            owner.ui.layout = Some(layout);
            owner.ui.window = Some(window.clone());
            owner.briefing_list.push(label.into());
            owner.active = true;
        });
    }
    a.manager = Some(&mut first_manager);
    b.manager = Some(&mut peer_manager);
    assert!(canonical(&first_window.borrow(), &mut a));
    assert!(!canonical(&peer_window.borrow(), &mut a));
    b.with_manager(|manager, effects| reset_diplomacy(manager, effects))
        .unwrap();
    assert!(!canonical(&peer_window.borrow(), &mut b));
    a.with_diplomacy(|owner| {
        assert!(is_diplomacy_active(owner));
        assert_eq!(get_briefing_text_list(owner), vec!["SCRIPT:First"]);
    });
    b.with_diplomacy(|owner| {
        assert!(!is_diplomacy_active(owner));
        assert_eq!(get_briefing_text_list(owner), vec!["SCRIPT:Peer"]);
    });
    a.with_manager(|manager, effects| hide_diplomacy(true, manager, effects))
        .unwrap();
    assert!(first_window.borrow().is_hidden());
    assert!(!first_window.borrow().is_enabled());
    assert_eq!(
        diplomacy_input_receiving(
            &mut first_window.borrow_mut(),
            WindowMessage::Char,
            b'A' as WindowMsgData,
            0,
            &mut a
        ),
        WindowMsgHandled::Handled
    );
    assert_eq!(
        diplomacy_input_receiving(
            &mut peer_window.borrow_mut(),
            WindowMessage::Char,
            KEY_ESC,
            0,
            &mut a
        ),
        WindowMsgHandled::Ignored
    );
}
#[test]
fn escape_ownership_follows_the_visible_window_during_dismissal() {
    crate::test_support::ensure_ambient_host();
    let mut manager = WindowManager::new();
    let id = NameKeyGenerator::name_to_key("Diplomacy.wnd:Parent") as i32;
    let window = manager.test_create_window_with_id(None, 0, 0, 100, 100, id).unwrap();
    let mut owner = DiplomacyCallbacks::new();
    owner.ui.window = Some(window.clone());
    // A close request has cleared the flag but the slide is still visible.
    owner.active = false;
    assert!(owner.is_active());
    manager.hide_window_with_selected(&window, true, None).unwrap();
    assert!(!owner.is_active());
    // The same root can be shown again after an immediate hide.
    manager.hide_window_with_selected(&window, false, None).unwrap();
    assert!(owner.is_active());
}

#[test]
fn native_missing_facts_does_not_discover_an_unrelated_core_world() {
    crate::test_support::ensure_ambient_host();
    let mut menus = MenuManager::new();
    let mut messages = Vec::new();
    let mut effects = WindowEventEffects::new(&mut messages);
    effects.menus = Some(menus.receiving_menus(ClientInputAuthority::NativeHosted));
    assert!(world(&mut effects).is_err());
}

#[test]
fn skirmish_roster_compacts_slots_and_hides_unused_and_local_mute_controls() {
    crate::test_support::ensure_ambient_host();
    let mut menus = MenuManager::new();
    let mut manager = WindowManager::new();
    let mut messages = Vec::new();
    let mut effects = WindowEventEffects::new(&mut messages);
    effects.menus = Some(menus.receiving_menus(ClientInputAuthority::NativeHosted));
    let mut fields = HashMap::new();
    for field in ["StaticTextPlayer", "StaticTextTeam", "StaticTextStatus", "ButtonMute", "ButtonUnMute"] {
        for row in 0..3 {
            let name = format!("{field}{row}");
            let key = NameKeyGenerator::name_to_key(&format!("Diplomacy.wnd:{name}"));
            let window = manager.test_create_window_with_id(None, 0, 0, 100, 20, key as i32).unwrap();
            fields.insert(name, window);
        }
    }
    effects.with_diplomacy(|owner| {
        owner.local_player_id = 2;
        owner.players.insert(2, PlayerInfo {
            name: "Player".into(), color: 0xffedde00, status: PlayerStatus::Active,
            ..Default::default()
        });
        owner.players.insert(6, PlayerInfo {
            name: "Medium Army".into(), is_human: false, status: PlayerStatus::Defeated,
            ..Default::default()
        });
    });
    populate(&mut manager, &mut effects, None, false).unwrap();
    assert_eq!(fields["StaticTextPlayer0"].borrow().get_text(), "Player");
    assert_eq!(fields["StaticTextPlayer0"].borrow().get_enabled_text_color(), 0xffedde00);
    assert_eq!(fields["StaticTextTeam0"].borrow().get_text(), "None");
    assert_eq!(fields["StaticTextTeam1"].borrow().get_text(), "CPU");
    assert_eq!(fields["StaticTextStatus1"].borrow().get_text(), "Defeated");
    for (name, window) in &fields {
        assert_eq!(window.borrow().is_hidden(), name.starts_with("Button") || name.ends_with('2'), "{name}");
    }
    effects.with_diplomacy(|owner| { owner.players.remove(&2); });
    populate(&mut manager, &mut effects, None, false).unwrap();
    assert_eq!(fields["StaticTextPlayer0"].borrow().get_text(), "Medium Army");
    assert!(fields["StaticTextPlayer1"].borrow().is_hidden());
}
