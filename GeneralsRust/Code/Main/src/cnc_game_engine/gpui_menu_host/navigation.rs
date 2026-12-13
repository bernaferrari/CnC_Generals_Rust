//! The GPUI shell owns its page, confirmation and credit roll. Only a request
//! for an authored child screen enters the legacy layout stack.
use super::native_shell::{NativeShell, ShellAction};
use super::{
    CnCGameEngine, CreditLine, GameState, MenuAction, MenuControl, MenuProjection, MenuScreen,
};
use game_client::credits::CreditsManager;
use game_client::gui::{callbacks::owned_credits_menu, shell::main_menu};

#[derive(Default)]
pub(super) struct Navigation {
    page: NativeShell,
    confirm_exit: bool,
    roll: Option<CreditsManager>,
}

fn command(name: &str, text: String) -> MenuControl {
    MenuControl::Action {
        action: MenuAction::Press(format!("QuitMessageBox.wnd:Button{name}")),
        text,
        enabled: true,
        selected: None,
        alternate: None,
        checkbox: false,
    }
}

impl Navigation {
    fn screen(&self, height: i32, mut fetch: impl FnMut(&str) -> String) -> MenuScreen {
        let mut screen = self.page.screen(&mut fetch);
        if let Some(roll) = &self.roll {
            screen.layout = "creditsmenu.wnd".into();
            screen.controls = vec![MenuControl::Credits(
                roll.visible_lines(height)
                    .map(|line| CreditLine {
                        text: line.text.into(),
                        second: line.second.map(str::to_owned),
                        y_thousandths: line.y_thousandths,
                        rgba: line.rgba,
                        emphasized: line.emphasized,
                    })
                    .collect(),
            )];
        } else if self.confirm_exit {
            screen.layout = "quitmessagebox.wnd".into();
            screen.controls = vec![
                MenuControl::ScreenTitle(fetch("GUI:QuitPopupTitle")),
                MenuControl::Label(fetch("GUI:QuitPopupMessage")),
                command("No", fetch("GUI:No")),
                command("Yes", fetch("GUI:Yes")),
            ];
        }
        screen
    }
}

impl CnCGameEngine {
    pub(in crate::cnc_game_engine) fn reset_native_navigation(&mut self) {
        if let Some(host) = self.gpui_menu.as_mut() {
            host.navigation = Navigation::default();
            host.browser.close_native_saves();
            host.lan = Default::default();
        }
    }

    fn native_shell_active(&self) -> bool {
        self.shell_menu_active
            && self.get_state() == GameState::Menu
            && self.game_client.host_presents_startup()
            && self
                .gpui_menu
                .as_ref()
                .is_some_and(|host| host.in_process_mode)
            && self.pending_match_start.is_none()
    }

    pub(super) fn native_page(&self) -> Option<MenuProjection> {
        if !self.native_shell_active() {
            return None;
        }
        let owner = self.game_client.window_manager_owner_ref();
        if owner
            .with_shell_ref(|shell| shell.get_screen_count() != 0)
            .unwrap_or(false)
        {
            return None;
        }
        if let Some(screen) = self.native_saves_screen() {
            return Some(MenuProjection::Active(screen));
        }
        if let Some(screen) = self.lan_screen() {
            return Some(MenuProjection::Active(screen));
        }
        let nav = &self.gpui_menu.as_ref()?.navigation;
        owner.with_manager_ref(|manager| {
            if manager.modal_window().is_some() {
                return None;
            }
            Some(MenuProjection::Active(
                nav.screen(manager.screen_size().1, |key| manager.fetch_game_text(key)),
            ))
        })
    }

    pub(in crate::cnc_game_engine) fn tick_native_credits(&mut self) -> Result<(), String> {
        let Some(roll) = self
            .gpui_menu
            .as_mut()
            .and_then(|host| host.navigation.roll.as_mut())
        else {
            return Ok(());
        };
        let size = self
            .game_client
            .window_manager_owner_ref()
            .with_manager_ref(|m| m.screen_size());
        roll.update(size);
        if roll.is_finished() || self.current_state == GameState::InGame {
            self.dismiss_native_credits()?;
        }
        Ok(())
    }

    fn dismiss_native_credits(&mut self) -> Result<(), String> {
        if self
            .gpui_menu
            .as_mut()
            .and_then(|h| h.navigation.roll.take())
            .is_some()
        {
            self.with_receiving_menu_effects(owned_credits_menu::close_roll)?;
        }
        Ok(())
    }

    pub(super) fn handle_native_action(
        &mut self,
        layout: &str,
        action: &MenuAction,
    ) -> Result<bool, String> {
        if !self.native_shell_active() {
            return Ok(false);
        }
        if self
            .gpui_menu
            .as_ref()
            .is_some_and(|host| host.lan.screen.is_some())
        {
            if layout == crate::gpui_menu::lan::LAYOUT
                && let MenuAction::Lan(action) = action
            {
                self.handle_lan(action)?;
            }
            return Ok(true);
        }
        let Some(host) = self.gpui_menu.as_mut() else {
            return Ok(false);
        };
        if host.navigation.roll.is_some() {
            if layout == "creditsmenu.wnd" && matches!(action, MenuAction::DismissCredits) {
                self.dismiss_native_credits()?;
            }
            return Ok(true);
        }
        if host.navigation.confirm_exit {
            if layout == "quitmessagebox.wnd"
                && let MenuAction::Press(name) = action
            {
                match name.as_str() {
                    "QuitMessageBox.wnd:ButtonYes" => {
                        self.with_receiving_menu_effects(main_menu::quit_native_shell)?
                    }
                    "QuitMessageBox.wnd:ButtonNo" => host.navigation.confirm_exit = false,
                    _ => {}
                }
            }
            return Ok(true);
        }
        if layout != "mainmenu.wnd" {
            return Ok(false);
        }
        let MenuAction::Press(name) = action else {
            return Ok(true);
        };
        let Some(choice) = host.navigation.page.press(name) else {
            return Ok(true);
        };
        match choice {
            ShellAction::Navigate | ShellAction::Continue => {}
            ShellAction::Multiplayer => self.open_lan()?,
            ShellAction::Credits => {
                let roll = self.with_receiving_menu_effects(owned_credits_menu::open_roll)?;
                if let Some(host) = self.gpui_menu.as_mut() {
                    host.navigation.roll = Some(roll);
                }
            }
            ShellAction::Exit => host.navigation.confirm_exit = true,
            ShellAction::Campaign {
                faction,
                difficulty,
            } => {
                self.with_receiving_menu_effects(|effects| {
                    main_menu::launch_native_campaign(faction, difficulty, false, effects)
                })??;
            }
            ShellAction::Challenge { difficulty } => {
                self.with_receiving_menu_effects(|effects| {
                    main_menu::launch_native_campaign("", difficulty, true, effects)
                })??;
            }
            ShellAction::Options => {
                self.render_limit.cancel();
                host.pending_modern_camera = host.modern_camera;
                host.draft = host.play.clone();
                let mut context = game_client::gui::window_manager::CameraOptionsInputContext::new(
                    self.ui_manager.options_preferences_mut(),
                    self.game_logic.camera_input_rules(),
                );
                context.modern_camera = Some(host.modern_camera);
                context.projected_window = host.projected_window;
                let observation = context.open_observation();
                self.with_receiving_menu_shell(|shell, effects| {
                    let layout = shell
                        .get_options_layout(true)
                        .ok_or("Missing options layout")?;
                    layout
                        .run_init_with_effects(Some(&observation), effects)
                        .map_err(|e| e.to_string())?;
                    layout.hide_with_effects(false, effects);
                    layout.bring_forward_with_effects(effects);
                    Ok::<(), String>(())
                })?
                .ok_or("Missing shell")??;
            }
            ShellAction::LoadGame => self.open_native_saves()?,
            ShellAction::Skirmish | ShellAction::Replay => {
                let child = if choice == ShellAction::Skirmish {
                    "Menus/SkirmishGameOptionsMenu.wnd"
                } else {
                    "Menus/ReplayMenu.wnd"
                };
                self.with_receiving_menu_shell(|shell, effects| {
                    shell.push(child, false, effects).map_err(|e| e.to_string())
                })?
                .ok_or("Missing shell")??;
            }
        }
        Ok(true)
    }
}
