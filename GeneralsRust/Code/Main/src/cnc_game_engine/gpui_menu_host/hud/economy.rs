//! The idle badge and production summary belong to existing Control Bar
//! controls. They add no screen-space hit targets over the battlefield.
use super::*;
use crate::cnc_game_engine::selection::modern_idle_builder;
use crate::presentation_frame::{PresentationFrame, PresentationProductionItem};

#[derive(Default, PartialEq)]
pub(super) struct Economy {
    idle: usize,
    total: usize,
    rows: Vec<ProductionRow>,
}

#[derive(PartialEq)]
struct ProductionRow {
    label: String,
    count: usize,
    // None means every copy is waiting behind a different queue entry.
    progress: Option<u8>,
    paused: bool,
}

impl Economy {
    pub(super) fn read(
        frame: &PresentationFrame,
        expanded: bool,
        label: impl Fn(&PresentationProductionItem) -> String,
    ) -> Self {
        let mut summary = Self::default();
        for object in &frame.objects {
            if modern_idle_builder(frame, object) {
                summary.idle += 1;
            }
            if object.production.queue.is_empty()
                || object.destroyed
                || object.construction.sold
                || !frame.is_owned_by_local(object)
            {
                continue;
            }
            summary.total += object.production.queue.len();
            if expanded {
                summary.add_queue(&object.production.queue, object.production.paused, &label);
            }
        }
        summary.rows.sort_by(|a, b| {
            b.progress
                .is_some()
                .cmp(&a.progress.is_some())
                .then_with(|| a.label.cmp(&b.label))
        });
        summary
    }

    fn add_queue(
        &mut self,
        queue: &[PresentationProductionItem],
        paused: bool,
        label: &impl Fn(&PresentationProductionItem) -> String,
    ) {
        for (index, item) in queue.iter().enumerate() {
            let label = label(item);
            let progress = (index == 0).then(|| (item.progress_ratio.clamp(0., 1.) * 100.) as u8);
            if let Some(row) = self
                .rows
                .iter_mut()
                .find(|r| r.label == label && r.paused == paused)
            {
                row.count += 1;
                row.progress = row.progress.max(progress);
            } else {
                self.rows.push(ProductionRow {
                    label,
                    count: 1,
                    progress,
                    paused,
                });
            }
        }
    }

    pub(super) fn paint_idle(&self, layer: Div, bounds: &Rect, sx: f32, sy: f32) -> Div {
        if self.idle == 0 {
            return layer;
        }
        let size = (bounds.3 as f32 * sy * 0.59).clamp(11., 17.);
        layer.child(
            bounds.layer(sx, sy).child(
                div()
                    .absolute()
                    .right_0()
                    .top_0()
                    .min_w(px(size))
                    .h(px(size))
                    .px(px(2.))
                    .bg(rgb(0xffd38a))
                    .text_color(rgb(0x0a1723))
                    .rounded(px(2.))
                    .font_weight(FontWeight::BOLD)
                    .text_size(px(size * 0.8))
                    .line_height(px(size))
                    .text_center()
                    .child(self.idle.to_string()),
            ),
        )
    }

    pub(super) fn paint_queue(
        &self,
        mut layer: Div,
        bounds: &Rect,
        cash: &str,
        sx: f32,
        sy: f32,
        scale: f32,
    ) -> Div {
        if self.total == 0 {
            return layer;
        }
        // Keep the centered cash figure clear even on narrow faction skins.
        let width = bounds.2 as f32 * sx;
        let space = (width - cash.chars().count() as f32 * 9. * scale) / 2.;
        let count = self.total.to_string();
        if space >= (count.len() as f32 * 7. + 14.) * scale {
            layer = layer.child(
                bounds
                    .layer(sx, sy)
                    .flex()
                    .items_center()
                    .justify_end()
                    .pr(px(7. * scale))
                    .child(
                        div()
                            .border_l_1()
                            .border_color(rgb(0x466170))
                            .pl(px(5. * scale))
                            .text_size(px(11. * scale))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(0x92d8ed))
                            .child(count),
                    ),
            );
        }
        if self.rows.is_empty() {
            return layer;
        }
        let anchor = bounds.1 as f32 * sy;
        let row_height = 22. * scale;
        let limit = ((anchor - 68. * scale) / row_height).max(0.) as usize;
        if limit < 2 {
            return layer;
        }
        let show = if self.rows.len() > limit {
            limit - 1
        } else {
            self.rows.len()
        };
        let center = bounds.0 as f32 * sx + width * 0.5;
        let card_width = (260. * scale).min(2. * (center - 8.).max(1.));
        let height = (show + usize::from(show < self.rows.len())) as f32 * row_height + 46. * scale;
        let mut card = div()
            .absolute()
            .left(px(center - card_width / 2.))
            .top(px(anchor - height - 8. * scale))
            .w(px(card_width))
            .h(px(height))
            .flex()
            .flex_col()
            .px(px(12. * scale))
            .py(px(9. * scale))
            .bg(rgba(0x0b131df7))
            .rounded(px(5. * scale))
            .border_1()
            .border_color(rgb(0x465665))
            .text_color(rgb(0xe5f3fc))
            .text_size(px(12. * scale))
            .line_height(px(row_height))
            .child(
                div()
                    .flex()
                    .justify_between()
                    .text_color(rgb(0xffd38a))
                    .font_weight(FontWeight::SEMIBOLD)
                    .mb(px(4. * scale))
                    .child("Production")
                    .child(self.total.to_string()),
            );
        for row in self.rows.iter().take(show) {
            let status = if row.paused {
                "Paused".to_owned()
            } else {
                row.progress
                    .map_or_else(|| "Queued".to_owned(), |n| format!("{n}%"))
            };
            card = card.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8. * scale))
                    .child(
                        div()
                            .min_w(px(0.))
                            .flex_1()
                            .truncate()
                            .child(row.label.clone()),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_color(rgb(0x92d8ed))
                            .child(format!("×{}", row.count)),
                    )
                    .child(
                        div()
                            .w(px(47. * scale))
                            .text_right()
                            .flex_none()
                            .child(status),
                    ),
            );
        }
        if show < self.rows.len() {
            card = card.child(format!("+ {} more", self.rows.len() - show));
        }
        layer.child(card)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modern_production_overview_groups_queues_and_reports_next_completion() {
        let item = |name: &str, progress_ratio| PresentationProductionItem {
            runtime_entry_identity: 0,
            template_name: name.into(),
            progress: progress_ratio,
            total_time: 1.,
            cost_supplies: 0,
            is_upgrade: false,
            progress_ratio,
        };
        let mut summary = Economy::default();
        let label = |item: &PresentationProductionItem| item.template_name.clone();
        summary.add_queue(&[item("A", 0.25), item("B", 0.)], false, &label);
        summary.add_queue(&[item("A", 0.75), item("A", 0.)], false, &label);
        summary.add_queue(&[item("A", 0.5)], true, &label);
        assert_eq!(summary.rows.len(), 3);
        assert_eq!(
            (summary.rows[0].count, summary.rows[0].progress),
            (3, Some(75))
        );
        assert_eq!(summary.rows[1].progress, None);
        assert!(summary.rows[2].paused);
    }
}
