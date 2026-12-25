use super::*;
use crate::gui::callbacks::control_bar_callbacks::ControlBarViewport;
use crate::gui::control_bar::ControlBar;
use crate::gui::game_window::WindowMessage;
use crate::gui::window_manager::ControlBarInputContext;
struct Viewport;
impl ControlBarViewport for Viewport {
    fn display_size(&self) -> (u32, u32) {
        (800, 600)
    }
    fn set_height_px(&mut self, _: i32) {}
}
