//! Paint live WND controls without replacing their hit targets or command callbacks.
use super::{CnCGameEngine, GameState, GameWindow, WindowStatus, WindowWidget};
use game_client::gui::gadgets::button::ClockMode;
use game_client::gui::{control_bar::CommandButton, game_window::WindowState};
use gpui_kit::{Div, FontWeight, ObjectFit, Window, div, img, prelude::*, px, rgb, rgba};
use gpui_kit::{RenderImage, relative};
use std::{collections::HashMap, sync::Arc};

type Artwork = Arc<RenderImage>;

/// Reuse the last decoded atlas across adjacent cameos. Only the small cropped
/// images survive page changes, and the render path never writes temporary PNGs.
#[derive(Default)]
pub(super) struct HudArt {
    page: Option<(String, image::DynamicImage)>,
    images: HashMap<String, Option<Artwork>>,
}

fn gpui_image(image: image::DynamicImage) -> Artwork {
    let mut bgra = image.into_rgba8();
    for pixel in bgra.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Arc::new(RenderImage::new([image::Frame::new(bgra)]))
}

impl HudArt {
    fn resolve(
        &mut self,
        name: &str,
        client: &game_client::core::GameClient,
        can_decode: &mut bool,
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
                // Leave unfamiliar controls with WND while warming one atlas per frame.
                if !*can_decode {
                    return None;
                }
                *can_decode = false;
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
    pub(crate) delegated: Vec<i32>,
    size: (i32, i32),
    icons: Vec<Icon>,
    production: Option<(Rect, u8)>,
    cash: Option<(Rect, String)>,
    status: Vec<(Rect, String)>,
    tip: Option<Tip>,
}

#[derive(PartialEq)]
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

#[derive(PartialEq)]
struct Icon {
    bounds: Rect,
    image: Artwork,
    overlay: Option<Artwork>,
    border: u32,
    hot: bool,
    pressed: bool,
}

#[derive(Default, PartialEq)]
struct Tip {
    x: i32,
    width: i32,
    bottom_edge: i32,
    name: String,
    cost: String,
    body: String,
}

impl CnCGameEngine {
    pub(crate) fn update_gpui_hud(&mut self, visible: bool) -> bool {
        let Some(host) = self.gpui_menu.as_mut() else {
            return false;
        };
        // Keep two sets of buffers so unchanged frames need no new icon or ID arrays.
        let mut hud = std::mem::take(&mut host.hud_scratch);
        if visible && self.current_state == GameState::InGame && host.hud_enabled {
            let mut can_decode = true;
            let client = &self.game_client;
            client
                .window_manager_owner_ref()
                .with_manager_ref(|manager| {
                    if manager.modal_window().is_some() {
                        return;
                    }
                    hud.size = manager.screen_size();
                    if hud.size.0 <= 0 || hud.size.1 <= 0 {
                        return;
                    }
                    let mut resolve = |name: &str| {
                        host.hud_art.resolve(name,client,&mut can_decode,|filename| {
                            gamelogic::system::engine_stores::with_world_services(&self.game_logic.world_services, || {
                                game_client::display::image::load_image_from_engine_filesystem(filename).ok()
                            }).or_else(||super::decode_menu_page(filename,&self.application_assets))
                        })
                    };
                    for root in manager.get_window_list() {
                        hud.visit(&root.borrow(), &mut resolve);
                    }
                });
        }
        let changed = host.hud != hud;
        if changed {
            std::mem::swap(&mut host.hud, &mut hud);
        }
        hud.icons.clear();
        hud.delegated.clear();
        hud.status.clear();
        host.hud_scratch = Hud {
            icons: hud.icons,
            delegated: hud.delegated,
            status: hud.status,
            ..Hud::default()
        };
        changed
    }
}

impl Hud {
    fn visit(&mut self, win: &GameWindow, resolve: &mut impl FnMut(&str) -> Option<Artwork>) {
        if win.is_hidden() {
            return;
        }
        match win.get_name() {
            "ControlBarPopupDescription.wnd:Parent" => {
                let mut tip = Tip::default();
                tip.read(win);
                if !tip.name.is_empty() || !tip.body.is_empty() {
                    let Rect(x, y, width, h) = Rect::from_window(win);
                    tip.x = x;
                    tip.width = width;
                    tip.bottom_edge = y + h;
                    self.tip = Some(tip);
                    self.delegated.push(win.get_id());
                    return;
                }
            }
            "ControlBar.wnd:MoneyDisplay" if !win.get_text().is_empty() => {
                self.cash = Some((Rect::from_window(win), win.get_text().to_owned()));
                self.delegated.push(win.get_id());
            }
            "ControlBar.wnd:UnderConstructionDesc" | "ControlBar.wnd:OCLTimerStaticText"
                if !win.get_text().trim().is_empty() =>
            {
                self.status
                    .push((Rect::from_window(win), win.get_text().to_owned()));
                self.delegated.push(win.get_id());
            }
            name if name.starts_with("ControlBar.wnd:ButtonCommand")
                || name.starts_with("ControlBar.wnd:ButtonQueue") =>
            {
                self.project_button(win, resolve);
            }
            _ => {}
        }
        for child in win.children() {
            self.visit(&child.borrow(), resolve);
        }
    }

    fn project_button(
        &mut self,
        win: &GameWindow,
        resolve: &mut impl FnMut(&str) -> Option<Artwork>,
    ) {
        let Some(cmd) = win.get_user_data::<CommandButton>() else {
            return;
        };
        let Some(WindowWidget::PushButton(button)) = win.widget() else {
            return;
        };
        let state = win.instance_data().state;
        let status = win.get_status();
        // W3DPushButton.cpp distinguishes disabled grayscale, ALWAYS_COLOR,
        // NOT_READY, flashes and individual state banks. Keep those draws native.
        if cmd.flash_count > 0
            || !win.is_enabled()
            || state.contains(WindowState::DISABLED)
            || !status.contains(WindowStatus::USE_OVERLAY_STATES)
            || status.intersects(
                WindowStatus::FLASHING | WindowStatus::SEE_THRU | WindowStatus::NOT_READY,
            )
            || win
                .children()
                .iter()
                .any(|child| !child.borrow().is_hidden())
        {
            return;
        }
        let style = button.style();
        if style.clock_mode != ClockMode::None {
            // ControlBarCommand.cpp:771. The WND draw must consume the one-shot
            // clock. Mirror its actual percentage on the queue's lower edge.
            if win.get_name() == "ControlBar.wnd:ButtonQueue01"
                && style.clock_mode == ClockMode::Inverse
            {
                self.production = Some((Rect::from_window(win), style.clock_progress.min(100)));
            }
            return;
        }
        let image_name = win.instance_data().enabled_draw_data[0]
            .image
            .as_ref()
            .map(|image| image.name.as_str())
            .unwrap_or(&cmd.button_image);
        if image_name.is_empty() {
            return;
        }
        let Some(image) = resolve(image_name) else {
            return;
        };
        let overlay = if let Some(name) = style.overlay_image.as_deref() {
            let Some(image) = resolve(name) else { return };
            Some(image)
        } else {
            None
        };
        let color = style.border_color;
        self.icons.push(Icon {
            bounds: Rect::from_window(win),
            image,
            overlay,
            border: if style.draw_border {
                u32::from_be_bytes([0, color.r, color.g, color.b])
            } else {
                0x758797
            },
            hot: state.contains(WindowState::HILITED),
            pressed: button.is_pressed() || state.contains(WindowState::SELECTED),
        });
        self.delegated.push(win.get_id());
    }

    pub(crate) fn render(&self, window: &Window) -> Option<Div> {
        if self.delegated.is_empty() && self.production.is_none() {
            return None;
        }
        let w: f32 = window.viewport_size().width.into();
        let h: f32 = window.viewport_size().height.into();
        let sx = w / self.size.0 as f32;
        let sy = h / self.size.1 as f32;
        let mut layer = div().absolute().inset_0().overflow_hidden();
        for icon in &self.icons {
            let focus = icon.hot;
            let wash = if icon.pressed {
                0x07142180
            } else if focus {
                0xffd89c20
            } else {
                0
            };
            layer = layer.child(
                icon.bounds
                    .layer(sx, sy)
                    .overflow_hidden()
                    .bg(rgb(0x08111a))
                    .border_1()
                    .border_color(rgb(if focus { 0xffd38a } else { icon.border }))
                    .child(
                        img(icon.image.clone())
                            .size_full()
                            .object_fit(ObjectFit::Fill),
                    )
                    .children(icon.overlay.iter().map(|art| {
                        img(art.clone())
                            .absolute()
                            .inset_0()
                            .size_full()
                            .object_fit(ObjectFit::Fill)
                    }))
                    .child(div().absolute().inset_0().bg(rgba(wash)))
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
            );
        }
        if let Some((bounds, percent)) = &self.production {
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
        for (bounds, text) in &self.status {
            layer = layer.child(
                bounds
                    .layer(sx, sy)
                    .flex()
                    .items_center()
                    .justify_center()
                    .overflow_hidden()
                    .text_center()
                    .text_size(px((bounds.3 as f32 * sy * 0.65).clamp(10., 14.)))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(0xe5f3fc))
                    .child(text.clone()),
            );
        }
        if let Some((bounds, text)) = &self.cash {
            layer = layer.child(
                bounds
                    .layer(sx, sy)
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(0xffe1a8))
                    .child(text.clone()),
            );
        }
        if let Some(tip) = &self.tip {
            let bottom = (h - tip.bottom_edge as f32 * sy).clamp(12., (h - 90.).max(12.));
            let width = (w - 24.).clamp(1., 328.);
            let left = tip.left(sx, width).min((w - width - 12.).max(0.));
            layer = layer.child(
                div()
                    .absolute()
                    .left(px(left))
                    .bottom(px(bottom))
                    .w(px(width))
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .bg(rgba(0x0b131df7))
                    .border_1()
                    .border_color(rgb(0x465665))
                    .rounded(px(6.))
                    .px(px(14.))
                    .py(px(12.))
                    .shadow_lg()
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .items_center()
                            .gap(px(8.))
                            .text_size(px(15.))
                            .line_height(px(19.))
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
                                .text_size(px(13.))
                                .line_height(px(18.))
                                .text_color(rgb(0xc5d1dd))
                                .child(tip.body.clone()),
                        )
                    }),
            );
        }
        Some(layer)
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

    #[test]
    fn queue_progress_keeps_the_native_clock_and_never_consumes_it() {
        let mut win = queue_slot();
        if let Some(WindowWidget::PushButton(button)) = win.widget_mut() {
            button.set_inverse_clock(37, game_client::gui::gadgets::Color::rgba(0, 0, 0, 128));
        }
        let mut hud = Hud::default();
        hud.visit(&win, &mut |_| panic!("clock must stay native"));
        assert_eq!(hud.production.unwrap().1, 37);
        assert!(hud.delegated.is_empty());
        let Some(WindowWidget::PushButton(button)) = win.widget() else {
            panic!()
        };
        assert_eq!(button.clock_request().unwrap().1, 37);
    }

    #[test]
    fn queue_uses_live_art_and_leaves_special_draw_states_to_wnd() {
        let mut win = queue_slot();
        let mut hud = Hud::default();
        for flag in [
            WindowStatus::FLASHING,
            WindowStatus::NOT_READY,
            WindowStatus::SEE_THRU,
        ] {
            win.set_status(flag);
            hud.visit(&win, &mut |_| panic!("special draw must stay native"));
            win.clear_status(flag);
        }
        win.clear_status(WindowStatus::ENABLED);
        hud.visit(&win, &mut |_| panic!("disabled draw must stay native"));
        win.set_status(WindowStatus::ENABLED);
        hud.visit(&win, &mut |_| None);
        assert!(hud.delegated.is_empty());
        win.instance_data_mut().enabled_draw_data[0].image =
            Some(game_client::gui::game_window::Image {
                name: "Updated".into(),
                width: 1,
                height: 1,
            });
        hud.visit(&win, &mut |name| {
            assert_eq!(name, "Updated");
            Some(gpui_image(image::DynamicImage::ImageRgba8(
                image::RgbaImage::from_pixel(1, 1, image::Rgba([1, 2, 3, 4])),
            )))
        });
        assert_eq!(hud.delegated, [91]);
        assert_eq!(hud.icons[0].image.as_bytes(0).unwrap(), &[3, 2, 1, 4]);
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
        hud.visit(&popup, &mut |_| None);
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
        hud.visit(&popup, &mut |_| None);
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
    fn construction_and_timer_follow_localized_wnd_text() {
        for name in [
            "ControlBar.wnd:UnderConstructionDesc",
            "ControlBar.wnd:OCLTimerStaticText",
        ] {
            let mut label = GameWindow::new();
            label.set_name(name);
            label.set_id(23);
            let mut hud = Hud::default();
            hud.visit(&label, &mut |_| None);
            assert!(hud.delegated.is_empty());
            label.instance_data_mut().text = "Construção 42%".into();
            hud.visit(&label, &mut |_| None);
            assert_eq!(hud.delegated, [23]);
            assert_eq!(hud.status[0].1, "Construção 42%");
        }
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
        hud.visit(&root, &mut |_| panic!("unexpected lookup"));
        assert!(hud.delegated.is_empty());
        root.clear_status(WindowStatus::HIDDEN);
        hud.visit(&root, &mut |_| panic!("unexpected lookup"));
        assert_eq!(hud.delegated, [17]);
        assert_eq!(hud.cash.unwrap().1, "$ 9000");
    }
}
