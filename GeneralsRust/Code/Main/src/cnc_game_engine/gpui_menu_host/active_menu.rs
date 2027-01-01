//! Active menu resolution, transition guards, and in-process option injection.
use super::*;

pub(super) fn active_menu(engine: &CnCGameEngine) -> MenuProjection {
    let state = engine.get_state();
    if !matches!(
        state,
        GameState::Menu
            | GameState::Loading
            | GameState::InGame
            | GameState::Paused
            | GameState::Victory
            | GameState::Defeat
    ) {
        return MenuProjection::Close;
    }
    let gallery = engine.application.gpui_menu.as_ref().is_some_and(|host| !host.classic_buttons);
    if engine.application.gpui_menu.as_ref().is_some_and(|host| host.score.is_some()) {
        return engine.native_score_screen().map(MenuProjection::Active)
            .unwrap_or(MenuProjection::Transitioning);
    }
    let catalog = engine.control.game_client.challenge_generals();
    let result = engine
        .control.game_client
        .window_manager_owner_ref()
        .with_manager_ref(|manager| {
            if let Some(modal) = manager.modal_window() {
                let modal = modal.borrow();
                let Some(layout) = modal.get_layout() else {
                    return MenuProjection::Close;
                };
                return match project_screen(&layout.borrow(), Some(&modal), state, manager, gallery, Some(catalog)) {
                    Some(screen) => MenuProjection::Active(screen),
                    None => MenuProjection::Close,
                };
            }
            for root in manager.get_window_list() {
                let layout = {
                    let root = root.borrow();
                    if root.is_hidden() {
                        continue;
                    }
                    root.get_layout()
                };
                let Some(layout) = layout else {
                    continue;
                };
                let layout = layout.borrow();
                if !layout.is_hidden()
                    && layout
                        .get_filename()
                        .rsplit(['/', '\\'])
                        .nth(1)
                        .is_some_and(|dir| dir.eq_ignore_ascii_case("menus"))
                {
                    return match project_screen(&layout, None, state, manager, gallery, Some(catalog)) {
                        Some(mut screen) => {
                            if gallery && screen.layout == "skirmishgameoptionsmenu.wnd" {
                                use game_client::gui::callbacks::skirmish_game_options_menu::skirmish_capacity_warning;
                                screen.capacity_warning = skirmish_capacity_warning(
                                    engine.control.game_client.window_manager_owner_ref(), manager,
                                );
                            }
                            MenuProjection::Active(screen)
                        },
                        // ChallengeMenu.cpp hides GadgetParent for the first two
                        // ticks. Keep the outgoing frame until its cards are ready.
                        None if state == GameState::Menu && matches!(
                            layout.get_filename().rsplit(['/', '\\']).next()
                                .unwrap_or_default().to_ascii_lowercase().as_str(),
                            "challengemenu.wnd" | "mainmenu.wnd" | "singleplayermenu.wnd"
                        ) => MenuProjection::Transitioning,
                        None => MenuProjection::Close,
                    };
                }
            }
            // No visible menu layout right now. While still in Menu/Loading, WND
            // is transitioning between menus (e.g. MainMenu -> OptionsMenu), so
            // keep the GPUI window open instead of flashing Winit back in.
            if matches!(state, GameState::Menu | GameState::Loading) {
                MenuProjection::Transitioning
            } else {
                MenuProjection::Close
            }
        });
    // QuitFull reveals its buttons on separate frames. Wait for the
    // authored entrance before replacing the battlefield with the complete
    // pause card, so its height and keyboard targets never jump mid-click.
    if gallery && matches!(&result, MenuProjection::Active(screen)
        if matches!(screen.layout.as_str(), "quitmenu.wnd" | "quitnosave.wnd"))
        && engine.control.game_client.window_manager_owner_ref()
            .with_manager_ref(|manager| !manager.transitions_finished())
    {
        return MenuProjection::Transitioning;
    }
    let mut result = if matches!(result, MenuProjection::Transitioning) {
        engine.native_page().unwrap_or(result)
    } else {
        result
    };
    if let Some(screen) = engine.native_pause_screen().or_else(|| engine.native_mission_notice()) {
        result = MenuProjection::Active(screen);
    }
    if let Some(screen) = engine.native_options_screen() {
        result = MenuProjection::Active(screen);
    }
    if let MenuProjection::Active(screen) = &mut result
        && screen.layout == "challengeloadscreen.wnd"
        && let Some(pending) = &engine.transition.pending_match_start
        && let Some(briefing) = screen.controls.iter_mut().find_map(|control| match control {
            MenuControl::LoadingBriefing(info) => Some(info),
            _ => None,
        })
    {
        let campaign = engine.control.game_client.campaign_manager();
        let current = campaign.get_current_campaign().filter(|c| c.is_challenge_campaign());
        if pending.request.is_challenge_session || current.is_some() {
            engine.control.game_client.window_manager_owner_ref().with_manager_ref(|manager| {
                fill_challenge_briefing(
                    briefing,
                    manager,
                    catalog,
                    current.map(|c| c.name.as_str()),
                    pending.request.player_template.as_ref().map(|template| template.template_name.as_str()),
                    current.and_then(|_| campaign.get_current_mission()).map(|m| m.general_name.as_str()),
                );
            });
        }
    }
    if let MenuProjection::Active(screen) = &mut result
        && matches!(screen.layout.as_str(), "quitmenu.wnd" | "quitnosave.wnd" | "popupsaveload.wnd")
    {
        for control in &mut screen.controls {
            if let MenuControl::SaveRow { new_save: true, detail, .. } = control {
                *detail = gallery_map_label(&engine.control.game_client, &engine.presentation_or_boot_map_name());
            }
        }
        if gallery {
            screen.shell_backdrop = engine.save_preview_backdrop().map(MenuImage::File);
        }
        screen.elapsed_seconds = Some(engine.presentation_or_boot_logic_frame() / generals_sim::time::LOGIC_HZ);
    }
    if let MenuProjection::Active(screen) = &mut result
        && gallery
        && ((screen.layout == "optionsmenu.wnd" && matches!(state, GameState::InGame | GameState::Paused))
            || (matches!(screen.layout.as_str(), "messagebox.wnd" | "quitmessagebox.wnd")
                && (state == GameState::Paused || engine.control.game_client.quit_menu_visible())))
    {
        screen.shell_backdrop = engine.save_preview_backdrop().map(MenuImage::File);
    }
    if let MenuProjection::Active(screen) = &mut result
        && let Some(display) = screen.options.as_mut().and_then(|layout| {
            layout.sections.iter_mut().find(|section| section.area == OptionsArea::Display)
        })
    {
        if engine.application.gpui_menu.as_ref().is_some_and(|host| host.projected_window.is_some()) {
            for row in &mut display.rows {
                if matches!(screen.controls.get(row.index), Some(MenuControl::Choices(combo))
                    if combo.name == "OptionsMenu.wnd:ComboBoxResolution")
                {
                    row.caption = Some(if engine.application.is_windowed {
                        "Window resolution".into()
                    } else {
                        "Resolution when windowed".into()
                    });
                }
            }
        }
        let rates = super::super::render_limit::RATES;
        let selected = rates.iter().position(|&rate| rate == engine.clock.render_limit.pending).unwrap_or(0);
        let items: Vec<_> = rates.iter().map(|&rate| MenuChoice {
            text: if rate == 0 { "Unlimited".into() } else { format!("{rate} FPS") },
            enabled: true,
            swatch_rgb: None,
            icon_name: None,
            icon: None,
        }).collect();
        display.rows.push(OptionsRow {
            index: screen.controls.len(),
            caption: Some("Frame rate limit".into()),
            hint: None,
            compact: false,
        });
        screen.controls.push(MenuControl::Choices(MenuChoices {
            name: RENDER_LIMIT.into(),
            current_text: items[selected].text.clone(),
            caption: None,
            selected: Some(selected),
            enabled: true,
            items,
        }));
    }
    if let MenuProjection::Active(screen) = &mut result
        && let Some(host) = engine.application.gpui_menu.as_ref()
        && let Some(section) = screen.options.as_mut().and_then(|layout| {
            layout.sections.iter_mut().find(|section| section.area == OptionsArea::Controls)
        })
    {
        for control in &mut screen.controls {
            if let MenuControl::Action { action: MenuAction::Press(name), text, .. } = control
                && name == "OptionsMenu.wnd:CheckAlternateMouse"
            {
                *text = "Right-click orders".into();
            }
        }
        section.rows.insert(0, OptionsRow {
            index: screen.controls.len(),
            caption: Some("Control style".into()),
            hint: Some(if host.pending_modern_camera {
                "Drag to pan and zoom at the pointer. See Shortcuts for camera and group controls."
            } else {
                "Hold and drag the right mouse button to pan continuously."
            }.into()),
            compact: false,
        });
        let selected = usize::from(!host.pending_modern_camera);
        let items: Vec<_> = ["Modern", "Legacy"].into_iter().map(|text| MenuChoice {
            text: text.into(),
            enabled: true,
            swatch_rgb: None,
            icon_name: None,
            icon: None,
        }).collect();
        screen.controls.push(MenuControl::Choices(MenuChoices {
            name: CAMERA_STYLE.into(),
            current_text: items[selected].text.clone(),
            caption: None,
            selected: Some(selected),
            enabled: true,
            items,
        }));
        if let Some(options) = screen.options.as_mut() {
            host.draft.project(&mut screen.controls, &mut options.sections, host.pending_modern_camera, host.hud_enabled);
        }
        // Keep all editable controls visible together at 960 × 600.
        // The guide reads the draft, without adding synthetic WND gadgets.
        if screen.controls.iter().any(crate::gpui_menu::options_style::shows_camera_reference)
            && let Some(options) = screen.options.as_mut()
        {
            options.build_shortcuts = Some(host.draft.build_shortcuts());
            options.sections.push(OptionsSection {
                area: OptionsArea::Shortcuts,
                heading: "SHORTCUTS".into(),
                rows: Vec::new(),
            });
        }
    }
    result
}

pub(super) const RENDER_LIMIT: &str = "GPUI:RenderLimit";
