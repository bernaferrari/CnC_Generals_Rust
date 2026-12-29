//! Cards at the top of the battlefield: the next air drop, and bases laid
//! open. A click takes the camera there.
use super::*;
use crate::presentation_frame::notices::{DropNotice, DropState, Side};
use crate::game_logic::air_drops::CIRCLE;
use glam::Vec3;
use gpui::{FontWeight, ObjectFit, RenderImage, img, relative};
use std::sync::Arc;

const AMBER: u32 = 0xffb84dff;
const CALM: u32 = 0x9fc3d6ff;
const ALARM: u32 = 0xff6a4dff;

fn paint(side: &Side) -> u32 {
    let (r, g, b) = side.color;
    // Dark player colours would vanish on the dark card.
    let lift = |c: u8| u32::from(c) / 2 + 127;
    (lift(r) << 24) | (lift(g) << 16) | (lift(b) << 8) | 0xff
}

/// Who, and what he does: "You take it", "China takes it".
fn deed(side: &Side, you: &str, they: &str) -> String {
    if side.local { format!("You {you}") } else { format!("{} {they}", side.name) }
}

/// Title, colour, and how much of the bar is filled.
fn progress(state: &DropState) -> (String, u32, Option<f32>) {
    match state {
        DropState::Coming(0) => ("Coming down".into(), AMBER, None),
        DropState::Coming(seconds) => (format!("Air drop in {}:{:02}", seconds / 60, seconds % 60), AMBER, None),
        DropState::Waiting => ("Hold the circle to take it".into(), AMBER, Some(0.)),
        DropState::Contested => ("Air drop contested".into(), ALARM, None),
        DropState::Held { by, share } => (deed(by, "are taking the drop", "is taking the drop"), paint(by), Some(*share)),
        DropState::Taken(Some(by)) => (deed(by, "took the drop", "took the drop"), paint(by), Some(1.)),
        DropState::Taken(None) => ("Air drop lost".into(), CALM, None),
    }
}

/// What is to be read at a glance: the prize first, then how it stands.
struct Card { title: String, detail: String, tone: u32, share: Option<f32>, art: Option<Arc<RenderImage>>, at: Vec3 }

/// The prize in words.
fn prize(engine: &CnCGameEngine, notice: &DropNotice) -> String {
    if notice.money > 0 { return format!("${},{:03} cash", notice.money / 1_000, notice.money % 1_000); }
    let name = engine.hud_template_label(&notice.template);
    if notice.count > 1 { format!("{} × {name}", notice.count) } else { name }
}

impl Card {
    fn draw(&self) -> gpui::Div {
        let tone = self.tone;
        div().relative().overflow_hidden().flex().items_center().gap(px(10.)).pl(px(12.)).pr(px(14.)).py(px(6.))
            .rounded(px(3.)).bg(rgba(0x061017e6)).border_1().border_color(rgba(0x3a5566ff)).shadow_lg()
            .child(div().absolute().left_0().top_0().bottom_0().w(px(4.)).bg(rgba(tone)))
            .children(self.art.clone().map(|art| div().flex_none().w(px(50.)).h(px(40.)).rounded(px(3.)).overflow_hidden()
                .child(img(art).size_full().object_fit(ObjectFit::Cover))))
            .child(div().flex().flex_col().whitespace_nowrap()
                .child(div().text_size(px(17.)).font_weight(FontWeight::BOLD).text_color(rgba(0xf4fafdff)).child(self.title.clone()))
                .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(rgba(tone)).child(self.detail.clone())))
            .children(self.share.map(|share| div().absolute().left_0().bottom_0().h(px(4.)).w(relative(share)).bg(rgba(tone))))
    }
}

impl CnCGameEngine {
    /// Where a place shows in the window, if it lies well inside the picture.
    fn place_in_window(&self, at: Vec3, window: &Window, (left, right): (f32, f32)) -> Option<(f32, f32)> {
        let camera = self.displayed_camera();
        let q = camera.projection_matrix * self.displayed_view_matrix() * at.extend(1.);
        if !q.is_finite() || q.w <= 0. || q.z < 0. || q.z > q.w { return None; }
        let (dw, dh) = camera.viewport.display_size();
        if dw == 0 || dh == 0 { return None; }
        let (x, y, w, h) = camera.viewport.pixel_rect();
        let (width, height) = (f32::from(window.viewport_size().width), f32::from(window.viewport_size().height));
        let cx = (x + w * 0.5 * (1. + q.x / q.w)) * width / dw as f32;
        let cy = (y + h * 0.5 * (1. - q.y / q.w)) * height / dh as f32;
        let floor = if left + right > 0. { height } else { height - self.control.control_bar.native_panel_height(width) };
        (cx > left + 130. && cx < width - right - 130. && cy > 70. && cy < floor - 20.).then_some((cx, cy))
    }
}

impl GeneralsGpuiHostView {
    pub(super) fn native_notices(&mut self, window: &Window, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let engine = self.engine.as_mut()?;
        let frame = engine.last_presentation_frame.as_ref()?;
        let notices = &frame.messages.notices;
        if notices.drop.is_none() && notices.bases.is_empty() || frame.captions.cinematic_letterbox || frame.match_info.match_over { return None; }
        let mut cards = Vec::new();
        for base in &notices.bases {
            let left = match base.buildings {
                0 => "No buildings left".to_owned(),
                1 => "1 building left".to_owned(),
                n => format!("{n} buildings left"),
            };
            cards.push(Card { title: format!("{} is exposed", base.of.name), detail: left, tone: paint(&base.of), share: None, art: None, at: base.at });
        }
        let edges = engine.side_layout(window).map_or((0., 0.), |s| if s.left { (s.width, 0.) } else { (0., s.width) });
        let mut on_site = None;
        if let Some(drop) = notices.drop.clone() {
            let art = drop.art.as_ref().and_then(|name| engine.promotion_artwork(name, &mut true));
            let (detail, tone, share) = progress(&drop.state);
            let card = Card { title: prize(engine, &drop), detail, tone, share, art, at: drop.at };
            // On the near edge of the circle, where it covers neither the crate
            // nor the parachute. Out of view it is at the top.
            let near = engine.displayed_view_matrix().inverse().z_axis.truncate().with_y(0.).normalize_or_zero();
            match engine.place_in_window(drop.at + near * CIRCLE, window, edges) {
                Some(place) => on_site = Some((place, card)),
                None => cards.push(card),
            }
        }
        let epoch = engine.render.host_direct_visual_world_epoch;
        // Orders go through the one on the ground as if it were not there.
        let on_site = on_site.map(|((x, y), card)| {
            div().absolute().left(px(x.round() - 200.)).top(px(y.round() - 28.)).w(px(400.)).flex().justify_center().child(card.draw())
        });
        Some(div().absolute().inset_0().children(on_site)
            .child(div().absolute().top(px(56.)).left(px(edges.0)).right(px(edges.1)).flex().flex_col().items_center().gap(px(6.))
                .children(cards.into_iter().enumerate().map(|(i, card)| {
                    let at = card.at;
                    card.draw().id(("match-notice", i)).occlude().cursor_pointer()
                        .hover(|s| s.border_color(rgba(0xd6e6f0ff)))
                        .on_click(cx.listener(move |view, _, _, cx| {
                            if let Some(e) = view.engine.as_mut() && e.render.host_direct_visual_world_epoch == epoch && e.native_bar_visible() {
                                e.modern_focus_group(at);
                                cx.notify();
                            }
                        }))
                }))).into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drop_reads_as_a_countdown_then_as_a_fight() {
        let china = Side { name: "China".into(), color: (255, 0, 0), local: false };
        let me = Side { local: true, ..china.clone() };
        assert_eq!(progress(&DropState::Coming(65)).0, "Air drop in 1:05");
        assert_eq!(progress(&DropState::Held { by: china.clone(), share: 0.5 }).0, "China is taking the drop");
        assert_eq!(progress(&DropState::Held { by: me, share: 0.5 }).2, Some(0.5));
        assert_eq!(progress(&DropState::Contested).2, None);
        assert_ne!(paint(&Side { color: (0, 0, 0), ..china }), 0xff, "black still shows on the dark card");
    }
}
