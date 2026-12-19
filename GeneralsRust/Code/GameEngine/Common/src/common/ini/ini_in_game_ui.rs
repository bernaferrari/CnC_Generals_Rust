//! INI parser for InGameUI settings
//!
//! Corresponds to C++ INI::parseInGameUIDefinition in InGameUI.cpp
//! Parses UI configuration for in-game elements like messages, captions, and superweapon countdowns.

use crate::common::owned_lock::{ProjectedReadGuard, ProjectedWriteGuard};
use crate::common::ini::{FieldParse, INI, INIError, INIResult, ini};
use std::sync::{OnceLock, RwLock};

/// 2D integer coordinate
pub use crate::common::system::geometry::ICoord2D;

/// 2D floating-point coordinate
pub use crate::common::system::geometry::Coord2D;

/// RGBA color as integers (0-255)
#[derive(Debug, Clone, Copy, Default)]
pub struct RGBAColorInt {
    pub red: u8,
    pub green: u8,
    pub blue: u8,
    pub alpha: u8,
}

impl RGBAColorInt {
    pub fn new(red: u8, green: u8, blue: u8, alpha: u8) -> Self {
        Self {
            red,
            green,
            blue,
            alpha,
        }
    }
}

/// In-game UI settings structure
/// Matches C++ InGameUI class members parsed from INI
#[derive(Debug, Clone)]
pub struct InGameUISettings {
    // Selection settings
    pub max_selection_size: i32,

    // Message display settings
    pub message_color1: u32,
    pub message_color2: u32,
    pub message_position: ICoord2D,
    pub message_font: String,
    pub message_point_size: i32,
    pub message_bold: bool,
    pub message_delay_ms: i32,

    // Military caption settings
    pub military_caption_color: RGBAColorInt,
    pub military_caption_position: ICoord2D,
    pub military_caption_title_font: String,
    pub military_caption_title_point_size: i32,
    pub military_caption_title_bold: bool,
    pub military_caption_font: String,
    pub military_caption_point_size: i32,
    pub military_caption_bold: bool,
    pub military_caption_randomize_typing: bool,
    pub military_caption_speed: i32,

    // Superweapon countdown settings
    pub superweapon_position: Coord2D,
    pub superweapon_flash_duration: f32,
    pub superweapon_flash_color: u32,
    pub superweapon_normal_font: String,
    pub superweapon_normal_point_size: i32,
    pub superweapon_normal_bold: bool,
    pub superweapon_ready_font: String,
    pub superweapon_ready_point_size: i32,
    pub superweapon_ready_bold: bool,

    // Named timer countdown settings
    pub named_timer_position: Coord2D,
    pub named_timer_flash_duration: f32,
    pub named_timer_flash_color: u32,
    pub named_timer_normal_font: String,
    pub named_timer_normal_point_size: i32,
    pub named_timer_normal_bold: bool,
    pub named_timer_normal_color: u32,
    pub named_timer_ready_font: String,
    pub named_timer_ready_point_size: i32,
    pub named_timer_ready_bold: bool,
    pub named_timer_ready_color: u32,

    // Floating text settings (C++: s_fieldParseTable lines 806-808)
    pub floating_text_timeout: u32,
    pub floating_text_move_up_speed: f32,
    pub floating_text_vanish_rate: f32,

    // Popup message settings (C++: s_fieldParseTable line 810)
    pub popup_message_color: u32,

    // Drawable caption settings (C++: s_fieldParseTable lines 812-815)
    pub drawable_caption_font: String,
    pub drawable_caption_point_size: i32,
    pub drawable_caption_bold: bool,
    pub drawable_caption_color: u32,

    // Scroll anchor settings (C++: s_fieldParseTable lines 817-818)
    pub draw_rmb_scroll_anchor: bool,
    pub move_rmb_scroll_anchor: bool,
}

impl Default for InGameUISettings {
    fn default() -> Self {
        Self {
            // Selection defaults
            max_selection_size: -1, // -1 means no limit

            // Message defaults (matching C++ constructor)
            message_color1: make_color(255, 255, 255, 255),
            message_color2: make_color(180, 180, 180, 255),
            message_position: ICoord2D { x: 10, y: 10 },
            message_font: "Arial".to_string(),
            message_point_size: 10,
            message_bold: false,
            message_delay_ms: 5000,

            // Military caption defaults
            military_caption_color: RGBAColorInt::new(200, 200, 30, 255),
            military_caption_position: ICoord2D { x: 10, y: 380 },
            military_caption_title_font: "Courier".to_string(),
            military_caption_title_point_size: 12,
            military_caption_title_bold: true,
            military_caption_font: "Courier".to_string(),
            military_caption_point_size: 12,
            military_caption_bold: false,
            military_caption_randomize_typing: false,
            military_caption_speed: 1,

            // Superweapon countdown defaults (C++ constructor: InGameUI.cpp:980-990)
            superweapon_position: Coord2D { x: 0.7, y: 0.7 },
            superweapon_flash_duration: 1.0,
            superweapon_flash_color: make_color(255, 255, 255, 255),
            superweapon_normal_font: "Arial".to_string(),
            superweapon_normal_point_size: 10,
            superweapon_normal_bold: false,
            superweapon_ready_font: "Arial".to_string(),
            superweapon_ready_point_size: 10,
            superweapon_ready_bold: false,

            // Named timer defaults (C++ constructor: InGameUI.cpp:995-1008)
            named_timer_position: Coord2D { x: 0.05, y: 0.7 },
            named_timer_flash_duration: 1.0,
            named_timer_flash_color: make_color(0, 255, 255, 255),
            named_timer_normal_font: "Arial".to_string(),
            named_timer_normal_point_size: 10,
            named_timer_normal_bold: false,
            named_timer_normal_color: make_color(255, 255, 0, 255),
            named_timer_ready_font: "Arial".to_string(),
            named_timer_ready_point_size: 10,
            named_timer_ready_bold: false,
            named_timer_ready_color: make_color(255, 0, 255, 255),

            // Floating text defaults (C++ constructor: InGameUI.cpp:1013-1015)
            floating_text_timeout: 10,
            floating_text_move_up_speed: 1.0,
            floating_text_vanish_rate: 0.1,

            // Popup message defaults (C++ constructor: InGameUI.cpp:925)
            popup_message_color: make_color(255, 255, 255, 255),

            // Drawable caption defaults (C++ constructor: InGameUI.cpp:1017-1020)
            drawable_caption_font: "Arial".to_string(),
            drawable_caption_point_size: 10,
            drawable_caption_bold: false,
            drawable_caption_color: make_color(255, 255, 255, 255),

            // Scroll anchor defaults (C++ constructor: InGameUI.cpp:1022-1023)
            draw_rmb_scroll_anchor: false,
            move_rmb_scroll_anchor: false,
        }
    }
}

/// Make a color value from RGBA components (matching C++ GameMakeColor)
fn make_color(r: u8, g: u8, b: u8, a: u8) -> u32 {
    ((a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
}

/// Field parse table for InGameUI settings
/// Matches C++ s_fieldParseTable in InGameUI.cpp
const INGAME_UI_FIELD_PARSE_TABLE: &[FieldParse<InGameUISettings>] = &[
    FieldParse {
        token: "MaxSelectionSize",
        parse: parse_max_selection_size,
    },
    FieldParse {
        token: "MessageColor1",
        parse: parse_message_color1,
    },
    FieldParse {
        token: "MessageColor2",
        parse: parse_message_color2,
    },
    FieldParse {
        token: "MessagePosition",
        parse: parse_message_position,
    },
    FieldParse {
        token: "MessageFont",
        parse: parse_message_font,
    },
    FieldParse {
        token: "MessagePointSize",
        parse: parse_message_point_size,
    },
    FieldParse {
        token: "MessageBold",
        parse: parse_message_bold,
    },
    FieldParse {
        token: "MessageDelayMS",
        parse: parse_message_delay_ms,
    },
    FieldParse {
        token: "MilitaryCaptionColor",
        parse: parse_military_caption_color,
    },
    FieldParse {
        token: "MilitaryCaptionPosition",
        parse: parse_military_caption_position,
    },
    FieldParse {
        token: "MilitaryCaptionTitleFont",
        parse: parse_military_caption_title_font,
    },
    FieldParse {
        token: "MilitaryCaptionTitlePointSize",
        parse: parse_military_caption_title_point_size,
    },
    FieldParse {
        token: "MilitaryCaptionTitleBold",
        parse: parse_military_caption_title_bold,
    },
    FieldParse {
        token: "MilitaryCaptionFont",
        parse: parse_military_caption_font,
    },
    FieldParse {
        token: "MilitaryCaptionPointSize",
        parse: parse_military_caption_point_size,
    },
    FieldParse {
        token: "MilitaryCaptionBold",
        parse: parse_military_caption_bold,
    },
    FieldParse {
        token: "MilitaryCaptionRandomizeTyping",
        parse: parse_military_caption_randomize_typing,
    },
    FieldParse {
        token: "MilitaryCaptionSpeed",
        parse: parse_military_caption_speed,
    },
    FieldParse {
        token: "SuperweaponCountdownPosition",
        parse: parse_superweapon_position,
    },
    FieldParse {
        token: "SuperweaponCountdownFlashDuration",
        parse: parse_superweapon_flash_duration,
    },
    FieldParse {
        token: "SuperweaponCountdownFlashColor",
        parse: parse_superweapon_flash_color,
    },
    FieldParse {
        token: "SuperweaponCountdownNormalFont",
        parse: parse_superweapon_normal_font,
    },
    FieldParse {
        token: "SuperweaponCountdownNormalPointSize",
        parse: parse_superweapon_normal_point_size,
    },
    FieldParse {
        token: "SuperweaponCountdownNormalBold",
        parse: parse_superweapon_normal_bold,
    },
    FieldParse {
        token: "SuperweaponCountdownReadyFont",
        parse: parse_superweapon_ready_font,
    },
    FieldParse {
        token: "SuperweaponCountdownReadyPointSize",
        parse: parse_superweapon_ready_point_size,
    },
    FieldParse {
        token: "SuperweaponCountdownReadyBold",
        parse: parse_superweapon_ready_bold,
    },
    FieldParse {
        token: "NamedTimerCountdownPosition",
        parse: parse_named_timer_position,
    },
    FieldParse {
        token: "NamedTimerCountdownFlashDuration",
        parse: parse_named_timer_flash_duration,
    },
    FieldParse {
        token: "NamedTimerCountdownFlashColor",
        parse: parse_named_timer_flash_color,
    },
    FieldParse {
        token: "NamedTimerCountdownNormalFont",
        parse: parse_named_timer_normal_font,
    },
    FieldParse {
        token: "NamedTimerCountdownNormalPointSize",
        parse: parse_named_timer_normal_point_size,
    },
    FieldParse {
        token: "NamedTimerCountdownNormalBold",
        parse: parse_named_timer_normal_bold,
    },
    FieldParse {
        token: "NamedTimerCountdownNormalColor",
        parse: parse_named_timer_normal_color,
    },
    FieldParse {
        token: "NamedTimerCountdownReadyFont",
        parse: parse_named_timer_ready_font,
    },
    FieldParse {
        token: "NamedTimerCountdownReadyPointSize",
        parse: parse_named_timer_ready_point_size,
    },
    FieldParse {
        token: "NamedTimerCountdownReadyBold",
        parse: parse_named_timer_ready_bold,
    },
    FieldParse {
        token: "NamedTimerCountdownReadyColor",
        parse: parse_named_timer_ready_color,
    },
    FieldParse {
        token: "FloatingTextTimeOut",
        parse: parse_floating_text_timeout,
    },
    FieldParse {
        token: "FloatingTextMoveUpSpeed",
        parse: parse_floating_text_move_up_speed,
    },
    FieldParse {
        token: "FloatingTextVanishRate",
        parse: parse_floating_text_vanish_rate,
    },
    FieldParse {
        token: "PopupMessageColor",
        parse: parse_popup_message_color,
    },
    FieldParse {
        token: "DrawableCaptionFont",
        parse: parse_drawable_caption_font,
    },
    FieldParse {
        token: "DrawableCaptionPointSize",
        parse: parse_drawable_caption_point_size,
    },
    FieldParse {
        token: "DrawableCaptionBold",
        parse: parse_drawable_caption_bold,
    },
    FieldParse {
        token: "DrawableCaptionColor",
        parse: parse_drawable_caption_color,
    },
    FieldParse {
        token: "DrawRMBScrollAnchor",
        parse: parse_draw_rmb_scroll_anchor,
    },
    FieldParse {
        token: "MoveRMBScrollAnchor",
        parse: parse_move_rmb_scroll_anchor,
    },
];

// Field parser functions

fn parse_max_selection_size(
    ini: &mut INI,
    target: &mut InGameUISettings,
    _tokens: &[&str],
) -> INIResult<()> {
    target.max_selection_size = ini.parse_next_int()?;
    Ok(())
}

fn parse_message_color1(
    ini: &mut INI,
    target: &mut InGameUISettings,
    _tokens: &[&str],
) -> INIResult<()> {
    target.message_color1 = ini.parse_color_int()?;
    Ok(())
}

fn parse_message_color2(
    ini: &mut INI,
    target: &mut InGameUISettings,
    _tokens: &[&str],
) -> INIResult<()> {
    target.message_color2 = ini.parse_color_int()?;
    Ok(())
}

fn parse_message_position(
    ini: &mut INI,
    target: &mut InGameUISettings,
    _tokens: &[&str],
) -> INIResult<()> {
    let x = ini.scan_int_from_sub_token("X")?;
    let y = ini.scan_int_from_sub_token("Y")?;
    target.message_position = ICoord2D { x, y };
    Ok(())
}

fn parse_message_font(
    ini: &mut INI,
    target: &mut InGameUISettings,
    _tokens: &[&str],
) -> INIResult<()> {
    target.message_font = ini.parse_quoted_ascii_string()?;
    Ok(())
}

fn parse_message_point_size(
    ini: &mut INI,
    target: &mut InGameUISettings,
    _tokens: &[&str],
) -> INIResult<()> {
    target.message_point_size = ini.parse_next_int()?;
    Ok(())
}

fn parse_message_bold(
    ini: &mut INI,
    target: &mut InGameUISettings,
    _tokens: &[&str],
) -> INIResult<()> {
    target.message_bold = ini.parse_next_bool()?;
    Ok(())
}

fn parse_message_delay_ms(
    ini: &mut INI,
    target: &mut InGameUISettings,
    _tokens: &[&str],
) -> INIResult<()> {
    target.message_delay_ms = ini.parse_next_int()?;
    Ok(())
}

fn parse_military_caption_color(
    ini: &mut INI,
    target: &mut InGameUISettings,
    _tokens: &[&str],
) -> INIResult<()> {
    // Parse R: G: B: A: format
    let r = ini.scan_int_from_sub_token("R")? as u8;
    let g = ini.scan_int_from_sub_token("G")? as u8;
    let b = ini.scan_int_from_sub_token("B")? as u8;
    let a = ini.scan_int_from_sub_token("A")? as u8;
    target.military_caption_color = RGBAColorInt::new(r, g, b, a);
    Ok(())
}

fn parse_military_caption_position(
    ini: &mut INI,
    target: &mut InGameUISettings,
    _tokens: &[&str],
) -> INIResult<()> {
    let x = ini.scan_int_from_sub_token("X")?;
    let y = ini.scan_int_from_sub_token("Y")?;
    target.military_caption_position = ICoord2D { x, y };
    Ok(())
}

fn parse_military_caption_title_font(
    ini: &mut INI,
    target: &mut InGameUISettings,
    _tokens: &[&str],
) -> INIResult<()> {
    target.military_caption_title_font = ini.parse_quoted_ascii_string()?;
    Ok(())
}

fn parse_military_caption_title_point_size(
    ini: &mut INI,
    target: &mut InGameUISettings,
    _tokens: &[&str],
) -> INIResult<()> {
    target.military_caption_title_point_size = ini.parse_next_int()?;
    Ok(())
}

fn parse_military_caption_title_bold(
    ini: &mut INI,
    target: &mut InGameUISettings,
    _tokens: &[&str],
) -> INIResult<()> {
    target.military_caption_title_bold = ini.parse_next_bool()?;
    Ok(())
}

fn parse_military_caption_font(
    ini: &mut INI,
    target: &mut InGameUISettings,
    _tokens: &[&str],
) -> INIResult<()> {
    target.military_caption_font = ini.parse_quoted_ascii_string()?;
    Ok(())
}

fn parse_military_caption_point_size(
    ini: &mut INI,
    target: &mut InGameUISettings,
    _tokens: &[&str],
) -> INIResult<()> {
    target.military_caption_point_size = ini.parse_next_int()?;
    Ok(())
}

fn parse_military_caption_bold(
    ini: &mut INI,
    target: &mut InGameUISettings,
    _tokens: &[&str],
) -> INIResult<()> {
    target.military_caption_bold = ini.parse_next_bool()?;
    Ok(())
}

fn parse_military_caption_randomize_typing(
    ini: &mut INI,
    target: &mut InGameUISettings,
    _tokens: &[&str],
) -> INIResult<()> {
    target.military_caption_randomize_typing = ini.parse_next_bool()?;
    Ok(())
}

fn parse_military_caption_speed(
    ini: &mut INI,
    target: &mut InGameUISettings,
    _tokens: &[&str],
) -> INIResult<()> {
    target.military_caption_speed = ini.parse_next_int()?;
    Ok(())
}

fn parse_superweapon_position(
    ini: &mut INI,
    target: &mut InGameUISettings,
    _tokens: &[&str],
) -> INIResult<()> {
    let x = ini.scan_real_from_sub_token("X")?;
    let y = ini.scan_real_from_sub_token("Y")?;
    target.superweapon_position = Coord2D { x, y };
    Ok(())
}

fn parse_superweapon_flash_duration(
    ini: &mut INI,
    target: &mut InGameUISettings,
    _tokens: &[&str],
) -> INIResult<()> {
    let token = ini.get_next_token()?;
    target.superweapon_flash_duration = INI::parse_duration_real(&token)?;
    Ok(())
}

fn parse_superweapon_flash_color(
    ini: &mut INI,
    target: &mut InGameUISettings,
    _tokens: &[&str],
) -> INIResult<()> {
    target.superweapon_flash_color = ini.parse_color_int()?;
    Ok(())
}

fn parse_superweapon_normal_font(
    ini: &mut INI,
    target: &mut InGameUISettings,
    _tokens: &[&str],
) -> INIResult<()> {
    target.superweapon_normal_font = ini.parse_quoted_ascii_string()?;
    Ok(())
}

fn parse_superweapon_normal_point_size(
    ini: &mut INI,
    target: &mut InGameUISettings,
    _tokens: &[&str],
) -> INIResult<()> {
    target.superweapon_normal_point_size = ini.parse_next_int()?;
    Ok(())
}

fn parse_superweapon_normal_bold(
    ini: &mut INI,
    target: &mut InGameUISettings,
    _tokens: &[&str],
) -> INIResult<()> {
    target.superweapon_normal_bold = ini.parse_next_bool()?;
    Ok(())
}

fn parse_superweapon_ready_font(
    ini: &mut INI,
    target: &mut InGameUISettings,
    _tokens: &[&str],
) -> INIResult<()> {
    target.superweapon_ready_font = ini.parse_quoted_ascii_string()?;
    Ok(())
}

fn parse_superweapon_ready_point_size(
    ini: &mut INI,
    target: &mut InGameUISettings,
    _tokens: &[&str],
) -> INIResult<()> {
    target.superweapon_ready_point_size = ini.parse_next_int()?;
    Ok(())
}

fn parse_superweapon_ready_bold(
    ini: &mut INI,
    target: &mut InGameUISettings,
    _tokens: &[&str],
) -> INIResult<()> {
    target.superweapon_ready_bold = ini.parse_next_bool()?;
    Ok(())
}

fn parse_named_timer_position(
    ini: &mut INI,
    target: &mut InGameUISettings,
    _tokens: &[&str],
) -> INIResult<()> {
    let x = ini.scan_real_from_sub_token("X")?;
    let y = ini.scan_real_from_sub_token("Y")?;
    target.named_timer_position = Coord2D { x, y };
    Ok(())
}

fn parse_named_timer_flash_duration(
    ini: &mut INI,
    target: &mut InGameUISettings,
    _tokens: &[&str],
) -> INIResult<()> {
    let token = ini.get_next_token()?;
    target.named_timer_flash_duration = INI::parse_duration_real(&token)?;
    Ok(())
}

fn parse_named_timer_flash_color(
    ini: &mut INI,
    target: &mut InGameUISettings,
    _tokens: &[&str],
) -> INIResult<()> {
    target.named_timer_flash_color = ini.parse_color_int()?;
    Ok(())
}

fn parse_named_timer_normal_font(
    ini: &mut INI,
    target: &mut InGameUISettings,
    _tokens: &[&str],
) -> INIResult<()> {
    target.named_timer_normal_font = ini.parse_quoted_ascii_string()?;
    Ok(())
}

fn parse_named_timer_normal_point_size(
    ini: &mut INI,
    target: &mut InGameUISettings,
    _tokens: &[&str],
) -> INIResult<()> {
    target.named_timer_normal_point_size = ini.parse_next_int()?;
    Ok(())
}

fn parse_named_timer_normal_bold(
    ini: &mut INI,
    target: &mut InGameUISettings,
    _tokens: &[&str],
) -> INIResult<()> {
    target.named_timer_normal_bold = ini.parse_next_bool()?;
    Ok(())
}

fn parse_named_timer_normal_color(
    ini: &mut INI,
    target: &mut InGameUISettings,
    _tokens: &[&str],
) -> INIResult<()> {
    target.named_timer_normal_color = ini.parse_color_int()?;
    Ok(())
}

fn parse_named_timer_ready_font(
    ini: &mut INI,
    target: &mut InGameUISettings,
    _tokens: &[&str],
) -> INIResult<()> {
    target.named_timer_ready_font = ini.parse_quoted_ascii_string()?;
    Ok(())
}

fn parse_named_timer_ready_point_size(
    ini: &mut INI,
    target: &mut InGameUISettings,
    _tokens: &[&str],
) -> INIResult<()> {
    target.named_timer_ready_point_size = ini.parse_next_int()?;
    Ok(())
}

fn parse_named_timer_ready_bold(
    ini: &mut INI,
    target: &mut InGameUISettings,
    _tokens: &[&str],
) -> INIResult<()> {
    target.named_timer_ready_bold = ini.parse_next_bool()?;
    Ok(())
}

fn parse_named_timer_ready_color(
    ini: &mut INI,
    target: &mut InGameUISettings,
    _tokens: &[&str],
) -> INIResult<()> {
    target.named_timer_ready_color = ini.parse_color_int()?;
    Ok(())
}

fn parse_floating_text_timeout(
    ini: &mut INI,
    target: &mut InGameUISettings,
    _tokens: &[&str],
) -> INIResult<()> {
    let token = ini.get_next_token()?;
    target.floating_text_timeout = INI::parse_duration_unsigned_int(&token)?;
    Ok(())
}

fn parse_floating_text_move_up_speed(
    ini: &mut INI,
    target: &mut InGameUISettings,
    _tokens: &[&str],
) -> INIResult<()> {
    let token = ini.get_next_token()?;
    target.floating_text_move_up_speed = INI::parse_velocity_real(&token)?;
    Ok(())
}

fn parse_floating_text_vanish_rate(
    ini: &mut INI,
    target: &mut InGameUISettings,
    _tokens: &[&str],
) -> INIResult<()> {
    let token = ini.get_next_token()?;
    target.floating_text_vanish_rate = INI::parse_velocity_real(&token)?;
    Ok(())
}

fn parse_popup_message_color(
    ini: &mut INI,
    target: &mut InGameUISettings,
    _tokens: &[&str],
) -> INIResult<()> {
    target.popup_message_color = ini.parse_color_int()?;
    Ok(())
}

fn parse_drawable_caption_font(
    ini: &mut INI,
    target: &mut InGameUISettings,
    _tokens: &[&str],
) -> INIResult<()> {
    target.drawable_caption_font = ini.parse_quoted_ascii_string()?;
    Ok(())
}

fn parse_drawable_caption_point_size(
    ini: &mut INI,
    target: &mut InGameUISettings,
    _tokens: &[&str],
) -> INIResult<()> {
    target.drawable_caption_point_size = ini.parse_next_int()?;
    Ok(())
}

fn parse_drawable_caption_bold(
    ini: &mut INI,
    target: &mut InGameUISettings,
    _tokens: &[&str],
) -> INIResult<()> {
    target.drawable_caption_bold = ini.parse_next_bool()?;
    Ok(())
}

fn parse_drawable_caption_color(
    ini: &mut INI,
    target: &mut InGameUISettings,
    _tokens: &[&str],
) -> INIResult<()> {
    target.drawable_caption_color = ini.parse_color_int()?;
    Ok(())
}

fn parse_draw_rmb_scroll_anchor(
    ini: &mut INI,
    target: &mut InGameUISettings,
    _tokens: &[&str],
) -> INIResult<()> {
    target.draw_rmb_scroll_anchor = ini.parse_next_bool()?;
    Ok(())
}

fn parse_move_rmb_scroll_anchor(
    ini: &mut INI,
    target: &mut InGameUISettings,
    _tokens: &[&str],
) -> INIResult<()> {
    target.move_rmb_scroll_anchor = ini.parse_next_bool()?;
    Ok(())
}

/// Initialize the InGameUI settings singleton

/// Get a read reference to the InGameUI settings
/// Get a write reference to the InGameUI settings

fn ini_in_game_ui_cell() -> crate::common::owned_lock::ProjectedRwLock<
    crate::common::ini_stores::UiIniDefs,
    InGameUISettings,
> {
    crate::common::common_services::common_services().ini.in_game_ui_handle()
}


pub fn init_in_game_ui_settings() {
    let _ = ini_in_game_ui_cell();
}


pub fn get_in_game_ui_settings()
-> Option<ProjectedReadGuard<crate::common::ini_stores::UiIniDefs, InGameUISettings>> {
    let cell = ini_in_game_ui_cell();
    Some(cell.read_arc())
}


pub fn get_in_game_ui_settings_mut()
-> Option<ProjectedWriteGuard<crate::common::ini_stores::UiIniDefs, InGameUISettings>> {
    let cell = ini_in_game_ui_cell();
    Some(cell.write_arc())
}

/// Parse the InGameUI definition block
/// C++ equivalent: INI::parseInGameUIDefinition
pub fn parse_in_game_ui_definition(ini: &mut INI) -> INIResult<()> {
    init_in_game_ui_settings();

    let mut settings = if let Some(mut guard) = get_in_game_ui_settings_mut() {
        std::mem::take(&mut *guard)
    } else {
        InGameUISettings::default()
    };

    ini.init_from_ini_with_fields_allow_unknown(&mut settings, INGAME_UI_FIELD_PARSE_TABLE)?;

    if let Some(mut guard) = get_in_game_ui_settings_mut() {
        *guard = settings;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_settings() {
        let settings = InGameUISettings::default();
        assert_eq!(settings.max_selection_size, -1);
        assert_eq!(settings.message_position.x, 10);
        assert_eq!(settings.message_position.y, 10);
        assert_eq!(settings.message_font, "Arial");
        assert!(!settings.message_bold);
        assert_eq!(settings.message_delay_ms, 5000);
    }

    #[test]
    fn test_make_color() {
        let color = make_color(255, 128, 64, 32);
        assert_eq!(color, 0x20FF8040);
    }
}
