//! Read a complete, immutable panel before taking over its paint slot.
//! Passive script banners use only layout data. WND retains focus, hit
//! testing and callbacks for interactive or customized panels.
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
    Banner(Banner),
    Notice(Label, Action),
    Promotions(Promotions),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Outcome {
    Victory,
    Defeat,
    Over,
}

/// The end-of-match result, drawn natively over a dimmed battlefield: a
/// tinted band across the screen with glowing rules and the localized
/// result title. The script banner still decides when it shows; only its
/// paint moves to GPUI.
#[derive(PartialEq)]
pub(in crate::cnc_game_engine::gpui_menu_host) struct Banner {
    outcome: Outcome,
    title: String,
}

impl Banner {
    pub(super) fn read(
        manager: &WindowManager,
        _resolve: &mut impl FnMut(&str) -> Option<Artwork>,
    ) -> Option<Self> {
        let banner = manager.outcome_banner()?;
        Some(Self::named(banner.artwork, manager))
    }

    /// Picks the result from the retail artwork or panel name and its
    /// localized title, falling back to English when the string is missing.
    fn named(name: &str, manager: &WindowManager) -> Self {
        let (outcome, key, fallback) = if name.starts_with("Victor") {
            (Outcome::Victory, "GUI:Victory", "Victory")
        } else if name.starts_with("ObserverQuit") || name == "GameOver" {
            (Outcome::Over, "GUI:GameOver", "Game Over")
        } else if name.contains("Defeat") {
            (Outcome::Defeat, "GUI:Defeat", "Defeat")
        } else {
            (Outcome::Over, "GUI:GameOver", "Game Over")
        };
        let label = manager.fetch_game_text(key);
        let title = if label.is_empty() || label.starts_with("MISSING:") {
            fallback.to_owned()
        } else {
            label
        };
        Self {
            outcome,
            title: title.to_uppercase(),
        }
    }

    pub(in crate::cnc_game_engine::gpui_menu_host) fn paint(
        &self,
        layer: Div,
        _sx: f32,
        _sy: f32,
    ) -> Div {
        use gpui_kit::{linear_color_stop, linear_gradient};
        // Band tint, accent and title colour per result.
        let (tint, accent, ink) = match self.outcome {
            Outcome::Defeat => (0x2a0805f2, 0xff5a3cff, 0xffd9ccff),
            Outcome::Victory => (0x07202ef2, 0xffc84aff, 0xfff3d2ff),
            Outcome::Over => (0x0b1620f2, 0x8fb8c8ff, 0xe6f0f5ff),
        };
        let clear = tint & 0xffff_ff00;
        let fade = accent & 0xffff_ff00;
        // Two halves, each fading out toward its screen edge.
        let halves = |solid: u32, edge: u32| {
            div()
                .absolute()
                .inset_0()
                .flex()
                .child(div().flex_1().h_full().bg(linear_gradient(
                    90.,
                    linear_color_stop(rgba(edge), 0.),
                    linear_color_stop(rgba(solid), 1.),
                )))
                .child(div().flex_1().h_full().bg(linear_gradient(
                    90.,
                    linear_color_stop(rgba(solid), 0.),
                    linear_color_stop(rgba(edge), 1.),
                )))
        };
        let rule = || {
            div()
                .relative()
                .w_full()
                .h(px(2.))
                .child(halves(accent, fade))
        };
        let band = div()
            .relative()
            .w_full()
            .py(px(22.))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(6.))
            .child(halves(tint, clear))
            .child(
                div()
                    .relative()
                    .text_size(px(88.))
                    .line_height(px(96.))
                    .font_weight(FontWeight::BLACK)
                    .text_color(rgba(ink))
                    .child(self.title.clone()),
            );
        layer.child(
            div()
                .absolute()
                .inset_0()
                .flex()
                .flex_col()
                .justify_center()
                .bg(rgba(0x0000_0099))
                .child(rule())
                .child(band)
                .child(rule()),
        )
    }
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
                Content::Banner(Banner::named(root.get_name(), manager))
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
            Content::Banner(banner) => banner.paint(layer, sx, sy),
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
    if let Content::Banner(original) = &panel.content {
        // Parse exactly the same retail file without creating widgets. Compare
        // its final geometry, then switch HUD backend with the banner open.
        let mut native = WindowManager::new();
        WindowEventEffects::with_standalone(|effects| {
            native.set_host_draws_outcomes(true, effects);
            native.create_script_message_window(script.to_str().unwrap(), effects);
            assert!(native.get_window_list().is_empty(), "{file}");
            let banner = Banner::read(&native, &mut |_| None)
                .unwrap_or_else(|| panic!("missing native {file}"));
            assert_eq!(banner.outcome, original.outcome, "{file}");
            assert!(!banner.title.is_empty());
            native.set_host_draws_outcomes(false, effects);
            assert!(native.outcome_banner().is_none());
            assert_eq!(native.get_window_list().len(), 1);
            native.destroy_script_message_window(effects);
            assert!(native.get_window_list().is_empty());
            native.set_host_draws_outcomes(true, effects);
            native.create_script_message_window(script.to_str().unwrap(), effects);
            assert!(native.outcome_banner().is_some());
            native.destroy_script_message_window(effects);
            assert!(native.outcome_banner().is_none());
        });
    }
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
        ("victorious.wnd", Content::Banner(b)) => assert_eq!(b.outcome, Outcome::Victory),
        ("defeat.wnd" | "localdefeat.wnd", Content::Banner(b)) => {
            assert_eq!(b.outcome, Outcome::Defeat)
        }
        ("observerquit.wnd", Content::Banner(b)) => assert_eq!(b.outcome, Outcome::Over),
        _ => panic!("incorrect GPUI panel for {file}"),
    }
}
