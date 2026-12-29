//! QuitMenu.cpp presentation for the native host. The game still owns the
//! pause receipt, restart dispatch, recorder and match teardown.
use super::{CnCGameEngine, GameState, MenuAction, MenuControl, MenuScreen};
use crate::game_logic::GameMode;
use game_client::gui::callbacks::{quit_menu, replay_menu::ingress::ReplayMenuReceiver};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Prompt {
    Restart,
    Exit,
    Surrender,
}

fn command(name: &str, text: String, enabled: bool) -> MenuControl {
    MenuControl::Action {
        action: MenuAction::Press(name.into()),
        text,
        enabled,
        selected: None,
        alternate: None,
        checkbox: false,
    }
}

fn pause_screen(
    mode: GameMode,
    enabled: bool,
    can_surrender: bool,
    prompt: Option<Prompt>,
    label: impl Fn(&str, &str) -> String,
) -> MenuScreen {
    let online = matches!(
        mode,
        GameMode::Lan | GameMode::Internet | GameMode::Multiplayer
    );
    let can_save = !online && mode != GameMode::Replay;
    if let Some(prompt) = prompt {
        let (title, body, verb) = match prompt {
            Prompt::Restart if mode == GameMode::Replay => (
                "Restart replay",
                "Play this recording from the beginning?",
                "Restart",
            ),
            Prompt::Exit if mode == GameMode::Replay => (
                "Stop replay",
                "Stop watching and show the replay summary?",
                "Stop replay",
            ),
            Prompt::Restart => (
                "Restart match",
                "Start again from the beginning?",
                "Restart",
            ),
            Prompt::Exit => (
                "Exit match",
                "Leave this match and view the battle report?",
                "Exit",
            ),
            Prompt::Surrender => (
                "Surrender",
                "Give up your position in this match?",
                "Surrender",
            ),
        };
        return MenuScreen {
            layout: "quitmessagebox.wnd".into(),
            controls: vec![
                MenuControl::ScreenTitle(title.into()),
                MenuControl::Label(body.into()),
                command(
                    "QuitMessageBox.wnd:ButtonNo",
                    label("GUI:Cancel", "Cancel"),
                    true,
                ),
                command("QuitMessageBox.wnd:ButtonYes", verb.into(), true),
            ],
            ..Default::default()
        };
    }
    let prefix = if can_save {
        "QuitMenu.wnd"
    } else {
        "QuitNoSave.wnd"
    };
    let button = |id: &str, text, active| command(&format!("{prefix}:Button{id}"), text, active);
    let mut controls = Vec::new();
    if can_save {
        controls.push(button(
            "SaveLoad",
            label("GUI:SaveLoad", "Save / Load"),
            enabled,
        ));
    }
    controls.push(button("Options", label("GUI:Options", "Options"), enabled));
    let restart = if online {
        label("GUI:Surrender", "Surrender")
    } else if mode == GameMode::Replay {
        "Restart replay".into()
    } else if mode == GameMode::Skirmish {
        "Restart match".into()
    } else {
        label("GUI:RestartMission", "Restart mission")
    };
    controls.push(button("Restart", restart, !online || can_surrender));
    let (exit, resume) = match mode {
        GameMode::Replay => ("Stop replay".into(), "Return to replay".into()),
        GameMode::SinglePlayer => (
            label("GUI:ExitMission", "Exit mission"),
            label("GUI:ReturnToGame", "Return to game"),
        ),
        _ => (
            "Exit match".into(),
            label("GUI:ReturnToGame", "Return to game"),
        ),
    };
    controls.push(button("Exit", exit, true));
    controls.push(button("Return", resume, true));
    MenuScreen {
        layout: prefix.to_ascii_lowercase(),
        controls,
        ..Default::default()
    }
}

impl CnCGameEngine {
    pub(super) fn native_mission_notice(&self) -> Option<MenuScreen> {
        if !self.control.game_client.host_presents_startup()
            || self.control.game_client.quit_menu_visible()
            || !matches!(self.get_state(), GameState::InGame | GameState::Paused)
        {
            return None;
        }
        let (generation, text) = self.control.game_client.native_popup_message()?;
        if self.game_logic.active_popup_message_generation() != Some(generation) {
            return None;
        }
        Some(MenuScreen {
            layout: "ingamepopupmessage.wnd".into(),
            controls: vec![
                MenuControl::Label(text.to_owned()),
                command(&format!("mission-notice/{generation}"), "OK".into(), true),
            ],
            ..Default::default()
        })
    }

    fn native_can_surrender(&self) -> bool {
        let world = &self.game_logic;
        !self.outcome.match_over
            && world
                .local_player_id()
                .and_then(|id| world.get_player(id))
                .is_some_and(|player| player.is_active())
            && !world
                .score_screen_skirmish_outcome()
                .is_some_and(|outcome| outcome.allied_victory)
    }

    pub(super) fn native_pause_screen(&self) -> Option<MenuScreen> {
        if !self.control.game_client.host_presents_startup()
            || !self.control.game_client.quit_menu_visible()
            || !matches!(self.get_state(), GameState::InGame | GameState::Paused)
        {
            return None;
        }
        if let Some(screen) = self.native_saves_screen() {
            return Some(screen);
        }
        let prompt = self.application.gpui_menu.as_ref()?.pause_prompt;
        self.control.game_client
            .window_manager_owner_ref()
            .with_manager_ref(|manager| {
                if manager.modal_window().is_some() {
                    return None;
                }
                Some(pause_screen(
                    self.game_logic.game_mode(),
                    self.game_logic.script_input_enabled(),
                    !matches!(
                        self.game_logic.game_mode(),
                        GameMode::Lan | GameMode::Internet | GameMode::Multiplayer
                    ) || self.native_can_surrender(),
                    prompt,
                    |key, default| {
                        let text = manager.fetch_game_text(key);
                        if text.trim().is_empty() || text.starts_with("MISSING:") || text == key {
                            default.to_owned()
                        } else {
                            text.replace('&', "")
                        }
                    },
                ))
            })
    }

    pub(super) fn handle_native_pause(
        &mut self,
        layout: &str,
        action: &MenuAction,
    ) -> Result<bool, String> {
        if layout == "ingamepopupmessage.wnd"
            && self.control.game_client.host_presents_startup()
            && let MenuAction::Press(id) = action
            && let Some(token) = id.strip_prefix("mission-notice/")
        {
            if let Ok(generation) = token.parse() {
                self.host_dismiss_in_game_popup_message(generation);
            }
            return Ok(true);
        }
        if !self.control.game_client.host_presents_startup()
            || !self.control.game_client.quit_menu_visible()
            || !matches!(
                layout,
                "quitmenu.wnd" | "quitnosave.wnd" | "quitmessagebox.wnd"
            )
        {
            return Ok(false);
        }
        let Some(host) = self.application.gpui_menu.as_mut() else {
            return Ok(false);
        };
        let MenuAction::Press(name) = action else {
            return Ok(false);
        };
        if let Some(prompt) = host.pause_prompt {
            if layout != "quitmessagebox.wnd" {
                return Ok(true);
            }
            if name == "QuitMessageBox.wnd:ButtonNo" {
                host.pause_prompt = None;
            }
            if name == "QuitMessageBox.wnd:ButtonYes" {
                host.pause_prompt = None;
                match prompt {
                    Prompt::Restart => self.restart()?,
                    // Ordinary ClearGameData ignores replay worlds. Use the
                    // recorder lifecycle for both Stop and the pause menu.
                    Prompt::Exit if self.game_logic.game_mode() == GameMode::Replay => {
                        self.with_receiving_menu_effects(quit_menu::destroy_quit_menu)?;
                        self.stop_native_replay()?;
                    }
                    Prompt::Exit => {
                        self.with_receiving_menu_effects(quit_menu::confirm_host_exit)?;
                        self.host_tick_quit_menu_bridge()?;
                    }
                    Prompt::Surrender => {
                        if self.native_can_surrender() {
                            self.with_receiving_menu_effects(quit_menu::confirm_host_surrender)?;
                        }
                    }
                }
            }
            return Ok(true);
        }
        match name.as_str() {
            "QuitNoSave.wnd:ButtonReturn" | "QuitMenu.wnd:ButtonReturn" => {
                self.with_receiving_menu_effects(quit_menu::destroy_quit_menu)?;
                self.host_tick_quit_menu_bridge()?;
            }
            "QuitNoSave.wnd:ButtonExit" | "QuitMenu.wnd:ButtonExit" => {
                host.pause_prompt = Some(Prompt::Exit)
            }
            "QuitNoSave.wnd:ButtonRestart" | "QuitMenu.wnd:ButtonRestart" => {
                host.pause_prompt = Some(
                    if matches!(
                        self.game_logic.game_mode(),
                        GameMode::Lan | GameMode::Multiplayer | GameMode::Internet
                    ) {
                        Prompt::Surrender
                    } else {
                        Prompt::Restart
                    },
                );
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inactive_players_cannot_surrender_and_replay_exit_names_the_recording() {
        let label = |_: &str, fallback: &str| fallback.to_owned();
        let page = pause_screen(GameMode::Lan, true, false, None, label);
        assert!(page.controls.iter().any(|control| matches!(control,
            MenuControl::Action { text, enabled: false, .. } if text == "Surrender")));
        let replay = pause_screen(GameMode::Replay, true, false, Some(Prompt::Exit), label);
        assert!(
            matches!(replay.controls.first(), Some(MenuControl::ScreenTitle(title)) if title == "Stop replay")
        );
    }

    #[test]
    fn pause_and_confirmations_need_no_windows() {
        for mode in [
            GameMode::Replay,
            GameMode::Lan,
            GameMode::Skirmish,
            GameMode::SinglePlayer,
        ] {
            let page = pause_screen(mode, true, true, None, |_, fallback| fallback.to_owned());
            assert_eq!(
                page.controls.len(),
                if matches!(mode, GameMode::Replay | GameMode::Lan) {
                    4
                } else {
                    5
                }
            );
            assert!(
                matches!(page.controls.last(),Some(MenuControl::Action{action:MenuAction::Press(id),..}) if id.ends_with(":ButtonReturn"))
            );
            let dialog = pause_screen(mode, true, true, Some(Prompt::Exit), |_, fallback| {
                fallback.to_owned()
            });
            assert_eq!(dialog.controls.len(), 4);
        }
    }
}
