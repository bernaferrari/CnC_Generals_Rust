//! Paint live WND controls without replacing their hit targets or command callbacks.
use super::{CnCGameEngine, GameState, GameWindow, WindowStatus, WindowWidget};
use game_client::gui::{control_bar::CommandButton, game_window::WindowState};
use gpui_kit::{Div, FontWeight, ObjectFit, Window, div, img, prelude::*, px, rgb, rgba};
use std::path::PathBuf;

#[derive(Default, PartialEq)]
pub(crate) struct Hud {
    pub(crate) delegated: Vec<i32>,
    size: (i32, i32),
    icons: Vec<Icon>,
    cash: Option<(Rect, String)>,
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
    image: PathBuf,
    border: u32,
    hot: bool,
    pressed: bool,
    disabled: bool,
}

#[derive(Default, PartialEq)]
struct Tip {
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
        let mut hud = Hud::default();
        if visible && self.current_state == GameState::InGame && !host.classic_buttons {
            host.ensure_art_cache();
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
                        let cache = host.menu_artwork.as_mut()?;
                        super::export_image(
                            &cache.directory,
                            &mut cache.images,
                            client,
                            &self.game_logic.world_services,
                            &self.application_assets,
                            host.user_data_root.as_deref(),
                            name,
                            false,
                        )
                    };
                    for root in manager.get_window_list() {
                        hud.visit(&root.borrow(), &mut resolve);
                    }
                });
        }
        if host.hud == hud {
            return false;
        }
        host.hud = hud;
        true
    }
}

impl Hud {
    fn visit(&mut self, win: &GameWindow, resolve: &mut impl FnMut(&str) -> Option<PathBuf>) {
        if win.is_hidden() {
            return;
        }
        match win.get_name() {
            "ControlBarPopupDescription.wnd:Parent" => {
                let mut tip = Tip::default();
                tip.read(win);
                if !tip.name.is_empty() || !tip.body.is_empty() {
                    let Rect(_, y, _, h) = Rect::from_window(win);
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
            name if name.starts_with("ControlBar.wnd:ButtonCommand") => {
                // Timers, flashing hints and composite upgrades still need W3D's custom draw.
                if let Some(cmd) = win.get_user_data::<CommandButton>()
                    && !cmd.button_image.is_empty()
                    && cmd.flash_count <= 0
                    && let Some(WindowWidget::PushButton(button)) = win.widget()
                    && button.clock_request().is_none()
                    && button.style().overlay_image.is_none()
                    && !win.get_status().contains(WindowStatus::NOT_READY)
                    && let Some(image) = resolve(&cmd.button_image)
                {
                    let state = win.instance_data().state;
                    let color = button.style().border_color;
                    self.icons.push(Icon {
                        bounds: Rect::from_window(win),
                        image,
                        border: if button.style().draw_border {
                            u32::from_be_bytes([0, color.r, color.g, color.b])
                        } else {
                            0x758797
                        },
                        hot: state.contains(WindowState::HILITED),
                        pressed: button.is_pressed() || state.contains(WindowState::SELECTED),
                        disabled: !win.is_enabled() || state.contains(WindowState::DISABLED),
                    });
                    self.delegated.push(win.get_id());
                }
            }
            _ => {}
        }
        for child in win.children() {
            self.visit(&child.borrow(), resolve);
        }
    }

    pub(crate) fn render(&self, window: &Window) -> Option<Div> {
        if self.delegated.is_empty() {
            return None;
        }
        let w: f32 = window.viewport_size().width.into();
        let h: f32 = window.viewport_size().height.into();
        let sx = w / self.size.0 as f32;
        let sy = h / self.size.1 as f32;
        let mut layer = div().absolute().inset_0().overflow_hidden();
        for icon in &self.icons {
            let focus = icon.hot && !icon.disabled;
            let wash = if icon.disabled {
                0x08111ccc
            } else if icon.pressed {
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
            let bottom = (h - tip.bottom_edge as f32 * sy).clamp(12., (h * 0.48).max(12.));
            layer = layer.child(
                div()
                    .absolute()
                    .left(px(12.))
                    .bottom(px(bottom))
                    .w(px((w - 24.).clamp(1., 328.)))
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
                            .child(tip.name.clone())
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
    fn read(&mut self, win: &GameWindow) {
        if win.is_hidden() {
            return;
        }
        let text = win.get_text().trim();
        match win.get_name() {
            "ControlBarPopupDescription.wnd:StaticTextName" => self.name = text.replace('&', ""),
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
