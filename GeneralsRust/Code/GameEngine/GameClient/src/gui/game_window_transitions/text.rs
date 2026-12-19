//! Text typing and numeric count-up window transitions.

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use glam::Vec2;

use super::super::game_window::WindowStatus;
use super::{
    GameWindow, ICoord2D, Transition, TransitionWindowAccess, WindowDrawContext,
    read_window_bounds, rgba_from_color, upgrade_window,
};

pub(super) struct TextTypeTransition {
    pub(super) frame_length: i32,
    is_finished: bool,
    is_forward: bool,
    draw_state: i32,
    pos: ICoord2D,
    size: ICoord2D,
    /// C++ UnicodeString — indexed by UTF-16 code units (wchar_t).
    pub(super) full_text_utf16: Vec<u16>,
    pub(super) partial_text_utf16: Vec<u16>,
    win: Option<Weak<RefCell<GameWindow>>>,
}

impl TextTypeTransition {
    pub(super) fn new() -> Self {
        Self {
            frame_length: 30,
            is_finished: false,
            is_forward: true,
            draw_state: -1,
            pos: ICoord2D::default(),
            size: ICoord2D::default(),
            full_text_utf16: Vec::new(),
            partial_text_utf16: Vec::new(),
            win: None,
        }
    }

    pub(super) fn partial_display_text(&self) -> String {
        // Lone surrogate prefixes become U+FFFD for valid Rust UTF-8 draw paths
        // while still advancing one code unit per frame like C++ getCharAt.
        String::from_utf16_lossy(&self.partial_text_utf16)
    }
}

impl Transition for TextTypeTransition {
    fn init(
        &mut self,
        win: Option<Rc<RefCell<GameWindow>>>,
        _screen_size: (i32, i32),
        window_access: &mut TransitionWindowAccess<'_, '_>,
    ) {
        self.win = win.as_ref().map(Rc::downgrade);
        if let Some(win_rc) = &win {
            (self.pos, self.size) = read_window_bounds(win_rc, window_access);
        }
        self.is_forward = false;
        self.update(0, window_access);
        self.is_finished = false;
        self.is_forward = true;
        if let Some(win_rc) = &win {
            let text = window_access.borrow_window(win_rc).get_text().to_owned();
            self.full_text_utf16 = text.encode_utf16().collect();
        } else {
            self.full_text_utf16.clear();
        }
        // C++ m_fullText.getLength() is wchar_t / UTF-16 code units.
        self.frame_length = (self.full_text_utf16.len() as i32).min(30);
        self.partial_text_utf16.clear();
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
            30 => {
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
        if frame >= self.frame_length
            && let Some(win_rc) = upgrade_window(&self.win)
        {
            window_access.hide_window(&win_rc, false);
        }
        if frame > 0 && frame < self.frame_length {
            if let Some(win_rc) = upgrade_window(&self.win) {
                window_access.hide_window(&win_rc, true);
            }
            self.draw_state = frame;
            window_access.play_sound("GUITypeText");
            if self.is_forward {
                let idx = frame as usize - 1;
                if let Some(&unit) = self.full_text_utf16.get(idx) {
                    self.partial_text_utf16.push(unit);
                }
            } else {
                self.partial_text_utf16.pop();
            }
        }
    }

    fn reverse(&mut self, _window_access: &mut TransitionWindowAccess<'_, '_>) {
        self.is_finished = false;
        self.is_forward = false;
        self.partial_text_utf16 = self.full_text_utf16.clone();
    }

    fn draw(
        &mut self,
        draw_context: &mut WindowDrawContext<'_>,
        window_access: &mut TransitionWindowAccess<'_, '_>,
    ) {
        if self.draw_state <= 0 || self.draw_state >= self.frame_length {
            return;
        }
        let Some(win_rc) = upgrade_window(&self.win) else {
            return;
        };
        let win_ref = window_access.borrow_window(&win_rc);
        let color = rgba_from_color(win_ref.get_enabled_text_color(), None);
        let font_size = win_ref.get_font().map(|f| f.size).unwrap_or(14) as f32;
        let text = self.partial_display_text();
        let (x, y) = if win_ref.get_status().contains(WindowStatus::WRAP_CENTERED) {
            let width_estimate = font_size * self.partial_text_utf16.len() as f32 * 0.6;
            (
                self.pos.x as f32 + (self.size.x as f32 / 2.0) - (width_estimate / 2.0),
                self.pos.y as f32 + (self.size.y as f32 / 2.0) - (font_size / 2.0),
            )
        } else {
            (
                self.pos.x as f32 + 7.0,
                self.pos.y as f32 + (self.size.y as f32 / 2.0) - (font_size / 2.0),
            )
        };
        draw_context.with_renderer(|renderer, _display_facts| {
            let _ = renderer.draw_text_simple(&text, Vec2::new(x, y), font_size, color);
        });
    }

    fn skip(&mut self, window_access: &mut TransitionWindowAccess<'_, '_>) {
        self.update(30, window_access);
    }

    fn is_finished(&self) -> bool {
        self.is_finished
    }

    fn frame_length(&self) -> i32 {
        self.frame_length
    }
}

pub(super) struct CountUpTransition {
    frame_length: i32,
    is_finished: bool,
    is_forward: bool,
    draw_state: i32,
    pub(super) full_text: String,
    pub(super) int_value: i32,
    current_value: i32,
    count_state: i32,
    win: Option<Weak<RefCell<GameWindow>>>,
}

impl CountUpTransition {
    pub(super) fn new() -> Self {
        Self {
            frame_length: 30,
            is_finished: false,
            is_forward: true,
            draw_state: -1,
            full_text: String::new(),
            int_value: 0,
            current_value: 0,
            count_state: 1,
            win: None,
        }
    }
}

impl Transition for CountUpTransition {
    fn init(
        &mut self,
        win: Option<Rc<RefCell<GameWindow>>>,
        _screen_size: (i32, i32),
        window_access: &mut TransitionWindowAccess<'_, '_>,
    ) {
        self.win = win.as_ref().map(Rc::downgrade);
        if let Some(win_rc) = win {
            if window_access.borrow_window(&win_rc).is_hidden() {
                self.is_forward = true;
                self.is_finished = true;
                self.frame_length = 0;
                return;
            }
            self.full_text = window_access.borrow_window(&win_rc).get_text().to_owned();
        }
        self.is_forward = false;
        self.update(0, window_access);
        self.is_finished = false;
        self.is_forward = true;

        self.int_value =
            game_engine::common::ini::parse_decimal_integer_prefix(&self.full_text).unwrap_or(0);
        if self.int_value < 30 {
            self.count_state = 1;
            self.frame_length = self.int_value.min(30);
        } else if self.int_value / 100 < 30 {
            self.count_state = 100;
            self.frame_length = (self.int_value / 100).min(30);
        } else {
            self.count_state = 1000;
            self.frame_length = (self.int_value / 1000).min(30);
        }
        self.current_value = 0;
        if let Some(win_rc) = upgrade_window(&self.win) {
            let _ = window_access
                .borrow_window_mut(&win_rc)
                .set_text(&self.current_value.to_string());
        }
    }

    fn update(&mut self, frame: i32, window_access: &mut TransitionWindowAccess<'_, '_>) {
        self.draw_state = -1;
        // The group also ticks inactive rows at their zero-length delay.
        if self.is_forward && self.is_finished {
            return;
        }
        match frame {
            // C++ breaks out of the switch here, then applies the final
            // value below. Zero and 30..99 have a zero-frame duration.
            0 if !self.is_forward => {
                self.current_value = 0;
                if let Some(win_rc) = upgrade_window(&self.win) {
                    let _ = window_access.borrow_window_mut(&win_rc).set_text("0");
                    window_access.hide_window(&win_rc, true);
                }
                self.is_finished = true;
            }
            30 => {
                if !self.is_forward {
                    return;
                }
                if let Some(win_rc) = upgrade_window(&self.win) {
                    window_access.hide_window(&win_rc, false);
                }
                self.is_finished = true;
            }
            _ => {}
        }
        if frame >= self.frame_length
            && let Some(win_rc) = upgrade_window(&self.win)
        {
            window_access.hide_window(&win_rc, false);
        }
        if frame > 0 && frame < self.frame_length {
            if let Some(win_rc) = upgrade_window(&self.win) {
                window_access.hide_window(&win_rc, false);
            }
            self.draw_state = frame;
            window_access.play_sound("GUIScoreScreenTick");
            self.current_value += self.count_state;
            if self.current_value > self.int_value {
                self.current_value = self.int_value;
            }
            if let Some(win_rc) = upgrade_window(&self.win) {
                let _ = window_access
                    .borrow_window_mut(&win_rc)
                    .set_text(&self.current_value.to_string());
            }
        }
        if frame == self.frame_length {
            if let Some(win_rc) = upgrade_window(&self.win) {
                let _ = window_access
                    .borrow_window_mut(&win_rc)
                    .set_text(&self.full_text);
            }
            self.is_finished = true;
        }
    }

    fn reverse(&mut self, window_access: &mut TransitionWindowAccess<'_, '_>) {
        if let Some(win_rc) = upgrade_window(&self.win)
            && window_access.borrow_window(&win_rc).is_hidden()
        {
            self.is_forward = false;
            self.is_finished = true;
            self.frame_length = 0;
            return;
        }
        self.is_finished = false;
        self.is_forward = false;
    }

    fn draw(
        &mut self,
        _draw_context: &mut WindowDrawContext<'_>,
        _window_access: &mut TransitionWindowAccess<'_, '_>,
    ) {
        // C++ parity: CountUpTransition has no custom draw logic.
        // The count is rendered by the window text (set via set_text() in update()).
    }

    fn skip(&mut self, window_access: &mut TransitionWindowAccess<'_, '_>) {
        if !self.is_finished {
            self.update(30, window_access);
        }
    }

    fn is_finished(&self) -> bool {
        self.is_finished
    }

    fn frame_length(&self) -> i32 {
        self.frame_length
    }
}
