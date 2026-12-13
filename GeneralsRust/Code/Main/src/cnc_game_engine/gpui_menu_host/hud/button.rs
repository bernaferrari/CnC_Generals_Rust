//! W3DPushButton.cpp draws the button face, text and shadow before the clock.
//! These snapshots never own interaction state or consume a clock request.
use super::*;

#[derive(PartialEq)]
pub(super) struct Caption {
    value: String,
    family: String,
    size: i32,
    bold: bool,
    foreground: u32,
    shadow: u32,
    shortcut: bool,
    wrap_centered: bool,
}

impl Caption {
    pub(super) fn read(win: &GameWindow, localize: &impl Fn(&str) -> String) -> Option<Self> {
        let data = win.instance_data();
        let value = if data.text.is_empty() {
            localize(&data.text_label)
        } else {
            data.text.trim().to_owned()
        };
        if value.is_empty() || value.starts_with("MISSING:") {
            return None;
        }
        let colors = if !win.is_enabled() || data.state.contains(WindowState::DISABLED) {
            &data.disabled_text
        } else if data.state.contains(WindowState::HILITED) {
            &data.hilite_text
        } else {
            &data.enabled_text
        };
        let font = win.get_font();
        Some(Self {
            value,
            family: font.map_or_else(|| "Arial".to_owned(), |font| font.name.clone()),
            size: font.map_or(12, |font| font.size),
            bold: font.is_some_and(|font| font.bold),
            // WND colors are packed ARGB, GPUI expects RGBA.
            foreground: colors.color.rotate_left(8),
            shadow: colors.border_color.rotate_left(8),
            shortcut: win.get_status().contains(WindowStatus::SHORTCUT_BUTTON),
            wrap_centered: win.get_status().contains(WindowStatus::WRAP_CENTERED),
        })
    }

    fn origin(&self, sx: f32, sy: f32, shadow: bool) -> (f32, f32) {
        let offset = if shadow { 1. } else { 0. };
        (
            (if self.shortcut { 2. } else { 0. } + offset) * sx,
            offset * sy,
        )
    }

    pub(super) fn paint(&self, sx: f32, sy: f32) -> Div {
        let font = self.size.max(1) as f32 * sy;
        let text = |shadow, color| {
            let (x, y) = self.origin(sx, sy, shadow);
            div()
                .absolute()
                .left(px(x))
                .top(px(y))
                .size_full()
                .flex()
                .when(!self.shortcut, |d| d.items_center().justify_center())
                .when(self.shortcut, |d| d.whitespace_nowrap())
                .when(self.wrap_centered && !self.shortcut, |d| d.text_center())
                .when(!self.family.is_empty(), |d| {
                    d.font_family(self.family.clone())
                })
                .when(self.bold, |d| d.font_weight(FontWeight::BOLD))
                .text_size(px(font))
                .line_height(px(font * 1.2))
                .text_color(rgba(color))
                .child(self.value.clone())
        };
        div()
            .absolute()
            .inset_0()
            .when(self.shadow & 255 != 0, |d| d.child(text(true, self.shadow)))
            .child(text(false, self.foreground))
    }
}

#[derive(PartialEq)]
pub(super) enum Face {
    Cameo(Artwork),
    Tiled([Artwork; 3]),
    TextOnly,
}

impl Face {
    pub(super) fn read(
        win: &GameWindow,
        has_caption: bool,
        resolve: &mut impl FnMut(&str) -> Option<Artwork>,
    ) -> Option<Self> {
        let data = win.instance_data();
        let overlays = win.get_status().contains(WindowStatus::USE_OVERLAY_STATES);
        let enabled = win.is_enabled() && !data.state.contains(WindowState::DISABLED);
        let selected = data.state.contains(WindowState::SELECTED);
        let hilited = data.state.contains(WindowState::HILITED);
        let bank = if overlays {
            &data.enabled_draw_data
        } else if !enabled {
            &data.disabled_draw_data
        } else if hilited {
            &data.hilite_draw_data
        } else {
            &data.enabled_draw_data
        };
        // The three-piece draw uses the enabled bank for a selected button
        // without hover. DrawOne instead looks up its selected hilite image.
        if !overlays {
            let [a, b, c] = if selected { [1, 3, 4] } else { [0, 5, 6] };
            if let (Some(left), Some(center), Some(right)) =
                (&bank[a].image, &bank[b].image, &bank[c].image)
            {
                return Some(Self::Tiled([
                    resolve(&left.name)?,
                    resolve(&center.name)?,
                    resolve(&right.name)?,
                ]));
            }
        }
        let image = if !overlays && enabled && selected {
            &data.hilite_draw_data[1].image
        } else {
            &bank[usize::from(!overlays && selected)].image
        };
        let name = image.as_ref().map(|art| art.name.as_str()).or_else(|| {
            if overlays {
                win.get_user_data::<CommandButton>()
                    .map(|cmd| cmd.button_image.as_str())
            } else {
                None
            }
        });
        match name.filter(|name| !name.is_empty()) {
            Some(name) => resolve(name).map(Self::Cameo),
            None if has_caption && win.get_status().contains(WindowStatus::IMAGE) => {
                Some(Self::TextOnly)
            }
            None => None,
        }
    }

    fn widths(total: i32, left: i32, right: i32) -> (i32, i32, i32) {
        if total <= left.saturating_add(right) {
            (total / 2, 0, total - total / 2)
        } else {
            (left, total - left - right, right)
        }
    }

    pub(super) fn paint(&self, icon: &Icon, sx: f32, sy: f32) -> Div {
        let width = icon.bounds.2.max(1);
        let height = (icon.bounds.3 as f32 * sy).max(1.);
        let base = div()
            .absolute()
            .left(px(icon.offset.0 as f32 * sx))
            .top(px(icon.offset.1 as f32 * sy))
            .size_full();
        let piece = |art: &Artwork, x: i32, w: i32| {
            let w = w as f32 * sx;
            img(art.clone())
                .absolute()
                .left(px(x as f32 * sx))
                .top_0()
                .w(px(w))
                .h_full()
                .aspect_ratio(w / height)
                .object_fit(ObjectFit::Fill)
        };
        match self {
            Self::TextOnly => base,
            Self::Cameo(image) => base.child(
                img(image.clone())
                    .absolute()
                    .inset_0()
                    .size_full()
                    .aspect_ratio(width as f32 * sx / height)
                    .opacity(image_opacity(1., icon.grayscale))
                    .grayscale(icon.grayscale)
                    .object_fit(ObjectFit::Fill),
            ),
            Self::Tiled([left, center, right]) => {
                let (l, middle, r) =
                    Self::widths(width, left.size(0).width.0, right.size(0).width.0);
                let tile = center.size(0).width.0;
                let step = if tile <= 1 { middle.max(1) } else { tile };
                // Clip only the last center tile rather than squeezing it.
                base.when(middle > 0, |d| {
                    d.child(
                        div()
                            .absolute()
                            .left(px(l as f32 * sx))
                            .w(px(middle as f32 * sx))
                            .h_full()
                            .overflow_hidden()
                            .children(
                                (0..middle)
                                    .step_by(step as usize)
                                    .map(|x| piece(center, x, step)),
                            ),
                    )
                })
                .child(piece(left, 0, l))
                .child(piece(right, width - r, r))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcut_count_uses_state_colors_and_authored_corner() {
        let mut win = GameWindow::new();
        win.set_status(WindowStatus::ENABLED | WindowStatus::SHORTCUT_BUTTON);
        let data = win.instance_data_mut();
        data.text = "12".into();
        data.enabled_text.color = 0xffffd400;
        data.hilite_text.color = 0xffabcdef;
        data.disabled_text.color = 0x80123456;
        data.disabled_text.border_color = 0x90000000;
        let read = |win: &GameWindow| Caption::read(win, &|_| panic!("live count")).unwrap();
        let count = read(&win);
        assert_eq!(count.value, "12");
        assert_eq!(count.foreground, 0xffd400ff);
        assert_eq!(count.origin(1.5, 2., false), (3., 0.));
        assert_eq!(count.origin(1.5, 2., true), (4.5, 2.));
        win.instance_data_mut().state = WindowState::HILITED;
        assert_eq!(read(&win).foreground, 0xabcdefff);
        win.clear_status(WindowStatus::ENABLED);
        let disabled = read(&win);
        assert_eq!((disabled.foreground, disabled.shadow), (0x12345680, 0x90));
    }

    #[test]
    fn selected_tiled_button_keeps_enabled_bank_and_needs_all_art() {
        let mut win = GameWindow::new();
        win.set_status(WindowStatus::ENABLED);
        win.instance_data_mut().state = WindowState::SELECTED;
        for (slot, name) in [(1, "Left"), (3, "Center"), (4, "Right")] {
            win.instance_data_mut().enabled_draw_data[slot].image =
                Some(game_client::gui::game_window::Image {
                    name: name.into(),
                    width: 4,
                    height: 10,
                });
        }
        assert!(
            Face::read(&win, true, &mut |name| (name != "Center")
                .then(|| gpui_image(image::DynamicImage::new_rgba8(4, 10))))
            .is_none()
        );
        let mut names = Vec::new();
        let face = Face::read(&win, true, &mut |name| {
            names.push(name.to_owned());
            Some(gpui_image(image::DynamicImage::new_rgba8(4, 10)))
        });
        assert!(matches!(face, Some(Face::Tiled(_))));
        assert_eq!(names, ["Left", "Center", "Right"]);
        assert_eq!(Face::widths(21, 4, 6), (4, 11, 6));
        assert_eq!(Face::widths(9, 4, 6), (4, 0, 5));
    }
}

fn slot_key(name: &str) -> Option<char> {
    let suffix = name.strip_prefix("ControlBar.wnd:ButtonCommand")?;
    if suffix.len() != 2 {
        return None;
    }
    let index = suffix.parse::<usize>().ok()?.checked_sub(1)?;
    super::super::GRID_KEYS
        .get(index)
        .map(|v| char::from(v.to_ascii_uppercase()))
}

pub(super) fn grid_key(win: &GameWindow) -> Option<char> {
    if !super::super::grid_button_available(win) {
        return None;
    }
    slot_key(win.get_name())
}

impl Icon {
    pub(super) fn paint_grid_key(&self, layer: Div, key: char, sx: f32, sy: f32) -> Div {
        let size = (self.bounds.3 as f32 * sy * 0.36).clamp(12., 20.);
        layer.child(
            self.bounds.layer(sx, sy).child(
                div()
                    .absolute()
                    .bottom(px(1.))
                    .left(px(1.))
                    .size(px(size))
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(rgba(0x03111ee6))
                    .text_size(px(size * 0.7))
                    .line_height(px(size))
                    .text_color(rgb(0xf7e3ae))
                    .font_weight(FontWeight::BOLD)
                    .child(key.to_string()),
            ),
        )
    }
}

impl Tip {
    // The original help text already includes queue, parking and unit-limit
    // messages. Fill silent cases and quantify only a real cash shortfall.
    pub(super) fn read_command_notice(&mut self, win: &GameWindow, cash: u32) {
        use crate::game_logic::host_production_buildable_command_residual::*;
        let Some(cmd) = win.get_user_data::<CommandButton>() else {
            return;
        };
        if cmd.object.is_empty() || slot_key(win.get_name()).is_none() {
            return;
        }
        self.notice = match cmd.presentation_can_make_status {
            Some(CANMAKE_NO_MONEY) => cmd
                .presentation_build_cost
                .and_then(|cost| cost.checked_sub(cash))
                .filter(|&gap| gap != 0)
                .map(|gap| format!("Need ${gap} more")),
            Some(CANMAKE_FACTORY_IS_DISABLED) => Some("Production disabled".into()),
            Some(CANMAKE_NO_PREREQ) if !self.body.to_ascii_lowercase().contains("requires") => {
                Some("Requirements not met".into())
            }
            _ => None,
        };
    }
}

#[test]
fn grid_badges_preserve_retail_column_order_and_skip_disabled_slots() {
    for (i, key) in "QAWSEDRFTGYHUJ".chars().enumerate() {
        let mut win = GameWindow::new();
        win.set_name(&format!("ControlBar.wnd:ButtonCommand{:02}", i + 1));
        win.set_status_exact(WindowStatus::ENABLED);
        assert_eq!(grid_key(&win), Some(key));
        win.instance_data_mut().state.insert(WindowState::DISABLED);
        assert_eq!(grid_key(&win), None);
    }
    assert_eq!(slot_key("ControlBar.wnd:ButtonCommand00"), None);
    assert_eq!(slot_key("ControlBar.wnd:ButtonCommand15"), None);
    assert_eq!(slot_key("ControlBar.wnd:ButtonQueue01"), None);
}

#[test]
fn command_notice_uses_the_live_quote_without_repeating_classic_help() {
    use crate::game_logic::host_production_buildable_command_residual::*;
    let mut win = GameWindow::new();
    win.set_name("ControlBar.wnd:ButtonCommand07");
    let mut command = CommandButton::default();
    command.object = "Unit".into();
    command.presentation_build_cost = Some(800);
    command.presentation_can_make_status = Some(CANMAKE_NO_MONEY);
    win.set_user_data(command.clone());
    let mut tip = Tip::default();
    tip.read_command_notice(&win, 350);
    assert_eq!(tip.notice.as_deref(), Some("Need $450 more"));
    tip.read_command_notice(&win, 810);
    assert!(tip.notice.is_none());
    command.presentation_can_make_status = Some(CANMAKE_FACTORY_IS_DISABLED);
    win.set_user_data(command.clone());
    tip.read_command_notice(&win, 810);
    assert_eq!(tip.notice.as_deref(), Some("Production disabled"));
    command.presentation_can_make_status = Some(CANMAKE_QUEUE_FULL);
    win.set_user_data(command);
    tip.read_command_notice(&win, 810);
    assert!(tip.notice.is_none());
}
