//! The selection card of the bottom dock. Whatever is selected, it reads the
//! same way: a picture on the left, what it is doing beside it, and its
//! health or the orders still waiting along the bottom. The header above
//! already carries the name, so the card never repeats it.
use super::super::native_commands::{HudTip, production_sweep, quantity_badge};
use super::super::native_economy::QueueSlot;
use super::production::{BuilderSite, CancelledSite, production_runs};
use super::*;
use crate::presentation_frame::{PresentationVeterancy, RenderableObject};
use game_client::gui::control_bar::MAX_BUILD_QUEUE_BUTTONS;
use gpui::{AnyElement, FontWeight, ObjectFit, img};

const PAD: f32 = 8.;
const GAP: f32 = 10.;
const AMBER: u32 = 0xffcf7dff;
const PALE: u32 = 0xe4f0f5ff;
const QUIET: u32 = 0x93adbaff;
const HEALTH_H: f32 = 14.;
const STRIP_H: f32 = 30.;

/// Picture size in a card, given what the bottom needs. The pictures are
/// sixty pixels wide, and larger than this they turn to mush.
fn picture_size(width: f32, height: f32, foot: f32) -> (f32, f32) {
    let h = (height - foot).clamp(24., 52.);
    let w = (h * 1.25).min(width * 0.35).floor();
    (w, h.min(w * 0.8).max(21.).floor())
}

fn inner(layout: &DetailLayout) -> (f32, f32) {
    let edge = 2. * (layout.bezel + PAD);
    (layout.width - edge, layout.height - edge)
}

fn picture(art: Option<gpui::Div>, size: (f32, f32), edge: u32) -> gpui::Div {
    div()
        .relative()
        .flex_none()
        .w(px(size.0))
        .h(px(size.1))
        .overflow_hidden()
        .rounded(px(6.))
        .border_1()
        .border_color(rgba(edge))
        .bg(rgba(0x0a141aff))
        .children(art)
}

/// The picture of a thing, if it has one. Nothing stands in for a missing
/// picture: the words say more than a tile of initials.
fn artwork(engine: &mut CnCGameEngine, key: Option<&str>) -> Option<gpui::Div> {
    let art = key.and_then(|k| engine.promotion_artwork(k, &mut true))?;
    Some(div().absolute().inset_0().child(img(art).size_full().object_fit(ObjectFit::Cover)))
}

/// A picture that can be clicked needs a face even without one.
fn face(engine: &mut CnCGameEngine, key: Option<&str>) -> gpui::Div {
    artwork(engine, key).unwrap_or_else(|| div().absolute().inset_0().flex().items_center().justify_center()
        .child(gpui_kit::component::Icon::default().path("icons/hammer.svg").size(px(16.)).text_color(rgba(QUIET))))
}

fn line(text: impl Into<gpui::SharedString>, size: f32, color: u32) -> gpui::Div {
    div()
        .w_full()
        .truncate()
        .text_size(px(size))
        .line_height(px((size * 1.25).round()))
        .text_color(rgba(color))
        .child(text.into())
}

/// Health as a bar with one number at its end.
fn health(hp: f32, max: f32) -> Option<gpui::Div> {
    (max > 0.).then(|| {
        let ratio = (hp / max).clamp(0., 1.);
        div()
            .flex_none()
            .w_full()
            .h(px(HEALTH_H))
            .flex()
            .items_center()
            .gap(px(8.))
            .child(div().flex_1().child(meter(ratio, health_tone(ratio)).h(px(5.)).rounded(px(3.))))
            .child(
                div()
                    .flex_none()
                    .text_size(px(11.))
                    .line_height(px(HEALTH_H))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgba(if ratio < 1. { health_tone(ratio) } else { QUIET }))
                    .child(health_label(hp, max)),
            )
    })
}

fn compose(detail: gpui::Div, art: Option<AnyElement>, words: gpui::Div, foot: Vec<AnyElement>) -> gpui::Div {
    detail
        .p(px(PAD))
        .gap(px(GAP))
        .justify_between()
        .child(
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .items_center()
                .gap(px(GAP))
                .children(art)
                .child(words.flex_1().min_w_0().flex().flex_col().gap(px(2.))),
        )
        .children(foot)
}

/// What a unit is up to, and whether that deserves attention.
fn activity(object: &RenderableObject, own: bool) -> (&'static str, bool) {
    if object.construction.under_construction {
        ("Under construction", true)
    } else if object.disables.underpowered {
        ("Low power", true)
    } else if object.construction.is_dozer_task_pending {
        ("Building", true)
    } else if object.weapon.attacking {
        ("Attacking", true)
    } else if object.motion.moving {
        ("Moving", true)
    } else if !own {
        ("", false)
    } else if object.is_structure {
        ("Operational", false)
    } else {
        ("Standing by", false)
    }
}

pub(super) fn unit(
    engine: &mut CnCGameEngine,
    layout: &DetailLayout,
    detail: gpui::Div,
    id: crate::game_logic::ObjectId,
    portrait: Option<String>,
) -> gpui::Div {
    let Some(((doing, active), rank, hp, max)) = engine.presentation_ro(id).map(|object| {
        let own = engine.last_presentation_frame.as_ref().is_some_and(|f| f.is_owned_by_local(object));
        let rank = match object.experience.veterancy {
            PresentationVeterancy::Rookie => "",
            PresentationVeterancy::Veteran => "Veteran",
            PresentationVeterancy::Elite => "Elite",
            PresentationVeterancy::Heroic => "Heroic",
        };
        (activity(object, own), rank, object.health_current.max(0.), object.health_max)
    }) else {
        return detail;
    };
    let (w, h) = inner(layout);
    let art = artwork(engine, portrait.as_deref())
        .map(|art| picture(Some(art), picture_size(w, h, HEALTH_H + GAP), 0x3c5563ff).into_any_element());
    let words = div()
        .when(!doing.is_empty(), |d| {
            d.child(line(doing, layout.font.min(14.), if active { AMBER } else { PALE }).font_weight(FontWeight::SEMIBOLD))
        })
        .when(!rank.is_empty(), |d| d.child(line(rank, 11., QUIET)))
        .when_some(engine.factory_feeds(id), |d, group| d.child(line(format!("New units join {group}"), 11., QUIET)));
    let foot = health(hp, max).map(IntoElement::into_any_element).into_iter().collect();
    compose(detail, art, words, foot)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn site(
    engine: &mut CnCGameEngine,
    layout: &DetailLayout,
    detail: gpui::Div,
    builder: crate::game_logic::ObjectId,
    site: BuilderSite,
    window: &mut Window,
    cx: &mut Context<GeneralsGpuiHostView>,
) -> gpui::Div {
    let BuilderSite { target, template, progress, rewind } = site;
    let epoch = engine.render.host_direct_visual_world_epoch;
    let label = engine.hud_template_label(&template);
    let key = engine.last_presentation_frame.as_ref()
        .and_then(|frame| frame.hud.hud_templates.get(&template))
        .and_then(|t| t.image.clone());
    let (hp, max) = engine.presentation_ro(builder)
        .map_or((0., 0.), |o| (o.health_current.max(0.), o.health_max));
    let (w, h) = inner(layout);
    if rewind.is_some() { window.request_animation_frame(); }
    let art = artwork(engine, key.as_deref()).map(|art| {
        picture(Some(art.child(production_sweep(progress))), picture_size(w, h, HEALTH_H + GAP), if rewind.is_some() { 0xf18d74ff } else { AMBER })
            .opacity(1. - rewind.map_or(0., |t| t * t))
            .into_any_element()
    });
    let words = div()
        .child(line(label, 14., PALE).font_weight(FontWeight::SEMIBOLD))
        .map(|d| if rewind.is_some() {
            d.child(line("Cancelled", 12., 0xffb59eff))
        } else if progress <= 0. {
            d.child(line("On the way", 12., AMBER))
        } else {
            d.child(line(format!("{:.0}%", progress * 100.), 19., AMBER).font_weight(FontWeight::BOLD))
        })
        .when(rewind.is_none() && engine.host_effective_input_enabled(), |d| {
            d.child(
                div()
                    .id("cancel-builder-site")
                    .mt(px(2.))
                    .cursor_pointer()
                    .text_size(px(11.))
                    .line_height(px(16.))
                    .text_color(rgba(QUIET))
                    .hover(|d| d.text_color(rgba(0xff9d86ff)))
                    .child("Cancel")
                    .on_click(cx.listener(move |view, _, _, cx| {
                        if let Some(e) = view.engine.as_mut()
                            && e.render.host_direct_visual_world_epoch == epoch
                        {
                            e.cancel_builder_site(builder, target);
                            view.cancelled_site = Some(CancelledSite::new(epoch, builder, target, template.clone(), progress));
                            cx.notify();
                        }
                    })),
            )
        });
    let foot = health(hp, max).map(IntoElement::into_any_element).into_iter().collect();
    compose(detail, art, words, foot)
}

pub(super) fn production(
    engine: &mut CnCGameEngine,
    layout: &DetailLayout,
    detail: gpui::Div,
    id: crate::game_logic::ObjectId,
    cx: &mut Context<GeneralsGpuiHostView>,
) -> gpui::Div {
    let Some((progress, hp, max, total, runs)) = engine.presentation_ro(id).map(|object| {
        let runs = production_runs(&object.production.queue)
            .take(MAX_BUILD_QUEUE_BUTTONS)
            .map(|run| {
                let item = &object.production.queue[run.start];
                (
                    QueueSlot::read(engine.render.host_direct_visual_world_epoch, object, run.end - 1),
                    item.is_upgrade,
                    engine.hud_template_label(&item.template_name),
                    engine.production_cameo(item),
                    run.len(),
                )
            })
            .collect::<Vec<_>>();
        let progress = object.production.queue.first().map_or(0., |i| i.progress_ratio.clamp(0., 1.));
        (progress, object.health_current.max(0.), object.health_max, object.production.queue.len(), runs)
    }) else {
        return detail;
    };
    if runs.is_empty() {
        return detail;
    }
    let (w, h) = inner(layout);
    let waiting = runs.len() - 1;
    let foot_h = if waiting > 0 { STRIP_H } else { HEALTH_H } + GAP;
    let size = picture_size(w, h, foot_h);
    let cell_w = ((w - 4. * (waiting.max(1) - 1) as f32) / waiting.max(1) as f32).min(STRIP_H * 1.25).floor();
    let (first, upgrade) = (runs[0].2.clone(), runs[0].1);
    let mut main = None;
    let mut strip = div().flex_none().w_full().h(px(STRIP_H)).flex().gap(px(4.));
    for (index, (slot, upgrade, title, key, count)) in runs.into_iter().enumerate() {
        let active = index == 0;
        let mut art = face(engine, key.as_deref());
        if active { art = art.child(production_sweep(progress)); }
        let hint = HudTip::new(
            title,
            match (active, upgrade) {
                (true, true) => "Researching",
                (true, false) => "In production",
                _ => "Waiting",
            }.into(),
            if count > 1 { "Click to cancel one · Shift + right-click for all" } else { "Click to cancel" },
        );
        let tail = slot.clone();
        let group = gpui::SharedString::from(format!("card-order-{index}"));
        let mut cell = picture(Some(art), if active { size } else { (cell_w, STRIP_H) }, if active { AMBER } else { 0x3c5563ff })
            .id(slot.button_id("cancel-production"))
            .group(group.clone())
            .cursor_pointer()
            .hover(|d| d.border_color(rgba(0xff9177ff)))
            .when(count > 1, |d| d.child(quantity_badge(count, active)))
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(rgba(0x7b2118c0))
                    .text_color(rgba(0xffffffff))
                    .text_size(px(18.))
                    .font_weight(FontWeight::BOLD)
                    .opacity(0.)
                    .group_hover(group, |s| s.opacity(1.))
                    .child("×"),
            )
            .on_click(cx.listener(move |view, _, _, cx| {
                view.cancel_slot(&slot, true);
                cx.notify();
            }));
        if layout.tips {
            cell = cell.tooltip(move |_, cx| cx.new(|_| hint.clone()).into());
        }
        if engine.modern_production_enabled() {
            cell = cell.on_mouse_down(
                gpui::MouseButton::Right,
                cx.listener(move |view, event: &gpui::MouseDownEvent, _, cx| {
                    view.cancel_group(&tail, if event.modifiers.shift { count } else { 1 });
                    cx.stop_propagation();
                    cx.notify();
                }),
            );
        }
        if active { main = Some(cell.into_any_element()); } else { strip = strip.child(cell); }
    }
    let state = if total > 1 { format!("{} waiting", total - 1) } else if upgrade { "Research".into() } else { "Training".to_owned() };
    let state = engine.factory_feeds(id).map_or(state.clone(), |group| format!("{state} · joins {group}"));
    let words = div()
        .child(line(first, 14., PALE).font_weight(FontWeight::SEMIBOLD))
        .child(line(format!("{:.0}%", progress * 100.), 19., AMBER).font_weight(FontWeight::BOLD))
        .child(line(state, 11., QUIET));
    let foot = if waiting > 0 {
        Some(strip.into_any_element())
    } else {
        health(hp, max).map(IntoElement::into_any_element)
    };
    compose(detail, main, words, foot.into_iter().collect())
}

#[test]
fn card_pictures_fit_every_dock() {
    for (w, h) in [(174., 76.), (190., 100.), (240., 140.), (310., 210.)] {
        for foot in [HEALTH_H + GAP, STRIP_H + GAP] {
            let (pw, ph) = picture_size(w, h, foot);
            assert!(ph >= 21. && ph + foot <= h.max(24. + foot) && pw <= w * 0.35 + 1. && ph <= 52.);
        }
    }
}
