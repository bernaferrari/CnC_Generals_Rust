//! Window transition system (C++-faithful port of GameWindowTransitions).

mod effects;
mod fade;
mod flash;
mod scale;
#[cfg(test)]
mod tests;
mod text;

use std::cell::RefCell;
use std::rc::{Rc, Weak};
use std::sync::Arc;

use self::effects::{ControlBarArrowTransition, ReverseSoundTransition, TextOnFrameTransition};
use self::fade::{FadeTransition, FullFadeTransition, ScreenFadeTransition};
use self::flash::{ButtonFlashTransition, FlashTransition};
use self::scale::{
    MainMenuMediumScaleUpTransition, MainMenuScaleUpTransition, MainMenuSmallScaleDownTransition,
    ScaleUpTransition, ScoreScaleUpTransition,
};
use self::text::{CountUpTransition, TextTypeTransition};
use super::game_window::{Color, GameWindow};
use super::ui_renderer::UIRect;
use super::window_draw_context::WindowDrawContext;
use super::window_manager::TransitionWindowAccess;
use crate::display::image::get_mapped_image_collection;

const TRANSITION_FLASH: i32 = 0;
const BUTTON_TRANSITION_FLASH: i32 = 1;
const WIN_FADE_TRANSITION: i32 = 2;
const WIN_SCALE_UP_TRANSITION: i32 = 3;
const MAINMENU_SCALE_UP_TRANSITION: i32 = 4;
const TEXT_TYPE_TRANSITION: i32 = 5;
const SCREEN_FADE_TRANSITION: i32 = 6;
const COUNT_UP_TRANSITION: i32 = 7;
const FULL_FADE_TRANSITION: i32 = 8;
const TEXT_ON_FRAME_TRANSITION: i32 = 9;
const MAINMENU_MEDIUM_SCALE_UP_TRANSITION: i32 = 10;
const MAINMENU_SMALL_SCALE_DOWN_TRANSITION: i32 = 11;
const CONTROL_BAR_ARROW_TRANSITION: i32 = 12;
const SCORE_SCALE_UP_TRANSITION: i32 = 13;
const REVERSE_SOUND_TRANSITION: i32 = 14;

fn transition_style_from_name(token: &str) -> Option<i32> {
    match token.trim().to_ascii_uppercase().as_str() {
        "FLASH" => Some(TRANSITION_FLASH),
        "BUTTONFLASH" => Some(BUTTON_TRANSITION_FLASH),
        "WINFADE" => Some(WIN_FADE_TRANSITION),
        "WINSCALEUP" => Some(WIN_SCALE_UP_TRANSITION),
        "MAINMENUSCALEUP" => Some(MAINMENU_SCALE_UP_TRANSITION),
        "TYPETEXT" => Some(TEXT_TYPE_TRANSITION),
        "SCREENFADE" => Some(SCREEN_FADE_TRANSITION),
        "COUNTUP" => Some(COUNT_UP_TRANSITION),
        "FULLFADE" => Some(FULL_FADE_TRANSITION),
        "TEXTONFRAME" => Some(TEXT_ON_FRAME_TRANSITION),
        "MAINMENUMEDIUMSCALEUP" => Some(MAINMENU_MEDIUM_SCALE_UP_TRANSITION),
        "MAINMENUSMALLSCALEDOWN" => Some(MAINMENU_SMALL_SCALE_DOWN_TRANSITION),
        "CONTROLBARARROW" => Some(CONTROL_BAR_ARROW_TRANSITION),
        "SCORESCALEUP" => Some(SCORE_SCALE_UP_TRANSITION),
        "REVERSESOUND" => Some(REVERSE_SOUND_TRANSITION),
        _ => None,
    }
}

fn parse_bool_token(value: &str) -> bool {
    matches!(
        value.trim().to_ascii_lowercase().as_str(),
        "yes" | "true" | "1"
    )
}

fn rgba_from_color(color: Color, alpha_override: Option<u8>) -> [f32; 4] {
    let a = alpha_override.unwrap_or(((color >> 24) & 0xFF) as u8);
    let r = ((color >> 16) & 0xFF) as u8;
    let g = ((color >> 8) & 0xFF) as u8;
    let b = (color & 0xFF) as u8;
    rgba_from_components(r, g, b, a)
}

fn rgba_from_components(r: u8, g: u8, b: u8, a: u8) -> [f32; 4] {
    [
        r as f32 / 255.0,
        g as f32 / 255.0,
        b as f32 / 255.0,
        a as f32 / 255.0,
    ]
}

fn upgrade_window(slot: &Option<Weak<RefCell<GameWindow>>>) -> Option<Rc<RefCell<GameWindow>>> {
    slot.as_ref().and_then(Weak::upgrade)
}

fn read_window_bounds(
    win: &Rc<RefCell<GameWindow>>,
    window_access: &TransitionWindowAccess<'_, '_>,
) -> (ICoord2D, ICoord2D) {
    let ((w, h), (x, y)) = window_access.with_window(win, |win_ref| {
        (win_ref.get_size(), win_ref.get_screen_position())
    });
    (ICoord2D { x, y }, ICoord2D { x: w, y: h })
}

fn window_rect(pos: ICoord2D, size: ICoord2D) -> UIRect {
    UIRect::new(pos.x as f32, pos.y as f32, size.x as f32, size.y as f32)
}

fn draw_mapped_image(
    name: &str,
    color: [f32; 4],
    rect: UIRect,
    draw_context: &mut WindowDrawContext<'_>,
) -> bool {
    let mut drawn = false;
    let _ = draw_context.with_renderer(|renderer, _display_facts| {
        let collection = get_mapped_image_collection();
        let mut collection = collection.write();
        if let Some(mapped) = collection.find_image_by_name_mut(name) {
            if mapped.get_gpu_texture().is_none() {
                let _ = mapped.create_gpu_texture(renderer.device(), renderer.queue());
            }
            if let Some(gpu) = mapped.get_gpu_texture() {
                let uv = mapped.get_uv();
                let texture = Arc::new(gpu.view().clone());
                let tex_rect = UIRect::new(uv.min.x, uv.min.y, uv.width(), uv.height());
                renderer.draw_textured_rect(rect, texture, color, Some(tex_rect), 0.0);
                drawn = true;
            }
        }
    });
    drawn
}

fn draw_window_image(
    window: &GameWindow,
    rect: UIRect,
    alpha: u8,
    draw_context: &mut WindowDrawContext<'_>,
) -> bool {
    let Some(draw_data) = window.get_enabled_draw_data(0) else {
        return false;
    };
    let Some(image) = draw_data.image else {
        return false;
    };
    let color = if draw_data.color != 0 {
        rgba_from_color(draw_data.color, Some(alpha))
    } else {
        rgba_from_components(255, 255, 255, alpha)
    };
    draw_mapped_image(&image.name, color, rect, draw_context)
}

fn draw_named_image(
    name: &str,
    rect: UIRect,
    alpha: u8,
    draw_context: &mut WindowDrawContext<'_>,
) -> bool {
    draw_mapped_image(
        name,
        rgba_from_components(255, 255, 255, alpha),
        rect,
        draw_context,
    )
}

trait Transition {
    fn init(
        &mut self,
        win: Option<Rc<RefCell<GameWindow>>>,
        screen_size: (i32, i32),
        window_access: &mut TransitionWindowAccess<'_, '_>,
    );
    fn update(&mut self, frame: i32, window_access: &mut TransitionWindowAccess<'_, '_>);
    fn reverse(&mut self, window_access: &mut TransitionWindowAccess<'_, '_>);
    fn draw(
        &mut self,
        draw_context: &mut WindowDrawContext<'_>,
        window_access: &mut TransitionWindowAccess<'_, '_>,
    );
    fn skip(&mut self, window_access: &mut TransitionWindowAccess<'_, '_>);
    fn is_finished(&self) -> bool;
    fn frame_length(&self) -> i32;
}

#[derive(Clone, Copy, Default)]
struct ICoord2D {
    x: i32,
    y: i32,
}

fn get_transition_for_style(style: i32) -> Option<Box<dyn Transition>> {
    match style {
        TRANSITION_FLASH => Some(Box::new(FlashTransition::new())),
        BUTTON_TRANSITION_FLASH => Some(Box::new(ButtonFlashTransition::new())),
        WIN_FADE_TRANSITION => Some(Box::new(FadeTransition::new())),
        WIN_SCALE_UP_TRANSITION => Some(Box::new(ScaleUpTransition::new())),
        MAINMENU_SCALE_UP_TRANSITION => Some(Box::new(MainMenuScaleUpTransition::new())),
        TEXT_TYPE_TRANSITION => Some(Box::new(TextTypeTransition::new())),
        SCREEN_FADE_TRANSITION => Some(Box::new(ScreenFadeTransition::new())),
        COUNT_UP_TRANSITION => Some(Box::new(CountUpTransition::new())),
        FULL_FADE_TRANSITION => Some(Box::new(FullFadeTransition::new())),
        TEXT_ON_FRAME_TRANSITION => Some(Box::new(TextOnFrameTransition::new())),
        MAINMENU_MEDIUM_SCALE_UP_TRANSITION => {
            Some(Box::new(MainMenuMediumScaleUpTransition::new()))
        }
        MAINMENU_SMALL_SCALE_DOWN_TRANSITION => {
            Some(Box::new(MainMenuSmallScaleDownTransition::new()))
        }
        CONTROL_BAR_ARROW_TRANSITION => Some(Box::new(ControlBarArrowTransition::new())),
        SCORE_SCALE_UP_TRANSITION => Some(Box::new(ScoreScaleUpTransition::new())),
        REVERSE_SOUND_TRANSITION => Some(Box::new(ReverseSoundTransition::new())),
        _ => None,
    }
}

pub struct TransitionWindow {
    pub win_name: String,
    pub frame_delay: i32,
    pub style: i32,
    win: Option<Weak<RefCell<GameWindow>>>,
    transition: Option<Box<dyn Transition>>,
    current_frame_delay: i32,
}

impl TransitionWindow {
    fn new() -> Self {
        Self {
            win_name: String::new(),
            frame_delay: 0,
            style: 0,
            win: None,
            transition: None,
            current_frame_delay: 0,
        }
    }

    fn init(
        &mut self,
        screen_size: (i32, i32),
        window_access: &mut TransitionWindowAccess<'_, '_>,
    ) {
        self.win = window_access
            .find_named_window(&self.win_name)
            .as_ref()
            .map(Rc::downgrade);
        self.current_frame_delay = self.frame_delay;
        self.transition = get_transition_for_style(self.style);
        if let Some(transition) = &mut self.transition {
            let win_rc = upgrade_window(&self.win);
            transition.init(win_rc, screen_size, window_access);
        }
    }

    fn update(&mut self, frame: i32, window_access: &mut TransitionWindowAccess<'_, '_>) {
        let Some(transition) = &mut self.transition else {
            return;
        };
        if frame < self.current_frame_delay
            || frame > (self.current_frame_delay + transition.frame_length())
        {
            return;
        }
        transition.update(frame - self.current_frame_delay, window_access);
    }

    fn is_finished(&self) -> bool {
        // A shell layout can disappear while its group is reversing. With no
        // target, the final frame cannot unhide a window or signal completion.
        // Never let a retired layout hold the next (in-game) group pending.
        // Unnamed effects like ControlBarArrow resolve their own geometry.
        (!self.win_name.is_empty() && self.win.as_ref().is_none_or(|win| win.strong_count() == 0))
            || self.transition.as_ref().is_none_or(|t| t.is_finished())
    }

    fn reverse(&mut self, window_access: &mut TransitionWindowAccess<'_, '_>) {
        if let Some(transition) = &mut self.transition {
            transition.reverse(window_access);
        }
    }

    fn skip(&mut self, window_access: &mut TransitionWindowAccess<'_, '_>) {
        if let Some(transition) = &mut self.transition {
            transition.skip(window_access);
        }
    }

    fn draw(
        &mut self,
        draw_context: &mut WindowDrawContext<'_>,
        window_access: &mut TransitionWindowAccess<'_, '_>,
    ) {
        // winRepaint draws transitions after traversing the tree. A native
        // overlay that owns the whole subtree also owns its transition paint.
        // Keep update, reverse and completion on the original WND timeline.
        if !self.in_delegated_tree(draw_context.delegated_windows)
            && let Some(transition) = &mut self.transition
        {
            transition.draw(draw_context, window_access);
        }
    }

    fn in_delegated_tree(&self, delegated: &[i32]) -> bool {
        if delegated.is_empty() {
            return false;
        }
        let mut target = upgrade_window(&self.win);
        let mut direct = true;
        while let Some(window) = target {
            let window = window.borrow();
            // A projected LeftHUD owns its own radar draw, not the child effects.
            if delegated.contains(&window.get_id()) && (direct || !window.has_radar_draw_callback())
            {
                return true;
            }
            direct = false;
            target = window.get_parent();
        }
        false
    }

    fn get_total_frames(&self) -> i32 {
        if let Some(transition) = &self.transition {
            self.frame_delay + transition.frame_length()
        } else {
            self.frame_delay
        }
    }
}

pub struct TransitionGroup {
    name: String,
    fire_once: bool,
    transition_windows: Vec<TransitionWindow>,
    direction_multiplier: i32,
    current_frame: i32,
}

impl TransitionGroup {
    fn new() -> Self {
        Self {
            name: String::new(),
            fire_once: false,
            transition_windows: Vec::new(),
            direction_multiplier: 1,
            current_frame: 0,
        }
    }

    fn set_name(&mut self, name: &str) {
        self.name = name.to_string();
    }

    fn get_name(&self) -> &str {
        &self.name
    }

    fn init(
        &mut self,
        screen_size: (i32, i32),
        window_access: &mut TransitionWindowAccess<'_, '_>,
    ) {
        self.current_frame = 0;
        self.direction_multiplier = 1;
        for win in &mut self.transition_windows {
            win.init(screen_size, window_access);
        }
    }

    fn update(&mut self, window_access: &mut TransitionWindowAccess<'_, '_>) {
        self.current_frame += self.direction_multiplier;
        for win in &mut self.transition_windows {
            win.update(self.current_frame, window_access);
        }
    }

    fn is_finished(&self) -> bool {
        self.transition_windows.iter().all(|w| w.is_finished())
    }

    fn reverse(&mut self, window_access: &mut TransitionWindowAccess<'_, '_>) {
        let mut total_frames = 0;
        self.direction_multiplier = -1;
        for win in &self.transition_windows {
            let frames = win.get_total_frames();
            if frames > total_frames {
                total_frames = frames;
            }
        }
        for win in &mut self.transition_windows {
            win.reverse(window_access);
        }
        self.current_frame = total_frames;
    }

    fn is_reversed(&self) -> bool {
        self.direction_multiplier < 0
    }

    fn skip(&mut self, window_access: &mut TransitionWindowAccess<'_, '_>) {
        for win in &mut self.transition_windows {
            win.skip(window_access);
        }
    }

    fn draw(
        &mut self,
        draw_context: &mut WindowDrawContext<'_>,
        window_access: &mut TransitionWindowAccess<'_, '_>,
    ) {
        for win in &mut self.transition_windows {
            win.draw(draw_context, window_access);
        }
    }

    fn add_window(&mut self, win: TransitionWindow) {
        self.transition_windows.push(win);
    }
}

pub struct GameWindowTransitionsHandler {
    screen_size: (i32, i32),
    groups: Vec<TransitionGroup>,
    current_group: Option<usize>,
    pending_group: Option<usize>,
    draw_group: Option<usize>,
    secondary_draw_group: Option<usize>,
    pending_needs_init: bool,
}

impl Default for GameWindowTransitionsHandler {
    fn default() -> Self {
        Self::new()
    }
}

impl GameWindowTransitionsHandler {
    pub fn new() -> Self {
        Self {
            screen_size: (800, 600),
            groups: Vec::new(),
            current_group: None,
            pending_group: None,
            draw_group: None,
            secondary_draw_group: None,
            pending_needs_init: false,
        }
    }

    pub fn set_screen_size(&mut self, width: i32, height: i32) {
        self.screen_size = (width, height);
    }

    pub fn init(&mut self) {
        self.current_group = None;
        self.pending_group = None;
        self.draw_group = None;
        self.secondary_draw_group = None;
    }

    #[cfg(test)]
    pub(crate) fn init_with_contents_for_test(&mut self, contents: &str) {
        self.init();
        self.load_contents(contents);
    }

    pub fn load(&mut self, path: &str) {
        if let Ok(contents) = std::fs::read_to_string(path) {
            self.load_contents(&contents);
        }
    }

    pub(super) fn load_contents(&mut self, contents: &str) {
        self.parse_window_transitions(contents);
    }

    pub fn reset(&mut self) {
        self.current_group = None;
        self.pending_group = None;
        self.draw_group = None;
        self.secondary_draw_group = None;
    }

    pub fn update(&mut self, window_access: &mut TransitionWindowAccess<'_, '_>) {
        if self.draw_group != self.current_group {
            self.secondary_draw_group = self.draw_group;
        } else {
            self.secondary_draw_group = None;
        }
        self.draw_group = self.current_group;

        if let Some(idx) = self.current_group {
            let group = &mut self.groups[idx];
            if !group.is_finished() {
                group.update(window_access);
            }
        }

        if let Some(idx) = self.current_group
            && self.groups[idx].is_finished()
            && self.groups[idx].fire_once
        {
            self.current_group = None;
        }

        if let (Some(current), Some(pending)) = (self.current_group, self.pending_group)
            && self.groups[current].is_finished()
        {
            self.current_group = Some(pending);
            self.pending_group = None;
        }

        if self.current_group.is_none()
            && let Some(pending) = self.pending_group
        {
            self.current_group = Some(pending);
            self.pending_group = None;
        }

        if let Some(idx) = self.current_group
            && self.groups[idx].is_finished()
            && self.groups[idx].is_reversed()
        {
            self.current_group = None;
        }
    }

    pub fn draw(
        &mut self,
        draw_context: &mut WindowDrawContext<'_>,
        window_access: &mut TransitionWindowAccess<'_, '_>,
    ) {
        if let Some(idx) = self.draw_group {
            self.groups[idx].draw(draw_context, window_access);
        }
        if let Some(idx) = self.secondary_draw_group {
            self.groups[idx].draw(draw_context, window_access);
        }
    }

    pub fn set_group(
        &mut self,
        group_name: &str,
        immediate: bool,
        window_access: &mut TransitionWindowAccess<'_, '_>,
    ) {
        if group_name.is_empty() && immediate {
            self.current_group = None;
        }
        if immediate {
            if let Some(current) = self.current_group {
                self.groups[current].skip(window_access);
            }
            self.current_group = self.find_group_index(group_name);
            if let Some(idx) = self.current_group {
                self.groups[idx].init(self.screen_size, window_access);
            }
            return;
        }
        if let Some(current) = self.current_group {
            if !self.groups[current].fire_once && !self.groups[current].is_reversed() {
                self.groups[current].reverse(window_access);
            }
            // C++ setGroup: m_pendingGroup = findGroup; if (m_pendingGroup) init().
            // FLASH::init hides MapBorder immediately; DefaultMenu is still
            // current so hide-pack must not re-hide after CHAR (already gated).
            self.pending_group = self.find_group_index(group_name);
            if let Some(idx) = self.pending_group {
                self.groups[idx].init(self.screen_size, window_access);
            }
            return;
        }

        self.current_group = self.find_group_index(group_name);
        if let Some(idx) = self.current_group {
            self.groups[idx].init(self.screen_size, window_access);
        }
    }

    pub fn reverse(
        &mut self,
        group_name: &str,
        window_access: &mut TransitionWindowAccess<'_, '_>,
    ) {
        let Some(group_idx) = self.find_group_index(group_name) else {
            return;
        };
        if self.current_group == Some(group_idx) {
            self.groups[group_idx].reverse(window_access);
            return;
        }
        if self.pending_group == Some(group_idx) {
            self.pending_group = None;
            return;
        }
        if let Some(current) = self.current_group {
            self.groups[current].skip(window_access);
        }
        if let Some(pending) = self.pending_group {
            self.groups[pending].skip(window_access);
        }
        self.current_group = Some(group_idx);
        self.groups[group_idx].init(self.screen_size, window_access);
        self.groups[group_idx].skip(window_access);
        self.groups[group_idx].reverse(window_access);
        self.pending_group = None;
    }

    pub fn remove(
        &mut self,
        group_name: &str,
        skip_pending: bool,
        window_access: &mut TransitionWindowAccess<'_, '_>,
    ) {
        let Some(idx) = self.find_group_index(group_name) else {
            return;
        };
        if self.pending_group == Some(idx) {
            if skip_pending {
                self.groups[idx].skip(window_access);
            }
            self.pending_group = None;
        }
        if self.current_group == Some(idx) {
            self.groups[idx].skip(window_access);
            self.current_group = None;
            if let Some(pending) = self.pending_group {
                self.current_group = Some(pending);
            }
        }
    }

    pub fn is_finished(&self) -> bool {
        self.current_group
            .map(|idx| self.groups[idx].is_finished())
            .unwrap_or(true)
    }

    fn find_group_index(&self, group_name: &str) -> Option<usize> {
        self.groups
            .iter()
            .position(|g| g.get_name().eq_ignore_ascii_case(group_name))
    }

    fn parse_window_transitions(&mut self, contents: &str) {
        let mut current_group: Option<TransitionGroup> = None;
        let mut current_window: Option<TransitionWindow> = None;

        for raw_line in contents.lines() {
            let line = raw_line.split(';').next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            if let Some(name) = line.strip_prefix("WindowTransition") {
                if let Some(group) = current_group.take() {
                    self.groups.push(group);
                }
                let mut group = TransitionGroup::new();
                group.set_name(name.trim());
                current_group = Some(group);
                continue;
            }
            if line.eq_ignore_ascii_case("Window") {
                current_window = Some(TransitionWindow::new());
                continue;
            }
            if line.eq_ignore_ascii_case("END") {
                if let Some(win) = current_window.take() {
                    if let Some(group) = current_group.as_mut() {
                        group.add_window(win);
                    }
                } else if let Some(group) = current_group.take() {
                    self.groups.push(group);
                }
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let key = key.trim();
            let value = value.trim();
            if let Some(window) = current_window.as_mut() {
                match key.to_ascii_lowercase().as_str() {
                    "winname" => window.win_name = value.to_string(),
                    "style" => {
                        if let Some(style) = transition_style_from_name(value) {
                            window.style = style;
                        }
                    }
                    "framedelay" => window.frame_delay = value.parse::<i32>().unwrap_or(0),
                    _ => {}
                }
            } else if let Some(group) = current_group.as_mut()
                && key.eq_ignore_ascii_case("FireOnce")
            {
                group.fire_once = parse_bool_token(value);
            }
        }
        if let Some(win) = current_window
            && let Some(group) = current_group.as_mut()
        {
            group.add_window(win);
        }
        if let Some(group) = current_group {
            self.groups.push(group);
        }
    }
}
