//! Control-bar arrow, text-on-frame, and reverse-sound transitions.

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use super::{
    GameWindow, ICoord2D, Transition, TransitionWindowAccess, UIRect, WindowDrawContext,
    draw_named_image, read_window_bounds, rgba_from_components, upgrade_window,
};

pub(super) struct ControlBarArrowTransition {
    frame_length: i32,
    is_finished: bool,
    is_forward: bool,
    draw_state: i32,
    pos: ICoord2D,
    size: ICoord2D,
    increment_pos: ICoord2D,
    percent: f32,
    fade_percent: f32,
}

impl ControlBarArrowTransition {
    pub(super) fn new() -> Self {
        Self {
            frame_length: 22,
            is_finished: false,
            is_forward: true,
            draw_state: -1,
            pos: ICoord2D::default(),
            size: ICoord2D::default(),
            increment_pos: ICoord2D::default(),
            percent: 0.0,
            fade_percent: 0.0,
        }
    }
}

impl Transition for ControlBarArrowTransition {
    fn init(
        &mut self,
        _win: Option<Rc<RefCell<GameWindow>>>,
        _screen_size: (i32, i32),
        window_access: &mut TransitionWindowAccess<'_, '_>,
    ) {
        self.is_forward = false;
        self.update(0, window_access);
        self.is_finished = false;
        self.is_forward = true;

        self.percent = 1.0 / 16.0;
        self.fade_percent = 1.0 / (self.frame_length as f32 - 16.0);

        let Some(button) = window_access.find_named_window("ControlBar.wnd:ButtonGeneral") else {
            self.is_finished = true;
            return;
        };
        let (pos, size) = read_window_bounds(&button, window_access);
        self.increment_pos = ICoord2D {
            x: 0,
            y: (pos.y as f32 * self.percent) as i32,
        };
        self.pos = ICoord2D {
            x: pos.x + size.x / 2 - 8,
            y: 0 - 16 + 20,
        };
        self.size = ICoord2D { x: 16, y: 16 };
    }

    fn update(&mut self, frame: i32, _window_access: &mut TransitionWindowAccess<'_, '_>) {
        self.draw_state = -1;
        if frame < 0 || frame > self.frame_length {
            return;
        }
        match frame {
            0 | 22 => {
                // C++ START/END: used during init reset and to finish the slide.
                self.is_finished = true;
            }
            _ => {
                self.draw_state = frame;
            }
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
        let (y_pos, alpha) = if self.draw_state < 16 {
            (self.pos.y + self.increment_pos.y * self.draw_state, 255u8)
        } else {
            let mut alpha = (1.0 - (self.fade_percent * (self.draw_state - 16) as f32)) * 255.0;
            if alpha > 255.0 {
                alpha = 255.0;
            }
            if alpha < 0.0 {
                alpha = 0.0;
            }
            (self.pos.y + self.increment_pos.y * (16 - 1), alpha as u8)
        };
        let rect = UIRect::new(
            self.pos.x as f32,
            y_pos as f32,
            self.size.x as f32,
            self.size.y as f32,
        );
        if !draw_named_image("GenArrow", rect, alpha, draw_context) {
            draw_context.with_renderer(|renderer, _display_facts| {
                renderer.draw_rect(rect, rgba_from_components(255, 255, 255, alpha), 0.0);
            });
        }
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

pub(super) struct TextOnFrameTransition {
    frame_length: i32,
    is_finished: bool,
    is_forward: bool,
    win: Option<Weak<RefCell<GameWindow>>>,
}

impl TextOnFrameTransition {
    pub(super) fn new() -> Self {
        Self {
            frame_length: 1,
            is_finished: false,
            is_forward: true,
            win: None,
        }
    }
}

impl Transition for TextOnFrameTransition {
    fn init(
        &mut self,
        win: Option<Rc<RefCell<GameWindow>>>,
        _screen_size: (i32, i32),
        window_access: &mut TransitionWindowAccess<'_, '_>,
    ) {
        self.win = win.as_ref().map(Rc::downgrade);
        if let Some(win_rc) = upgrade_window(&self.win)
            && window_access.borrow_window(&win_rc).is_hidden()
        {
            self.is_finished = true;
            self.is_forward = true;
            self.frame_length = 0;
            return;
        }
        self.is_forward = false;
        self.update(0, window_access);
        self.is_finished = false;
        self.is_forward = true;
    }

    fn update(&mut self, frame: i32, window_access: &mut TransitionWindowAccess<'_, '_>) {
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

    fn reverse(&mut self, window_access: &mut TransitionWindowAccess<'_, '_>) {
        self.is_finished = false;
        self.is_forward = false;
        if let Some(win_rc) = upgrade_window(&self.win)
            && window_access.borrow_window(&win_rc).is_hidden()
        {
            self.is_finished = true;
            self.frame_length = 0;
        }
    }

    fn draw(
        &mut self,
        _draw_context: &mut WindowDrawContext<'_>,
        _window_access: &mut TransitionWindowAccess<'_, '_>,
    ) {
        // C++ parity: TextOnFrameTransition has no custom draw logic.
        // The window is shown/hidden in update(); the window system renders content.
    }

    fn skip(&mut self, window_access: &mut TransitionWindowAccess<'_, '_>) {
        if !self.is_finished {
            self.update(1, window_access);
        }
    }

    fn is_finished(&self) -> bool {
        self.is_finished
    }

    fn frame_length(&self) -> i32 {
        self.frame_length
    }
}

pub(super) struct ReverseSoundTransition {
    frame_length: i32,
    is_finished: bool,
    is_forward: bool,
}

impl ReverseSoundTransition {
    pub(super) fn new() -> Self {
        Self {
            frame_length: 2,
            is_finished: false,
            is_forward: true,
        }
    }
}

impl Transition for ReverseSoundTransition {
    fn init(
        &mut self,
        _win: Option<Rc<RefCell<GameWindow>>>,
        _screen_size: (i32, i32),
        _window_access: &mut TransitionWindowAccess<'_, '_>,
    ) {
        self.is_finished = true;
        self.is_forward = true;
    }

    fn update(&mut self, frame: i32, window_access: &mut TransitionWindowAccess<'_, '_>) {
        match frame {
            0 => {
                if self.is_forward {
                    return;
                }
                self.is_finished = true;
            }
            1 => {
                window_access.play_sound("GUITransitionFade");
            }
            2 => {
                if !self.is_forward {
                    return;
                }
                self.is_finished = true;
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
        _draw_context: &mut WindowDrawContext<'_>,
        _window_access: &mut TransitionWindowAccess<'_, '_>,
    ) {
        // C++ parity: ReverseSoundTransition has no custom draw logic.
        // Only plays a sound event in update(); nothing to render.
    }

    fn skip(&mut self, window_access: &mut TransitionWindowAccess<'_, '_>) {
        if !self.is_finished {
            self.update(2, window_access);
        }
    }

    fn is_finished(&self) -> bool {
        self.is_finished
    }

    fn frame_length(&self) -> i32 {
        self.frame_length
    }
}
