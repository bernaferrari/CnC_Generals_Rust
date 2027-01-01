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
    let strip = div()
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

    let activity = (!replay).then(|| ProductionSummary::read(engine, frame, modern));
    let cash = activity
        .as_ref()
        .map(|activity| cash_readout(frame, layout, activity, rate, economy_open, cx));
    if let Some(s) = side {
        return strip
            .child(side_home(s, layout, cx))
            .children(cash)
            .when_some(activity, |d, activity| {
                d.child(side_actions(s, layout, frame, activity.idle, cx))
            })
            .when(s.power_w > 0., |d| {
                d.child(power_rail(
                    s,
                    frame.local.power_produced,
                    frame.local.power_consumed,
                    tips,
                ))
            });
    }
    strip
        .children(cash)
        .when(!replay, |d| {
            d.child(rank_badge(frame, layout, cx)).child(power_readout(
                dock.power_slot(),
                frame.local.power_consumed,
                frame.local.power_produced,
                tips,
            ))
        })
        .child(dock_keys(
            engine,
            frame,
            layout,
            activity.map(|a| a.idle),
            cx,
        ))
        .when(!replay && dock.card, |d| {
            d.child(selection_plaque(engine, frame, layout))
        })
}

/// One pass over the frozen frame feeds both the builder key and the cash display.
#[derive(Default)]
struct ProductionSummary {
    idle: u32,
    queued: usize,
    producers: usize,
    furthest: f32,
}

impl ProductionSummary {
    fn read(engine: &CnCGameEngine, frame: &PresentationFrame, modern: bool) -> Self {
        let mut summary = Self::default();
        let idle_worker = engine.idle_worker_picker(frame, modern);
        for object in &frame.objects {
            summary.idle += u32::from(idle_worker(object).is_some());
            if modern && active_producer(frame, object) {
                summary.queued += object.production.queue.len();
                summary.producers += 1;
                summary.furthest = summary
                    .furthest
                    .max(object.production.queue[0].progress_ratio.clamp(0., 1.));
            }
        }
        summary
    }
}

fn toggle_density(engine: &mut CnCGameEngine) {
    engine
        .control
        .control_bar
        .toggle_native_density(&mut engine.game_logic.view.session_view.camera);
}

struct BarKey {
    id: &'static str,
    icon: &'static str,
    label: &'static str,
    count: Option<u32>,
    help: &'static str,
    action: fn(&mut CnCGameEngine),
}
impl BarKey {
    fn idle(count: u32, layout: &BarLayout) -> Self {
        Self {
            id: "hud-idle",
            icon: "icons/hard-hat.svg",
            label: if layout.side.is_some() {
                "Idle"
            } else {
                "Idle builders"
            },
            count: Some(count),
            help: if layout.modern {
                "Select the next idle builder (.) or the previous one (,)"
            } else {
                "Select the next idle builder"
            },
            action: CnCGameEngine::host_select_next_idle_worker_from_control_bar,
        }
    }

    fn render(
        self,
        layout: &BarLayout,
        cx: &mut Context<GeneralsGpuiHostView>,
    ) -> gpui::AnyElement {
        let Self {
            id,
            icon,
            label,
            count,
            help,
            action,
        } = self;
        let BarLayout {
            side,
            font,
            console,
            tips,
            ..
        } = *layout;
        let accent = count.is_some_and(|n| n > 0);
        let key = div()
            .id(id)
            .relative()
            .flex_1()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer();
        let key = if let Some(s) = side {
            let pressed = steel(console.recess, console.key);
            let idle = if accent {
                steel(0x936327ff, 0x382214ff)
            } else {
                steel(console.reflection, console.recess)
            };
            let highlighted = steel(console.reflection, console.key);

            key.h(px(s.action_h()))
                .text_size(px(if s.width < 170. { 10. } else { font }))
                .whitespace_nowrap()
                .rounded(px(3.))
                .gap_1()
                .px(px(1.))
                .font_weight(FontWeight::SEMIBOLD)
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
                .when(!icon.is_empty(), |d| {
                    d.child(
                        gpui_kit::component::Icon::default()
                            .path(icon)
                            .size(px(font + 3.)),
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
        } else {
            let utility = layout.dock.utility();
            key.min_h_0()
                .w_full()
                .rounded(px(7.))
                .bg(rgba(if accent { 0xffc24a2e } else { 0xffffff0d }))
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
        };
        key.when(tips, |b| {
            let tip = HudTip::new(label.into(), help.into(), "");
            b.tooltip(move |_, cx| cx.new(|_| tip.clone()).into())
        })
        .on_click(cx.listener(move |view, _, _, cx| {
            if let Some(engine) = view.engine.as_mut() {
                action(engine);
                cx.notify();
            }
        }))
        .into_any_element()
    }
}

fn side_actions(
    s: SideHud,
    layout: &BarLayout,
    frame: &PresentationFrame,
    idle: u32,
    cx: &mut Context<GeneralsGpuiHostView>,
) -> gpui::Div {
    let rank = BarKey {
        id: "hud-rank",
        icon: if s.width >= 208. {
            "icons/star.svg"
        } else {
            ""
        },
        label: if s.width < 285. {
            "Promote"
        } else {
            "Promotions"
        },
        count: Some(frame.local.science_purchase_points.max(0) as u32),
        help: "Spend available promotion points",
        action: CnCGameEngine::try_purchase_next_generals_science,
    };
    div()
        .absolute()
        .left_0()
        .top(px(s.cash_y + s.cash_h))
        .w_full()
        .h(px(s.actions_h))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .px(px(6.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(2.))
                .w_full()
                .child(BarKey::idle(idle, layout).render(layout, cx))
                .child(rank.render(layout, cx)),
        )
}

fn dock_keys(
    engine: &CnCGameEngine,
    frame: &PresentationFrame,
    layout: &BarLayout,
    idle: Option<u32>,
    cx: &mut Context<GeneralsGpuiHostView>,
) -> gpui::Div {
    let BarLayout {
        dock, modern, low, ..
    } = *layout;
    // Bottom dock: icon keys stacked beside the radar, like the retail
    // Options / Idle Worker / Beacon / Communicator column.
    let utility = dock.utility();
    let key_gap = 4.;
    let key_h = |n: usize| ((utility[3] - key_gap * (n as f32 - 1.)) / n as f32).floor();

    let mut column = Vec::with_capacity(5);
    let mut add = |key: BarKey| column.push(key.render(layout, cx));
    add(BarKey {
        id: "hud-menu",
        icon: "icons/pause.svg",
        label: "Menu",
        count: None,
        help: "Open the pause menu",
        action: |e| {
            if let Err(err) = e.host_toggle_retail_quit_menu() {
                warn!("Cannot open pause menu: {err}");
            }
        },
    });
    add(BarKey {
        id: "hud-briefing",
        icon: "icons/users.svg",
        label: if frame.match_info.game_mode == crate::game_logic::GameMode::SinglePlayer {
            "Briefing"
        } else {
            "Roster"
        },

        count: None,
        help: "View mission and player information",
        action: CnCGameEngine::toggle_diplomacy_panel_hotkey,
    });
    if let Some(idle) = idle {
        add(BarKey::idle(idle, layout));
        #[cfg(not(target_arch = "wasm32"))]
        if engine.can_rewind() {
            add(BarKey {
                id: "hud-moments",
                icon: "icons/rotate-ccw.svg",
                label: "Watch again",
                count: None,
                help: "Watch the last half minute again from any angle (Backspace)",
                action: |e| {
                    if let Err(why) = e.start_rewind() {
                        e.host_push_info_message(&why);
                    }
                },
            });
        }
        if modern || low {
            add(BarKey {
                id: "hud-density",
                icon: if low {
                    "icons/maximize-2.svg"
                } else {
                    "icons/minimize-2.svg"
                },
                label: if low {
                    "Expand the command bar"
                } else {
                    "Compact command bar"
                },
                count: None,
                help: if low {
                    "Show the full console"
                } else {
                    "Shrink the console to a single strip"
                },
                action: toggle_density,
            });
        }
    }
    let n = column.len().max(1);
    log::trace!(target: "presentation_clock",
            "dock tick={} worker={} modern={} keys={} selected={}",
            frame.frame.0, engine.game_logic.is_simulating(), modern, n, frame.selected.len());
    div()
        .absolute()
        .left(px(utility[0]))
        .top(px(RAIL_H + utility[1]))
        .w(px(utility[2]))
        .h(px(key_h(n) * n as f32 + key_gap * (n as f32 - 1.)))
        .flex()
        .flex_col()
        .gap(px(key_gap))
        .children(column)
}

fn cash_readout(
    frame: &PresentationFrame,
    layout: &BarLayout,
    activity: &ProductionSummary,
    rate: Option<u32>,
    economy_open: bool,
    cx: &mut Context<GeneralsGpuiHostView>,
) -> gpui::AnyElement {
    let BarLayout {
        font,
        modern,
        compact,
        width,
        side,
        console,
        dock,
        tips,
        ..
    } = *layout;
    let ProductionSummary {
        queued,
        producers,
        furthest,
        ..
    } = *activity;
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
        return cash;
    }
    let [x, y, w, h] = dock.cash_slot();
    div()
        .absolute()
        .left(px(x + 3.))
        .top(px(RAIL_H + y + 3.))
        .w(px(w - 6.))
        .h(px(h - 6.))
        .child(cash)
        .into_any_element()
}

fn side_home(
    s: SideHud,
    layout: &BarLayout,
    cx: &mut Context<GeneralsGpuiHostView>,
) -> gpui::AnyElement {
    let BarLayout {
        font,
        modern,
        low,
        tips,
        console,
        ..
    } = *layout;
    div()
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
                        toggle_density(engine);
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
        }))
        .into_any_element()
}

fn selection_plaque(
    engine: &CnCGameEngine,
    frame: &PresentationFrame,
    layout: &BarLayout,
) -> gpui::Div {
    let dock = layout.dock;
    let kind = |id: &crate::game_logic::ObjectId| {
        frame.objects.by_id(*id).map(|o| o.template_name.as_str())
    };
    let title = match frame.selected.as_slice() {
        [] => None,
        [id] => kind(id).map(|name| engine.hud_template_label(name)),
        [head, rest @ ..] => Some(
            match kind(head).filter(|name| rest.iter().all(|id| kind(id) == Some(*name))) {
                Some(name) => format!(
                    "{} × {}",
                    engine.hud_template_label(name),
                    frame.selected.len()
                ),
                None => format!("{} units", frame.selected.len()),
            },
        ),
    };
    let [nx, ny, nw, nh] = dock.name_slot();
    div()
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
        )
}

fn rank_badge(
    frame: &PresentationFrame,
    layout: &BarLayout,
    cx: &mut Context<GeneralsGpuiHostView>,
) -> gpui::AnyElement {
    let BarLayout { dock, tips, .. } = *layout;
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
    let [rx, ry, rw, rh] = dock.rank_slot();
    div()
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
        }))
        .into_any_element()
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
