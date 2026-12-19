//! Flash and button-flash window transitions.

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use super::super::game_window::WindowDrawData;
use super::{
    GameWindow, ICoord2D, Transition, TransitionWindowAccess, UIRect, WindowDrawContext,
    read_window_bounds, rgba_from_color, rgba_from_components, upgrade_window, window_rect,
};

pub(super) struct FlashTransition {
    frame_length: i32,
    is_finished: bool,
    is_forward: bool,
    draw_state: i32,
    pos: ICoord2D,
    size: ICoord2D,
    win: Option<Weak<RefCell<GameWindow>>>,
}

impl FlashTransition {
    pub(super) fn new() -> Self {
        Self {
            frame_length: 7,
            is_finished: false,
            is_forward: true,
            draw_state: -1,
            pos: ICoord2D::default(),
            size: ICoord2D::default(),
            win: None,
        }
    }
}

impl Transition for FlashTransition {
    fn init(
        &mut self,
        win: Option<Rc<RefCell<GameWindow>>>,
        _screen_size: (i32, i32),
        window_access: &mut TransitionWindowAccess<'_, '_>,
    ) {
        self.win = win.as_ref().map(Rc::downgrade);
        if let Some(win_rc) = win {
            (self.pos, self.size) = read_window_bounds(&win_rc, window_access);
        }
        self.is_forward = false;
        self.update(0, window_access);
        self.is_finished = false;
        self.is_forward = true;
    }

    fn update(&mut self, frame: i32, window_access: &mut TransitionWindowAccess<'_, '_>) {
        self.draw_state = -1;
        match frame {
            0 => {
                if self.is_forward {
                    return;
                }
                if let Some(win_rc) = upgrade_window(&self.win) {
                    window_access.hide_window(&win_rc, true);
                    self.is_finished = true;
                }
            }
            1 => {
                if self.is_forward {
                    window_access.play_sound("GUIBoarderFadeIn");
                }
                if let Some(win_rc) = upgrade_window(&self.win) {
                    window_access.hide_window(&win_rc, true);
                    self.draw_state = frame;
                }
            }
            2 | 3 => {
                if let Some(win_rc) = upgrade_window(&self.win) {
                    window_access.hide_window(&win_rc, true);
                    self.draw_state = frame;
                }
            }
            4..=6 => {
                if let Some(win_rc) = upgrade_window(&self.win) {
                    window_access.hide_window(&win_rc, false);
                    self.draw_state = frame;
                }
            }
            7 => {
                if !self.is_forward {
                    return;
                }
                if let Some(win_rc) = upgrade_window(&self.win) {
                    window_access.hide_window(&win_rc, false);
                    self.is_finished = true;
                }
            }
            _ => {}
        }
    }

    fn reverse(&mut self, _window_access: &mut TransitionWindowAccess<'_, '_>) {
        self.is_finished = false;
        self.is_forward = false;
    }

    fn draw(
        &mut self,
        draw_context: &mut WindowDrawContext<'_>,
        _window_access: &mut TransitionWindowAccess<'_, '_>,
    ) {
        let (outline, fill) = match self.draw_state {
            1 => (100, 33),
            2 => (150, 66),
            3 => (200, 99),
            4 => (250, 75),
            5 => (250, 50),
            6 => (250, 25),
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

    fn skip(&mut self, window_access: &mut TransitionWindowAccess<'_, '_>) {
        self.update(7, window_access);
    }

    fn is_finished(&self) -> bool {
        self.is_finished
    }

    fn frame_length(&self) -> i32 {
        self.frame_length
    }
}

pub(super) struct ButtonFlashTransition {
    frame_length: i32,
    is_finished: bool,
    is_forward: bool,
    draw_state: i32,
    pos: ICoord2D,
    size: ICoord2D,
    win: Option<Weak<RefCell<GameWindow>>>,
}

impl ButtonFlashTransition {
    pub(super) fn new() -> Self {
        Self {
            frame_length: 15,
            is_finished: false,
            is_forward: true,
            draw_state: -1,
            pos: ICoord2D::default(),
            size: ICoord2D::default(),
            win: None,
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
        let draw = window_access.with_window(&win_rc, |win_ref| {
            win_ref
                .get_enabled_draw_data(0)
                .unwrap_or_else(WindowDrawData::default)
        });
        let rect = window_rect(self.pos, self.size);
        let color = rgba_from_color(draw.color, Some(alpha));
        draw_context.with_renderer(|renderer, _display_facts| {
            renderer.draw_rect(rect, color, 0.0);
        });
    }
}

impl Transition for ButtonFlashTransition {
    fn init(
        &mut self,
        win: Option<Rc<RefCell<GameWindow>>>,
        _screen_size: (i32, i32),
        window_access: &mut TransitionWindowAccess<'_, '_>,
    ) {
        self.win = win.as_ref().map(Rc::downgrade);
        if let Some(win_rc) = win {
            (self.pos, self.size) = read_window_bounds(&win_rc, window_access);
        }
        self.is_forward = false;
        self.update(0, window_access);
        self.is_finished = false;
        self.is_forward = true;
    }

    fn update(&mut self, frame: i32, window_access: &mut TransitionWindowAccess<'_, '_>) {
        self.draw_state = -1;
        match frame {
            0 => {
                if self.is_forward {
                    return;
                }
                if let Some(win_rc) = upgrade_window(&self.win) {
                    window_access.hide_window(&win_rc, true);
                    self.is_finished = true;
                }
            }
            1 => {
                if let Some(win_rc) = upgrade_window(&self.win) {
                    window_access.hide_window(&win_rc, true);
                    if self.is_forward {
                        window_access.play_sound("GUIButtonsFadeIn");
                        self.draw_state = frame;
                    } else {
                        self.draw_state = 7;
                    }
                }
            }
            2..=7 => {
                if let Some(win_rc) = upgrade_window(&self.win) {
                    window_access.hide_window(&win_rc, true);
                    self.draw_state = if self.is_forward { frame } else { 8 - frame };
                }
            }
            11..=13 => {
                if let Some(win_rc) = upgrade_window(&self.win) {
                    if self.is_forward {
                        window_access.hide_window(&win_rc, false);
                        self.draw_state = frame;
                    } else {
                        window_access.hide_window(&win_rc, true);
                        self.draw_state = 25 - frame;
                    }
                }
            }
            14 => {
                if let Some(win_rc) = upgrade_window(&self.win) {
                    window_access.hide_window(&win_rc, false);
                    self.draw_state = if self.is_forward { frame } else { 11 };
                }
            }
            15 => {
                if !self.is_forward {
                    return;
                }
                if let Some(win_rc) = upgrade_window(&self.win) {
                    window_access.hide_window(&win_rc, false);
                    self.is_finished = true;
                }
            }
            _ => {}
        }
        if (8..11).contains(&frame) {
            self.draw_state = 16;
        }
    }

    fn reverse(&mut self, _window_access: &mut TransitionWindowAccess<'_, '_>) {
        self.is_finished = false;
        self.is_forward = false;
    }

    fn draw(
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
            15 => (!self.is_forward, None, Some(17)),
            16 => (true, None, None),
            _ => return,
        };
        if draw_bg {
            self.draw_button_background(255, draw_context, window_access);
        }
        if outline_alpha.is_none() && fill_alpha.is_none() {
            return;
        }
        let rect = window_rect(self.pos, self.size);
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

    fn skip(&mut self, window_access: &mut TransitionWindowAccess<'_, '_>) {
        self.update(15, window_access);
    }

    fn is_finished(&self) -> bool {
        self.is_finished
    }

    fn frame_length(&self) -> i32 {
        self.frame_length
    }
}
