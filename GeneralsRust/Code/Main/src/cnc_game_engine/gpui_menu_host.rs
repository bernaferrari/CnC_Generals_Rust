//! Projects the active main-menu buttons into the native GPUI renderer.
use super::{CnCGameEngine, GameState, Instant};
use crate::gpui_menu::{MenuButton, MenuWindow};
use game_client::gui::{GameWindow, WindowWidget};
use std::time::Duration;

#[derive(Default)]
pub(super) struct GpuiMenuHost {
    window: Option<MenuWindow>,
    opening: Option<Instant>,
    game_window_hidden: bool,
    unavailable: bool,
}

impl GpuiMenuHost {
    pub fn tick(&mut self, engine: &mut CnCGameEngine) -> Result<(), String> {
        if self.unavailable {
            return Ok(());
        }
        let Some(buttons) = main_menu_buttons(engine) else {
            self.close(engine);
            return Ok(());
        };
        if self.window.is_none() {
            match MenuWindow::open() {
                Ok(window) => {
                    self.window = Some(window);
                    self.opening = Some(Instant::now());
                }
                Err(error) => {
                    self.restore_wnd(engine, &error);
                    return Ok(());
                }
            }
        }
        let window = self.window.as_mut().expect("menu window initialized");
        let input = window
            .publish(&buttons)
            .and_then(|()| window.receive(&buttons));
        let input = match input {
            Ok(input) => input,
            Err(error) => {
                self.restore_wnd(engine, &error);
                return Ok(());
            }
        };
        if window.is_presented() {
            if !self.game_window_hidden {
                engine.window.set_visible(false);
                self.game_window_hidden = true;
            }
        } else if self
            .opening
            .is_some_and(|time| time.elapsed() > Duration::from_secs(8))
        {
            self.restore_wnd(engine, &std::io::Error::other("GPUI menu did not render"));
            return Ok(());
        }
        if let Some(name) = input {
            let facts = engine.receiving_menu_world_facts();
            let services = std::sync::Arc::clone(&engine.game_logic.world_services);
            gamelogic::system::engine_stores::with_world_services(&services, || {
                engine
                    .game_client
                    .with_window_event_effects(Some(facts), |effects| {
                        game_client::gui::dispatch_os_click_named_window(&name, effects)
                    });
                engine.complete_receiving_menu_host_requests()
            })?;
            if main_menu_buttons(engine).is_none() {
                self.close(engine);
            }
        }
        Ok(())
    }

    fn close(&mut self, engine: &CnCGameEngine) {
        self.window = None;
        self.opening = None;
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

fn main_menu_buttons(engine: &CnCGameEngine) -> Option<Vec<MenuButton>> {
    if engine.get_state() != GameState::Menu {
        return None;
    }
    engine
        .game_client
        .window_manager_owner_ref()
        .with_manager_ref(|manager| {
            if manager.has_modal_window() {
                return None;
            }
            let mut buttons = Vec::new();
            for root in manager.get_window_list() {
                let root = root.borrow();
                if root.is_hidden() {
                    continue;
                }
                let Some(layout) = root.get_layout() else {
                    continue;
                };
                let layout = layout.borrow();
                let filename = layout.get_filename();
                if filename
                    .rsplit(['/', '\\'])
                    .next()
                    .is_some_and(|name| name.eq_ignore_ascii_case("MainMenu.wnd"))
                {
                    collect_buttons(&root, &mut buttons);
                    if !buttons.is_empty() {
                        return Some(buttons);
                    }
                } else if filename.to_ascii_lowercase().contains("menus/") {
                    // Give an active overlay such as Options its own presentation.
                    return None;
                }
            }
            None
        })
}

fn collect_buttons(window: &GameWindow, buttons: &mut Vec<MenuButton>) {
    if window.is_hidden() {
        return;
    }
    let name = window.get_name();
    let text = window.get_text();
    if matches!(window.widget(), Some(WindowWidget::PushButton(_)))
        && !name.is_empty()
        && !text.is_empty()
    {
        buttons.push(MenuButton {
            name: name.to_owned(),
            text: text.to_owned(),
            enabled: window.is_enabled(),
        });
    }
    for child in window.children() {
        collect_buttons(&child.borrow(), buttons);
    }
}
