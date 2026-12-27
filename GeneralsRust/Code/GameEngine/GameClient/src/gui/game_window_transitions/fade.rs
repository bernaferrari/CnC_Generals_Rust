//! Fade window transitions (window fade, screen fade, and full fade).

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use super::{
    GameWindow, ICoord2D, Transition, TransitionWindowAccess, WindowDrawContext, draw_window_image,
    read_window_bounds, rgba_from_components, upgrade_window, window_rect,
};

#[derive(Clone, Copy)]
pub(super) enum FadeStyle {
    Window,
    Flash,
    ButtonFlash,
}

pub(super) struct FadeTransition {
    style: FadeStyle,
    is_finished: bool,
    pub(super) is_forward: bool,
    pub(super) draw_state: i32,
    pub(super) pos: ICoord2D,
    pub(super) size: ICoord2D,
    pub(super) win: Option<Weak<RefCell<GameWindow>>>,
}

impl FadeTransition {
    pub(super) fn new(style: FadeStyle) -> Self {
        Self {
            style,
            is_finished: false,
            is_forward: true,
            draw_state: -1,
            pos: ICoord2D::default(),
            size: ICoord2D::default(),
            win: None,
        }
    }
}

impl Transition for FadeTransition {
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
        if frame == 0 || frame == self.frame_length() {
            let at_end = frame != 0;
            if self.is_forward == at_end
                && let Some(win) = upgrade_window(&self.win)
            {
                window_access.hide_window(&win, !at_end);
                self.is_finished = true;
            }
            return;
        }
        if !(1..self.frame_length()).contains(&frame) {
            return;
        }
        match self.style {
            FadeStyle::Window => {
                if let Some(win) = upgrade_window(&self.win) {
                    window_access.hide_window(&win, true);
                    self.draw_state = frame;
                }
            }
            FadeStyle::Flash => self.update_flash(frame, window_access),
            FadeStyle::ButtonFlash => self.update_button_flash(frame, window_access),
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
        match self.style {
            FadeStyle::Flash => return self.draw_flash(draw_context),
            FadeStyle::ButtonFlash => return self.draw_button_flash(draw_context, window_access),
            FadeStyle::Window => {}
        }
        let alpha = match self.draw_state {
            state @ 1..=9 => (state * 25) as u8,
            _ => return,
        };
        let rect = window_rect(self.pos, self.size);
        if let Some(win_rc) = upgrade_window(&self.win) {
            let win_ref = window_access.borrow_window(&win_rc);
            if draw_window_image(&win_ref, rect, alpha, draw_context) {
                return;
            }
        }
        draw_context.with_renderer(|renderer, _display_facts| {
            renderer.draw_rect(rect, rgba_from_components(255, 255, 255, alpha), 0.0);
        });
    }

    fn skip(&mut self, window_access: &mut TransitionWindowAccess<'_, '_>) {
        self.update(self.frame_length(), window_access);
    }

    fn is_finished(&self) -> bool {
        self.is_finished
    }

    fn frame_length(&self) -> i32 {
        // GameWindowTransitions.h defines END after the last painted frame.
        match self.style {
            FadeStyle::Window => 10,
            FadeStyle::Flash => 8,
            FadeStyle::ButtonFlash => 17,
        }
    }
}

pub(super) struct ScreenFadeTransition {
    frame_length: i32,
    is_finished: bool,
    is_forward: bool,
    draw_state: i32,
    pos: ICoord2D,
    size: ICoord2D,
    percent: f32,
}

impl ScreenFadeTransition {
    pub(super) fn new() -> Self {
        Self {
            frame_length: 30,
            is_finished: false,
            is_forward: true,
            draw_state: -1,
            pos: ICoord2D::default(),
            size: ICoord2D::default(),
            percent: 0.0,
        }
    }
}

impl Transition for ScreenFadeTransition {
    fn init(
        &mut self,
        _win: Option<Rc<RefCell<GameWindow>>>,
        screen_size: (i32, i32),
        window_access: &mut TransitionWindowAccess<'_, '_>,
    ) {
        self.is_forward = false;
        self.update(0, window_access);
        self.is_finished = false;
        self.is_forward = true;

        self.percent = 1.0 / (self.frame_length as f32 - 1.0);
        self.pos = ICoord2D { x: 0, y: 0 };
        self.size = ICoord2D {
            x: screen_size.0,
            y: screen_size.1,
        };
    }

    fn update(&mut self, frame: i32, _window_access: &mut TransitionWindowAccess<'_, '_>) {
        self.draw_state = -1;
        if !(0..=self.frame_length).contains(&frame) {
            return;
        }
        self.draw_state = frame;
        if frame == 0 || frame == self.frame_length {
            self.is_finished = true;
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
        if self.draw_state < 0 {
            return;
        }
        let mut alpha = (self.percent * 255.0 * self.draw_state as f32) as i32;
        if alpha > 255 {
            alpha = 255;
        }
        let rect = window_rect(self.pos, self.size);
        draw_context.with_renderer(|renderer, _display_facts| {
            renderer.draw_rect(rect, rgba_from_components(0, 0, 0, alpha as u8), 0.0);
        });
    }

    fn skip(&mut self, window_access: &mut TransitionWindowAccess<'_, '_>) {
        self.update(self.frame_length, window_access);
    }

    fn is_finished(&self) -> bool {
        self.is_finished
    }

    fn frame_length(&self) -> i32 {
        self.frame_length
    }
}

pub(super) struct FullFadeTransition {
    frame_length: i32,
    is_finished: bool,
    is_forward: bool,
    draw_state: i32,
    pos: ICoord2D,
    size: ICoord2D,
    percent: f32,
    win: Option<Weak<RefCell<GameWindow>>>,
}

impl FullFadeTransition {
    pub(super) fn new() -> Self {
        Self {
            frame_length: 10,
            is_finished: false,
            is_forward: true,
            draw_state: -1,
            pos: ICoord2D::default(),
            size: ICoord2D::default(),
            percent: 0.0,
            win: None,
        }
    }
}

impl Transition for FullFadeTransition {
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

        self.percent = 1.0 / (self.frame_length as f32 / 2.0);
    }

    fn update(&mut self, frame: i32, window_access: &mut TransitionWindowAccess<'_, '_>) {
        self.draw_state = frame;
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
            10 => {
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
        if frame == self.frame_length / 2
            && let Some(win_rc) = upgrade_window(&self.win)
        {
            window_access.hide_window(&win_rc, !self.is_forward);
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
        let half = self.frame_length / 2;
        let mut alpha = if self.draw_state > half {
            self.percent * 255.0 * (self.frame_length - self.draw_state) as f32
        } else {
            self.percent * 255.0 * self.draw_state as f32
        };
        if alpha > 255.0 {
            alpha = 255.0;
        }
        let rect = window_rect(self.pos, self.size);
        draw_context.with_renderer(|renderer, _display_facts| {
            renderer.draw_rect(rect, rgba_from_components(0, 0, 0, alpha as u8), 0.0);
            renderer.draw_rect_outline(
                rect,
                1.0,
                rgba_from_components(60, 60, 180, alpha as u8),
                0.0,
            );
        });
    }

    fn skip(&mut self, window_access: &mut TransitionWindowAccess<'_, '_>) {
        self.update(self.frame_length, window_access);
    }

    fn is_finished(&self) -> bool {
        self.is_finished
    }

    fn frame_length(&self) -> i32 {
        self.frame_length
    }
}
