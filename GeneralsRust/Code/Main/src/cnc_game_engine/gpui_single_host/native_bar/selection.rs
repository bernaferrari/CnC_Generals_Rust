//! Selection tray layout, multi-unit portrait roster, and single-unit card.
use super::super::native_commands::{HudTip, quantity_badge};
use super::*;
use gpui::{FontWeight, ObjectFit, img, relative};

struct SelectionEntry {
    kind: String,
    label: String,
    key: Option<String>,
    owned: bool,
    members: Vec<(crate::game_logic::ObjectId, Option<f32>)>,
}

impl SelectionEntry {
    fn average_health(&self) -> Option<f32> {
        let mut health = self.members.iter().filter_map(|(_, hp)| *hp);
        let first = health.next()?;
        let (total, count) = health.fold((first, 1), |(sum, n), hp| (sum + hp, n + 1));
        Some(total / count as f32)
    }
}

struct SelectionLayout {
    cols: usize,
    capacity: usize,
    row_h: f32,
    header: f32,
    list: bool,
}

fn selection_layout(
    width: f32,
    height: f32,
    font: f32,
    entries: usize,
    single_type: bool,
) -> SelectionLayout {
    let list = !single_type && entries <= 3 && height >= entries as f32 * (font + 13.);
    if list {
        return SelectionLayout {
            cols: 1,
            capacity: entries,
            row_h: (height / entries as f32).min(font * 3.6),
            header: 0.,
            list,
        };
    }
    let header = font + 9.;
    let cols = ((width / (font * 2.95)).floor() as usize)
        .clamp(3, 6)
        .min(entries);
    let rows = if height - header >= 2. * (font + 16.) {
        2
    } else {
        1
    };
    let used_rows = entries.div_ceil(cols).min(rows);
    let row_h = ((height - header) / used_rows as f32)
        .min(width / cols as f32 * 0.88)
        .min(font * 4.4);
    SelectionLayout {
        cols,
        capacity: rows * cols,
        row_h,
        header,
        list,
    }
}

#[test]
fn selection_trays_fit_small_and_wide_displays() {
    for (w, h, font) in [
        (132., 68., 11.),
        (164., 94., 11.),
        (268., 148., 15.),
        (428., 238., 20.),
    ] {
        for n in 1..=128 {
            for single in [true, false] {
                let layout = selection_layout(w, h, font, n, single);
                let rows = n.min(layout.capacity).div_ceil(layout.cols);
                assert!(layout.row_h * rows as f32 + layout.header <= h + 0.01);
                assert!(layout.row_h >= 24.);
                assert!(n <= layout.capacity || layout.header > 0.);
            }
        }
    }
}

pub(super) fn render_multi_selection(
    engine: &mut CnCGameEngine,
    detail_layout: &DetailLayout,
    mut detail: gpui::Div,
    cx: &mut Context<GeneralsGpuiHostView>,
) -> Option<gpui::Div> {
    let DetailLayout {
        width: detail_width,
        height,
        font,
        padding,
        tips,
        replay,
        side,
        console,
        ..
    } = *detail_layout;
    // A selection belongs to the whole roster. A busy first
    // producer must not replace its peers with a private queue.
    let mut roster = Vec::<SelectionEntry>::new();
    {
        let frame = engine.last_presentation_frame.as_ref()?;
        for &id in &frame.selected {
            let Some(unit) = engine.presentation_ro(id) else {
                continue;
            };
            if unit.destroyed || unit.sold || unit.masked || unit.unselectable {
                continue;
            }
            let owned = frame.is_owned_by_local(unit);
            let key = frame.selected_portraits.get(&id).and_then(Option::as_deref);
            // Do not reveal a concealed identity in a mixed selection.
            let kind = if owned || !unit.disguised {
                unit.template_name.as_str()
            } else {
                unit.disguise_as_template.as_deref().unwrap_or("")
            };
            let ratio = (unit.health_max > 0.)
                .then(|| (unit.health_current / unit.health_max).clamp(0., 1.));
            if let Some(group) = roster
                .iter_mut()
                .find(|g| g.kind == kind && g.owned == owned)
            {
                group.members.push((id, ratio));
            } else {
                let label = if !kind.is_empty() && (owned || key.is_some()) {
                    engine.hud_template_label(kind)
                } else if unit.is_structure {
                    "Structure".into()
                } else {
                    "Unit".into()
                };
                roster.push(SelectionEntry {
                    kind: kind.to_owned(),
                    label,
                    key: key.map(str::to_owned),
                    owned,
                    members: vec![(id, ratio)],
                });
            }
        }
    }
    if roster.is_empty() {
        return None;
    }
    let single_type = roster.len() == 1;
    let entries = if single_type {
        roster[0].members.len()
    } else {
        roster.len()
    };
    let page_index = engine.gpui_menu.as_ref().map_or(0, |h| h.portrait_page);
    let inner_w = detail_width + if side.is_some() { 12. } else { 0. } - padding * 2. - 2.;
    let layout = selection_layout(
        inner_w,
        height - 2. * padding - 2.,
        font,
        entries,
        single_type,
    );
    let pages = entries.div_ceil(layout.capacity);
    let page = page_index % pages;
    let offset = page * layout.capacity;
    let shown = (entries - offset).min(layout.capacity);
    let body_height = layout.row_h * shown.div_ceil(layout.cols) as f32 + layout.header;
    detail = detail.gap_0().justify_center().when(side.is_some(), |d| {
        d.h(px(body_height + 2. * padding + 2.))
            .border_color(rgba(0x537185ff))
    });
    if layout.header > 0. {
        let label = if single_type {
            roster[0].label.clone()
        } else {
            "Selection".into()
        };
        let total = roster.iter().map(|g| g.members.len()).sum::<usize>();
        let mut heading = div()
            .flex_none()
            .h(px(layout.header))
            .flex()
            .items_center()
            .gap(px(5.))
            .px(px(2.))
            .text_size(px(font))
            .font_weight(FontWeight::SEMIBOLD)
            .child(
                div()
                    .flex_none()
                    .rounded_sm()
                    .px(px(4.))
                    .bg(rgba(0xffd080ff))
                    .text_color(rgba(0x081a27ff))
                    .font_weight(FontWeight::BOLD)
                    .child(total.to_string()),
            )
            .child(div().min_w_0().flex_1().truncate().child(label));
        if pages > 1 {
            heading = heading.child(
                div()
                    .id("hud-next-portraits")
                    .flex_none()
                    .cursor_pointer()
                    .px_1()
                    .text_color(rgba(0xa5ccdeff))
                    .hover(|d| d.text_color(rgba(0xffd080ff)))
                    .child(format!("{}/{} ›", page + 1, pages))
                    .on_click(cx.listener(move |view, _, window, cx| {
                        if let Some(h) = view.engine.as_mut().and_then(|e| e.gpui_menu.as_mut()) {
                            h.portrait_page = if window.modifiers().shift {
                                (page + pages - 1) % pages
                            } else {
                                (page + 1) % pages
                            };
                            cx.notify();
                        }
                    })),
            );
        }
        detail = detail.child(heading);
    }
    let mut row = div().flex().flex_none().w_full().justify_center();
    let mut decode = true;
    for index in offset..offset + shown {
        let group = &roster[if single_type { 0 } else { index }];
        let (id, hp) = if single_type {
            group.members[index]
        } else {
            (group.members[0].0, group.average_health())
        };
        let count = if single_type { 1 } else { group.members.len() };
        let w = inner_w / layout.cols as f32;
        let h = layout.row_h;
        let picture_w = if layout.list {
            (h * 1.18).min(w * 0.31)
        } else {
            w - 4.
        };
        let mut picture = div()
            .relative()
            .flex_none()
            .w(px(picture_w))
            .h(px(h - 5.))
            .overflow_hidden()
            .rounded_sm()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x0d161bff));
        if let Some(art) = group
            .key
            .as_deref()
            .and_then(|key| engine.promotion_artwork(key, &mut decode))
        {
            picture = picture.child(img(art).size_full().object_fit(ObjectFit::Cover));
        } else {
            picture = picture.child(compact_label(&group.label));
        }
        if count > 1 && !layout.list {
            picture = picture.child(quantity_badge(count, true));
        }
        let mut card = div()
            .id(("hud-portrait", id.0 as usize))
            .relative()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(6.))
            .w(px(w))
            .h(px(h))
            .p(px(2.))
            .rounded_sm()
            .child(picture);
        if layout.list {
            let mut text = div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(5.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .when(count > 1, |d| {
                            d.child(div().text_color(rgba(0xffd080ff)).child(count.to_string()))
                        })
                        .child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .truncate()
                                .child(group.label.clone()),
                        ),
                );
            if let Some(ratio) = hp {
                text = text.child(meter(ratio, health_tone(ratio)).h(px(3.)));
            }
            card = card.child(text);
        } else if let Some(ratio) = hp {
            card = card.child(
                div()
                    .absolute()
                    .bottom(px(1.))
                    .left(px(2.))
                    .w(px(w - 4.))
                    .child(meter(ratio, health_tone(ratio)).h(px(3.))),
            );
        }
        let interactive = group.owned && !replay;
        if tips {
            let hint = HudTip::new(
                group.label.clone(),
                hp.map(|r| format!("Health · {:.0}%", 100. * r))
                    .unwrap_or_default(),
                if !interactive {
                    ""
                } else if single_type {
                    "Click to isolate · Shift to remove"
                } else {
                    "Click to select type · Shift to remove type"
                },
            );
            card = card.tooltip(move |_, cx| cx.new(|_| hint.clone()).into());
        }
        if interactive {
            card = card
                .cursor_pointer()
                .hover(move |d| d.bg(rgba(console.key)))
                .on_click(cx.listener(move |view, _, window, cx| {
                    if let Some(e) = view.engine.as_mut() {
                        let mods = window.modifiers();
                        e.select_hud_portrait(id, !single_type || mods.control, mods.shift);
                        cx.notify();
                    }
                }));
        }
        row = row.child(card);
        if (index - offset + 1) % layout.cols == 0 || index + 1 == offset + shown {
            detail = detail.child(row);
            row = div().flex().flex_none().w_full().justify_center();
        }
    }
    Some(detail)
}

pub(super) fn render_single_unit(
    engine: &mut CnCGameEngine,
    layout: &DetailLayout,
    mut detail: gpui::Div,
    selected_id: crate::game_logic::ObjectId,
    name: String,
    portrait: Option<String>,
) -> gpui::Div {
    let DetailLayout {
        width: detail_width,
        bezel,
        font,
        side,
        ..
    } = *layout;
    let Some((hp, max_hp, condition)) = engine.presentation_ro(selected_id).map(|object| {
        let condition = if object.under_construction {
            Some("Under construction")
        } else if object.disabled_underpowered {
            Some("Low power")
        } else if object.is_dozer_task_pending {
            Some("Building")
        } else if object.attacking {
            Some("Attacking")
        } else if object.moving {
            Some("Moving")
        } else {
            None
        };
        (object.health_current.max(0.), object.health_max, condition)
    }) else {
        return detail;
    };
    let image = portrait.and_then(|n| engine.promotion_artwork(&n, &mut true));
    let ratio = if max_hp > 0. {
        (hp / max_hp).clamp(0., 1.)
    } else {
        0.
    };
    if side.is_none() {
        // Bottom dock, Red Alert 3 style: a readout socket on
        // the left, a framed portrait on the right with a
        // segmented LED health bar under it. The tab above the
        // card carries the name.
        let inner_w = detail_width - 2. * bezel - 12.;
        let info_w = (inner_w * 0.28).clamp(52., 76.).round();
        let tone = health_tone(ratio);
        const SEGMENTS: usize = 18;
        let bar = div()
            .flex_none()
            .h(px(9.))
            .w_full()
            .flex()
            .gap(px(1.))
            .p(px(1.))
            .bg(rgba(0x03080bff))
            .border_1()
            .border_color(rgba(0x000000ff))
            .children((0..SEGMENTS).map(|i| {
                let lit = (i as f32 + 0.5) / SEGMENTS as f32 <= ratio;
                div()
                    .flex_1()
                    .h_full()
                    .bg(rgba(if lit { tone } else { 0x10231aff }))
            }));
        let picture = div()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_hidden()
            .border_1()
            .border_color(rgba(0x5f8fa8ff))
            .bg(rgba(0x02070bff))
            .when_some(image, |d, art| {
                d.child(
                    img(art)
                        .absolute()
                        .inset_0()
                        .size_full()
                        .object_fit(ObjectFit::Cover),
                )
            });
        let socket = div()
            .flex_none()
            .w(px(info_w))
            .h_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(3.))
            .px(px(3.))
            .border_1()
            .border_color(rgba(0x000000e0))
            .bg(gpui::linear_gradient(
                180.,
                gpui::linear_color_stop(rgba(0x10262fff), 0.),
                gpui::linear_color_stop(rgba(0x050e14ff), 1.),
            ))
            .when(max_hp > 0., |d| {
                d.child(
                    div()
                        .text_size(px(16.))
                        .line_height(px(18.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgba(tone))
                        .child(format!("{:.0}%", ratio * 100.)),
                )
                .child(
                    div()
                        .text_size(px(10.))
                        .line_height(px(12.))
                        .text_color(rgba(0x8fb3c4ff))
                        .child(health_label(hp, max_hp)),
                )
            })
            .when_some(condition, |d, status| {
                d.child(
                    div()
                        .mt(px(4.))
                        .text_size(px(10.))
                        .line_height(px(12.))
                        .text_center()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgba(0xffda8bff))
                        .child(status),
                )
            });
        return detail
            .p(px(6.))
            .flex_row()
            .justify_start()
            .gap(px(6.))
            .bg(rgba(0x03090dff))
            .child(socket)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(picture)
                    .when(max_hp > 0., |d| d.child(bar)),
            );
    }
    // Use the whole selection bay for the authored portrait.
    // A bottom scrim keeps the caption readable over bright artwork.
    let caption_h = (font + 13.).round();
    let mut caption = div()
        .absolute()
        .bottom(px(3.))
        .left_0()
        .w_full()
        .h(px(caption_h))
        .px(px(6.))
        .flex()
        .items_center()
        .gap(px(5.))
        .text_color(rgba(0xf3f8fbff))
        .font_weight(FontWeight::SEMIBOLD)
        .child(div().flex_1().min_w_0().truncate().child(name));
    if max_hp > 0. {
        caption = caption.child(
            div()
                .flex_none()
                .text_color(rgba(health_tone(ratio)))
                .child(health_label(hp, max_hp)),
        );
    }
    detail = detail
        .when_some(side, |d, s| {
            let w = s.portrait_w;
            d.w(px(w))
                .h(px((w * 0.61).round()))
                .right(px(if s.left { s.width - w } else { 0. }))
                .border_color(rgba(0x66899aff))
                .text_size(px((font - 1.).max(10.)))
        })
        .p_0()
        .gap_0()
        .when_some(image, |d, art| {
            d.child(
                img(art)
                    .absolute()
                    .inset_0()
                    .size_full()
                    .object_fit(ObjectFit::Cover),
            )
        })
        // The bottom dock names the unit on its tab: keep the
        // card to the portrait and a health line.
        .when(side.is_some(), |d| {
            d.child(
                div()
                    .absolute()
                    .bottom_0()
                    .left_0()
                    .w_full()
                    .h(px(caption_h * 1.8))
                    .bg(gpui::linear_gradient(
                        180.,
                        gpui::linear_color_stop(rgba(0x030b1000), 0.),
                        gpui::linear_color_stop(rgba(0x030b10fa), 0.67),
                    )),
            )
        })
        .when_some(condition.filter(|_| side.is_some()), |d, status| {
            d.child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .px_1()
                    .py(px(2.))
                    .bg(rgba(0x03101cd9))
                    .text_color(rgba(0xffda8bff))
                    .child(status),
            )
        })
        .when(side.is_some(), |d| d.child(caption))
        .when(max_hp > 0., |d| {
            d.child(
                div()
                    .absolute()
                    .bottom_0()
                    .left_0()
                    .w_full()
                    .h(px(3.))
                    .bg(rgba(0x273842ff))
                    .child(
                        div()
                            .h_full()
                            .w(relative(ratio))
                            .bg(rgba(health_tone(ratio))),
                    ),
            )
        });
    detail
}
