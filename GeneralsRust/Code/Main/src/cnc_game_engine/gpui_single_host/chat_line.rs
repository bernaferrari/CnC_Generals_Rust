//! The line of chat being typed, above the control bar.
use super::*;

const WIDTH: f32 = 560.;

impl GeneralsGpuiHostView {
    pub(super) fn chat_line(&self, window: &Window) -> Option<gpui::Div> {
        let engine = self.engine.as_ref()?;
        let chat = &engine.control.chat_entry;
        if !chat.is_open() {
            return None;
        }
        let width = f32::from(window.viewport_size().width);
        let (left, right, floor) = match engine.side_layout(window) {
            Some(side) if side.left => (side.width, 0., 0.),
            Some(side) => (0., side.width, 0.),
            None => (0., 0., engine.control.control_bar.native_panel_height(width)),
        };
        let (before, after) = chat.text();
        let line = div()
            .w(px(WIDTH.min(width - left - right)))
            .px(px(12.)).py(px(6.)).flex().items_center().gap(px(8.)).overflow_hidden()
            .rounded(px(3.)).bg(rgba(0x061017e6)).border_1().border_color(rgba(0x3a5566ff))
            .text_size(px(15.)).text_color(rgba(0xf4fafdff)).whitespace_nowrap()
            .child(div().flex_none().text_color(rgba(0xffb84dff)).child(chat.target().label()))
            // The caret stays in view when the line is longer than its box.
            .child(div().flex_1().min_w_0().flex().overflow_hidden()
                .when(before.chars().count() > 60, |line| line.justify_end())
                .child(div().flex_none().child(before.to_owned()))
                .child(div().flex_none().w(px(2.)).h(px(18.)).bg(rgba(0xf4fafdff)))
                .child(div().flex_none().child(after.to_owned())));
        Some(div().absolute().left(px(left)).right(px(right)).bottom(px(floor + 24.))
            .flex().justify_center().child(line))
    }
}
