//! The match HUD reads the same frozen selection and economy as the command
//! bridge. Layout and pointer ownership are entirely local to the GPUI view.
use super::*;
use game_client::gui::control_bar::ControlBarStage;
use gpui::{FontWeight, ObjectFit, img, relative};

impl CnCGameEngine {
    fn hud_template_label(&self, name: &str) -> String {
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

    pub(in crate::cnc_game_engine) fn native_bar_visible(&self) -> bool {
        self.control_bar.native_hud()
            && self.current_state == super::super::GameState::InGame
            && !self.game_logic.cinematic_letterbox()
            && self.control_bar.get_control_bar_stage() != ControlBarStage::Hidden
    }
}

fn readable_template(name: &str) -> String {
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
        let font = (width / 78.).clamp(10., 15.);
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
        let mut tools = div()
            .w_full()
            .h(px(33.))
            .flex()
            .items_center()
            .justify_between()
            .bg(rgba(0x12263aff))
            .border_b_1()
            .border_color(rgba(0x314c64ff))
            .px_2();
        let button = |id: &'static str, label: String, action: fn(&mut CnCGameEngine)| {
            div()
                .id(id)
                .h_full()
                .flex()
                .items_center()
                .px_2()
                .cursor_pointer()
                .hover(|d| d.bg(rgba(0x29465eff)))
                .child(label)
                .on_click(cx.listener(move |view, _, _, cx| {
                    if let Some(engine) = view.engine.as_mut() {
                        action(engine);
                        cx.notify();
                    }
                }))
        };
        tools = tools
            .child(button("hud-menu", "Menu".into(), |e| {
                if let Err(err) = e.host_toggle_retail_quit_menu() {
                    warn!("Cannot open pause menu: {err}");
                }
            }))
            .child(button(
                "hud-briefing",
                if frame.game_mode == crate::game_logic::GameMode::SinglePlayer {
                    "Briefing"
                } else {
                    "Roster"
                }
                .into(),
                CnCGameEngine::toggle_diplomacy_panel_hotkey,
            ));
        if !replay {
            let idle = frame
                .objects
                .iter()
                .filter(|o| crate::cnc_game_engine::selection::modern_idle_builder(frame, o))
                .count();
            tools = tools
                .child(button(
                    "hud-idle",
                    format!("Idle  {idle}"),
                    CnCGameEngine::host_select_next_idle_worker_from_control_bar,
                ))
                .child(
                    div()
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgba(0xffd188ff))
                        .child(format!("$ {}", frame.local_supplies)),
                );
            if frame.local_power_consumed > 0 || frame.local_power_produced > 0 {
                tools = tools.child(
                    div()
                        .text_color(rgba(
                            if frame.local_power_consumed > frame.local_power_produced {
                                0xff936aff
                            } else {
                                0x8bdbc7ff
                            },
                        ))
                        .child(format!(
                            "Power  {} / {}",
                            frame.local_power_consumed, frame.local_power_produced
                        )),
                );
            }
            tools = tools.child(button(
                "hud-rank",
                format!("Promotions  {}", frame.local_science_purchase_points),
                CnCGameEngine::try_purchase_next_generals_science,
            ));
        }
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
            .p_2()
            .flex()
            .flex_col()
            .justify_center()
            .gap_1()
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
            detail = detail.child(
                div()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(name),
            );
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
            if frame.is_owned_by_local(object) && !replay && !object.production_queue.is_empty() {
                let producer = object.id;
                let item = &object.production_queue[0];
                let label = engine.hud_template_label(&item.template_name);
                detail = detail
                    .child(
                        div()
                            .truncate()
                            .child(format!("{:.0}%  {label}", item.progress_ratio * 100.)),
                    )
                    .child(meter(item.progress_ratio, 0xffca73ff));
                let mut queue = div().flex().gap_1().w_full();
                for (index, item) in object.production_queue.iter().enumerate().take(9) {
                    let template = item.template_name.clone();
                    queue = queue.child(
                        div()
                            .id(("cancel-production", index))
                            .flex_1()
                            .flex()
                            .justify_center()
                            .cursor_pointer()
                            .rounded_sm()
                            .bg(rgba(0x244058ff))
                            .hover(|d| d.bg(rgba(0x983f39ff)))
                            .child((index + 1).to_string())
                            .on_click(cx.listener(move |view, _, _, cx| {
                                if let Some(e) = view.engine.as_mut()
                                    && e.presentation_ro(producer).is_some_and(|p| {
                                        p.production_queue
                                            .get(index)
                                            .is_some_and(|i| i.template_name == template)
                                    })
                                {
                                    e.host_queue_cancel_production_at_index(
                                        e.current_player_id,
                                        producer,
                                        index,
                                    );
                                    cx.notify();
                                }
                            })),
                    );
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
                    .map(|&id| (id, frame.selected_portraits.get(&id).cloned().flatten()))
                    .collect::<Vec<_>>();
                let mut row = div().flex().flex_wrap().w_full();
                let cell_h = (height - 52.) / if count > 6 { 2. } else { 1. };
                let cell_w = (width * 0.235 - 18.) / (count.min(6) as f32);
                let mut decode = true;
                for (i, (id, key)) in cards.into_iter().enumerate() {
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
                        card = card.child((i + 1 + page * n).to_string());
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
                .child(format!("{}:{:02}", seconds / 60, seconds % 60));
        }
        Some(strip.child(detail).into_any_element())
    }
}
