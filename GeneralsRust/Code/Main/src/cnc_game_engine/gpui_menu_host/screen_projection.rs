//! Layout allowlist, screen projection orchestrator, and credits extraction.
use super::*;

pub(super) const CAREER_STATS: [&str; 4] = ["BestStreak", "Streak", "Wins", "Losses"];

pub(super) fn projects_layout(name: &str, state: GameState, modal: bool) -> bool {
    match name {
        "mainmenu.wnd" | "singleplayermenu.wnd" | "difficultyselect.wnd"
        | "replaymenu.wnd" | "challengemenu.wnd" | "creditsmenu.wnd"
        | "skirmishgameoptionsmenu.wnd" | "saveload.wnd" | "mapselectmenu.wnd"
        | "skirmishmapselectmenu.wnd" => state == GameState::Menu,
        "optionsmenu.wnd" | "quitmenu.wnd" | "quitmessagebox.wnd" | "quitnosave.wnd"
        | "messagebox.wnd" | "popupsaveload.wnd" | "popupreplay.wnd" | "scorescreen.wnd" => true,
        // Non-pausing notices remain part of the battlefield.
        "ingamepopupmessage.wnd" => modal,
        _ => state == GameState::Loading && crate::gpui_menu::is_loading_layout(name),
    }
}

pub(super) fn project_screen(
    layout: &WindowLayout,
    modal: Option<&GameWindow>,
    state: GameState,
    manager: &WindowManager,
    gallery: bool,
    catalog: Option<&game_client::gui::challenge_generals::ChallengeGenerals>,
) -> Option<MenuScreen> {
    if layout.is_hidden() {
        return None;
    }
    let name = layout.get_filename().rsplit(['/', '\\']).next()?;
    let name = name.to_ascii_lowercase();
    if !projects_layout(&name, state, modal.is_some()) {
        return None;
    }
    if name == "creditsmenu.wnd" {
        let height = manager.screen_size().1;
        let credits = if let Some(modal) = modal {
            visible_credits(modal, height)
        } else {
            layout
                .windows()
                .iter()
                .find_map(|root| visible_credits(&root.borrow(), height))
        }?;
        return Some(MenuScreen {
            layout: name,
            controls: vec![MenuControl::Credits(credits)],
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
        });
    }
    let loading = crate::gpui_menu::is_loading_layout(&name);
    let score = if modal.is_none() && name == "scorescreen.wnd" {
        ScoreSummary::capture(manager)
    } else {
        None
    };
    let mut projection = ControlProjection {
        gallery: gallery && name == "skirmishmapselectmenu.wnd",
        briefing: loading.then(Box::default),
        score: score.is_some(),
        controls: score.into_iter().map(MenuControl::ScoreSummary).collect(),
        options: (name == "optionsmenu.wnd").then(Vec::new),
    };
    // When OptionsMenu opens WinAdvancedDisplayOptions (or SaveLoad/PopupSaveLoad opens a
    // confirmation overlay), WND only disables the background controls without hiding them.
    // Project only the active overlay sub-tree so background controls don't duplicate or bleed in.
    let active_overlay = if name == "optionsmenu.wnd" {
        manager
            .find_window_by_name("OptionsMenu.wnd:WinAdvancedDisplayOptions")
            .filter(|win| !win.borrow().is_hidden())
    } else if matches!(name.as_str(), "saveload.wnd" | "popupsaveload.wnd") {
        let prefix = if name == "popupsaveload.wnd" {
            "PopupSaveLoad.wnd"
        } else {
            "SaveLoad.wnd"
        };
        [
            "SaveDescParent",
            "OverwriteConfirmParent",
            "LoadConfirmParent",
            "DeleteConfirmParent",
        ]
        .into_iter()
        .find_map(|sub| {
            manager
                .find_window_by_name(&format!("{prefix}:{sub}"))
                .filter(|win| !win.borrow().is_hidden())
        })
    } else {
        None
    };
    if let Some(overlay) = active_overlay {
        let area = if name == "optionsmenu.wnd" {
            OptionsArea::Advanced
        } else {
            OptionsArea::Controls
        };
        collect_controls(&overlay.borrow(), true, manager, &mut projection, area)?;
    } else if let Some(modal) = modal {
        collect_controls(modal, true, manager, &mut projection, OptionsArea::Controls)?;
    } else {
        for root in layout.windows() {
            collect_controls(&root.borrow(), true, manager, &mut projection, OptionsArea::Controls)?;
        }
    }
    if name == "skirmishgameoptionsmenu.wnd" {
        let stat_text = |suffix: &str| {
            let path = format!("SkirmishGameOptionsMenu.wnd:StaticText{suffix}");
            let window = manager.find_window_by_name(&path)?;
            let text = window.borrow().get_text().to_owned();
            (!text.is_empty()).then_some(text)
        };
        let stats: Vec<_> = CAREER_STATS.into_iter().filter_map(|key| {
            Some((stat_text(key)?, stat_text(&format!("{key}Value"))?))
        }).collect();
        if !stats.is_empty() {
            projection.controls.push(MenuControl::CareerStats(stats));
        }
    }
    let options = projection.finish_options(manager);
    let mut controls = projection.controls;
    if gallery && name == "messagebox.wnd"
        && let Some((filename, destructive)) = modal
            .and_then(|win| win.get_user_data::<std::rc::Rc<game_client::gui::callbacks::message_box::WindowMessageBoxData>>())
            .and_then(|data| data.replay_file())
    {
        controls.push(MenuControl::ReplayFile {
            filename: filename.to_owned(),
            destructive,
        });
    }
    if name == "challengemenu.wnd" {
        project_challenge_roster(&mut controls, manager, catalog?);
    }
    if projection.score {
        controls.sort_by_key(|control| match control {
            MenuControl::Action { action: MenuAction::Press(name), .. } => manager
                .find_window_by_name(name)
                .map_or(i32::MAX, |window| window.borrow().get_screen_position().0),
            _ => i32::MIN,
        });
    }
    if loading {
        controls.retain(|control| {
            matches!(
                control,
                MenuControl::Label(_) | MenuControl::Progress { .. }
            )
        });
        if let Some(briefing) = projection.briefing {
            controls.insert(0, MenuControl::LoadingBriefing(briefing));
        }
    }
    let usable = controls.iter().any(|control| {
        if loading {
            matches!(control, MenuControl::Progress { .. } | MenuControl::Label(_))
                || matches!(control, MenuControl::LoadingBriefing(info)
                    if !info.slots.is_empty() || info.background.name.is_some()
                        || info.map.image_name.is_some() || !info.map.positions.is_empty())
        } else {
            matches!(control, MenuControl::Action { .. })
        }
    });
    usable.then_some(MenuScreen {
        layout: name,
        controls,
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
        options,
    })
}

fn visible_credits(window: &GameWindow, display_height: i32) -> Option<Vec<CreditLine>> {
    if window.is_hidden() {
        return None;
    }
    if let Some(lines) =
        game_client::gui::callbacks::owned_credits_menu::visible_credits(window, display_height)
    {
        return Some(
            lines
                .map(|line| CreditLine {
                    text: line.text.to_owned(),
                    second: line.second.map(str::to_owned),
                    y_thousandths: line.y_thousandths,
                    rgba: line.rgba,
                    emphasized: line.emphasized,
                })
                .collect(),
        );
    }
    window
        .children()
        .iter()
        .find_map(|child| visible_credits(&child.borrow(), display_height))
}
