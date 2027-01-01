//! The match HUD reads the same frozen selection and economy as the command
//! bridge. Layout and pointer ownership are entirely local to the GPUI view.
mod chrome;
mod card;
mod damage;
mod groups;
mod production;
mod selection;
pub(super) use production::{CancelledSite, selected_site};
use super::*;
use game_client::gui::control_bar::ControlBarStage;
use gpui::relative;

struct BarLayout {
    width: f32,
    height: f32,
    compact: bool,
    low: bool,
    font: f32,
    tips: bool,
    replay: bool,
    modern: bool,
    side: Option<super::native_side::SideHud>,
    console: super::native_side::Console,
    dock: super::native_dock::Dock,
}

struct DetailLayout {
    width: f32,
    height: f32,
    bezel: f32,
    font: f32,
    padding: f32,
    tips: bool,
    replay: bool,
    side: Option<super::native_side::SideHud>,
    console: super::native_side::Console,
}

enum SelectionKind {
    Multi,
    Single {
        id: crate::game_logic::ObjectId,
        name: String,
        portrait: Option<String>,
        show_queue: bool,
    },
}

fn steel(top: u32, bottom: u32) -> gpui::Background {
    gpui::linear_gradient(
        180.,
        gpui::linear_color_stop(rgba(top), 0.),
        gpui::linear_color_stop(rgba(bottom), 1.),
    )
}

impl CnCGameEngine {
    pub(super) fn hud_template_label(&self, name: &str) -> String {
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return readable_template(name);
        };
        let upgrade = frame.hud.hud_definitions.upgrades.find_upgrade(name);
        let value = frame.hud.hud_templates.get(name)
            .map(|t| t.label.as_str())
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
        #[cfg(not(target_arch = "wasm32"))]
        if self.rewind.showing() {
            return false;
        }
        self.control.control_bar.native_hud()
            && self.transition.current_state == super::super::GameState::InGame
            && !self.last_presentation_frame.as_ref().map_or_else(
                || self.game_logic.cinematic_letterbox(), |frame| frame.captions.cinematic_letterbox,
            )
            && self.control.control_bar.get_control_bar_stage() != ControlBarStage::Hidden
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

/// Small text that fits a cell without a picture, wrapped at the words.
fn plain_name(label: &str, width: f32) -> gpui::Div {
    let longest = label.split_whitespace().map(|word| word.chars().count()).max().unwrap_or(1).max(4);
    div()
        .w_full()
        .px(px(2.))
        .text_center()
        .text_size(px(((width - 4.) / (0.62 * longest as f32)).clamp(8., 12.)))
        .line_height(relative(1.1))
        .child(label.to_string())
}

pub(super) fn formatted_supplies(value: u64) -> String {
    let digits = value.to_string();
    let mut output = String::from("$");
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            output.push(',');
        }
        output.push(digit);
    }
    output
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
            || engine.control.control_bar.native_panel_height(width),
            |s| s.detail_h - 12.,
        );
        let detail_width = side.map_or(width * 0.235, |s| s.width - 12.);
        let compact = side.map_or(width < 820., |s| s.width < 285.);
        let low = engine.control.control_bar.get_control_bar_stage() == ControlBarStage::Low;
        let font = side.map_or_else(
            || (width / 76.).clamp(11., if low { 13. } else { 15. }),
            |s| (s.width / 18.).clamp(11., 20.),
        );
        let padding = if compact || low { 5. } else { 8. };
        let tips = !engine.receiving_tooltips_disabled();
        let replay = engine.presentation_or_boot_in_replay_game();
        let modern = !replay && frame.local.is_alive && engine.modern_production_enabled();
        let rate = if modern {
            self.economy.observe(
                engine.render.host_direct_visual_world_epoch,
                frame.local.player_id,
                frame.frame.0,
                frame.local.earned,
            )
        } else {
            self.economy = Default::default();
            None
        };
        if engine.control.game_client.diplomacy().is_active()
            || engine.control.control_bar.get_science_state().is_visible
        {
            self.economy.open = false;
        }
        let economy_open = self.economy.open;
        let dock =
            super::native_dock::Dock::new(width, height).showing(
                !frame.selected.is_empty(),
                !replay && super::native_commands::has_orders(engine),
                frame.local.groups.iter().any(|ids| !ids.is_empty()),
            );
        let layout = BarLayout {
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
        };
        let mut strip = chrome::render_bar_chrome(
            engine,
            frame,
            &layout,
            &mut self.dock,
            &mut self.housing,
            rate,
            economy_open,
            window,
            cx,
        );
        if !replay && !economy_open {
            strip = groups::render_control_groups(engine, frame, &layout, strip, cx);
        }
        // On the bottom dock the bay sits in the right-hand housing well.
        let well = dock.detail();
        let detail_width = side.map_or(well[2], |_| detail_width);
        let height = side.map_or(well[3], |_| height);
        // In the bottom dock the card sits inside its well behind a thin
        // dark bezel, so the portrait never runs into the frame.
        let bezel = side.map_or(4., |_| 0.);
        let detail = div()
            .absolute()
            .bottom(px(side.map_or(dock.margin() + bezel, |_| 0.)))
            .right(px(side.map_or(width - well[0] - well[2] + bezel, |_| 0.)))
            .w(px(detail_width - 2. * bezel))
            .h(px(height - 2. * bezel))
            .when(side.is_none(), |d| {
                d.rounded(px(6.))
            })
            .when(side.is_some(), |d| {
                d.right_0()
                    .w(px(detail_width + 12.))
                    .occlude()
                    .border_1()
                    .bg(steel(console.recess, console.panel))
            })
            .when(side.is_some(), |d| d.border_color(rgba(console.rim)))
            .p(px(padding))
            .flex()
            .flex_col()
            .line_height(px(font + 3.))
            .justify_center()
            .gap(px(3.))
            .overflow_hidden();
        let detail_layout = DetailLayout {
            width: detail_width,
            height,
            bezel,
            font,
            padding,
            tips,
            replay,
            side,
            console,
        };
        let selection = frame.selected.first().and_then(|id| {
            let object = engine.presentation_ro(*id)?;
            if frame.selected.len() > 1 {
                return Some(SelectionKind::Multi);
            }
            let portrait = frame.commands.selected_portraits.get(id).cloned().flatten();
            Some(SelectionKind::Single {
                id: object.id,
                name: engine.hud_template_label(&object.template_name),
                portrait,
                show_queue: frame.is_owned_by_local(object)
                    && !replay
                    && !object.production.queue.is_empty(),
            })
        });
        let Some(selection) = selection else {
            // Nothing selected: the card stays dark glass.
            return Some(strip.into_any_element());
        };
        let detail = match selection {
            SelectionKind::Multi => {
                let Some(detail) =
                    selection::render_multi_selection(engine, &detail_layout, detail, cx)
                else {
                    return Some(strip.into_any_element());
                };
                detail
            }
            SelectionKind::Single {
                id,
                name,
                portrait,
                show_queue,
            } => {
                let site = production::prepare_builder_site(engine, &mut self.cancelled_site);
                match site {
                    Some(site) if side.is_none() => card::site(engine, &detail_layout, detail, id, site, window, cx),
                    Some(site) => production::render_builder_site(
                        engine, &detail_layout, detail, id, name, site, window, cx,
                    ),
                    None if side.is_none() && show_queue => card::production(engine, &detail_layout, detail, id, cx),
                    None if side.is_none() => card::unit(engine, &detail_layout, detail, id, portrait),
                    None if show_queue => production::render_production_queue(
                        engine, &detail_layout, detail, id, name, portrait, show_queue, cx,
                    ),
                    None => selection::render_single_unit(engine, &detail_layout, detail, id, name, portrait),
                }
            }
        };
        Some(strip.child(detail).into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn health_displays_one_number_at_full_strength() {
        assert_eq!(health_label(250., 250.), "250");
        assert_eq!(health_label(119.4, 250.), "120 / 250");
        assert_eq!(health_label(-1., 250.), "0 / 250");
    }

    #[test]
    fn hud_labels_and_prices_stay_readable_without_art() {
        assert_eq!(readable_template("CommandCenter"), "Command Center");
        assert_eq!(formatted_supplies(0), "$0");
        assert_eq!(formatted_supplies(900), "$900");
        assert_eq!(formatted_supplies(12000), "$12,000");
        assert_eq!(formatted_supplies(1234567), "$1,234,567");
    }
}
