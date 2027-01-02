//! Which page is on screen, and the settings Main adds to the options page.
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
    if engine.application.gpui_menu.as_ref().is_some_and(|host| host.score.is_some()) {
        return engine.native_score_screen().map(MenuProjection::Active)
            .unwrap_or(MenuProjection::Transitioning);
    }
    let screen = engine.native_options_screen()
        .or_else(|| engine.native_pause_screen())
        .or_else(|| engine.native_mission_notice())
        .or_else(|| engine.native_page());
    let Some(mut screen) = screen else {
        return if matches!(state, GameState::Menu | GameState::Loading) {
            MenuProjection::Transitioning
        } else {
            MenuProjection::Close
        };
    };
    if matches!(screen.layout.as_str(), "quitmenu.wnd" | "quitnosave.wnd" | "popupsaveload.wnd")
    {
        for control in &mut screen.controls {
            if let MenuControl::SaveRow { new_save: true, detail, .. } = control {
                *detail = gallery_map_label(&engine.control.game_client, &engine.presentation_or_boot_map_name());
            }
        }
        screen.shell_backdrop = engine.save_preview_backdrop().map(MenuImage::File);
        screen.elapsed_seconds = Some(engine.presentation_or_boot_logic_frame() / generals_sim::time::LOGIC_HZ);
    }
    if ((screen.layout == "optionsmenu.wnd" && matches!(state, GameState::InGame | GameState::Paused))
            || (matches!(screen.layout.as_str(), "messagebox.wnd" | "quitmessagebox.wnd")
                && (state == GameState::Paused || engine.control.game_client.quit_menu_visible())))
    {
        screen.shell_backdrop = engine.save_preview_backdrop().map(MenuImage::File);
    }
    if let Some(display) = screen.options.as_mut().and_then(|layout| {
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
    if let Some(host) = engine.application.gpui_menu.as_ref()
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
            host.draft.project(&mut screen.controls, &mut options.sections, host.pending_modern_camera);
        }
        // Keep all editable controls visible together at 960 × 600.
        // The guide reads the draft.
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
    MenuProjection::Active(screen)
}

pub(super) const RENDER_LIMIT: &str = "GPUI:RenderLimit";
