//! Drawing and intermediate frames for the two flash variants.

use super::super::game_window::{GameWindow, Image};
use super::fade::FadeTransition;
use super::{
    TransitionWindowAccess, UIRect, WindowDrawContext, draw_mapped_image, draw_named_image,
    rgba_from_components, upgrade_window, window_rect,
};

// GameWindowTransitions.h places SHOW_BACKGROUND after BUTTONFLASHTRANSITION_END.
const SHOW_BACKGROUND: i32 = 18;

/// GameWindowTransitionsStyles.cpp::PushButtonImageDrawThree reads enabled
/// slots 0/5/6 even when a button is selected or highlighted. A transition
/// is painted after the normal window manager draw loan has ended.
fn button_pieces(window: &GameWindow, mut paint: impl FnMut(&Image, UIRect, Option<f32>)) {
    let data = window.instance_data();
    let images = &data.enabled_draw_data;
    let (Some(left), Some(center), Some(right)) = (
        images[0].image.as_ref(),
        images[5].image.as_ref(),
        images[6].image.as_ref(),
    ) else {
        return;
    };
    let (x, y) = window.get_screen_position();
    let (width, height) = window.get_size();
    if width <= 0 || height <= 0 || center.width <= 0 {
        return;
    }
    let start = x.saturating_add(data.image_offset.x);
    let top = y.saturating_add(data.image_offset.y);
    let left_end = start.saturating_add(left.width);
    let right_start = start.saturating_add(width).saturating_sub(right.width);
    let rect = |x: i32, w: i32, h: i32| UIRect::new(x as f32, top as f32, w as f32, h as f32);
    if right_start <= left_end {
        let mid = start.saturating_add(width / 2);
        paint(left, rect(start, width / 2, height), None);
        paint(
            right,
            rect(mid, x.saturating_add(width).saturating_sub(mid), height),
            None,
        );
        return;
    }

    let mut tile = left_end;
    let center_height = height.saturating_add(data.image_offset.y);
    while tile < right_start {
        let end = tile.saturating_add(center.width);
        paint(
            center,
            rect(tile, center.width, center_height),
            (end > right_start).then_some(right_start as f32),
        );
        tile = end;
    }
    paint(left, rect(start, left.width, height), None);
    paint(right, rect(right_start, right.width, height), None);
}

impl FadeTransition {
    pub(super) fn update_flash(&mut self, frame: i32, access: &mut TransitionWindowAccess<'_, '_>) {
        if frame == 1 && self.is_forward {
            access.play_sound("GUIBoarderFadeIn");
        }
        if let Some(win) = upgrade_window(&self.win) {
            access.hide_window(&win, frame <= 3);
            self.draw_state = frame;
        }
    }

    pub(super) fn draw_flash(&self, draw_context: &mut WindowDrawContext<'_>) {
        let (outline, fill) = match self.draw_state {
            1 => (100, 33),
            2 => (150, 66),
            3 => (200, 99),
            4 => (250, 75),
            5 => (250, 50),
            6 => (250, 25),
            7 => (250, 10),
            _ => return,
        };
        let rect = UIRect::new(
            (self.pos.x + 1) as f32,
            (self.pos.y + 1) as f32,
            (self.size.x - 2) as f32,
            self.size.y as f32,
        );
        draw_context.with_renderer(|renderer, _display_facts| {
            renderer.draw_rect_outline(
                rect,
                1.0,
                rgba_from_components(255, 255, 255, outline),
                0.0,
            );
            renderer.draw_rect(rect, rgba_from_components(255, 255, 255, fill), 0.0);
        });
    }

    pub(super) fn update_button_flash(
        &mut self,
        frame: i32,
        access: &mut TransitionWindowAccess<'_, '_>,
    ) {
        if (8..=10).contains(&frame) {
            self.draw_state = SHOW_BACKGROUND;
            return;
        }
        let Some(win) = upgrade_window(&self.win) else {
            return;
        };
        if frame <= 7 {
            access.hide_window(&win, true);
            if frame == 1 && self.is_forward {
                access.play_sound("GUIButtonsFadeIn");
            }
            self.draw_state = if self.is_forward { frame } else { 8 - frame };
        } else {
            // The six gradient frames (11..=16) play in reverse on exit.
            access.hide_window(&win, !self.is_forward && frame <= 14);
            self.draw_state = if self.is_forward { frame } else { 27 - frame };
        }
    }

    fn draw_button_background(
        &self,
        alpha: u8,
        draw_context: &mut WindowDrawContext<'_>,
        window_access: &TransitionWindowAccess<'_, '_>,
    ) {
        let Some(win_rc) = upgrade_window(&self.win) else {
            return;
        };
        let color = rgba_from_components(255, 255, 255, alpha);
        button_pieces(
            &window_access.borrow_window(&win_rc),
            |image, rect, clip| {
                draw_mapped_image(&image.name, color, rect, clip, draw_context);
            },
        );
    }

    pub(super) fn draw_button_flash(
        &mut self,
        draw_context: &mut WindowDrawContext<'_>,
        window_access: &mut TransitionWindowAccess<'_, '_>,
    ) {
        let (draw_bg, outline_alpha, fill_alpha) = match self.draw_state {
            1 => (false, Some(100), Some(75)),
            2 => (false, Some(150), Some(150)),
            3 => (false, Some(200), Some(200)),
            4 => (true, Some(250), Some(150)),
            5 => (true, Some(250), Some(100)),
            6 => (true, Some(250), Some(50)),
            7 => (true, Some(250), Some(15)),
            11 => (self.is_forward, None, Some(100)),
            12 => (false, None, Some(200)),
            13 => (!self.is_forward, None, Some(150)),
            14 => (!self.is_forward, None, Some(100)),
            15 => (!self.is_forward, None, Some(50)),
            16 => (!self.is_forward, None, Some(17)),
            SHOW_BACKGROUND => (true, None, None),
            _ => return,
        };
        if draw_bg {
            self.draw_button_background(255, draw_context, window_access);
        }
        if outline_alpha.is_none() && fill_alpha.is_none() {
            return;
        }
        let rect = window_rect(self.pos, self.size);
        if (11..=16).contains(&self.draw_state)
            && let Some(alpha) = fill_alpha
            && draw_named_image("Gradient", rect, alpha, draw_context)
        {
            return;
        }
        draw_context.with_renderer(|renderer, _display_facts| {
            if let Some(alpha) = outline_alpha {
                renderer.draw_rect_outline(
                    rect,
                    1.0,
                    rgba_from_components(255, 255, 255, alpha),
                    0.0,
                );
            }
            if let Some(alpha) = fill_alpha {
                renderer.draw_rect(rect, rgba_from_components(255, 255, 255, alpha), 0.0);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gui::game_window::WindowEventEffects;

    #[test]
    fn presentation_regression_button_flash_uses_enabled_caps_and_clips_the_last_tile() {
        crate::test_support::ensure_ambient_host();
        let mut window = GameWindow::new();
        let mut messages = Vec::new();
        let mut effects = WindowEventEffects::new(&mut messages);
        window.set_size(35, 14, &mut effects).unwrap();
        window.set_position(10, 20).unwrap();
        window.instance_data_mut().image_offset.x = 2;
        window.instance_data_mut().image_offset.y = 3;
        for (slot, name, width) in [
            (0, "left", 6),
            (1, "selected", 4),
            (5, "tile", 10),
            (6, "right", 5),
        ] {
            window
                .set_enabled_image(
                    slot,
                    Image {
                        name: name.into(),
                        width,
                        height: 14,
                    },
                )
                .unwrap();
        }
        let collect = |window: &GameWindow| {
            let mut draws = Vec::new();
            button_pieces(window, |image, rect, clip| {
                draws.push((image.name.clone(), rect, clip))
            });
            draws
        };
        assert_eq!(
            collect(&window),
            [
                ("tile".into(), UIRect::new(18., 23., 10., 17.), None),
                ("tile".into(), UIRect::new(28., 23., 10., 17.), None),
                ("tile".into(), UIRect::new(38., 23., 10., 17.), Some(42.)),
                ("left".into(), UIRect::new(12., 23., 6., 14.), None),
                ("right".into(), UIRect::new(42., 23., 5., 14.), None),
            ]
        );
        window.set_size(9, 14, &mut effects).unwrap();
        assert_eq!(
            collect(&window),
            [
                ("left".into(), UIRect::new(12., 23., 4., 14.), None),
                ("right".into(), UIRect::new(16., 23., 3., 14.), None),
            ]
        );
        window.clear_enabled_image(5).unwrap();
        assert!(collect(&window).is_empty());
    }
}
