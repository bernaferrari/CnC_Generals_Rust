//! The match HUD reads the same frozen selection and economy as the command
//! bridge. Layout and pointer ownership are entirely local to the GPUI view.
use super::native_commands::{HudTip, quantity_badge};
use super::native_economy::{QueueSlot, active_producer};
use super::*;
use crate::presentation_frame::PresentationProductionItem;
use game_client::gui::control_bar::{ControlBarStage, MAX_BUILD_QUEUE_BUTTONS};
use gpui::{FontWeight, ObjectFit, img, relative};

fn suggested_slot(occupied: u16, exact_match: bool) -> Option<u8> {
    (1..=9)
        .chain([0])
        .find(|slot| !exact_match && occupied & (1 << slot) == 0)
}

fn visit_nearby(
    frame: &crate::presentation_frame::PresentationFrame,
    anchor: &crate::presentation_frame::RenderableObject,
    grouped: impl Fn(crate::game_logic::ObjectId) -> bool,
    mut visit: impl FnMut(f32, crate::game_logic::ObjectId),
) {
    use crate::game_logic::KindOf;
    use crate::presentation_frame::{PresentationObjectType, RenderableObject};
    let eligible = |o: &RenderableObject| {
        o.is_mobile
            && o.has_weapon
            && !o.is_structure
            && o.health_current > 0.
            && !o.sold
            && !o.destroyed
            && o.contained_by.is_none()
            && !o
                .kind_of
                .iter()
                .any(|k| matches!(k, KindOf::Dozer | KindOf::Worker | KindOf::Harvester))
            && frame.is_owned_by_local(o)
            && crate::unit_control::UnitControlSystem::presentation_is_selectable(o)
    };
    let air = |o: &RenderableObject| {
        o.object_type == PresentationObjectType::Aircraft || o.kind_of.contains(&KindOf::Aircraft)
    };
    if !eligible(anchor) {
        return;
    }
    let airborne = air(anchor);
    for o in &frame.objects {
        if o.selected || o.id == anchor.id {
            continue;
        }
        let delta = o.position - anchor.position;
        let distance = delta.x * delta.x + delta.z * delta.z;
        if distance <= 120. * 120. && eligible(o) && air(o) == airborne && !grouped(o.id) {
            visit(distance, o.id);
        }
    }
}

impl CnCGameEngine {
    // Expand around one fixed point. Repeated clicks must never flood-fill
    // through a chain of units into the next army.
    fn nearby_squad_additions(
        &self,
        mut visit: impl FnMut(f32, crate::game_logic::ObjectId),
    ) -> usize {
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return 0;
        };
        let Some(anchor) = frame
            .selected
            .first()
            .and_then(|id| self.presentation_ro(*id))
        else {
            return 0;
        };
        let Some(player) = self.game_logic.get_player(self.current_player_id) else {
            return 0;
        };
        let mut count = 0;
        visit_nearby(
            frame,
            anchor,
            |id| (0..10).any(|i| player.hotkey_squad(i).is_some_and(|ids| ids.contains(&id))),
            |distance, id| {
                count += 1;
                visit(distance, id);
            },
        );
        let limit = self.live_max_select_count();
        if limit > 0 {
            count.min((limit as usize).saturating_sub(frame.selected.len()))
        } else {
            count
        }
    }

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

pub(super) fn formatted_supplies(value: u64) -> String {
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

// Both levels share a scale. Leave headroom for new supply, but keep
// the demand marker visible even during a complete outage.
fn power_levels(supply: i32, demand: i32) -> (f32, f32) {
    let range = (supply.max(demand).max(8) as f32 * 1.15).ceil();
    (supply.max(0) as f32 / range, demand.max(0) as f32 / range)
}

fn power_rail(
    side: super::native_side::SideHud,
    supply: i32,
    demand: i32,
    tips: bool,
) -> impl IntoElement {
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

fn health_label(current: f32, maximum: f32) -> String {
    let current = current.max(0.).ceil();
    if current >= maximum.ceil() {
        format!("{current:.0}")
    } else {
        format!("{current:.0} / {:.0}", maximum.ceil())
    }
}

fn health_tone(health: f32) -> u32 {
    if health < 0.25 {
        0xf28262ff
    } else if health < 0.5 {
        0xffce75ff
    } else {
        0x5ad3aeff
    }
}

// Keep the original queue indices. A click takes the last copy in the
// chosen run so it never discards progress while another copy is waiting.
fn production_runs(
    items: &[PresentationProductionItem],
) -> impl Iterator<Item = std::ops::Range<usize>> + '_ {
    items
        .chunk_by(|a, b| a.is_upgrade == b.is_upgrade && a.template_name == b.template_name)
        .scan(0, |offset, group| {
            let start = *offset;
            *offset += group.len();
            Some(start..*offset)
        })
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

pub(super) fn meter(fraction: f32, color: u32) -> gpui::Div {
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
    pub(super) fn native_damage(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let engine = self.engine.as_ref()?;
        let width = f32::from(window.viewport_size().width);
        let side = engine.side_layout(window);
        let screen_h = f32::from(window.viewport_size().height);
        let (left, usable, height) = if let Some(s) = side {
            (if s.left { s.width } else { 0. }, width - s.width, screen_h)
        } else {
            (
                0.,
                width,
                screen_h - engine.control_bar.native_panel_height(width) - 34.,
            )
        };
        let (x, y, glyph, opacity, position, target) =
            engine.native_damage_button(usable, height)?;
        let epoch = engine.host_direct_visual_world_epoch;
        let preview =
            if engine.modern_setting("ModernDamage", 1) == 1 && usable >= 360. && height >= 240. {
                self.radar.damage_preview(position, 146., 60.)
            } else {
                None
            };
        let mut alert = div()
            .id("hud-damage-alert")
            .absolute()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .rounded_md()
            .overflow_hidden()
            .bg(rgba(0x241916f7))
            .border_1()
            .border_color(rgba(0xff9551ff))
            .font_weight(FontWeight::BOLD)
            .text_color(rgba(0xffbc79ff))
            .opacity(opacity)
            .hover(|s| s.bg(rgba(0x703719ff)));
        alert = if let Some(map) = preview {
            let victim = engine.presentation_ro(target);
            let name = victim
                .map(|o| engine.hud_template_label(&o.template_name))
                .unwrap_or_else(|| "Last position".to_string());
            let hp = victim.map_or(0., |o| {
                (o.health_current / o.health_max.max(1.)).clamp(0., 1.)
            });
            alert
                .left(px(left + (x - 74.).clamp(8., usable - 156.)))
                .top(px((y - 55.).clamp(8., height - 118.)))
                .w(px(148.))
                .h(px(110.))
                .flex_col()
                .child(
                    div()
                        .w_full()
                        .h(px(22.))
                        .px(px(8.))
                        .flex()
                        .items_center()
                        .justify_between()
                        .text_size(px(12.))
                        .child("Under attack")
                        .child(div().text_size(px(18.)).child(glyph)),
                )
                .child(map)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .px(px(8.))
                        .w_full()
                        .h(px(22.))
                        .text_size(px(11.))
                        .text_color(rgba(0xf1f7ffff))
                        .child(div().truncate().child(name)),
                )
                .child(meter(hp, health_tone(hp)))
        } else {
            alert
                .left(px(left + x - 15.))
                .top(px(y - 15.))
                .size(px(30.))
                .text_size(px(24.))
                .line_height(px(24.))
                .child(glyph)
        };
        if !engine.receiving_tooltips_disabled() {
            alert = alert.tooltip(|_, cx| {
                cx.new(|_| {
                    HudTip::new(
                        "Under attack".into(),
                        "Jump to this location without changing selection.".into(),
                        "",
                    )
                })
                .into()
            });
        }
        Some(
            alert
                .on_click(cx.listener(move |view, _, _, cx| {
                    if let Some(e) = view.engine.as_mut()
                        && e.host_direct_visual_world_epoch == epoch
                        && e.modern_production_enabled()
                        && e.native_bar_visible()
                    {
                        e.modern_focus_group(position);
                        cx.notify();
                    }
                }))
                .into_any_element(),
        )
    }

    pub(super) fn native_bar(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let engine = self.engine.as_mut()?;
        let width = f32::from(window.viewport_size().width);
        let side = engine.side_layout(window);
        let frame = engine.last_presentation_frame.as_ref()?;
        let height = side.map_or_else(
            || engine.control_bar.native_panel_height(width),
            |s| s.detail_h - 12.,
        );
        let detail_width = side.map_or(width * 0.235, |s| s.width - 12.);
        let compact = side.map_or(width < 820., |s| s.width < 285.);
        let low = engine.control_bar.get_control_bar_stage() == ControlBarStage::Low;
        let font = side.map_or_else(
            || (width / 76.).clamp(11., if low { 13. } else { 15. }),
            |s| (s.width / 18.).clamp(11., 20.),
        );
        let padding = if compact || low { 5. } else { 8. };
        let tips = !engine.receiving_tooltips_disabled();
        let replay = engine.presentation_or_boot_in_replay_game();
        let modern = !replay && frame.local_is_alive && engine.modern_production_enabled();
        let rate = if modern {
            let earned = engine
                .game_logic
                .get_player(frame.local_player_id)
                .map_or(0, |player| player.statistics.money_earned());
            self.economy.observe(
                engine.host_direct_visual_world_epoch,
                frame.local_player_id,
                frame.frame.0,
                earned,
            )
        } else {
            self.economy = Default::default();
            None
        };
        if engine.game_client.diplomacy().is_active()
            || engine.control_bar.get_science_state().is_visible
        {
            self.economy.open = false;
        }
        let mut strip = div()
            .absolute()
            .bottom_0()
            .left(px(side.map_or(0., |s| s.x)))
            .w(px(side.map_or(width, |s| s.width)))
            .h(px(side.map_or(height + 34., |s| s.screen_h)))
            .when(side.is_none(), |d| {
                d.occlude().bg(rgba(0x091727fb)).border_t_1()
            })
            .when_some(side, |d, s| {
                // Only the two opaque islands own pointer events. Terrain in
                // between remains available to orders, selection and zoom.
                d.child(self.housing.backing(s, window)).child(
                    div()
                        .absolute()
                        .top_0()
                        .w_full()
                        .h(px(s.deck_end()))
                        .occlude(),
                )
            })
            .border_color(rgba(0x6588a6ff))
            .text_size(px(font))
            .text_color(rgba(0xe4f0fbff));
        let steel = |top, bottom| {
            gpui::linear_gradient(
                180.,
                gpui::linear_color_stop(rgba(top), 0.),
                gpui::linear_color_stop(rgba(bottom), 1.),
            )
        };
        let button = |id: &'static str,
                      label: &'static str,
                      count: Option<u32>,
                      help: &'static str,
                      action: fn(&mut CnCGameEngine)| {
            let accent = count.is_some_and(|n| n > 0);
            let tip = HudTip::new(label.into(), help.into(), "");
            // The primary action is always written out. Only add a symbol
            // alongside it when it leaves room for the count.
            let icon = match id {
                "hud-rank" if side.is_some_and(|s| s.width >= 208.) => Some("icons/star.svg"),
                "hud-idle" if side.is_some() => Some("icons/hard-hat.svg"),
                _ => None,
            };
            let pressed = steel(0x061420ff, 0x16394eff);
            let idle = if accent {
                steel(0x936327ff, 0x382214ff)
            } else {
                steel(0x246381ff, 0x041624ff)
            };
            let highlighted = steel(0x416f85ff, 0x133548ff);
            div()
                .id(id)
                .h(px(side.map_or(25., |s| s.action_h())))
                .when_some(side, |d, s| {
                    d.flex_1()
                        .justify_center()
                        .text_size(px(if s.width < 170. { 10. } else { font }))
                        .whitespace_nowrap()
                })
                .rounded(px(4.))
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
                .bg(rgba(if accent { 0x2d4052ff } else { 0x1a3249ff }))
                .cursor_pointer()
                .font_weight(FontWeight::SEMIBOLD)
                .when(side.is_none(), |d| {
                    d.hover(|d| d.bg(rgba(0x32536eff)).text_color(rgba(0xffffffff)))
                })
                .when(side.is_some(), |d| {
                    d.relative()
                        .border_1()
                        .border_color(rgba(if accent { 0xc8a467ff } else { 0x617e8cff }))
                        .bg(idle)
                        .text_color(rgba(if accent { 0xffdd94ff } else { 0xb6e7faff }))
                        .hover(move |d| {
                            d.bg(highlighted)
                                .border_color(rgba(0x9bdfffff))
                                .text_color(rgba(0xffffffff))
                        })
                        .active(move |d| {
                            d.bg(pressed)
                                .border_color(rgba(0x304a5aff))
                                .text_color(rgba(0x83bfd6ff))
                        })
                })
                .when_some(icon, |d, path| {
                    d.child(
                        gpui_kit::component::Icon::default()
                            .path(path)
                            .size(px(font + 3.)),
                    )
                })
                .child(label)
                .children(count.map(|value| {
                    div()
                        .min_w(px(15.))
                        .when(side.is_some(), |d| {
                            d.px(px(2.))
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
        let mut left = div().flex_1().min_w_0().flex().items_center().gap_1();
        if side.is_none() {
            left = left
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
        let mut queued = 0;
        if !replay {
            let mut idle = 0;
            for object in &frame.objects {
                if crate::cnc_game_engine::selection::modern_idle_builder(frame, object) {
                    idle += 1;
                }
                if modern && active_producer(frame, object) {
                    queued += object.production_queue.len();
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
                left = left.child(idle_button);
            }
            if side.is_none() && (modern || low) {
                left = left.child(button(
                    "hud-density",
                    if low { "+" } else { "−" },
                    None,
                    if low {
                        "Expand the command bar"
                    } else {
                        "Use a compact command bar"
                    },
                    |e| {
                        e.control_bar
                            .toggle_native_density(&mut e.game_logic.session_view.camera)
                    },
                ));
            }
            if side.is_none() && (frame.local_power_consumed > 0 || frame.local_power_produced > 0)
            {
                let used = frame.local_power_consumed;
                let supplied = frame.local_power_produced;
                let margin = i64::from(supplied) - i64::from(used);
                let ratio = used as f32 / (supplied as f32).max(1.);
                let color = if margin < 0 {
                    0xff946bff
                } else if margin == 0 {
                    0xffce75ff
                } else {
                    0x82d8baff
                };
                let power = if margin < 0 && modern {
                    format!("Power  −{}", -margin)
                } else if (side.map_or(width >= 1060., |s| s.width >= 260.)) && modern {
                    format!("Power  {used} / {supplied}  ·  +{margin}")
                } else {
                    format!("Power  {used} / {supplied}")
                };
                let hint = HudTip::new(
                    if margin < 0 {
                        format!("Power shortfall  {}", -margin)
                    } else {
                        format!("Power available  {margin}")
                    },
                    format!("{used} consumed · {supplied} produced"),
                    if margin < 0 { "Low power" } else { "" },
                );
                right = right.child(
                    div()
                        .id("hud-energy")
                        .flex()
                        .flex_col()
                        .justify_center()
                        .gap(px(2.))
                        .min_w_0()
                        .line_height(px(font + 2.))
                        .text_color(rgba(color))
                        .child(div().truncate().child(power))
                        .child(meter(ratio, color))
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
        if side.is_none() {
            tools = tools.child(left);
        }
        let mut side_cash = None;
        if !replay {
            let money = formatted_supplies(frame.local_supplies as u64);
            let mut balance = div()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .font_weight(FontWeight::BOLD)
                .text_size(px(font + 2.))
                .line_height(px(font + 3.))
                .text_color(rgba(0xffd188ff))
                .child(money);
            if let Some(rate) = rate.filter(|&value| value > 0) {
                balance = balance.child(
                    div()
                        .text_size(px(side.map_or(10.5, |_| (font - 1.).max(10.))))
                        .line_height(px(side.map_or(11., |_| font)))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgba(0x82d8baff))
                        .child(format!("+{}/min", formatted_supplies(u64::from(rate)))),
                );
            }
            let cash = div()
                .h_full()
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .min_w(px(if compact { 84. } else { 124. }))
                .px_2()
                .gap_2()
                .when(side.is_none(), |d| d.border_x_1())
                .border_color(rgba(0x365169ff))
                .bg(rgba(if self.economy.open {
                    0x284864ff
                } else {
                    0x091a2bff
                }))
                .child(balance)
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
                        .when(!self.economy.open, |d| d.bg(steel(0x04101aff, 0x102633ff)))
                });
            let cash = if modern {
                let hint = HudTip::new(
                    "Production overview".into(),
                    format!(
                        "{queued} queued across all producers. Income is estimated from money earned over the last minute of game time."
                    ),
                    "Locate producers, repeat units or manage waiting orders",
                );
                cash.id("production-overview")
                    .cursor_pointer()
                    .hover(|d| d.bg(rgba(0x25465fff)))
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
                tools = tools.child(cash);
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
                .border_color(rgba(0x638da2ff))
                .bg(steel(0x285871ff, 0x081926ff))
                .text_color(rgba(0xb5ecffff))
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
                                engine.control_bar.toggle_native_density(
                                    &mut engine.game_logic.session_view.camera,
                                );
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
            strip.child(tools.child(right))
        };
        if !replay
            && !self.economy.open
            && let Some(player) = engine.game_logic.get_player(engine.current_player_id)
        {
            let mut groups = div()
                .absolute()
                .left(px(side.map_or(width * 0.24, |s| {
                    if s.left { s.width + 8. } else { 8. - s.x }
                })))
                .bottom(px(if side.is_some() { 8. } else { height + 40. }))
                .flex()
                .gap_1();
            let mut occupied = 0u16;
            let mut exact_match = false;
            for slot in (1..=9).chain([0]) {
                let Some(ids) = player.hotkey_squad(slot) else {
                    continue;
                };
                let mut total = 0.;
                let mut count = 0;
                let mut selected = true;
                for unit in ids
                    .iter()
                    .filter_map(|id| {
                        frame
                            .objects
                            .binary_search_by_key(&id.0, |o| o.id.0)
                            .ok()
                            .map(|i| &frame.objects[i])
                    })
                    .filter(|unit| {
                        !unit.destroyed
                            && !unit.sold
                            && unit.health_current > 0.
                            && frame.is_owned_by_local(unit)
                    })
                {
                    count += 1;
                    total += (unit.health_current / unit.health_max.max(1.)).clamp(0., 1.);
                    selected &= unit.selected;
                }
                if count == 0 {
                    continue;
                }
                occupied |= 1 << slot;
                selected &= count == frame.selected.len();
                exact_match |= selected;
                let health = total / count as f32;
                let hint = HudTip::new(
                    format!("Group {slot}"),
                    format!(
                        "Strength ×{count} · {:.0}% average health\nCtrl+{slot} replaces · Shift+{slot} adds to selection{}",
                        health * 100.,
                        if modern {
                            format!("\nCtrl+Shift+{slot} adds units to the group")
                        } else {
                            String::new()
                        }
                    ),
                    "Double-tap the number to center",
                );
                let cell_width = (width * 0.052 - 4.).clamp(30., 58.);
                let mut cell = div()
                    .id(("hud-group", slot as usize))
                    .cursor_pointer()
                    .occlude()
                    .flex()
                    .flex_col()
                    .w(px(cell_width))
                    .overflow_hidden()
                    .rounded_sm()
                    .border_1()
                    .border_color(rgba(if selected { 0x8bdbeeff } else { 0x365169ff }))
                    .bg(rgba(if selected { 0x234c61f5 } else { 0x0d2339f5 }))
                    .hover(|d| d.bg(rgba(0x294766ff)))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .px(px(if compact { 2. } else { 5. }))
                            .h(px(22.))
                            .text_size(px((cell_width * 0.31).clamp(10., 14.)))
                            .child(
                                div()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgba(0xffce80ff))
                                    .child(slot.to_string()),
                            )
                            .child(
                                div()
                                    .text_size(px((cell_width * 0.27).clamp(9., 13.)))
                                    .child(format!("×{count}")),
                            ),
                    );
                if modern {
                    cell = cell.child(meter(health, health_tone(health)));
                }
                groups = groups.child(
                    cell.when(tips, |d| {
                        d.tooltip(move |_, cx| cx.new(|_| hint.clone()).into())
                    })
                    .on_click(cx.listener(move |view, _, _, cx| {
                        if let Some(e) = view.engine.as_mut() {
                            e.handle_control_group_hotkey(slot);
                            cx.notify();
                        }
                    })),
                );
            }
            if modern
                && engine.pending_structure_placement.is_none()
                && !frame.selected.is_empty()
                && frame.selected.iter().all(|id| {
                    engine.presentation_ro(*id).is_some_and(|o| {
                        frame.is_owned_by_local(o)
                            && !o.destroyed
                            && !o.sold
                            && o.health_current > 0.
                    })
                })
            {
                let action = |id: &'static str, label: String, hint: HudTip| {
                    div()
                        .id(id)
                        .cursor_pointer()
                        .occlude()
                        .flex()
                        .items_center()
                        .justify_center()
                        .h(px(26.))
                        .px(px(8.))
                        .rounded_sm()
                        .border_1()
                        .border_color(rgba(0x52778fff))
                        .bg(rgba(0x0d2339ed))
                        .hover(|d| d.bg(rgba(0x27526aff)))
                        .text_size(px(12.))
                        .text_color(rgba(0xdaf5ffff))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(label)
                        .when(tips, |d| {
                            d.tooltip(move |_, cx| cx.new(|_| hint.clone()).into())
                        })
                };
                if let Some(slot) = suggested_slot(occupied, exact_match) {
                    let hint = HudTip::new(
                        format!("Create group {slot}"),
                        format!("Save this selection with Ctrl+{slot}. Press {slot} to recall it."),
                        "Ctrl + any number assigns that slot",
                    );
                    groups = groups.child(
                        action("save-group", format!("+ Group {slot}"), hint).on_click(
                            cx.listener(move |view, _, _, cx| {
                                if let Some(e) = view.engine.as_mut()
                                    && e.game_logic
                                        .live_player_hotkey_squad_ids(e.current_player_id, slot)
                                        .is_none_or(|ids| ids.is_empty())
                                    && !e.ui_selected_ids(e.current_player_id).is_empty()
                                {
                                    e.create_control_group(slot, false);
                                    cx.notify();
                                }
                            }),
                        ),
                    );
                }
                let nearby = engine.nearby_squad_additions(|_, _| {});
                if nearby > 0 {
                    let hint = HudTip::new(
                        "Expand selection".into(),
                        "Add nearby ungrouped combat units. Ground and air stay separate.".into(),
                        "Existing groups stay unchanged",
                    );
                    groups = groups.child(
                        action("expand-group", format!("+ {nearby} nearby"), hint).on_click(
                            cx.listener(|view, _, _, cx| {
                                if let Some(e) = view.engine.as_mut() {
                                    let mut ids = e.ui_selected_ids(e.current_player_id);
                                    let mut more = Vec::new();
                                    let count =
                                        e.nearby_squad_additions(|d, id| more.push((d, id)));
                                    if count > 0 {
                                        more.sort_by(|a, b| {
                                            a.0.total_cmp(&b.0).then(a.1.0.cmp(&b.1.0))
                                        });
                                        ids.extend(more.into_iter().take(count).map(|(_, id)| id));
                                        e.host_set_selection(e.current_player_id, ids);
                                        cx.notify();
                                    }
                                }
                            }),
                        ),
                    );
                }
            }
            strip = strip.child(groups);
        }
        let mut detail = div()
            .absolute()
            .bottom_0()
            .right_0()
            .w(px(detail_width))
            .h(px(height))
            .when(side.is_none(), |d| d.border_l_1())
            .when(side.is_some(), |d| {
                d.right_0()
                    .w(px(detail_width + 12.))
                    .occlude()
                    .border_1()
                    .bg(steel(0x07121cff, 0x142a38ff))
            })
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
            if side.is_some() && !show_queue && frame.selected.len() == 1 {
                let hp = object.health_current.max(0.);
                let max_hp = object.health_max;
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
                let image = portrait.and_then(|n| engine.promotion_artwork(&n, &mut true));
                // Use the whole selection bay for the authored portrait.
                // A bottom scrim keeps the caption readable over bright artwork.
                let caption_h = (font + 13.).round();
                let ratio = if max_hp > 0. {
                    (hp / max_hp).clamp(0., 1.)
                } else {
                    0.
                };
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
                    .child(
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
                    .when_some(condition, |d, status| {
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
                    .child(caption)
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
                return Some(strip.child(detail).into_any_element());
            }
            let compact_queue = show_queue
                && height < 104.
                && production_runs(&object.production_queue).nth(4).is_some();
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
            if side.is_some()
                && !compact_queue
                && frame.selected.len() == 1
                && object.health_max > 0.
                && object.health_current < object.health_max
            {
                let hp = object.health_current / object.health_max;
                title = title.child(
                    div()
                        .flex_none()
                        .text_color(rgba(health_tone(hp)))
                        .child(format!("{:.0}%", hp.clamp(0., 1.) * 100.)),
                );
            }
            detail = detail.child(title);
            if object.health_max > 0. && side.is_none() {
                let hp = object.health_current / object.health_max;
                detail = detail.child(meter(hp, health_tone(hp)));
            }
            if show_queue {
                let pending = object.production_queue.len();
                let progress = object.production_queue[0].progress_ratio.clamp(0., 1.);
                let cards = production_runs(&object.production_queue)
                    .take(MAX_BUILD_QUEUE_BUTTONS)
                    .map(|run| {
                        let item = &object.production_queue[run.start];
                        (
                            QueueSlot::read(
                                engine.host_direct_visual_world_epoch,
                                object,
                                run.end - 1,
                            ),
                            item.is_upgrade,
                            engine.hud_template_label(&item.template_name),
                            engine.production_cameo(item),
                            run,
                        )
                    })
                    .collect::<Vec<_>>();
                let (mut cols, mut cell_w, mut cell_h) = queue_cell(
                    detail_width - 2. * padding - 2.,
                    queue_space(height, padding, font, compact_queue),
                    cards.len(),
                );
                if side.is_some() {
                    cols = 5;
                    let rows = cards.len().div_ceil(cols);
                    let room = queue_space(height, padding, font, compact_queue) + 4.;
                    cell_w = ((detail_width - 2. * padding - 18.) / 5.).floor();
                    cell_h = ((room - 4. * (rows - 1) as f32) / rows as f32)
                        .floor()
                        .clamp(1., cell_w * 0.9);
                }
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
                let gap = if side.is_some() { 4. } else { 2. };
                let mut queue = div().flex().flex_col().gap(px(gap)).w_full().flex_none();
                let mut row = div().flex().gap(px(gap));
                let mut decode = true;
                let count = cards.len();
                for (index, (slot, upgrade, title, art, run)) in cards.into_iter().enumerate() {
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
                        if run.len() > 1 {
                            format!("{status} · {}–{} of {pending}", run.start + 1, run.end)
                        } else {
                            format!("{status} · {} of {pending}", run.start + 1)
                        },
                        if run.len() > 1 {
                            "Click to cancel one waiting order"
                        } else if upgrade {
                            "Click to cancel research"
                        } else {
                            "Click to cancel production"
                        },
                    );
                    let mut card = div()
                        .id(slot.button_id("cancel-production"))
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
                    if run.len() > 1 {
                        card = card.child(quantity_badge(run.len(), index == 0));
                    }
                    if tips {
                        card = card.tooltip(move |_, cx| cx.new(|_| hint.clone()).into());
                    }
                    row = row.child(card.on_click(cx.listener(move |view, _, _, cx| {
                        view.cancel_slot(&slot, true);
                        cx.notify();
                    })));
                    if (index + 1) % cols == 0 || index + 1 == count {
                        queue = queue.child(row);
                        row = div().flex().gap(px(gap));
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
                let cell_h = (height - 52.).min(detail_width) / if count > 6 { 2. } else { 1. };
                let cell_w = (detail_width - 2. * padding - 3.) / (count.min(6) as f32);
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
                        .h(px((height - 51.).min(detail_width * 0.8).max(1.)))
                        .object_fit(ObjectFit::Contain),
                );
            }
        } else if side.is_some() {
            return Some(strip.into_any_element());
        } else {
            detail = detail
                .child(
                    div()
                        .text_color(rgba(0xffce80ff))
                        .child(format!("Rank {}", frame.local_rank_level)),
                )
                .child(meter(
                    frame.local_rank_progress_percent() as f32 / 100.,
                    0xffce80ff,
                ));
        }
        Some(strip.child(detail).into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use game_client::gui::control_bar::ControlBar;

    #[test]
    fn nearby_only_adds_free_local_squadmates_inside_the_original_radius() {
        use crate::game_logic::{GameLogic, KindOf, ObjectId, Team, ThingTemplate};
        use crate::presentation_frame::PresentationFrame;
        let mut logic = GameLogic::new();
        let mut template = ThingTemplate::new("Scout");
        template.add_kind_of(KindOf::Vehicle);
        template.add_kind_of(KindOf::Selectable);
        template.set_health(80.);
        logic.templates.insert("Scout".into(), template);
        let id = logic
            .create_object("Scout", Team::USA, glam::Vec3::ZERO)
            .unwrap();
        let mut frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
        let mut anchor = frame.objects.iter().find(|o| o.id == id).unwrap().clone();
        anchor.is_mobile = true;
        anchor.has_weapon = true;
        anchor.selectable = true;
        anchor.owner_player_id = Some(0);
        frame.objects = (10..=19)
            .map(|n| {
                let mut o = anchor.clone();
                o.id = ObjectId(n);
                o.position.x += 120.;
                match n {
                    10 => o.selected = true,
                    11 => o.position.x += 1.,
                    12 => o.owner_player_id = Some(1),
                    13 => o.contained_by = Some(id),
                    14 => o.kind_of.push(KindOf::Aircraft),
                    15 => o.kind_of.push(KindOf::Worker),
                    16 => o.drawable_hidden = true,
                    17 => o.health_current = 0.,
                    _ => {}
                }
                o
            })
            .collect();
        let mut ids = Vec::new();
        visit_nearby(
            &frame,
            &anchor,
            |id| id == ObjectId(18),
            |_, id| ids.push(id),
        );
        assert_eq!(ids, [ObjectId(19)]);
    }

    #[test]
    fn group_suggestion_never_replaces_a_group_or_duplicates_the_selection() {
        assert_eq!(suggested_slot(0, false), Some(1));
        assert_eq!(suggested_slot(0b1010, false), Some(2));
        assert_eq!(suggested_slot(1022, false), Some(0));
        assert_eq!(suggested_slot(1023, false), None);
        assert_eq!(suggested_slot(2, true), None);
    }

    #[test]
    fn side_power_keeps_supply_and_demand_comparable() {
        assert_eq!(power_levels(0, 0), (0., 0.));
        for (supply, demand) in [(5, 0), (0, 5), (12, 7), (7, 12), (31, 31)] {
            let (fill, mark) = power_levels(supply, demand);
            assert_eq!(fill.total_cmp(&mark), supply.cmp(&demand));
            assert!(fill < 1. && mark < 1.);
        }
    }

    #[test]
    fn health_displays_one_number_at_full_strength() {
        assert_eq!(health_label(250., 250.), "250");
        assert_eq!(health_label(119.4, 250.), "120 / 250");
        assert_eq!(health_label(-1., 250.), "0 / 250");
    }

    #[test]
    fn production_runs_preserve_each_batch_and_cancel_from_its_tail() {
        let dozer = PresentationProductionItem {
            runtime_entry_identity: 0,
            template_name: "Dozer".into(),
            progress: 0.,
            total_time: 10.,
            cost_supplies: 1000,
            is_upgrade: false,
            progress_ratio: 0.,
        };
        let mut queue = vec![dozer; 11];
        for (i, order) in queue.iter_mut().enumerate() {
            order.runtime_entry_identity = i as u64 + 1;
        }
        queue[0].progress_ratio = 0.6;
        queue[5].template_name = "Scout".into();
        assert_eq!(
            production_runs(&queue).collect::<Vec<_>>(),
            [0..5, 5..6, 6..11]
        );
        let first = production_runs(&queue).next().unwrap();
        assert_eq!(queue.remove(first.end - 1).runtime_entry_identity, 5);
        assert_eq!(queue[0].progress_ratio, 0.6);
        queue[4].template_name = "Dozer".into();
        queue[4].is_upgrade = true;
        assert_eq!(production_runs(&queue).count(), 3);
        queue.remove(4);
        assert_eq!(production_runs(&queue).collect::<Vec<_>>(), [0..9]);
        assert_eq!(production_runs(&[]).count(), 0);
    }

    #[test]
    fn queue_cameos_fit_at_every_length_from_small_window_to_4k() {
        for width in [640., 800., 820., 960., 1120., 1440., 1920., 3840.] {
            for low in [false, true] {
                let padding = if width < 820. || low { 5. } else { 8. };
                let height = if low {
                    (width * 0.09_f32).clamp(84., 112.).round()
                } else {
                    ControlBar::native_grid_height(width)
                };
                let font = (width / 76.).clamp(11., if low { 13. } else { 15. });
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
