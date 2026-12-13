//! Hit testing uses the same logical rectangle as the painted radar. The
//! receiving minimap bridge owns camera movement and command dispatch.
use super::*;
use crate::cnc_game_engine::gpui_menu_host::radar::Radar;
use game_client::gui::control_bar::{
    HostControlBarInputProvenance, HostMinimapInteraction, HostMinimapMouseButton,
};

impl GeneralsGpuiHostView {
    fn radar_input(
        &mut self,
        window: &Window,
        position: gpui::Point<gpui::Pixels>,
        button: MouseButton,
        dragging: bool,
    ) {
        let Some(engine) = self.engine.as_mut() else {
            return;
        };
        let mapped = match button {
            MouseButton::Left => HostMinimapMouseButton::Left,
            MouseButton::Right => HostMinimapMouseButton::Right,
            _ => return,
        };
        let [w, h] = Radar::native_size(window);
        let top = f32::from(window.viewport_size().height) - h as f32;
        let x = f32::from(position.x).floor() as i32;
        let y = (f32::from(position.y) - top).floor() as i32;
        if !self.radar.native_hit(x, y) {
            return;
        }
        // Use the inner map panel, excluding the one-point border. The
        // receiving renderer accounts for map aspect ratio exactly once.
        let interaction = HostMinimapInteraction {
            screen_position: [x, y + top as i32],
            screen_top_left: [1, top as i32 + 1],
            screen_size: [w - 2, h - 2],
            button: mapped,
            alternate_mouse: engine.use_alternate_mouse,
            input_provenance: HostControlBarInputProvenance::InjectedOrUnknown,
        };
        if engine.native_minimap_input(interaction, dragging) {
            self.radar.pan_button = Some(button);
        }
    }

    pub(super) fn native_radar(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        if !self.engine.as_ref()?.native_bar_visible() {
            return None;
        }
        let [w, h] = Radar::native_size(window);
        let panel = div()
            .absolute()
            .left_0()
            .bottom_0()
            .w(px(w as f32))
            .h(px(h as f32))
            .overflow_hidden()
            .bg(gpui::rgb(0x071321));
        let panel = if self.radar.is_empty() {
            panel
                .flex()
                .items_center()
                .justify_center()
                .text_xs()
                .text_color(gpui::rgb(0x8faabd))
                .child("RADAR OFFLINE")
        } else {
            self.radar.paint(panel, 1., 1.)
        };
        let mut panel = panel
            .id("native-radar")
            .occlude()
            .cursor_default()
            .on_mouse_move(cx.listener(|view, ev: &gpui::MouseMoveEvent, window, cx| {
                if view.hand.anchor.is_some() || !view.held_buttons.is_empty() {
                    return;
                }
                cx.stop_propagation();
                if let Some(button) = view.radar.pan_button
                    && ev.pressed_button == Some(button)
                {
                    view.radar_input(window, ev.position, button, true);
                } else {
                    view.radar.pan_button = None;
                }
            }))
            .on_scroll_wheel(|_, _, cx| cx.stop_propagation())
            .on_pinch(|_, _, cx| cx.stop_propagation());
        for button in [MouseButton::Left, MouseButton::Right, MouseButton::Middle] {
            panel = panel
                .on_mouse_down(
                    button,
                    cx.listener(move |view, ev: &gpui::MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        view.game_focus.focus(window, cx);
                        if view.hand.anchor.is_none() && view.held_buttons.is_empty() {
                            view.radar.pan_button = None;
                            view.radar_input(window, ev.position, button, false);
                        }
                    }),
                )
                .on_mouse_up(
                    button,
                    cx.listener(move |view, _: &gpui::MouseUpEvent, _, cx| {
                        if view.held_buttons.is_empty() && view.hand.anchor.is_none() {
                            cx.stop_propagation();
                        }
                        view.radar.pan_button = None;
                    }),
                )
                .on_mouse_up_out(
                    button,
                    cx.listener(move |view, _: &gpui::MouseUpEvent, _, _| {
                        if view.radar.pan_button == Some(button) {
                            view.radar.pan_button = None;
                        }
                    }),
                );
        }
        Some(panel.into_any_element())
    }
}
