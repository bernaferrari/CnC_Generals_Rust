//! One small badge over a squad that is pinned, choking, burning, in fallout
//! or behind good cover. Neighbours in the same trouble share a badge.
use super::*;
use super::native_pointer::{Glyph, draw};
use crate::game_logic::plight::Plight;
use glam::Vec3;
use gpui::FontWeight;

const SHIELD: Glyph = &[&[(0.5, 0.06), (0.88, 0.2), (0.84, 0.6), (0.5, 0.94), (0.16, 0.6), (0.12, 0.2), (0.5, 0.06)]];
const DOWN: Glyph = &[&[(0.16, 0.16), (0.5, 0.46), (0.84, 0.16)], &[(0.16, 0.54), (0.5, 0.84), (0.84, 0.54)]];
const CLOUD: Glyph = &[&[(0.06, 0.3), (0.3, 0.16), (0.6, 0.34), (0.94, 0.2)], &[(0.06, 0.58), (0.3, 0.44), (0.6, 0.62), (0.94, 0.48)], &[(0.06, 0.86), (0.3, 0.72), (0.6, 0.9), (0.94, 0.76)]];
const FLAME: Glyph = &[&[(0.5, 0.06), (0.82, 0.5), (0.76, 0.82), (0.5, 0.94), (0.24, 0.82), (0.18, 0.5), (0.36, 0.42), (0.5, 0.06)]];
const RAYS: Glyph = &[&[(0.5, 0.5), (0.5, 0.06)], &[(0.5, 0.5), (0.1, 0.8)], &[(0.5, 0.5), (0.9, 0.8)], &[(0.38, 0.5), (0.5, 0.4), (0.62, 0.5), (0.5, 0.62), (0.38, 0.5)]];

fn look(plight: Plight) -> (Glyph, &'static str, u32) {
    match plight {
        Plight::InCover => (SHIELD, "", 0x8fd8ffff),
        Plight::Pinned => (DOWN, "Pinned", 0xffcf72ff),
        Plight::Irradiated => (RAYS, "Radiation", 0xd8f25aff),
        Plight::Choking => (CLOUD, "Choking", 0x9be36bff),
        Plight::Burning => (FLAME, "Burning", 0xff8a4cff),
    }
}

/// Where a place in the world lies on the window.
pub(super) struct Field {
    transform: glam::Mat4,
    /// Left, top, right, bottom of the battlefield, in window points.
    pub(super) area: [f32; 4],
}

impl Field {
    pub(super) fn of(engine: &CnCGameEngine, window: &Window) -> Option<Self> {
        let camera = engine.displayed_camera();
        let (dw, dh) = camera.viewport.display_size();
        if dw == 0 || dh == 0 { return None; }
        let (x, y, w, h) = camera.viewport.pixel_rect();
        let sx = f32::from(window.viewport_size().width) / dw as f32;
        let sy = f32::from(window.viewport_size().height) / dh as f32;
        Some(Self {
            transform: camera.projection_matrix * engine.displayed_view_matrix(),
            area: [x * sx, y * sy, (x + w) * sx, (y + h) * sy],
        })
    }

    pub(super) fn project(&self, point: Vec3) -> Option<(f32, f32)> {
        let q = self.transform * point.extend(1.);
        if !q.is_finite() || q.w <= 0. || q.z < 0. || q.z > q.w || q.x.abs() > q.w || q.y.abs() > q.w { return None; }
        let [left, top, right, bottom] = self.area;
        Some((left + (right - left) * 0.5 * (1. + q.x / q.w), top + (bottom - top) * 0.5 * (1. - q.y / q.w)))
    }
}

struct Squad { owner: Option<u32>, plight: Plight, sum: Vec3, top: f32, men: usize, chosen: bool }

/// Neighbours of one side in the same trouble.
const TOGETHER: f32 = 45.;

fn gather(units: impl Iterator<Item = (Option<u32>, Plight, Vec3, f32, bool)>) -> Vec<Squad> {
    let mut squads: Vec<Squad> = Vec::new();
    for (owner, plight, at, top, chosen) in units {
        match squads.iter_mut().find(|s| s.owner == owner && s.plight == plight && (s.sum / s.men as f32).distance(at) < TOGETHER) {
            Some(s) => { s.sum += at; s.top = s.top.max(at.y + top); s.men += 1; s.chosen |= chosen; }
            None => squads.push(Squad { owner, plight, sum: at, top: at.y + top, men: 1, chosen }),
        }
    }
    // The own selection and the worst news win the room there is.
    squads.sort_by_key(|s| std::cmp::Reverse((s.chosen, s.plight, s.men)));
    squads
}

impl GeneralsGpuiHostView {
    pub(super) fn squad_plights(&self, window: &Window) -> Option<gpui::AnyElement> {
        let engine = self.engine.as_ref()?;
        let frame = engine.last_presentation_frame.as_ref()?;
        let plights = engine.orders.plights.borrow();
        if plights.of.is_empty() { return None; }
        let field = Field::of(engine, window)?;
        let units = frame.objects.iter().filter(|o| !o.destroyed && o.health_current > 0. && !o.drawable_hidden)
            .filter_map(|o| {
                let (plight, _) = *plights.of.get(&o.id)?;
                let ours = frame.is_owned_by_local(o);
                // An enemy only while he can be seen.
                (ours || frame.target_hint(o.id).is_some())
                    .then_some((o.owner_player_id, plight, o.position, o.bounds.max_height_above_position, ours && o.selected))
            });
        let mut taken: Vec<(f32, f32, f32)> = Vec::new();
        let mut badges = Vec::new();
        for s in gather(units) {
            let middle = s.sum / s.men as f32;
            let Some((cx, cy)) = field.project(middle.with_y(s.top + 9.)) else { continue };
            let (glyph, word, tone) = look(s.plight);
            let half = if word.is_empty() { 11. } else { 16. + 3.4 * word.len() as f32 };
            let cy = cy - 12.;
            if taken.iter().any(|&(x, y, r)| (cy - y).abs() < 22. && (cx - x).abs() < half + r + 2.) { continue; }
            taken.push((cx, cy, half));
            badges.push(div().absolute().left(px((cx - half).round())).top(px((cy - 10.).round())).w(px(half * 2.)).h(px(20.))
                .flex().items_center().justify_center().gap(px(4.)).rounded(px(4.)).bg(rgba(0x061017c8))
                .text_size(px(11.)).font_weight(FontWeight::SEMIBOLD).text_color(rgba(tone)).whitespace_nowrap()
                .child(draw(glyph, tone, 12.))
                .when(!word.is_empty(), |d| d.child(word)));
        }
        Some(div().absolute().inset_0().children(badges).into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_squad_shares_a_badge_and_two_sides_never_do() {
        let man = |owner, x: f32, plight| (Some(owner), plight, Vec3::X * x, 5., false);
        let squads = gather([man(1, 0., Plight::Pinned), man(1, 12., Plight::Pinned), man(2, 6., Plight::Pinned),
            man(1, 300., Plight::Pinned), man(1, 5., Plight::Burning)].into_iter());
        assert_eq!(squads.iter().map(|s| s.men).collect::<Vec<_>>(), [1, 2, 1, 1]);
        assert_eq!(squads[0].plight, Plight::Burning);
    }
}
