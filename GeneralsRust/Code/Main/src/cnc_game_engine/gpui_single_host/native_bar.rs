//! The match HUD reads the same frozen selection and economy as the command
//! bridge. Layout and pointer ownership are entirely local to the GPUI view.
use super::native_commands::HudTip;
use super::*;
use crate::presentation_frame::PresentationProductionItem;
use game_client::gui::control_bar::{ControlBarStage, MAX_BUILD_QUEUE_BUTTONS};
use gpui::{FontWeight, ObjectFit, img, relative};

impl CnCGameEngine {
    pub(super) fn hud_template_label(&self, name: &str) -> String {
        let upgrade = self.game_logic.upgrade_template(name);
        let value = self
            .game_logic
            .get_templates()
            .get(name)
            .map(|t| t.display_name.as_str())
            .or_else(|| upgrade.as_ref().map(|u| u.get_display_name().as_str()))
            .unwrap_or(name);
        if value.contains(':') {
            let translated = self.native_hud_text(value);
            if !translated.is_empty() {
                return translated;
            }
        } else if value != name && !value.is_empty() {
            return value.to_string();
        }
        readable_template(name)
    }

    fn production_cameo(&self, item: &PresentationProductionItem) -> Option<String> {
        let template = &item.template_name;
        let art = if item.is_upgrade {
            self.game_logic.upgrade_template(template).map(|upgrade| {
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

    pub(in crate::cnc_game_engine) fn native_bar_visible(&self) -> bool {
        self.control_bar.native_hud()
            && self.current_state == super::super::GameState::InGame
            && !self.game_logic.cinematic_letterbox()
            && self.control_bar.get_control_bar_stage() != ControlBarStage::Hidden
    }
}

pub(super) fn readable_template(name: &str) -> String {
    let mut text = String::new();
    let mut was_lower = false;
    for c in name.chars() {
        if c.is_uppercase() && was_lower {
            text.push(' ');
        }
        text.push(if c == '_' { ' ' } else { c });
        was_lower = c.is_lowercase();
    }
    text
}

fn compact_label(label: &str) -> String {
    label
        .split_whitespace()
        .filter_map(|word| word.chars().next())
        .take(2)
        .collect::<String>()
        .to_uppercase()
}

fn formatted_supplies(value: u64) -> String {
    let digits = value.to_string();
    let mut output = String::from("$");
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            output.push(',');
        }
        output.push(digit);
    }
    output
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

fn meter(fraction: f32, color: u32) -> gpui::Div {
    div()
        .w_full()
        .h(px(4.))
        .rounded_sm()
        .overflow_hidden()
        .bg(rgba(0x314960ff))
        .child(
            div()
                .h_full()
                .w(relative(fraction.clamp(0., 1.)))
                .bg(rgba(color)),
        )
}

impl GeneralsGpuiHostView {
    pub(super) fn native_bar(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let engine = self.engine.as_mut()?;
        let frame = engine.last_presentation_frame.as_ref()?;
        let width = f32::from(window.viewport_size().width);
        let height = game_client::gui::control_bar::ControlBar::native_grid_height(width);
        let compact = width < 820.;
        let font = (width / 76.).clamp(11., 15.);
        let padding = if compact { 5. } else { 8. };
        let tips = !engine.receiving_tooltips_disabled();
        let replay = engine.presentation_or_boot_in_replay_game();
        let mut strip = div()
            .absolute()
            .bottom_0()
            .left_0()
            .w_full()
            .h(px(height + 34.))
            .occlude()
            .bg(rgba(0x091727fb))
            .border_t_1()
            .border_color(rgba(0x6588a6ff))
            .text_size(px(font))
            .text_color(rgba(0xe4f0fbff));
        let button = |id: &'static str,
                      label: &'static str,
                      count: Option<u32>,
                      help: &'static str,
                      action: fn(&mut CnCGameEngine)| {
            let accent = count.is_some_and(|n| n > 0);
            let tip = HudTip::new(label.into(), help.into(), "");
            div()
                .id(id)
                .h(px(25.))
                .rounded_sm()
                .flex()
                .items_center()
                .gap_1()
                .px(px(if compact { 5. } else { 9. }))
                .bg(rgba(if accent { 0x2d4052ff } else { 0x1a3249ff }))
                .cursor_pointer()
                .font_weight(FontWeight::SEMIBOLD)
                .hover(|d| d.bg(rgba(0x32536eff)).text_color(rgba(0xffffffff)))
                .child(label)
                .children(count.map(|value| {
                    div()
                        .min_w(px(15.))
                        .flex()
                        .justify_center()
                        .text_color(rgba(if accent { 0xffd184ff } else { 0x94aec4ff }))
                        .child(value.to_string())
                }))
                .when(tips, |b| {
                    b.tooltip(move |_, cx| cx.new(|_| tip.clone()).into())
                })
                .on_click(cx.listener(move |view, _, _, cx| {
                    if let Some(engine) = view.engine.as_mut() {
                        action(engine);
                        cx.notify();
                    }
                }))
        };
        let mut left = div()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap_1()
            .child(button(
                "hud-menu",
                "Menu",
                None,
                "Open the pause menu",
                |e| {
                    if let Err(err) = e.host_toggle_retail_quit_menu() {
                        warn!("Cannot open pause menu: {err}");
                    }
                },
            ))
            .child(button(
                "hud-briefing",
                if frame.game_mode == crate::game_logic::GameMode::SinglePlayer {
                    "Briefing"
                } else {
                    "Roster"
                },
                None,
                "View mission and player information",
                CnCGameEngine::toggle_diplomacy_panel_hotkey,
            ));
        let mut right = div()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .justify_end()
            .gap(px(if compact { 6. } else { 14. }));
        let mut tools = div()
            .w_full()
            .h(px(33.))
            .flex()
            .items_center()
            .justify_between()
            .bg(rgba(0x102438ff))
            .border_b_1()
            .border_color(rgba(0x304b65ff))
            .px(px(padding));
        if !replay {
            let idle = frame
                .objects
                .iter()
                .filter(|o| crate::cnc_game_engine::selection::modern_idle_builder(frame, o))
                .count();
            left = left.child(button(
                "hud-idle",
                if compact { "Idle" } else { "Idle builders" },
                Some(idle as u32),
                "Select the next idle builder",
                CnCGameEngine::host_select_next_idle_worker_from_control_bar,
            ));
            if frame.local_power_consumed > 0 || frame.local_power_produced > 0 {
                let deficit = frame.local_power_consumed > frame.local_power_produced;
                let ratio =
                    frame.local_power_consumed as f32 / (frame.local_power_produced as f32).max(1.);
                let color = if deficit { 0xff946bff } else { 0x82d8baff };
                let power = format!(
                    "Power  {} / {}",
                    frame.local_power_consumed, frame.local_power_produced
                );
                right = right.child(
                    div()
                        .id("hud-energy")
                        .flex()
                        .flex_col()
                        .justify_center()
                        .gap(px(2.))
                        .line_height(px(font + 2.))
                        .text_color(rgba(color))
                        .child(power)
                        .child(meter(ratio, color))
                        .when(tips, |b| {
                            b.tooltip(move |_, cx| {
                                cx.new(|_| {
                                    HudTip::new(
                                        "Power".into(),
                                        "Consumption / production".into(),
                                        if deficit { "Low power" } else { "" },
                                    )
                                })
                                .into()
                            })
                        }),
                );
            }
            right = right.child(button(
                "hud-rank",
                "Promotions",
                Some(frame.local_science_purchase_points.max(0) as u32),
                "Spend available promotion points",
                CnCGameEngine::try_purchase_next_generals_science,
            ));
        }
        tools = tools
            .child(left)
            .when(!replay, |tools| {
                tools.child(
                    div()
                        .h_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .min_w(px(if compact { 84. } else { 124. }))
                        .px_2()
                        .border_x_1()
                        .border_color(rgba(0x365169ff))
                        .bg(rgba(0x091a2bff))
                        .font_weight(FontWeight::BOLD)
                        .text_size(px(font + 2.))
                        .text_color(rgba(0xffd188ff))
                        .child(formatted_supplies(frame.local_supplies as u64)),
                )
            })
            .child(right);
        strip = strip.child(tools);
        if !replay && let Some(player) = engine.game_logic.get_player(engine.current_player_id) {
            let mut groups = div()
                .absolute()
                .left(px(width * 0.24))
                .bottom(px(height + 40.))
                .flex()
                .gap_1();
            for slot in (1..=9).chain([0]) {
                let Some(ids) = player.hotkey_squad(slot) else {
                    continue;
                };
                let count = ids
                    .iter()
                    .filter_map(|id| engine.presentation_ro(*id))
                    .filter(|unit| !unit.destroyed && !unit.sold && frame.is_owned_by_local(unit))
                    .count();
                if count == 0 {
                    continue;
                }
                groups = groups.child(
                    div()
                        .id(("hud-group", slot as usize))
                        .cursor_pointer()
                        .occlude()
                        .flex()
                        .items_center()
                        .gap_1()
                        .px_1()
                        .py_1()
                        .rounded_sm()
                        .bg(rgba(0x0d2339f5))
                        .hover(|d| d.bg(rgba(0x294766ff)))
                        .child(
                            div()
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgba(0xffce80ff))
                                .child(slot.to_string()),
                        )
                        .child(count.to_string())
                        .on_click(cx.listener(move |view, _, _, cx| {
                            if let Some(e) = view.engine.as_mut() {
                                e.handle_control_group_hotkey(slot);
                                cx.notify();
                            }
                        })),
                );
            }
            strip = strip.child(groups);
        }
        let mut detail = div()
            .absolute()
            .bottom_0()
            .right_0()
            .w(relative(0.235))
            .h(px(height))
            .border_l_1()
            .border_color(rgba(0x304761ff))
            .p(px(padding))
            .flex()
            .flex_col()
            .line_height(px(font + 3.))
            .justify_center()
            .gap(px(3.))
            .overflow_hidden();
        let selected = frame
            .selected
            .first()
            .and_then(|id| engine.presentation_ro(*id));
        let portrait = frame
            .selected
            .first()
            .and_then(|id| frame.selected_portraits.get(id))
            .cloned()
            .flatten();
        if let Some(object) = selected {
            let name = if frame.selected.len() > 1 {
                format!("{} selected", frame.selected.len())
            } else {
                engine.hud_template_label(&object.template_name)
            };
            let show_queue =
                frame.is_owned_by_local(object) && !replay && !object.production_queue.is_empty();
            let compact_queue = show_queue && height < 104. && object.production_queue.len() > 4;
            let mut title = div().flex().items_center().gap_1().justify_between().child(
                div()
                    .min_w_0()
                    .flex_1()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(name),
            );
            if compact_queue {
                title = title.child(
                    div()
                        .flex_none()
                        .text_color(rgba(0xffd188ff))
                        .child(format!(
                            "{:.0}%",
                            object.production_queue[0].progress_ratio.clamp(0., 1.) * 100.
                        )),
                );
            }
            detail = detail.child(title);
            if object.health_max > 0. {
                let hp = object.health_current / object.health_max;
                detail = detail.child(meter(
                    hp,
                    if hp < 0.25 {
                        0xf28262ff
                    } else if hp < 0.5 {
                        0xffce75ff
                    } else {
                        0x5ad3aeff
                    },
                ));
            }
            if show_queue {
                let producer = object.id;
                let pending = object.production_queue.len();
                let progress = object.production_queue[0].progress_ratio.clamp(0., 1.);
                let cards = object
                    .production_queue
                    .iter()
                    .take(MAX_BUILD_QUEUE_BUTTONS)
                    .map(|item| {
                        (
                            item.template_name.clone(),
                            item.is_upgrade,
                            engine.hud_template_label(&item.template_name),
                            engine.production_cameo(item),
                        )
                    })
                    .collect::<Vec<_>>();
                let (cols, cell_w, cell_h) = queue_cell(
                    width * 0.235 - 2. * padding - 2.,
                    queue_space(height, padding, font, compact_queue),
                    cards.len(),
                );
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
                if !compact_queue {
                    detail = detail.child(heading);
                }
                detail = detail.child(meter(progress, 0xffca73ff));
                let mut queue = div().flex().flex_col().gap(px(2.)).w_full().flex_none();
                let mut row = div().flex().gap(px(2.));
                let mut decode = true;
                let count = cards.len();
                for (index, (template, upgrade, title, art)) in cards.into_iter().enumerate() {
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
                        format!("{status} · {} of {pending}", index + 1),
                        if upgrade {
                            "Click to cancel research"
                        } else {
                            "Click to cancel production"
                        },
                    );
                    let mut card = div()
                        .id(("cancel-production", index))
                        .group("production-item")
                        .w(px(cell_w))
                        .h(px(cell_h))
                        .relative()
                        .flex_none()
                        .overflow_hidden()
                        .rounded_sm()
                        .border_1()
                        .border_color(rgba(if index == 0 { 0xffcc75ff } else { 0x56738fff }))
                        .bg(rgba(0x213e58ff))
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
                    if tips {
                        card = card.tooltip(move |_, cx| cx.new(|_| hint.clone()).into());
                    }
                    row = row.child(card.on_click(cx.listener(move |view, _, _, cx| {
                        let Some(e) = view.engine.as_mut() else {
                            return;
                        };
                        if e.last_presentation_frame
                            .as_ref()
                            .and_then(|f| f.selected.first())
                            .copied()
                            == Some(producer)
                            && e.presentation_ro(producer).is_some_and(|p| {
                                p.production_queue.len() == pending
                                    && p.production_queue.get(index).is_some_and(|i| {
                                        i.template_name == template && i.is_upgrade == upgrade
                                    })
                            })
                            && e.host_queue_cancel_production_at_index(
                                e.current_player_id,
                                producer,
                                index,
                            )
                        {
                            e.play_receiving_ui_cue("GUICommandBarClick", None);
                            cx.notify();
                        }
                    })));
                    if (index + 1) % cols == 0 || index + 1 == count {
                        queue = queue.child(row);
                        row = div().flex().gap(px(2.));
                    }
                }
                detail = detail.child(queue);
            } else if frame.selected.len() > 1 && frame.is_owned_by_local(object) && !replay {
                let count = frame.selected.len();
                let pages = if count > 12 { count.div_ceil(11) } else { 1 };
                let page = engine
                    .gpui_menu
                    .as_ref()
                    .map_or(0, |h| h.portrait_page % pages);
                let n = if pages > 1 { 11 } else { 12 };
                let cards = frame
                    .selected
                    .iter()
                    .skip(page * n)
                    .take(n)
                    .map(|&id| {
                        let label = engine
                            .presentation_ro(id)
                            .map(|unit| engine.hud_template_label(&unit.template_name))
                            .unwrap_or_else(|| "Unit".into());
                        (
                            id,
                            frame.selected_portraits.get(&id).cloned().flatten(),
                            label,
                        )
                    })
                    .collect::<Vec<_>>();
                let mut row = div().flex().flex_wrap().w_full();
                let cell_h = (height - 52.) / if count > 6 { 2. } else { 1. };
                let cell_w = (width * 0.235 - 18.) / (count.min(6) as f32);
                let mut decode = true;
                for (id, key, label) in cards {
                    let hint = HudTip::new(
                        label.clone(),
                        "Ctrl-click to select this type".into(),
                        "Shift-click to remove from selection",
                    );
                    let image = key.and_then(|k| engine.promotion_artwork(&k, &mut decode));
                    let mut card = div()
                        .id(("hud-portrait", id.0 as usize))
                        .w(px(cell_w))
                        .h(px(cell_h))
                        .p_px()
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_center()
                        .hover(|d| d.bg(rgba(0xffcf7dff)));
                    if let Some(image) = image {
                        card = card.child(img(image).size_full().object_fit(ObjectFit::Contain));
                    } else {
                        card = card.child(compact_label(&label));
                    }
                    if tips {
                        card = card.tooltip(move |_, cx| cx.new(|_| hint.clone()).into());
                    }
                    row = row.child(card.on_click(cx.listener(move |view, _, window, cx| {
                        if let Some(e) = view.engine.as_mut() {
                            let mods = window.modifiers();
                            e.select_hud_portrait(id, mods.control, mods.shift);
                            cx.notify();
                        }
                    })));
                }
                if pages > 1 {
                    row = row.child(
                        div()
                            .id("hud-next-portraits")
                            .w(px(cell_w))
                            .h(px(cell_h))
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_sm()
                            .bg(rgba(0x1c3852ff))
                            .hover(|s| s.bg(rgba(0x365672ff)))
                            .when(tips, |card| {
                                card.tooltip(move |_, cx| {
                                    cx.new(|_| {
                                        HudTip::new(
                                            "Next group".into(),
                                            format!("Page {} of {pages}", page + 1),
                                            "",
                                        )
                                    })
                                    .into()
                                })
                            })
                            .child("›")
                            .on_click(cx.listener(move |view, _, _, cx| {
                                if let Some(host) =
                                    view.engine.as_mut().and_then(|e| e.gpui_menu.as_mut())
                                {
                                    host.portrait_page = (page + 1) % pages;
                                    cx.notify();
                                }
                            })),
                    );
                }
                detail = detail.child(row);
            } else if let Some(image) =
                portrait.and_then(|n| engine.promotion_artwork(&n, &mut true))
            {
                detail = detail.child(
                    img(image)
                        .w_full()
                        .h(px(height - 51.))
                        .object_fit(ObjectFit::Contain),
                );
            }
        } else {
            let seconds = frame.total_play_time_seconds as u32;
            detail = detail
                .child(
                    div()
                        .text_color(rgba(0xffce80ff))
                        .child(format!("Rank  {}", frame.local_rank_level)),
                )
                .child(meter(
                    frame.local_rank_progress_percent() as f32 / 100.,
                    0xffce80ff,
                ))
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .child(div().text_color(rgba(0xa3bbceff)).child("Match time"))
                        .child(crate::gpui_menu::match_clock(seconds)),
                );
        }
        Some(strip.child(detail).into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use game_client::gui::control_bar::ControlBar;

    #[test]
    fn queue_cameos_fit_at_every_length_from_small_window_to_4k() {
        for width in [640., 800., 820., 960., 1120., 1440., 1920., 3840.] {
            let padding = if width < 820. { 5. } else { 8. };
            let height = ControlBar::native_grid_height(width);
            let font = (width / 76.).clamp(11., 15.);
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

    #[test]
    fn hud_labels_and_prices_stay_readable_without_art() {
        assert_eq!(compact_label("Power Plant"), "PP");
        assert_eq!(readable_template("CommandCenter"), "Command Center");
        assert_eq!(formatted_supplies(0), "$0");
        assert_eq!(formatted_supplies(900), "$900");
        assert_eq!(formatted_supplies(12000), "$12,000");
        assert_eq!(formatted_supplies(1234567), "$1,234,567");
    }
}
