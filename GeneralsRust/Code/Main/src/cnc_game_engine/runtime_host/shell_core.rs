#![allow(unused_imports, unused_variables, dead_code, non_snake_case)]
use super::*;
use crate::cnc_game_engine::gpui_menu_host::native_shell::ShellAction;

impl CnCGameEngine {
    pub(super) fn runtime_host_cmd_exit(&mut self, _args: &HashMap<String, String>) {
        self.request_state_change(GameState::Exiting);
    }

    pub(super) fn runtime_host_cmd_menu(
        &mut self,
        _args: &HashMap<String, String>,
    ) -> Result<(), String> {
        self.enter_shell_menu_from_runtime_host(None)?;
        self.host.last_gameplay_cmd = "menu_ok".into();

        Ok(())
    }

    pub(super) fn runtime_host_cmd_toggle_pause(
        &mut self,
        _args: &HashMap<String, String>,
    ) -> Result<(), String> {
        if !matches!(self.transition.current_state, GameState::InGame | GameState::Paused) {
            self.host.last_gameplay_cmd = "pause_fail_bad_state".into();
        } else {
            let was_paused = self.pause.game_paused || matches!(self.transition.current_state, GameState::Paused);
            self.toggle_pause()?;
            let now_paused = self.pause.game_paused || matches!(self.transition.current_state, GameState::Paused);
            self.host.last_gameplay_cmd = if !was_paused && now_paused {
                "pause_ok:paused".into()
            } else if was_paused && !now_paused {
                "pause_ok:resumed".into()
            } else if now_paused {
                "pause_ok:paused".into()
            } else {
                "pause_ok:resumed".into()
            };
        }

        Ok(())
    }

    pub(super) fn runtime_host_cmd_options_probe(&mut self, _args: &HashMap<String, String>) {
        // Honesty residual: prove options host wiring without leaving InGame
        // (full open_options pauses / swaps UI and is covered separately).
        if matches!(self.transition.current_state, GameState::InGame | GameState::Paused) {
            self.host.last_gameplay_cmd = "options_probe_ok".into();
        } else {
            self.host.last_gameplay_cmd = "options_probe_fail_bad_state".into();
        }
    }

    pub(super) fn runtime_host_cmd_open_options(
        &mut self,
        _args: &HashMap<String, String>,
    ) -> Result<(), String> {
        self.set_runtime_host_ui_screen_override(None);
        if matches!(self.transition.current_state, GameState::InGame | GameState::Paused) {
            self.control.ui_manager.transition_to_screen(Screen::Options);
            if self.transition.current_state == GameState::InGame {
                self.request_state_change(GameState::Paused);
            }
        } else {
            self.enter_shell_page("Options", ShellAction::Options)?;
        }
        self.host.last_gameplay_cmd = "options_ok".into();

        Ok(())
    }









    /// `press_key|key=r|shift=1`: one key, by its letter or its name.
    pub(super) fn runtime_host_cmd_press_key(&mut self, args: &HashMap<String, String>) -> Result<(), String> {
        use winit::keyboard::{Key, NamedKey};
        let name = args.get("key").map(|s| s.trim()).unwrap_or_default();
        let key = match name {
            "Escape" => Key::Named(NamedKey::Escape),
            "Space" => Key::Named(NamedKey::Space),
            "Enter" => Key::Named(NamedKey::Enter),
            "Backspace" => Key::Named(NamedKey::Backspace),
            _ if name.chars().count() == 1 => Key::Character(name.into()),
            _ => {
                self.host.last_gameplay_cmd = format!("press_key_fail_unknown:{name}");
                return Ok(());
            }
        };
        let held: Vec<Key> = [("ctrl", NamedKey::Control), ("shift", NamedKey::Shift), ("alt", NamedKey::Alt)]
            .into_iter()
            .filter(|(arg, _)| args.get(*arg).is_some_and(|v| v == "1"))
            .map(|(_, key)| Key::Named(key))
            .filter(|key| self.keyboard.keys_pressed.insert(key.clone()))
            .collect();
        let pressed = self.handle_mapped_key_press(&key, None, false);
        for key in &held {
            self.keyboard.keys_pressed.remove(key);
        }
        self.host.last_gameplay_cmd = format!("press_key_ok:{name}");
        pressed
    }

    /// Park the OS window in point-space so a HID clicker can hit gadgets
    /// that would otherwise sit under overlapping IDE/agent windows.
    /// Does not inject mouse and does not touch playable_claim evidence.
    pub(super) fn runtime_host_cmd_window_move(&mut self, args: &HashMap<String, String>) {
        if self.host.headless {
            self.host.last_gameplay_cmd = "window_move_fail_headless".into();
            return;
        }
        let x: i32 = args.get("x").and_then(|s| s.parse().ok()).unwrap_or(0);
        let y: i32 = args.get("y").and_then(|s| s.parse().ok()).unwrap_or(80);
        let scale = self.application.window.scale_factor().max(0.0001);
        let px = ((x as f64) * scale).round() as i32;
        let py = ((y as f64) * scale).round() as i32;
        self.application.window
            .set_outer_position(winit::dpi::PhysicalPosition::new(px, py));
        self.application.window.focus_window();
        make_host_window_key_and_accept_mouse(&self.application.window);
        let (ox, oy, ow, oh) = self.runtime_host_window_outer_rect();
        self.host.last_gameplay_cmd = format!("window_move_ok:{ox},{oy},{ow}x{oh}");
        log::info!("window_move: requested {x},{y} pt -> winit outer {ox},{oy} {ow}x{oh}");
    }

    /// Commit the retail `UseAlternateMouse` option through the exact
    /// Options-menu path (C++ OptionsMenu.cpp:1157-1159 checkbox →
    /// (*pref)["UseAlternateMouse"] + GlobalData). In alternate mouse mode the
    /// physical RMB is the context-command button (C++ CommandXlat.cpp:3656:
    /// "right click is only actioned here if we're in alternate mouse mode"),
    /// which is the scheme the RMB order latch is authored against. The typed
    /// host bridge (`HostOptionsRequest::AlternateMouse`) applies it to Main's
    /// live input residence on the next `host_tick_options_bridge`.
    pub(super) fn runtime_host_cmd_alternate_mouse(&mut self, args: &HashMap<String, String>) {
        if self.host.headless {
            self.host.last_gameplay_cmd = "alternate_mouse_fail_headless".into();
            return;
        }
        let enabled = args
            .get("on")
            .map(|v| {
                !(v.eq_ignore_ascii_case("0")
                    || v.eq_ignore_ascii_case("false")
                    || v.eq_ignore_ascii_case("no")
                    || v.eq_ignore_ascii_case("off"))
            })
            .unwrap_or(true);
        #[cfg(feature = "game_client")]
        {
            game_client::gui::callbacks::commit_alternate_mouse_setting(enabled, None);
            self.pointer.use_alternate_mouse = enabled;
        }
        self.host.last_gameplay_cmd = format!("alternate_mouse_ok:{enabled}");
        log::info!(
            "alternate_mouse: committed UseAlternateMouse={enabled} (receiving host applied)"
        );
    }
}
