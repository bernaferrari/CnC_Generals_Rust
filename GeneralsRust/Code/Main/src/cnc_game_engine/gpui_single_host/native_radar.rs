//! Hit testing uses the same logical rectangle as the painted radar. The
//! receiving minimap bridge owns camera movement and command dispatch.
use super::*;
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
        let [left, top, w, h] = engine.native_radar_rect(window);
        let x = (f32::from(position.x) - left).floor() as i32;
        let y = (f32::from(position.y) - top).floor() as i32;
        if !self.radar.native_hit(x, y) {
            return;
        }
        // Use the inner map panel, excluding the one-point border. The
        // receiving renderer accounts for map aspect ratio exactly once.
        let interaction = HostMinimapInteraction {
            screen_position: [x + left as i32, y + top as i32],
            screen_top_left: [left as i32 + 1, top as i32 + 1],
            screen_size: [w as i32 - 2, h as i32 - 2],
            button: mapped,
            alternate_mouse: engine.pointer.use_alternate_mouse,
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
        let engine = self.engine.as_ref()?;
        if !engine.native_bar_visible() {
            return None;
        }
        let [left, top, w, h] = engine.native_radar_rect(window);
        let panel = div()
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(w))
            .h(px(h))
            .overflow_hidden()
            .rounded(px(8.))
            .bg(gpui::rgb(0x0c1a22));
        let panel = if self.radar.is_empty() {
            panel
                .flex()
                .items_center()
                .justify_center()
                .flex_col()
                .gap(px(6.))
                .child(
                    div()
                        .size(px(9.))
                        .rounded_full()
                        .border_1()
                        .border_color(rgba(0x6f8f9c80))
                        .bg(rgba(0x0a1a2200)),
                )
                .child(
                    div()
                        .text_xs()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(rgba(0x7f9cabcc))
                        .child("RADAR OFFLINE"),
                )
        } else {
            self.radar.paint(panel, 1., 1.)
        };
        let panel = panel.child(
            div()
                .absolute()
                .inset_0()
                .rounded(px(8.))
                .border_1()
                .border_color(rgba(0xd6e6f030)),
        );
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
