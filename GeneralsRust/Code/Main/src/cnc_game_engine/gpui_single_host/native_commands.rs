//! Command cameos use the authored, column-major 14-slot grid. The action
//! contains the presented command identity, never an index into a WND tree.
use super::*;
use crate::cnc_game_engine::gpui_menu_host::GRID_KEYS;
use game_client::gui::control_bar::{
    CommandAvailability, ControlBarStage, NativeCommand, NativeCommandSlot,
};
use gpui::{FontWeight, ObjectFit, img, linear_color_stop, linear_gradient, relative};

#[derive(Clone)]
pub(super) struct HudTip {
    title: String,
    detail: String,
    cost: Option<u32>,
    status: &'static str,
    /// Show the production shortcuts as keycaps: Shift queues five,
    /// right-click cancels one.
    queue_keys: bool,
}

impl HudTip {
    pub(super) fn new(title: String, detail: String, status: &'static str) -> Self {
        Self {
            title,
            detail,
            status,
            cost: None,
            queue_keys: false,
        }
    }
}

/// A small raised keycap, as on a keyboard legend.
fn keycap(label: &'static str) -> gpui::Div {
    div()
        .flex_none()
        .h(px(18.))
        .px(px(6.))
        .flex()
        .items_center()
        .rounded(px(4.))
        .border_1()
        .border_b_2()
        .border_color(rgba(0x6f93a8ff))
        .bg(linear_gradient(
            180.,
            linear_color_stop(rgba(0x2a4b5eff), 0.),
            linear_color_stop(rgba(0x0e2330ff), 1.),
        ))
        .text_size(px(11.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgba(0xe3f0f5ff))
        .child(label)
}

/// The production shortcuts: Shift ×5 and right-click −1.
fn queue_keys_row() -> gpui::Div {
    let pair = |key: &'static str, effect: &'static str, color: u32| {
        div()
            .flex()
            .items_center()
            .gap(px(5.))
            .child(keycap(key))
            .child(
                div()
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgba(color))
                    .child(effect),
            )
    };
    div()
        .flex()
        .items_center()
        .gap(px(14.))
        .child(pair("\u{21e7} Shift", "\u{00d7}5", 0xffd280ff))
        .child(pair("Right-click", "\u{2212}1", 0xff9a7aff))
}

// Position the card from the socket, never from the moving pointer. Keep
// the entire palette exposed while the player compares adjacent orders.
fn dock_tip(
    data: HudTip,
    seconds: Option<f32>,
    key: Option<char>,
    side: super::native_side::SideHud,
    y: f32,
    inset: f32,
) -> gpui::AnyElement {
    let x = if side.left {
        side.width + inset
    } else {
        side.x - inset
    };
    let anchor = if side.left {
        gpui::Anchor::TopLeft
    } else {
        gpui::Anchor::TopRight
    };
    let mut card = div()
        .min_w(px(148.))
        .max_w(px(256.))
        .bg(rgba(0x06121bee))
        .border_1()
        .border_color(rgba(0x83b2bcff))
        .rounded(px(4.))
        .overflow_hidden()
        .shadow_md()
        .text_size(px(13.))
        .line_height(px(17.))
        .text_color(rgba(0xe3f0f5ff))
        .flex()
        .flex_col()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .px(px(10.))
                .py(px(5.))
                .bg(linear_gradient(
                    180.,
                    linear_color_stop(rgba(0x23627bff), 0.),
                    linear_color_stop(rgba(0x0e3246ff), 1.),
                ))
                .font_weight(FontWeight::BOLD)
                .child(div().min_w_0().child(data.title))
                .when_some(key, |d, key| {
                    d.child(
                        div()
                            .px_1()
                            .rounded_sm()
                            .bg(rgba(0x04131fc0))
                            .child(key.to_string()),
                    )
                }),
        );
    if data.cost.is_some() || seconds.is_some() {
        card = card.child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .px(px(10.))
                .pt(px(6.))
                .font_weight(FontWeight::SEMIBOLD)
                .when_some(data.cost, |d, cost| {
                    d.child(
                        div()
                            .text_color(rgba(0xffd280ff))
                            .child(super::native_bar::formatted_supplies(u64::from(cost))),
                    )
                })
                .when_some(seconds, |d, seconds| {
                    d.child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(
                                gpui_kit::component::Icon::default()
                                    .path("icons/clock.svg")
                                    .size(px(13.)),
                            )
                            .child(format!("{}s", seconds.ceil() as u32)),
                    )
                }),
        );
    }
    if !data.detail.is_empty() {
        let detail = data
            .detail
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        card = card.child(div().px(px(10.)).pt(px(5.)).child(detail));
    }
    if data.queue_keys {
        card = card.child(div().px(px(10.)).pt(px(7.)).child(queue_keys_row()));
    }
    if !data.status.is_empty() {
        card = card.child(
            div()
                .px(px(10.))
                .pt(px(5.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgba(0xffc47aff))
                .child(data.status),
        );
    }
    gpui::anchored()
        .anchor(anchor)
        .position(gpui::point(px(x), px(y)))
        .snap_to_window_with_margin(px(6.))
        .child(card.pb(px(8.)))
        .into_any_element()
}

impl Render for HudTip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        // Same card as the command tooltip: square corners, a teal title
        // band, then a dark body, so every hint reads as part of the console.
        let body = div()
            .px(px(10.))
            .pt(px(6.))
            .pb(px(8.))
            .flex()
            .flex_col()
            .gap(px(4.))
            .when(!self.detail.is_empty(), |d| {
                d.child(
                    div()
                        .w_full()
                        .text_size(px(12.))
                        .line_height(px(17.))
                        .text_color(rgba(0xbccfe2ff))
                        .child(self.detail.clone()),
                )
            })
            .when(self.queue_keys, |d| d.child(queue_keys_row()))
            .when(!self.status.is_empty(), |d| {
                d.child(
                    div()
                        .w_full()
                        .text_size(px(12.))
                        .line_height(px(17.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgba(0xffc47aff))
                        .child(self.status),
                )
            });
        div()
            .w(px(280.))
            .rounded(px(2.))
            .overflow_hidden()
            .border_1()
            .border_color(rgba(0x5f8fa8ff))
            .bg(rgba(0x061521f7))
            .shadow_md()
            .text_color(rgba(0xe3f0f5ff))
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .px(px(10.))
                    .py(px(5.))
                    .bg(linear_gradient(
                        180.,
                        linear_color_stop(rgba(0x23627bff), 0.),
                        linear_color_stop(rgba(0x0e3246ff), 1.),
                    ))
                    .text_size(px(13.))
                    .font_weight(FontWeight::BOLD)
                    .child(div().flex_1().min_w_0().child(self.title.clone()))
                    .children(
                        self.cost
                            .map(|n| div().text_color(rgba(0xffd280ff)).child(format!("$ {n}"))),
                    ),
            )
            .when(
                !self.detail.is_empty() || self.queue_keys || !self.status.is_empty(),
                |d| d.child(body),
            )
    }
}

fn power_forecast(supply: i32, usage: i32, change: i32) -> String {
    let spare = i64::from(supply) - i64::from(usage) + i64::from(change);
    if spare < 0 {
        format!("Power {change:+} · {} short", -spare)
    } else {
        format!("Power {change:+} · {spare} spare")
    }
}

#[test]
fn power_preview_accounts_for_existing_deficit() {
    assert_eq!(power_forecast(3, 8, 2), "Power +2 · 3 short");
    assert_eq!(power_forecast(10, 4, -5), "Power -5 · 1 spare");
}

fn tip(engine: &CnCGameEngine, command: &NativeCommand) -> HudTip {
    let button = &command.button;
    let mut title = engine.native_hud_text(&button.text_label);
    if title.is_empty() {
        title = if !button.object.is_empty() {
            engine.hud_template_label(&button.object)
        } else if !button.upgrade.is_empty() {
            engine.hud_template_label(&button.upgrade)
        } else {
            super::native_bar::readable_template(button.command_name.trim_start_matches("Command_"))
        };
    }
    let mut detail = engine.native_hud_text(&button.descriptive_text);
    if let Some(frame) = engine.last_presentation_frame.as_ref()
        && let Some(delta) = engine
            .game_logic
            .get_templates()
            .get(&button.object)
            .and_then(|t| t.energy_production)
            .filter(|d| *d != 0)
    {
        if !detail.is_empty() {
            detail.push('\n');
        }
        detail.push_str(&power_forecast(
            frame.local_power_produced,
            frame.local_power_consumed,
            delta,
        ));
    }
    HudTip {
        queue_keys: false,
        title,
        detail,
        cost: button
            .presentation_build_cost
            .or_else(|| {
                button
                    .purchase_cost
                    .get("Cash")
                    .and_then(|n| u32::try_from(*n).ok())
            })
            .filter(|n| *n > 0),
        status: match command.availability {
            CommandAvailability::NotReady => "Recharging",
            CommandAvailability::CantAfford => "Insufficient funds",
            CommandAvailability::Restricted => "Unavailable",
            CommandAvailability::Active => "Active",
            _ => "",
        },
    }
}

fn grid_rect(width: f32, height: f32, slot: usize) -> [f32; 4] {
    super::native_dock::cell_rect(width, height, slot)
}

// The retail palette has fourteen commands. The final two sockets complete
// its four-by-four frame; player shortcuts always stay in their own tray.
fn command_slots(slots: impl Iterator<Item = NativeCommandSlot>) -> ([bool; 16], usize) {
    let mut occupied = [false; 16];
    let mut shortcuts = 0;
    for slot in slots {
        match slot {
            NativeCommandSlot::Grid(i) => occupied[i] = true,
            NativeCommandSlot::Shortcut(_) => shortcuts += 1,
        }
    }
    (occupied, shortcuts)
}

const COMMAND_FACE: &str = "hud-command-face";

// The stamped rim is outside the art but inside the existing hit rectangle.
// Empty sockets get a dark ribbed backing rather than a disabled command.
fn socket([x, y, w, h]: [f32; 4]) -> gpui::Div {
    div()
        .absolute()
        .left(px(x))
        .top(px(y))
        .w(px(w))
        .h(px(h))
        .rounded(px(3.))
        .border_1()
        .border_color(rgba(0x2c363cff))
        .overflow_hidden()
        .bg(linear_gradient(
            180.,
            linear_color_stop(rgba(0x020507ff), 0.),
            linear_color_stop(rgba(0x0d171cff), 1.),
        ))
        .child(
            div()
                .absolute()
                .inset_0()
                .border_2()
                .rounded(px(3.))
                .border_color(rgba(0x040b10cf)),
        )
        .child(
            div()
                .absolute()
                .top(px(4.))
                .bottom(px(4.))
                .left(px(4.))
                .right(px(4.))
                .flex()
                .justify_around()
                .children((0..5).map(|_| div().w(px(1.)).h_full().bg(rgba(0x658b9c15)))),
        )
}

// Hover and "on" must never read alike. Hover is a cool cyan lift of the
// glass; an active toggle (overcharge, a selected stance) is a thick gold
// frame, a warm glow rising from the bottom and a lit pip in the corner.
fn command_glass(enabled: bool, active: bool) -> gpui::Div {
    div()
        .absolute()
        .inset_0()
        .rounded(px(2.))
        .when(active, |d| d.border_2())
        .when(!active, |d| d.border_1())
        .border_color(rgba(if active { 0xffcf4aff } else { 0x02080caa }))
        .bg(if active {
            linear_gradient(
                0.,
                linear_color_stop(rgba(0xffc23a66), 0.),
                linear_color_stop(rgba(0xffc23a00), 0.55),
            )
        } else {
            linear_gradient(
                180.,
                linear_color_stop(rgba(if enabled { 0xe1f5ff38 } else { 0x34526e22 }), 0.),
                linear_color_stop(rgba(0x06152300), 0.36),
            )
        })
        .when(active, |d| {
            d.child(
                div()
                    .absolute()
                    .top(px(3.))
                    .right(px(3.))
                    .size(px(6.))
                    .rounded_full()
                    .border_1()
                    .border_color(rgba(0x5a3a00ff))
                    .bg(rgba(0xffe27aff))
                    .shadow_sm(),
            )
        })
        .when(enabled, |d| {
            d.group_hover(COMMAND_FACE, move |d| {
                if active {
                    d.border_color(rgba(0xfff0b0ff))
                } else {
                    d.bg(rgba(0xbfeaff24)).border_color(rgba(0x8fe3ffff))
                }
            })
        })
}

// Retail defines separate grid and player shortcuts for one power. Keep
// the authored grid position, but never hide a usable alternate source.
fn duplicates_grid_power(
    power: &str,
    enabled: bool,
    count: i32,
    other: &str,
    usable: bool,
) -> bool {
    !power.is_empty() && count <= 1 && (!enabled || usable) && other.eq_ignore_ascii_case(power)
}

// Intersect the clock hand with the icon edge. A rectangle needs only
// its remaining corners and the two rays to shade the unfinished sector.
fn sweep_edge(progress: f32, half: glam::Vec2) -> glam::Vec2 {
    let (sin, cos) = (progress * std::f32::consts::TAU).sin_cos();
    let ray = glam::Vec2::new(sin, -cos);
    ray / (ray.abs() / half).max_element()
}

pub(super) fn quantity_badge(quantity: usize, active: bool) -> gpui::Div {
    div()
        .absolute()
        .top_0()
        .left_0()
        .rounded_br_sm()
        .min_w(px(13.))
        .text_center()
        .px(px(2.))
        .text_size(px(11.))
        .line_height(px(14.))
        .font_weight(FontWeight::BOLD)
        .bg(rgba(0x03111ec4))
        .text_color(rgba(if active { 0xffdc95ff } else { 0xe1f2ffff }))
        .child(quantity.to_string())
}

pub(super) fn production_sweep(progress: f32) -> impl IntoElement {
    gpui::canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let center = bounds.center();
            let half = glam::Vec2::new(bounds.size.width.into(), bounds.size.height.into()) * 0.5;
            if half.min_element() <= 0. || progress >= 1. {
                return;
            }
            let pos = |v: glam::Vec2| gpui::point(center.x + px(v.x), center.y + px(v.y));
            let edge = pos(sweep_edge(progress, half));
            let mut shade = gpui::PathBuilder::fill();
            shade.move_to(center);
            shade.line_to(edge);
            let corner = half.x.atan2(half.y) / std::f32::consts::TAU;
            for (turn, x, y) in [
                (corner, 1., -1.),
                (0.5 - corner, 1., 1.),
                (0.5 + corner, -1., 1.),
                (1. - corner, -1., -1.),
            ] {
                if turn > progress {
                    shade.line_to(pos(half * glam::Vec2::new(x, y)));
                }
            }
            shade.line_to(pos(glam::Vec2::new(0., -half.y)));
            shade.close();
            if let Ok(path) = shade.build() {
                window.paint_path(path, rgba(0x031323ac));
            }
            let mut hand = gpui::PathBuilder::stroke(px(1.5));
            hand.move_to(center);
            hand.line_to(edge);
            if let Ok(path) = hand.build() {
                window.paint_path(path, rgba(0xffd17fff));
            }
        },
    )
    .absolute()
    .inset_0()
}

#[test]
fn production_clock_tracks_the_rectangular_cameo_clockwise() {
    let half = glam::Vec2::new(23., 17.);
    for (i, (x, y)) in [(0., -17.), (23., 0.), (0., 17.), (-23., 0.), (0., -17.)]
        .into_iter()
        .enumerate()
    {
        assert!(sweep_edge(i as f32 * 0.25, half).distance(glam::Vec2::new(x, y)) < 0.001);
    }
}

impl GeneralsGpuiHostView {
    pub(super) fn native_command_grid(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let engine = self.engine.as_mut()?;
        if !engine.control_bar.native_hud()
            || engine.current_state != super::super::GameState::InGame
            || engine.control_bar.get_control_bar_stage() == ControlBarStage::Hidden
            || engine.game_logic.cinematic_letterbox()
            || engine.presentation_or_boot_in_replay_game()
        {
            return None;
        }
        let viewport = window.viewport_size();
        let width = f32::from(viewport.width);
        let height = f32::from(viewport.height);
        let mut side = engine.side_layout(window);
        if let Some(s) = side.as_mut()
            && self.cancelled_site.is_some()
        {
            // The outgoing construction portrait still occupies the full bay.
            s.portrait_w = s.width;
        }
        // The bottom dock seats the grid in the centre well of its housing.
        let dock =
            super::native_dock::Dock::new(width, engine.control_bar.native_panel_height(width));
        let well = dock.grid();
        let panel_w = side.map_or(well[2], |s| s.width);
        let panel_h = side.map_or(well[3], |s| s.visible_grid_h());
        let mut grid = div()
            .id("native-command-grid")
            .absolute()
            .left(px(side.map_or(well[0], |s| s.x)))
            .bottom(px(side.map_or(dock.margin(), |s| height - s.deck_end())))
            .w(px(panel_w))
            .h(px(panel_h))
            .occlude();
        let mut commands: Vec<_> = engine.control_bar.native_commands().collect();
        // native_commands yields the 14 authored slots first. Preserve each
        // remaining shortcut's original ID for dispatch and keyboard input.
        let start = commands.partition_point(|c| matches!(c.slot, NativeCommandSlot::Grid(_)));
        if start > 0 && start < commands.len() {
            let mut tray = commands.split_off(start);
            tray.retain(|c| {
                !commands.iter().any(|g| {
                    duplicates_grid_power(
                        &c.button.special_power,
                        c.enabled,
                        c.count,
                        &g.button.special_power,
                        g.enabled,
                    )
                })
            });
            commands.append(&mut tray);
        }
        let (occupied, shortcuts) = command_slots(commands.iter().map(|c| c.slot));
        if let Some(side) = side
            && commands.len() > shortcuts
        {
            for (slot, filled) in occupied.into_iter().enumerate() {
                if !filled {
                    grid = grid.child(socket(side.command(slot)));
                }
            }
        } else if side.is_none() {
            // The bottom housing bakes a mesh socket under every cell, so
            // empty slots need no element of their own.
        } else if let Some(side) = side
            && commands.len() == shortcuts
            && side.shows_quick_selection()
            && let Some(frame) = engine.last_presentation_frame.as_ref()
        {
            grid =
                grid.child(side.quick_selection(frame, engine.host_direct_visual_world_epoch, cx));
        }
        // Keep the first power anchored to the bottom socket as more unlock.
        let tray_bottom = if side.is_some() {
            1.
        } else {
            dock.panel_h + super::native_dock::RAIL_H + 8.
        };
        let available = (height - tray_bottom - 36.) / shortcuts.max(1) as f32;
        let (shortcut_w, shortcut_h) = if let Some(side) = side {
            let [_, _, w, h] = side.command(0);
            let fit = ((available - 4.) / h).clamp(0., 1.);
            (w * fit, h * fit)
        } else {
            let pitch = available.clamp(18., 60.);
            (pitch * 1.28, pitch - 4.)
        };
        let mut tray = div()
            .absolute()
            .when(side.is_none(), |tray| {
                // A small gunmetal rack flush with the screen edge holds the
                // special-power keys, like a pod of the dock.
                tray.right_0()
                    .p(px(4.))
                    .pr(px(5.))
                    .rounded_l(px(3.))
                    .border_1()
                    .border_r_0()
                    .border_color(rgba(0x0a0d10ff))
                    .bg(gpui::linear_gradient(
                        90.,
                        gpui::linear_color_stop(rgba(0x56626aff), 0.),
                        gpui::linear_color_stop(rgba(0x2a3237ff), 1.),
                    ))
                    .shadow_lg()
            })
            .when_some(side, |tray, s| {
                let rack = tray
                    .bg(rgba(0x091923fa))
                    .border_1()
                    .border_color(rgba(0x54768bff))
                    .p(px(4.))
                    .gap(px(4.))
                    .flex_col_reverse();
                let offset = (s.portrait_w - 1.).max(0.);
                if s.left {
                    rack.left(px(offset)).rounded_r_md()
                } else {
                    rack.right(px(offset)).rounded_l_md()
                }
            })
            .bottom(px(tray_bottom))
            .flex()
            .when(side.is_none(), |d| d.flex_col().gap(px(4.)));
        let grid_keys =
            engine.modern_production_enabled() && engine.modern_setting("ModernKeys", 0) == 1;
        let tips = !engine.receiving_tooltips_disabled();
        let mut can_decode = true;
        let mut preview = None;
        let inspect = !self.menu_visible
            && !self.economy.open
            && self.held_buttons.is_empty()
            && !engine.game_client.diplomacy().is_active()
            && !engine.control_bar.get_science_state().is_visible;
        let mut tray_row = 0;
        let mut production = std::collections::HashMap::new();
        if let Some(frame) = engine.last_presentation_frame.as_ref() {
            for &id in &frame.selected {
                if let Some(producer) = engine
                    .presentation_ro(id)
                    .filter(|o| frame.is_owned_by_local(o))
                {
                    for (i, order) in producer.production_queue.iter().enumerate() {
                        let (count, active) = production
                            .entry((order.is_upgrade, order.template_name.as_str()))
                            .or_insert((0usize, None::<f32>));
                        *count += 1;
                        if i == 0 {
                            *active =
                                Some(active.unwrap_or(0.).max(order.progress_ratio).clamp(0., 1.));
                        }
                    }
                }
            }
        }
        let construction = side
            .and_then(|_| super::native_bar::selected_site(engine))
            .map(|s| (s.template_name.clone(), s.construction_percent));
        let mut by_slot = [None; 16];
        for command in &commands {
            if let NativeCommandSlot::Grid(i) = command.slot {
                let b = &command.button;
                by_slot[i] = production
                    .get(&(false, b.object.as_str()))
                    .or_else(|| production.get(&(true, b.upgrade.as_str())))
                    .copied();
            }
        }
        for command in commands {
            let queued = match command.slot {
                NativeCommandSlot::Grid(i) => by_slot[i],
                NativeCommandSlot::Shortcut(_) => None,
            };
            let (index, key, rect) = match command.slot {
                NativeCommandSlot::Grid(i) => (
                    i,
                    grid_keys.then(|| (GRID_KEYS[i] as char).to_ascii_uppercase()),
                    Some(side.map_or_else(|| grid_rect(panel_w, panel_h, i), |s| s.command(i))),
                ),
                NativeCommandSlot::Shortcut(i) => {
                    tray_row += 1;
                    (i + 14, None, None)
                }
            };
            let command_tip = |engine: &CnCGameEngine| {
                let mut data = tip(engine, &command);
                if queued.is_some() && engine.modern_production_enabled() {
                    data.queue_keys = true;
                }
                data
            };
            let focused = if let Some(s) = side {
                let over = inspect && self.hovered_order == Some(index);
                if over && tips {
                    let data = command_tip(engine);
                    let seconds = engine
                        .game_logic
                        .get_templates()
                        .get(&command.button.object)
                        .map(|t| t.build_time)
                        .filter(|n| n.is_finite() && *n > 0.);
                    let (y, inset) = if let Some([_, y, _, _]) = rect {
                        (s.grid_y() + y, 0.)
                    } else {
                        let pitch = shortcut_h + 4.;
                        (
                            height - tray_bottom - 1. - tray_row as f32 * pitch,
                            shortcut_w + 9. + s.portrait_w - s.width,
                        )
                    };
                    preview = Some(dock_tip(data, seconds, key, s, y, inset));
                }
                over
            } else {
                false
            };
            let image = engine.promotion_artwork(&command.button.button_image, &mut can_decode);
            let active = command.availability == CommandAvailability::Active;
            let flashing = command.button.flash_count > 0 && command.button.flash_count % 2 == 1;
            let mut item = div()
                .id(("native-command", index))
                .when(side.is_some(), |d| {
                    d.on_hover(cx.listener(move |view, over: &bool, _, cx| {
                        if *over {
                            view.hovered_order = Some(index);
                        } else if view.hovered_order == Some(index) {
                            view.hovered_order = None;
                        }
                        cx.notify();
                    }))
                })
                .group(COMMAND_FACE)
                .occlude()
                .rounded(px(3.))
                .overflow_hidden()
                .bg(rgba(0x060b0eff))
                .shadow_md()
                .border_1()
                .border_color(rgba(if active {
                    0xffcf4aff
                } else if command.enabled {
                    0x93a4adff
                } else {
                    0x323c43ff
                }))
                .flex()
                .items_center()
                .justify_center();
            item = if let Some([x, y, w, h]) = rect {
                item.absolute().left(px(x)).top(px(y)).w(px(w)).h(px(h))
            } else {
                item.relative().w(px(shortcut_w)).h(px(shortcut_h))
            };
            item = if let Some(art) = image {
                item.child(
                    img(art)
                        .absolute()
                        .inset_0()
                        .size_full()
                        .object_fit(if side.is_some() {
                            ObjectFit::Cover
                        } else {
                            ObjectFit::Fill
                        })
                        .opacity(if command.enabled { 1. } else { 0.52 }),
                )
            } else {
                // No artwork: the name in full on up to two lines over the
                // glass, never cut to "Spy Sat…".
                item.child(
                    div()
                        .max_w_full()
                        .max_h_full()
                        .px(px(3.))
                        .overflow_hidden()
                        .text_center()
                        .text_size(px(if rect.is_none() {
                            10.
                        } else {
                            (width / 80.).clamp(10., 14.)
                        }))
                        .line_height(px(if rect.is_none() { 12. } else { 16. }))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgba(0xd2e2f2ff))
                        .child(tip(engine, &command).title),
                )
            };
            if let Some(overlay) = command
                .button
                .overlay_image
                .as_deref()
                .and_then(|name| engine.promotion_artwork(name, &mut can_decode))
            {
                item = item.child(img(overlay).absolute().inset_0().size_full().object_fit(
                    if side.is_some() {
                        ObjectFit::Cover
                    } else {
                        ObjectFit::Fill
                    },
                ));
            }
            item = item.child(command_glass(command.enabled, active));
            if flashing {
                item = item.child(
                    div()
                        .absolute()
                        .inset_0()
                        .bg(rgba(0xffd47440))
                        .border_2()
                        .border_color(rgba(0xffd474ff)),
                );
            }
            if let Some(percent) = command.ready_percent.filter(|p| *p < 100)
                && side.is_none()
                && rect.is_none()
            {
                // Recharging power: the same sweep as a build in progress,
                // with the charge on top.
                item = item.child(production_sweep(percent as f32 / 100.)).child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(12.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgba(0xe8f4faff))
                        .child(format!("{percent}%")),
                );
            } else if let Some(percent) = command.ready_percent.filter(|p| *p < 100) {
                item = item.child(
                    div()
                        .absolute()
                        .bottom_0()
                        .left_0()
                        .right_0()
                        .h(px(4.))
                        .bg(rgba(0x041324ee))
                        .child(
                            div()
                                .h_full()
                                .w(relative(percent as f32 / 100.))
                                .bg(rgba(0x79cffaff)),
                        ),
                );
            }
            if let Some((quantity, progress)) = queued {
                if let Some(fraction) = progress {
                    item = item
                        .child(production_sweep(fraction))
                        .border_color(rgba(0xffce78ff));
                }
                if quantity > 1 {
                    item = item.child(quantity_badge(quantity, progress.is_some()));
                }
            } else if let Some((_, fraction)) = construction.as_ref().filter(|(name, _)| {
                matches!(command.slot, NativeCommandSlot::Grid(_))
                    && command.button.object.eq_ignore_ascii_case(name)
            }) {
                item = item
                    .child(production_sweep(*fraction))
                    .border_color(rgba(0xffce78ff));
            } else if command.count > 1 {
                item = item.child(
                    div()
                        .absolute()
                        .bottom_0()
                        .right_0()
                        .px_1()
                        .text_sm()
                        .bg(rgba(0x041426ed))
                        .text_color(rgba(0xffda88ff))
                        .child(command.count.to_string()),
                );
            }
            if let Some(key) = key {
                item = item.child(
                    div()
                        .absolute()
                        .top_0()
                        .right_0()
                        .px_1()
                        .rounded_bl_sm()
                        .text_size(px((width / 88.).clamp(9., 13.)))
                        .font_weight(FontWeight::SEMIBOLD)
                        .line_height(px((width / 70.).clamp(13., 18.)))
                        .bg(rgba(0x051120df))
                        .text_color(rgba(0xf5f9ffff))
                        .child(key.to_string()),
                );
            }
            if focused {
                let tint = if command.enabled {
                    0xffd36aff
                } else {
                    0xa4c6d6ff
                };
                item = item.border_color(rgba(tint)).child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded(px(3.))
                        .border_1()
                        .border_color(rgba(tint))
                        .bg(rgba(if command.enabled {
                            0xffce452e
                        } else {
                            0x93b6d116
                        })),
                );
            }
            if tips && side.is_none() {
                let mut tip = command_tip(engine);
                if let Some(key) = key {
                    tip.title.push_str(&format!("  [{key}]"));
                }
                item = item.tooltip(move |_, cx| cx.new(|_| tip.clone()).into());
            }
            if queued.is_some() && engine.modern_production_enabled() {
                let epoch = engine.host_direct_visual_world_epoch;
                let upgrade = command.button.object.is_empty();
                let target = if upgrade {
                    command.button.upgrade.clone()
                } else {
                    command.button.object.clone()
                };
                item = item.on_mouse_down(
                    gpui::MouseButton::Right,
                    cx.listener(move |view, event: &gpui::MouseDownEvent, _, cx| {
                        view.cancel_matching(epoch, &target, upgrade, event.modifiers.shift);
                        cx.stop_propagation();
                        cx.notify();
                    }),
                );
            }
            if command.enabled {
                item = item
                    .cursor_pointer()
                    .hover(|s| s.border_color(rgba(0xffc45aff)))
                    .active(|s| s.border_color(rgba(0x9bb7c8ff)))
                    .on_click(cx.listener(move |view, _, _, cx| {
                        if let Some(engine) = view.engine.as_mut() {
                            engine.activate_native_hud_command(&command);
                        }
                        cx.notify();
                    }));
            }
            if rect.is_some() {
                grid = grid.child(item);
            } else {
                tray = tray.child(item);
            }
        }
        Some(
            div()
                .absolute()
                .inset_0()
                .child(grid)
                .when(shortcuts > 0 && !self.economy.open, |d| d.child(tray))
                .children(preview)
                .into_any_element(),
        )
    }
}

#[test]
fn side_command_sockets_leave_tray_and_reserved_positions_independent() {
    use NativeCommandSlot::{Grid, Shortcut};
    let (slots, shortcuts) =
        command_slots([Grid(0), Grid(13), Shortcut(0), Shortcut(1)].into_iter());
    assert_eq!(shortcuts, 2);
    assert!(slots[0] && slots[13]);
    assert!(!slots[1] && !slots[14] && !slots[15]);
    let (slots, shortcuts) = command_slots((0..14).map(Grid));
    assert_eq!(shortcuts, 0);
    assert!(slots[..14].iter().all(|&slot| slot));
    assert!(!slots[14] && !slots[15]);
}

#[test]
fn all_command_slots_stay_in_bounds_in_authored_column_order() {
    for width in [640., 1024., 1920., 3840.] {
        let w = width * 0.52_f32;
        let h = game_client::gui::control_bar::ControlBar::native_grid_height(width);
        for slot in 0..14 {
            let [x, y, cw, ch] = grid_rect(w, h, slot);
            assert!(x >= 5. && y >= 5. && x + cw <= w - 5. && y + ch <= h - 5.);
            assert!(cw <= ch * 1.46);
            if slot % 2 == 1 {
                assert_eq!(x, grid_rect(w, h, slot - 1)[0]);
            }
        }
    }
}

#[test]
fn native_grid_power_shortcut_only_collapses_equivalent_actions() {
    let power = "SpecialPowerSpySatellite";
    assert!(duplicates_grid_power(
        power,
        true,
        1,
        "specialpowerspysatellite",
        true
    ));
    assert!(!duplicates_grid_power(power, true, 1, power, false));
    assert!(!duplicates_grid_power(power, true, 2, power, true));
    assert!(!duplicates_grid_power(power, true, 1, "AnotherPower", true));
    assert!(!duplicates_grid_power("", true, 1, "", true));
}
