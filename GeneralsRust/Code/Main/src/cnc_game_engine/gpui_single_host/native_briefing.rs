use super::*;

impl GeneralsGpuiHostView {
    pub(super) fn native_briefing(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let (panel, [x, y, width, height]) = self.engine.as_mut()?.briefing_card(window)?;
        let close = div()
            .id("dismiss-communicator")
            .absolute()
            .left(px(x as f32))
            .top(px(y as f32))
            .w(px(width as f32))
            .h(px(height as f32))
            .cursor_pointer()
            .hover(|d| d.bg(rgba(0xffffff22)))
            .on_click(cx.listener(|view, _, window, cx| {
                if let Some(engine) = view.engine.as_mut() {
                    engine.dismiss_communicator();
                }
                view.game_focus.focus(window, cx);
                cx.stop_propagation();
                cx.notify();
            }));
        let mut layer = div()
            .absolute()
            .inset_0()
            .occlude()
            .cursor_default()
            .bg(rgba(0x01081488))
            .child(panel.child(close))
            .on_mouse_move(|_, _, cx| cx.stop_propagation())
            .on_scroll_wheel(|_, _, cx| cx.stop_propagation())
            .on_pinch(|_, _, cx| cx.stop_propagation());
        for button in [MouseButton::Left, MouseButton::Right, MouseButton::Middle] {
            layer = layer
                .on_mouse_down(button, |_, _, cx| cx.stop_propagation())
                .on_mouse_up(button, |_, _, cx| cx.stop_propagation());
        }
        Some(layer.into_any_element())
    }
}
