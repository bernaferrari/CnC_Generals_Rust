//! What the match draws over the battlefield besides the docked panels: the
//! outcome banner, building placement, the pointer ring and the briefing card.
use super::{CnCGameEngine, GameState};
use gpui_kit::{
    Div, FontWeight, ObjectFit, RenderImage, Window, div, img, prelude::*, px, relative, rgb, rgba,
};
use std::{collections::HashMap, sync::Arc};

mod banner;
pub(super) mod damage;
mod native_briefing;
mod placement;
mod squads;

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
    /// Artwork already decoded for the current match.
    pub(super) fn resident(&self, name: &str) -> Option<Artwork> {
        self.images.get(name)?.clone()
    }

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
        let image = super::crop_menu_artwork(source, page).map(gpui_image);
        self.images.insert(name.to_owned(), image.clone());
        image
    }
}

#[derive(Default, PartialEq)]
pub(crate) struct Hud {
    /// Repaint for every simulation frame and when the briefing opens.
    shown: Option<(u32, bool)>,
    briefing: Option<native_briefing::NativeBriefing>,
    outcome: Option<banner::Banner>,
    pointer_radius: f32,
    placement: Option<placement::PlacementHint>,
    tactical_view: Option<crate::presentation_frame::camera::viewport::TacticalViewport>,
    /// Share of the window's height under the docked panels, which lie over
    /// the battlefield rather than beside it.
    panel_share: f32,
}

/// The card's width and footer height that leave its close button equal insets.
fn communicator_frame(bounds: &Rect, close: &Rect) -> (f32, f32) {
    let inset = ((bounds.1 + bounds.3 - close.1 - close.3) as f32).max(0.);
    let width = (close.0 + close.2 - bounds.0) as f32 + inset;
    (width, close.3 as f32 + 2. * inset)
}

/// Translated briefing entries. One entry may hold a heading and several lines
/// of orders.
#[derive(PartialEq)]
struct MissionBriefing {
    bounds: Rect,
    close: Rect,
    entries: Vec<String>,
    title: String,
    emblem: Option<Artwork>,
}

impl MissionBriefing {
    // Scripts supply translated captions without an objective flag.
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

    fn paint(&self, layer: Div) -> Div {
        use gpui_kit::{component::scroll::ScrollableElement, linear_color_stop, linear_gradient};
        let height = self.bounds.3 as f32;
        let (width, footer) = communicator_frame(&self.bounds, &self.close);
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
        let panel = self.bounds.layer().w(px(width)).flex().flex_col().overflow_hidden()
            .bg(rgba(0x0c1d2ff5)).text_color(rgb(0xf3f7fc)).border_1().border_color(rgb(0x526f8a))
            .on_scroll_wheel(|_, _, cx| cx.stop_propagation())
            .child(heading).child(body)
            .child(div().h(px(footer)).flex_shrink_0().bg(rgb(0x0a1726))
                .border_t_1().border_color(rgb(0x30455a)));
        let close = self.close.layer().flex().items_center().justify_center()
            .bg(rgb(0xf3bf69)).text_color(rgb(0x091829)).font_weight(FontWeight::BOLD)
            .text_size(px(15. * unit)).child("CLOSE");
        layer.child(panel).child(close)
    }
}

/// Diplomacy.cpp decides the order and visibility of occupied slots.
#[derive(PartialEq)]
struct MatchRoster {
    bounds: Rect,
    close: Rect,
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
    fn paint(&self, layer: Div) -> Div {
        use gpui_kit::{linear_color_stop, linear_gradient};
        let title = ((self.close.1 - self.bounds.1) * 2 + self.close.3) as f32;
        let row = (self.bounds.3 as f32 - title - 2.) / self.rows.len() as f32;
        let unit = (row / 62.).min(self.bounds.2 as f32 / 408.).clamp(0.7, 1.5);
        let pad = px(17. * unit);
        let panel = self.bounds.layer().flex().flex_col().overflow_hidden()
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
        layer.child(panel).child(self.close.layer().flex().items_center().justify_center()
            .rounded_sm().text_size(px(22. * unit)).text_color(rgb(0xb4cada)).child("×"))
    }
}

// GPUI already accounts for Retina backing scale. Grow labels more slowly
// than the artwork on large logical viewports.
fn hud_reading_scale(width: f32, height: f32) -> f32 {
    (width / 1280.).min(height / 800.).sqrt().clamp(1., 1.5)
}

// A full eight-player game keeps the row height of a duel on this display.
fn roster_geometry(width: f32, height: f32, rows: usize) -> (Rect, Rect) {
    let unit = ((height - 32.) / (48. + 8. * 62.))
        .min((width - 32.) / 424.).clamp(0.6, hud_reading_scale(width, height));
    let at = |v: f32| (v * unit).round() as i32;
    (Rect(0, 0, at(424.), at(48. + rows as f32 * 62.)),
     Rect(at(424.) - at(8.) - at(32.), at(8.), at(32.), at(32.)))
}

#[derive(Clone, Debug, PartialEq)]
struct Rect(i32, i32, i32, i32);
impl Rect {
    fn layer(&self) -> Div {
        div()
            .absolute()
            .left(px(self.0 as f32))
            .top(px(self.1 as f32))
            .w(px(self.2 as f32))
            .h(px(self.3 as f32))
    }
}

impl CnCGameEngine {
    pub(in crate::cnc_game_engine) fn promotion_artwork(&mut self, name: &str, can_decode: &mut bool) -> Option<Artwork> {
        // The native controls can repaint independently of update_gpui_hud.
        // Serve resident art and retry a new atlas once its file owner returns.
        let world = self.game_logic.try_host();
        let can_decode = world.map(|_| can_decode);
        self.application.gpui_menu.as_mut()?.hud_art.resolve(name, &self.control.game_client, can_decode, |filename| {
            gamelogic::system::engine_stores::with_world_services(&world?.services.world_services, || {
                game_client::display::image::load_image_from_engine_filesystem(filename).ok()
            }).or_else(|| super::decode_menu_page(filename, &self.application.application_assets))
        })
    }

    pub(crate) fn update_gpui_hud(&mut self, visible: bool, window: &mut Window) -> bool {
        let active = visible
            && matches!(self.transition.current_state, GameState::InGame | GameState::Victory | GameState::Defeat)
            && self.application.gpui_menu.is_some();
        if active && self.game_logic.is_simulating() {
            // Repaint the current overlay. Camera and artwork keep the
            // published bindings until the next completed tick.
            return false;
        }
        let rows = active && self.orders.pending_structure_placement.is_some() && self.row_gesture_available();
        let pointer_radius = match self.modern_setting("ModernCursor", 0) {
            1 => 15.,
            2 => 24.,
            _ => 0.,
        };
        let diplomacy = if active && self.control.game_client.diplomacy().is_active() {
            self.receiving_diplomacy_world_facts().ok()
        } else {
            None
        };
        let Some(host) = self.application.gpui_menu.as_mut() else {
            return false;
        };
        // A restored match can bind the same names to different atlas pages.
        if host.hud_art.world_epoch != self.render.host_direct_visual_world_epoch {
            host.hud_art.world_epoch = self.render.host_direct_visual_world_epoch;
            host.hud_art.page = None;
            host.hud_art.pending_image = None;
            for art in host.hud_art.images.drain().filter_map(|(_, art)| art) {
                let _ = window.drop_image(art);
            }
        }
        let mut hud = Hud::default();
        let mut art_ready = false;
        if active {
            let bar = &self.control.control_bar;
            let client = &self.control.game_client;
            let world = &self.game_logic;
            hud.tactical_view = Some(world.view.session_view.camera.viewport);
            hud.shown = self.last_presentation_frame.as_ref()
                .map(|frame| (frame.frame.0, client.diplomacy().is_active()));
            if !world.cinematic_letterbox() {
                hud.pointer_radius = pointer_radius;
            }
            let mut can_decode = true;
            client.ui_owner().with_manager(|manager| {
                let (width, height) = manager.screen_size();
                if !bar.native_side() {
                    hud.panel_share = bar.native_panel_height(width as f32) / height.max(1) as f32;
                }
                let pending_image = host.hud_art.pending_image.take();
                let mut resolve = |name: &str| {
                    host.hud_art.resolve(name, client, Some(&mut can_decode), |filename| {
                        gamelogic::system::engine_stores::with_world_services(&world.services.world_services, || {
                            game_client::display::image::load_image_from_engine_filesystem(filename).ok()
                        }).or_else(|| super::decode_menu_page(filename, &self.application.application_assets))
                    })
                };
                if let Some(name) = pending_image {
                    art_ready = resolve(&name).is_some();
                }
                if let Some(facts) = diplomacy {
                    hud.briefing = Some(native_briefing::capture(
                        world.host(), client, manager, facts, window, &mut resolve,
                    ));
                }
                resolve(HERO_RETICLE);
                hud.outcome = banner::Banner::read(manager);
                if hud.outcome.is_none() && host.modern_camera
                    && let Some(preview) = self.orders.pending_structure_placement.as_ref()
                {
                    let mut hint = placement::PlacementHint::read(
                        preview.preview_code, preview.anchor.is_some(), |key| manager.fetch_game_text(key),
                    );
                    if rows {
                        hint.show_row_controls(preview);
                    }
                    hud.placement = Some(hint);
                }
            });
        }
        let changed = host.hud != hud;
        if changed {
            host.hud = hud;
        }
        changed || art_ready
    }
}

/// Radar artwork for heroes (W3DRadar::drawIcons).
pub(super) const HERO_RETICLE: &str = "HeroReticle";

impl Hud {
    pub(super) fn is_empty(&self) -> bool {
        self.outcome.is_none() && self.placement.is_none() && self.pointer_radius <= 0.
    }

    pub(super) fn paint(&self, mut layer: Div, window: &Window) -> Div {
        layer = self.paint_placement(layer, window);
        if let Some(banner) = &self.outcome {
            layer = banner.paint(layer);
        }
        self.paint_pointer(layer, window)
    }

    fn paint_pointer(&self, layer: Div, window: &Window) -> Div {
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
}

#[cfg(test)]
mod tests;
