//! Read a complete, immutable panel before taking over its paint slot.
//! WND owns visibility, focus, localization, hit testing and callbacks.
//! Unknown visible children or unavailable artwork keep the whole original
//! draw, so a partially decoded panel never swallows a working control.
use super::*;
use game_client::gui::window_manager::WindowManager;

#[derive(PartialEq)]
pub(super) struct Panel {
    pub(super) id: i32,
    bounds: Rect,
    content: Content,
}

#[derive(PartialEq)]
enum Content {
    Banner(Rect, Artwork),
    Notice(Label, Action),
    Promotions(Promotions),
}

#[derive(PartialEq)]
struct Label {
    bounds: Rect,
    value: String,
    color: u32,
    size: i32,
}

impl Label {
    fn read(win: &GameWindow, manager: &WindowManager) -> Option<Self> {
        let text = win.get_text().trim();
        let value = if text.is_empty() {
            let key = win.get_text_label();
            if key.is_empty() {
                return None;
            }
            manager.fetch_game_text(key)
        } else {
            text.to_owned()
        };
        if value.is_empty() || value.starts_with("MISSING:") {
            return None;
        }
        Some(Self {
            bounds: Rect::from_window(win),
            value,
            color: win.get_enabled_text_color() & 0xffffff,
            size: win.get_font().map_or(12, |font| font.size),
        })
    }

    fn centered(&self, sx: f32, sy: f32, font: f32, color: u32) -> Div {
        self.bounds
            .layer(sx, sy)
            .flex()
            .items_center()
            .justify_center()
            .overflow_hidden()
            .text_size(px(font))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(color))
            .child(div().min_w_0().truncate().child(self.value.clone()))
    }
}

#[derive(PartialEq)]
struct Action {
    label: Label,
    state: WindowState,
    enabled: bool,
}

impl Action {
    fn read(win: &GameWindow, manager: &WindowManager) -> Option<Self> {
        Some(Self {
            label: Label::read(win, manager)?,
            state: win.instance_data().state,
            enabled: win.is_enabled(),
        })
    }

    fn paint(&self, sx: f32, sy: f32) -> Div {
        let fill = if !self.enabled {
            0x738091
        } else if self.state.contains(WindowState::SELECTED) {
            0xc58e40
        } else if self.state.contains(WindowState::HILITED) {
            0xffdc95
        } else {
            0xf3bf69
        };
        let height = self.label.bounds.3 as f32 * sy;
        self.label
            .centered(sx, sy, (height * 0.48).clamp(10., 18.), 0x0c1926)
            .rounded_sm()
            .bg(rgb(fill))
    }
}

#[derive(PartialEq)]
struct Promotions {
    title: Label,
    points: Label,
    points_caption: String,
    emblem: Option<Artwork>,
    experience: Option<(Rect, f32)>,
    ranks: Vec<Label>,
    icons: Vec<Icon>,
    close: Action,
}

fn visible(win: &GameWindow) -> bool {
    !win.is_hidden() && !win.get_status().contains(WindowStatus::SEE_THRU)
}

impl Promotions {
    fn read(
        root: &GameWindow,
        manager: &WindowManager,
        resolve: &mut impl FnMut(&str) -> Option<Artwork>,
    ) -> Option<Self> {
        let (mut title, mut points, mut experience, mut close) = (None, None, None, None);
        let mut ranks = Vec::new();
        let mut icons = Vec::new();
        for child in root.children().iter().rev() {
            let win = child.borrow();
            if !visible(&win) {
                continue;
            }
            if !win.children().is_empty() || win.instance_data().video_buffer.is_some() {
                return None;
            }
            match win.get_name().strip_prefix("GeneralsExpPoints.wnd:")? {
                "StaticTextTitle" => title = Some(Label::read(&win, manager)?),
                "StaticTextRankPointsAvailable" => points = Some(Label::read(&win, manager)?),
                "ButtonExit" => close = Some(Action::read(&win, manager)?),
                "ProgressBarExperience" => {
                    let Some(WindowWidget::ProgressBar(bar)) = win.widget() else {
                        return None;
                    };
                    experience = Some((
                        Rect::from_window(&win),
                        bar.percentage().clamp(0., 100.) / 100.,
                    ));
                }
                "" => {
                    if let Some(label) = Label::read(&win, manager) {
                        ranks.push(label);
                    }
                }
                name if name.starts_with("ButtonRank") => {
                    let icon = Icon::read(&win, &|key| manager.fetch_game_text(key), resolve)?;
                    // An active clock must be consumed at the button's own draw.
                    if icon.clock.is_some() {
                        return None;
                    }
                    icons.push(icon);
                }
                _ => return None,
            }
        }
        if ranks.is_empty() || icons.is_empty() {
            return None;
        }
        Some(Self {
            title: title?,
            points: points?,
            points_caption: manager.fetch_game_text("GUI:RemainingSkillPoints"),
            emblem: None,
            experience,
            ranks,
            icons,
            close: close?,
        })
    }

    fn paint(&self, layer: Div, bounds: &Rect, sx: f32, sy: f32) -> Div {
        use gpui_kit::{linear_color_stop, linear_gradient};
        let unit = (bounds.2 as f32 * sx / 630.)
            .min(bounds.3 as f32 * sy / 550.)
            .clamp(0.75, 1.5);
        let mut layer = layer
            .child(
                bounds
                    .layer(sx, sy)
                    .rounded_md()
                    .border_1()
                    .border_color(rgb(0x587089))
                    .overflow_hidden()
                    .bg(linear_gradient(
                        180.,
                        linear_color_stop(rgb(0x172c42), 0.),
                        linear_color_stop(rgb(0x071421), 1.),
                    )),
            )
            .child(self.title.centered(sx, sy, 19. * unit, 0xf7f9fc))
            .when_some(self.emblem.clone(), |layer, emblem| {
                layer.child(
                    div()
                        .absolute()
                        .left(px(bounds.0 as f32 * sx + 26. * unit))
                        .top(px(bounds.1 as f32 * sy + 8. * unit))
                        .size(px(48. * unit))
                        .child(img(emblem).size_full().object_fit(ObjectFit::Contain)),
                )
            })
            .child(
                div()
                    .absolute()
                    .top(px(bounds.1 as f32 * sy))
                    .left(px((bounds.0 as f32 + bounds.2 as f32 * 0.74) * sx))
                    .w(px(bounds.2 as f32 * sx * 0.21))
                    .h(px(bounds.3 as f32 * sy * 0.125))
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(9. * unit))
                    .text_size(px(14. * unit))
                    .text_color(rgb(0xc1d3e5))
                    .when(!self.points_caption.starts_with("MISSING:"), |el| {
                        el.child(
                            div()
                                .min_w_0()
                                .truncate()
                                .child(self.points_caption.clone()),
                        )
                    })
                    .child(
                        div()
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .min_w(px(31. * unit))
                            .h(px(31. * unit))
                            .rounded_sm()
                            .bg(rgb(0x0a1727))
                            .border_1()
                            .border_color(rgb(0x916e41))
                            .font_weight(FontWeight::BOLD)
                            .text_size(px(17. * unit))
                            .text_color(rgb(0xffd28a))
                            .child(self.points.value.clone()),
                    ),
            );
        if let Some((rect, fraction)) = &self.experience {
            layer = layer.child(
                rect.layer(sx, sy)
                    .bg(rgb(0x06111c))
                    .rounded_sm()
                    .overflow_hidden()
                    .child(div().h_full().w(relative(*fraction)).bg(rgb(0xf3bf69))),
            );
        }
        for label in &self.ranks {
            layer = layer.child(
                label
                    .centered(sx, sy, 13. * unit, 0xc1d3e5)
                    .bg(rgba(0x213c55bc))
                    .border_b_1()
                    .border_color(rgb(0x385570)),
            );
        }
        for icon in &self.icons {
            layer = icon.paint(layer, sx, sy);
            // PurchaseScience uses disabled + ALWAYS_COLOR for acquired powers.
            if icon.dim {
                layer = layer.child(
                    icon.bounds
                        .layer(sx, sy)
                        .flex()
                        .justify_end()
                        .items_end()
                        .child(
                            div()
                                .size(px(18. * unit))
                                .bg(rgb(0xf3bf69))
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(13. * unit))
                                .text_color(rgb(0x0c1926))
                                .font_weight(FontWeight::BOLD)
                                .child("✓"),
                        ),
                );
            }
        }
        layer.child(self.close.paint(sx, sy))
    }
}

impl Panel {
    pub(super) fn read(
        root: &GameWindow,
        manager: &WindowManager,
        local_emblem: impl FnOnce() -> Option<&'static str>,
        resolve: &mut impl FnMut(&str) -> Option<Artwork>,
    ) -> Option<Self> {
        if !visible(root) || root.instance_data().video_buffer.is_some() {
            return None;
        }
        let content = match root.get_name() {
            "GeneralsExpPoints.wnd:GenExpParent" => {
                let mut view = Promotions::read(root, manager, resolve)?;
                view.emblem = local_emblem().and_then(resolve);
                Content::Promotions(view)
            }
            "InGamePopupMessage.wnd:InGamePopupMessageParent" => {
                if root.children().len() != 2 {
                    return None;
                }
                let message = root.find_child_window("InGamePopupMessage.wnd:StaticTextMessage")?;
                let button = root.find_child_window("InGamePopupMessage.wnd:ButtonOk")?;
                let (message, button) = (message.borrow(), button.borrow());
                if !visible(&message) || !visible(&button) {
                    return None;
                }
                Content::Notice(
                    Label::read(&message, manager)?,
                    Action::read(&button, manager)?,
                )
            }
            "Defeat.wnd:Defeat"
            | "LocalDefeat.wnd:"
            | "ObserverQuit.wnd:Defeat"
            | "Victorious.wnd:" => {
                let [child] = root.children() else {
                    return None;
                };
                let win = child.borrow();
                if !visible(&win)
                    || !win.children().is_empty()
                    || win.instance_data().video_buffer.is_some()
                {
                    return None;
                }
                let image = win.instance_data().enabled_draw_data[0].image.as_ref()?;
                Content::Banner(Rect::from_window(&win), resolve(&image.name)?)
            }
            _ => return None,
        };
        Some(Self {
            id: root.get_id(),
            bounds: Rect::from_window(root),
            content,
        })
    }

    pub(super) fn paint(&self, layer: Div, sx: f32, sy: f32) -> Div {
        match &self.content {
            Content::Promotions(view) => view.paint(layer, &self.bounds, sx, sy),
            Content::Banner(rect, art) => {
                let aspect = (rect.2 as f32 * sx).max(1.) / (rect.3 as f32 * sy).max(1.);
                layer
                    .child(
                        self.bounds
                            .layer(sx, sy)
                            .bg(rgb(0x081625))
                            .border_1()
                            .border_color(rgb(0x8499ad)),
                    )
                    .child(
                        rect.layer(sx, sy).child(
                            img(art.clone())
                                .size_full()
                                .aspect_ratio(aspect)
                                .object_fit(ObjectFit::Fill),
                        ),
                    )
            }
            Content::Notice(message, button) => layer
                .child(
                    self.bounds
                        .layer(sx, sy)
                        .bg(rgba(0x091829f5))
                        .border_1()
                        .border_color(rgb(0x506882))
                        .rounded_sm(),
                )
                .child(
                    message
                        .bounds
                        .layer(sx, sy)
                        .px(px(5.))
                        .overflow_hidden()
                        .flex()
                        .items_center()
                        .text_size(px(message.size as f32 * sy))
                        .line_height(px((message.size + 2) as f32 * sy))
                        .text_color(rgb(message.color))
                        .child(message.value.clone()),
                )
                .child(button.paint(sx, sy)),
        }
    }
}

#[cfg(test)]
pub(in crate::cnc_game_engine::gpui_menu_host) fn check_retail_panel(
    script: &std::path::Path,
    file: &str,
) {
    use game_client::gui::game_window::WindowEventEffects;
    let mut manager = WindowManager::new();
    let (layout, _) = WindowEventEffects::with_standalone(|effects| {
        manager
            .create_layout_with_windows(script.to_str().unwrap(), effects)
            .unwrap()
    });
    layout.borrow().hide(&mut manager, false);
    let root = manager
        .get_window_list()
        .iter()
        .find(|win| {
            win.borrow()
                .get_name()
                .split(':')
                .next()
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case(file))
        })
        .unwrap_or_else(|| panic!("missing panel root for {file}"))
        .clone();
    let root = root.borrow();
    let art = gpui_image(image::DynamicImage::new_rgba8(1, 1));
    let mut assets = Vec::new();
    let mut resolve = |key: &str| {
        assets.push(key.to_owned());
        Some(art.clone())
    };
    // Supply dynamic texts and one rank command as the running match would.
    for handle in root.children() {
        let mut child = handle.borrow_mut();
        let name = child.get_name().split(':').nth(1).unwrap_or("").to_owned();
        let text = match name.as_str() {
            "StaticTextMessage" => "Mission update",
            "StaticTextTitle" => "1 Star General",
            "StaticTextRankPointsAvailable" => "1",
            "ButtonExit" | "ButtonOk" => "Done",
            "" if matches!(child.widget(), Some(WindowWidget::StaticText(_))) => "Rank required",
            "ButtonRank1Number0" => {
                child.show().unwrap();
                child.set_status(WindowStatus::USE_OVERLAY_STATES);
                let mut command = CommandButton::default();
                command.button_image = "FixtureArt".into();
                child.set_user_data(command);
                continue;
            }
            _ if name.starts_with("ButtonRank") => {
                child.set_status(WindowStatus::HIDDEN);
                continue;
            }
            _ => continue,
        };
        child.set_text(text).unwrap();
    }
    let panel = Panel::read(&root, &manager, || None, &mut resolve)
        .unwrap_or_else(|| panic!("missing GPUI snapshot for {file}: {}", root.get_name()));
    assert_eq!(panel.id, root.get_id());
    match (file, panel.content) {
        ("generalsexppoints.wnd", Content::Promotions(view)) => {
            assert_eq!(view.icons.len(), 1);
            assert_eq!(view.points.value, "1");
            assert!(view.experience.is_some());
        }
        ("ingamepopupmessage.wnd", Content::Notice(label, action)) => {
            assert_eq!(label.value, "Mission update");
            assert_eq!(action.label.value, "Done");
            return;
        }
        ("victorious.wnd", Content::Banner(..)) => assert_eq!(assets, ["Victorious"]),
        ("defeat.wnd" | "localdefeat.wnd", Content::Banner(..)) => assert_eq!(assets, ["Defeated"]),
        ("observerquit.wnd", Content::Banner(..)) => assert_eq!(assets, ["GameOver"]),
        _ => panic!("incorrect GPUI panel for {file}"),
    }
    assert!(Panel::read(&root, &manager, || None, &mut |_| None).is_none());
}
