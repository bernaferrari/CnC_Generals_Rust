//! W3DControlBar.cpp:442–466. A delegated WND consumes its subtree, so
//! capture the portrait, veterancy overlay and upgrades in one paint slot.
use super::*;

#[derive(PartialEq)]
pub(super) struct SelectionGrid {
    pub(super) id: i32,
    pub(super) bounds: Rect,
    fill: u32,
    border: u32,
    lines: u32,
    icons: Vec<Icon>,
}

impl SelectionGrid {
    pub(super) fn read(
        win: &GameWindow,
        localize: &impl Fn(&str) -> String,
        resolve: &mut impl FnMut(&str) -> Option<Artwork>,
    ) -> Option<Self> {
        let data = win.instance_data();
        let bounds = Rect::from_window(win);
        if bounds.2 < 3
            || bounds.3 < 3
            || win
                .get_status()
                .intersects(WindowStatus::IMAGE | WindowStatus::SEE_THRU | WindowStatus::BORDER)
            || data.video_buffer.is_some()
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
        let mut icons = Vec::new();
        for child in win.children().iter().rev() {
            let child = child.borrow();
            if child.is_hidden() {
                continue;
            }
            if !matches!(
                child.get_name(),
                "ControlBar.wnd:CameoWindow"
                    | "ControlBar.wnd:UnitUpgrade1"
                    | "ControlBar.wnd:UnitUpgrade2"
                    | "ControlBar.wnd:UnitUpgrade3"
                    | "ControlBar.wnd:UnitUpgrade4"
                    | "ControlBar.wnd:UnitUpgrade5"
            ) || !matches!(child.widget(), Some(WindowWidget::User))
            {
                return None;
            }
            icons.push(Icon::read_image(&child, localize, resolve)?);
        }
        Some(Self {
            id: win.get_id(),
            bounds,
            fill: bank[0].color.rotate_left(8),
            border: bank[0].border_color.rotate_left(8),
            lines: data.enabled_draw_data[0].border_color.rotate_left(8),
            icons,
        })
    }

    // W3DCommandBarGridDraw truncates in WND coordinates before scaling.
    // Keep the four translucent border corners single-painted.
    fn rectangles(&self) -> [(Rect, u32); 9] {
        let Rect(x, y, w, h) = self.bounds;
        let row = |fraction: f32| Rect(x, y + (h as f32 * fraction) as i32, w, 1);
        let col = |fraction: f32| Rect(x + (w as f32 * fraction) as i32, y, 1, h);
        [
            (Rect(x, y, w, 1), self.border),
            (Rect(x, y + h - 1, w, 1), self.border),
            (Rect(x, y + 1, 1, h - 2), self.border),
            (Rect(x + w - 1, y + 1, 1, h - 2), self.border),
            (Rect(x + 1, y + 1, w - 2, h - 2), self.fill),
            (row(0.33), self.lines),
            (row(0.66), self.lines),
            (col(0.33), self.lines),
            (col(0.66), self.lines),
        ]
    }

    pub(super) fn paint(&self, layer: Div, sx: f32, sy: f32) -> Div {
        let mut layer =
            layer.children(self.rectangles().into_iter().filter_map(|(bounds, color)| {
                (color & 255 != 0).then(|| bounds.layer(sx, sy).bg(rgba(color)))
            }));
        for icon in &self.icons {
            layer = icon.paint(layer, sx, sy);
        }
        layer
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use game_client::gui::game_window::{Image, WindowEventEffects};
    use std::{cell::RefCell, rc::Rc};

    fn window(id: i32, name: &str) -> GameWindow {
        let mut win = GameWindow::new();
        win.set_name(name);
        win.set_id(id);
        win.set_status_exact(WindowStatus::ENABLED);
        win.set_widget(WindowWidget::User);
        WindowEventEffects::with_standalone(|effects| {
            win.set_size(141, 109, effects).unwrap();
        });
        win
    }

    fn art(_: &str) -> Option<Artwork> {
        Some(gpui_image(image::DynamicImage::new_rgba8(4, 4)))
    }

    fn add_icon(parent: &mut GameWindow, id: i32, name: &str) -> Rc<RefCell<GameWindow>> {
        let mut child = window(id, name);
        child.set_status(WindowStatus::IMAGE);
        child
            .set_enabled_image(
                0,
                Image {
                    name: name.into(),
                    width: 44,
                    height: 33,
                },
            )
            .unwrap();
        let child = Rc::new(RefCell::new(child));
        parent.add_child(child.clone());
        child
    }

    #[test]
    fn selection_grid_projects_user_cameos_in_wnd_order_and_retains_disabled_treatment() {
        let mut root = window(31, "ControlBar.wnd:WinUnitSelected");
        root.set_position(621, 483).unwrap();
        let bank = &mut root.instance_data_mut().enabled_draw_data[0];
        bank.border_color = 0x64223344;
        bank.color = 0x80000000;
        add_icon(&mut root, 32, "ControlBar.wnd:CameoWindow");
        let upgrade = add_icon(&mut root, 33, "ControlBar.wnd:UnitUpgrade1");
        upgrade
            .borrow_mut()
            .set_status(WindowStatus::USE_OVERLAY_STATES);
        upgrade.borrow_mut().clear_status(WindowStatus::ENABLED);
        let mut hud = Hud::default();
        hud.visit(&root, &str::to_owned, &mut art);
        assert_eq!(hud.delegated, [31]);
        let grid = hud.selection_grid.unwrap();
        assert_eq!(
            grid.icons.iter().map(|i| i.id).collect::<Vec<_>>(),
            [32, 33]
        );
        assert!(!grid.icons[0].grayscale);
        assert!(grid.icons[1].grayscale);
        assert!(grid.icons.iter().all(|i| i.border.is_none()));
        let rects = grid.rectangles();
        assert_eq!(rects[4], (Rect(622, 484, 139, 107), 0x00000080));
        assert_eq!(rects[5], (Rect(621, 518, 141, 1), 0x22334464));
        assert_eq!(rects[8], (Rect(714, 483, 1, 109), 0x22334464));
    }

    #[test]
    fn selection_grid_keeps_incomplete_or_custom_subtrees_on_wnd() {
        let mut root = window(31, "ControlBar.wnd:WinUnitSelected");
        add_icon(&mut root, 32, "ControlBar.wnd:CameoWindow");
        assert!(SelectionGrid::read(&root, &str::to_owned, &mut |_| None).is_none());
        let extra = add_icon(&mut root, 33, "Mod.wnd:Custom");
        assert!(SelectionGrid::read(&root, &str::to_owned, &mut art).is_none());
        extra.borrow_mut().set_status(WindowStatus::HIDDEN);
        assert!(SelectionGrid::read(&root, &str::to_owned, &mut art).is_some());
        root.set_status(WindowStatus::IMAGE);
        assert!(SelectionGrid::read(&root, &str::to_owned, &mut art).is_none());
    }
}
