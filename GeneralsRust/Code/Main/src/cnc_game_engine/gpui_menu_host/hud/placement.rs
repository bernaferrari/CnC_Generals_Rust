//! One transient placement instruction or the current reason for rejection.
//! The preview and click both resolve the same local build code.
use super::*;
use crate::cnc_game_engine::ui_commands::placement_error;
use crate::game_logic::host_production_buildable_command_residual::LBC_OK;

#[derive(PartialEq)]
pub(super) struct PlacementHint {
    text: String,
    blocked: bool,
}

impl PlacementHint {
    pub(super) fn show_row_controls(
        &mut self,
        preview: &crate::cnc_game_engine::PendingStructurePlacement,
    ) {
        let row = preview.row;
        if row.count > 1 {
            let allowed = row.mask.count_ones() as usize;
            self.blocked = allowed == 0;
            let skipped = row.count - allowed;
            self.text = if allowed == 0 {
                "No clear sites".into()
            } else if skipped > 0 {
                format!("Release to queue {allowed}   ·   {skipped} skipped")
            } else {
                format!("Release to queue {allowed} buildings")
            };
        } else if self.blocked {
        } else if preview.anchor.is_none() {
            self.text = "R to rotate   ·   Shift-click to queue   ·   Shift-drag for a row".into();
        } else if preview.row_drag {
            self.text = "Drag farther to extend the row".into();
        }
    }

    pub(super) fn read(code: u32, dragging: bool, localize: impl Fn(&str) -> String) -> Self {
        if code == LBC_OK {
            let text = if dragging {
                "Release to build   ·   Shift to place another"
            } else {
                "Drag to rotate   ·   Shift to queue"
            };
            return Self {
                text: text.into(),
                blocked: false,
            };
        }
        let (key, fallback) = placement_error(code);
        let translated = localize(key);
        let message = translated.trim();
        let text = if message.is_empty() || message == key || message.starts_with("MISSING:") {
            fallback
        } else {
            message
        };
        Self {
            text: text.into(),
            blocked: true,
        }
    }
}

impl Hud {
    // Logical window points. A resize can arrive between HUD capture and paint.
    fn placement_bounds(&self, w: f32, h: f32) -> (f32, f32, f32) {
        if let Some(view) = self.tactical_view {
            let (min, max) = view.normalized_bounds();
            let width = (max.x - min.x) * w;
            return (min.x * w + width * 0.1, width * 0.8, h * (1. - max.y).max(self.panel_share));
        }
        let bottom = self.cash.as_ref().map_or(h * 0.28, |(bounds, _, _)| {
            h * (1. - bounds.1 as f32 / self.size.1.max(1) as f32)
        });
        (w * 0.1, w * 0.8, bottom)
    }

    pub(in crate::cnc_game_engine::gpui_menu_host) fn paint_placement(
        &self,
        layer: Div,
        window: &Window,
    ) -> Div {
        let Some(hint) = &self.placement else {
            return layer;
        };
        let w = f32::from(window.viewport_size().width);
        let h = f32::from(window.viewport_size().height);
        let unit = hud_reading_scale(w, h);
        let accent = if hint.blocked { 0xffaa79 } else { 0x9ce9e2 };
        let (left, width, bottom) = self.placement_bounds(w, h);
        layer.child(
            div()
                .absolute()
                .left(px(left))
                .w(px(width))
                .bottom(px(bottom + 44. * unit))
                .flex()
                .justify_center()
                .child(
                    div()
                        .max_w(px(width))
                        .bg(rgba(0x061622eb))
                        .border_l_2()
                        .border_color(rgb(accent))
                        .px(px(13. * unit))
                        .py(px(6. * unit))
                        .text_size(px(13. * unit))
                        .line_height(px(17. * unit))
                        .text_color(rgb(if hint.blocked { accent } else { 0xeaf6ff }))
                        .font_weight(FontWeight::MEDIUM)
                        .text_center()
                        .child(hint.text.clone()),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::host_production_buildable_command_residual::*;
    #[test]
    fn placement_hint_stays_centered_over_the_battlefield_after_resizing() {
        use crate::presentation_frame::camera::viewport::TacticalViewport;
        let mut hud = Hud::default();
        let mut view = TacticalViewport::for_display(1000, 600).unwrap();
        for (origin, width, height, center, gap) in [
            (200, 800, 600, 1200., 0.),
            (0, 800, 600, 800., 0.),
            (0, 1000, 480, 1000., 240.),
        ] {
            view.set_rect(origin, 0, width, height).unwrap();
            hud.tactical_view = Some(view);
            let (left, span, bottom) = hud.placement_bounds(2000., 1200.);
            assert!((left + span * 0.5 - center).abs() < 0.001);
            assert!((bottom - gap).abs() < 0.001);
        }
    }

    #[test]
    fn placement_hint_tracks_legal_preview_and_localized_blockers() {
        let legal = PlacementHint::read(LBC_OK, false, |_| panic!());
        assert!(!legal.blocked);
        assert_ne!(
            legal.text,
            PlacementHint::read(LBC_OK, true, |_| panic!()).text
        );
        let translated = PlacementHint::read(LBC_NOT_FLAT_ENOUGH, false, |key| {
            assert_eq!(key, "GUI:CantBuildNotFlatEnough");
            "  Terreno inclinado  ".into()
        });
        assert!(translated.blocked);
        assert_eq!(translated.text, "Terreno inclinado");
        let missing = PlacementHint::read(LBC_OBJECTS_IN_THE_WAY, false, |key| {
            format!("MISSING: {key}")
        });
        assert!(missing.blocked);
        assert_eq!(missing.text, "Clear the construction site");
    }
}
