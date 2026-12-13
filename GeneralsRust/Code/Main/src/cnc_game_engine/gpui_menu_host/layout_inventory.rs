//! Retail WND inventory. This checks routing and authored gadget shapes.
//! Visibility, dynamic creation, animation and event dispatch need live checks.
use super::{GameState, projects_layout};
use game_client::gui::window_script::{WindowDefinition, parse_window_script};

const SHELL: &str = "MainMenu SinglePlayerMenu DifficultySelect ReplayMenu ChallengeMenu CreditsMenu SkirmishGameOptionsMenu SaveLoad MapSelectMenu SkirmishMapSelectMenu";
const LOADING: &str = "ChallengeLoadScreen LegalPage MultiplayerLoadScreen ShellGameLoadScreen SinglePlayerLoadScreen";
const DIALOG: &str = "OptionsMenu QuitMenu QuitMessageBox QuitNoSave MessageBox PopupSaveLoad PopupReplay ScoreScreen";
const PANELS: &str = "GeneralsExpPoints Defeat LocalDefeat ObserverQuit Victorious";
const HUD: &str = "ControlBar ControlBarPopupDescription Diplomacy GenPowersShortcutBarChina GenPowersShortcutBarGLA GenPowersShortcutBarUS";
// ReplayControl is intentionally transparent. BlankWindow covers synchronous resets.
const RESET: &str = "BlankWindow";
const INPUT: &str = "ReplayControl";
const NETWORK: &str = "CRCMismatch DisconnectScreen DownloadMenu EstablishConnectionsScreen GameInfoWindow GameSpyGameOptionsMenu GameSpyLoadScreen GameSpyLoginProfile GameSpyLoginQuick LanGameOptionsMenu LanLobbyMenu LanMapSelectMenu MapTransferScreen NetworkDirectConnect PopupBuddyListNotification PopupCommunicator PopupGameSpyCreateGame PopupHostGame PopupJoinGame PopupLadderDetails PopupLadderSelect PopupLocaleSelect PopupPlayerInfo RCBuddiesMenu RCBuddyRequestMenu RCGameDetailsMenu RCLocalPlayerMenu RCNonBuddiesMenu RCNoProfileMenu WOLBuddyOverlay WOLCustomLobby WOLLadderScreen WOLLoginMenu WOLMapSelectMenu WOLMessageWindow WOLQuickMatchMenu WOLStatusMenu WOLWelcomeMenu InGameChat MOTD";
// Windows IME overlays and an unused marketing screen in the retail archive.
const OTHER: &str = "IMECandidateWindow IMEStatusWindow MarketingScreen";

#[test]
fn offline_layouts_have_the_expected_input_context() {
    for (names, expected) in [(SHELL, GameState::Menu), (LOADING, GameState::Loading)] {
        for name in names.split_whitespace() {
            let file = format!("{}.wnd", name.to_lowercase());
            for state in [GameState::Menu, GameState::Loading, GameState::InGame] {
                assert_eq!(
                    projects_layout(&file, state, false),
                    state == expected,
                    "{file} in {state:?}"
                );
            }
        }
    }
    for name in DIALOG.split_whitespace() {
        let file = format!("{}.wnd", name.to_lowercase());
        assert!(projects_layout(&file, GameState::InGame, true), "{file}");
    }
    for modal in [false, true] {
        assert_eq!(
            projects_layout("ingamepopupmessage.wnd", GameState::InGame, modal),
            modal
        );
    }
}

fn check_gadget(win: &WindowDefinition, menu: bool) -> usize {
    match win.window_type.as_str() {
        "PUSHBUTTON" | "USER" | "STATICTEXT" | "RADIOBUTTON" | "CHECKBOX" | "PROGRESSBAR"
        | "HORZSLIDER" | "VERTSLIDER" => {}
        "ENTRYFIELD" => assert!(
            !menu
                || !win
                    .text_entry_data
                    .as_ref()
                    .is_some_and(|data| data.secret_text),
            "{}",
            win.name
        ),
        "COMBOBOX" => assert!(
            !menu
                || !win
                    .combo_box_data
                    .as_ref()
                    .is_some_and(|data| data.is_editable),
            "{}",
            win.name
        ),
        "SCROLLLISTBOX" => assert!(
            !menu
                || !win
                    .listbox_data
                    .as_ref()
                    .is_some_and(|data| data.multiselect),
            "{}",
            win.name
        ),
        other => panic!("unreviewed widget {other} in {}", win.name),
    }
    1 + win
        .children
        .iter()
        .map(|child| check_gadget(child, menu))
        .sum::<usize>()
}

#[test]
#[ignore = "requires a mounted retail WindowZH.big"]
fn retail_window_inventory() {
    crate::game_logic::ensure_world_ambient();
    let mut files = crate::assets::archive::ArchiveFileSystem::new();
    files.set_local_search_roots(Vec::new());
    files
        .load_big_file(crate::fixture_content::retail_zero_hour_big_archive(
            "WindowZH.big",
        ))
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let mut expected = std::collections::BTreeMap::new();
    for (group, names) in [
        ("shell", SHELL),
        ("loading", LOADING),
        ("dialog", DIALOG),
        ("modal or panel", "InGamePopupMessage"),
        ("panel", PANELS),
        ("hud", HUD),
        ("reset", RESET),
        ("input", INPUT),
        ("network", NETWORK),
        ("other", OTHER),
    ] {
        for name in names.split_whitespace() {
            assert!(
                expected
                    .insert(format!("{}.wnd", name.to_lowercase()), group)
                    .is_none()
            );
        }
    }
    let mut count = 0;
    let mut gadgets = 0;
    for path in files.list_all_files() {
        let file = path.rsplit(['/', '\\']).next().unwrap().to_lowercase();
        let group = expected
            .remove(&file)
            .unwrap_or_else(|| panic!("unclassified {path}"));
        if matches!(group, "network" | "other") {
            continue;
        }
        let scratch = dir.path().join(&file);
        std::fs::write(&scratch, files.open_file_sync(&path).unwrap()).unwrap();
        let layout = parse_window_script(&scratch).unwrap_or_else(|e| panic!("{file}: {e:?}"));
        assert!(!layout.windows.is_empty(), "{file}");
        for name in [
            "MessageBox.wnd",
            "QuitMessageBox.wnd",
            "InGamePopupMessage.wnd",
        ] {
            if file.eq_ignore_ascii_case(name) {
                check_alert_projection(&scratch, name);
            }
        }
        #[cfg(target_os = "macos")]
        if matches!(group, "panel" | "modal or panel") {
            super::hud::check_retail_panel(&scratch, &file);
        }
        #[cfg(target_os = "macos")]
        if matches!(group, "reset" | "input") {
            super::surface::check_retail_surface(&scratch, group == "input");
        }
        if file == "replaycontrol.wnd" {
            for root in &layout.windows {
                assert!(
                    root.status
                        .contains(game_client::gui::WindowStatus::SEE_THRU)
                );
                assert!(root.children.iter().all(|child| {
                    child
                        .status
                        .contains(game_client::gui::WindowStatus::SEE_THRU)
                }));
            }
        }
        let widgets = layout
            .windows
            .iter()
            .map(|root| {
                check_gadget(
                    root,
                    matches!(group, "shell" | "loading" | "dialog" | "modal or panel"),
                )
            })
            .sum::<usize>();
        println!("{group:16} {widgets:4} {path}");
        count += 1;
        gadgets += widgets;
    }
    assert!(expected.is_empty(), "absent layouts {expected:?}");
    println!("{count} offline layouts, {gadgets} authored windows");
}

// Exercise the installed gadget tree, including sibling order, parent
// enablement and modal scope. Parsing alone cannot catch dropped actions.
fn check_alert_projection(script: &std::path::Path, prefix: &str) {
    use super::{MenuAction, MenuControl, WindowManager, WindowStatus, project_screen};
    use game_client::gui::game_window::WindowEventEffects;

    let mut windows = WindowManager::new();
    let (layout, _) = WindowEventEffects::with_standalone(|effects| {
        windows
            .create_layout_with_windows(script.to_str().unwrap(), effects)
            .unwrap()
    });
    layout.borrow().hide(&mut windows, false);
    let popup = prefix == "InGamePopupMessage.wnd";
    let named = |suffix: &str| {
        let name = format!("{prefix}:{suffix}");
        windows
            .find_window_by_name(&name)
            .unwrap_or_else(|| panic!("missing {name}"))
    };
    let root = named(if popup {
        "InGamePopupMessageParent"
    } else {
        "MessageBoxParent"
    });
    root.borrow_mut().enable(true).unwrap();
    let message = named("StaticTextMessage");
    message.borrow_mut().show().unwrap();
    message.borrow_mut().set_text("Mission update").unwrap();
    let choices: &[&str] = if popup {
        &["Ok"]
    } else {
        &["Yes", "No", "Cancel", "Ok"]
    };
    for visible in [choices, &["Ok"][..]] {
        for &label in choices {
            let button = named(&format!("Button{label}"));
            let mut button = button.borrow_mut();
            button.enable(true).unwrap();
            button.set_text(label).unwrap();
            if visible.contains(&label) {
                button.show().unwrap();
            } else {
                button.set_status(WindowStatus::HIDDEN);
            }
        }
        let screen = project_screen(
            &layout.borrow(),
            Some(&root.borrow()),
            GameState::Paused,
            &windows,
            true,
            None,
        )
        .unwrap_or_else(|| panic!("failed to project {prefix}"));
        assert!(
            screen
                .controls
                .iter()
                .any(|c| matches!(c, MenuControl::Label(s) if s == "Mission update"))
        );
        let mut actions = screen
            .controls
            .iter()
            .filter_map(|control| match control {
                MenuControl::Action {
                    action: MenuAction::Press(name),
                    enabled: true,
                    ..
                } => Some(name.clone()),
                _ => None,
            })
            .collect::<Vec<_>>();
        let mut expected = visible
            .iter()
            .map(|label| format!("{prefix}:Button{label}"))
            .collect::<Vec<_>>();
        actions.sort();
        expected.sort();
        assert_eq!(actions, expected);
        if popup {
            assert!(
                project_screen(
                    &layout.borrow(),
                    None,
                    GameState::InGame,
                    &windows,
                    true,
                    None
                )
                .is_none()
            );
            break;
        }
    }
}
