//! The bar under the last moments of the match while they are watched again.
use super::*;

#[derive(Clone, Copy)]
enum Act { Pause, Film, Back }

impl GeneralsGpuiHostView {
    pub(super) fn last_moments(&self, window: &Window, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let shown = self.engine.as_ref()?.rewind_shown()?;
        let width = 420_f32.min(f32::from(window.viewport_size().width) - 24.);
        let button = |id: &'static str, label: &'static str, key: &'static str, accent: bool, act: Act| {
            div().id(id).flex().items_center().gap(px(6.)).px(px(10.)).h(px(28.)).rounded(px(4.)).cursor_pointer()
                .bg(rgba(if accent { 0xc4974bff } else { 0x1c3854ff }))
                .text_color(rgba(if accent { 0x091625ff } else { 0xe5f3ffff }))
                .hover(move |s| s.bg(rgba(if accent { 0xffda90ff } else { 0x315f87ff })))
                .child(label).child(div().text_size(px(10.)).opacity(0.65).child(key))
                .on_click(cx.listener(move |view, _, _, cx| {
                    let Some(engine) = view.engine.as_mut() else { return };
                    match act { Act::Pause => engine.rewind_pause(), Act::Film => engine.rewind_film(), Act::Back => engine.rewind_back() }
                    cx.notify();
                }))
        };
        let row = div().flex().items_center().gap(px(6.));
        let row = if shown.filming {
            row.child(div().size(px(9.)).rounded_full().bg(rgba(0xff5a4cff)))
                .child(div().flex_1().child("Recording. Move the camera as you like."))
                .child(button("moments-back", "Cancel", "Esc", false, Act::Back))
        } else {
            row.child(button("moments-pause", if shown.over { "Again" } else if shown.paused { "Play" } else { "Pause" }, "Space", false, Act::Pause))
                .child(button("moments-film", "Record a clip", "Enter", true, Act::Film))
                .child(div().flex_1())
                .child(button("moments-back", "Back to the match", "Esc", false, Act::Back))
        };
        let share = (shown.at / shown.length.max(0.1)).clamp(0., 1.);
        Some(div().absolute().bottom(px(24.)).left_0().right_0().flex().justify_center().child(
            div().occlude().w(px(width)).flex().flex_col().gap(px(8.)).p(px(10.)).rounded(px(6.))
                .bg(rgba(0x061423f2)).border_1().border_color(rgba(0x5181a7cc)).text_size(px(12.)).text_color(rgba(0xe5f3ffff))
                .child(div().flex().items_center().gap(px(8.))
                    .child(div().flex_1().h(px(4.)).rounded_full().bg(rgba(0x27425aff))
                        .child(div().h_full().rounded_full().w(gpui::relative(share)).bg(rgba(0xa5dcffff))))
                    .child(div().flex_none().text_color(rgba(0xa9c2d3ff)).child(format!("{:.0} / {:.0} s", shown.at, shown.length))))
                .child(row)).into_any_element())
    }
}
