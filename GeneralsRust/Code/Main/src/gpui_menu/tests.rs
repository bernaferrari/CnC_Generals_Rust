use super::*;

#[test]
fn save_map_labels_prefer_mission_titles_and_preserve_custom_maps() {
    let path = r"Maps\MD_USA01\MD_USA01.map";
    assert_eq!(save_map_label_with_text(path, |key| {
        assert_eq!(key, "MAP:MD_USA01Title");
        "Baikonur Cosmodrome \n 'Operation Global Security'".into()
    }), "Operation Global Security");
    assert_eq!(save_map_label("maps/md_chi05/md_chi05.map"), "China · Mission 5");
    assert_eq!(save_map_label_with_text("MD_GLA03", |key| match key {
        "CAMPAIGN:GLA" => "GLA local".into(),
        _ => "MISSING: 'MAP:MD_GLA03Title'".into(),
    }), "GLA local · Mission 3");
    assert_eq!(save_map_label("MD_USA01_custom.map"), "MD_USA01_custom");
    assert_eq!(save_map_label("MD_USA09.map"), "MD_USA09");
    assert_eq!(save_map_label("Maps/alpine assault.map"), "Alpine Assault");
}

#[test]
fn campaign_aliases_use_receiving_strings_and_keep_embedded_apostrophes() {
    for (map, key, title) in [
        ("MD_CHI05", "MAP:MD-CHI05_LOCALE", "The Dragon's Destiny"),
        ("MD_USA05", "MAP:MD_USA06Open", "Operation: Eagle's Strike"),
        ("MD_GLA03", "MDGLA03:Title-01", "On the Waterfront"),
    ] {
        assert_eq!(save_map_label_with_text(map, |lookup| {
            if lookup == key { format!("Location \n  '{title}' ") } else { lookup.to_owned() }
        }), title);
        assert_eq!(save_map_label_with_text(map, |lookup| {
            assert_eq!(lookup, format!("MAP:{map}Title"));
            "Local mission title".into()
        }), "Local mission title");
    }
    assert_eq!(save_map_label("MD_GLA01"), "GLA · Mission 1");
}

#[test]
fn replay_mismatch_is_selectable_and_cannot_rename_a_save() {
    let select = MenuAction::Select { name: "ReplayMenu.wnd:ListboxReplayFiles".into(), index: 2 };
    let row = MenuControl::ReplayRow {
        action: select.clone(), text: "Match · two".into(), detail: "Lone Eagle · 1.04".into(),
        mismatch: true, enabled: true, selected: Some(true),
    };
    assert!(row.permits(&select));
    assert!(!row.permits(&MenuAction::RenameSave { index: 2, value: "Test".into() }));
    let wire = serde_json::to_vec(&row).unwrap();
    assert_eq!(serde_json::from_slice::<MenuControl>(&wire).unwrap(), row);
}

fn empty_screen(layout: &str) -> MenuScreen {
    MenuScreen {
        layout: layout.to_owned(),
        controls: Vec::new(),
        shell_backdrop: None,
        shell_logo: None,
        campaign_emblems: BTreeMap::new(),
        frame_art: None,
        button_art: None,
        elapsed_seconds: None,
        save_mode: None,
        continue_save: None,
        current_save: None,
        save_error: None,
        capacity_warning: None,
        options: None,
    }
}

#[test]
fn classifies_modal_loading_shell_and_skirmish_screens() {
    for alert in ["quitmessagebox.wnd", "messagebox.wnd"] {
        let screen = empty_screen(alert);
        assert!(screen.is_alert_dialog(), "{alert} should be alert dialog");
        assert!(!screen.is_pause_menu());
        assert!(!screen.is_loading_screen());
    }

    for pause in ["quitmenu.wnd", "quitnosave.wnd"] {
        let screen = empty_screen(pause);
        assert!(screen.is_pause_menu(), "{pause} should be pause menu");
        assert!(!screen.is_alert_dialog());
    }

    for popup_browser in ["popupsaveload.wnd", "popupreplay.wnd"] {
        let screen = empty_screen(popup_browser);
        assert!(!screen.is_alert_dialog());
        assert!(!screen.is_pause_menu());
    }

    for loading in [
        "challengeloadscreen.wnd",
        "multiplayerloadscreen.wnd",
        "shellgameloadscreen.wnd",
        "singleplayerloadscreen.wnd",
    ] {
        let screen = empty_screen(loading);
        assert!(screen.is_loading_screen(), "{loading} should be loading");
        assert!(!screen.is_alert_dialog());
    }

    assert!(empty_screen("mainmenu.wnd").uses_shell_scene());
    assert!(empty_screen("singleplayermenu.wnd").uses_shell_scene());
    assert!(empty_screen("difficultyselect.wnd").uses_shell_scene());
    assert!(empty_screen("skirmishgameoptionsmenu.wnd").uses_skirmish_layout());
    assert!(empty_screen("skirmishmapselectmenu.wnd").uses_skirmish_layout());
}

#[test]
fn alert_tab_order_matches_the_visible_footer_without_changing_callbacks() {
    for prefix in ["MessageBox.wnd", "QuitMessageBox.wnd"] {
        let mut screen = empty_screen(&prefix.to_lowercase());
        let press = |label: &str| MenuAction::Press(format!("{prefix}:Button{label}"));
        let button = |label: &str| MenuControl::Action {
            action: press(label), alternate: None, text: label.into(),
            enabled: true, selected: None, checkbox: false,
        };
        screen.controls = vec![button("Yes"), MenuControl::Label("Confirm?".into()), button("No")];
        let order = |classic| screen.alert_rows(classic).into_iter().flatten()
            .map(|row| match row {
                MenuRow::Control(MenuControl::Action { text, .. } | MenuControl::Label(text)) => text.as_str(),
                _ => panic!("unexpected row"),
            }).collect::<Vec<_>>();
        assert_eq!(order(false), ["Confirm?", "No", "Yes"]);
        assert_eq!(order(true), ["Confirm?", "Yes", "No"]);
        assert_eq!(screen.escape_action(), Some(press("No")));
    }
}

#[test]
fn mission_notice_can_only_dismiss_through_its_visible_ok_button() {
    let mut screen = empty_screen("ingamepopupmessage.wnd");
    assert!(screen.is_alert_dialog());
    let action = MenuAction::Press("InGamePopupMessage.wnd:ButtonOk".into());
    for enabled in [false, true] {
        screen.controls = vec![MenuControl::Action {
            action: action.clone(), alternate: None, text: "OK".into(),
            enabled, selected: None, checkbox: false,
        }];
        assert_eq!(screen.escape_action(), enabled.then(|| action.clone()));
    }
}

#[test]
fn roster_arrows_follow_responsive_columns_without_activating_cards() {
    for (width, cols) in [(560., 1), (740., 2), (1024., 3)] {
        assert_eq!(usize::from(roster_columns(width)), cols);
        let go = |key, start| roster_target(key, start, cols, 9, |i| i != cols);
        assert_eq!(go("down", None), Some(0));
        assert_eq!(go("down", Some(0)), Some(2 * cols));
        assert_eq!(go("up", Some(2 * cols)), Some(0));
        assert_eq!(go("left", Some(2 * cols)), None);
        assert_eq!(go("right", Some(cols - 1)), None);
        assert_eq!(go("end", None), Some(8));
        assert_eq!(go("enter", Some(0)), None);
    }
}

#[test]
fn root_enter_dismisses_notices_but_never_confirms_a_choice() {
    let mut screen = empty_screen("messagebox.wnd");
    let button = |label: &str| MenuControl::Action {
        action: MenuAction::Press(format!("MessageBox.wnd:Button{label}")),
        alternate: None, text: label.into(), enabled: true, selected: None, checkbox: false,
    };
    screen.controls = vec![button("Ok")];
    assert_eq!(screen.enter_action(), screen.escape_action());
    screen.controls.push(button("Cancel"));
    assert_eq!(screen.enter_action(), None);
    screen.controls = vec![button("Yes"), button("No")];
    assert_eq!(screen.enter_action(), None);
    screen.controls = vec![button("Ok"), MenuControl::ReplayFile {
        filename: "Replay.rep".into(), destructive: true,
    }];
    assert_eq!(screen.enter_action(), None);
}

#[test]
fn challenge_roster_dispatches_only_visible_enabled_personas() {
    let card = |i, enabled| ChallengeCard {
        name: format!("ChallengeMenu.wnd:GeneralPosition{i}"),
        enabled,
        selected: false,
        title: String::new(),
        strategy: String::new(),
        rank: String::new(),
        branch: String::new(),
        image: None,
        portraits: Vec::new(),
    };
    let control = MenuControl::ChallengeRoster(vec![card(1, false), card(7, true)]);
    assert!(control.permits(&MenuAction::Press(card(7, true).name)));
    assert!(!control.permits(&MenuAction::Press(card(1, true).name)));
    assert!(!control.permits(&MenuAction::Press(card(6, true).name)));
    assert!(!control.permits(&MenuAction::RightPress(card(7, true).name)));
    for entering in [true, false] {
        let hover = |slot| MenuAction::ChallengeHover { name: card(slot, true).name, entering };
        assert!(control.permits(&hover(7)));
        assert!(!control.permits(&hover(1)));
        assert!(!control.permits(&hover(6)));
    }
}

#[test]
fn pause_clock_and_file_dialog_cancel() {
    assert_eq!(match_clock(0), "00:00");
    assert_eq!(match_clock(3599), "59:59");
    assert_eq!(match_clock(3601), "1:00:01");
    let mut screen = empty_screen("popupsaveload.wnd");
    let action = MenuAction::Press("PopupSaveLoad.wnd:ButtonDeleteCancel".into());
    screen.controls.push(MenuControl::Action {
        action: action.clone(), alternate: None, text: "Cancel".into(),
        enabled: true, selected: None, checkbox: false,
    });
    assert_eq!(screen.escape_action(), Some(action));
}

#[test]
fn skirmish_speed_labels_keep_original_tick_values() {
    for (rate, label) in [
        (15, "Slow (0.5×)"), (25, "0.83×"), (30, "Normal (1×)"),
        (45, "Fast (1.5×)"), (60, "Very Fast (2×)"), (61, "Unlimited"),
    ] {
        assert_eq!(game_speed_label(rate), label);
    }
}

#[test]
fn slider_permits_only_in_range_enabled_values() {
    let slider = MenuControl::Slider(MenuSlider {
        name: "OptionsMenu.wnd:SliderMusicVolume".to_owned(),
        text: "Music Volume".to_owned(),
        enabled: true,
        min: 0,
        max: 100,
        value: 50,
    });
    assert!(slider.permits(&MenuAction::SetSlider {
        name: "OptionsMenu.wnd:SliderMusicVolume".to_owned(),
        value: 0,
    }));
    assert!(slider.permits(&MenuAction::SetSlider {
        name: "OptionsMenu.wnd:SliderMusicVolume".to_owned(),
        value: 100,
    }));
    assert!(!slider.permits(&MenuAction::SetSlider {
        name: "OptionsMenu.wnd:SliderMusicVolume".to_owned(),
        value: 101,
    }));
    assert!(!slider.permits(&MenuAction::SetSlider {
        name: "OptionsMenu.wnd:SliderSFXVolume".to_owned(),
        value: 50,
    }));
}
