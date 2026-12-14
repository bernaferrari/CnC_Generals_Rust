//! The purchase panel reads this match's rank snapshot. Purchases still
//! travel through the authoritative command bridge used by the control bar.
use super::native_commands::HudTip;
use super::*;
use gpui::{FontWeight, ObjectFit, img, linear_color_stop, linear_gradient, relative};
use gpui_kit::component::Icon;

fn promotion_name(raw: &str) -> String {
    let name = raw
        .trim_start_matches("Command_")
        .trim_start_matches("PurchaseScience")
        .trim_start_matches("SCIENCE_")
        .trim_start_matches('_');
    let base = name.trim_end_matches(['1', '2', '3']);
    let level = match &name[base.len()..] {
        "1" => " I",
        "2" => " II",
        "3" => " III",
        _ => "",
    };
    let stem = if level.is_empty() { name } else { base };
    let label = match stem {
        "A10ThunderboltMissileStrike" => "A-10 Strike".into(),
        "Paradrop" | "ParaDrop" => "Paradrop".into(),
        _ => super::native_bar::readable_template(stem),
    };
    format!("{label}{level}")
}

fn promotion_columns(width: f32) -> usize {
    if width >= 680. {
        3
    } else if width >= 534. {
        2
    } else {
        1
    }
}

// Follow actual science prerequisites. Empty WND slots, script-only
// entries and faction-specific starting levels must not split a branch.
fn branches<T>(items: Vec<T>, follows: impl Fn(&T, &T) -> bool) -> Vec<Vec<T>> {
    let mut result: Vec<Vec<T>> = Vec::new();
    for item in items {
        if let Some(chain) = result
            .iter_mut()
            .find(|chain| chain.last().is_some_and(|prev| follows(&item, prev)))
        {
            chain.push(item);
        } else {
            result.push(vec![item]);
        }
    }
    result
}

impl CnCGameEngine {
    pub(super) fn switch_native_hud(&mut self, enabled: bool) {
        if self.control_bar.native_hud() == enabled {
            return;
        }
        if self.game_client.diplomacy().is_active() {
            self.dismiss_communicator();
        }
        // The WND layout changes height only. Return its full horizontal
        // viewport before handing it a camera previously docked to a side.
        if !enabled && self.control_bar.native_side() {
            self.control_bar.set_native_position(
                game_client::gui::control_bar::control_bar::NativeHudPosition::Bottom,
            );
            self.control_bar
                .sync_native_viewport(&mut self.game_logic.session_view.camera);
        }
        let open = self.control_bar.get_science_state().is_visible;
        self.game_client.with_window_event_effects(None, |effects| {
            effects.with_manager(|manager, effects| {
                manager.set_native_layouts_only(enabled);
                if open {
                    self.control_bar.hide_purchase_science(manager);
                }
                if enabled {
                    self.control_bar.retire_hud_windows(manager, effects);
                }
                self.control_bar.set_native_hud(enabled);
            });
        });
        // Loading the legacy layouts borrows the same client. Release the
        // callback context first, then restore the previous panel visibility.
        if !enabled && self.presentation_or_boot_in_replay_game() {
            self.game_client.admit_replay_control_visibility(false);
        }
        self.ensure_gameplay_layouts();
        if open {
            self.game_client.with_window_event_effects(None, |effects| {
                effects.with_manager(|manager, effects| {
                    self.control_bar.show_purchase_science(manager, effects);
                });
            });
        }
    }

    pub(super) fn native_hud_text(&self, key: &str) -> String {
        if key.is_empty() {
            return String::new();
        }
        let value = self
            .game_client
            .window_manager_owner_ref()
            .with_manager_ref(|manager| manager.fetch_game_text(key));
        if value.starts_with("MISSING:") || value == key {
            return String::new();
        }
        value.replace('&', "").replace("\\n", " ").trim().to_owned()
    }
}

impl GeneralsGpuiHostView {
    pub(super) fn promotions(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let engine = self.engine.as_mut()?;
        let bar = &engine.control_bar;
        let state = bar.get_science_state();
        if !bar.native_hud()
            || !state.is_visible
            || engine.current_state != super::super::GameState::InGame
        {
            return None;
        }
        let rank = state.rank_level.max(1);
        let points = state.available_points.max(0);
        let progress = state.experience_progress.clamp(0., 1.);
        let rows = [
            &state.rank1_buttons,
            &state.rank3_buttons,
            &state.rank8_buttons,
        ]
        .map(|group| {
            group
                .iter()
                .filter(|b| !b.is_hidden && !b.command_name.is_empty())
                .filter_map(|b| {
                    Some((
                        bar.promotion_command(&b.command_name)?,
                        b.science_type,
                        b.is_enabled && !b.is_purchased,
                        b.is_purchased,
                    ))
                })
                .collect::<Vec<_>>()
        });
        let size = window.viewport_size();
        let width = (f32::from(size.width) - 36.).clamp(200., 900.);
        let height = (f32::from(size.height) - 40.).max(180.);
        let columns = promotion_columns(width);
        let narrow = width < 534.;
        let rail = if narrow { 0. } else { 80. };
        let pad = if narrow { 12. } else { 18. };
        let gap = 8.;
        let compact = height < 620.;
        let card_h = if compact { 54. } else { 66. };
        let mut body = div()
            .id("promotions-body")
            .flex()
            .flex_col()
            .px(px(pad))
            .py(px(6.))
            .min_h_0()
            .overflow_y_scroll();
        let mut can_decode = true;
        let mut number = 0usize;
        for (tier, buttons) in rows.into_iter().enumerate() {
            if buttons.is_empty() {
                continue;
            }
            let required = [1, 3, 5][tier];
            let unlocked = rank >= required || buttons.iter().any(|b| b.2 || b.3);
            let groups = branches(buttons, |next, previous| {
                engine
                    .game_logic
                    .receiving_module_content
                    .as_ref()
                    .and_then(|content| {
                        content
                            .science_facts_ref()
                            .definitions()
                            .find_science_info(next.1)
                    })
                    .is_some_and(|info| info.prereq_sciences.contains(&previous.1))
            });
            let (singles, upgrades): (Vec<_>, Vec<_>) =
                groups.into_iter().partition(|group| group.len() == 1);
            let standalone_count = singles.len();
            let available = width - 2. - 2. * pad - rail;
            let branch_columns = match upgrades.len() {
                4 if available >= 700. => 4,
                4 => columns.min(2),
                n => columns.min(n.max(1)),
            };
            let mut cards = div().flex().flex_1().min_w_0().flex_col().gap(px(gap));
            for (chain, groups) in [(false, singles), (true, upgrades)] {
                if groups.is_empty() {
                    continue;
                }
                let cols = if chain {
                    branch_columns
                } else {
                    columns.min(standalone_count)
                };
                let card_width = ((available - gap * (cols - 1) as f32) / cols as f32).floor();
                let mut band = div().flex().flex_none().flex_wrap().gap(px(gap));
                for group in groups {
                    let mut branch = div().flex().flex_none().w(px(card_width)).flex_col();
                    let mut prerequisite = None;
                    for (step, (button, science, enabled, acquired)) in
                        group.into_iter().enumerate()
                    {
                        if step > 0 {
                            branch =
                                branch.child(
                                    div().w(px(2.)).h(px(gap)).ml(px(card_width * 0.5 - 1.)).bg(
                                        rgba(if acquired || enabled {
                                            0xefc37aff
                                        } else {
                                            0x45617aff
                                        }),
                                    ),
                                );
                        }

                        let info = engine
                            .game_logic
                            .receiving_module_content
                            .as_ref()
                            .and_then(|content| {
                                content
                                    .science_facts_ref()
                                    .definitions()
                                    .find_science_info(science)
                            });
                        let cost = info
                            .map(|i| i.science_purchase_point_cost)
                            .unwrap_or_default();
                        let raw = info
                            .map(|i| i.name.as_str())
                            .or_else(|| button.sciences.first().map(String::as_str))
                            .unwrap_or(&button.command_name);
                        let mut title = info
                            .map(|i| engine.native_hud_text(&i.display_name))
                            .unwrap_or_default();
                        if title.is_empty() {
                            title = engine.native_hud_text(&button.text_label);
                        }
                        if title.is_empty() {
                            title = promotion_name(raw);
                        }
                        let mut description = info
                            .map(|i| engine.native_hud_text(&i.description))
                            .unwrap_or_default();
                        if description.is_empty() {
                            description = engine.native_hud_text(&button.descriptive_text);
                        }
                        let description = description
                            .lines()
                            .map(str::trim)
                            .filter(|line| !line.is_empty())
                            .collect::<Vec<_>>()
                            .join(" · ");
                        // Only add an inline summary if the whole description fits.
                        // The hover always retains the complete localized text.
                        let overview = !chain
                            && card_width > 500.
                            && !description.is_empty()
                            && description.chars().count() as f32 * 7. < card_width * 0.62;
                        let status = if acquired {
                            "Acquired".to_string()
                        } else if !unlocked {
                            format!("Rank {required} required")
                        } else if cost > 0 {
                            format!("{cost} {}", if cost == 1 { "point" } else { "points" })
                        } else {
                            String::new()
                        };
                        let detail = match &prerequisite {
                            Some(previous) if !enabled && !acquired => {
                                format!("Requires {previous}. {description}")
                            }
                            _ => description.clone(),
                        };
                        prerequisite = (!acquired).then(|| title.clone());
                        let hint = HudTip::new(
                            if status.is_empty() {
                                title.clone()
                            } else {
                                format!("{title} · {status}")
                            },
                            detail,
                            if enabled {
                                "Click to acquire"
                            } else if acquired || !unlocked {
                                ""
                            } else if points < cost {
                                "Earn more promotion points"
                            } else {
                                "Unavailable"
                            },
                        );
                        let artwork =
                            engine.promotion_artwork(&button.button_image, &mut can_decode);
                        let accent = if acquired {
                            0x73dfbbff
                        } else if enabled {
                            0xffd58aff
                        } else {
                            0x9badbfff
                        };
                        let mut card = div()
                            .id(("promotion", number))
                            .flex_none()
                            .w(px(card_width))
                            .h(px(card_h))
                            .flex()
                            .gap(px(10.))
                            .items_center()
                            .pr(px(8.))
                            .rounded_md()
                            .overflow_hidden()
                            .border_1()
                            .border_color(rgba(if acquired {
                                0x377967ff
                            } else if enabled {
                                0x887044ff
                            } else {
                                0x233a50ff
                            }))
                            .bg(rgba(if acquired {
                                0x10332fff
                            } else if enabled {
                                0x1a324aff
                            } else {
                                0x0e2032ff
                            }))
                            .children(artwork.map(|image| {
                                img(image)
                                    .w(px((card_h - 2.) * 1.25))
                                    .h_full()
                                    .flex_none()
                                    .object_fit(ObjectFit::Cover)
                                    .opacity(if acquired || enabled { 1. } else { 0.56 })
                            }))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.))
                                    .pl(px(2.))
                                    .child(
                                        div()
                                            .text_size(px(13.))
                                            .line_height(px(16.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(rgba(if enabled || acquired {
                                                0xf3f7fcff
                                            } else {
                                                0xadc1d4ff
                                            }))
                                            .child(title),
                                    )
                                    .when(unlocked && !status.is_empty(), |d| {
                                        d.child(
                                            div()
                                                .text_size(px(11.))
                                                .line_height(px(13.))
                                                .text_color(rgba(accent))
                                                .child(status),
                                        )
                                    }),
                            )
                            .when(overview, |d| {
                                d.child(
                                    div()
                                        .w(px(card_width * 0.62))
                                        .text_size(px(12.))
                                        .text_color(rgba(0x9cb4caff))
                                        .truncate()
                                        .child(description),
                                )
                            })
                            .when(acquired, |d| {
                                d.child(
                                    Icon::default()
                                        .path("icons/check.svg")
                                        .size(px(16.))
                                        .text_color(rgba(accent)),
                                )
                            })
                            .tooltip(move |_, cx| cx.new(|_| hint.clone()).into());
                        number += 1;
                        if enabled {
                            let name = button.command_name;
                            card = card
                                .cursor_pointer()
                                .hover(|s| s.bg(rgba(0x1e3c58ff)).border_color(rgba(0xffce78ff)))
                                .on_click(cx.listener(move |view, _, _, cx| {
                                    if let Some(engine) = view.engine.as_mut() {
                                        let player = engine.local_player_id_for_ui();
                                        if let Some(ui) =
                                            engine.game_client.in_game_ui_subsystem_mut()
                                        {
                                            engine
                                                .control_bar
                                                .request_native_promotion(&name, player, ui);
                                        }
                                    }
                                    cx.notify();
                                }));
                        }
                        branch = branch.child(card);
                    }
                    band = band.child(branch);
                }
                cards = cards.child(band);
            }
            let tone = if unlocked { 0xffd182ff } else { 0x879fb8ff };
            let badge = div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(4.))
                .when(!narrow, |d| d.w(px(rail)).flex_col().pt(px(5.)).pr(px(16.)))
                .text_color(rgba(tone))
                .font_weight(FontWeight::BOLD)
                .child(div().text_size(px(11.)).child("RANK"))
                .child(
                    div()
                        .text_size(px(if narrow { 14. } else { 25. }))
                        .line_height(px(if narrow { 16. } else { 26. }))
                        .child(required.to_string()),
                );
            body = body.child(
                div()
                    .flex()
                    .flex_none()
                    .items_start()
                    .when(narrow, |d| d.flex_col().gap(px(8.)))
                    .when(tier > 0, |d| d.border_t_1().border_color(rgba(0x25394aff)))
                    .py(px(if compact { 12. } else { 16. }))
                    .child(badge)
                    .child(cards.when(narrow, |d| d.flex_none().w_full())),
            );
        }
        if number == 0 {
            body = body.child(
                div()
                    .text_sm()
                    .child("No promotions available in this mission."),
            );
        }
        let close = div()
            .id("close-promotions")
            .cursor_pointer()
            .px_3()
            .h(px(32.))
            .flex()
            .items_center()
            .border_1()
            .border_color(rgba(0x48647aff))
            .rounded_sm()
            .text_sm()
            .bg(rgba(0x203950ff))
            .hover(|s| s.bg(rgba(0x335471ff)))
            .child("Close")
            .on_click(cx.listener(|view, _, _, cx| {
                if let Some(engine) = view.engine.as_mut() {
                    engine
                        .game_client
                        .window_manager_owner_ref()
                        .with_manager(|manager| {
                            engine.control_bar.hide_purchase_science(manager);
                        });
                }
                cx.notify();
            }));
        let header = div()
            .flex()
            .items_center()
            .gap(px(12.))
            .flex_none()
            .p(px(pad))
            .bg(linear_gradient(
                90.,
                linear_color_stop(rgba(0x18344dff), 0.),
                linear_color_stop(rgba(0x102338ff), 1.),
            ))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(px(if narrow { 17. } else { 22. }))
                            .font_weight(FontWeight::BOLD)
                            .child("Promotions"),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(rgba(0xb6ccddff))
                            .child(format!("Rank {rank}")),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(14.))
                    .text_color(rgba(0xffd182ff))
                    .child(Icon::default().path("icons/star.svg").size(px(17.)))
                    .child(if narrow {
                        points.to_string()
                    } else {
                        format!(
                            "{points} {} available",
                            if points == 1 { "point" } else { "points" }
                        )
                    }),
            )
            .child(close);
        Some(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .bg(rgba(0x02091088))
                .child(
                    div()
                        .id("promotions")
                        .occlude()
                        .w(px(width))
                        .max_h(px(height))
                        .flex()
                        .flex_col()
                        .overflow_hidden()
                        .rounded_lg()
                        .bg(rgba(0x081725ff))
                        .border_1()
                        .border_color(rgba(0x405e76ff))
                        .text_color(rgba(0xe4f0fcff))
                        .child(header)
                        .child(
                            div()
                                .h(px(2.))
                                .flex_none()
                                .bg(rgba(0x284052ff))
                                .child(div().h_full().w(relative(progress)).bg(rgba(0xe8b361ff))),
                        )
                        .child(body),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn promotion_chains_keep_standalones_and_follow_prerequisites_after_hidden_slots() {
        let rows = branches(vec![1, 4, 7, 5, 8, 6, 9], |&next, &prev| {
            next == prev + 1 && next != 7
        });
        assert_eq!(rows, vec![vec![1], vec![4, 5, 6], vec![7, 8, 9]]);
    }

    #[test]
    fn promotion_labels_preserve_level_and_split_internal_names() {
        assert_eq!(promotion_name("SCIENCE_PaladinTank"), "Paladin Tank");
        assert_eq!(
            promotion_name("SCIENCE_A10ThunderboltMissileStrike2"),
            "A-10 Strike II"
        );
        assert_eq!(promotion_name("SCIENCE_ParaDrop3"), "Paradrop III");
    }
    #[test]
    fn promotion_columns_adapt_to_available_width() {
        assert_eq!([320., 600., 900.].map(promotion_columns), [1, 2, 3]);
    }
}
