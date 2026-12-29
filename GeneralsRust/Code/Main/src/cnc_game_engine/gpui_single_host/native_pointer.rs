//! What a click would do, beside the pointer. The system has no wrench or
//! hammer among its pointers, so the picture and the words travel with it.
use super::*;
use gpui::{FontWeight, PathBuilder, canvas, point, relative};

const WORK: u32 = 0xffcf72ff;
const CARE: u32 = 0x86e0a0ff;
const GO: u32 = 0x9fd6f2ff;
const CLOSED: u32 = 0x93adbaff;

/// Strokes in a square of side one.
pub(super) type Glyph = &'static [&'static [(f32, f32)]];
const WRENCH: Glyph = &[&[(0.12, 0.88), (0.58, 0.42)], &[(0.62, 0.08), (0.52, 0.22), (0.58, 0.42), (0.78, 0.48), (0.92, 0.38)]];
const HAMMER: Glyph = &[&[(0.14, 0.9), (0.6, 0.38)], &[(0.36, 0.14), (0.86, 0.62)], &[(0.46, 0.08), (0.92, 0.52), (0.8, 0.66), (0.34, 0.22), (0.46, 0.08)]];
const CROSS: Glyph = &[&[(0.5, 0.12), (0.5, 0.88)], &[(0.12, 0.5), (0.88, 0.5)]];
const DOOR: Glyph = &[&[(0.5, 0.1), (0.9, 0.1), (0.9, 0.9), (0.5, 0.9)], &[(0.08, 0.5), (0.62, 0.5)], &[(0.42, 0.28), (0.64, 0.5), (0.42, 0.72)]];
const FLAG: Glyph = &[&[(0.2, 0.92), (0.2, 0.08), (0.84, 0.28), (0.2, 0.52)]];
const CRATE: Glyph = &[&[(0.12, 0.2), (0.88, 0.2), (0.88, 0.86), (0.12, 0.86), (0.12, 0.2)], &[(0.12, 0.42), (0.88, 0.42)], &[(0.5, 0.2), (0.5, 0.42)]];

/// The words, their picture and colour, and how far the thing has come.
struct Deed {
    words: &'static str,
    glyph: Glyph,
    tone: u32,
    share: Option<f32>,
}

/// `builders` are at work on the target already.
fn deed(cursor: &str, built: f32, health: f32, builders: bool) -> Option<Deed> {
    let (words, glyph, tone, share) = match cursor {
        "ResumeConstruction" if builders => ("Already being built:", HAMMER, CLOSED, Some(built)),
        "ResumeConstruction" => ("Finish", HAMMER, WORK, Some(built)),
        "DoRepair" => ("Repair", WRENCH, WORK, Some(health)),
        "GetRepaired" => ("Get repaired at", WRENCH, CARE, None),
        "GetHealed" => ("Get healed at", CROSS, CARE, None),
        "EnterFriendly" => ("Enter", DOOR, GO, None),
        "Dock" => ("Collect from", CRATE, GO, None),
        "CaptureBuilding" => ("Capture", FLAG, GO, None),
        _ => return None,
    };
    Some(Deed { words, glyph, tone, share })
}

/// Beside the pointer, and on its other side where the window ends.
fn place(at: f32, size: f32, end: f32) -> f32 {
    let after = at + 16.;
    if after + size > end { (at - 10. - size).max(0.) } else { after }
}

/// A glyph as a picture of this size.
pub(super) fn draw(glyph: Glyph, tone: u32, size: f32) -> impl IntoElement {
    canvas(|_, _, _| (), move |bounds, _, window, _| {
        for stroke in glyph {
            let mut path = PathBuilder::stroke(px(2.));
            let spot = |&(x, y): &(f32, f32)| point(bounds.origin.x + bounds.size.width * x, bounds.origin.y + bounds.size.height * y);
            path.move_to(spot(&stroke[0]));
            for p in &stroke[1..] { path.line_to(spot(p)); }
            if let Ok(path) = path.build() { window.paint_path(path, rgba(tone)); }
        }
    }).size(px(size)).flex_none()
}

/// The plate all words beside the pointer stand on.
fn tag(at: (f32, f32), window: &Window, words: &str) -> gpui::Div {
    let area = window.viewport_size();
    // Wide enough for the longest names; only decides which side it is on.
    let width = 60. + 7.5 * words.len() as f32;
    div().absolute()
        .left(px(place(at.0, width, area.width.into())))
        .top(px(place(at.1, 28., area.height.into())))
        .overflow_hidden().flex().items_center().gap(px(7.)).h(px(28.)).px(px(8.))
        .rounded(px(4.)).bg(rgba(0x061017e6)).border_1().border_color(rgba(0x3a5566ff)).shadow_md()
        .text_size(px(13.)).whitespace_nowrap()
}

impl GeneralsGpuiHostView {
    /// A soft fill inside the thin line of the drag box, so it reads at a
    /// glance over any ground.
    pub(super) fn drag_box(&self) -> Option<gpui::AnyElement> {
        let engine = self.engine.as_ref()?;
        let (from, to) = (engine.selection.selection_start_screen.filter(|_| engine.host_is_selecting())?, engine.pointer.mouse_position);
        Some(
            div()
                .absolute()
                .left(px(from.0.min(to.0)))
                .top(px(from.1.min(to.1)))
                .w(px((from.0 - to.0).abs()))
                .h(px((from.1 - to.1).abs()))
                .bg(rgba(0x33ff3322))
                .border_1()
                .border_color(rgba(0x9dff9dd0))
                .into_any_element(),
        )
    }

    pub(super) fn native_pointer(&self, window: &Window) -> Option<gpui::AnyElement> {
        let engine = self.engine.as_ref()?;
        if !self.pointer_on_field || self.hand.active() { return None; }
        let cursor = engine.pointer.last_context_cursor?;
        let frame = engine.last_presentation_frame.as_ref()?;
        // The match is away while a step is worked out. Keep the last answer.
        if !engine.game_logic.is_simulating() {
            self.pointer_target.set(engine.find_object_at_cursor(true));
        }
        if let Some(told) = engine.orders.told.borrow().as_ref() {
            let tone = if told.warns { 0xff8d72ff } else { WORK };
            return Some(tag(engine.pointer.mouse_position, window, &told.words).text_color(rgba(tone))
                .font_weight(FontWeight::SEMIBOLD).child(told.words.clone()).into_any_element());
        }
        let id = self.pointer_target.get()?;
        let target = frame.objects.iter().find(|o| o.id == id)?;
        let builders = target.construction.under_construction
            && frame.objects.iter().any(|o| !o.destroyed && o.construction.is_dozer_task_pending && o.construction.dozer_build_target == Some(id));
        let health = (target.health_current / target.health_max.max(1.)).clamp(0., 1.);
        let Deed { words, glyph, tone, share } = deed(cursor, target.construction.construction_percent, health, builders)?;
        let name = engine.hud_template_label(&target.template_name);
        Some(tag(engine.pointer.mouse_position, window, &format!("{words}{name}"))
            .child(draw(glyph, tone, 15.))
            .child(div().font_weight(FontWeight::SEMIBOLD).text_color(rgba(tone)).child(words))
            .child(div().text_color(rgba(0xe8f4faff)).child(name))
            .children(share.map(|s| div().text_color(rgba(CLOSED)).child(format!("{:.0}%", 100. * s))))
            .children(share.map(|s| div().absolute().left_0().bottom_0().h(px(2.)).w(relative(s)).bg(rgba(tone))))
            .into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_label_stays_inside_the_window() {
        assert_eq!(place(100., 200., 1_000.), 116.);
        assert!(place(950., 200., 1_000.) + 200. <= 950.);
        assert_eq!(place(20., 200., 100.), 0.);
    }

    #[test]
    fn a_builder_sees_whether_a_click_repairs_or_finishes() {
        let finish = deed("ResumeConstruction", 0.4, 0.25, false).unwrap();
        assert_eq!((finish.words, finish.share), ("Finish", Some(0.4)));
        assert_eq!(deed("ResumeConstruction", 0.4, 0.25, true).unwrap().words, "Already being built:");
        let repair = deed("DoRepair", 0.4, 0.25, false).unwrap();
        assert_eq!((repair.words, repair.share), ("Repair", Some(0.25)));
        assert!(deed("Move", 0.4, 0.25, false).is_none(), "nothing to say about plain ground");
    }
}
