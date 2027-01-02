#![allow(unused_imports, unused_variables, dead_code, non_snake_case)]
use super::*;



impl CnCGameEngine {
    /// Feed Main-owned OS keyboard state into GameClient Keyboard device.
    /// Main still owns command translation / hotkeys.
    /// Via `host_inject_game_client_key`.
    #[cfg(feature = "game_client")]
    pub(in crate::cnc_game_engine) fn inject_game_client_key(
        &mut self,
        physical_key: &winit::keyboard::PhysicalKey,
        pressed: bool,
    ) {
        // Thin wrapper — OS key inject via host helper.
        self.host_inject_game_client_key(physical_key, pressed);
    }

    /// Host OS→GameClient key inject residual.
    #[cfg(feature = "game_client")]
    pub(in crate::cnc_game_engine) fn host_inject_game_client_key(
        &mut self,
        physical_key: &winit::keyboard::PhysicalKey,
        pressed: bool,
    ) {
        // Host OS key inject.
        if let Some(code) = Self::to_game_client_key_code(physical_key) {
            let _ = self.control.game_client.inject_keyboard_key(code, pressed);
        }
    }

    /// Map winit physical keys to GameClient KeyCode without sharing winit types across crates.
    #[cfg(feature = "game_client")]
    pub(in crate::cnc_game_engine) fn to_game_client_key_code(
        physical_key: &winit::keyboard::PhysicalKey,
    ) -> Option<game_client::input::KeyCode> {
        use game_client::input::KeyCode as Gk;
        use winit::keyboard::{KeyCode as Wk, PhysicalKey};
        let PhysicalKey::Code(code) = physical_key else {
            return None;
        };
        Some(match code {
            Wk::Escape => Gk::Escape,
            Wk::Enter | Wk::NumpadEnter => Gk::Enter,
            Wk::Space => Gk::Space,
            Wk::Tab => Gk::Tab,
            Wk::Backspace => Gk::Backspace,
            Wk::Delete => Gk::Delete,
            Wk::Home => Gk::Home,
            Wk::End => Gk::End,
            Wk::PageUp => Gk::PageUp,
            Wk::PageDown => Gk::PageDown,
            Wk::ArrowLeft => Gk::Left,
            Wk::ArrowRight => Gk::Right,
            Wk::ArrowUp => Gk::Up,
            Wk::ArrowDown => Gk::Down,
            Wk::ShiftLeft => Gk::LeftShift,
            Wk::ShiftRight => Gk::RightShift,
            Wk::ControlLeft => Gk::LeftCtrl,
            Wk::ControlRight => Gk::RightCtrl,
            Wk::AltLeft => Gk::LeftAlt,
            Wk::AltRight => Gk::RightAlt,
            Wk::KeyA => Gk::A,
            Wk::KeyB => Gk::B,
            Wk::KeyC => Gk::C,
            Wk::KeyD => Gk::D,
            Wk::KeyE => Gk::E,
            Wk::KeyF => Gk::F,
            Wk::KeyG => Gk::G,
            Wk::KeyH => Gk::H,
            Wk::KeyI => Gk::I,
            Wk::KeyJ => Gk::J,
            Wk::KeyK => Gk::K,
            Wk::KeyL => Gk::L,
            Wk::KeyM => Gk::M,
            Wk::KeyN => Gk::N,
            Wk::KeyO => Gk::O,
            Wk::KeyP => Gk::P,
            Wk::KeyQ => Gk::Q,
            Wk::KeyR => Gk::R,
            Wk::KeyS => Gk::S,
            Wk::KeyT => Gk::T,
            Wk::KeyU => Gk::U,
            Wk::KeyV => Gk::V,
            Wk::KeyW => Gk::W,
            Wk::KeyX => Gk::X,
            Wk::KeyY => Gk::Y,
            Wk::KeyZ => Gk::Z,
            Wk::Digit0 => Gk::Num0,
            Wk::Digit1 => Gk::Num1,
            Wk::Digit2 => Gk::Num2,
            Wk::Digit3 => Gk::Num3,
            Wk::Digit4 => Gk::Num4,
            Wk::Digit5 => Gk::Num5,
            Wk::Digit6 => Gk::Num6,
            Wk::Digit7 => Gk::Num7,
            Wk::Digit8 => Gk::Num8,
            Wk::Digit9 => Gk::Num9,
            Wk::F1 => Gk::F1,
            Wk::F2 => Gk::F2,
            Wk::F3 => Gk::F3,
            Wk::F4 => Gk::F4,
            Wk::F5 => Gk::F5,
            Wk::F6 => Gk::F6,
            Wk::F7 => Gk::F7,
            Wk::F8 => Gk::F8,
            Wk::F9 => Gk::F9,
            Wk::F10 => Gk::F10,
            Wk::F11 => Gk::F11,
            Wk::F12 => Gk::F12,
            Wk::Numpad0 => Gk::NumPad0,
            Wk::Numpad1 => Gk::NumPad1,
            Wk::Numpad2 => Gk::NumPad2,
            Wk::Numpad3 => Gk::NumPad3,
            Wk::Numpad4 => Gk::NumPad4,
            Wk::Numpad5 => Gk::NumPad5,
            Wk::Numpad6 => Gk::NumPad6,
            Wk::Numpad7 => Gk::NumPad7,
            Wk::Numpad8 => Gk::NumPad8,
            Wk::Numpad9 => Gk::NumPad9,
            Wk::NumpadAdd => Gk::NumPadAdd,
            Wk::NumpadSubtract => Gk::NumPadSubtract,
            Wk::NumpadMultiply => Gk::NumPadMultiply,
            Wk::NumpadDivide => Gk::NumPadDivide,
            Wk::NumpadDecimal => Gk::NumPadDecimal,
            Wk::Minus => Gk::Minus,
            Wk::Equal => Gk::Plus,
            Wk::BracketLeft => Gk::LeftBracket,
            Wk::BracketRight => Gk::RightBracket,
            Wk::Semicolon => Gk::Semicolon,
            Wk::Quote => Gk::Quote,
            Wk::Backquote => Gk::Grave,
            Wk::Backslash => Gk::Backslash,
            Wk::Slash => Gk::Slash,
            Wk::Comma => Gk::Comma,
            Wk::Period => Gk::Period,
            Wk::Insert => Gk::Insert,
            _ => return None,
        })
    }

    /// Feed Main-owned OS mouse state into GameClient Mouse device.
    /// Main still owns command translation; this keeps client device state honest
    /// for presentation-shell UI without dual OS event ownership.
    /// Via `host_inject_game_client_mouse_move`.
    #[cfg(feature = "game_client")]
    pub(in crate::cnc_game_engine) fn inject_game_client_mouse_move(&mut self, x: f32, y: f32) {
        // Thin wrapper — OS mouse move inject via host helper.
        self.host_inject_game_client_mouse_move(x, y);
    }

    /// Host OS→GameClient mouse-move inject residual.
    #[cfg(feature = "game_client")]
    pub(in crate::cnc_game_engine) fn host_inject_game_client_mouse_move(
        &mut self,
        x: f32,
        y: f32,
    ) {
        // Host OS mouse move inject.
        if let Some(mouse) = self.control.game_client.input_mouse_mut() {
            let _ = mouse.handle_mouse_move(x, y);
        }
    }

    /// Feed wheel state into this client's input device.
    #[cfg(feature = "game_client")]
    pub(in crate::cnc_game_engine) fn inject_game_client_mouse_scroll(&mut self, delta_y: f32) {
        if let Some(mouse) = self.control.game_client.input_mouse_mut() {
            let _ = mouse.handle_scroll_lines(delta_y);
        }
    }

    /// Via `host_inject_game_client_mouse_button`.
    #[cfg(feature = "game_client")]
    pub(in crate::cnc_game_engine) fn inject_game_client_mouse_button(
        &mut self,
        button: MouseButton,
        pressed: bool,
    ) {
        // Thin wrapper — OS mouse button inject via host helper.
        self.host_inject_game_client_mouse_button(button, pressed);
    }

    #[cfg(feature = "game_client")]
    pub(in crate::cnc_game_engine) fn receiving_tooltips_disabled(&self) -> bool {
        if self.pause.quit_menu_host_active || self.pause.popup_host_pause_owned {
            return true;
        }
        let frame = self.game_logic.try_host().map_or_else(
            || self.presentation_or_boot_logic_frame(),
            |world| world.timing.frame,
        );
        self.control.game_client
            .in_game_ui_subsystem()
            .map(|ui| ui.tooltips_disabled_at(frame))
            .unwrap_or(true)
    }



    /// Consume a disabled grid key rather than letting
    /// the same letter run an unrelated classic shortcut.
    #[cfg(gpui_menu_native)]
    pub(in crate::cnc_game_engine) fn activate_grid_command(&mut self, slot: usize) -> bool {
        use crate::cnc_game_engine::gpui_menu_host::GRID_KEYS;
        if !(1..=GRID_KEYS.len()).contains(&slot) || !self.modern_production_enabled() {
            return false;
        }
        if let Some(command) = self.control.control_bar.native_command(
            game_client::gui::control_bar::NativeCommandSlot::Grid(slot - 1),
        ) {
            self.activate_native_hud_command(&command);
        }
        return true;
    }

    /// Keyboard and pointer activation share stale-slot checks and the same
    /// modifier snapshot. No named window or synthetic click is involved.
    #[cfg(gpui_menu_native)]
    pub(in crate::cnc_game_engine) fn activate_native_hud_command(
        &mut self,
        command: &game_client::gui::control_bar::NativeCommand,
    ) -> bool {
        self.accepts_native_commands() && self.press_command_button(command, "GUICommandBarClick")
    }

    /// A letter presses the first visible button that marks it with `&`
    /// (`HotKey.cpp`).
    #[cfg(gpui_menu_native)]
    pub(in crate::cnc_game_engine) fn press_button_hotkey(&mut self, letter: &str) {
        if !self.accepts_native_commands() {
            return;
        }
        let commands: Vec<_> = self.control.control_bar.native_commands().collect();
        let Some(command) = commands.iter().find(|command| {
            let (text, _) = self.receiving_game_text(&command.button.text_label);
            hotkey(&text).is_some_and(|key| key.to_lowercase().eq(letter.chars().flat_map(char::to_lowercase)))
        }) else {
            return;
        };
        if command.enabled {
            self.press_command_button(command, "GUIClick");
        } else {
            self.play_receiving_ui_cue("GUIClickDisabled", None);
        }
    }

    #[cfg(gpui_menu_native)]
    fn accepts_native_commands(&self) -> bool {
        self.lookat_input_enabled()
            && self.transition.current_state == crate::cnc_game_engine::GameState::InGame
            && !self.control.game_client.quit_menu_visible()
            && !self.control.control_bar.get_science_state().is_visible
    }

    /// Host OS→GameClient mouse-button inject residual.
    #[cfg(feature = "game_client")]
    pub(in crate::cnc_game_engine) fn host_inject_game_client_mouse_button(
        &mut self,
        button: MouseButton,
        pressed: bool,
    ) {
        // Host OS mouse button inject.
        use game_client::input::mouse::MouseButton as GcMouseButton;
        use game_engine::common::clock::Instant;
        let gc_btn = match button {
            MouseButton::Left => GcMouseButton::Left,
            MouseButton::Right => GcMouseButton::Right,
            MouseButton::Middle => GcMouseButton::Middle,
            MouseButton::Back => GcMouseButton::Other(3),
            MouseButton::Forward => GcMouseButton::Other(4),
            MouseButton::Other(n) => GcMouseButton::Other(n),
        };
        if let Some(mouse) = self.control.game_client.input_mouse_mut() {
            let _ = mouse.handle_mouse_button(gc_btn, pressed, Instant::now());
        }
    }
}

/// The letter after `&` in a button's text.
#[cfg(gpui_menu_native)]
fn hotkey(text: &str) -> Option<char> {
    text.split_once('&')?.1.chars().next()
}
