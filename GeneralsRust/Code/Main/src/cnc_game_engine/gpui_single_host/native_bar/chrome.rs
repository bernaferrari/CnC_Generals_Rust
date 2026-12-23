//! Dock/sidebar strip chrome: backing, utility keys, power rail, cash readout,
//! home button, unit plaque and general rank badge.
use super::super::native_commands::HudTip;
use super::super::native_dock::{DockHousing, RAIL_H};
use super::super::native_economy::active_producer;
use super::super::native_side::{Housing, SideHud};
use super::*;
use crate::presentation_frame::PresentationFrame;
use gpui::FontWeight;

// Both levels share a scale. Leave headroom for new supply, but keep
// the demand marker visible even during a complete outage.
fn power_levels(supply: i32, demand: i32) -> (f32, f32) {
    let range = (supply.max(demand).max(8) as f32 * 1.15).ceil();
    (supply.max(0) as f32 / range, demand.max(0) as f32 / range)
}

fn power_rail(side: SideHud, supply: i32, demand: i32, tips: bool) -> impl IntoElement {
    let (capacity, load) = power_levels(supply, demand);
    let deficit = demand > supply;
    let tint = if deficit {
        0xff644dff
    } else if demand == supply && demand > 0 {
        0xffce58ff
    } else {
        0x4de1a3ff
    };
    let w = side.power_w - 2.;
    let h = side.cash_y - 18.;
    let bar_h = h - w - 6.;
    let segments = (bar_h / 5.).round().clamp(12., 48.) as usize;
    let hint = HudTip::new(
        "Power".into(),
        format!("{demand} used · {supply} produced"),
        if deficit { "Low power" } else { "" },
    );
    div()
        .id("side-power")
        .absolute()
        .top(px(9.))
        .left(px(if side.left { side.width - 9. - w } else { 9. }))
        .w(px(w))
        .h(px(h))
        .bg(rgba(0x030d13ff))
        .border_1()
        .border_color(rgba(0x456379ff))
        .rounded(px(2.))
        .flex()
        .flex_col()
        .items_center()
        .justify_between()
        .py(px(2.))
        .child(
            div()
                .relative()
                .w(px(w - 7.))
                .h(px(bar_h))
                .flex()
                .flex_col_reverse()
                .gap(px(1.))
                .children((0..segments).map(|i| {
                    let filled = (capacity * segments as f32).ceil() as usize;
                    let used = (load * segments as f32).ceil() as usize;
                    let color = if i < filled {
                        tint
                    } else if i < used {
                        0xa83226ff
                    } else {
                        0x1e3944ff
                    };
                    div().w_full().flex_1().bg(rgba(color))
                }))
                .when(demand > 0, |d| {
                    d.child(
                        div()
                            .absolute()
                            .bottom(px((bar_h * load).round()))
                            .left(px(-3.))
                            .w(px(w - 1.))
                            .h(px(2.))
                            .bg(rgba(0xffe6a1ff)),
                    )
                }),
        )
        .child(
            gpui_kit::component::Icon::default()
                .path("icons/zap.svg")
                .size(px(w - 3.))
                .text_color(rgba(if deficit { tint } else { 0xffd374ff })),
        )
        .when(tips, |d| {
            d.tooltip(move |_, cx| cx.new(|_| hint.clone()).into())
        })
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_bar_chrome(
    engine: &CnCGameEngine,
    frame: &PresentationFrame,
    layout: &BarLayout,
    dock_housing: &mut DockHousing,
    housing: &mut Housing,
    rate: Option<u32>,
    economy_open: bool,
    window: &mut Window,
    cx: &mut Context<GeneralsGpuiHostView>,
) -> gpui::Div {
    let BarLayout {
        width,
        height,
        compact,
        low,
        font,
        tips,
        replay,
        modern,
        side,
        console,
        dock,
        ..
    } = *layout;
    let backing = side
        .is_none()
        .then(|| dock_housing.backing(dock, frame.local_team(), window));
    let mut strip = div()
        .absolute()
        .bottom_0()
        .left(px(side.map_or(0., |s| s.x)))
        .w(px(side.map_or(width, |s| s.width)))
        .h(px(side.map_or(height + RAIL_H, |s| s.screen_h)))
        .children(backing)
        .when(side.is_none(), |d| {
            // Only the pods and their tabs own pointer events; the
            // battlefield between them stays live for orders.
            d.children(dock.islands().map(|[x, y, w, h]| {
                div()
                    .absolute()
                    .left(px(x))
                    .top(px(y))
                    .w(px(w))
                    .h(px(h))
                    .occlude()
            }))
        })
        .when_some(side, |d, s| {
            // Only the two opaque islands own pointer events. Terrain in
            // between remains available to orders, selection and zoom.
            d.child(housing.backing(s, window)).child(
                div()
                    .absolute()
                    .top_0()
                    .w_full()
                    .h(px(s.deck_end()))
                    .occlude(),
            )
        })
        .border_color(rgba(console.rim))
        .text_size(px(font))
        .text_color(rgba(0xe4f0fbff));
    let button = |id: &'static str,
                  label: &'static str,
                  count: Option<u32>,
                  help: &'static str,
                  action: fn(&mut CnCGameEngine)| {
        let accent = count.is_some_and(|n| n > 0);
        let tip = HudTip::new(label.into(), help.into(), "");
        // The primary action is always written out. Only add a symbol
        // alongside it when it leaves room for the count.
        let docked = side.is_none() && !compact;
        let icon = match id {
            "hud-rank" if docked || side.is_some_and(|s| s.width >= 208.) => {
                Some("icons/star.svg")
            }
            "hud-idle" if docked || side.is_some() => Some("icons/hard-hat.svg"),
            "hud-menu" if docked => Some("icons/pause.svg"),
            "hud-briefing" if docked => Some("icons/users.svg"),
            _ => None,
        };
        let pressed = steel(console.recess, console.key);
        let idle = if accent {
            steel(0x936327ff, 0x382214ff)
        } else {
            steel(console.reflection, console.recess)
        };
        let highlighted = steel(console.reflection, console.key);
        div()
            .id(id)
            .h(px(side.map_or(24., |s| s.action_h())))
            .when_some(side, |d, s| {
                d.flex_1()
                    .justify_center()
                    .text_size(px(if s.width < 170. { 10. } else { font }))
                    .whitespace_nowrap()
            })
            .rounded(px(3.))
            .flex()
            .items_center()
            .gap_1()
            .px(px(if side.is_some() {
                1.
            } else if compact {
                5.
            } else {
                9.
            }))
            .cursor_pointer()
            .font_weight(FontWeight::SEMIBOLD)
            .when(side.is_none(), |d| d.shadow_sm())
            .map(|d| {
                d.relative()
                    .border_1()
                    .border_color(rgba(if accent { 0xc8a467ff } else { console.rim }))
                    .bg(idle)
                    .text_color(rgba(if accent { 0xffdd94ff } else { console.light }))
                    .hover(move |d| {
                        d.bg(highlighted)
                            .border_color(rgba(console.light))
                            .text_color(rgba(0xffffffff))
                    })
                    .active(move |d| {
                        d.bg(pressed)
                            .border_color(rgba(console.panel))
                            .text_color(rgba(console.light))
                    })
            })
            .when_some(icon, |d, path| {
                d.child(
                    gpui_kit::component::Icon::default()
                        .path(path)
                        .size(px(if side.is_some() { font + 3. } else { font })),
                )
            })
            .child(label)
            .children(count.map(|value| {
                div()
                    .min_w(px(15.))
                    .map(|d| {
                        d.px(px(3.))
                            .rounded(px(2.))
                            .bg(rgba(0x05121bd1))
                            .line_height(px(font + 3.))
                    })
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
    // Bottom dock: icon keys stacked beside the radar, like the retail
    // Options / Idle Worker / Beacon / Communicator column.
    let utility = dock.utility();
    let key_gap = 3.;
    let key_h = |n: usize| ((utility[3] - key_gap * (n as f32 - 1.)) / n as f32).floor();
    let key = |id: &'static str,
               icon: &'static str,
               title: &'static str,
               count: Option<u32>,
               help: &'static str,
               action: fn(&mut CnCGameEngine)| {
        let accent = count.is_some_and(|n| n > 0);
        let tip = HudTip::new(title.into(), help.into(), "");
        let highlighted = steel(console.reflection, console.key);
        let pressed = steel(console.recess, console.key);
        div()
            .id(id)
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(3.))
            .border_1()
            .border_color(rgba(if accent { 0xc8a467ff } else { console.rim }))
            .bg(if accent {
                steel(0x4a3719ff, 0x1a130bff)
            } else {
                steel(console.reflection, console.recess)
            })
            .shadow_sm()
            .cursor_pointer()
            .text_color(rgba(if accent { 0xffdd94ff } else { console.light }))
            .hover(move |d| {
                d.bg(highlighted)
                    .border_color(rgba(console.light))
                    .text_color(rgba(0xffffffff))
            })
            .active(move |d| d.bg(pressed).border_color(rgba(console.panel)))
            .child(
                gpui_kit::component::Icon::default()
                    .path(icon)
                    .size(px((utility[2] * 0.5).clamp(13., 20.).round())),
            )
            .children(count.filter(|&n| n > 0).map(|value| {
                // The count is engraved in the key's corner, inside its
                // edge, rather than a tag hanging off it.
                div()
                    .absolute()
                    .bottom(px(1.))
                    .right(px(4.))
                    .text_size(px(10.))
                    .line_height(px(12.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgba(0xffd184ff))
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
            .into_any_element()
    };
    let mut column: Vec<gpui::AnyElement> = Vec::new();
    if side.is_none() {
        column.push(key(
            "hud-menu",
            "icons/pause.svg",
            "Menu",
            None,
            "Open the pause menu",
            |e| {
                if let Err(err) = e.host_toggle_retail_quit_menu() {
                    warn!("Cannot open pause menu: {err}");
                }
            },
        ));
        column.push(key(
            "hud-briefing",
            "icons/users.svg",
            if frame.game_mode == crate::game_logic::GameMode::SinglePlayer {
                "Briefing"
            } else {
                "Roster"
            },
            None,
            "View mission and player information",
            CnCGameEngine::toggle_diplomacy_panel_hotkey,
        ));
    }
    let mut actions = div().flex().items_center().gap(px(2.));
    let mut right = div()
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .justify_end()
        .gap(px(if compact { 6. } else { 14. }))
        .when_some(side, |d, s| {
            d.absolute()
                .left_0()
                .top(px(s.cash_y + s.cash_h))
                .w_full()
                .h(px(s.actions_h))
                .flex_col()
                .gap_0()
                .px(px(6.))
        });
    let mut energy_column = None;
    let mut queued = 0;
    let mut producers = 0;
    let mut furthest = 0_f32;
    if !replay {
        let mut idle = 0;
        for object in &frame.objects {
            if crate::cnc_game_engine::selection::modern_idle_builder(frame, object) {
                idle += 1;
            }
            if modern && active_producer(frame, object) {
                queued += object.production_queue.len();
                producers += 1;
                furthest = furthest.max(object.production_queue[0].progress_ratio.clamp(0., 1.));
            }
        }
        let idle_button = button(
            "hud-idle",
            if compact || side.is_some() {
                "Idle"
            } else {
                "Idle builders"
            },
            Some(idle as u32),
            if modern {
                "Select the next idle builder (.) or the previous one (,)"
            } else {
                "Select the next idle builder"
            },
            CnCGameEngine::host_select_next_idle_worker_from_control_bar,
        );
        if side.is_some() {
            actions = actions.child(idle_button);
        } else {
            column.push(key(
                "hud-idle",
                "icons/hard-hat.svg",
                "Idle builders",
                Some(idle as u32),
                if modern {
                    "Select the next idle builder (.) or the previous one (,)"
                } else {
                    "Select the next idle builder"
                },
                CnCGameEngine::host_select_next_idle_worker_from_control_bar,
            ));
        }
        if side.is_none() && (modern || low) {
            column.push(key(
                "hud-density",
                if low {
                    "icons/maximize-2.svg"
                } else {
                    "icons/minimize-2.svg"
                },
                if low {
                    "Expand the command bar"
                } else {
                    "Compact command bar"
                },
                None,
                if low {
                    "Show the full console"
                } else {
                    "Shrink the console to a single strip"
                },
                |e| {
                    e.control_bar
                        .toggle_native_density(&mut e.game_logic.session_view.camera)
                },
            ));
        }
        if side.is_none() {
            // Always-on energy bar, like retail `PowerWindow`: one LED per
            // segment of capacity. Lit = drawn, dim = spare capacity,
            // red = demand beyond supply.
            let used = frame.local_power_consumed;
            let supplied = frame.local_power_produced;
            let margin = i64::from(supplied) - i64::from(used);
            let color = if margin < 0 {
                0xff6a4dff
            } else if supplied > 0 && margin == 0 {
                0xffce75ff
            } else {
                0x6fe0b0ff
            };
            let hint = HudTip::new(
                if margin < 0 {
                    format!("Power shortfall  {}", -margin)
                } else {
                    format!("Power available  {margin}")
                },
                format!("{used} consumed · {supplied} produced"),
                if margin < 0 {
                    "Low power: production and defenses slow down"
                } else {
                    ""
                },
            );
            // A full-height column of green cells beside the radar,
            // filled from the bottom: lit = drawn, dim = spare
            // capacity, red = demand beyond supply.
            let [gx, gy, gw, gh] = dock.power();
            let pad = 3.;
            let bolt = (gw - 2.).min(12.);
            let cells = (((gh - 2. * pad - bolt - 4.) / 5.).floor() as usize).max(4);
            let scale = used.max(supplied).max(1) as f32;
            let lit = ((used as f32 / scale) * cells as f32).ceil() as usize;
            let cap = ((supplied as f32 / scale) * cells as f32).round() as usize;
            let column = div()
                .flex()
                .flex_col_reverse()
                .gap(px(2.))
                .children((0..cells).map(|i| {
                    let on = i < lit.min(cap);
                    let over = i >= cap && i < lit;
                    let spare = !on && !over && i < cap;
                    div()
                        .w_full()
                        .h(px(3.))
                        .rounded(px(1.))
                        .bg(rgba(if over {
                            0xff4a33ff
                        } else if on {
                            0x5cf06aff
                        } else if spare {
                            0x2c7a3aff
                        } else {
                            0x173322ff
                        }))
                        .when(on || over, |d| d.shadow_sm())
                }));
            energy_column = Some(
                div()
                    .id("hud-energy")
                    .absolute()
                    .left(px(gx + 2.))
                    .top(px(RAIL_H + gy + pad))
                    .w(px(gw - 4.))
                    .h(px(gh - 2. * pad))
                    .flex()
                    .flex_col()
                    .justify_between()
                    .items_center()
                    .child(column.w_full())
                    .child(
                        gpui_kit::component::Icon::default()
                            .path("icons/zap.svg")
                            .size(px(bolt))
                            .text_color(rgba(color)),
                    )
                    .when(tips, |b| {
                        b.tooltip(move |_, cx| cx.new(|_| hint.clone()).into())
                    }),
            );
        }
        let rank = button(
            "hud-rank",
            if side.is_some_and(|s| s.width < 285.) {
                "Promote"
            } else {
                "Promotions"
            },
            Some(frame.local_science_purchase_points.max(0) as u32),
            "Spend available promotion points",
            CnCGameEngine::try_purchase_next_generals_science,
        );
        right = if side.is_some() {
            right.justify_center().child(actions.w_full().child(rank))
        } else {
            right.child(rank)
        };
    }
    let mut side_cash = None;
    let mut slot_cash = None;
    if !replay {
        let money = formatted_supplies(frame.local_supplies as u64);
        // Reserve the full balance and income first on narrow docks.
        let mut balance_width = money.len() as f32 * (font + 2.) * 0.69;
        let mut balance = div()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .font_weight(FontWeight::BOLD)
            .text_size(px(if side.is_none() { font } else { font + 2. }))
            .line_height(px(font + if side.is_none() { 1. } else { 3. }))
            .text_color(rgba(if side.is_none() {
                0xd6f6ffff
            } else {
                0xffd188ff
            }))
            .child(money);
        if let Some(rate) = rate.filter(|&value| value > 0) {
            let income = format!("+{}/min", formatted_supplies(u64::from(rate)));
            balance_width = balance_width.max(income.len() as f32 * font * 0.66);
            balance = balance.child(
                div()
                    .text_size(px(side.map_or(10.5, |_| (font - 1.).max(10.))))
                    .line_height(px(side.map_or(11., |_| font)))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgba(0x82d8baff))
                    .child(income),
            );
        }
        let badge_width = (font * 3.5).clamp(42., 64.);
        let show_badge = modern
            && queued > 0
            && side.map_or(width >= 1240., |s| {
                s.width - s.cash_h - 28. >= balance_width + badge_width
            });
        let cash = div()
            .h_full()
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .min_w(px(if compact { 96. } else { 150. }))
            .px_3()
            .gap_2()
            .when(side.is_none(), |d| {
                // Fills the readout slot baked into the command tab.
                d.size_full()
                    .min_w_0()
                    .when(economy_open, |d| d.bg(rgba(0x3fb9d628)))
            })
            .when(side.is_some(), |d| {
                d.border_color(rgba(0x365169ff)).bg(rgba(if economy_open {
                    console.key
                } else {
                    console.recess
                }))
            })
            .child(balance)
            .when(show_badge, |d| {
                let count = if queued > 99 {
                    "99+".into()
                } else {
                    queued.to_string()
                };
                d.child(
                    div()
                        .flex_none()
                        .flex()
                        .flex_col()
                        .w(px(badge_width))
                        .text_color(rgba(console.light))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_center()
                                .gap(px(3.))
                                .text_size(px(font.min(15.)))
                                .line_height(px(font.min(15.) + 3.))
                                .child(
                                    gpui_kit::component::Icon::default()
                                        .path("icons/clock.svg")
                                        .size(px(font.min(15.))),
                                )
                                .child(count),
                        )
                        // The dock's slot is one line tall; the grid
                        // buttons already show production progress.
                        .when(side.is_some(), |d| d.child(meter(furthest, console.light))),
                )
            })
            .when_some(side, |d, s| {
                d.absolute()
                    .top(px(s.cash_y))
                    .left(px(8. + s.cash_h))
                    .w(px(s.width - 14. - s.cash_h))
                    .px(px(3.))
                    .gap(px(4.))
                    .h(px(s.cash_h))
                    .rounded(px(3.))
                    .border_1()
                    .when(!economy_open, |d| {
                        d.bg(steel(console.recess, console.panel))
                    })
            });
        let cash = if modern {
            let activity = if queued == 0 {
                "No active orders".into()
            } else {
                format!(
                    "Active producers {producers} · Furthest order {:.0}%",
                    furthest * 100.
                )
            };
            let hint = HudTip::new(
                format!("Production overview · {queued} queued"),
                format!(
                    "{activity}\nIncome is estimated from money earned over the last minute of game time."
                ),
                "Locate producers, repeat units or manage waiting orders",
            );
            cash.id("production-overview")
                .cursor_pointer()
                .hover(move |d| d.bg(rgba(console.reflection)))
                .when(tips, |b| {
                    b.tooltip(move |_, cx| cx.new(|_| hint.clone()).into())
                })
                .on_click(cx.listener(|view, _, _, cx| {
                    view.economy.open = !view.economy.open;
                    cx.notify();
                }))
                .into_any_element()
        } else {
            cash.into_any_element()
        };
        if side.is_some() {
            side_cash = Some(cash);
        } else {
            let [x, y, w, h] = dock.cash_slot();
            slot_cash = Some(
                div()
                    .absolute()
                    .left(px(x + 3.))
                    .top(px(RAIL_H + y + 3.))
                    .w(px(w - 6.))
                    .h(px(h - 6.))
                    .child(cash),
            );
        }
    }
    strip = if let Some(s) = side {
        let home = div()
            .id("hud-home")
            .absolute()
            .top(px(s.cash_y))
            .left(px(6.))
            .size(px(s.cash_h))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(3.))
            .border_1()
            .border_color(rgba(console.rim))
            .bg(steel(console.reflection, console.recess))
            .text_color(rgba(console.light))
            .cursor_pointer()
            .hover(|d| {
                d.border_color(rgba(0xffdf8aff))
                    .text_color(rgba(0xffdf8aff))
            })
            .active(|d| d.bg(rgba(0x081826ff)))
            .child(
                gpui_kit::component::Icon::default()
                    .path("icons/house.svg")
                    .size(px(font + 5.)),
            )
            .when(modern || low, |d| {
                d.on_mouse_down(
                    MouseButton::Right,
                    cx.listener(|view, _, _, cx| {
                        if let Some(engine) = view.engine.as_mut() {
                            engine
                                .control_bar
                                .toggle_native_density(&mut engine.game_logic.session_view.camera);
                        }
                        cx.stop_propagation();
                        cx.notify();
                    }),
                )
            })
            .when(tips, |d| {
                d.tooltip(move |_, cx| {
                    cx.new(move |_| {
                        HudTip::new(
                            "Home".into(),
                            "Return to your base and keep the current selection.".into(),
                            if low {
                                "Right-click to expand the HUD"
                            } else if modern {
                                "Right-click for a compact HUD"
                            } else {
                                ""
                            },
                        )
                    })
                    .into()
                })
            })
            .on_click(cx.listener(|view, _, _, cx| {
                view.economy.open = false;
                if let Some(engine) = view.engine.as_mut() {
                    engine.issue_view_command_center_from_ui();
                }
                cx.notify();
            }));
        strip
            .child(home)
            .children(side_cash)
            .child(right)
            .when(s.power_w > 0., |d| {
                d.child(power_rail(
                    s,
                    frame.local_power_produced,
                    frame.local_power_consumed,
                    tips,
                ))
            })
    } else {
        let n = column.len().max(1);
        log::trace!(target: "presentation_clock",
            "dock tick={} worker={} modern={} keys={} selected={}",
            frame.frame.0, engine.sim_worker_owns_scene, modern, n, frame.selected.len());
        let keys = div()
            .absolute()
            .left(px(utility[0]))
            .top(px(RAIL_H + utility[1]))
            .w(px(utility[2]))
            .h(px(key_h(n) * n as f32 + key_gap * (n as f32 - 1.)))
            .flex()
            .flex_col()
            .gap(px(key_gap))
            .children(column);
        // Tab above the unit card: the selected unit's name, as in Red
        // Alert 3, and one rank badge. Details live in the tooltip.
        let level = (frame.local_rank_level as i64).clamp(1, 5);
        let points = frame.local_science_purchase_points.max(0);
        let ready = points > 0;
        let tip = HudTip::new(
            format!("General rank {level}"),
            if level >= 5 {
                "Highest rank reached".into()
            } else {
                format!(
                    "{}% of the way to rank {}",
                    frame.local_rank_progress_percent(),
                    level + 1
                )
            },
            if ready {
                "Click to spend a promotion point"
            } else {
                ""
            },
        );
        let title = match frame.selected.as_slice() {
            [] => None,
            [id] => engine
                .presentation_ro(*id)
                .map(|o| engine.hud_template_label(&o.template_name)),
            many => Some(format!("{} selected", many.len())),
        };
        let [nx, ny, nw, nh] = dock.name_slot();
        let plaque = div()
            .absolute()
            .left(px(nx + 6.))
            .top(px(RAIL_H + ny))
            .w(px(nw - 12.))
            .h(px(nh))
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgba(0xd6f6ffff))
                    .children(title),
            );
        let [rx, ry, rw, rh] = dock.rank_slot();
        let rank = div()
            .id("hud-rank")
            .absolute()
            .left(px(rx + 3.))
            .top(px(RAIL_H + ry + 3.))
            .w(px(rw - 6.))
            .h(px(rh - 6.))
            .rounded(px(2.))
            .when(ready, |d| {
                d.border_1()
                    .border_color(rgba(0xffd36cff))
                    .bg(rgba(0xffc23a30))
            })
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(((rh - 6.) * 0.72).round()))
            .font_weight(FontWeight::BOLD)
            .text_color(rgba(if ready { 0xffe7a8ff } else { 0xe6c27aff }))
            .cursor_pointer()
            .hover(|d| d.bg(rgba(0xffd36c24)))
            .child(level.to_string())
            .when(tips, |b| {
                b.tooltip(move |_, cx| cx.new(|_| tip.clone()).into())
            })
            .on_click(cx.listener(|view, _, _, cx| {
                if let Some(engine) = view.engine.as_mut() {
                    engine.try_purchase_next_generals_science();
                    cx.notify();
                }
            }));
        strip
            .children(slot_cash)
            .when(!replay, |d| d.child(rank))
            .children(energy_column)
            .child(keys)
            .when(!replay && dock.card, |d| d.child(plaque))
    };
    strip
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn side_power_keeps_supply_and_demand_comparable() {
        assert_eq!(power_levels(0, 0), (0., 0.));
        for (supply, demand) in [(5, 0), (0, 5), (12, 7), (7, 12), (31, 31)] {
            let (fill, mark) = power_levels(supply, demand);
            assert_eq!(fill.total_cmp(&mark), supply.cmp(&demand));
            assert!(fill < 1. && mark < 1.);
        }
    }
}
