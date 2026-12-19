//! Scale-up and scale-down window transitions.

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use super::{
    GameWindow, ICoord2D, Transition, TransitionWindowAccess, UIRect, WindowDrawContext,
    draw_window_image, read_window_bounds, upgrade_window,
};

fn centered_scale_rect(
    pos: ICoord2D,
    size: ICoord2D,
    increment_size: ICoord2D,
    draw_state: i32,
) -> UIRect {
    let x = pos.x - ((increment_size.x * draw_state) / 2);
    let y = pos.y - ((increment_size.y * draw_state) / 2);
    let x1 = pos.x + size.x + ((increment_size.x * draw_state) / 2);
    let y1 = pos.y + size.y + ((increment_size.y * draw_state) / 2);
    UIRect::new(x as f32, y as f32, (x1 - x) as f32, (y1 - y) as f32)
}

fn copy_enabled_image_to_grow(
    source: &Option<Weak<RefCell<GameWindow>>>,
    grow: &Option<Weak<RefCell<GameWindow>>>,
    use_disabled_source: bool,
    window_access: &mut TransitionWindowAccess<'_, '_>,
) {
    let (Some(win_rc), Some(grow_rc)) = (upgrade_window(source), upgrade_window(grow)) else {
        return;
    };
    let image = {
        let win_ref = window_access.borrow_window(&win_rc);
        let draw_data = if use_disabled_source {
            win_ref.get_disabled_draw_data(0)
        } else {
            win_ref.get_enabled_draw_data(0)
        };
        draw_data.and_then(|data| data.image)
    };
    if let Some(image) = image {
        let _ = window_access
            .borrow_window_mut(&grow_rc)
            .set_enabled_image(0, image);
    }
}

fn find_suffixed_grow_window(
    win_rc: &Rc<RefCell<GameWindow>>,
    suffix: &str,
    window_access: &TransitionWindowAccess<'_, '_>,
) -> Option<Weak<RefCell<GameWindow>>> {
    let grow_name = {
        let win_ref = window_access.borrow_window(win_rc);
        let mut name = win_ref.instance_data().decorated_name.clone();
        name.push_str(suffix);
        name
    };
    window_access
        .find_named_window(&grow_name)
        .map(|window| Rc::downgrade(&window))
}

pub(super) struct ScaleUpTransition {
    frame_length: i32,
    is_finished: bool,
    is_forward: bool,
    draw_state: i32,
    pos: ICoord2D,
    size: ICoord2D,
    center_pos: ICoord2D,
    increment_size: ICoord2D,
    win: Option<Weak<RefCell<GameWindow>>>,
}

impl ScaleUpTransition {
    pub(super) fn new() -> Self {
        Self {
            frame_length: 6,
            is_finished: false,
            is_forward: true,
            draw_state: -1,
            pos: ICoord2D::default(),
            size: ICoord2D::default(),
            center_pos: ICoord2D::default(),
            increment_size: ICoord2D::default(),
            win: None,
        }
    }

    fn update_with_sound(
        &mut self,
        frame: i32,
        sound: &'static str,
        window_access: &mut TransitionWindowAccess<'_, '_>,
    ) {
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
                    window_access.play_sound(sound);
                }
                if let Some(win_rc) = upgrade_window(&self.win) {
                    window_access.hide_window(&win_rc, true);
                }
                self.draw_state = frame;
            }
            2..=5 => {
                if let Some(win_rc) = upgrade_window(&self.win) {
                    window_access.hide_window(&win_rc, true);
                }
                self.draw_state = frame;
            }
            6 => {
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
}

impl Transition for ScaleUpTransition {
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

        self.center_pos = ICoord2D {
            x: self.pos.x + self.size.x / 2,
            y: self.pos.y + self.size.y / 2,
        };
        self.increment_size = ICoord2D {
            x: self.size.x / self.frame_length,
            y: self.size.y / self.frame_length,
        };
    }

    fn update(&mut self, frame: i32, window_access: &mut TransitionWindowAccess<'_, '_>) {
        self.update_with_sound(frame, "GUILogoMouseOver", window_access);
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
        if self.draw_state <= 0 || self.draw_state >= self.frame_length {
            return;
        }
        let x = self.center_pos.x - ((self.increment_size.x * self.draw_state) / 2);
        let y = self.center_pos.y - ((self.increment_size.y * self.draw_state) / 2);
        let x1 = x + self.increment_size.x * self.draw_state;
        let y1 = y + self.increment_size.y * self.draw_state;
        let rect = UIRect::new(x as f32, y as f32, (x1 - x) as f32, (y1 - y) as f32);
        if let Some(win_rc) = upgrade_window(&self.win) {
            let win_ref = window_access.borrow_window(&win_rc);
            if draw_window_image(&win_ref, rect, 255, draw_context) {}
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

pub(super) struct ScoreScaleUpTransition {
    inner: ScaleUpTransition,
}

impl ScoreScaleUpTransition {
    pub(super) fn new() -> Self {
        Self {
            inner: ScaleUpTransition::new(),
        }
    }
}

impl Transition for ScoreScaleUpTransition {
    fn init(
        &mut self,
        win: Option<Rc<RefCell<GameWindow>>>,
        screen_size: (i32, i32),
        window_access: &mut TransitionWindowAccess<'_, '_>,
    ) {
        self.inner.init(win, screen_size, window_access);
    }

    fn update(&mut self, frame: i32, window_access: &mut TransitionWindowAccess<'_, '_>) {
        self.inner
            .update_with_sound(frame, "GUIScoreScreenPictures", window_access);
    }

    fn reverse(&mut self, window_access: &mut TransitionWindowAccess<'_, '_>) {
        self.inner.reverse(window_access);
    }

    fn draw(
        &mut self,
        draw_context: &mut WindowDrawContext<'_>,
        window_access: &mut TransitionWindowAccess<'_, '_>,
    ) {
        self.inner.draw(draw_context, window_access);
    }

    fn skip(&mut self, window_access: &mut TransitionWindowAccess<'_, '_>) {
        self.inner.skip(window_access);
    }

    fn is_finished(&self) -> bool {
        self.inner.is_finished()
    }

    fn frame_length(&self) -> i32 {
        self.inner.frame_length()
    }
}

pub(super) struct MainMenuScaleUpTransition {
    frame_length: i32,
    is_finished: bool,
    is_forward: bool,
    draw_state: i32,
    pos: ICoord2D,
    size: ICoord2D,
    grow_pos: ICoord2D,
    grow_size: ICoord2D,
    increment_pos: ICoord2D,
    increment_size: ICoord2D,
    win: Option<Weak<RefCell<GameWindow>>>,
    grow_win: Option<Weak<RefCell<GameWindow>>>,
}

impl MainMenuScaleUpTransition {
    pub(super) fn new() -> Self {
        Self {
            frame_length: 5,
            is_finished: false,
            is_forward: true,
            draw_state: -1,
            pos: ICoord2D::default(),
            size: ICoord2D::default(),
            grow_pos: ICoord2D::default(),
            grow_size: ICoord2D::default(),
            increment_pos: ICoord2D::default(),
            increment_size: ICoord2D::default(),
            win: None,
            grow_win: None,
        }
    }
}

impl Transition for MainMenuScaleUpTransition {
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
        self.grow_win = window_access
            .find_named_window("MainMenu.wnd:WinGrowMarker")
            .map(|window| Rc::downgrade(&window));
        let Some(grow_rc) = upgrade_window(&self.grow_win) else {
            self.is_finished = true;
            return;
        };
        (self.grow_pos, self.grow_size) = read_window_bounds(&grow_rc, window_access);
        copy_enabled_image_to_grow(&self.win, &self.grow_win, true, window_access);

        self.is_forward = false;
        self.update(0, window_access);
        self.is_finished = false;
        self.is_forward = true;

        self.increment_pos = ICoord2D {
            x: (self.grow_pos.x - self.pos.x) / self.frame_length,
            y: (self.grow_pos.y - self.pos.y) / self.frame_length,
        };
        self.increment_size = ICoord2D {
            x: (self.grow_size.x - self.size.x) / self.frame_length,
            y: (self.grow_size.y - self.size.y) / self.frame_length,
        };
    }

    fn update(&mut self, frame: i32, window_access: &mut TransitionWindowAccess<'_, '_>) {
        self.draw_state = -1;
        match frame {
            0 => {
                if self.is_forward {
                    return;
                }
                if let Some(grow_rc) = upgrade_window(&self.grow_win) {
                    window_access.hide_window(&grow_rc, true);
                    self.is_finished = true;
                }
            }
            5 => {
                if !self.is_forward {
                    return;
                }
                if let Some(win_rc) = upgrade_window(&self.win) {
                    window_access.hide_window(&win_rc, true);
                }
                if let Some(grow_rc) = upgrade_window(&self.grow_win) {
                    window_access.hide_window(&grow_rc, false);
                }
                self.is_finished = true;
            }
            1..=4 => {
                if let Some(win_rc) = upgrade_window(&self.win) {
                    window_access.hide_window(&win_rc, true);
                }
                if let Some(grow_rc) = upgrade_window(&self.grow_win) {
                    window_access.hide_window(&grow_rc, true);
                }
                self.draw_state = frame;
            }
            _ => {}
        }
        if frame == 1 {
            window_access.play_sound("GUILogoSelect");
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
        if self.draw_state <= 0 || self.draw_state >= self.frame_length {
            return;
        }
        let x = self.pos.x + self.increment_pos.x * self.draw_state;
        let y = self.pos.y + self.increment_pos.y * self.draw_state;
        let x1 = x + self.size.x + (self.increment_size.x * self.draw_state);
        let y1 = y + self.size.y + (self.increment_size.y * self.draw_state);
        let rect = UIRect::new(x as f32, y as f32, (x1 - x) as f32, (y1 - y) as f32);
        if let Some(grow_rc) = upgrade_window(&self.grow_win) {
            let grow_ref = window_access.borrow_window(&grow_rc);
            if draw_window_image(&grow_ref, rect, 255, draw_context) {}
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

pub(super) struct MainMenuMediumScaleUpTransition {
    frame_length: i32,
    is_finished: bool,
    is_forward: bool,
    draw_state: i32,
    pos: ICoord2D,
    size: ICoord2D,
    increment_size: ICoord2D,
    win: Option<Weak<RefCell<GameWindow>>>,
    grow_win: Option<Weak<RefCell<GameWindow>>>,
}

impl MainMenuMediumScaleUpTransition {
    pub(super) fn new() -> Self {
        Self {
            frame_length: 3,
            is_finished: false,
            is_forward: true,
            draw_state: -1,
            pos: ICoord2D::default(),
            size: ICoord2D::default(),
            increment_size: ICoord2D::default(),
            win: None,
            grow_win: None,
        }
    }
}

impl Transition for MainMenuMediumScaleUpTransition {
    fn init(
        &mut self,
        win: Option<Rc<RefCell<GameWindow>>>,
        _screen_size: (i32, i32),
        window_access: &mut TransitionWindowAccess<'_, '_>,
    ) {
        self.win = win.as_ref().map(Rc::downgrade);
        if let Some(win_rc) = win {
            (self.pos, self.size) = read_window_bounds(&win_rc, window_access);
            self.grow_win = find_suffixed_grow_window(&win_rc, "Medium", window_access);
        }
        let Some(grow_rc) = upgrade_window(&self.grow_win) else {
            self.is_finished = true;
            return;
        };
        let (gw, gh) = window_access.borrow_window(&grow_rc).get_size();
        self.increment_size = ICoord2D {
            x: (gw - self.size.x) / self.frame_length,
            y: (gh - self.size.y) / self.frame_length,
        };
        copy_enabled_image_to_grow(&self.win, &self.grow_win, false, window_access);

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
                    window_access.hide_window(&win_rc, false);
                }
                if let Some(grow_rc) = upgrade_window(&self.grow_win) {
                    window_access.hide_window(&grow_rc, true);
                }
                self.is_finished = true;
            }
            3 => {
                if !self.is_forward {
                    return;
                }
                if let Some(win_rc) = upgrade_window(&self.win) {
                    window_access.hide_window(&win_rc, true);
                }
                if let Some(grow_rc) = upgrade_window(&self.grow_win) {
                    window_access.hide_window(&grow_rc, false);
                }
                self.is_finished = true;
            }
            1 | 2 => {
                if frame == 1 && self.is_forward {
                    window_access.play_sound("GUILogoMouseOver");
                }
                if let Some(win_rc) = upgrade_window(&self.win) {
                    window_access.hide_window(&win_rc, true);
                }
                if let Some(grow_rc) = upgrade_window(&self.grow_win) {
                    window_access.hide_window(&grow_rc, true);
                }
                self.draw_state = frame;
            }
            _ => {}
        }
    }

    fn reverse(&mut self, window_access: &mut TransitionWindowAccess<'_, '_>) {
        self.is_finished = false;
        self.is_forward = false;
        if let Some(win_rc) = upgrade_window(&self.win) {
            window_access.hide_window(&win_rc, true);
        }
        if let Some(grow_rc) = upgrade_window(&self.grow_win) {
            window_access.hide_window(&grow_rc, true);
        }
    }

    fn draw(
        &mut self,
        draw_context: &mut WindowDrawContext<'_>,
        window_access: &mut TransitionWindowAccess<'_, '_>,
    ) {
        if self.draw_state <= 0 || self.draw_state >= self.frame_length {
            return;
        }
        let rect = centered_scale_rect(self.pos, self.size, self.increment_size, self.draw_state);
        if let Some(win_rc) = upgrade_window(&self.win) {
            let win_ref = window_access.borrow_window(&win_rc);
            if draw_window_image(&win_ref, rect, 255, draw_context) {}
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

pub(super) struct MainMenuSmallScaleDownTransition {
    frame_length: i32,
    is_finished: bool,
    is_forward: bool,
    draw_state: i32,
    pos: ICoord2D,
    size: ICoord2D,
    increment_size: ICoord2D,
    win: Option<Weak<RefCell<GameWindow>>>,
    grow_win: Option<Weak<RefCell<GameWindow>>>,
}

impl MainMenuSmallScaleDownTransition {
    pub(super) fn new() -> Self {
        Self {
            frame_length: 5,
            is_finished: false,
            is_forward: true,
            draw_state: -1,
            pos: ICoord2D::default(),
            size: ICoord2D::default(),
            increment_size: ICoord2D::default(),
            win: None,
            grow_win: None,
        }
    }
}

impl Transition for MainMenuSmallScaleDownTransition {
    fn init(
        &mut self,
        win: Option<Rc<RefCell<GameWindow>>>,
        _screen_size: (i32, i32),
        window_access: &mut TransitionWindowAccess<'_, '_>,
    ) {
        self.win = win.as_ref().map(Rc::downgrade);
        if let Some(win_rc) = win {
            (self.pos, self.size) = read_window_bounds(&win_rc, window_access);
            self.grow_win = find_suffixed_grow_window(&win_rc, "Small", window_access);
        }
        let Some(grow_rc) = upgrade_window(&self.grow_win) else {
            self.is_finished = true;
            return;
        };
        let (gw, gh) = window_access.borrow_window(&grow_rc).get_size();
        self.increment_size = ICoord2D {
            x: (gw - self.size.x) / self.frame_length,
            y: (gh - self.size.y) / self.frame_length,
        };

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
                    window_access.hide_window(&win_rc, false);
                }
                if let Some(grow_rc) = upgrade_window(&self.grow_win) {
                    window_access.hide_window(&grow_rc, true);
                }
                self.is_finished = true;
            }
            5 => {
                if !self.is_forward {
                    return;
                }
                if let Some(win_rc) = upgrade_window(&self.win) {
                    window_access.hide_window(&win_rc, true);
                }
                if let Some(grow_rc) = upgrade_window(&self.grow_win) {
                    window_access.hide_window(&grow_rc, false);
                }
                self.is_finished = true;
            }
            1..=4 => {
                if let Some(win_rc) = upgrade_window(&self.win) {
                    window_access.hide_window(&win_rc, true);
                }
                if let Some(grow_rc) = upgrade_window(&self.grow_win) {
                    window_access.hide_window(&grow_rc, true);
                }
                self.draw_state = frame;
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
        window_access: &mut TransitionWindowAccess<'_, '_>,
    ) {
        if self.draw_state <= 0 || self.draw_state >= self.frame_length {
            return;
        }
        let rect = centered_scale_rect(self.pos, self.size, self.increment_size, self.draw_state);
        if let Some(win_rc) = upgrade_window(&self.win) {
            let win_ref = window_access.borrow_window(&win_rc);
            if draw_window_image(&win_ref, rect, 255, draw_context) {}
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
