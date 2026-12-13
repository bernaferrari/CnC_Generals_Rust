//! Command cameos use the authored, column-major 14-slot grid. The action
//! contains the presented command identity, never an index into a WND tree.
use super::*;
use crate::cnc_game_engine::gpui_menu_host::GRID_KEYS;
use game_client::gui::control_bar::{
    CommandAvailability, ControlBarStage, NativeCommand, NativeCommandSlot,
};
use gpui::{FontWeight, ObjectFit, img, relative};

#[derive(Clone)]
pub(super) struct HudTip {
    title: String,
    detail: String,
    cost: Option<u32>,
    status: &'static str,
}

impl HudTip {
    pub(super) fn new(title: String, detail: String, status: &'static str) -> Self {
        Self {
            title,
            detail,
            status,
            cost: None,
        }
    }
}

impl Render for HudTip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .max_w(px(302.))
            .p_3()
            .bg(rgba(0x081828fa))
            .rounded_md()
            .border_1()
            .border_color(rgba(0x537691ff))
            .text_color(rgba(0xe7eff9ff))
            .text_sm()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .flex()
                    .gap_3()
                    .justify_between()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.title.clone())
                    .children(
                        self.cost
                            .map(|n| div().text_color(rgba(0xffd186ff)).child(format!("$ {n}"))),
                    ),
            )
            .when(!self.detail.is_empty(), |d| {
                d.child(
                    div()
                        .text_xs()
                        .text_color(rgba(0xbccfe2ff))
                        .child(self.detail.clone()),
                )
            })
            .when(!self.status.is_empty(), |d| {
                d.child(
                    div()
                        .text_xs()
                        .text_color(rgba(0xffcd89ff))
                        .child(self.status),
                )
            })
    }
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
    HudTip {
        title,
        detail: engine.native_hud_text(&button.descriptive_text),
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
    let h = (height - 8.) * 0.5;
    // Keep art readable on ultrawide screens without changing slot order.
    let w = ((width - 8.) / 7.).min((h - 4.) * 1.45 + 4.);
    let origin = (width - 7. * w) * 0.5;
    [
        origin + 2. + w * (slot / 2) as f32,
        6. + h * (slot % 2) as f32,
        (w - 4.).max(1.),
        (h - 4.).max(1.),
    ]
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
        let panel_w = width * 0.52;
        let panel_h = game_client::gui::control_bar::ControlBar::native_grid_height(width);
        let mut grid = div()
            .id("native-command-grid")
            .absolute()
            .left(px(width * 0.24))
            .bottom_0()
            .w(px(panel_w))
            .h(px(panel_h))
            .occlude();
        let commands: Vec<_> = engine.control_bar.native_commands().collect();
        let shortcuts = commands
            .iter()
            .filter(|c| matches!(c.slot, NativeCommandSlot::Shortcut(_)))
            .count();
        let shortcut_h = ((height - panel_h - 56.) / shortcuts.max(1) as f32).clamp(18., 60.);
        let mut tray = div()
            .absolute()
            .right(px(7.))
            .bottom(px(panel_h + 42.))
            .flex()
            .flex_col()
            .gap_1();
        let grid_keys =
            engine.modern_production_enabled() && engine.modern_setting("ModernKeys", 0) == 1;
        let tips = !engine.receiving_tooltips_disabled();
        let mut can_decode = true;
        for command in commands {
            let (index, key, rect) = match command.slot {
                NativeCommandSlot::Grid(i) => (
                    i,
                    grid_keys.then(|| (GRID_KEYS[i] as char).to_ascii_uppercase()),
                    Some(grid_rect(panel_w, panel_h, i)),
                ),
                NativeCommandSlot::Shortcut(i) => (i + 14, None, None),
            };
            let tip = tip(engine, &command);
            let image = engine.promotion_artwork(&command.button.button_image, &mut can_decode);
            let active = command.availability == CommandAvailability::Active;
            let flashing = command.button.flash_count > 0 && command.button.flash_count % 2 == 1;
            let mut item = div()
                .id(("native-command", index))
                .occlude()
                .rounded_sm()
                .overflow_hidden()
                .bg(rgba(0x102133ff))
                .border_1()
                .border_color(rgba(if active {
                    0x79dfb6ff
                } else if command.enabled {
                    0x6184a7ff
                } else {
                    0x30475eff
                }))
                .flex()
                .items_center()
                .justify_center();
            item = if let Some([x, y, w, h]) = rect {
                item.absolute().left(px(x)).top(px(y)).w(px(w)).h(px(h))
            } else {
                item.relative()
                    .w(px(shortcut_h * 1.28))
                    .h(px(shortcut_h - 4.))
            };
            item = if let Some(art) = image {
                item.child(
                    img(art)
                        .absolute()
                        .inset_0()
                        .size_full()
                        .object_fit(ObjectFit::Fill)
                        .opacity(if command.enabled { 1. } else { 0.52 }),
                )
            } else {
                item.child(
                    div()
                        .max_w_full()
                        .px_1()
                        .truncate()
                        .text_size(px((width / 80.).clamp(10., 14.)))
                        .text_color(rgba(0xd2e2f2ff))
                        .child(tip.title.clone()),
                )
            };
            if let Some(overlay) = command
                .button
                .overlay_image
                .as_deref()
                .and_then(|name| engine.promotion_artwork(name, &mut can_decode))
            {
                item = item.child(
                    img(overlay)
                        .absolute()
                        .inset_0()
                        .size_full()
                        .object_fit(ObjectFit::Fill),
                );
            }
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
            if let Some(percent) = command.ready_percent.filter(|p| *p < 100) {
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
            if let Some(key) = key {
                item = item.child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .px_1()
                        .rounded_br_sm()
                        .text_size(px((width / 88.).clamp(9., 13.)))
                        .font_weight(FontWeight::SEMIBOLD)
                        .line_height(px((width / 70.).clamp(13., 18.)))
                        .bg(rgba(0x051120df))
                        .text_color(rgba(0xf5f9ffff))
                        .child(key.to_string()),
                );
            }
            if command.count > 1 {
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
            if tips {
                let mut tip = tip;
                if let Some(key) = key {
                    tip.title.push_str(&format!("  [{key}]"));
                }
                item = item.tooltip(move |_, cx| cx.new(|_| tip.clone()).into());
            }
            if command.enabled {
                item = item
                    .cursor_pointer()
                    .hover(|s| s.border_color(rgba(0xffda85ff)))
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
                .child(tray)
                .into_any_element(),
        )
    }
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
