//! The purchase panel reads this match's rank snapshot. Purchases still
//! travel through the authoritative command bridge used by the control bar.
use super::*;
use gpui::{FontWeight, ObjectFit, img, relative};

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
            self.control_bar.sync_native_viewport(&mut self.game_logic.session_view.camera);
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
                        b.is_enabled && !b.is_purchased,
                        b.is_purchased,
                    ))
                })
                .collect::<Vec<_>>()
        });
        let size = window.viewport_size();
        let width = (f32::from(size.width) - 32.).clamp(200., 960.);
        let height = (f32::from(size.height) - 48.).max(180.);
        let columns = ((width - 24.) / 265.).floor().clamp(1., 3.);
        let card_width = ((width - 34.) - 8. * (columns - 1.)) / columns;
        let mut body = div()
            .id("promotions-body")
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .min_h_0()
            .overflow_y_scroll();
        let mut can_decode = true;
        let mut number = 0usize;
        for (tier, buttons) in rows.into_iter().enumerate() {
            if buttons.is_empty() {
                continue;
            }
            let mut cards = div().flex().flex_wrap().gap_2();
            for (button, enabled, acquired) in buttons {
                let mut title = engine.native_hud_text(&button.text_label);
                if title.is_empty() {
                    title = button
                        .sciences
                        .first()
                        .unwrap_or(&button.command_name)
                        .trim_start_matches("SCIENCE_")
                        .trim_start_matches("Command_")
                        .replace('_', " ");
                }
                let description = engine.native_hud_text(&button.descriptive_text);
                let artwork = engine.promotion_artwork(&button.button_image, &mut can_decode);
                let mut card = div()
                    .id(("promotion", number))
                    .w(px(card_width))
                    .flex()
                    .gap_2()
                    .items_center()
                    .p_2()
                    .rounded_md()
                    .border_1()
                    .border_color(rgba(if acquired {
                        0x458778ff
                    } else if enabled {
                        0x587998ff
                    } else {
                        0x26394cff
                    }))
                    .bg(rgba(if acquired { 0x102f32ff } else { 0x102337ff }))
                    .children(artwork.map(|image| {
                        img(image)
                            .w(px(58.))
                            .h(px(46.))
                            .rounded_sm()
                            .flex_none()
                            .object_fit(ObjectFit::Cover)
                            .opacity(if acquired || enabled { 1. } else { 0.48 })
                    }))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgba(if enabled || acquired {
                                        0xf0f6ffff
                                    } else {
                                        0xa3b6caff
                                    }))
                                    .child(title),
                            )
                            .when(!description.is_empty(), |d| {
                                d.child(
                                    div()
                                        .text_xs()
                                        .text_color(rgba(0xadc1d5ff))
                                        .child(description),
                                )
                            })
                            .when(acquired, |d| {
                                d.child(
                                    div()
                                        .text_xs()
                                        .text_color(rgba(0x8ce1c1ff))
                                        .child("Acquired"),
                                )
                            }),
                    );
                number += 1;
                if enabled {
                    let name = button.command_name;
                    card = card
                        .cursor_pointer()
                        .hover(|s| s.bg(rgba(0x1e3c58ff)).border_color(rgba(0xffce78ff)))
                        .on_click(cx.listener(move |view, _, _, cx| {
                            if let Some(engine) = view.engine.as_mut() {
                                let player = engine.local_player_id_for_ui();
                                if let Some(ui) = engine.game_client.in_game_ui_subsystem_mut() {
                                    engine
                                        .control_bar
                                        .request_native_promotion(&name, player, ui);
                                }
                            }
                            cx.notify();
                        }));
                }
                cards = cards.child(card);
            }
            body = body.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgba(0xb3c9dfff))
                            .child(format!("RANK {}", [1, 3, 5][tier])),
                    )
                    .child(cards),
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
            .py_1()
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
        Some(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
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
                        .bg(rgba(0x081828fc))
                        .border_1()
                        .border_color(rgba(0x425e79ff))
                        .text_color(rgba(0xe4f0fcff))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_3()
                                .justify_between()
                                .flex_none()
                                .p_4()
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap_1()
                                        .child(
                                            div()
                                                .text_base()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(rgba(0xfbd184ff))
                                                .child("PROMOTIONS"),
                                        )
                                        .child(div().text_sm().child(format!(
                                            "Rank {rank}  ·  {points} {} available",
                                            if points == 1 { "point" } else { "points" }
                                        ))),
                                )
                                .child(close),
                        )
                        .child(
                            div()
                                .h(px(3.))
                                .flex_none()
                                .bg(rgba(0x233d55ff))
                                .child(div().h_full().w(relative(progress)).bg(rgba(0xe8b361ff))),
                        )
                        .child(body),
                )
                .into_any_element(),
        )
    }
}
