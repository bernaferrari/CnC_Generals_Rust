//! Live GameClient present-path HUD for military subtitles and named timers.
//!
//! Crate `InGameUI` already typewrites and formats these. The live
//! `InGameUISubsystem` / `impl_draw` snapshot used to dump the full string
//! and never called `add_named_timer`. This module is the shared live state.

use super::NamedTimerData;
use crate::gui::{
    display_string::DisplayString,
    font::{FontDesc, GameFont},
    ui_renderer::{UIRect, UIRenderer},
};
pub use generals_presentation::drawable_archive::NamedTimerFlashState;
use std::{collections::HashMap, sync::Arc};

/// C++ `MAX_SUBTITLE_LINES` (InGameUI.h:235).
const MAX_SUBTITLE_LINES: usize = 4;
/// Retail InGameUI.ini MilitaryCaptionPosition after constructor (10,380).
const INI_CAPTION_POSITION: (f32, f32) = (10.0, 340.0);
/// Retail InGameUI.ini MilitaryCaptionColor white AARRGGBB.
const INI_CAPTION_COLOR: u32 = 0xFFFF_FFFF;
const DEFAULT_NAMED_TIMER_NORMAL: u32 = 0xFFFF_FF00; // yellow
const DEFAULT_NAMED_TIMER_READY: u32 = 0xFFFF_00FF; // magenta
const DEFAULT_NAMED_TIMER_FLASH: u32 = 0xFF00_FFFF; // cyan
/// C++ drawName/drawTime color 0 → default white.
const DEFAULT_SUPERWEAPON_NORMAL: u32 = 0xFFFF_FFFF;
/// C++ `InGameUI.cpp:990`: `m_superweaponFlashColor = GameMakeColor(255, 255, 255, 255)`.
const DEFAULT_SUPERWEAPON_FLASH: u32 = 0xFFFF_FFFF;
/// C++ `InGameUI.cpp:982`: `m_superweaponFlashDuration = 1.0f`.
const DEFAULT_SUPERWEAPON_FLASH_FRAMES: u32 = 1;
const DEFAULT_SUPERWEAPON_POSITION: (f32, f32) = (0.7, 0.7);
const DEFAULT_NAMED_TIMER_POSITION: (f32, f32) = (0.05, 0.7);

/// Authored countdown layout and flash settings admitted from `InGameUI.ini`
/// and `Language.ini` (`InGameUI.cpp:780-805`, `:980-1008`, `:1108-1130`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LiveCountdownStyle {
    pub superweapon_position: (f32, f32),
    pub superweapon_flash_duration: u32,
    pub superweapon_flash_color: u32,
    pub superweapon_normal_point_size: f32,
    pub superweapon_ready_point_size: f32,
    pub named_timer_position: (f32, f32),
    pub named_timer_flash_duration: i32,
    pub named_timer_normal_color: u32,
    pub named_timer_ready_color: u32,
    pub named_timer_flash_color: u32,
    pub named_timer_normal_point_size: f32,
    pub named_timer_ready_point_size: f32,
}

impl Default for LiveCountdownStyle {
    fn default() -> Self {
        Self {
            superweapon_position: DEFAULT_SUPERWEAPON_POSITION,
            superweapon_flash_duration: DEFAULT_SUPERWEAPON_FLASH_FRAMES,
            superweapon_flash_color: DEFAULT_SUPERWEAPON_FLASH,
            superweapon_normal_point_size: super::SUPERWEAPON_NORMAL_POINT_SIZE,
            superweapon_ready_point_size: super::SUPERWEAPON_READY_POINT_SIZE,
            named_timer_position: DEFAULT_NAMED_TIMER_POSITION,
            named_timer_flash_duration: 1,
            named_timer_normal_color: DEFAULT_NAMED_TIMER_NORMAL,
            named_timer_ready_color: DEFAULT_NAMED_TIMER_READY,
            named_timer_flash_color: DEFAULT_NAMED_TIMER_FLASH,
            named_timer_normal_point_size: 10.0,
            named_timer_ready_point_size: 10.0,
        }
    }
}

struct LiveMilitarySubtitle {
    text: String,
    next_byte: usize,
    position: (f32, f32),
    lifetime_frame: u32,
    block_drawn: bool,
    block_begin_frame: u32,
    increment_on_frame: u32,
    color: u32,
    display_lines: Vec<DisplayString>,
}

pub struct LiveHud {
    counter_values: HashMap<String, i32>,
    /// Typed caption characters whose C++ `MilitarySubtitlesTyping` sound
    /// the owning UI has not played yet.
    pending_typing_sounds: u32,
    subtitle: Option<LiveMilitarySubtitle>,
    caption_speed: i32,
    caption_fonts: [FontDesc; 2],
    caption_resolution_adjustment: f32,
    caption_position: (f32, f32),
    caption_color: u32,
    named_timers: Vec<NamedTimerData>,
    show_named_timers: bool,
    pub(crate) named_timer_flash: NamedTimerFlashState,
    countdown_style: LiveCountdownStyle,
    superweapon_used_flash_color: bool,
    superweapon_last_flash_frame: u32,
    last_step_frame: u32,
}

impl LiveHud {
    pub fn new() -> Self {
        Self {
            counter_values: HashMap::new(),
            subtitle: None,
            caption_speed: 1,
            caption_fonts: [
                FontDesc::new("Courier New", 12, true),
                FontDesc::new("Courier New", 12, false),
            ],
            caption_resolution_adjustment: 0.7,
            caption_position: INI_CAPTION_POSITION,
            caption_color: INI_CAPTION_COLOR,
            named_timers: Vec::new(),
            show_named_timers: true,
            named_timer_flash: NamedTimerFlashState::default(),
            countdown_style: LiveCountdownStyle::default(),
            superweapon_used_flash_color: true,
            superweapon_last_flash_frame: 0,
            last_step_frame: 0,
            pending_typing_sounds: 0,
        }
    }
}

impl Default for LiveHud {
    fn default() -> Self {
        Self::new()
    }
}

/// Admit a completed counter observation from this HUD's receiving script world.
pub fn observe_named_timer_counters(hud: &mut LiveHud, counters: HashMap<String, i32>) {
    hud.counter_values = counters;
}

/// Reset match runtime while retaining this client's admitted INI style.
pub fn reset_live_hud(hud: &mut LiveHud) {
    hud.subtitle = None;
    hud.named_timers.clear();
    hud.counter_values.clear();
    hud.show_named_timers = true;
    hud.named_timer_flash = NamedTimerFlashState::default();
    hud.superweapon_used_flash_color = true;
    hud.superweapon_last_flash_frame = 0;
    hud.last_step_frame = 0;
}

/// Typing sounds the caption asked for since the last call; the owning UI
/// plays them in its client's engine.
pub fn take_live_hud_typing_sounds(hud: &mut LiveHud) -> u32 {
    std::mem::take(&mut hud.pending_typing_sounds)
}

/// C++ InGameUI::militarySubtitle — start typewriter from empty displayStrings[0].
pub fn start_military_subtitle(
    hud: &mut LiveHud,
    label: &str,
    duration_ms: i32,
    frame: u32,
    manager: &mut crate::gui::window_manager::WindowManager,
) {
    (|hud: &mut LiveHud| {
        hud.subtitle = None;

        // InGameUI.cpp:4047 resolves both CSF and map.str at caption start.
        let title = super::InGameUI::military_caption_text(label, manager);
        if title.is_empty() || duration_ms <= 0 {
            return;
        }
        let lifetime_frame = frame + (30 * duration_ms.max(0) as u32) / 1000;
        let delay = super::InGameUI::military_caption_delay_frames();
        let pos = hud.caption_position;
        hud.subtitle = Some(LiveMilitarySubtitle {
            text: title,
            next_byte: 0,
            position: pos,
            lifetime_frame,
            block_drawn: true,
            block_begin_frame: frame,
            increment_on_frame: frame + delay,
            color: hud.caption_color,
            display_lines: vec![DisplayString::new()],
        });
    })(hud);
}

/// Admit the caption's authored origin, color, title font, and body font.
pub fn apply_military_caption_style(
    hud: &mut LiveHud,
    position: (f32, f32),
    color: u32,
    fonts: [FontDesc; 2],
    resolution_adjustment: f32,
) {
    hud.caption_position = position;
    hud.caption_color = color;
    hud.caption_fonts = fonts;
    hud.caption_resolution_adjustment = resolution_adjustment;
}

/// Admit `MilitaryCaptionSpeed` from `GlobalLanguage` / `InGameUI.ini`
/// (`InGameUI.cpp:1745-1748`). Speed `0` is legal and types every frame.
pub fn apply_military_caption_speed(hud: &mut LiveHud, speed: i32) {
    hud.caption_speed = speed;
}

/// Admit superweapon and named-timer countdown style from `InGameUI.ini`
/// and `Language.ini` (`InGameUI.cpp:780-805`, `:980-1008`, `:1108-1130`).
pub fn apply_countdown_style(hud: &mut LiveHud, style: LiveCountdownStyle) {
    hud.countdown_style = style;
}

/// Read the admitted countdown layout and font sizes for live HUD rendering.
pub fn live_hud_countdown_style(hud: &LiveHud) -> LiveCountdownStyle {
    hud.countdown_style
}

pub fn add_named_timer(hud: &mut LiveHud, name: &str, text: &str, is_countdown: bool) {
    (|hud: &mut LiveHud| {
        hud.named_timers.retain(|t| t.name != name);
        let remaining = script_counter_value(hud, name).unwrap_or(0);
        let color = hud.countdown_style.named_timer_normal_color;
        hud.named_timers.push(NamedTimerData {
            name: name.to_string(),
            text: text.to_string(),
            is_countdown,
            timestamp: -1,
            color,
            display_text: String::new(),
            use_ready_font: false,
            remaining_frames: remaining,
            last_tick_frame: 0,
            draw_x: 0.0,
            draw_y: 0.0,
            draw_color: color,
        });
    })(hud);
}

pub fn remove_named_timer(hud: &mut LiveHud, name: &str) {
    (|hud: &mut LiveHud| hud.named_timers.retain(|t| t.name != name))(hud);
}

pub fn show_named_timer_display(hud: &mut LiveHud, show: bool) {
    (|hud: &mut LiveHud| hud.show_named_timers = show)(hud);
}

fn script_counter_value(hud: &LiveHud, name: &str) -> Option<i32> {
    hud.counter_values.get(name).copied()
}

fn step_subtitle(hud: &mut LiveHud, frame: u32) {
    let Some(subtitle) = hud.subtitle.as_mut() else {
        return;
    };
    if subtitle.lifetime_frame < frame {
        let alpha = (subtitle.color >> 24) as i32;
        let fade_amount = ((frame - subtitle.lifetime_frame) as f32 * 0.1) as i32;
        if alpha - fade_amount < 0 {
            hud.subtitle = None;
        } else {
            let new_alpha = (alpha - fade_amount) as u32;
            subtitle.color = (subtitle.color & 0x00FF_FFFF) | (new_alpha << 24);
        }
        return;
    }
    if subtitle.block_begin_frame + 9 < frame {
        subtitle.block_begin_frame = frame;
        subtitle.block_drawn = !subtitle.block_drawn;
    }
    if subtitle.increment_on_frame >= frame {
        return;
    }
    let Some(ch) = subtitle.text[subtitle.next_byte..].chars().next() else {
        subtitle.increment_on_frame = subtitle.lifetime_frame + 1;
        return;
    };
    subtitle.next_byte += ch.len_utf8();
    if ch == '\n' {
        if subtitle.display_lines.len() >= MAX_SUBTITLE_LINES {
            subtitle.next_byte = subtitle.text.len();
        } else {
            subtitle.display_lines.push(DisplayString::new());
            subtitle.block_drawn = true;
            subtitle.increment_on_frame = frame + super::InGameUI::military_caption_delay_frames();
        }
    } else {
        if let Some(last_line) = subtitle.display_lines.last_mut() {
            last_line.append_char(ch);
        }
        // C++ InGameUI.cpp:1745-1748: incrementOnFrame = currLogicFrame + speed (0 is legal).
        subtitle.increment_on_frame = frame + hud.caption_speed.max(0) as u32;
        hud.pending_typing_sounds += 1;
    }
    if subtitle.next_byte == subtitle.text.len() {
        subtitle.increment_on_frame = subtitle.lifetime_frame + 1;
    }
}

fn step_named_timers(hud: &mut LiveHud, frame: u32) {
    if !hud.show_named_timers {
        return;
    }
    let mut used_flash = hud.named_timer_flash.used_flash_color;
    let mut last_flash = hud.named_timer_flash.last_flash_frame;
    let flash_duration = hud.countdown_style.named_timer_flash_duration;
    let flash_color = hud.countdown_style.named_timer_flash_color;
    let ready_color = hud.countdown_style.named_timer_ready_color;
    for timer in &mut hud.named_timers {
        let script_frames = hud.counter_values.get(&timer.name).copied();
        let frames_left = if let Some(frames) = script_frames {
            frames
        } else if frame != timer.last_tick_frame
            && timer.is_countdown
            && timer.remaining_frames >= 0
        {
            timer.remaining_frames.saturating_sub(1)
        } else {
            timer.remaining_frames
        };
        timer.remaining_frames = frames_left;
        timer.last_tick_frame = frame;
        let ready_secs = if frames_left > 0 {
            (frames_left as f32 * (1.0 / 30.0)) as i32
        } else {
            0
        };
        timer.use_ready_font = timer.is_countdown && ready_secs == 0;
        timer.display_text = if timer.is_countdown {
            let min = ready_secs / 60;
            let sec = ready_secs - min * 60;
            if sec >= 10 {
                format!("{} {min}:{sec}", timer.text)
            } else {
                format!("{} {min}:0{sec}", timer.text)
            }
        } else {
            format!("{} {frames_left}", timer.text)
        };
        if timer.is_countdown && ready_secs == 0 && flash_duration != 0 {
            let next_flash = i64::from(last_flash) + i64::from(flash_duration);
            if i64::from(frame as i32) >= next_flash {
                used_flash = !used_flash;
                last_flash = frame as i32;
            }
            timer.draw_color = if used_flash {
                timer.color
            } else {
                flash_color
            };
        } else {
            timer.draw_color = if timer.use_ready_font {
                ready_color
            } else {
                timer.color
            };
        }
    }
    hud.named_timer_flash.used_flash_color = used_flash;
    hud.named_timer_flash.last_flash_frame = last_flash;
}

fn step_to_frame(hud: &mut LiveHud, frame: u32) {
    if hud.last_step_frame == frame && frame != 0 {
        return;
    }
    hud.last_step_frame = frame;
    step_subtitle(hud, frame);
    step_named_timers(hud, frame);
}

pub(crate) fn military_subtitle_is_active(hud: &LiveHud) -> bool {
    hud.subtitle.is_some()
}

/// Draw the caption and its cursor using the same display strings and font metrics.
pub(crate) fn paint_live_military_subtitle(
    hud: &mut LiveHud,
    renderer: &mut UIRenderer,
    viewport: (f32, f32),
) {
    let Some(subtitle) = hud.subtitle.as_mut() else {
        return;
    };
    let (width, height) = viewport;
    let x = (subtitle.position.0 * (width / 800.0)) as i32;
    let mut y = (subtitle.position.1 * (height / 600.0)) as i32;
    let font_scale =
        (1.0 + (width / 800.0 - 1.0) * hud.caption_resolution_adjustment).clamp(1.0, 2.0);
    let drop_color = subtitle.color & 0xff00_0000;
    let final_line = subtitle.display_lines.len() - 1;
    for (index, line) in subtitle.display_lines.iter_mut().enumerate() {
        let face = &hud.caption_fonts[usize::from(index > 0)];
        let point_size = ((face.size as f32 * font_scale) as i32).clamp(1, 100);
        if line.get_font().is_none_or(|font| {
            font.desc.size != point_size || font.desc.bold != face.bold || font.desc.name != face.name
        }) {
            let desc = FontDesc::new(&face.name, point_size, face.bold);
            let font = renderer
                .registered_font(&desc)
                .or_else(|| GameFont::new(desc).ok().map(Arc::new));
            if let Some(font) = font {
                line.set_font(font);
            }
        }
        line.draw_with_renderer(renderer, x, y, subtitle.color, drop_color, 1, 1);
        let (advance, line_height) = line.get_size();
        if index == final_line && subtitle.block_drawn {
            let cell = line.get_font().map_or(line_height, |font| font.height);
            // Leave one pixel after typed text for the raster's right bearing.
            let cursor_x = x + advance + i32::from(advance > 0);
            renderer.draw_rect(
                UIRect::new(
                    cursor_x as f32,
                    y as f32,
                    (cell as f32 * 0.8).trunc(),
                    cell as f32,
                ),
                argb_to_rgba(subtitle.color),
                0.0,
            );
        }
        y += line_height;
    }
}

#[cfg(test)]
pub(super) fn live_military_subtitle_draw(
    hud: &mut LiveHud,
    frame: u32,
) -> Option<(String, bool, u32, (f32, f32))> {
    step_to_frame(hud, frame);
    hud.subtitle.as_ref().map(|s| {
        let text = s
            .display_lines
            .iter()
            .map(DisplayString::get_text)
            .collect::<Vec<_>>()
            .join("\n");
        (text, s.block_drawn, s.color, s.position)
    })
}

/// Formatted named-timer lines (text, x-fraction, color, ready-font).
pub fn live_named_timer_draw(hud: &mut LiveHud, frame: u32) -> Vec<(String, u32, bool)> {
    (|hud: &mut LiveHud| {
        step_to_frame(hud, frame);
        if !hud.show_named_timers {
            return Vec::new();
        }
        hud.named_timers
            .iter()
            .filter(|t| !t.display_text.is_empty())
            .map(|t| (t.display_text.clone(), t.draw_color, t.use_ready_font))
            .collect()
    })(hud)
}

fn argb_to_rgba(color: u32) -> [f32; 4] {
    let a = ((color >> 24) & 0xFF) as f32 / 255.0;
    let r = ((color >> 16) & 0xFF) as f32 / 255.0;
    let g = ((color >> 8) & 0xFF) as f32 / 255.0;
    let b = (color & 0xFF) as f32 / 255.0;
    [r, g, b, a]
}

/// C++ InGameUI.cpp:3654-3677 — READY strip blinks flash color vs default.
pub fn live_superweapon_draw_style(hud: &mut LiveHud, frame: u32, ready: bool) -> ([f32; 4], f32) {
    (|hud: &mut LiveHud| {
        let mut state = super::SuperweaponFlashState {
            used_flash_color: hud.superweapon_used_flash_color,
            last_flash_frame: hud.superweapon_last_flash_frame,
        };
        let style = super::superweapon_ready_draw_style_with_sizes(
            frame,
            ready,
            hud.countdown_style.superweapon_flash_duration,
            argb_to_rgba(hud.countdown_style.superweapon_flash_color),
            hud.countdown_style.superweapon_normal_point_size,
            hud.countdown_style.superweapon_ready_point_size,
            &mut state,
        );
        hud.superweapon_used_flash_color = state.used_flash_color;
        hud.superweapon_last_flash_frame = state.last_flash_frame;
        style
    })(hud)
}

pub fn step_live_hud(hud: &mut LiveHud, frame: u32) {
    (|hud: &mut LiveHud| step_to_frame(hud, frame))(hud);
}


#[cfg(test)]
pub(super) fn caption_manager(label: &str, text: &str) -> crate::gui::window_manager::WindowManager {
    let mut manager = crate::gui::window_manager::WindowManager::new();
    let mut catalog = crate::game_text::GameText::default();
    catalog.replace_map_strings(&format!("{label}\n\"{text}\"\nEND\n"));
    manager.admit_game_text(Arc::new(std::sync::RwLock::new(catalog)));
    manager
}

#[cfg(test)]
mod live_hud_tests {
    use super::*;

    #[test]
    fn archived_named_timer_flash_deadline_can_exceed_signed_frame_range() {
        let mut hud = LiveHud::new();
        add_named_timer(&mut hud, "Ready", "Ready", true);
        hud.named_timer_flash.last_flash_frame = i32::MAX;
        let saved = hud.named_timer_flash;

        assert_eq!(live_named_timer_draw(&mut hud, 1).len(), 1);
        assert_eq!(hud.named_timer_flash, saved);
    }

    #[test]
    fn military_caption_uses_the_receiving_map_even_when_another_client_shares_the_label() {
        crate::test_support::ensure_ambient_host();
        game_engine::common::ini::ini_language::init_global_language();
        let mut first = caption_manager("SCRIPT:Orders", "Hold");
        let mut second = caption_manager("SCRIPT:Orders", "Move");
        let mut a = LiveHud::new();
        let mut b = LiveHud::new();
        apply_military_caption_speed(&mut a, 0);
        apply_military_caption_speed(&mut b, 0);
        start_military_subtitle(&mut a, "SCRIPT:Orders", 5000, 1, &mut first);
        start_military_subtitle(&mut b, "SCRIPT:Orders", 5000, 1, &mut second);
        let first_char = 2 + super::super::InGameUI::military_caption_delay_frames();
        for frame in first_char..first_char + 4 {
            step_live_hud(&mut a, frame);
            step_live_hud(&mut b, frame);
        }
        assert_eq!(live_military_subtitle_draw(&mut a, first_char + 3).unwrap().0, "Hold");
        assert_eq!(live_military_subtitle_draw(&mut b, first_char + 3).unwrap().0, "Move");
    }

    #[test]
    fn military_caption_speed_zero_types_every_frame_and_authored_speed_is_honored() {
        crate::test_support::ensure_ambient_host();
        game_engine::common::ini::ini_language::init_global_language();
        let mut wm = caption_manager("SCRIPT:SpeedTest", "ABC");

        // Speed 0 (C++ GlobalLanguage default): types 1 char every frame after delay.
        let mut fast = LiveHud::new();
        apply_military_caption_speed(&mut fast, 0);
        start_military_subtitle(&mut fast, "SCRIPT:SpeedTest", 5000, 1, &mut wm);
        let delay = super::super::InGameUI::military_caption_delay_frames();
        // First char types on frame 1 + delay + 1; with speed 0, next char types on the very next frame.
        let f1 = 1 + delay + 1;
        assert_eq!(live_military_subtitle_draw(&mut fast, f1).unwrap().0, "A");
        assert_eq!(live_military_subtitle_draw(&mut fast, f1 + 1).unwrap().0, "AB");
        assert_eq!(live_military_subtitle_draw(&mut fast, f1 + 2).unwrap().0, "ABC");

        // Authored speed 3: waits 3 frames between characters (incrementOnFrame = frame + 3).
        let mut slow = LiveHud::new();
        apply_military_caption_speed(&mut slow, 3);
        start_military_subtitle(&mut slow, "SCRIPT:SpeedTest", 5000, 1, &mut wm);
        assert_eq!(live_military_subtitle_draw(&mut slow, f1).unwrap().0, "A");
        assert_eq!(live_military_subtitle_draw(&mut slow, f1 + 3).unwrap().0, "A");
        assert_eq!(live_military_subtitle_draw(&mut slow, f1 + 4).unwrap().0, "AB");
    }

    #[test]
    fn live_hud_countdown_style_matches_cpp_defaults_and_admits_authored_values() {
        let mut hud = LiveHud::new();
        // C++ InGameUI.cpp:982-990 constructor defaults: 1 frame, white flash, 10pt ready font.
        let (c0, s0) = live_superweapon_draw_style(&mut hud, 0, true);
        assert_eq!(s0, 10.0);
        assert_eq!(c0, [1.0, 1.0, 1.0, 1.0]);
        let (c1, s1) = live_superweapon_draw_style(&mut hud, 1, true);
        assert_eq!(s1, 10.0);
        assert_eq!(c1, [1.0, 1.0, 1.0, 1.0]);

        // Authored InGameUI.ini / Language.ini values take effect immediately.
        let authored = LiveCountdownStyle {
            superweapon_position: (0.65, 0.72),
            superweapon_flash_duration: 10,
            superweapon_flash_color: 0xFFFF_0000,
            superweapon_normal_point_size: 11.0,
            superweapon_ready_point_size: 14.0,
            named_timer_position: (0.08, 0.68),
            named_timer_flash_duration: 0,
            named_timer_normal_color: 0xFF00_FF00,
            named_timer_ready_color: 0xFF11_2233,
            named_timer_flash_color: 0xFF44_5566,
            named_timer_normal_point_size: 9.0,
            named_timer_ready_point_size: 13.0,
        };
        apply_countdown_style(&mut hud, authored);
        reset_live_hud(&mut hud);
        assert_eq!(live_hud_countdown_style(&hud), authored);

        let (_, idle_size) = live_superweapon_draw_style(&mut hud, 1, false);
        assert_eq!(idle_size, 11.0);
        let (ready_c0, ready_size) = live_superweapon_draw_style(&mut hud, 1, true);
        assert_eq!(ready_size, 14.0);
        assert_eq!(ready_c0, [1.0, 1.0, 1.0, 1.0]);
        let (ready_c1, _) = live_superweapon_draw_style(&mut hud, 11, true);
        assert_eq!(ready_c1, [1.0, 0.0, 0.0, 1.0]);

        // Named timer with flash_duration == 0 uses authored ready color.
        add_named_timer(&mut hud, "Objective", "Objective:", true);
        let drawn = live_named_timer_draw(&mut hud, 1);
        assert_eq!(drawn.len(), 1);
        assert_eq!(drawn[0].1, 0xFF11_2233);
        assert!(drawn[0].2);
    }
}
