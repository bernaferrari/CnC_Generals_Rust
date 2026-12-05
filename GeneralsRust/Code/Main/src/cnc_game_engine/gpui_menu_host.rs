//! Projects the active offline menu into the native GPUI renderer.
use super::{CnCGameEngine, GameState};
use crate::gpui_menu::{
    MenuAction, MenuChoice, MenuChoices, MenuControl, MenuScreen, MenuSlider, MenuText, MenuWindow,
};
use game_client::gui::gadgets::{ListBoxItemData, SelectionMode};
use game_client::gui::{GameWindow, WindowWidget};

#[derive(Default)]
pub(super) struct GpuiMenuHost {
    window: Option<MenuWindow>,
    game_window_hidden: bool,
    unavailable: bool,
}

impl GpuiMenuHost {
    pub fn is_open(&self) -> bool {
        self.window.is_some()
    }

    pub fn tick(&mut self, engine: &mut CnCGameEngine) -> Result<(), String> {
        if self.unavailable {
            return Ok(());
        }
        let Some(screen) = active_menu(engine) else {
            self.close(engine);
            return Ok(());
        };
        if self.window.is_none() {
            match MenuWindow::open() {
                Ok(window) => {
                    self.window = Some(window);
                }
                Err(error) => {
                    self.restore_wnd(engine, &error);
                    return Ok(());
                }
            }
        }
        let window = self.window.as_mut().expect("menu window initialized");
        let input = window
            .publish(&screen)
            .and_then(|()| window.receive(&screen));
        let input = match input {
            Ok(input) => input,
            Err(error) => {
                self.restore_wnd(engine, &error);
                return Ok(());
            }
        };
        if window.is_presented() && !self.game_window_hidden {
            engine.window.set_visible(false);
            self.game_window_hidden = true;
        }
        if let Some((action, edits)) = input {
            let facts = engine.receiving_menu_world_facts();
            let services = std::sync::Arc::clone(&engine.game_logic.world_services);
            gamelogic::system::engine_stores::with_world_services(&services, || {
                engine
                    .game_client
                    .with_window_event_effects(Some(facts), |effects| {
                        for edit in edits {
                            if !game_client::gui::game_window::set_named_menu_text(
                                &edit.name,
                                &edit.value,
                                effects,
                            ) {
                                return false;
                            }
                        }
                        match action {
                            MenuAction::Press(name) => {
                                game_client::gui::dispatch_os_click_named_window(&name, effects)
                            }
                            MenuAction::SetSlider { name, value } => {
                                game_client::gui::game_window::set_named_menu_slider(
                                    &name, value, effects,
                                )
                            }
                            MenuAction::Select { name, index } => {
                                game_client::gui::game_window::select_named_menu_item(
                                    &name, index, effects,
                                )
                            }
                        }
                    });
                engine.complete_receiving_menu_host_requests()
            })?;
            if active_menu(engine).is_none() {
                self.close(engine);
            }
        }
        Ok(())
    }

    fn close(&mut self, engine: &CnCGameEngine) {
        self.window = None;
        if std::mem::take(&mut self.game_window_hidden) {
            engine.window.set_visible(true);
            engine.window.focus_window();
        }
    }

    fn restore_wnd(&mut self, engine: &CnCGameEngine, error: &std::io::Error) {
        self.close(engine);
        self.unavailable = true;
        log::warn!("GPUI menu returned to WND: {error}");
    }
}

fn active_menu(engine: &CnCGameEngine) -> Option<MenuScreen> {
    let state = engine.get_state();
    if !matches!(
        state,
        GameState::Menu | GameState::InGame | GameState::Paused
    ) {
        return None;
    }
    engine
        .game_client
        .window_manager_owner_ref()
        .with_manager_ref(|manager| {
            if let Some(modal) = manager.modal_window() {
                let root = modal.borrow();
                return project_screen(&root, state);
            }
            for root in manager.get_window_list() {
                let root = root.borrow();
                if root.is_hidden() {
                    continue;
                }
                let Some(layout) = root.get_layout() else {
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
                    return project_screen(&root, state);
                }
            }
            None
        })
}

fn project_screen(root: &GameWindow, state: GameState) -> Option<MenuScreen> {
    if root.is_hidden() {
        return None;
    }
    let layout = root.get_layout()?;
    let layout = layout.borrow();
    if layout.is_hidden() {
        return None;
    }
    let name = layout.get_filename().rsplit(['/', '\\']).next()?;
    let name = name.to_ascii_lowercase();
    let supported = match name.as_str() {
        "mainmenu.wnd"
        | "singleplayermenu.wnd"
        | "difficultyselect.wnd"
        | "replaymenu.wnd"
        | "challengemenu.wnd"
        | "skirmishgameoptionsmenu.wnd"
        | "saveload.wnd"
        | "mapselectmenu.wnd"
        | "skirmishmapselectmenu.wnd" => state == GameState::Menu,
        "optionsmenu.wnd" | "quitmenu.wnd" | "quitmessagebox.wnd" | "quitnosave.wnd"
        | "messagebox.wnd" | "popupsaveload.wnd" | "scorescreen.wnd" => true,
        _ => false,
    };
    if !supported {
        return None;
    }
    let mut controls = Vec::new();
    collect_controls(root, true, &mut controls)?;
    controls
        .iter()
        .any(|control| matches!(control, MenuControl::Action { .. }))
        .then_some(MenuScreen {
            layout: name,
            controls,
        })
}

fn collect_controls(
    window: &GameWindow,
    parent_enabled: bool,
    controls: &mut Vec<MenuControl>,
) -> Option<()> {
    if window.is_hidden() {
        return Some(());
    }
    let enabled = parent_enabled && window.is_enabled();
    let name = window.get_name();
    let text = window.get_text();
    let slider = match window.widget() {
        Some(WindowWidget::HorizontalSlider(widget)) => Some((widget.range(), widget.value())),
        Some(WindowWidget::VerticalSlider(widget)) => Some((widget.range(), widget.value())),
        _ => None,
    };
    if let Some(((min, max), value)) = slider {
        if name.is_empty() || min > max {
            return None;
        }
        let label = if text.is_empty() {
            window.get_tooltip()
        } else {
            text
        };
        controls.push(MenuControl::Slider(MenuSlider {
            name: name.to_owned(),
            text: label.to_owned(),
            enabled,
            min,
            max,
            value,
        }));
        return Some(());
    }
    let action = match window.widget() {
        Some(WindowWidget::PushButton(button)) => Some((button.text(), None)),
        Some(WindowWidget::RadioButton(button)) => {
            Some((button.label(), Some(button.is_selected())))
        }
        Some(WindowWidget::CheckBox(button)) => Some((button.label(), Some(button.is_checked()))),
        Some(WindowWidget::StaticText(label)) => {
            let text = if text.is_empty() { label.text() } else { text };
            if !text.is_empty() {
                controls.push(MenuControl::Label(text.to_owned()));
            }
            None
        }
        Some(WindowWidget::ListBox(list)) if list.selection_mode() == SelectionMode::Single => {
            if name.is_empty() {
                return None;
            }
            for (row, item) in list.items().iter().enumerate() {
                let columns: Vec<_> = item
                    .column_data
                    .iter()
                    .filter_map(|column| match column {
                        ListBoxItemData::Text(text)
                        | ListBoxItemData::Image {
                            text: Some(text), ..
                        } if !text.trim().is_empty() => Some(text.as_str()),
                        _ => None,
                    })
                    .collect();
                let text = if columns.is_empty() {
                    item.text.trim().to_owned()
                } else {
                    columns.join(" · ")
                };
                if text.is_empty() {
                    if enabled && item.enabled {
                        return None;
                    }
                    continue;
                }
                controls.push(MenuControl::Action {
                    action: MenuAction::Select {
                        name: name.to_owned(),
                        index: row,
                    },
                    text,
                    enabled: enabled && item.enabled,
                    selected: Some(list.selected_indices().contains(&row)),
                });
            }
            // GPUI owns scrolling. WND-only scrollbar buttons belong to this widget.
            return Some(());
        }
        Some(WindowWidget::TextEntry(entry)) if !entry.is_password() && !entry.is_multiline() => {
            if name.is_empty() {
                return None;
            }
            controls.push(MenuControl::Text(MenuText {
                name: name.to_owned(),
                label: window.get_tooltip().to_owned(),
                value: entry.text().to_owned(),
                placeholder: entry.placeholder().to_owned(),
                enabled,
                max_bytes: entry.max_typed_len(),
                validation: entry.validation_mode(),
            }));
            return Some(());
        }
        Some(WindowWidget::ComboBox(combo)) if !combo.is_editable() => {
            if name.is_empty() {
                return None;
            }
            let items = combo
                .items()
                .iter()
                .map(|item| MenuChoice {
                    text: item.text.clone(),
                    enabled: item.enabled,
                })
                .collect();
            controls.push(MenuControl::Choices(MenuChoices {
                name: name.to_owned(),
                current_text: combo.text().to_owned(),
                selected: combo.selected_index(),
                enabled,
                items,
            }));
            return Some(());
        }
        None | Some(WindowWidget::User) => None,
        // A screen stays on WND until every visible interactive gadget has a GPUI control.
        unsupported => {
            log::trace!("GPUI cannot project control {name}: {unsupported:?}");
            return None;
        }
    };
    if let Some((label, selected)) = action {
        let text = if text.is_empty() { label } else { text };
        if !name.is_empty() && !text.is_empty() {
            controls.push(MenuControl::Action {
                action: MenuAction::Press(name.to_owned()),
                text: text.to_owned(),
                enabled,
                selected,
            });
        }
    }
    for child in window.children() {
        collect_controls(&child.borrow(), enabled, controls)?;
    }
    Some(())
}
