#![allow(unused_imports, unused_variables, dead_code, non_snake_case)]
use super::*;



impl CnCGameEngine {

    /// Tells the client's mouse where the pointer is.
    #[cfg(feature = "game_client")]
    pub(in crate::cnc_game_engine) fn inject_game_client_mouse_move(
        &mut self,
        x: f32,
        y: f32,
    ) {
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

    /// Tells the client's mouse about a button press or release.
    #[cfg(feature = "game_client")]
    pub(in crate::cnc_game_engine) fn inject_game_client_mouse_button(
        &mut self,
        button: MouseButton,
        pressed: bool,
    ) {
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
