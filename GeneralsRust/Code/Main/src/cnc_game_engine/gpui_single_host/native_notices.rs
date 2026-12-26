//! Cards at the top of the battlefield: the next air drop, and bases laid
//! open. A click takes the camera there.
use super::*;
use crate::presentation_frame::notices::{DropNotice, DropState, Side};
use gpui::{FontWeight, relative};

const AMBER: u32 = 0xffb84dff;
const CALM: u32 = 0x9fc3d6ff;
const ALARM: u32 = 0xff6a4dff;

fn paint(side: &Side) -> u32 {
    let (r, g, b) = side.color;
    // Dark player colours would vanish on the dark card.
    let lift = |c: u8| u32::from(c) * 3 / 4 + 64;
    (lift(r) << 24) | (lift(g) << 16) | (lift(b) << 8) | 0xff
}

/// Who, and what he does: "You take it", "China takes it".
fn deed(side: &Side, you: &str, they: &str) -> String {
    if side.local { format!("You {you}") } else { format!("{} {they}", side.name) }
}

/// Title, colour, and how much of the bar is filled.
fn progress(state: &DropState) -> (String, u32, Option<f32>) {
    match state {
        DropState::Coming(seconds) => (format!("Air drop in {}:{:02}", seconds / 60, seconds % 60), AMBER, None),
        DropState::Waiting => ("Air drop landed: hold the ground".into(), AMBER, Some(0.)),
        DropState::Contested => ("Air drop contested".into(), ALARM, None),
        DropState::Held { by, share } => (deed(by, "are taking the drop", "is taking the drop"), paint(by), Some(*share)),
        DropState::Taken(Some(by)) => (deed(by, "took the drop", "took the drop"), paint(by), Some(1.)),
        DropState::Taken(None) => ("Air drop lost".into(), CALM, None),
    }
}

impl GeneralsGpuiHostView {
    fn prize(engine: &CnCGameEngine, notice: &DropNotice) -> String {
        if notice.money > 0 { return format!("${}", notice.money); }
        let name = engine.hud_template_label(&notice.template);
        if notice.count > 1 { format!("{} veterans: {name}", notice.count) } else { name }
    }

    pub(super) fn native_notices(&self, window: &Window, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let engine = self.engine.as_ref()?;
        let frame = engine.last_presentation_frame.as_ref()?;
        let notices = &frame.notices;
        if notices.drop.is_none() && notices.bases.is_empty() || frame.cinematic_letterbox || frame.match_over { return None; }
        let mut cards = Vec::new();
        for base in &notices.bases {
            let left = match base.buildings {
                0 => "No buildings left".to_owned(),
                1 => "1 building left".to_owned(),
                n => format!("{n} buildings left"),
            };
            cards.push((format!("{} is exposed", base.of.name), left, paint(&base.of), None, base.at));
        }
        if let Some(drop) = &notices.drop {
            let (title, tone, share) = progress(&drop.state);
            cards.push((title, Self::prize(engine, drop), tone, share, drop.at));
        }
        let epoch = engine.host_direct_visual_world_epoch;
        let (left, right) = engine.side_layout(window).map_or((0., 0.), |s| if s.left { (s.width, 0.) } else { (0., s.width) });
        Some(div().absolute().top(px(56.)).left(px(left)).right(px(right)).flex().flex_col().items_center().gap(px(6.))
            .children(cards.into_iter().enumerate().map(|(i, (title, detail, tone, share, at))| {
                div().id(("match-notice", i)).occlude().cursor_pointer().relative().overflow_hidden()
                    .flex().items_center().gap(px(10.)).pl(px(12.)).pr(px(14.)).py(px(6.))
                    .rounded(px(3.)).bg(rgba(0x061017e6)).border_1().border_color(rgba(0x3a5566ff)).shadow_lg()
                    .hover(|s| s.border_color(rgba(0xd6e6f0ff)))
                    .child(div().absolute().left_0().top_0().bottom_0().w(px(4.)).bg(rgba(tone)))
                    .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(rgba(tone)).child(title))
                    .child(div().text_size(px(14.)).text_color(rgba(0xe8f4faff)).child(detail))
                    .children(share.map(|share| div().absolute().left_0().bottom_0().h(px(3.)).w(relative(share)).bg(rgba(tone))))
                    .on_click(cx.listener(move |view, _, _, cx| {
                        if let Some(e) = view.engine.as_mut() && e.host_direct_visual_world_epoch == epoch && e.native_bar_visible() {
                            e.modern_focus_group(at);
                            cx.notify();
                        }
                    }))
            })).into_any_element())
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
