//! Paint live WND controls without replacing their hit targets or command callbacks.
use super::{CnCGameEngine, GameState, GameWindow, WindowStatus, WindowWidget};
use game_client::gui::gadgets::button::ClockMode;
use game_client::gui::{control_bar::CommandButton, game_window::WindowState};
use gpui_kit::{Div, FontWeight, ObjectFit, Window, div, img, prelude::*, px, rgb, rgba};
use gpui_kit::{RenderImage, relative};
use std::{collections::HashMap, sync::Arc};

mod button;
pub(super) mod damage;
mod economy;
mod native_briefing;
mod observer_stats;
mod panels;
mod placement;
mod power;
mod rank;
mod scheme_image;
mod selection_grid;
mod squads;
#[cfg(test)]
pub(super) use panels::check_retail_panel;

type Artwork = Arc<RenderImage>;

/// Reuse the last decoded atlas across adjacent cameos. Only the small cropped
/// images survive page changes, and the render path never writes temporary PNGs.
#[derive(Default)]
pub(super) struct HudArt {
    world_epoch: u64,
    page: Option<(String, image::DynamicImage)>,
    images: HashMap<String, Option<Artwork>>,
    pending_image: Option<String>,
}

pub(super) fn gpui_image(image: image::DynamicImage) -> Artwork {
    let mut bgra = image.into_rgba8();
    let (pixels, _) = bgra.as_chunks_mut::<4>();
    for pixel in pixels {
        let [r, g, b, a] = *pixel;
        *pixel = [b, g, r, a];
    }
    Arc::new(RenderImage::new([image::Frame::new(bgra)]))
}

// ui.wgsl::fs_disabled reduces the artwork alpha, including transparent
// parts of the cameo. A wash over the entire button also dims its background.
pub(super) fn image_opacity(alpha: f32, grayscale: bool) -> f32 {
    if grayscale { alpha * 0.5 } else { alpha }
}

impl HudArt {
    /// A retained paint can request one atlas for the next host-owned update.
    /// An exhausted host budget simply leaves the next control for another draw.
    fn take_decode(&mut self, name: &str, budget: Option<&mut bool>) -> bool {
        if let Some(available) = budget {
            return std::mem::take(available);
        }
        self.pending_image.get_or_insert_with(|| name.to_owned());
        false
    }

    fn resolve(
        &mut self,
        name: &str,
        client: &game_client::core::GameClient,
        can_decode: Option<&mut bool>,
        decode: impl FnOnce(&str) -> Option<image::DynamicImage>,
    ) -> Option<Artwork> {
        if let Some(hit) = self.images.get(name) {
            return hit.clone();
        }
        let source = client.receiving_ui_image(name)?;
        let page = if let Some(loaded) = source.get_image_data() {
            loaded
        } else {
            let filename = source.get_filename();
            if self.page.as_ref().is_none_or(|(file, _)| file != filename) {
                if !self.take_decode(name, can_decode) {
                    return None;
                }
                let Some(page) = decode(filename) else {
                    self.images.insert(name.to_owned(), None);
                    return None;
                };
                self.page = Some((filename.to_owned(), page));
            }
            &self.page.as_ref()?.1
        };
        let image = super::crop_menu_artwork(source, page).map(|mut image| {
            let top = (source.get_uv().min.y * page.height() as f32).round() as u32;
            super::surface::flatten_command_well(source.get_filename(), top, &mut image);
            gpui_image(image)
        });
        self.images.insert(name.to_owned(), image.clone());
        image
    }
}

#[derive(Default, PartialEq)]
pub(crate) struct Hud {
    native_frame: Option<(u32, bool)>,
    native_briefing: Option<native_briefing::NativeBriefing>,
    pub(crate) delegated: Vec<i32>,
    size: (i32, i32),
    panels: Vec<panels::Panel>,
    pub(super) outcome: Option<panels::Banner>,
    icons: Vec<Icon>,
    scheme_images: Vec<scheme_image::SchemeImage>,
    production: Option<(Rect, u8, i32)>,
    delivery: Option<DeliveryProgress>,
    power_sample: Option<game_client::gui::window_draw_context::ReceivingPowerObservation>,
    power_meter: Option<power::Meter>,
    rank_progress: Option<i32>,
    rank_meter: Option<rank::Meter>,
    selection_grid: Option<selection_grid::SelectionGrid>,
    squads: squads::Squads,
    cash: Option<(Rect, String, i32)>,
    economy: economy::Economy,
    text_scale: f32,
    pointer_radius: f32,
    damage: Option<damage::Marker>,
    placement: Option<placement::PlacementHint>,
    tactical_view: Option<crate::presentation_frame::camera::viewport::TacticalViewport>,
    /// Share of the window's height under the docked panels, which lie over
    /// the battlefield rather than beside it.
    panel_share: f32,
    grid_keys: bool,
    idle_button: Option<(Rect, i32)>,
    status: Vec<(Rect, String, i32)>,
    tip: Option<Tip>,
    observers: Vec<ObserverLabel>,
    observer_stats: Vec<observer_stats::Label>,
    roster: Option<MatchRoster>,
    briefing: Option<MissionBriefing>,
}

// Measure in display pixels after WND scaling. Keep the button on its
// authored hit target and trim the frame to equalize all three insets.
fn communicator_frame(bounds: &Rect, close: &Rect, sx: f32, sy: f32) -> (f32, f32) {
    let inset = ((bounds.1 + bounds.3 - close.1 - close.3) as f32 * sy).max(0.);
    let width = (close.0 + close.2 - bounds.0) as f32 * sx + inset;
    (width, close.3 as f32 * sy + 2. * inset)
}

fn communicator_close(bounds: &Rect, state: WindowState, sx: f32, sy: f32, font: f32) -> Div {
    let fill = if state.contains(WindowState::SELECTED) {
        0xd39b45
    } else if state.contains(WindowState::HILITED) {
        0xffdc93
    } else {
        0xf3bf69
    };
    bounds.layer(sx, sy).flex().items_center().justify_center()
        .bg(rgb(fill)).text_color(rgb(0x091829)).font_weight(FontWeight::BOLD)
        .text_size(px(font)).child("CLOSE")
}

// Keep the translated WND entries intact. A single entry may have a heading
// and several lines of orders, even when the WND row is only one line high.
#[derive(PartialEq)]
struct MissionBriefing {
    id: i32,
    bounds: Rect,
    close: Rect,
    close_state: WindowState,
    entries: Vec<String>,
    title: String,
    emblem: Option<Artwork>,
}

impl MissionBriefing {
    fn read(root: &GameWindow) -> Option<Self> {
        if root.is_hidden() || root.get_status().contains(WindowStatus::SEE_THRU) {
            return None;
        }
        let body = root.find_child_window("Diplomacy.wnd:SoloParent")?;
        let close = root.find_child_window("Diplomacy.wnd:ButtonHide")?;
        let close = close.borrow();
        if body.borrow().is_hidden() || close.is_hidden() || !close.is_enabled() {
            return None;
        }
        let list = body.borrow().find_child_window("Diplomacy.wnd:ListboxSolo")?;
        let list = list.borrow();
        if list.is_hidden() { return None; }
        let WindowWidget::ListBox(widget) = list.widget()? else { return None };
        let entries = widget.items().iter().map(|item| item.text.trim())
            .filter(|text| !text.is_empty()).map(str::to_owned).collect();
        Some(Self {
            id: root.get_id(),
            bounds: Rect::from_window(root),
            close: Rect::from_window(&close),
            close_state: close.instance_data().state,
            entries,
            title: String::new(),
            emblem: None,
        })
    }

    // WND supplies translated captions, without a separate objective flag.
    // Numbered headings also work for translations without the English word.
    fn is_order(entry: &str) -> bool {
        let Some((heading, _)) = entry.split_once('\n') else { return false };
        let heading = heading.trim_end();
        heading.to_ascii_uppercase().contains("OBJECTIVE")
            || (heading.ends_with([':', '：']) && heading.chars().any(char::is_numeric))
    }

    // Retail scripts append completion notices to the same translated list.
    // Match only explicit, numbered notices to the preceding order. A later
    // reuse of that number and every unnumbered order remain independent.
    fn sections(entries: &[String]) -> (Vec<&str>, Vec<&str>) {
        let mut orders = Vec::new();
        let mut reports = Vec::new();
        let mut completed = Vec::new();
        for entry in entries.iter().rev().map(String::as_str) {
            let (heading, body) = entry.split_once('\n').unwrap_or((entry, ""));
            let number = heading.split_once('#').and_then(|(_, tail)| {
                let digits = tail.trim_start().split(|c: char| !c.is_ascii_digit()).next()?;
                digits.parse::<u32>().ok()
            });
            let notice = heading.to_ascii_uppercase().contains("OBJECTIVE")
                && (body.trim().eq_ignore_ascii_case("accomplished")
                    || heading.split_whitespace().last().is_some_and(|word| {
                        word.trim_end_matches(':').eq_ignore_ascii_case("accomplished")
                    }));
            if notice {
                completed.extend(number);
            } else if Self::is_order(entry)
                && !number.is_some_and(|n| completed.contains(&n))
            {
                orders.push(entry);
                continue;
            }
            reports.push(entry);
        }
        (orders, reports)
    }

    fn paint(&self, layer: Div, sx: f32, sy: f32) -> Div {
        use gpui_kit::{component::scroll::ScrollableElement, linear_color_stop, linear_gradient};
        let height = self.bounds.3 as f32 * sy;
        let (width, footer) = communicator_frame(&self.bounds, &self.close, sx, sy);
        let unit = (width / 950.).min(height / 528.).clamp(0.78, 1.25);
        let pad = px(30. * unit);
        let label = |text: String| div().text_size(px(13. * unit)).line_height(px(19. * unit))
            .font_weight(FontWeight::BOLD).text_color(rgb(0xf6c67e)).child(text);
        let (mut orders, mut reports) = Self::sections(&self.entries);
        let has_orders = !orders.is_empty();
        if orders.is_empty() && !reports.is_empty() {
            orders.push(reports.remove(0));
        }
        let split = width >= 670. && !reports.is_empty();
        let heading = div().flex().items_center().gap(px(18. * unit)).px(pad).py(px(17. * unit))
            .flex_shrink_0().border_b_1().border_color(rgb(0x354b60))
            .bg(linear_gradient(90., linear_color_stop(rgb(0x1c354e), 0.),
                linear_color_stop(rgb(0x0c1b2c), 1.)))
            .when_some(self.emblem.clone(), |d, image| d.child(img(image)
                .size(px(66. * unit)).flex_shrink_0().object_fit(ObjectFit::Contain)))
            .child(div().flex_1().min_w_0().flex().flex_col().gap(px(3. * unit))
                .child(label("MISSION BRIEFING".into()))
                .when(!self.title.is_empty(), |d| d.child(div().truncate()
                    .text_size(px(28. * unit)).line_height(px(35. * unit))
                    .font_weight(FontWeight::SEMIBOLD).child(self.title.clone()))));
        let focus = div().flex().flex_col().gap(px(25. * unit)).p(pad)
            .when(orders.is_empty(), |d| d.text_color(rgb(0xb9cde0)).child("No mission updates yet."))
            .children(orders.into_iter().map(|entry| {
                let (heading, body) = entry.split_once('\n').unwrap_or(("", entry));
                div().flex().flex_col().flex_shrink_0().gap(px(10. * unit))
                    .when(!heading.is_empty(), |d| d.child(div().flex().items_center().gap_2()
                        .when(has_orders, |d| d.child(div().size(px(9. * unit)).flex_shrink_0()
                            .border_2().border_color(rgb(0xf6c67e))))
                        .child(label(heading.trim_end().trim_end_matches([':', '：']).to_owned()))))
                    .child(div().text_size(px(23. * unit)).line_height(px(32. * unit))
                        .font_weight(FontWeight::MEDIUM).child(body.lines().map(str::trim).collect::<Vec<_>>().join("\n")))
            }));
        let count = reports.len();
        let history = div().flex().flex_col().p(pad).gap(px(16. * unit))
            .child(div().text_size(px(13. * unit)).font_weight(FontWeight::BOLD)
                .text_color(rgb(0x99b8d6)).child("MISSION LOG"))
            .child(div().flex().flex_col().children(reports.into_iter().enumerate().map(|(index, entry)| {
                let (title, text) = entry.split_once('\n').unwrap_or((entry, ""));
                div().flex().flex_shrink_0().gap(px(14. * unit))
                    .child(div().relative().w(px(6.)).flex_shrink_0()
                        .when(index + 1 < count, |d| d.child(div().absolute().left(px(2.)).top(px(10. * unit))
                            .h_full().w(px(1.)).bg(rgb(0x395674))))
                        .child(div().mt(px(8. * unit)).size(px(5.)).bg(rgb(0x88acca))))
                    .child(div().flex_1().min_w_0().flex().flex_col().gap(px(2. * unit))
                        .pb(px(17. * unit)).text_size(px(15. * unit)).line_height(px(21. * unit))
                        .child(div().font_weight(FontWeight::SEMIBOLD).text_color(rgb(0xdde9f5)).child(title.to_owned()))
                        .when(!text.is_empty(), |d| d.child(div().text_color(rgb(0xa2b8cd)).child(text.trim().to_owned()))))
            })));
        let scroll = || div().flex().flex_col().flex_1().min_h(px(0.)).min_w_0().overflow_y_scrollbar();
        let body = div().flex().flex_1().min_h(px(0.));
        let orders = scroll().id("mission-orders").child(focus.flex_shrink_0());
        let body = if split {
            body.child(orders).child(div().flex().w(relative(0.45)).bg(rgba(0x091523aa))
                .border_l_1().border_color(rgb(0x283e54))
                .child(scroll().id("mission-log").child(history.flex_shrink_0())))
        } else {
            body.child(orders.when(count > 0, |d| d.child(history.flex_shrink_0())))
        };
        let panel = self.bounds.layer(sx, sy).w(px(width)).flex().flex_col().overflow_hidden()
            .bg(rgba(0x0c1d2ff5)).text_color(rgb(0xf3f7fc)).border_1().border_color(rgb(0x526f8a))
            .on_scroll_wheel(|_, _, cx| cx.stop_propagation())
            .child(heading).child(body)
            .child(div().h(px(footer)).flex_shrink_0().bg(rgb(0x0a1726))
                .border_t_1().border_color(rgb(0x30455a)));
        layer.child(panel).child(communicator_close(&self.close, self.close_state, sx, sy, 15. * unit))
    }
}

// Diplomacy.cpp owns the order and visibility of occupied slots. Interactive
// mute buttons retain their authored callbacks and paint paths.
#[derive(PartialEq)]
struct MatchRoster {
    id: i32,
    bounds: Rect,
    close: Rect,
    close_state: WindowState,
    headings: [String; 4],
    rows: Vec<RosterRow>,
}

#[derive(Default, PartialEq)]
struct RosterRow {
    emblem: Option<Artwork>,
    fields: [String; 4],
    status_color: u32,
    color: u32,
}

impl MatchRoster {
    fn read(root: &GameWindow) -> Option<Self> {
        if root.is_hidden() || root.get_status().contains(WindowStatus::SEE_THRU) {
            return None;
        }
        let body = root.find_child_window("Diplomacy.wnd:InGameParent")?;
        let body = body.borrow();
        let close = root.find_child_window("Diplomacy.wnd:ButtonHide")?;
        let close = close.borrow();
        if body.is_hidden() || close.is_hidden() || !close.is_enabled() {
            return None;
        }
        let mut headings = ["Player", "Army", "Team", "Status"].map(str::to_owned);
        let mut slots: [RosterRow; 8] = Default::default();
        for child in body.children() {
            let field = child.borrow();
            if field.is_hidden() {
                continue;
            }
            let Some(name) = field.get_name().strip_prefix("Diplomacy.wnd:") else { continue };
            if name.starts_with("ButtonMute") || name.starts_with("ButtonUnMute") {
                return None;
            }
            let Some(label) = name.strip_prefix("StaticText") else { continue };
            let text = field.get_text().trim();
            if text.is_empty() || text.starts_with("MISSING:") {
                continue;
            }
            for (column, key) in ["Player", "Side", "Team", "Status"].iter().enumerate() {
                let Some(suffix) = label.strip_prefix(*key) else { continue };
                if suffix == "Title" {
                    if column != 0 || !text.eq_ignore_ascii_case("Player Name") {
                        headings[column] = text.to_owned();
                    }
                } else if let Ok(index) = suffix.parse::<usize>()
                    && let Some(row) = slots.get_mut(index)
                {
                    row.fields[column] = text.to_owned();
                    if column == 0 {
                        row.color = field.get_enabled_text_color() & 0xffffff;
                    } else if column == 3 {
                        row.status_color = field.get_enabled_text_color() & 0xffffff;
                    }
                }
                break;
            }
        }
        let rows: Vec<_> = slots.into_iter().filter(|row| !row.fields[0].is_empty()).collect();
        if rows.is_empty() {
            return None;
        }
        Some(Self {
            id: root.get_id(),
            bounds: Rect::from_window(root),
            close: Rect::from_window(&close),
            close_state: close.instance_data().state,
            headings,
            rows,
        })
    }

    fn paint(&self, layer: Div, sx: f32, sy: f32) -> Div {
        use gpui_kit::{linear_color_stop, linear_gradient};
        let title = (self.close.1 - self.bounds.1) as f32 * 2. * sy + self.close.3 as f32 * sy;
        let row = (self.bounds.3 as f32 * sy - title - 2.) / self.rows.len() as f32;
        let unit = (row / 62.).min(self.bounds.2 as f32 * sx / 408.).clamp(0.7, 1.5);
        let pad = px(17. * unit);
        let panel = self.bounds.layer(sx, sy).flex().flex_col().overflow_hidden()
            .bg(rgba(0x071421f5)).border_1().border_color(rgb(0x40556a)).rounded_md()
            .child(div().h(px(title)).flex_shrink_0().flex().items_center().px(pad)
                .bg(linear_gradient(90., linear_color_stop(rgb(0x1b334b), 0.),
                    linear_color_stop(rgb(0x0d1c2c), 1.)))
                .text_size(px(16. * unit)).font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(0xffd18a)).child("Match roster"))
            .children(self.rows.iter().map(|player| {
                let [name, army, team, status] = &player.fields;
                let dot = match player.status_color {
                    0x00ff00 => 0x70d6a4,
                    0xff0000 | 0xc40000 => 0xf28b7c,
                    _ => 0xa5b9cd,
                };
                div().h(px(row)).flex_shrink_0().flex().items_center().px(pad)
                    .border_t_1().border_color(rgb(0x26394a)).gap(px(12. * unit))
                    .child(div().w(px(3.)).h(px(34. * unit)).rounded_sm()
                        .flex_shrink_0().bg(rgb(player.color)))
                    .child(div().size(px(36. * unit)).flex_shrink_0()
                        .when_some(player.emblem.clone(), |d, art| d.child(
                            img(art).size_full().object_fit(ObjectFit::Contain))))
                    .child(div().flex_1().min_w_0().flex().flex_col()
                        .child(div().truncate().text_size(px(15. * unit)).line_height(px(21. * unit))
                            .font_weight(FontWeight::SEMIBOLD).text_color(rgb(0xf0f5fa)).child(name.clone()))
                        .child(div().truncate().text_size(px(13. * unit)).line_height(px(18. * unit))
                            .text_color(rgb(0xa9bfd4)).child(army.clone())))
                    .child(div().flex().flex_col().items_end().max_w(relative(0.4))
                        .text_size(px(13. * unit)).line_height(px(19. * unit))
                        .child(div().flex().items_center().gap(px(7. * unit))
                            .text_color(rgb(0xe1ebf4)).child(div().size(px(6. * unit))
                                .flex_shrink_0().rounded_full().bg(rgb(dot)))
                            .child(div().truncate().child(status.clone())))
                        .when(!team.is_empty(), |d| d.child(div().truncate()
                            .text_color(rgb(0xa9bfd4)).child(team.clone()))))
            }));
        let active = self.close_state.intersects(WindowState::HILITED | WindowState::SELECTED);
        layer.child(panel).child(self.close.layer(sx, sy).flex().items_center().justify_center()
            .rounded_sm().text_size(px(22. * unit)).text_color(rgb(if active { 0xffffff } else { 0xb4cada }))
            .when(active, |d| d.bg(rgb(0x2b435a))).child("×"))
    }
}

// Keep WND input and GPUI paint in the same coordinates. Only the two live
// gadgets move. Restore their authored layout on dismissal or a HUD switch.
type RosterWindow = std::rc::Weak<std::cell::RefCell<GameWindow>>;

pub(super) struct RosterLayout {
    root: RosterWindow,
    close: RosterWindow,
    original: (Rect, Rect),
}

// GPUI already accounts for Retina backing scale. Grow labels more slowly
// than the original proportional artwork on large logical viewports.
fn hud_reading_scale(width: f32, height: f32) -> f32 {
    (width / 1280.).min(height / 800.).sqrt().clamp(1., 1.5)
}

// SlideTop owns the root position, including during reversal. Fit a full
// eight-player game at the same row height as a duel on this display.
fn roster_geometry(origin: (i32, i32), width: f32, height: f32, rows: usize, sx: f32, sy: f32) -> (Rect, Rect) {
    let unit = ((height - 32.) / (48. + 8. * 62.))
        .min((width - 32.) / 424.).clamp(0.6, hud_reading_scale(width, height));
    let x = |v: f32| (v * unit / sx).round() as i32;
    let y = |v: f32| (v * unit / sy).round() as i32;
    (Rect(origin.0, origin.1, x(424.), y(48. + rows as f32 * 62.)),
     Rect(x(424.) - x(8.) - x(32.), y(8.), x(32.), y(32.)))
}

impl RosterLayout {
    fn apply(&self, engine: &mut CnCGameEngine, geometry: &(Rect, Rect)) {
        let (Some(root), Some(close)) = (self.root.upgrade(), self.close.upgrade()) else { return };
        if let Err(err) = engine.with_receiving_menu_effects(|effects| {
            for (window, rect, reposition) in [(root, &geometry.0, false), (close, &geometry.1, true)] {
                let mut win = window.borrow_mut();
                if reposition {
                    let _ = win.set_position(rect.0, rect.1);
                }
                let _ = win.set_size(rect.2, rect.3, effects);
            }
        }) {
            log::warn!("Cannot update roster layout: {err}");
        }
    }
}

#[derive(PartialEq)]
struct ObserverLabel {
    id: i32,
    button: String,
    hovered: bool,
    bounds: Rect,
    name: String,
    team: String,
    color: u32,
}

fn observer_parts<'a>(label: &'a str, player: &'a str, unassigned: &str) -> (&'a str, &'a str) {
    // Preserve the original string when a localized format rearranges fields.
    if !player.is_empty() && let Some(team) = label.strip_prefix(player) {
        let team = team.trim();
        return (player, if team == unassigned { "" } else { team });
    }
    (label, "")
}

#[derive(Clone, Debug, PartialEq)]
struct Rect(i32, i32, i32, i32);
impl Rect {
    fn from_window(win: &GameWindow) -> Self {
        let (x, y) = win.get_screen_position();
        let (w, h) = win.get_size();
        Self(x, y, w, h)
    }
    fn layer(&self, sx: f32, sy: f32) -> Div {
        div()
            .absolute()
            .left(px(self.0 as f32 * sx))
            .top(px(self.1 as f32 * sy))
            .w(px(self.2 as f32 * sx))
            .h(px(self.3 as f32 * sy))
    }
}

/// ControlBarOCLTimer.cpp supplies a percentage, W3DProgressBar.cpp:43–148
/// paints two bordered rectangles in the current state bank (slots 0 and 4).
#[derive(PartialEq)]
struct DeliveryProgress {
    id: i32,
    bounds: Rect,
    filled: i32,
    track: (u32, u32),
    bar: (u32, u32),
}

impl DeliveryProgress {
    fn read(win: &GameWindow) -> Option<Self> {
        let Some(WindowWidget::ProgressBar(bar)) = win.widget() else {
            return None;
        };
        let data = win.instance_data();
        if win.get_status().intersects(WindowStatus::IMAGE | WindowStatus::SEE_THRU)
            || data.video_buffer.is_some()
            || !win.children().is_empty()
        {
            return None;
        }
        let bank = if !win.is_enabled() || data.state.contains(WindowState::DISABLED) {
            &data.disabled_draw_data
        } else if data.state.contains(WindowState::HILITED) {
            &data.hilite_draw_data
        } else {
            &data.enabled_draw_data
        };
        let colors = |index: usize| {
            let entry = &bank[index];
            (entry.color.rotate_left(8), entry.border_color.rotate_left(8))
        };
        let percent = win.get_user_data::<i32>().copied()
            .unwrap_or_else(|| bar.percentage().round() as i32)
            .clamp(0, 100);
        let bounds = Rect::from_window(win);
        Some(Self {
            id: win.get_id(),
            filled: (i64::from(bounds.2) * i64::from(percent) / 100) as i32,
            bounds,
            track: colors(0),
            bar: colors(4),
        })
    }

    fn paint(&self, layer: Div, sx: f32, sy: f32) -> Div {
        let rect = |width: i32, (fill, border): (u32, u32), raised: bool| {
            let Rect(x, y, _, h) = self.bounds;
            Rect(x, y, width, h).layer(sx, sy)
                .when(border & 255 != 0, |el| {
                    el.child(div().absolute().top_0().w_full().h(px(sy)).bg(rgba(border)))
                        .child(div().absolute().bottom_0().w_full().h(px(sy)).bg(rgba(border)))
                        .child(div().absolute().left_0().h_full().w(px(sx)).bg(rgba(border)))
                        .child(div().absolute().right_0().h_full().w(px(sx)).bg(rgba(border)))
                })
                .when(width > 2 && h > 2 && fill & 255 != 0, |el| {
                    el.child(Rect(1, 1, width - 2, h - 2).layer(sx, sy).bg(rgba(fill))
                        .when(raised && width > 3, |face| {
                            face.child(div().absolute().top_0().w_full().h(px(sy)).bg(rgb(0xffffff)))
                                .child(div().absolute().left_0().h_full().w(px(sx)).bg(rgb(0xc8c8c8)))
                        }))
                })
        };
        layer.child(rect(self.bounds.2, self.track, false))
            .when(self.filled > 1, |d| d.child(rect(self.filled, self.bar, true)))
    }
}

#[derive(PartialEq)]
struct Icon {
    id: i32,
    bounds: Rect,
    face: button::Face,
    grid_key: Option<char>,
    caption: Option<button::Caption>,
    offset: (i32, i32),
    grayscale: bool,
    dim: bool,
    overlay: Option<Artwork>,
    clock: Option<IconClock>,
    flash: Option<Artwork>,
    interaction: Option<Artwork>,
    border: Option<u32>,
    hot: bool,
    pressed: bool,
}

#[derive(Clone, Copy, PartialEq)]
struct IconClock {
    mode: ClockMode,
    percent: u8,
    color: u32,
}

impl IconClock {
    // W3DDisplay.cpp:2263,2427 sweeps a rectangle in eighths. The two
    // clocks use different integer cutoffs, including the asymmetric last
    // two corners of the remaining clock. Coordinates are relative to the
    // top left, starting at twelve o'clock and running clockwise.
    const RIM: [(f32, f32); 9] = [
        (0.5, 0.),
        (1., 0.),
        (1., 0.5),
        (1., 1.),
        (0.5, 1.),
        (0., 1.),
        (0., 0.5),
        (0., 0.),
        (0.5, 0.),
    ];

    fn edge(self) -> (usize, (f32, f32)) {
        let percent = self.percent.min(100);
        let quarter = (percent / 25).min(3);
        let progress = f32::from(percent - 25 * quarter);
        let (second, split) = match self.mode {
            ClockMode::Inverse => (progress >= if quarter == 3 { 12. } else { 13. }, 13.),
            _ => (progress >= 12., 12.),
        };
        let t = if second {
            let origin = if quarter == 2 && self.mode == ClockMode::Inverse {
                12.
            } else {
                split
            };
            (progress - origin) / (25. - split)
        } else {
            progress / split
        };
        let index = usize::from(quarter) * 2 + usize::from(second);
        let (x, y) = Self::RIM[index];
        let (next_x, next_y) = Self::RIM[index + 1];
        (index, (x + (next_x - x) * t, y + (next_y - y) * t))
    }

    fn layer(self) -> impl IntoElement {
        gpui_kit::canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                let inverse = self.mode == ClockMode::Inverse;
                if (inverse && self.percent >= 100) || (!inverse && self.percent == 0) {
                    return;
                }
                let position = |(x, y): (f32, f32)| {
                    gpui_kit::point(
                        bounds.origin.x + bounds.size.width * x,
                        bounds.origin.y + bounds.size.height * y,
                    )
                };
                let mut path = gpui_kit::PathBuilder::fill();
                let (edge, tip) = self.edge();
                path.move_to(position((0.5, 0.5)));
                if inverse {
                    path.line_to(position(tip));
                    for &p in &Self::RIM[edge + 1..] {
                        path.line_to(position(p));
                    }
                } else {
                    for &p in &Self::RIM[..=edge] {
                        path.line_to(position(p));
                    }
                    path.line_to(position(tip));
                }
                path.close();
                if let Ok(path) = path.build() {
                    window.paint_path(path, rgba(self.color));
                }
            },
        )
        .absolute()
        .inset_0()
        .size_full()
    }
}

#[derive(Default, PartialEq)]
struct Tip {
    id: i32,
    x: i32,
    width: i32,
    bottom_edge: i32,
    name: String,
    cost: String,
    body: String,
    notice: Option<String>,
}

impl CnCGameEngine {
    pub(in crate::cnc_game_engine) fn promotion_artwork(&mut self, name: &str, can_decode: &mut bool) -> Option<Artwork> {
        // The native controls can repaint independently of update_gpui_hud.
        // Serve resident art and retry a new atlas once its file owner returns.
        let world = self.game_logic.try_host();
        let can_decode = world.map(|_| can_decode);
        self.gpui_menu.as_mut()?.hud_art.resolve(name, &self.game_client, can_decode, |filename| {
            gamelogic::system::engine_stores::with_world_services(&world?.world_services, || {
                game_client::display::image::load_image_from_engine_filesystem(filename).ok()
            }).or_else(|| super::decode_menu_page(filename, &self.application_assets))
        })
    }

    pub(crate) fn restore_gpui_roster_layout(&mut self) {
        if let Some(layout) = self.gpui_menu.as_mut().and_then(|host| host.roster_layout.take()) {
            layout.apply(self, &layout.original);
        }
    }

    pub(crate) fn update_gpui_hud(&mut self, visible: bool, window: &mut Window) -> bool {
        let active = visible
            && matches!(self.current_state, GameState::InGame | GameState::Victory | GameState::Defeat)
            && self.gpui_menu.as_ref().is_some_and(|host| host.hud_enabled);
        if active && self.game_logic.is_simulating() {
            // Repaint the current overlay. Camera, power, and artwork
            // keep the published bindings until the next completed tick.
            return false;
        }
        let modern_production = active && self.modern_production_enabled();
        let rows = active && self.pending_structure_placement.is_some() && self.row_gesture_available();
        let grid_keys = modern_production && self.modern_setting("ModernKeys", 0) == 1;
        let text_scale = self.battlefield_text_scale();
        let reduced_motion = self.modern_setting("ModernMotion", 0) != 0;
        let pointer_radius = match self.modern_setting("ModernCursor", 0) {
            1 => 15.,
            2 => 24.,
            _ => 0.,
        };
        let power_sample = if active { self.receiving_power_observation() } else { None };
        let diplomacy = if active && self.control_bar.native_hud() && self.game_client.diplomacy().is_active() {
            self.receiving_diplomacy_world_facts().ok()
        } else {
            None
        };
        let Some(host) = self.gpui_menu.as_mut() else {
            return false;
        };
        // The backend switch is independent of temporary pause/menu visibility.
        // Opt in before the next script action can request an outcome window.
        let native = host.hud_enabled;
        if self.game_client.window_manager_owner_ref()
            .with_manager_ref(|manager| manager.host_draws_outcomes() != native)
        {
            self.game_client.with_window_event_effects(None, |effects| {
                effects.with_manager(|manager, effects| manager.set_host_draws_outcomes(native, effects));
            });
        }
        // A restored match can bind the same names to different atlas pages.
        if host.hud_art.world_epoch != self.host_direct_visual_world_epoch {
            host.hud_art.world_epoch = self.host_direct_visual_world_epoch;
            host.hud_art.page = None;
            host.hud_art.pending_image = None;
            host.surface.radar.hero_reticle = None;
            for art in host.hud_art.images.drain().filter_map(|(_, art)| art) {
                let _ = window.drop_image(art);
            }
        }
        // Keep two sets of buffers so unchanged frames need no new icon or ID arrays.
        let mut hud = std::mem::take(&mut host.hud_scratch);
        let mut roster_layout = host.roster_layout.take();
        let mut resize = None;
        let mut art_ready = false;
        if active {
            if self.control_bar.native_hud() {
                // The native grid and queue read the latest simulation snapshot
                // at paint time, independently of the compatibility draw list.
                hud.tactical_view = Some(self.game_logic.session_view.camera.viewport);
                let (width, height) = self.game_client.window_manager_owner_ref()
                    .with_manager_ref(|manager| manager.screen_size());
                hud.panel_share = if self.control_bar.native_side() { 0. } else { self.control_bar.native_panel_height(width as f32) / height.max(1) as f32 };
                hud.native_frame = self.last_presentation_frame.as_ref().map(|frame| {
                    (frame.frame.0, self.game_client.diplomacy().is_active())
                });
            }
            let mut can_decode = true;
            let client = &self.game_client;
            client
                .window_manager_owner_ref()
                .with_manager_ref(|manager| {
                    let pending_image = host.hud_art.pending_image.take();
                    let mut resolve = |name: &str| {
                        host.hud_art.resolve(name, client, Some(&mut can_decode), |filename| {
                            gamelogic::system::engine_stores::with_world_services(&self.game_logic.world_services, || {
                                game_client::display::image::load_image_from_engine_filesystem(filename).ok()
                            }).or_else(||super::decode_menu_page(filename,&self.application_assets))
                        })
                    };
                    if let Some(name) = pending_image {
                        art_ready = resolve(&name).is_some();
                    }
                    if let Some(facts) = diplomacy {
                        hud.native_briefing = Some(native_briefing::capture(
                            self.game_logic.host(), client, manager, facts, window, &mut resolve,
                        ));
                    }
                    if manager.modal_window().is_some() {
                        return;
                    }
                    hud.size = manager.screen_size();
                    if hud.size.0 <= 0 || hud.size.1 <= 0 {
                        return;
                    }
                    hud.power_sample = power_sample;
                    hud.grid_keys = grid_keys;
                    hud.text_scale = text_scale;
                    if !self.game_logic.cinematic_letterbox() {
                        hud.pointer_radius = pointer_radius;
                    }
                    // Use the same per-match sample as the promotions panel. The
                    // legacy callback consults the standalone player list.
                    hud.rank_progress = self.last_presentation_frame.as_ref().map(|frame| {
                        if frame.local_is_alive { frame.local_rank_progress_percent() } else { 0 }
                    });
                    hud.outcome = panels::Banner::read(manager, &mut resolve);
                    if host.surface.radar.hero_reticle.is_none() {
                        host.surface.radar.hero_reticle = resolve("HeroReticle");
                    }
                    let control_bar_scheme = self
                        .game_logic
                        .world_services
                        .common()
                        .ini
                        .control_bar_scheme_handle()
                        .read()
                        .clone();
                    hud.read_frame_art(manager, &control_bar_scheme, &mut resolve);
                    if !host.classic_buttons
                        && self.game_logic.game_mode() == crate::game_logic::GameMode::Replay
                    {
                        if let Some(list) = manager.find_window_by_name("ControlBar.wnd:ObserverPlayerListWindow")
                            && !list.borrow().is_hidden()
                        {
                            hud.read_observers(&list.borrow(), &manager.fetch_game_text("Team:0"));
                            if !hud.observers.is_empty() {
                                let (x, y) = self.mouse_position;
                                if let Some(hit) = manager.get_window_under_cursor(x as i32, y as i32, false) {
                                    let hit = hit.borrow();
                                    for row in &mut hud.observers {
                                        row.hovered = row.id == hit.get_id() || row.button == hit.get_name();
                                    }
                                }
                            }
                        }
                        if let Some(info) = manager.find_window_by_name("ControlBar.wnd:ObserverPlayerInfoWindow") {
                            hud.read_observer_stats(&info.borrow(), &|key| manager.fetch_game_text(key));
                        }
                    }
                    let local_emblem = || {
                        use crate::game_logic::Team;
                        let player = self.game_logic.get_player(self.game_logic.local_player_id()?)?;
                        super::save_browser::emblem(match player.team {
                            Team::USA => "USA",
                            Team::China => "China",
                            Team::GLA => "GLA",
                            Team::Neutral => return None,
                        })
                    };
                    let modern_skirmish = !host.classic_buttons
                        && self.game_logic.game_mode() == crate::game_logic::GameMode::Skirmish;
                    for handle in manager.get_window_list().iter().rev() {
                        let root = handle.borrow();
                        if !host.classic_buttons && root.get_name() == "Diplomacy.wnd:Parent"
                            && let Some(mut briefing) = MissionBriefing::read(&root)
                        {
                            briefing.title = crate::gpui_menu::save_map_label_with_text(
                                self.game_logic.get_current_map_name(), |key| manager.fetch_game_text(key));
                            briefing.emblem = local_emblem().and_then(&mut resolve);
                            hud.delegated.push(briefing.id);
                            hud.briefing = Some(briefing);
                            continue;
                        }
                        if modern_skirmish && root.get_name() == "Diplomacy.wnd:Parent"
                            && let Some(mut roster) = MatchRoster::read(&root)
                        {
                            // The callback compacts the named player slots in slot order.
                            // Resolve the emblem from the assigned faction, even when
                            // two generals share a side or names are localized.
                            use crate::game_logic::Team;
                            let mut slots = [None; 8];
                            for player in self.game_logic.get_players().values() {
                                if let Some(slot) = player.map_side.map_player_name.strip_prefix("player")
                                    .and_then(|suffix| suffix.parse::<usize>().ok())
                                    .and_then(|index| slots.get_mut(index))
                                {
                                    *slot = Some(player.team);
                                }
                            }
                            let game = self.game_logic.initial_skirmish_admission.as_deref();
                            let settings = self.game_logic.multiplayer_definitions.as_deref();
                            let occupied = slots.into_iter().enumerate()
                                .filter_map(|(index, team)| team.map(|team| (index, team)));
                            for (row, (index, faction)) in roster.rows.iter_mut().zip(occupied) {
                                if let Some(game) = game
                                    && let Some(slot) = game.config.slots.iter().find(|s| s.slot_index == index)
                                {
                                    let view = super::super::shell::saved_load_screen::slot_visibility(game, slot, settings);
                                    if view.observer { continue; }
                                    if view.hide_template {
                                        row.emblem = resolve("GameinfoRANDOM");
                                        continue;
                                    }
                                }
                                let side = match faction {
                                    Team::USA => "USA",
                                    Team::China => "China",
                                    Team::GLA => "GLA",
                                    Team::Neutral => continue,
                                };
                                row.emblem = super::save_browser::emblem(side).and_then(&mut resolve);
                            }
                            let unassigned = manager.fetch_game_text("Team:0");
                            for row in &mut roster.rows {
                                let team = &mut row.fields[2];
                                if *team == unassigned || (unassigned.starts_with("MISSING:") && team == "None") {
                                    team.clear();
                                } else if team.parse::<u8>().is_ok() {
                                    *team = format!("{} {team}", roster.headings[2]);
                                }
                            }
                            let Some(close) = root.find_child_window("Diplomacy.wnd:ButtonHide") else {
                                continue;
                            };
                            let weak = std::rc::Rc::downgrade(handle);
                            let (cx, cy) = close.borrow().get_position();
                            let local = Rect(cx, cy, roster.close.2, roster.close.3);
                            if !roster_layout.as_ref().is_some_and(|l| l.root.ptr_eq(&weak)) {
                                roster_layout = Some(RosterLayout {
                                    root: weak,
                                    close: std::rc::Rc::downgrade(&close),
                                    original: (roster.bounds.clone(), local.clone()),
                                });
                            }
                            let w = f32::from(window.viewport_size().width);
                            let h = f32::from(window.viewport_size().height);
                            if w > 0. && h > 0. {
                                let geometry = roster_geometry(
                                    (roster.bounds.0, roster.bounds.1), w, h, roster.rows.len(),
                                    w / hud.size.0 as f32, h / hud.size.1 as f32,
                                );
                                if roster.bounds != geometry.0 || local != geometry.1 {
                                    roster.bounds = geometry.0.clone();
                                    roster.close = geometry.1.clone();
                                    roster.close.0 += roster.bounds.0;
                                    roster.close.1 += roster.bounds.1;
                                    resize = Some(geometry);
                                }
                            }
                            hud.delegated.push(roster.id);
                            hud.roster = Some(roster);
                            continue;
                        }
                        if !host.classic_buttons
                            && let Some(panel) = panels::Panel::read(&root, manager, local_emblem, &mut resolve)
                        {
                            hud.delegated.push(panel.id);
                            hud.panels.push(panel);
                            continue;
                        }
                        hud.visit(&root, &|key| manager.fetch_game_text(key), &mut resolve);
                    }
                    if modern_production && !host.classic_buttons
                        && let Some(tip) = hud.tip.as_mut()
                        && let Some(hovered) = manager.find_tooltip_window_at_point(
                            self.mouse_position.0 as i32, self.mouse_position.1 as i32)
                        && let Some(frame) = self.last_presentation_frame.as_ref()
                    {
                        tip.read_command_notice(&hovered.borrow(), frame.local_supplies);
                    }
                    if reduced_motion {
                        for icon in &mut hud.icons {
                            icon.flash = None;
                        }
                    }
                    if modern_production && !host.classic_buttons
                        && hud.roster.is_none() && hud.briefing.is_none() && hud.panels.is_empty() && hud.outcome.is_none()
                        && let Some(frame) = self.last_presentation_frame.as_ref()
                        && let Some(alert) = host.damage.as_ref()
                    {
                        hud.damage = alert.marker(self.host_direct_visual_world_epoch,
                            frame.frame.0, &self.game_logic.session_view.camera);
                    }
                    if active && host.modern_camera && !host.classic_buttons
                        && hud.roster.is_none() && hud.briefing.is_none() && hud.panels.is_empty() && hud.outcome.is_none()
                        && let Some(preview) = self.pending_structure_placement.as_ref()
                    {
                        let mut hint = placement::PlacementHint::read(
                            preview.preview_code, preview.anchor.is_some(), |key| manager.fetch_game_text(key),
                        );
                        if rows {
                            hint.show_row_controls(preview);
                        }
                        hud.placement = Some(hint);
                    }
                    if modern_production && !host.classic_buttons
                        && hud.roster.is_none() && hud.briefing.is_none()
                        && (hud.idle_button.is_some() || hud.cash.is_some())
                        && let Some(frame) = self.last_presentation_frame.as_ref()
                    {
                        let (x, y) = self.mouse_position;
                        let expanded = hud.cash.as_ref().is_some_and(|(bounds, _, _)| {
                            let (x, y) = (x as i32, y as i32);
                            (bounds.0..bounds.0 + bounds.2).contains(&x)
                                && (bounds.1..bounds.1 + bounds.3).contains(&y)
                        });
                        if hud.panels.is_empty() && hud.outcome.is_none() && hud.placement.is_none() {
                            if !expanded && hud.tip.is_none()
                                && let Some((cash, _, _)) = hud.cash.as_ref()
                                && let Some(player) = self.game_logic.get_player(self.current_player_id)
                            {
                                hud.squads.groups(frame, player, cash, hud.size.0);
                            }
                            if let Some(grid) = hud.selection_grid.as_ref() {
                                if frame.selected.len() <= 12 {
                                    host.portrait_page = 0;
                                }
                                hud.squads.portraits(frame, &grid.bounds, host.portrait_page, &mut resolve);
                            }
                            hud.squads.hover(self.mouse_position);
                        }
                        hud.economy = economy::Economy::read(frame, expanded, |item| {
                            let upgrade = item.is_upgrade.then(|| self.game_logic.upgrade_template(&item.template_name)).flatten();
                            let label = upgrade.as_ref().map(|u| u.get_display_name().as_str())
                                .or_else(|| self.game_logic.get_templates().get(&item.template_name)
                                    .map(|template| template.display_name.as_str()))
                                .filter(|s| !s.is_empty())
                                .unwrap_or(&item.template_name);
                            crate::assets::ini_parser::display_label_text(label, |key| manager.fetch_game_text(key))
                        });
                    }
                });
        }
        let changed = host.hud != hud;
        if changed {
            std::mem::swap(&mut host.hud, &mut hud);
        }
        hud.icons.clear();
        hud.scheme_images.clear();
        hud.delegated.clear();
        hud.status.clear();
        hud.observers.clear();
        hud.observer_stats.clear();
        host.hud_scratch = Hud {
            icons: hud.icons,
            scheme_images: hud.scheme_images,
            delegated: hud.delegated,
            status: hud.status,
            observers: hud.observers,
            observer_stats: hud.observer_stats,
            ..Hud::default()
        };
        if let Some(layout) = roster_layout {
            if host.hud.roster.is_none() {
                layout.apply(self, &layout.original);
            } else {
                if let Some(geometry) = resize {
                    layout.apply(self, &geometry);
                }
                if let Some(host) = self.gpui_menu.as_mut() {
                    host.roster_layout = Some(layout);
                }
            }
        }
        changed || art_ready
    }
}

impl Hud {
    /// The original observer icon fires on press. Extend it to the paired
    /// name only when WND hit testing returns that exact, still-visible label.
    pub(crate) fn observer_button_at(
        &self,
        manager: &game_client::gui::window_manager::WindowManager,
        x: i32,
        y: i32,
    ) -> Option<String> {
        if self.observers.is_empty() || !super::hud_input_available(manager)
        {
            return None;
        }
        let hit = manager.get_window_under_cursor(x, y, false)?;
        let hit = hit.borrow();
        let row = self.observers.iter().find(|r| r.id == hit.get_id())?;
        let parent = hit.get_parent()?;
        let parent = parent.borrow();
        if parent.is_hidden() || parent.get_name() != "ControlBar.wnd:ObserverPlayerListWindow" {
            return None;
        }
        let button = parent.find_child_window(&row.button)?;
        let button = button.borrow();
        (button.is_enabled() && !button.is_hidden()).then(|| row.button.clone())
    }

    fn read_observers(&mut self, list: &GameWindow, unassigned: &str) {
        // Pair the two authored columns locally. The original buttons retain
        // their artwork, hover states and hit targets.
        for child in list.children() {
            let text = child.borrow();
            if text.is_hidden() || text.get_text().is_empty() {
                continue;
            }
            let Some(slot) = text.get_name().strip_prefix("ControlBar.wnd:StaticTextPlayer") else {
                continue;
            };
            let Some(button) = list.find_child_window(&format!("ControlBar.wnd:ButtonPlayer{slot}")) else {
                continue;
            };
            let button = button.borrow();
            if button.is_hidden() {
                continue;
            }
            let (name, team) = observer_parts(text.get_text(), button.get_tooltip(), unassigned);
            self.observers.push(ObserverLabel {
                id: text.get_id(),
                button: button.get_name().to_owned(),
                hovered: false,
                bounds: Rect::from_window(&text),
                name: name.to_owned(),
                team: team.to_owned(),
                color: text.instance_data().enabled_text.color & 0xffffff,
            });
            self.delegated.push(text.get_id());
        }
    }

    fn visit(
        &mut self,
        win: &GameWindow,
        localize: &impl Fn(&str) -> String,
        resolve: &mut impl FnMut(&str) -> Option<Artwork>,
    ) {
        if win.is_hidden() {
            return;
        }
        match win.get_name() {
            "ControlBarPopupDescription.wnd:Parent" => {
                let mut tip = Tip::default();
                tip.read(win);
                if !tip.name.is_empty() || !tip.body.is_empty() {
                    let Rect(x, y, width, h) = Rect::from_window(win);
                    tip.id = win.get_id();
                    tip.x = x;
                    tip.width = width;
                    tip.bottom_edge = y + h;
                    self.tip = Some(tip);
                    self.delegated.push(win.get_id());
                    return;
                }
            }
            "ControlBar.wnd:ExpBarForeground"
            | "ControlBar.wnd:WinFlag"
            | "ControlBar.wnd:WinGeneralPortrait" => {
                if let Some(mut image) = scheme_image::SchemeImage::read(win, resolve) {
                    if self.observer_stats.len() == 9 && win.get_name() == "ControlBar.wnd:WinFlag"
                        && let Some(info) = win.get_parent()
                        && let Some(back) = info.borrow().find_child_window("ControlBar.wnd:ButtonCancel")
                    {
                        image.fit_above_back(&Rect::from_window(&back.borrow()));
                    }
                    self.delegated.push(image.id);
                    self.scheme_images.push(image);
                    return;
                }
            }
            "ControlBar.wnd:WinUnitSelected" => {
                if let Some(grid) = selection_grid::SelectionGrid::read(win, localize, resolve) {
                    self.delegated.push(grid.id);
                    self.selection_grid = Some(grid);
                    return;
                }
            }
            "ControlBar.wnd:PowerWindow" => {
                if let Some(sample) = self.power_sample
                    && let Some(meter) = power::Meter::read(win, sample, resolve)
                {
                    self.delegated.push(win.get_id());
                    self.power_meter = Some(meter);
                    return;
                }
            }
            "ControlBar.wnd:GeneralsExp" => {
                if let Some(percent) = self.rank_progress
                    && let Some(meter) = rank::Meter::read(win, percent, resolve)
                {
                    self.delegated.push(win.get_id());
                    self.rank_meter = Some(meter);
                    return;
                }
            }
            "ControlBar.wnd:OCLTimerProgressBar" => {
                if let Some(progress) = DeliveryProgress::read(win) {
                    self.delegated.push(progress.id);
                    self.delivery = Some(progress);
                }
            }
            "ControlBar.wnd:MoneyDisplay" if !win.get_text().is_empty() => {
                self.cash = Some((
                    Rect::from_window(win),
                    win.get_text().to_owned(),
                    win.get_id(),
                ));
                self.delegated.push(win.get_id());
            }
            "ControlBar.wnd:UnderConstructionDesc" | "ControlBar.wnd:OCLTimerStaticText"
                if !win.get_text().trim().is_empty() =>
            {
                self.status.push((
                    Rect::from_window(win),
                    win.get_text().to_owned(),
                    win.get_id(),
                ));
                self.delegated.push(win.get_id());
            }
            name if name.starts_with("ControlBar.wnd:")
                || win.get_status().contains(WindowStatus::SHORTCUT_BUTTON) =>
            {
                self.project_button(win, localize, resolve);
            }
            _ => {}
        }
        for child in win.children().iter().rev() {
            self.visit(&child.borrow(), localize, resolve);
        }
    }

    fn project_button(
        &mut self,
        win: &GameWindow,
        localize: &impl Fn(&str) -> String,
        resolve: &mut impl FnMut(&str) -> Option<Artwork>,
    ) {
        let Some(mut icon) = Icon::read(win, localize, resolve) else {
            return;
        };
        if self.grid_keys {
            icon.grid_key = button::grid_key(win);
        }
        if win.get_name() == "ControlBar.wnd:ButtonIdleWorker" {
            self.idle_button = Some((icon.bounds.clone(), icon.id));
        }
        // The bar and the radial shade must come from the same sample.
        if win.get_name() == "ControlBar.wnd:ButtonQueue01"
            && let Some(IconClock { mode: ClockMode::Inverse, percent, .. }) = icon.clock
        {
            self.production = Some((icon.bounds.clone(), percent, icon.id));
        }
        log::trace!("HUD icon {} clock {:?}", win.get_name(), icon.clock.map(|c| c.percent));
        self.icons.push(icon);
        self.delegated.push(win.get_id());
    }

    pub(super) fn has_standalone_overlay(&self) -> bool {
        self.outcome.is_some() || self.placement.is_some() || self.damage.is_some() || self.pointer_radius > 0.
    }

    pub(super) fn paint_pointer(&self, layer: Div, window: &Window) -> Div {
        if self.pointer_radius <= 0. {
            return layer;
        }
        let at = window.mouse_position();
        let radius = px(self.pointer_radius);
        // Leave the native cursor and its hotspot intact. The dark outer
        // stroke stays legible on sand, the inner stroke on dark terrain.
        layer.child(div().absolute()
            .left(at.x - radius).top(at.y - radius)
            .size(radius + radius).rounded_full()
            .border_1().border_color(rgba(0x04111de8))
            .child(div().size_full().rounded_full()
                .border_2().border_color(rgba(0xffe69af8))))
    }

    pub(super) fn paint_control(&self, mut layer: Div, window: &Window, id: i32) -> Div {
        let w: f32 = window.viewport_size().width.into();
        let h: f32 = window.viewport_size().height.into();
        let sx = w / self.size.0 as f32;
        let sy = h / self.size.1 as f32;
        if let Some(panel) = self.panels.iter().find(|panel| panel.id == id) {
            return panel.paint(layer, sx, sy);
        }
        if let Some(briefing) = self.briefing.as_ref().filter(|briefing| briefing.id == id) {
            return briefing.paint(layer, sx, sy);
        }
        if let Some(roster) = self.roster.as_ref().filter(|roster| roster.id == id) {
            return roster.paint(layer, sx, sy);
        }
        if let Some(label) = self.observer_stats.iter().find(|label| label.id == id) {
            return label.paint(layer, sx, sy, hud_reading_scale(w, h));
        }
        if let Some(row) = self.observers.iter().find(|row| row.id == id) {
            let height = row.bounds.3 as f32 * sy;
            let font = (height * 0.47).clamp(10., 15.);
            return layer.child(row.bounds.layer(sx, sy)
                .flex().items_center().overflow_hidden().gap_2().px_2()
                .when(row.hovered, |cell| cell.bg(rgba(0x356181aa)))
                .border_l_2().border_color(rgb(row.color))
                .text_size(px(font)).line_height(px(height)).font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(0xeff6ff))
                .child(div().min_w(px(0.)).truncate().child(row.name.clone()))
                .when(!row.team.is_empty(), |d| d.child(div()
                    .flex_shrink_0().text_color(rgb(0xaac5df))
                    .text_size(px(font * 0.86)).child(row.team.clone()))));
        }
        if let Some(icon) = self.icons.iter().find(|icon| icon.id == id) {
            layer = icon.paint(layer, sx, sy);
            if let Some(key) = icon.grid_key {
                layer = icon.paint_grid_key(layer, key, sx, sy);
            }
            if let Some((bounds, _)) = self.idle_button.as_ref().filter(|(_, button)| *button == id) {
                layer = self.economy.paint_idle(layer, bounds, sx, sy);
            }
        }
        if let Some(start) = self.scheme_images.iter().position(|image| image.id == id) {
            // Each scheme marker owns an ordered run of tiles in the window stack.
            for image in self.scheme_images[start..].iter().take_while(|image| image.id == id) {
                layer = image.paint(layer, sx, sy);
            }
            return layer;
        }
        if let Some(grid) = self.selection_grid.as_ref().filter(|grid| grid.id == id) {
            if self.squads.has_portraits() {
                layer = layer.child(grid.bounds.layer(sx, sy).bg(rgb(0x061421)));
                return self.squads.paint(layer, sx, sy, false);
            }
            return grid.paint(layer, sx, sy);
        }
        if let Some(meter) = self.power_meter.as_ref().filter(|meter| meter.id == id) {
            return meter.paint(layer, sx, sy);
        }
        if let Some(meter) = self.rank_meter.as_ref().filter(|meter| meter.id == id) {
            return meter.paint(layer, sx, sy);
        }
        if let Some(progress) = self.delivery.as_ref().filter(|progress| progress.id == id) {
            return progress.paint(layer, sx, sy);
        }
        if let Some((bounds, percent, _)) = self.production.as_ref().filter(|p| p.2 == id) {
            layer = layer.child(
                bounds.layer(sx, sy).child(
                    div()
                        .absolute()
                        .bottom_0()
                        .w_full()
                        .h(px(3.))
                        .bg(rgba(0x07121df0))
                        .child(
                            div()
                                .h_full()
                                .w(relative(f32::from(*percent) / 100.))
                                .bg(rgb(0xffd38a)),
                        ),
                ),
            );
        }
        if let Some((bounds, text, _)) = self.status.iter().find(|label| label.2 == id) {
            layer = layer.child(
                bounds
                    .layer(sx, sy)
                    .flex()
                    .items_center()
                    .justify_center()
                    .overflow_hidden()
                    .text_center()
                    .text_size(px((bounds.3 as f32 * sy * 0.65).clamp(10., 14.) * self.text_scale.max(1.)))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(0xe5f3fc))
                    .child(text.clone()),
            );
        }
        let scale = hud_reading_scale(w, h) * self.text_scale.max(1.);
        if let Some((bounds, text, _)) = self.cash.as_ref().filter(|label| label.2 == id) {
            layer = self.squads.paint(layer, sx, sy, true);
            layer = layer.child(
                bounds
                    .layer(sx, sy)
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px((13. * scale).min(bounds.2 as f32 * sx / text.chars().count().max(1) as f32 * 1.45)))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(0xffe1a8))
                    .child(text.clone()),
            );
            layer = self.economy.paint_queue(layer, bounds, text, sx, sy, scale);
        }
        if let Some(tip) = self.tip.as_ref().filter(|tip| tip.id == id) {
            let bottom = (h - tip.bottom_edge as f32 * sy).clamp(12., (h - 90.).max(12.));
            let width = (w - 24.).clamp(1., 328. * scale);
            let left = tip.left(sx, width).min((w - width - 12.).max(0.));
            layer = layer.child(
                div()
                    .absolute()
                    .left(px(left))
                    .bottom(px(bottom))
                    .w(px(width))
                    .flex()
                    .flex_col()
                    .gap(px(6. * scale))
                    .bg(rgba(0x0b131df7))
                    .border_1()
                    .border_color(rgb(0x465665))
                    .rounded(px(6. * scale))
                    .px(px(14. * scale))
                    .py(px(12. * scale))
                    .shadow_lg()
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .items_center()
                            .gap(px(8. * scale))
                            .text_size(px(15. * scale))
                            .line_height(px(19. * scale))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(0xf4f7fa))
                            .child(div().min_w(px(0.)).child(tip.name.clone()))
                            .child(
                                div()
                                    .flex_none()
                                    .text_color(rgb(0xffd38a))
                                    .child(tip.cost.clone()),
                            ),
                    )
                    .when(!tip.body.is_empty(), |el| {
                        el.child(
                            div()
                                .text_size(px(13. * scale))
                                .line_height(px(18. * scale))
                                .text_color(rgb(0xc5d1dd))
                                .child(tip.body.clone()),
                        )
                    })
                    .when_some(tip.notice.as_ref(), |el, notice| {
                        el.child(div().text_size(px(13. * scale)).line_height(px(17. * scale))
                            .font_weight(FontWeight::SEMIBOLD).text_color(rgb(0xffbc87))
                            .child(notice.clone()))
                    }),
            );
        }
        layer
    }
}

impl Icon {
    fn read(
        win: &GameWindow,
        localize: &impl Fn(&str) -> String,
        resolve: &mut impl FnMut(&str) -> Option<Artwork>,
    ) -> Option<Self> {
        if !matches!(win.widget(), Some(WindowWidget::PushButton(_))) {
            return None;
        }
        Self::read_image(win, localize, resolve)
    }

    // The selected portrait and upgrades are USER windows with the original
    // push-button image draw callback but no PushButton gadget or clock.
    fn read_image(
        win: &GameWindow,
        localize: &impl Fn(&str) -> String,
        resolve: &mut impl FnMut(&str) -> Option<Artwork>,
    ) -> Option<Self> {
        let button = match win.widget() {
            Some(WindowWidget::PushButton(button)) => Some(button),
            Some(WindowWidget::User) => None,
            _ => return None,
        };
        let data = win.instance_data();
        let state = data.state;
        let status = win.get_status();
        let overlays = status.contains(WindowStatus::USE_OVERLAY_STATES);
        // WND skips SEE_THRU and still visits children. Delegating the whole
        // subtree would hide child windows or a live video behind a still.
        if status.contains(WindowStatus::SEE_THRU)
            || data.video_buffer.is_some()
            || win
                .children()
                .iter()
                .any(|child| !child.borrow().is_hidden())
        {
            return None;
        }
        // W3DPushButton.cpp:292-368. Only the overlay system reuses the
        // enabled image when a command is unavailable. Other controls have
        // their own selected, highlighted and disabled artwork.
        let enabled = win.is_enabled() && !state.contains(WindowState::DISABLED);
        let selected = state.contains(WindowState::SELECTED);
        let hilited = state.contains(WindowState::HILITED);
        let caption = if data.text.is_empty() && data.text_label.is_empty() {
            None
        } else {
            Some(button::Caption::read(win, localize)?)
        };
        let face = button::Face::read(win, caption.is_some(), resolve)?;
        let style = button.map(|button| button.style());
        let overlay_name = match style {
            Some(style) => style.overlay_image.as_deref(),
            None => win.authored_button_overlay().map(|image| image.name.as_str()),
        };
        let overlay = if let Some(name) = overlay_name {
            let Some(image) = resolve(name) else { return None };
            Some(image)
        } else {
            None
        };
        let flash = if status.contains(WindowStatus::FLASHING) {
            let Some(art) = resolve("Cameo_push") else {
                return None;
            };
            Some(art)
        } else {
            None
        };
        // The flash is independent of the paired interaction overlays.
        let interaction = if overlays && enabled && (selected || hilited) {
            let Some(push) = resolve("Cameo_push") else {
                return None;
            };
            let Some(hover) = resolve("Cameo_hilited") else {
                return None;
            };
            Some(if selected { push } else { hover })
        } else {
            None
        };

        // Snapshot only. A delegated draw consumes one-shot requests, while
        // production and cooldowns stay valid through all host repaints.
        let clock = button
            .and_then(|button| button.clock_request())
            .map(|(mode, percent, color)| IconClock {
                mode,
                percent,
                color: u32::from_be_bytes([color.r, color.g, color.b, color.a]),
            });
        let disabled = overlays && !enabled && !status.contains(WindowStatus::NOT_READY);
        let keep_color = status.contains(WindowStatus::ALWAYS_COLOR);

        Some(Self {
            id: win.get_id(),
            bounds: Rect::from_window(win),
            face,
            grid_key: None,
            caption,
            offset: (data.image_offset.x, data.image_offset.y),
            grayscale: disabled && !keep_color,
            dim: disabled && keep_color,
            overlay,
            clock,
            flash,
            interaction,
            border: style.and_then(|style| {
                let color = style.border_color;
                if style.draw_border {
                    Some(u32::from_be_bytes([0, color.r, color.g, color.b]))
                } else {
                    overlays.then_some(0x758797)
                }
            }),
            hot: overlays && enabled && hilited,
            pressed: overlays && enabled && (button.is_some_and(|button| button.is_pressed()) || selected),
        })
    }

    fn paint(&self, layer: Div, sx: f32, sy: f32) -> Div {
        let aspect = (self.bounds.2 as f32 * sx).max(1.) / (self.bounds.3 as f32 * sy).max(1.);
        let full_overlay = |art: &Artwork| {
            img(art.clone())
                .absolute()
                .inset_0()
                .size_full().aspect_ratio(aspect)
                .object_fit(ObjectFit::Fill)
        };
        let focus = self.hot;
        let wash = if self.pressed {
            0x07142180
        } else if focus {
            0xffd89c20
        } else {
            0
        };
        layer.child(
            self.bounds
                .layer(sx, sy)
                .overflow_hidden()
                .when_some(self.border, |el, color| {
                    el.bg(rgb(0x08111a)).border_1().border_color(rgb(if focus {
                        0xffd38a
                    } else {
                        color
                    }))
                })
                .child(self.face.paint(self, sx, sy))
                .when(self.dim, |el| {
                    // ALWAYS_COLOR retains 144/255 of the original RGB.
                    el.child(div().absolute().inset_0().bg(rgba(0x0000006f)))
                })
                .children(self.caption.iter().map(|caption| caption.paint(sx, sy)))
                .children(self.overlay.iter().map(full_overlay))
                .children(self.clock.map(IconClock::layer))
                .children(self.flash.iter().map(full_overlay))
                .children(self.interaction.iter().map(full_overlay))
                .when(wash != 0, |el| {
                    el.child(div().absolute().inset_0().bg(rgba(wash)))
                })
                .when(focus, |el| {
                    el.child(
                        div()
                            .absolute()
                            .bottom_0()
                            .w_full()
                            .h(px(2.))
                            .bg(rgb(0xffd38a)),
                    )
                }),
        )
    }
}

impl Tip {
    fn left(&self, scale: f32, width: f32) -> f32 {
        if self.x < 0 && self.width > 0 {
            12. + (width + 12.) * self.x as f32 / self.width as f32
        } else {
            12. + self.x as f32 * scale
        }
    }
    fn read(&mut self, win: &GameWindow) {
        if win.is_hidden() {
            return;
        }
        let text = win.get_text().trim();
        match win.get_name() {
            "ControlBarPopupDescription.wnd:StaticTextName" => {
                self.name = text
                    .split("&&")
                    .map(|part| part.replace('&', ""))
                    .collect::<Vec<_>>()
                    .join("&")
            }
            "ControlBarPopupDescription.wnd:StaticTextCost" => self.cost = text.to_owned(),
            "ControlBarPopupDescription.wnd:StaticTextDescription" => self.body = text.to_owned(),
            _ => {}
        }
        for child in win.children() {
            self.read(&child.borrow());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, rc::Rc};

    #[test]
    fn retained_artwork_defers_one_miss_until_the_next_decode_budget() {
        let mut art = HudArt::default();
        assert!(!art.take_decode("Dozer", None));
        assert!(!art.take_decode("Promotion", None));
        let request = art.pending_image.take().unwrap();
        assert_eq!(request, "Dozer");
        let mut available = true;
        assert!(art.take_decode(&request, Some(&mut available)));
        assert!(!art.take_decode("Promotion", Some(&mut available)));
        assert!(art.pending_image.is_none());
        assert!(!art.take_decode("Promotion", None));
        assert_eq!(art.pending_image.as_deref(), Some("Promotion"));
    }

    fn queue_slot() -> GameWindow {
        let mut win = GameWindow::new();
        win.set_name("ControlBar.wnd:ButtonQueue01");
        win.set_id(91);
        win.set_status(WindowStatus::ENABLED | WindowStatus::USE_OVERLAY_STATES);
        let mut command = CommandButton::default();
        command.button_image = "Dozer".into();
        win.set_user_data(command);
        win.set_widget(WindowWidget::PushButton(
            game_client::gui::gadgets::button::PushButton::new(91, 0, 0, 44, 33),
        ));
        win
    }

    fn sample_art(_: &str) -> Option<Artwork> {
        Some(gpui_image(image::DynamicImage::ImageRgba8(
            image::RgbaImage::from_pixel(1, 1, image::Rgba([1, 2, 3, 4])),
        )))
    }

    #[test]
    fn shortcut_count_projects_with_clock_and_clears_without_consuming_the_request() {
        let mut win = queue_slot();
        win.set_name("ShortcutButton");
        win.set_status(WindowStatus::SHORTCUT_BUTTON | WindowStatus::FLASHING);
        win.instance_data_mut().text = "2".into();
        win.instance_data_mut().state = WindowState::HILITED;
        let Some(WindowWidget::PushButton(button)) = win.widget_mut() else {
            panic!()
        };
        button.set_inverse_clock(37, game_client::gui::gadgets::Color::rgba(0, 0, 0, 128));
        let mut hud = Hud::default();
        hud.visit(&win, &str::to_owned, &mut sample_art);
        assert_eq!(hud.delegated, [91]);
        assert!(hud.icons[0].caption.is_some());
        assert_eq!(hud.icons[0].clock.unwrap().percent, 37);
        assert!(hud.icons[0].flash.is_some() && hud.icons[0].interaction.is_some());
        let Some(WindowWidget::PushButton(button)) = win.widget() else {
            panic!()
        };
        assert_eq!(button.consume_clock_request().unwrap().1, 37);
        assert!(button.clock_request().is_none());

        win.instance_data_mut().text.clear();
        let mut hud = Hud::default();
        hud.visit(&win, &str::to_owned, &mut sample_art);
        assert_eq!(hud.delegated, [91]);
        assert!(hud.icons[0].clock.is_none());
        assert!(hud.icons[0].caption.is_none());
        assert!(hud.icons[0].flash.is_some() && hud.icons[0].interaction.is_some());
    }

    #[test]
    fn disabled_label_button_uses_the_receiving_translation_or_keeps_the_callback() {
        let mut win = queue_slot();
        win.clear_status(WindowStatus::ENABLED);
        win.instance_data_mut().text_label = "GUI:Cancel".into();
        let mut hud = Hud::default();
        hud.visit(&win, &|_| "MISSING: GUI:Cancel".to_owned(), &mut sample_art);
        assert!(hud.delegated.is_empty() && hud.icons.is_empty());
        hud.visit(&win, &|key| {
            assert_eq!(key, "GUI:Cancel");
            "Annuler".to_owned()
        }, &mut sample_art);
        assert_eq!(hud.delegated, [91]);
        assert!(hud.icons[0].caption.is_some());
    }

    #[test]
    fn interrupted_snapshot_preserves_queue_clock_until_delegated_draw() {
        let mut win = queue_slot();
        if let Some(WindowWidget::PushButton(button)) = win.widget_mut() {
            button.set_inverse_clock(37, game_client::gui::gadgets::Color::rgba(0, 0, 0, 128));
        }
        let mut hud = Hud::default();
        hud.visit(&win, &str::to_owned, &mut |_| None);
        assert!(hud.delegated.is_empty());
        let Some(WindowWidget::PushButton(button)) = win.widget() else {
            panic!()
        };
        assert_eq!(button.clock_request().unwrap().1, 37);
        hud.visit(&win, &str::to_owned, &mut sample_art);
        assert_eq!(hud.delegated, [91]);
        assert_eq!(hud.production.unwrap().1, 37);
        assert_eq!(hud.icons[0].clock.unwrap().color, 128);
        assert_eq!(button.clock_request().unwrap().1, 37);
        let mut next = Hud::default();
        next.visit(&win, &str::to_owned, &mut sample_art);
        assert_eq!(next.icons[0].clock.unwrap().percent, 37);
        assert_eq!(next.icons[0].id, 91);
    }

    #[test]
    fn queue_and_power_shading_survive_repaints_until_the_next_client_sample() {
        for name in ["ControlBar.wnd:ButtonQueue01", "ControlBar.wnd:ButtonCommand12", "ShortcutButton"] {
            let mut win = queue_slot();
            win.set_name(name);
            if name == "ShortcutButton" {
                win.set_status(WindowStatus::SHORTCUT_BUTTON);
            }
            for sample in [Some(0), Some(37), Some(99), None, Some(2)] {
                let Some(WindowWidget::PushButton(button)) = win.widget_mut() else { panic!() };
                button.set_control_bar_clock(sample, game_client::gui::gadgets::Color::RED);
                for _ in 0..4 {
                    let mut hud = Hud::default();
                    hud.visit(&win, &str::to_owned, &mut sample_art);
                    assert_eq!(hud.icons[0].clock.map(|c| c.percent), sample);
                    assert_eq!(hud.production.map(|p| p.1), sample.filter(|_| name.ends_with("Queue01")));
                    let Some(WindowWidget::PushButton(button)) = win.widget() else { panic!() };
                    assert_eq!(button.consume_clock_request().map(|clock| clock.1), sample);
                }
            }
        }
    }

    #[test]
    fn cooldown_corners_follow_the_two_cpp_clock_cutoffs() {
        let edge = |mode, percent| {
            IconClock {
                mode,
                percent,
                color: 0,
            }
            .edge()
            .1
        };
        assert_eq!(edge(ClockMode::Normal, 12), (1., 0.));
        assert_eq!(edge(ClockMode::Inverse, 13), (1., 0.));
        assert_eq!(edge(ClockMode::Normal, 37), (1., 1.));
        assert_eq!(edge(ClockMode::Inverse, 38), (1., 1.));
        assert_eq!(edge(ClockMode::Normal, 62), (0., 1.));
        assert_eq!(edge(ClockMode::Inverse, 88), (0., 0.));
        assert_eq!(edge(ClockMode::Normal, 100), (0.5, 0.));
    }

    #[test]
    fn disabled_overlay_art_respects_not_ready_and_always_color() {
        let mut win = queue_slot();
        win.clear_status(WindowStatus::ENABLED);
        for (flag, grayscale, dim) in [
            (WindowStatus::empty(), true, false),
            (WindowStatus::ALWAYS_COLOR, false, true),
            (WindowStatus::NOT_READY, false, false),
        ] {
            win.set_status(flag);
            let mut hud = Hud::default();
            hud.visit(&win, &str::to_owned, &mut sample_art);
            assert_eq!(hud.icons[0].grayscale, grayscale);
            assert_eq!(hud.icons[0].dim, dim);
            let alpha = image_opacity(1., hud.icons[0].grayscale);
            assert_eq!(alpha, if flag.is_empty() { 0.5 } else { 1. });
            win.clear_status(flag);
        }
    }

    #[test]
    fn flashing_stacks_with_selected_image_but_see_thru_skips_art() {
        let mut win = queue_slot();
        let mut hud = Hud::default();
        win.set_status(WindowStatus::SEE_THRU);
        hud.visit(&win, &str::to_owned, &mut |_| panic!("see-through draws no image"));
        win.clear_status(WindowStatus::SEE_THRU);
        win.set_status(WindowStatus::FLASHING);
        win.instance_data_mut().state = WindowState::HILITED | WindowState::SELECTED;
        let push = sample_art("").unwrap();
        hud.visit(&win, &str::to_owned, &mut |name| {
            if name == "Cameo_push" {
                Some(push.clone())
            } else {
                sample_art(name)
            }
        });
        assert!(Arc::ptr_eq(hud.icons[0].flash.as_ref().unwrap(), &push));
        assert!(Arc::ptr_eq(
            hud.icons[0].interaction.as_ref().unwrap(),
            &push
        ));
    }

    #[test]
    fn authored_disabled_bank_uses_selected_image_without_grayscale() {
        let mut win = queue_slot();
        win.clear_status(WindowStatus::ENABLED | WindowStatus::USE_OVERLAY_STATES);
        win.instance_data_mut().state = WindowState::SELECTED;
        win.instance_data_mut().disabled_draw_data[1].image =
            Some(game_client::gui::game_window::Image {
                name: "SelectedDisabled".into(),
                width: 1,
                height: 1,
            });
        let mut hud = Hud::default();
        hud.visit(&win, &str::to_owned, &mut |name| {
            assert_eq!(name, "SelectedDisabled");
            sample_art(name)
        });
        assert!(!hud.icons[0].grayscale);
    }

    #[test]
    fn queue_uses_live_art() {
        let mut win = queue_slot();
        let mut hud = Hud::default();
        win.instance_data_mut().enabled_draw_data[0].image =
            Some(game_client::gui::game_window::Image {
                name: "Updated".into(),
                width: 1,
                height: 1,
            });
        hud.visit(&win, &str::to_owned, &mut |name| {
            assert_eq!(name, "Updated");
            Some(gpui_image(image::DynamicImage::ImageRgba8(
                image::RgbaImage::from_pixel(1, 1, image::Rgba([1, 2, 3, 4])),
            )))
        });
        assert_eq!(hud.delegated, [91]);
        let button::Face::Cameo(image) = &hud.icons[0].face else { panic!() };
        assert_eq!(image.as_bytes(0).unwrap(), &[3, 2, 1, 4]);
    }

    #[test]
    fn replay_labels_keep_team_assignments_and_localized_names() {
        assert_eq!(observer_parts("Player None", "Player", "None"), ("Player", ""));
        assert_eq!(observer_parts("Medium Army CPU", "Medium Army", "None"), ("Medium Army", "CPU"));
        assert_eq!(observer_parts("None 3", "None", "None"), ("None", "3"));
        assert_eq!(observer_parts("Équipe 2 – Lee", "Lee", "Aucune"), ("Équipe 2 – Lee", ""));
    }

    #[test]
    fn popup_tracks_authored_slide_and_literal_ampersands() {
        let mut tip = Tip {
            x: -100,
            width: 100,
            ..Default::default()
        };
        assert_eq!(tip.left(0.5, 328.), -328.);
        tip.x = 20;
        assert_eq!(tip.left(0.5, 328.), 22.);
        let mut label = GameWindow::new();
        label.set_name("ControlBarPopupDescription.wnd:StaticTextName");
        label.instance_data_mut().text = "&Search && Destroy".into();
        tip.read(&label);
        assert_eq!(tip.name, "Search & Destroy");
    }

    #[test]
    fn popup_delegates_only_visible_content_and_keeps_its_wnd_anchor() {
        let mut popup = GameWindow::new();
        popup.set_name("ControlBarPopupDescription.wnd:Parent");
        popup.set_id(32);
        let mut hud = Hud::default();
        hud.visit(&popup, &str::to_owned, &mut |_| None);
        assert!(hud.delegated.is_empty());
        for (name, text, hidden) in [
            ("StaticTextName", "Construction &Dozer", false),
            (
                "StaticTextDescription",
                "Builds and repairs structures",
                false,
            ),
            ("StaticTextCost", "Stale cost", true),
        ] {
            let mut child = GameWindow::new();
            child.set_name(&format!("ControlBarPopupDescription.wnd:{name}"));
            child.instance_data_mut().text = text.into();
            if hidden {
                child.set_status(WindowStatus::HIDDEN);
            }
            popup.children_mut().push(Rc::new(RefCell::new(child)));
        }
        hud.visit(&popup, &str::to_owned, &mut |_| None);
        assert_eq!(hud.delegated, [32]);
        let tip = hud.tip.unwrap();
        assert_eq!(tip.name, "Construction Dozer");
        assert_eq!(tip.body, "Builds and repairs structures");
        assert_eq!(tip.cost, "");
        assert_eq!(
            tip.bottom_edge,
            popup.get_screen_position().1 + popup.get_size().1
        );
    }

    #[test]
    fn delivery_progress_tracks_widget_value_and_window_override() {
        let mut win = GameWindow::new();
        win.set_name("ControlBar.wnd:OCLTimerProgressBar");
        win.set_status(WindowStatus::ENABLED);
        win.set_id(93);
        game_client::gui::game_window::WindowEventEffects::with_standalone(|effects| {
            win.set_size(153, 12, effects).unwrap();
        });
        let mut bar = game_client::gui::gadgets::progressbar::ProgressBar::new(93, 0, 0, 153, 12);
        bar.set_progress(37.);
        win.set_widget(WindowWidget::ProgressBar(bar));
        win.instance_data_mut().enabled_draw_data[4].color = 0xff8a8c8c;
        let mut hud = Hud::default();
        hud.visit(&win, &str::to_owned, &mut |_| None);
        assert_eq!(hud.delegated, [93]);
        let progress = hud.delivery.unwrap();
        assert_eq!(progress.filled, 56);
        assert_eq!(progress.bar.0, 0x8a8c8cff);
        win.set_user_data(100i32);
        assert_eq!(DeliveryProgress::read(&win).unwrap().filled, 153);
        win.set_status(WindowStatus::IMAGE);
        assert!(DeliveryProgress::read(&win).is_none());
    }

    #[test]
    fn construction_and_timer_follow_localized_wnd_text() {
        for name in [
            "ControlBar.wnd:UnderConstructionDesc",
            "ControlBar.wnd:OCLTimerStaticText",
        ] {
            let mut label = GameWindow::new();
            label.set_name(name);
            label.set_id(23);
            let mut hud = Hud::default();
            hud.visit(&label, &str::to_owned, &mut |_| None);
            assert!(hud.delegated.is_empty());
            label.instance_data_mut().text = "Construção 42%".into();
            hud.visit(&label, &str::to_owned, &mut |_| None);
            assert_eq!(hud.delegated, [23]);
            assert_eq!(hud.status[0].1, "Construção 42%");
        }
    }

    #[test]
    fn briefing_moves_finished_orders_to_the_log_without_merging_distinct_tasks() {
        let entries = [
            "MISSION OBJECTIVE #1: \n First",
            "MISSION OBJECTIVE #2: \n Second",
            "MISSION OBJECTIVE #1 Accomplished",
            "MISSION OBJECTIVE #2: \n Accomplished",
            "MISSION OBJECTIVE #1: \n New order",
            "MISSION OBJECTIVE: \n Third",
            "MISSION OBJECTIVE: \n Fourth",
            "INCOMING TRANSMISSION: \n Report",
        ].map(String::from);
        let (orders, reports) = MissionBriefing::sections(&entries);
        assert_eq!(orders, [6, 5, 4].map(|i| entries[i].as_str()));
        assert_eq!(reports, [7, 3, 2, 1, 0].map(|i| entries[i].as_str()));
        assert_eq!(MissionBriefing::sections(&entries[..4]).0.len(), 0);
    }

    #[test]
    fn communicator_close_has_equal_insets_after_nonuniform_scaling() {
        let (width, footer) = communicator_frame(&Rect(8, 5, 950, 528), &Rect(800, 491, 146, 36), 0.75, 1.25);
        let bottom = (533. - 491. - 36.) * 1.25;
        assert_eq!(width - (800. + 146. - 8.) * 0.75, bottom);
        assert_eq!(footer - bottom - 36. * 1.25, bottom);
    }

    #[test]
    fn hud_text_scales_in_logical_points_only_on_large_displays() {
        assert_eq!(hud_reading_scale(860., 600.), 1.);
        assert_eq!(hud_reading_scale(1280., 800.), 1.);
        assert!((1.3..1.4).contains(&hud_reading_scale(2560., 1440.)));
        assert_eq!(hud_reading_scale(3840., 2160.), 1.5);
    }

    #[test]
    fn compact_roster_scales_with_occupied_rows_and_keeps_close_in_header() {
        for (w, h, scale) in [(1280., 800., 0.5), (800., 480., 1.), (1920., 1080., 1.5), (3840., 2160., 1.)] {
            let mut previous = 0;
            for rows in 1..=8 {
                let (panel, close) = roster_geometry((8, 4), w, h, rows, scale, scale);
                assert!(panel.3 > previous);
                assert!(((panel.0 + panel.2) as f32 * scale) < w);
                assert!(((panel.1 + panel.3) as f32 * scale) < h);
                assert!((panel.2 - close.0 - close.2 - close.1).abs() <= 1);
                assert!(close.1 + close.3 < panel.3);
                previous = panel.3;
            }
        }
    }

    #[test]
    fn roster_uses_visible_slot_order_and_keeps_live_controls_with_wnd() {
        fn child(parent: &mut GameWindow, name: &str, text: &str) -> Rc<RefCell<GameWindow>> {
            let mut win = GameWindow::new();
            win.set_name(&format!("Diplomacy.wnd:{name}"));
            win.set_status(WindowStatus::ENABLED);
            win.instance_data_mut().text = text.into();
            let node = Rc::new(RefCell::new(win));
            parent.children_mut().push(node.clone());
            node
        }
        let mut root = GameWindow::new();
        root.set_name("Diplomacy.wnd:Parent");
        let close = child(&mut root, "ButtonHide", "Exit");
        close.borrow_mut().set_position(501, 370).unwrap();
        let solo = child(&mut root, "SoloParent", "");
        let history = child(&mut solo.borrow_mut(), "ListboxSolo", "");
        let mut list = game_client::gui::gadgets::ListBox::new(1, 0, 0, 480, 60);
        list.add_item("Objective 1\nReach the base.\nProtect the convoy.");
        list.add_item("Reinforcements have arrived.");
        history.borrow_mut().set_widget(WindowWidget::ListBox(list));
        let briefing = MissionBriefing::read(&root).unwrap();
        assert!(MissionBriefing::is_order(&briefing.entries[0]));
        assert!(MissionBriefing::is_order("Ziel 2:\nBasis sichern"));
        assert!(!MissionBriefing::is_order("U.S. Naval Base\nNorthern Europe"));
        assert!(!MissionBriefing::is_order(&briefing.entries[1]));
        assert_eq!(briefing.entries[0].lines().count(), 3);
        assert_eq!(briefing.entries[1], "Reinforcements have arrived.");
        solo.borrow_mut().set_status(WindowStatus::HIDDEN);
        assert!(MissionBriefing::read(&root).is_none());
        let body = child(&mut root, "InGameParent", "");
        {
            let mut body = body.borrow_mut();
            child(&mut body, "StaticTextPlayer4", "MISSING: 'GUI:Monkey'");
            child(&mut body, "StaticTextPlayer2", "CPU");
            child(&mut body, "StaticTextPlayer1", "Stale").borrow_mut().set_status(WindowStatus::HIDDEN);
            child(&mut body, "StaticTextPlayer0", "Player").borrow_mut().set_enabled_text_colors(0xffabcdef, 0);
            child(&mut body, "StaticTextSideTitle", "Exército");
            child(&mut body, "StaticTextTeam2", "CPU");
        }
        let roster = MatchRoster::read(&root).unwrap();
        assert_eq!(roster.rows.len(), 2);
        assert_eq!(roster.rows[0].fields[0], "Player");
        assert_eq!(roster.rows[0].color, 0xabcdef);
        assert_eq!(roster.rows[1].fields[2], "CPU");
        assert_eq!(roster.headings[1], "Exército");
        assert_eq!((roster.close.0, roster.close.1), (501, 370));
        let mute = child(&mut body.borrow_mut(), "ButtonMute2", "");
        assert!(MatchRoster::read(&root).is_none());
        mute.borrow_mut().set_status(WindowStatus::HIDDEN);
        body.borrow_mut().set_status(WindowStatus::HIDDEN);
        assert!(MatchRoster::read(&root).is_none());
    }

    #[test]
    fn hidden_parent_and_unbound_command_stay_out_of_overlay() {
        let mut root = GameWindow::new();
        let mut cash = GameWindow::new();
        cash.set_name("ControlBar.wnd:MoneyDisplay");
        cash.set_id(17);
        cash.instance_data_mut().text = "$ 9000".into();
        root.children_mut().push(Rc::new(RefCell::new(cash)));
        root.set_name("ControlBar.wnd:ButtonCommand01");
        root.set_status(WindowStatus::HIDDEN);
        let mut hud = Hud::default();
        hud.visit(&root, &str::to_owned, &mut |_| panic!("unexpected lookup"));
        assert!(hud.delegated.is_empty());
        root.clear_status(WindowStatus::HIDDEN);
        hud.visit(&root, &str::to_owned, &mut |_| panic!("unexpected lookup"));
        assert_eq!(hud.delegated, [17]);
        assert_eq!(hud.cash.unwrap().1, "$ 9000");
    }
}
