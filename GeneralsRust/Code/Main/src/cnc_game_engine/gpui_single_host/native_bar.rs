//! The match HUD reads the same frozen selection and economy as the command
//! bridge. Layout and pointer ownership are entirely local to the GPUI view.
use super::native_commands::{HudTip, production_sweep, quantity_badge};
use super::native_economy::{QueueSlot, active_producer};
use super::*;
use crate::presentation_frame::PresentationProductionItem;
use game_client::gui::control_bar::{ControlBarStage, MAX_BUILD_QUEUE_BUTTONS};
use gpui::{FontWeight, ObjectFit, img, relative};

fn grid_has_progress(engine: &CnCGameEngine, template: &str, upgrade: bool) -> bool {
    use game_client::gui::control_bar::NativeCommandSlot;
    engine.control_bar.native_commands().any(|cmd| {
        matches!(cmd.slot, NativeCommandSlot::Grid(_))
            && if upgrade {
                cmd.button.upgrade == template
            } else {
                cmd.button.object.eq_ignore_ascii_case(template)
            }
    })
}

pub(super) fn selected_site(
    engine: &CnCGameEngine,
) -> Option<&crate::presentation_frame::RenderableObject> {
    let frame = engine.last_presentation_frame.as_ref()?;
    let [builder] = frame.selected.as_slice() else {
        return None;
    };
    let worker = engine.presentation_ro(*builder)?;
    let site = engine.presentation_ro(worker.dozer_build_target?)?;
    (frame.local_is_alive
        && frame.is_owned_by_local(worker)
        && frame.is_owned_by_local(site)
        && !engine.presentation_or_boot_in_replay_game()
        && site.under_construction
        && !site.destroyed
        && !site.sold)
        .then_some(site)
}

pub(super) struct CancelledSite {
    epoch: u64,
    builder: crate::game_logic::ObjectId,
    target: crate::game_logic::ObjectId,
    template: String,
    progress: f32,
    requested: Instant,
    removed: Option<Instant>,
}

impl CancelledSite {
    // Start the rewind only after the simulation removes this particular site.
    fn rewind(&mut self, engine: &CnCGameEngine) -> Option<f32> {
        let frame = engine.last_presentation_frame.as_ref()?;
        if engine.host_direct_visual_world_epoch != self.epoch
            || frame.selected.as_slice() != [self.builder]
            || self.requested.elapsed() > Duration::from_secs(2)
            || engine
                .presentation_ro(self.builder)?
                .dozer_build_target
                .is_some()
            || engine
                .presentation_ro(self.target)
                .is_some_and(|s| !s.destroyed && !s.sold)
        {
            return None;
        }
        let t = self
            .removed
            .get_or_insert_with(Instant::now)
            .elapsed()
            .as_secs_f32()
            / 0.38;
        (t < 1.).then_some(t)
    }
}

struct SelectionEntry {
    kind: String,
    label: String,
    key: Option<String>,
    owned: bool,
    members: Vec<(crate::game_logic::ObjectId, Option<f32>)>,
}

impl SelectionEntry {
    fn average_health(&self) -> Option<f32> {
        let mut health = self.members.iter().filter_map(|(_, hp)| *hp);
        let first = health.next()?;
        let (total, count) = health.fold((first, 1), |(sum, n), hp| (sum + hp, n + 1));
        Some(total / count as f32)
    }
}

struct SelectionLayout {
    cols: usize,
    capacity: usize,
    row_h: f32,
    header: f32,
    list: bool,
}

fn selection_layout(
    width: f32,
    height: f32,
    font: f32,
    entries: usize,
    single_type: bool,
) -> SelectionLayout {
    let list = !single_type && entries <= 3 && height >= entries as f32 * (font + 13.);
    if list {
        return SelectionLayout {
            cols: 1,
            capacity: entries,
            row_h: (height / entries as f32).min(font * 3.6),
            header: 0.,
            list,
        };
    }
    let header = font + 9.;
    let cols = ((width / (font * 2.95)).floor() as usize)
        .clamp(3, 6)
        .min(entries);
    let rows = if height - header >= 2. * (font + 16.) {
        2
    } else {
        1
    };
    let used_rows = entries.div_ceil(cols).min(rows);
    let row_h = ((height - header) / used_rows as f32)
        .min(width / cols as f32 * 0.88)
        .min(font * 4.4);
    SelectionLayout {
        cols,
        capacity: rows * cols,
        row_h,
        header,
        list,
    }
}

#[test]
fn selection_trays_fit_small_and_wide_displays() {
    for (w, h, font) in [
        (132., 68., 11.),
        (164., 94., 11.),
        (268., 148., 15.),
        (428., 238., 20.),
    ] {
        for n in 1..=128 {
            for single in [true, false] {
                let layout = selection_layout(w, h, font, n, single);
                let rows = n.min(layout.capacity).div_ceil(layout.cols);
                assert!(layout.row_h * rows as f32 + layout.header <= h + 0.01);
                assert!(layout.row_h >= 24.);
                assert!(n <= layout.capacity || layout.header > 0.);
            }
        }
    }
}

struct GroupStatus {
    count: usize,
    selected: bool,
    mean: f32,
    critical: usize,
    weakest: Option<(f32, glam::Vec3)>,
}

fn group_status(
    frame: &crate::presentation_frame::PresentationFrame,
    ids: &[crate::game_logic::ObjectId],
) -> Option<GroupStatus> {
    let mut status = GroupStatus {
        count: 0,
        selected: true,
        mean: 0.,
        critical: 0,
        weakest: None,
    };
    for id in ids {
        let Ok(i) = frame.objects.binary_search_by_key(&id.0, |o| o.id.0) else {
            continue;
        };
        let unit = &frame.objects[i];
        if unit.destroyed
            || unit.sold
            || unit.health_current <= 0.
            || !frame.is_owned_by_local(unit)
        {
            continue;
        }
        let fraction = (unit.health_current / unit.health_max.max(1.)).clamp(0., 1.);
        status.count += 1;
        status.mean += fraction;
        status.selected &= unit.selected;
        status.critical += usize::from(fraction < 0.25);
        // Garrisoned members still count, but their hidden positions are not
        // meaningful camera destinations. Keep the first member on ties.
        if unit.contained_by.is_none()
            && !unit.drawable_hidden
            && unit.position.is_finite()
            && status.weakest.is_none_or(|(low, _)| fraction < low)
        {
            status.weakest = Some((fraction, unit.position));
        }
    }
    if status.count == 0 {
        return None;
    }
    status.mean /= status.count as f32;
    status.selected &= status.count == frame.selected.len();
    Some(status)
}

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
        .bg(rgba(0x1a252cff))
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
                screen_h
                    - engine.control_bar.native_panel_height(width)
                    - super::native_dock::RAIL_H,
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
        // Styled like the HUD tooltips: an alarm-red header band over dark
        // glass, the radar preview framed in the body and the victim's
        // health on the same segmented LED bar as the unit card.
        let mut alert = div()
            .id("hud-damage-alert")
            .absolute()
            .occlude()
            .flex()
            .cursor_pointer()
            .rounded(px(2.))
            .overflow_hidden()
            .border_1()
            .border_color(rgba(0xd4553aff))
            .shadow_lg()
            .opacity(opacity)
            .hover(|s| s.border_color(rgba(0xffb08aff)));
        alert = if let Some(map) = preview {
            let victim = engine.presentation_ro(target);
            let name = victim
                .map(|o| engine.hud_template_label(&o.template_name))
                .unwrap_or_else(|| "Last position".to_string());
            let hp = victim.map_or(0., |o| {
                (o.health_current / o.health_max.max(1.)).clamp(0., 1.)
            });
            let tone = health_tone(hp);
            const SEGMENTS: usize = 16;
            alert
                .left(px(left + (x - 80.).clamp(8., usable - 168.)))
                .top(px((y - 60.).clamp(8., height - 128.)))
                .w(px(160.))
                .flex_col()
                .bg(rgba(0x061017f7))
                .child(
                    div()
                        .w_full()
                        .h(px(22.))
                        .px(px(8.))
                        .flex()
                        .items_center()
                        .justify_between()
                        .bg(gpui::linear_gradient(
                            180.,
                            gpui::linear_color_stop(rgba(0x9a2a16ff), 0.),
                            gpui::linear_color_stop(rgba(0x4e1009ff), 1.),
                        ))
                        .text_size(px(11.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgba(0xffe6dcff))
                        .child("UNDER ATTACK")
                        .child(div().text_size(px(15.)).line_height(px(16.)).child(glyph)),
                )
                .child(
                    div().p(px(4.)).pb(px(0.)).child(
                        div()
                            .overflow_hidden()
                            .border_1()
                            .border_color(rgba(0x000000ff))
                            .child(map),
                    ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(6.))
                        .px(px(6.))
                        .pt(px(4.))
                        .text_size(px(11.))
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgba(0xe8f4faff))
                                .child(name),
                        )
                        .child(
                            div()
                                .flex_none()
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgba(tone))
                                .child(format!("{:.0}%", hp * 100.)),
                        ),
                )
                .child(
                    div()
                        .m(px(6.))
                        .mt(px(3.))
                        .h(px(7.))
                        .flex()
                        .gap(px(1.))
                        .p(px(1.))
                        .bg(rgba(0x03080bff))
                        .border_1()
                        .border_color(rgba(0x000000ff))
                        .children((0..SEGMENTS).map(|i| {
                            let lit = (i as f32 + 0.5) / SEGMENTS as f32 <= hp;
                            div()
                                .flex_1()
                                .h_full()
                                .bg(rgba(if lit { tone } else { 0x10231aff }))
                        })),
                )
        } else {
            alert
                .left(px(left + x - 15.))
                .top(px(y - 15.))
                .size(px(30.))
                .items_center()
                .justify_center()
                .bg(gpui::linear_gradient(
                    180.,
                    gpui::linear_color_stop(rgba(0x9a2a16f7), 0.),
                    gpui::linear_color_stop(rgba(0x4e1009f7), 1.),
                ))
                .text_size(px(20.))
                .line_height(px(22.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgba(0xffe6dcff))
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
        let console = super::native_side::Console::for_team(frame.local_team());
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
        let dock =
            super::native_dock::Dock::new(width, height).with_card(!frame.selected.is_empty());
        let backing = side
            .is_none()
            .then(|| self.dock.backing(dock, frame.local_team(), window));
        let mut strip = div()
            .absolute()
            .bottom_0()
            .left(px(side.map_or(0., |s| s.x)))
            .w(px(side.map_or(width, |s| s.width)))
            .h(px(side.map_or(height + super::native_dock::RAIL_H, |s| {
                s.screen_h
            })))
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
                d.child(self.housing.backing(s, window)).child(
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
                    furthest =
                        furthest.max(object.production_queue[0].progress_ratio.clamp(0., 1.));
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
                        .top(px(super::native_dock::RAIL_H + gy + pad))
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
                        .when(self.economy.open, |d| d.bg(rgba(0x3fb9d628)))
                })
                .when(side.is_some(), |d| {
                    d.border_color(rgba(0x365169ff))
                        .bg(rgba(if self.economy.open {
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
                        .when(!self.economy.open, |d| {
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
                        .top(px(super::native_dock::RAIL_H + y + 3.))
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
            let n = column.len().max(1);
            let keys = div()
                .absolute()
                .left(px(utility[0]))
                .top(px(super::native_dock::RAIL_H + utility[1]))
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
                .top(px(super::native_dock::RAIL_H + ny))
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
                .top(px(super::native_dock::RAIL_H + ry + 3.))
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
        if !replay
            && !self.economy.open
            && let Some(player) = engine.game_logic.get_player(engine.current_player_id)
        {
            // On the bottom dock the groups sit in the command tab, left of
            // the money readout, and the selection actions to its right, on
            // the same line as the slots baked into the tab.
            let bottom = side.is_none();
            let tab_x = dock.tabs()[0][0];
            let [cash_x, band_y, cash_w, band_h] = dock.cash_slot();
            let rank_x = dock.rank_slot()[0];
            let lane = |d: gpui::Div, x0: f32, x1: f32| {
                d.absolute()
                    .left(px(x0))
                    .top(px(super::native_dock::RAIL_H + band_y))
                    .w(px((x1 - x0).max(0.)))
                    .h(px(band_h))
                    .overflow_hidden()
                    .flex()
                    .items_center()
                    .gap(px(4.))
            };
            let mut groups = if bottom {
                lane(div(), tab_x + 16., cash_x - 10.)
            } else {
                div()
                    .absolute()
                    .left(px(
                        side.map_or(0., |s| if s.left { s.width + 8. } else { 8. - s.x })
                    ))
                    .bottom(px(8.))
                    .flex()
                    .gap_1()
            };
            let mut extras = if bottom {
                lane(div(), cash_x + cash_w + 10., rank_x - 10.).justify_end()
            } else {
                div().flex().gap_1()
            };
            let mut extra_count = 0;
            let mut occupied = 0u16;
            let mut exact_match = false;
            for slot in (1..=9).chain([0]) {
                let Some(ids) = player.hotkey_squad(slot) else {
                    continue;
                };
                let Some(status) = group_status(frame, ids) else {
                    continue;
                };
                occupied |= 1 << slot;
                let selected = status.selected;
                let count = status.count;
                exact_match |= selected;
                let health = status.mean;
                let critical = modern && status.critical > 0;
                let warning = if critical {
                    format!(" · {} below 25%", status.critical)
                } else {
                    String::new()
                };
                let can_focus =
                    modern && engine.modern_camera_enabled() && status.weakest.is_some();
                let epoch = engine.host_direct_visual_world_epoch;
                let hint = HudTip::new(
                    format!("Group {slot}"),
                    format!(
                        "Strength ×{count} · {:.0}% average health{warning}\nCtrl+{slot} replaces · Shift+{slot} adds to selection{}",
                        health * 100.,
                        if modern {
                            format!("\nCtrl+Shift+{slot} adds units to the group")
                        } else {
                            String::new()
                        }
                    ),
                    if can_focus {
                        "Right-click to view the weakest visible member"
                    } else {
                        "Double-tap the number to center"
                    },
                );
                let cell_width = (width * 0.052 - 4.).clamp(30., 58.);
                let number = div()
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgba(if critical {
                        health_tone(0.)
                    } else {
                        0xffce80ff
                    }))
                    .child(if critical {
                        format!("{slot}!")
                    } else {
                        slot.to_string()
                    });
                let mut cell = div()
                    .id(("hud-group", slot as usize))
                    .cursor_pointer()
                    .occlude()
                    .flex();
                if bottom {
                    // A glass key cut into the tab, styled like the slots:
                    // gold when the group is the selection, cyan on hover.
                    cell = cell
                        .relative()
                        .flex_none()
                        .h_full()
                        .min_w(px(38.))
                        .px(px(7.))
                        .items_center()
                        .justify_center()
                        .gap(px(4.))
                        .rounded(px(2.))
                        .border_1()
                        .border_color(rgba(if selected { 0xffcf4aff } else { 0x000000e0 }))
                        .bg(gpui::linear_gradient(
                            180.,
                            gpui::linear_color_stop(
                                rgba(if selected { 0x3b2f0cff } else { 0x10262fff }),
                                0.,
                            ),
                            gpui::linear_color_stop(rgba(0x050e14ff), 1.),
                        ))
                        .hover(|d| d.border_color(rgba(0x8fe3ffff)))
                        .child(number.text_size(px(13.)))
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(rgba(0xb8d4e0ff))
                                .child(format!("×{count}")),
                        );
                } else {
                    cell = cell
                        .flex_col()
                        .w(px(cell_width))
                        .overflow_hidden()
                        .rounded(px(3.))
                        .shadow_md()
                        .border_1()
                        .border_color(rgba(if selected { console.light } else { console.rim }))
                        .bg(if selected {
                            steel(console.reflection, console.key)
                        } else {
                            steel(console.key, console.recess)
                        })
                        .hover(move |d| d.bg(rgba(console.reflection)))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .px(px(if compact { 2. } else { 5. }))
                                .h(px(22.))
                                .text_size(px((cell_width * 0.31).clamp(10., 14.)))
                                .child(number)
                                .child(
                                    div()
                                        .text_size(px((cell_width * 0.27).clamp(9., 13.)))
                                        .child(format!("×{count}")),
                                ),
                        );
                }
                if modern && bottom {
                    // Health as a hairline along the key's lower edge.
                    cell = cell.child(
                        div()
                            .absolute()
                            .left(px(3.))
                            .right(px(3.))
                            .bottom(px(2.))
                            .h(px(2.))
                            .bg(rgba(0x0b1a22ff))
                            .child(
                                div()
                                    .h_full()
                                    .w(relative(health.clamp(0., 1.)))
                                    .bg(rgba(health_tone(health))),
                            ),
                    );
                } else if modern {
                    cell = cell.child(meter(health, health_tone(health)));
                    if can_focus {
                        cell = cell.on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |view, _, _, cx| {
                                cx.stop_propagation();
                                if let Some(e) = view.engine.as_mut()
                                    && e.host_direct_visual_world_epoch == epoch
                                    && e.native_bar_visible()
                                    && e.host_effective_input_enabled()
                                    && e.modern_production_enabled()
                                    && let Some(player) =
                                        e.game_logic.get_player(e.current_player_id)
                                    && let Some(ids) = player.hotkey_squad(slot)
                                    && let Some(frame) = e.last_presentation_frame.as_ref()
                                    && let Some((_, pos)) =
                                        group_status(frame, ids).and_then(|s| s.weakest)
                                {
                                    e.modern_focus_group(pos);
                                    cx.notify();
                                }
                            }),
                        );
                    }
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
                    let base = div()
                        .id(id)
                        .cursor_pointer()
                        .occlude()
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .font_weight(FontWeight::SEMIBOLD);
                    if bottom {
                        base.h_full()
                            .px(px(8.))
                            .rounded(px(2.))
                            .border_1()
                            .border_color(rgba(0x000000e0))
                            .bg(gpui::linear_gradient(
                                180.,
                                gpui::linear_color_stop(rgba(0x10262fff), 0.),
                                gpui::linear_color_stop(rgba(0x050e14ff), 1.),
                            ))
                            .hover(|d| d.border_color(rgba(0x8fe3ffff)))
                            .text_size(px(11.))
                            .text_color(rgba(0x9fdcf0ff))
                    } else {
                        base.h(px(26.))
                            .px(px(8.))
                            .rounded(px(3.))
                            .border_1()
                            .border_color(rgba(console.rim))
                            .bg(steel(console.reflection, console.recess))
                            .shadow_md()
                            .hover(move |d| {
                                d.bg(steel(console.reflection, console.key))
                                    .border_color(rgba(console.light))
                            })
                            .text_size(px(12.))
                            .text_color(rgba(console.light))
                    }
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
                    extra_count += 1;
                    extras = extras.child(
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
                    extra_count += 1;
                    extras = extras.child(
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
            if extra_count > 0 && !bottom {
                groups = groups.child(extras);
                strip = strip.child(groups);
            } else {
                strip = strip.child(groups);
                if extra_count > 0 {
                    strip = strip.child(extras);
                }
            }
        }
        // On the bottom dock the bay sits in the right-hand housing well.
        let well = dock.detail();
        let detail_width = side.map_or(well[2], |_| detail_width);
        let height = side.map_or(well[3], |_| height);
        // In the bottom dock the card sits inside its well behind a thin
        // dark bezel, so the portrait never runs into the frame.
        let bezel = side.map_or(4., |_| 0.);
        let mut detail = div()
            .absolute()
            .bottom(px(side.map_or(dock.margin() + bezel, |_| 0.)))
            .right(px(side.map_or(width - well[0] - well[2] + bezel, |_| 0.)))
            .w(px(detail_width - 2. * bezel))
            .h(px(height - 2. * bezel))
            .when(side.is_none(), |d| {
                d.rounded(px(3.)).border_1().border_color(rgba(0x000000c0))
            })
            .when(side.is_some(), |d| {
                d.right_0()
                    .w(px(detail_width + 12.))
                    .occlude()
                    .border_1()
                    .bg(steel(console.recess, console.panel))
            })
            .border_color(rgba(console.rim))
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
            if frame.selected.len() > 1 {
                // A selection belongs to the whole roster. A busy first
                // producer must not replace its peers with a private queue.
                let mut roster = Vec::<SelectionEntry>::new();
                for &id in &frame.selected {
                    let Some(unit) = engine.presentation_ro(id) else {
                        continue;
                    };
                    if unit.destroyed || unit.sold || unit.masked || unit.unselectable {
                        continue;
                    }
                    let owned = frame.is_owned_by_local(unit);
                    let key = frame.selected_portraits.get(&id).and_then(Option::as_deref);
                    // Do not reveal a concealed identity in a mixed selection.
                    let kind = if owned || !unit.disguised {
                        unit.template_name.as_str()
                    } else {
                        unit.disguise_as_template.as_deref().unwrap_or("")
                    };
                    let ratio = (unit.health_max > 0.)
                        .then(|| (unit.health_current / unit.health_max).clamp(0., 1.));
                    if let Some(group) = roster
                        .iter_mut()
                        .find(|g| g.kind == kind && g.owned == owned)
                    {
                        group.members.push((id, ratio));
                    } else {
                        let label = if !kind.is_empty() && (owned || key.is_some()) {
                            engine.hud_template_label(kind)
                        } else if unit.is_structure {
                            "Structure".into()
                        } else {
                            "Unit".into()
                        };
                        roster.push(SelectionEntry {
                            kind: kind.to_owned(),
                            label,
                            key: key.map(str::to_owned),
                            owned,
                            members: vec![(id, ratio)],
                        });
                    }
                }
                if roster.is_empty() {
                    return Some(strip.into_any_element());
                }
                let single_type = roster.len() == 1;
                let entries = if single_type {
                    roster[0].members.len()
                } else {
                    roster.len()
                };
                let page_index = engine.gpui_menu.as_ref().map_or(0, |h| h.portrait_page);
                let inner_w =
                    detail_width + if side.is_some() { 12. } else { 0. } - padding * 2. - 2.;
                let layout = selection_layout(
                    inner_w,
                    height - 2. * padding - 2.,
                    font,
                    entries,
                    single_type,
                );
                let pages = entries.div_ceil(layout.capacity);
                let page = page_index % pages;
                let offset = page * layout.capacity;
                let shown = (entries - offset).min(layout.capacity);
                let body_height = layout.row_h * shown.div_ceil(layout.cols) as f32 + layout.header;
                detail = detail.gap_0().justify_center().when(side.is_some(), |d| {
                    d.h(px(body_height + 2. * padding + 2.))
                        .border_color(rgba(0x537185ff))
                });
                if layout.header > 0. {
                    let label = if single_type {
                        roster[0].label.clone()
                    } else {
                        "Selection".into()
                    };
                    let total = roster.iter().map(|g| g.members.len()).sum::<usize>();
                    let mut heading = div()
                        .flex_none()
                        .h(px(layout.header))
                        .flex()
                        .items_center()
                        .gap(px(5.))
                        .px(px(2.))
                        .text_size(px(font))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(
                            div()
                                .flex_none()
                                .rounded_sm()
                                .px(px(4.))
                                .bg(rgba(0xffd080ff))
                                .text_color(rgba(0x081a27ff))
                                .font_weight(FontWeight::BOLD)
                                .child(total.to_string()),
                        )
                        .child(div().min_w_0().flex_1().truncate().child(label));
                    if pages > 1 {
                        heading = heading.child(
                            div()
                                .id("hud-next-portraits")
                                .flex_none()
                                .cursor_pointer()
                                .px_1()
                                .text_color(rgba(0xa5ccdeff))
                                .hover(|d| d.text_color(rgba(0xffd080ff)))
                                .child(format!("{}/{} ›", page + 1, pages))
                                .on_click(cx.listener(move |view, _, window, cx| {
                                    if let Some(h) =
                                        view.engine.as_mut().and_then(|e| e.gpui_menu.as_mut())
                                    {
                                        h.portrait_page = if window.modifiers().shift {
                                            (page + pages - 1) % pages
                                        } else {
                                            (page + 1) % pages
                                        };
                                        cx.notify();
                                    }
                                })),
                        );
                    }
                    detail = detail.child(heading);
                }
                let mut row = div().flex().flex_none().w_full().justify_center();
                let mut decode = true;
                for index in offset..offset + shown {
                    let group = &roster[if single_type { 0 } else { index }];
                    let (id, hp) = if single_type {
                        group.members[index]
                    } else {
                        (group.members[0].0, group.average_health())
                    };
                    let count = if single_type { 1 } else { group.members.len() };
                    let w = inner_w / layout.cols as f32;
                    let h = layout.row_h;
                    let picture_w = if layout.list {
                        (h * 1.18).min(w * 0.31)
                    } else {
                        w - 4.
                    };
                    let mut picture = div()
                        .relative()
                        .flex_none()
                        .w(px(picture_w))
                        .h(px(h - 5.))
                        .overflow_hidden()
                        .rounded_sm()
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(rgba(0x0d161bff));
                    if let Some(art) = group
                        .key
                        .as_deref()
                        .and_then(|key| engine.promotion_artwork(key, &mut decode))
                    {
                        picture = picture.child(img(art).size_full().object_fit(ObjectFit::Cover));
                    } else {
                        picture = picture.child(compact_label(&group.label));
                    }
                    if count > 1 && !layout.list {
                        picture = picture.child(quantity_badge(count, true));
                    }
                    let mut card = div()
                        .id(("hud-portrait", id.0 as usize))
                        .relative()
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .w(px(w))
                        .h(px(h))
                        .p(px(2.))
                        .rounded_sm()
                        .child(picture);
                    if layout.list {
                        let mut text = div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(4.))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(5.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .when(count > 1, |d| {
                                        d.child(
                                            div()
                                                .text_color(rgba(0xffd080ff))
                                                .child(count.to_string()),
                                        )
                                    })
                                    .child(
                                        div()
                                            .min_w_0()
                                            .flex_1()
                                            .truncate()
                                            .child(group.label.clone()),
                                    ),
                            );
                        if let Some(ratio) = hp {
                            text = text.child(meter(ratio, health_tone(ratio)).h(px(3.)));
                        }
                        card = card.child(text);
                    } else if let Some(ratio) = hp {
                        card = card.child(
                            div()
                                .absolute()
                                .bottom(px(1.))
                                .left(px(2.))
                                .w(px(w - 4.))
                                .child(meter(ratio, health_tone(ratio)).h(px(3.))),
                        );
                    }
                    let interactive = group.owned && !replay;
                    if tips {
                        let hint = HudTip::new(
                            group.label.clone(),
                            hp.map(|r| format!("Health · {:.0}%", 100. * r))
                                .unwrap_or_default(),
                            if !interactive {
                                ""
                            } else if single_type {
                                "Click to isolate · Shift to remove"
                            } else {
                                "Click to select type · Shift to remove type"
                            },
                        );
                        card = card.tooltip(move |_, cx| cx.new(|_| hint.clone()).into());
                    }
                    if interactive {
                        card = card
                            .cursor_pointer()
                            .hover(move |d| d.bg(rgba(console.key)))
                            .on_click(cx.listener(move |view, _, window, cx| {
                                if let Some(e) = view.engine.as_mut() {
                                    let mods = window.modifiers();
                                    e.select_hud_portrait(
                                        id,
                                        !single_type || mods.control,
                                        mods.shift,
                                    );
                                    cx.notify();
                                }
                            }));
                    }
                    row = row.child(card);
                    if (index - offset + 1) % layout.cols == 0 || index + 1 == offset + shown {
                        detail = detail.child(row);
                        row = div().flex().flex_none().w_full().justify_center();
                    }
                }
                return Some(strip.child(detail).into_any_element());
            }
            let name = engine.hud_template_label(&object.template_name);
            let show_queue =
                frame.is_owned_by_local(object) && !replay && !object.production_queue.is_empty();
            let site = side.and_then(|_| selected_site(engine));
            let rewind = self
                .cancelled_site
                .as_mut()
                .and_then(|last| last.rewind(engine));
            if rewind.is_none()
                && !self.cancelled_site.as_ref().is_some_and(|last| {
                    site.is_some_and(|s| s.id == last.target)
                        && last.requested.elapsed() < Duration::from_secs(2)
                })
            {
                self.cancelled_site = None;
            }
            if side.is_some()
                && let Some((target, template, progress)) = site
                    .map(|s| (s.id, s.template_name.as_str(), s.construction_percent))
                    .or_else(|| {
                        let last = self.cancelled_site.as_ref()?;
                        Some((
                            last.target,
                            last.template.as_str(),
                            last.progress * (1. - rewind?).powi(3),
                        ))
                    })
            {
                let epoch = engine.host_direct_visual_world_epoch;
                let builder = object.id;
                let label = engine.hud_template_label(template);
                let template = template.to_owned();
                let sweep_here = rewind.is_some() || !grid_has_progress(engine, &template, false);
                let image = engine
                    .game_logic
                    .planned_cameo(&template)
                    .and_then(|key| engine.promotion_artwork(&key, &mut true));
                let mut cancel = div()
                    .id("cancel-builder-site")
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .px(px(7.))
                    .h(px(font + 15.))
                    .rounded_sm()
                    .bg(rgba(0x263d4cff))
                    .text_color(rgba(0xf5eae5ff))
                    .child("Cancel");
                if engine.host_effective_input_enabled() && rewind.is_none() {
                    cancel = cancel
                        .cursor_pointer()
                        .hover(|d| d.bg(rgba(0x8f3934ff)))
                        .active(|d| d.bg(rgba(0xc04d40ff)))
                        .on_click(cx.listener(move |view, _, _, cx| {
                            if let Some(e) = view.engine.as_mut()
                                && e.host_direct_visual_world_epoch == epoch
                            {
                                e.cancel_builder_site(builder, target);
                                view.cancelled_site = Some(CancelledSite {
                                    epoch,
                                    builder,
                                    target,
                                    template: template.clone(),
                                    progress,
                                    requested: Instant::now(),
                                    removed: None,
                                });
                                cx.notify();
                            }
                        }));
                    if tips {
                        let hint = HudTip::new(
                            format!("Cancel {label}"),
                            name,
                            "Stop construction at this site",
                        );
                        cancel = cancel.tooltip(move |_, cx| cx.new(|_| hint.clone()).into());
                    }
                } else {
                    cancel = cancel.opacity(0.5);
                }
                let art_h = (height - 2. * padding - font - 12.).floor();
                let art_w = (art_h * 1.22).min(detail_width * 0.46).round();
                let mut art = div()
                    .relative()
                    .overflow_hidden()
                    .rounded_sm()
                    .border_1()
                    .border_color(rgba(if rewind.is_some() {
                        0xf18d74ff
                    } else {
                        0xffce78ff
                    }))
                    .w(px(art_w))
                    .h(px(art_h))
                    .flex_none()
                    .bg(rgba(0x385264ff))
                    .when_some(image, |d, art| {
                        d.child(img(art).size_full().object_fit(ObjectFit::Cover))
                    })
                    .when(sweep_here, |d| d.child(production_sweep(progress)));
                if let Some(t) = rewind {
                    window.request_animation_frame();
                    art = art.opacity(1. - t * t);
                }
                detail = detail
                    .justify_between()
                    .child(
                        div()
                            .w_full()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(label),
                    )
                    .child(
                        div().flex().items_center().gap(px(7.)).child(art).child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(4.))
                                .items_center()
                                .when(rewind.is_none(), |d| {
                                    d.child(
                                        div()
                                            .text_color(rgba(0xffd080ff))
                                            .text_size(px(font + 2.))
                                            .font_weight(FontWeight::BOLD)
                                            .child(format!(
                                                "{}%",
                                                (progress * 100.).round() as u32
                                            )),
                                    )
                                    .child(cancel)
                                })
                                .when_some(rewind, |d, t| {
                                    d.child(
                                        div()
                                            .opacity(1. - t.powi(4))
                                            .text_color(rgba(0xffb59eff))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child("Cancelled"),
                                    )
                                }),
                        ),
                    );
                return Some(strip.child(detail).into_any_element());
            }
            // A single unit gets a full-bleed portrait card in both docks.
            if !show_queue && frame.selected.len() == 1 {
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
                let ratio = if max_hp > 0. {
                    (hp / max_hp).clamp(0., 1.)
                } else {
                    0.
                };
                if side.is_none() {
                    // Bottom dock, Red Alert 3 style: a readout socket on
                    // the left, a framed portrait on the right with a
                    // segmented LED health bar under it. The tab above the
                    // card carries the name.
                    let inner_w = detail_width - 2. * bezel - 12.;
                    let info_w = (inner_w * 0.28).clamp(52., 76.).round();
                    let tone = health_tone(ratio);
                    const SEGMENTS: usize = 18;
                    let bar = div()
                        .flex_none()
                        .h(px(9.))
                        .w_full()
                        .flex()
                        .gap(px(1.))
                        .p(px(1.))
                        .bg(rgba(0x03080bff))
                        .border_1()
                        .border_color(rgba(0x000000ff))
                        .children((0..SEGMENTS).map(|i| {
                            let lit = (i as f32 + 0.5) / SEGMENTS as f32 <= ratio;
                            div()
                                .flex_1()
                                .h_full()
                                .bg(rgba(if lit { tone } else { 0x10231aff }))
                        }));
                    let picture = div()
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .overflow_hidden()
                        .border_1()
                        .border_color(rgba(0x5f8fa8ff))
                        .bg(rgba(0x02070bff))
                        .when_some(image, |d, art| {
                            d.child(
                                img(art)
                                    .absolute()
                                    .inset_0()
                                    .size_full()
                                    .object_fit(ObjectFit::Cover),
                            )
                        });
                    let socket = div()
                        .flex_none()
                        .w(px(info_w))
                        .h_full()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap(px(3.))
                        .px(px(3.))
                        .border_1()
                        .border_color(rgba(0x000000e0))
                        .bg(gpui::linear_gradient(
                            180.,
                            gpui::linear_color_stop(rgba(0x10262fff), 0.),
                            gpui::linear_color_stop(rgba(0x050e14ff), 1.),
                        ))
                        .when(max_hp > 0., |d| {
                            d.child(
                                div()
                                    .text_size(px(16.))
                                    .line_height(px(18.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgba(tone))
                                    .child(format!("{:.0}%", ratio * 100.)),
                            )
                            .child(
                                div()
                                    .text_size(px(10.))
                                    .line_height(px(12.))
                                    .text_color(rgba(0x8fb3c4ff))
                                    .child(health_label(hp, max_hp)),
                            )
                        })
                        .when_some(condition, |d, status| {
                            d.child(
                                div()
                                    .mt(px(4.))
                                    .text_size(px(10.))
                                    .line_height(px(12.))
                                    .text_center()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgba(0xffda8bff))
                                    .child(status),
                            )
                        });
                    detail = detail
                        .p(px(6.))
                        .flex_row()
                        .justify_start()
                        .gap(px(6.))
                        .bg(rgba(0x03090dff))
                        .child(socket)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .h_full()
                                .flex()
                                .flex_col()
                                .gap(px(4.))
                                .child(picture)
                                .when(max_hp > 0., |d| d.child(bar)),
                        );
                    return Some(strip.child(detail).into_any_element());
                }
                // Use the whole selection bay for the authored portrait.
                // A bottom scrim keeps the caption readable over bright artwork.
                let caption_h = (font + 13.).round();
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
                    // The bottom dock names the unit on its tab: keep the
                    // card to the portrait and a health line.
                    .when(side.is_some(), |d| {
                        d.child(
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
                    })
                    .when_some(condition.filter(|_| side.is_some()), |d, status| {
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
                    .when(side.is_some(), |d| d.child(caption))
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
            if side.is_none() || !show_queue {
                detail = detail.child(title);
            }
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
                let single_run = side.is_some() && cards.len() == 1;
                if side.is_some() {
                    let inner = detail_width + 10. - 2. * padding;
                    let room = height - 2. * padding - font - 12.;
                    cols = if cards.len() > 5 {
                        cards.len().div_ceil(2)
                    } else {
                        cards.len()
                    };
                    let rows = cards.len().div_ceil(cols);
                    cell_h = ((room - 4. * (rows - 1) as f32) / rows as f32)
                        .floor()
                        .max(1.);
                    cell_w = ((inner - 4. * (cols - 1) as f32) / cols as f32)
                        .min(cell_h * 1.25)
                        .min(inner * 0.5 - 2.)
                        .floor();
                    cell_h = cell_h.min(cell_w * 0.9);
                    detail = detail.justify_between();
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
                if single_run {
                    detail = detail.child(
                        div()
                            .w_full()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(cards[0].2.clone()),
                    );
                } else if side.is_some() || !compact_queue {
                    detail = detail.child(heading);
                }
                if side.is_none() {
                    detail = detail.child(meter(progress, 0xffca73ff));
                } else if object.health_max > 0. && object.health_current < object.health_max {
                    let hp = object.health_current / object.health_max;
                    detail = detail.child(
                        div()
                            .absolute()
                            .bottom_0()
                            .left_0()
                            .w_full()
                            .child(meter(hp, health_tone(hp)).h(px(2.))),
                    );
                }
                let gap = if side.is_some() { 4. } else { 2. };
                let mut queue = div().flex().flex_col().gap(px(gap)).w_full().flex_none();
                let mut row = div().flex().gap(px(gap));
                let mut decode = true;
                let active = &object.production_queue[0];
                let sweep_here = side.is_some()
                    && !grid_has_progress(engine, &active.template_name, active.is_upgrade);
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
                        .border_color(rgba(if index == 0 { 0xffcc75ff } else { console.rim }))
                        .bg(rgba(console.key))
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
                    if single_run && pending > 1 {
                        card = card.child(
                            div()
                                .absolute()
                                .bottom_0()
                                .left_0()
                                .w_full()
                                .text_center()
                                .text_size(px(font.min(cell_w / 6.5)))
                                .bg(rgba(0x051320de))
                                .text_color(rgba(0xe1f2ffff))
                                .child(format!("{} waiting", pending - 1)),
                        );
                    }
                    if index == 0 && sweep_here {
                        card = card.child(production_sweep(progress));
                    }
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
                    if run.len() > 1 && !single_run {
                        card = card.child(quantity_badge(run.len(), index == 0));
                    }
                    if tips {
                        card = card.tooltip(move |_, cx| cx.new(|_| hint.clone()).into());
                    }
                    if engine.modern_production_enabled() {
                        let tail = slot.clone();
                        let count = run.len();
                        card = card.on_mouse_down(
                            gpui::MouseButton::Right,
                            cx.listener(move |view, event: &gpui::MouseDownEvent, _, cx| {
                                view.cancel_group(
                                    &tail,
                                    if event.modifiers.shift { count } else { 1 },
                                );
                                cx.stop_propagation();
                                cx.notify();
                            }),
                        );
                    }
                    let cancel_one = slot.clone();
                    row = row.child(card.on_click(cx.listener(move |view, _, _, cx| {
                        view.cancel_slot(&slot, true);
                        cx.notify();
                    })));
                    if single_run {
                        row = row.items_center().child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .items_center()
                                .gap(px(4.))
                                .child(
                                    div()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(rgba(0xffd18aff))
                                        .text_size(px(font + 2.))
                                        .child(format!("{:.0}%", progress * 100.)),
                                )
                                .child(
                                    div()
                                        .id("cancel-current-batch")
                                        .cursor_pointer()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .px(px(6.))
                                        .h(px(font + 15.))
                                        .rounded_sm()
                                        .bg(rgba(0x263d4cff))
                                        .hover(|d| d.bg(rgba(0x8f3934ff)))
                                        .active(|d| d.bg(rgba(0xc04d40ff)))
                                        .child(if pending > 1 { "Cancel one" } else { "Cancel" })
                                        .on_click(cx.listener(move |view, _, _, cx| {
                                            view.cancel_slot(&cancel_one, true);
                                            cx.notify();
                                        })),
                                ),
                        );
                    }
                    if (index + 1) % cols == 0 || index + 1 == count {
                        queue = queue.child(row);
                        row = div().flex().gap(px(gap));
                    }
                }
                detail = detail.child(queue);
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
        } else {
            // Nothing selected: the card stays dark glass.
            return Some(strip.into_any_element());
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
    fn group_health_distinguishes_critical_members_and_tracks_live_focus() {
        use crate::game_logic::{GameLogic, ObjectId, Team, ThingTemplate};
        use crate::presentation_frame::PresentationFrame;
        let mut logic = GameLogic::new();
        let mut template = ThingTemplate::new("Scout");
        template.set_health(100.);
        logic.templates.insert("Scout".into(), template);
        let id = logic
            .create_object("Scout", Team::USA, glam::Vec3::ZERO)
            .unwrap();
        let mut frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
        let anchor = frame.objects.iter().find(|o| o.id == id).unwrap().clone();
        let ids = [10, 11, 12, 13, 14, 15, 16].map(ObjectId);
        frame.objects = ids[..6]
            .iter()
            .map(|&id| {
                let mut o = anchor.clone();
                o.id = id;
                o.owner_player_id = Some(if id.0 == 13 { 1 } else { 0 });
                o.position.x = id.0 as f32;
                o.health_max = 100.;
                o.health_current = match id.0 {
                    10 => 100.,
                    11 => 20.,
                    _ => 5.,
                };
                o.destroyed = id.0 == 14;
                o.sold = id.0 == 15;
                o.drawable_hidden = id.0 == 12;
                o
            })
            .collect();
        let status = group_status(&frame, &ids).unwrap();
        assert_eq!((status.count, status.critical), (3, 2));
        assert!((status.mean - 1.25 / 3.).abs() < 0.001);
        assert_eq!(status.weakest.unwrap().1.x, 11.);
        frame.objects[1].health_current = 0.;
        assert_eq!(
            group_status(&frame, &ids).unwrap().weakest.unwrap().1.x,
            10.
        );
        assert!(group_status(&frame, &ids[3..]).is_none());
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
