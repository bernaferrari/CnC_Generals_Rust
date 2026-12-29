//! Dock/sidebar strip chrome: backing, utility keys, power rail, cash readout,
//! home button, unit plaque and general rank badge.
use super::super::native_commands::HudTip;
use super::super::native_dock::{DockHousing, RAIL_H};
use super::super::native_economy::active_producer;
use super::super::native_side::{Housing, SideHud};
use super::*;
use crate::presentation_frame::PresentationFrame;
use gpui::{AnimationExt as _, FontWeight};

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

/// What the grid has to say, and how loudly.
#[derive(Debug, PartialEq)]
enum Grid {
    Dark,
    Spare(i32),
    Full,
    Short(i32),
}

impl Grid {
    fn of(used: i32, supplied: i32) -> Self {
        match supplied - used {
            0 if supplied == 0 => Self::Dark,
            0 => Self::Full,
            left if left > 0 => Self::Spare(left),
            missing => Self::Short(-missing),
        }
    }

    fn words(&self) -> String {
        match self {
            Self::Dark => "No power".into(),
            Self::Spare(left) => format!("{left} to spare"),
            Self::Full => "Power used up".into(),
            Self::Short(missing) => format!("LOW POWER  -{missing}"),
        }
    }
}

/// Power beside the money. The whole field fills as the grid does, and says
/// what is left to build with. A shortage turns it into a beating alarm.
fn power_readout([x, y, w, h]: [f32; 4], used: i32, supplied: i32, tips: bool) -> impl IntoElement {
    let grid = Grid::of(used, supplied);
    let short = matches!(grid, Grid::Short(_));
    let (fill, ink) = match grid {
        Grid::Short(_) => (0xd8321fff, 0xffffffff),
        Grid::Full => (0xa8741fff, 0xfff1d0ff),
        Grid::Spare(_) => (0x1f7f62ff, 0xe4fff4ff),
        Grid::Dark => (0x00000000, 0x93adbaff),
    };
    let hint = HudTip::new(
        match grid {
            Grid::Short(missing) => format!("{missing} power missing"),
            _ => grid.words(),
        },
        format!("Your buildings use {used} of {supplied}."),
        if short { "Production is slow and defenses are down: build a power plant" } else { "" },
    );
    let share = if supplied > 0 { (used as f32 / supplied as f32).clamp(0., 1.) } else { f32::from(short) };
    let level = div().absolute().left_0().top_0().bottom_0().w(relative(share)).bg(rgba(fill));
    let level = if short {
        level
            .with_animation(
                "hud-energy-alarm",
                gpui::Animation::new(Duration::from_millis(900)).repeat(),
                |level, t| level.opacity(0.65 + 0.35 * (t * std::f32::consts::TAU).cos()),
            )
            .into_any_element()
    } else {
        level.into_any_element()
    };
    div()
        .id("hud-energy")
        .absolute()
        .left(px(x))
        .top(px(RAIL_H + y))
        .w(px(w))
        .h(px(h))
        .rounded(px(5.))
        .overflow_hidden()
        .bg(rgba(if short { 0x4a120bff } else { 0x0a1a20ff }))
        .border_1()
        .border_color(rgba(if short { 0xff8a70ff } else { 0xffffff24 }))
        .child(level)
        .child(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .gap(px(5.))
                .whitespace_nowrap()
                .text_size(px(14.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgba(ink))
                .child(gpui_kit::component::Icon::default().path("icons/zap.svg").size(px(15.)).text_color(rgba(ink)))
                .child(grid.words()),
        )
        .when(tips, |d| d.tooltip(move |_, cx| cx.new(|_| hint.clone()).into()))
}

#[test]
fn power_speaks_of_what_is_left_and_shouts_when_it_runs_out() {
    assert_eq!(Grid::of(1, 10).words(), "9 to spare");
    assert_eq!(Grid::of(10, 10), Grid::Full);
    assert_eq!(Grid::of(13, 10).words(), "LOW POWER  -3");
    assert_eq!(Grid::of(0, 0), Grid::Dark);
    assert_eq!(Grid::of(4, 0), Grid::Short(4));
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
    let key_gap = 4.;
    let key_h = |n: usize| ((utility[3] - key_gap * (n as f32 - 1.)) / n as f32).floor();
    let key = |id: &'static str,
               icon: &'static str,
               title: &'static str,
               count: Option<u32>,
               help: &'static str,
               action: fn(&mut CnCGameEngine)| {
        let accent = count.is_some_and(|n| n > 0);
        let tip = HudTip::new(title.into(), help.into(), "");
        div()
            .id(id)
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(7.))
            .bg(rgba(if accent { 0xffc24a2e } else { 0xffffff0d }))
            .cursor_pointer()
            .text_color(rgba(if accent { 0xffdd94ff } else { 0xc9d6deff }))
            .hover(move |d| d.bg(rgba(0xffffff26)).text_color(rgba(0xffffffff)))
            .active(move |d| d.bg(rgba(0xffffff14)))
            .child(
                gpui_kit::component::Icon::default()
                    .path(icon)
                    .size(px((utility[2] * 0.5).clamp(13., 20.).round())),
            )
            .children(count.filter(|&n| n > 0).map(|value| {
                // The count is written in the key's corner, inside its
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
            if frame.match_info.game_mode == crate::game_logic::GameMode::SinglePlayer {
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
    let mut energy = None;
    let mut queued = 0;
    let mut producers = 0;
    let mut furthest = 0_f32;
    if !replay {
        let mut idle = 0;
        let idle_worker = engine.idle_worker_picker(frame, modern);
        for object in &frame.objects {
            if idle_worker(object).is_some() {
                idle += 1;
            }
            if modern && active_producer(frame, object) {
                queued += object.production.queue.len();
                producers += 1;
                furthest = furthest.max(object.production.queue[0].progress_ratio.clamp(0., 1.));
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
        if side.is_none() && engine.can_rewind() {
            column.push(key(
                "hud-moments",
                "icons/rotate-ccw.svg",
                "Watch again",
                None,
                "Watch the last half minute again from any angle (Backspace)",
                |e| {
                    if let Err(why) = e.start_rewind() {
                        e.host_push_info_message(&why);
                    }
                },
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
                    e.control.control_bar
                        .toggle_native_density(&mut e.game_logic.view.session_view.camera)
                },
            ));
        }
        if side.is_none() {
            energy = Some(power_readout(dock.power_slot(), frame.local.power_consumed, frame.local.power_produced, tips).into_any_element());
        }
        let rank = button(
            "hud-rank",
            if side.is_some_and(|s| s.width < 285.) {
                "Promote"
            } else {
                "Promotions"
            },
            Some(frame.local.science_purchase_points.max(0) as u32),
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
        let money = formatted_supplies(frame.local.supplies as u64);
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
                // Fills the money slot of the header.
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
                                .control.control_bar
                                .toggle_native_density(&mut engine.game_logic.view.session_view.camera);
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
                    frame.local.power_produced,
                    frame.local.power_consumed,
                    tips,
                ))
            })
    } else {
        let n = column.len().max(1);
        log::trace!(target: "presentation_clock",
            "dock tick={} worker={} modern={} keys={} selected={}",
            frame.frame.0, engine.game_logic.is_simulating(), modern, n, frame.selected.len());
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
        let level = (frame.local.rank_level as i64).clamp(1, 5);
        let points = frame.local.science_purchase_points.max(0);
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
            many => {
                let kind = |id: &crate::game_logic::ObjectId| engine.presentation_ro(*id).map(|o| o.template_name.clone());
                let first = kind(&many[0]);
                Some(match first.filter(|name| many.iter().all(|id| kind(id).as_ref() == Some(name))) {
                    Some(name) => format!("{} × {}", engine.hud_template_label(&name), many.len()),
                    None => format!("{} units", many.len()),
                })
            }
        };
        let [nx, ny, nw, nh] = dock.name_slot();
        let plaque = div()
            .absolute()
            .left(px(nx + 8.))
            .top(px(RAIL_H + ny))
            .w(px(nw - 14.))
            .h(px(nh))
            .flex()
            .items_center()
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
            .rounded_full()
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
            .children(energy)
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
