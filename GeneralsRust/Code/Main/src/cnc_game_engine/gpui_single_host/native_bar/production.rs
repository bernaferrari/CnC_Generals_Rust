//! Active builder site card (including cancel rewind) and production queue
//! card inside the HUD detail bay.
use super::super::native_commands::{HudTip, production_sweep, quantity_badge};
use super::super::native_economy::QueueSlot;
use super::super::native_side::SideHud;
use super::*;
use crate::presentation_frame::PresentationProductionItem;
use game_client::gui::control_bar::MAX_BUILD_QUEUE_BUTTONS;
use gpui::{FontWeight, ObjectFit, img};

fn grid_has_progress(engine: &CnCGameEngine, template: &str, upgrade: bool) -> bool {
    use game_client::gui::control_bar::NativeCommandSlot;
    engine.control_bar.native_commands().any(|cmd| {
        matches!(cmd.slot, NativeCommandSlot::Grid(_))
            && if upgrade {
                cmd.button.upgrade == template
            } else {
                cmd.button.object.eq_ignore_ascii_case(template)
            }
    })
}

pub(in super::super) fn selected_site(
    engine: &CnCGameEngine,
) -> Option<&crate::presentation_frame::RenderableObject> {
    let frame = engine.last_presentation_frame.as_ref()?;
    let [builder] = frame.selected.as_slice() else {
        return None;
    };
    let worker = engine.presentation_ro(*builder)?;
    let site = engine.presentation_ro(worker.dozer_build_target?)?;
    (frame.local_is_alive
        && frame.is_owned_by_local(worker)
        && frame.is_owned_by_local(site)
        && !engine.presentation_or_boot_in_replay_game()
        && site.under_construction
        && !site.destroyed
        && !site.sold)
        .then_some(site)
}

pub(in super::super) struct CancelledSite {
    epoch: u64,
    builder: crate::game_logic::ObjectId,
    target: crate::game_logic::ObjectId,
    template: String,
    progress: f32,
    requested: Instant,
    removed: Option<Instant>,
}

impl CancelledSite {
    pub(super) fn new(
        epoch: u64, builder: crate::game_logic::ObjectId, target: crate::game_logic::ObjectId, template: String, progress: f32,
    ) -> Self {
        Self { epoch, builder, target, template, progress, requested: Instant::now(), removed: None }
    }

    // Start the rewind only after the simulation removes this particular site.
    fn rewind(&mut self, engine: &CnCGameEngine) -> Option<f32> {
        let frame = engine.last_presentation_frame.as_ref()?;
        if engine.host_direct_visual_world_epoch != self.epoch
            || frame.selected.as_slice() != [self.builder]
            || self.requested.elapsed() > Duration::from_secs(2)
            || engine
                .presentation_ro(self.builder)?
                .dozer_build_target
                .is_some()
            || engine
                .presentation_ro(self.target)
                .is_some_and(|s| !s.destroyed && !s.sold)
        {
            return None;
        }
        let t = self
            .removed
            .get_or_insert_with(Instant::now)
            .elapsed()
            .as_secs_f32()
            / 0.38;
        (t < 1.).then_some(t)
    }
}

impl CnCGameEngine {
    pub(super) fn production_cameo(&self, item: &PresentationProductionItem) -> Option<String> {
        let template = &item.template_name;
        let art = if item.is_upgrade {
            self.last_presentation_frame.as_ref()?.hud_definitions.upgrades.find_upgrade(template).map(|upgrade| {
                upgrade
                    .get_button_image()
                    .map(|image| image.get_name())
                    .unwrap_or_else(|| upgrade.get_button_image_name().as_str())
                    .trim()
                    .to_owned()
            })
        } else {
            self.last_presentation_frame
                .as_ref()?
                .selected_production_images
                .get(template)
                .cloned()
        };
        art.filter(|name| !name.is_empty()).or_else(|| {
            self.control_bar
                .get_context()
                .available_commands
                .iter()
                .find(|cmd| {
                    !cmd.button_image.is_empty()
                        && if item.is_upgrade {
                            cmd.upgrade.eq_ignore_ascii_case(template)
                        } else {
                            cmd.object.eq_ignore_ascii_case(template)
                        }
                })
                .map(|cmd| cmd.button_image.clone())
        })
    }
}

// Keep the original queue indices. A click takes the last copy in the
// chosen run so it never discards progress while another copy is waiting.
pub(super) fn production_runs(
    items: &[PresentationProductionItem],
) -> impl Iterator<Item = std::ops::Range<usize>> + '_ {
    items
        .chunk_by(|a, b| a.is_upgrade == b.is_upgrade && a.template_name == b.template_name)
        .scan(0, |offset, group| {
            let start = *offset;
            *offset += group.len();
            Some(start..*offset)
        })
}

fn queue_space(height: f32, padding: f32, font: f32, compact: bool) -> f32 {
    // Two four-point meters, three-point gaps, and one or two text lines.
    let lines = if compact { 1. } else { 2. };
    height - 2. * padding - lines * (font + 3.) - 8. - 3. * (lines + 2.) - 1.
}

fn queue_cell(width: f32, height: f32, len: usize) -> (usize, f32, f32) {
    // At most two rows, including the nine-slot retail queue. Measure all
    // spacing in logical pixels so an extra row never clips on Retina.
    let len = len.clamp(1, MAX_BUILD_QUEUE_BUTTONS);
    let cols = ((width / 32.).floor() as usize).clamp(len.div_ceil(2), len);
    let rows = len.div_ceil(cols);
    let h = ((height - 2. * (rows - 1) as f32) / rows as f32)
        .floor()
        .clamp(1., 50.);
    let w = ((width - 2. * (cols - 1) as f32) / cols as f32)
        .floor()
        .min(h * 1.34);
    (cols, w, h.min(w * 0.85))
}

pub(super) struct BuilderSite {
    pub(super) target: crate::game_logic::ObjectId,
    pub(super) template: String,
    pub(super) progress: f32,
    pub(super) rewind: Option<f32>,
}

pub(super) fn prepare_builder_site(
    engine: &CnCGameEngine,
    cancelled_site: &mut Option<CancelledSite>,
) -> Option<BuilderSite> {
    let site = selected_site(engine);
    let rewind = cancelled_site.as_mut().and_then(|last| last.rewind(engine));
    if rewind.is_none()
        && !cancelled_site.as_ref().is_some_and(|last| {
            site.is_some_and(|s| s.id == last.target)
                && last.requested.elapsed() < Duration::from_secs(2)
        })
    {
        *cancelled_site = None;
    }
    let (target, template, progress) = site
        .map(|s| (s.id, s.template_name.as_str(), s.construction_percent))
        .or_else(|| {
            let last = cancelled_site.as_ref()?;
            Some((
                last.target,
                last.template.as_str(),
                last.progress * (1. - rewind?).powi(3),
            ))
        })?;
    Some(BuilderSite {
        target,
        template: template.to_owned(),
        progress,
        rewind,
    })
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_builder_site(
    engine: &mut CnCGameEngine,
    layout: &DetailLayout,
    mut detail: gpui::Div,
    builder: crate::game_logic::ObjectId,
    name: String,
    site: BuilderSite,
    window: &mut Window,
    cx: &mut Context<GeneralsGpuiHostView>,
) -> gpui::Div {
    let DetailLayout {
        width: detail_width,
        height,
        font,
        padding,
        tips,
        ..
    } = *layout;
    let BuilderSite {
        target,
        template,
        progress,
        rewind,
    } = site;
    let epoch = engine.host_direct_visual_world_epoch;
    let label = engine.hud_template_label(&template);
    let sweep_here = rewind.is_some() || !grid_has_progress(engine, &template, false);
    let image = engine.last_presentation_frame.as_ref()
        .and_then(|frame| frame.hud_templates.get(&template))
        .and_then(|t| t.image.clone())
        .and_then(|key| engine.promotion_artwork(&key, &mut true));
    let mut cancel = div()
        .id("cancel-builder-site")
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .px(px(7.))
        .h(px(font + 15.))
        .rounded_sm()
        .bg(rgba(0x263d4cff))
        .text_color(rgba(0xf5eae5ff))
        .child("Cancel");
    if engine.host_effective_input_enabled() && rewind.is_none() {
        cancel = cancel
            .cursor_pointer()
            .hover(|d| d.bg(rgba(0x8f3934ff)))
            .active(|d| d.bg(rgba(0xc04d40ff)))
            .on_click(cx.listener(move |view, _, _, cx| {
                if let Some(e) = view.engine.as_mut()
                    && e.host_direct_visual_world_epoch == epoch
                {
                    e.cancel_builder_site(builder, target);
                    view.cancelled_site = Some(CancelledSite::new(epoch, builder, target, template.clone(), progress));
                    cx.notify();
                }
            }));
        if tips {
            let hint = HudTip::new(
                format!("Cancel {label}"),
                name,
                "Stop construction at this site",
            );
            cancel = cancel.tooltip(move |_, cx| cx.new(|_| hint.clone()).into());
        }
    } else {
        cancel = cancel.opacity(0.5);
    }
    let art_h = (height - 2. * padding - font - 12.).floor();
    let art_w = (art_h * 1.22).min(detail_width * 0.46).round();
    let mut art = div()
        .relative()
        .overflow_hidden()
        .rounded_sm()
        .border_1()
        .border_color(rgba(if rewind.is_some() {
            0xf18d74ff
        } else {
            0xffce78ff
        }))
        .w(px(art_w))
        .h(px(art_h))
        .flex_none()
        .bg(rgba(0x385264ff))
        .when_some(image, |d, art| {
            d.child(img(art).size_full().object_fit(ObjectFit::Cover))
        })
        .when(sweep_here, |d| d.child(production_sweep(progress)));
    if let Some(t) = rewind {
        window.request_animation_frame();
        art = art.opacity(1. - t * t);
    }
    detail = detail
        .justify_between()
        .child(
            div()
                .w_full()
                .truncate()
                .font_weight(FontWeight::SEMIBOLD)
                .child(label),
        )
        .child(
            div().flex().items_center().gap(px(7.)).child(art).child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .items_center()
                    .when(rewind.is_none(), |d| {
                        d.child(
                            div()
                                .text_color(rgba(0xffd080ff))
                                .text_size(px(font + 2.))
                                .font_weight(FontWeight::BOLD)
                                .child(format!("{}%", (progress * 100.).round() as u32)),
                        )
                        .child(cancel)
                    })
                    .when_some(rewind, |d, t| {
                        d.child(
                            div()
                                .opacity(1. - t.powi(4))
                                .text_color(rgba(0xffb59eff))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child("Cancelled"),
                        )
                    }),
            ),
        );
    detail
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_production_queue(
    engine: &mut CnCGameEngine,
    layout: &DetailLayout,
    mut detail: gpui::Div,
    selected_id: crate::game_logic::ObjectId,
    name: String,
    portrait: Option<String>,
    show_queue: bool,
    cx: &mut Context<GeneralsGpuiHostView>,
) -> gpui::Div {
    let DetailLayout {
        width: detail_width,
        height,
        font,
        padding,
        tips,
        side,
        console,
        ..
    } = *layout;
    let Some((compact_queue, health_ratio, damaged_ratio, queue_data)) =
        engine.presentation_ro(selected_id).map(|object| {
            let compact_queue = show_queue
                && height < 104.
                && production_runs(&object.production_queue).nth(4).is_some();
            let health_ratio =
                (object.health_max > 0.).then(|| object.health_current / object.health_max);
            let damaged_ratio = (object.health_max > 0.
                && object.health_current < object.health_max)
                .then(|| object.health_current / object.health_max);
            let queue_data = show_queue.then(|| {
                let pending = object.production_queue.len();
                let progress = object.production_queue[0].progress_ratio.clamp(0., 1.);
                let cards = production_runs(&object.production_queue)
                    .take(MAX_BUILD_QUEUE_BUTTONS)
                    .map(|run| {
                        let item = &object.production_queue[run.start];
                        (
                            QueueSlot::read(
                                engine.host_direct_visual_world_epoch,
                                object,
                                run.end - 1,
                            ),
                            item.is_upgrade,
                            engine.hud_template_label(&item.template_name),
                            engine.production_cameo(item),
                            run,
                        )
                    })
                    .collect::<Vec<_>>();
                let active = &object.production_queue[0];
                let sweep_here = side.is_some()
                    && !grid_has_progress(engine, &active.template_name, active.is_upgrade);
                (pending, progress, cards, sweep_here)
            });
            (compact_queue, health_ratio, damaged_ratio, queue_data)
        })
    else {
        return detail;
    };
    let mut title = div().flex().items_center().gap_1().justify_between().child(
        div()
            .min_w_0()
            .flex_1()
            .truncate()
            .font_weight(FontWeight::SEMIBOLD)
            .child(name),
    );
    if compact_queue && let Some((_, progress, _, _)) = queue_data.as_ref() {
        title = title.child(
            div()
                .flex_none()
                .text_color(rgba(0xffd188ff))
                .child(format!("{:.0}%", progress * 100.)),
        );
    }
    if side.is_some()
        && !compact_queue
        && let Some(hp) = damaged_ratio
    {
        title = title.child(
            div()
                .flex_none()
                .text_color(rgba(health_tone(hp)))
                .child(format!("{:.0}%", hp.clamp(0., 1.) * 100.)),
        );
    }
    if side.is_none() || !show_queue {
        detail = detail.child(title);
    }
    if let Some(hp) = health_ratio
        && side.is_none()
    {
        detail = detail.child(meter(hp, health_tone(hp)));
    }
    if let Some((pending, progress, cards, sweep_here)) = queue_data {
        let (mut cols, mut cell_w, mut cell_h) = queue_cell(
            detail_width - 2. * padding - 2.,
            queue_space(height, padding, font, compact_queue),
            cards.len(),
        );
        let single_run = side.is_some() && cards.len() == 1;
        if side.is_some() {
            let inner = detail_width + 10. - 2. * padding;
            let room = height - 2. * padding - font - 12.;
            cols = if cards.len() > 5 {
                cards.len().div_ceil(2)
            } else {
                cards.len()
            };
            let rows = cards.len().div_ceil(cols);
            cell_h = ((room - 4. * (rows - 1) as f32) / rows as f32)
                .floor()
                .max(1.);
            cell_w = ((inner - 4. * (cols - 1) as f32) / cols as f32)
                .min(cell_h * 1.25)
                .min(inner * 0.5 - 2.)
                .floor();
            cell_h = cell_h.min(cell_w * 0.9);
            detail = detail.justify_between();
        }
        let heading = div()
            .flex()
            .w_full()
            .items_center()
            .gap_1()
            .justify_between()
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .truncate()
                    .child(cards[0].2.clone()),
            )
            .child(
                div()
                    .flex_none()
                    .text_color(rgba(0xffd188ff))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(format!("{:.0}%", progress * 100.)),
            );
        if single_run {
            detail = detail.child(
                div()
                    .w_full()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(cards[0].2.clone()),
            );
        } else if side.is_some() || !compact_queue {
            detail = detail.child(heading);
        }
        if side.is_none() {
            detail = detail.child(meter(progress, 0xffca73ff));
        } else if let Some(hp) = damaged_ratio {
            detail = detail.child(
                div()
                    .absolute()
                    .bottom_0()
                    .left_0()
                    .w_full()
                    .child(meter(hp, health_tone(hp)).h(px(2.))),
            );
        }
        let gap = if side.is_some() { 4. } else { 2. };
        let mut queue = div().flex().flex_col().gap(px(gap)).w_full().flex_none();
        let mut row = div().flex().gap(px(gap));
        let mut decode = true;
        let count = cards.len();
        for (index, (slot, upgrade, title, art, run)) in cards.into_iter().enumerate() {
            let image = art.and_then(|key| engine.promotion_artwork(&key, &mut decode));
            let status = if index == 0 {
                if upgrade {
                    "Researching"
                } else {
                    "In production"
                }
            } else {
                "Queued"
            };
            let hint = HudTip::new(
                title.clone(),
                if run.len() > 1 {
                    format!("{status} · {}–{} of {pending}", run.start + 1, run.end)
                } else {
                    format!("{status} · {} of {pending}", run.start + 1)
                },
                if run.len() > 1 {
                    "Click to cancel one waiting order"
                } else if upgrade {
                    "Click to cancel research"
                } else {
                    "Click to cancel production"
                },
            );
            let mut card = div()
                .id(slot.button_id("cancel-production"))
                .group("production-item")
                .w(px(cell_w))
                .h(px(cell_h))
                .relative()
                .flex_none()
                .overflow_hidden()
                .rounded_sm()
                .border_1()
                .border_color(rgba(if index == 0 { 0xffcc75ff } else { console.rim }))
                .bg(rgba(console.key))
                .cursor_pointer()
                .flex()
                .items_center()
                .justify_center()
                .hover(|d| d.border_color(rgba(0xff9177ff)));
            card = if let Some(image) = image {
                card.child(img(image).size_full().object_fit(ObjectFit::Cover))
            } else {
                card.child(
                    div()
                        .text_size(px(font.min((cell_h - 2.).max(8.))))
                        .child(compact_label(&title)),
                )
            };
            if single_run && pending > 1 {
                card = card.child(
                    div()
                        .absolute()
                        .bottom_0()
                        .left_0()
                        .w_full()
                        .text_center()
                        .text_size(px(font.min(cell_w / 6.5)))
                        .bg(rgba(0x051320de))
                        .text_color(rgba(0xe1f2ffff))
                        .child(format!("{} waiting", pending - 1)),
                );
            }
            if index == 0 && sweep_here {
                card = card.child(production_sweep(progress));
            }
            card = card.child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(rgba(0x7b2118cf))
                    .text_color(rgba(0xffffffff))
                    .font_weight(FontWeight::BOLD)
                    .text_size(px((cell_h * 0.66).clamp(10., 20.)))
                    .opacity(0.)
                    .group_hover("production-item", |s| s.opacity(1.))
                    .child("×"),
            );
            if run.len() > 1 && !single_run {
                card = card.child(quantity_badge(run.len(), index == 0));
            }
            if tips {
                card = card.tooltip(move |_, cx| cx.new(|_| hint.clone()).into());
            }
            if engine.modern_production_enabled() {
                let tail = slot.clone();
                let count = run.len();
                card = card.on_mouse_down(
                    gpui::MouseButton::Right,
                    cx.listener(move |view, event: &gpui::MouseDownEvent, _, cx| {
                        view.cancel_group(&tail, if event.modifiers.shift { count } else { 1 });
                        cx.stop_propagation();
                        cx.notify();
                    }),
                );
            }
            let cancel_one = slot.clone();
            row = row.child(card.on_click(cx.listener(move |view, _, _, cx| {
                view.cancel_slot(&slot, true);
                cx.notify();
            })));
            if single_run {
                row = row.items_center().child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(4.))
                        .child(
                            div()
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgba(0xffd18aff))
                                .text_size(px(font + 2.))
                                .child(format!("{:.0}%", progress * 100.)),
                        )
                        .child(
                            div()
                                .id("cancel-current-batch")
                                .cursor_pointer()
                                .flex()
                                .items_center()
                                .justify_center()
                                .px(px(6.))
                                .h(px(font + 15.))
                                .rounded_sm()
                                .bg(rgba(0x263d4cff))
                                .hover(|d| d.bg(rgba(0x8f3934ff)))
                                .active(|d| d.bg(rgba(0xc04d40ff)))
                                .child(if pending > 1 { "Cancel one" } else { "Cancel" })
                                .on_click(cx.listener(move |view, _, _, cx| {
                                    view.cancel_slot(&cancel_one, true);
                                    cx.notify();
                                })),
                        ),
                );
            }
            if (index + 1) % cols == 0 || index + 1 == count {
                queue = queue.child(row);
                row = div().flex().gap(px(gap));
            }
        }
        detail = detail.child(queue);
    } else if let Some(image) = portrait.and_then(|n| engine.promotion_artwork(&n, &mut true)) {
        detail = detail.child(
            img(image)
                .w_full()
                .h(px((height - 51.).min(detail_width * 0.8).max(1.)))
                .object_fit(ObjectFit::Contain),
        );
    }
    detail
}

#[cfg(test)]
mod tests {
    use super::*;
    use game_client::gui::control_bar::ControlBar;

    #[test]
    fn production_runs_preserve_each_batch_and_cancel_from_its_tail() {
        let dozer = PresentationProductionItem {
            runtime_entry_identity: 0,
            template_name: "Dozer".into(),
            progress: 0.,
            total_time: 10.,
            cost_supplies: 1000,
            is_upgrade: false,
            progress_ratio: 0.,
        };
        let mut queue = vec![dozer; 11];
        for (i, order) in queue.iter_mut().enumerate() {
            order.runtime_entry_identity = i as u64 + 1;
        }
        queue[0].progress_ratio = 0.6;
        queue[5].template_name = "Scout".into();
        assert_eq!(
            production_runs(&queue).collect::<Vec<_>>(),
            [0..5, 5..6, 6..11]
        );
        let first = production_runs(&queue).next().unwrap();
        assert_eq!(queue.remove(first.end - 1).runtime_entry_identity, 5);
        assert_eq!(queue[0].progress_ratio, 0.6);
        queue[4].template_name = "Dozer".into();
        queue[4].is_upgrade = true;
        assert_eq!(production_runs(&queue).count(), 3);
        queue.remove(4);
        assert_eq!(production_runs(&queue).collect::<Vec<_>>(), [0..9]);
        assert_eq!(production_runs(&[]).count(), 0);
    }

    #[test]
    fn queue_cameos_fit_at_every_length_from_small_window_to_4k() {
        for width in [640., 800., 820., 960., 1120., 1440., 1920., 3840.] {
            for low in [false, true] {
                let padding = if width < 820. || low { 5. } else { 8. };
                let height = if low {
                    (width * 0.09_f32).clamp(84., 112.).round()
                } else {
                    ControlBar::native_grid_height(width)
                };
                let font = (width / 76.).clamp(11., if low { 13. } else { 15. });
                let available_width = width * 0.235 - 2. * padding - 2.;
                for count in 1..=MAX_BUILD_QUEUE_BUTTONS {
                    let available_height =
                        queue_space(height, padding, font, height < 104. && count > 4);
                    let (cols, w, h) = queue_cell(available_width, available_height, count);
                    let rows = count.div_ceil(cols);
                    assert!(
                        rows <= 2 && w >= 24. && h >= 20.,
                        "{width}x{height} queue {count}, icon {w}x{h}"
                    );
                    assert!((w + 2.) * cols as f32 - 2. <= available_width);
                    assert!((h + 2.) * rows as f32 - 2. <= available_height);
                }
            }
        }
    }
}
