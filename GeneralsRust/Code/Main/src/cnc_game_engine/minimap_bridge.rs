//! A press on the radar becomes a camera move or an order (`LeftHUDInput`,
//! ControlBarCallback.cpp).

use super::*;

/// A press on the radar chart, in window points.
#[derive(Debug, Clone, Copy)]
pub(super) struct RadarPress {
    pub(super) position: [i32; 2],
    pub(super) origin: [i32; 2],
    pub(super) size: [i32; 2],
    pub(super) right_button: bool,
}

/// What a press on the radar does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RadarAction {
    Pan,
    Order,
}

impl RadarPress {
    /// The right and bottom edges belong to the next pixel.
    fn is_inside_chart(&self) -> bool {
        (0..2).all(|axis| {
            let offset = i64::from(self.position[axis]) - i64::from(self.origin[axis]);
            (0..i64::from(self.size[axis])).contains(&offset)
        })
    }
}

/// With units selected, one mouse button orders them and the other moves the
/// camera. The alternate mouse setup swaps the two.
fn orders_selection(right_button: bool, alternate_mouse: bool, selection_empty: bool) -> bool {
    !selection_empty && right_button == alternate_mouse
}

impl CnCGameEngine {
    #[cfg(gpui_menu_native)]
    pub(super) fn native_radar_observer(&self) -> bool {
        self.presentation_or_boot_in_replay_game()
            || self.game_logic.local_player_id()
                .and_then(|id| self.game_logic.get_player(id))
                .is_some_and(|p| p.is_observer)
    }

    /// Returns whether the press moves the camera.
    #[cfg(gpui_menu_native)]
    pub(super) fn native_minimap_input(&mut self, press: RadarPress, dragging: bool) -> bool {
        if !self.native_bar_visible() || !self.lookat_input_enabled() || !press.is_inside_chart() {
            return false;
        }
        // Observers can select another player's units to inspect them. Such
        // selections must never turn a camera gesture into an order.
        let pan = dragging
            || self.native_radar_observer()
            || !orders_selection(
                press.right_button,
                self.pointer.use_alternate_mouse,
                self.ui_selected_ids(self.current_player_id).is_empty(),
            );
        let [left, top] = press.origin;
        let [width, height] = press.size;
        self.render.render_pipeline.update_minimap_screen_rect(
            Vec2::new(left as f32, top as f32),
            Vec2::new(width as f32, height as f32),
        );
        // The chart is mirrored horizontally. Undo that before the renderer
        // maps the point to the world and checks what the player has explored.
        let [x, y] = press.position;
        let x = left + width - 1 - (x - left);
        let action = if pan { RadarAction::Pan } else { RadarAction::Order };
        self.handle_minimap_interaction(Vec2::new(x as f32, y as f32), action);
        if !dragging && let Some(ui) = self.control.game_client.in_game_ui_subsystem_mut() {
            ui.set_attack_move_to_mode(false);
        }
        pan
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mouse_setup_decides_which_button_orders_the_selection() {
        let (left, right) = (false, true);
        assert!(orders_selection(left, false, false));
        assert!(!orders_selection(right, false, false));
        assert!(!orders_selection(left, true, false));
        assert!(orders_selection(right, true, false));
        assert!(!orders_selection(left, false, true), "without a selection the camera moves");
    }

    #[test]
    fn presses_outside_the_chart_are_ignored() {
        let press = RadarPress {
            position: [173, 594],
            origin: [7, 443],
            size: [167, 152],
            right_button: false,
        };
        assert!(press.is_inside_chart());
        assert!(!RadarPress { position: [174, 594], ..press }.is_inside_chart());
        assert!(!RadarPress { position: [173, 595], ..press }.is_inside_chart());
    }
}
