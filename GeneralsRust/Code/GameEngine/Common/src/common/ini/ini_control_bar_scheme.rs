//! INI Control Bar Scheme parsing module
//! Created: Apr 2002
//! Filename: INIControlBarScheme.cpp
//! Author: Chris Huybregts
//! Purpose: Parse a control Bar Scheme

use super::ini::INILoadType;
use super::ini::{FieldParse, INIError, INIResult, INI};
use super::ini_mapped_image::ICoord2D;
use log::warn;
use std::sync::OnceLock;
use std::collections::HashMap;

/// Maximum control bar scheme image layers (matches C++ MAX_CONTROL_BAR_SCHEME_IMAGE_LAYERS)
const MAX_CONTROL_BAR_SCHEME_IMAGE_LAYERS: usize = 6;
/// Foreground image layer boundary (layers 0-2 are foreground, 3-5 are background)
const CONTROL_BAR_SCHEME_FOREGROUND_IMAGE_LAYERS: usize = 3;

/// Default from ControlBarScheme.cpp and ControlBar.cpp.
pub const DEFAULT_BUILD_UP_CLOCK_COLOR: u32 = 0x6400_0000;

/// Represents a single image entry within a control bar scheme layer
#[derive(Debug, Clone)]
pub struct SchemeImage {
    /// Name of the image (resolved via mapped image collection at draw time)
    pub image_name: String,
    /// Draw position offset
    pub position: ICoord2D,
    /// Draw size
    pub size: ICoord2D,
    /// Layer index (0-5, 0 = top/foreground, 5 = bottom/background)
    pub layer: i32,
}

impl Default for SchemeImage {
    fn default() -> Self {
        Self {
            image_name: String::new(),
            position: ICoord2D { x: 0, y: 0 },
            size: ICoord2D { x: 0, y: 0 },
            layer: 0,
        }
    }
}

/// Parsed `ImagePart` content from a control bar scheme.
#[derive(Debug, Clone, Default)]
pub struct ControlBarSchemeImagePart {
    pub image: SchemeImage,
}

/// Parsed `AnimatingPart` content from a control bar scheme.
#[derive(Debug, Clone, Default)]
pub struct ControlBarSchemeAnimationPart {
    pub name: String,
    pub animation_name: String,
    pub duration_ms: u32,
    pub final_pos: ICoord2D,
    pub image: SchemeImage,
}

/// Animation type for a control bar scheme `AnimatingPart`.
/// Matches C++ `ControlBarSchemeAnimation` enum (`ControlBarScheme.h:77-82`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(i32)]
pub enum AnimType {
    /// `CB_ANIM_SLIDE_RIGHT` (`"SLIDE_RIGHT"` in `AnimTypeNames`, `ControlBarScheme.cpp:145-149`).
    SlideRight = 0,
}

/// Parse an `AnimatingPart` `Animation` token into an [`AnimType`].
/// Matches C++ `AnimTypeNames` (`ControlBarScheme.cpp:145-149`).
pub fn parse_anim_type(name: &str) -> Option<AnimType> {
    if name.trim().eq_ignore_ascii_case("SLIDE_RIGHT") {
        Some(AnimType::SlideRight)
    } else {
        None
    }
}

/// Convert an `AnimatingPart` `Duration` in milliseconds to logic frames (rounded up).
/// Matches C++ `INI::parseDurationUnsignedInt` (`INI.cpp:1693-1697`), used for
/// `ControlBarSchemeAnimation::m_animDuration` (`ControlBarScheme.cpp:893`).
pub fn duration_frames_from_ms(duration_ms: u32) -> u32 {
    let frames = INI::convert_duration_msecs_to_frames(duration_ms as f32);
    frames.ceil().max(0.0) as u32
}

/// Advance one frame of C++ `animSlideRight` (`ControlBarScheme.cpp:1211-1244`).
///
/// Returns `(next_pos, next_start_pos, next_frame)`:
/// - `duration_frames == 0`: no-op, returns inputs unchanged.
/// - `current_frame == duration_frames`: snaps `pos` (both `x` and `y`) back to
///   `start_pos` and resets `frame` to `0`.
/// - `current_frame == 0`: captures `start_pos = current_pos` before stepping.
/// - Otherwise: increments `frame` by 1 and interpolates `pos.x` via
///   `start_pos.x + (((final_pos.x - start_pos.x) * next_frame) / duration_frames)`,
///   leaving `pos.y` unchanged.
///
/// Signed 64-bit arithmetic is used for the intermediate product to avoid
/// unsigned wraparound when `final_pos.x < start_pos.x` or 32-bit overflow.
pub fn slide_right_progress(
    current_pos: ICoord2D,
    start_pos: ICoord2D,
    final_pos: ICoord2D,
    current_frame: u32,
    duration_frames: u32,
) -> (ICoord2D, ICoord2D, u32) {
    if duration_frames == 0 {
        return (current_pos, start_pos, current_frame);
    }

    let mut next_start = start_pos;
    if current_frame == duration_frames {
        return (next_start, next_start, 0);
    }
    if current_frame == 0 {
        next_start = current_pos;
    }

    let next_frame = current_frame.saturating_add(1);
    let delta_x = ((final_pos.x as i64 - next_start.x as i64) * next_frame as i64)
        / duration_frames as i64;
    let next_pos = ICoord2D {
        x: (next_start.x as i64 + delta_x) as i32,
        y: current_pos.y,
    };
    (next_pos, next_start, next_frame)
}

/// Parsed `VideoPart` content from a control bar scheme.
#[derive(Debug, Clone, Default)]
pub struct ControlBarSchemeVideoPart {
    pub name: String,
    pub image: SchemeImage,
    pub properties: HashMap<String, String>,
}

/// Draw function callback type: (image_name, start_x, start_y, end_x, end_y) -> ()
pub type SchemeDrawFunc = fn(&str, i32, i32, i32, i32);

/// Global draw function for scheme images (set once from the rendering layer)
static SCHEME_DRAW_FUNC: OnceLock<SchemeDrawFunc> = OnceLock::new();

/// Set the global draw callback for scheme image rendering.
/// Must be called once before any scheme drawing occurs.
pub fn set_scheme_draw_func(func: SchemeDrawFunc) {
    let _ = SCHEME_DRAW_FUNC.set(func);
}

/// Control bar scheme structure for UI layout configuration
#[derive(Debug, Clone)]
pub struct ControlBarScheme {
    pub name: String,
    pub screen_width: u32,
    pub screen_height: u32,
    pub side_panel_width: u32,
    pub side_panel_height: u32,
    pub button_panel_width: u32,
    pub button_panel_height: u32,
    pub command_bar_width: u32,
    pub command_bar_height: u32,
    pub control_bar_x: i32,
    pub control_bar_y: i32,
    pub control_bar_width: u32,
    pub control_bar_height: u32,
    pub minimap_x: i32,
    pub minimap_y: i32,
    pub minimap_width: u32,
    pub minimap_height: u32,
    pub power_bar_x: i32,
    pub power_bar_y: i32,
    pub power_bar_width: u32,
    pub power_bar_height: u32,
    pub money_display_x: i32,
    pub money_display_y: i32,
    pub money_display_width: u32,
    pub money_display_height: u32,
    pub general_exp_bar_x: i32,
    pub general_exp_bar_y: i32,
    pub general_exp_bar_width: u32,
    pub general_exp_bar_height: u32,
    pub chat_panel_x: i32,
    pub chat_panel_y: i32,
    pub chat_panel_width: u32,
    pub chat_panel_height: u32,
    pub beacon_panel_x: i32,
    pub beacon_panel_y: i32,
    pub beacon_panel_width: u32,
    pub beacon_panel_height: u32,
    pub popup_message_x: i32,
    pub popup_message_y: i32,
    pub popup_message_width: u32,
    pub popup_message_height: u32,
    pub background_image: String,
    pub button_layout: String,
    pub font_name: String,
    pub font_size: u32,
    pub text_color_r: f32,
    pub text_color_g: f32,
    pub text_color_b: f32,
    pub text_color_a: f32,
    pub border_color_r: f32,
    pub border_color_g: f32,
    pub border_color_b: f32,
    pub border_color_a: f32,
    pub highlight_color_r: f32,
    pub highlight_color_g: f32,
    pub highlight_color_b: f32,
    pub highlight_color_a: f32,
    /// Image layers (6 layers total, 0-2 foreground, 3-5 background)
    pub scheme_images: Vec<SchemeImage>,
    /// Parsed `ImagePart` entries, preserved for parity and inspection.
    pub image_parts: Vec<ControlBarSchemeImagePart>,
    /// Parsed `AnimatingPart` entries, preserved for parity and inspection.
    pub animation_parts: Vec<ControlBarSchemeAnimationPart>,
    /// Parsed `VideoPart` entries, preserved for parity and inspection.
    pub video_parts: Vec<ControlBarSchemeVideoPart>,
    /// Screen creation resolution (matches C++ m_ScreenCreationRes)
    pub screen_creation_res: ICoord2D,
    /// Faction side this scheme targets (matches C++ `ControlBarScheme::m_side`,
    /// `ControlBarScheme.h:121`, parsed via `"Side"` at `ControlBarScheme.cpp:60`).
    pub side: String,
    pub build_up_clock_color: u32,
    pub command_bar_border_color: u32,
    pub button_border_build_color: Option<u32>,
    pub button_border_action_color: Option<u32>,
    pub button_border_upgrade_color: Option<u32>,
    pub button_border_system_color: Option<u32>,
    // --- C++ ControlBarScheme fixed-HUD button art (ControlBarScheme.cpp field
    // table, "…ButtonEnable/Hightlited/Pushed/Disabled" mapped-image names) ---
    pub options_button_enable: String,
    pub options_button_hightlited: String,
    pub options_button_pushed: String,
    pub options_button_disabled: String,
    pub idle_worker_button_enable: String,
    pub idle_worker_button_hightlited: String,
    pub idle_worker_button_pushed: String,
    pub idle_worker_button_disabled: String,
    pub buddy_button_enable: String,
    pub buddy_button_hightlited: String,
    pub buddy_button_pushed: String,
    pub buddy_button_disabled: String,
    pub beacon_button_enable: String,
    pub beacon_button_hightlited: String,
    pub beacon_button_pushed: String,
    pub beacon_button_disabled: String,
    pub general_button_enable: String,
    pub general_button_hightlited: String,
    pub general_button_pushed: String,
    pub general_button_disabled: String,
    pub u_attack_button_enable: String,
    pub u_attack_button_hightlited: String,
    pub u_attack_button_pushed: String,
    pub min_max_button_enable: String,
    pub min_max_button_hightlited: String,
    pub min_max_button_pushed: String,
    pub toggle_button_up_in: String,
    pub toggle_button_up_on: String,
    pub toggle_button_up_pushed: String,
    pub toggle_button_down_in: String,
    pub toggle_button_down_on: String,
    pub toggle_button_down_pushed: String,
    pub gen_bar_button_in: String,
    pub gen_bar_button_on: String,
    pub queue_button_image: String,
    pub right_hud_image: String,
    pub exp_bar_foreground_image: String,
    pub gen_arrow: String,
    pub command_marker_image: String,
    pub power_purchase_image: String,
    // --- C++ ControlBarScheme slot rects (m_*UL / m_*LR) ---
    pub min_max_ul: ICoord2D,
    pub min_max_lr: ICoord2D,
    pub general_ul: ICoord2D,
    pub general_lr: ICoord2D,
    pub u_attack_ul: ICoord2D,
    pub u_attack_lr: ICoord2D,
    pub options_ul: ICoord2D,
    pub options_lr: ICoord2D,
    pub worker_ul: ICoord2D,
    pub worker_lr: ICoord2D,
    pub chat_ul: ICoord2D,
    pub chat_lr: ICoord2D,
    pub beacon_ul: ICoord2D,
    pub beacon_lr: ICoord2D,
    pub power_bar_ul: ICoord2D,
    pub power_bar_lr: ICoord2D,
    pub money_ul: ICoord2D,
    pub money_lr: ICoord2D,
}

impl Default for ControlBarScheme {
    fn default() -> Self {
        Self {
            name: String::new(),
            screen_width: 1024,
            screen_height: 768,
            side_panel_width: 256,
            side_panel_height: 768,
            button_panel_width: 200,
            button_panel_height: 150,
            command_bar_width: 768,
            command_bar_height: 200,
            control_bar_x: 0,
            control_bar_y: 568,
            control_bar_width: 1024,
            control_bar_height: 200,
            minimap_x: 10,
            minimap_y: 578,
            minimap_width: 160,
            minimap_height: 120,
            power_bar_x: 180,
            power_bar_y: 700,
            power_bar_width: 64,
            power_bar_height: 64,
            money_display_x: 250,
            money_display_y: 578,
            money_display_width: 100,
            money_display_height: 20,
            general_exp_bar_x: 360,
            general_exp_bar_y: 578,
            general_exp_bar_width: 100,
            general_exp_bar_height: 16,
            chat_panel_x: 10,
            chat_panel_y: 10,
            chat_panel_width: 400,
            chat_panel_height: 100,
            beacon_panel_x: 500,
            beacon_panel_y: 10,
            beacon_panel_width: 200,
            beacon_panel_height: 50,
            popup_message_x: 200,
            popup_message_y: 200,
            popup_message_width: 400,
            popup_message_height: 100,
            background_image: String::new(),
            button_layout: "Grid3x6".to_string(),
            font_name: "Arial".to_string(),
            font_size: 12,
            text_color_r: 1.0,
            text_color_g: 1.0,
            text_color_b: 1.0,
            text_color_a: 1.0,
            border_color_r: 0.5,
            border_color_g: 0.5,
            border_color_b: 0.5,
            border_color_a: 1.0,
            highlight_color_r: 1.0,
            highlight_color_g: 1.0,
            highlight_color_b: 0.0,
            highlight_color_a: 1.0,
            scheme_images: Vec::new(),
            image_parts: Vec::new(),
            animation_parts: Vec::new(),
            video_parts: Vec::new(),
            screen_creation_res: ICoord2D { x: 800, y: 600 },
            side: String::new(),
            build_up_clock_color: DEFAULT_BUILD_UP_CLOCK_COLOR,
            command_bar_border_color: 0,
            button_border_build_color: None,
            button_border_action_color: None,
            button_border_upgrade_color: None,
            button_border_system_color: None,
            options_button_enable: String::new(),
            options_button_hightlited: String::new(),
            options_button_pushed: String::new(),
            options_button_disabled: String::new(),
            idle_worker_button_enable: String::new(),
            idle_worker_button_hightlited: String::new(),
            idle_worker_button_pushed: String::new(),
            idle_worker_button_disabled: String::new(),
            buddy_button_enable: String::new(),
            buddy_button_hightlited: String::new(),
            buddy_button_pushed: String::new(),
            buddy_button_disabled: String::new(),
            beacon_button_enable: String::new(),
            beacon_button_hightlited: String::new(),
            beacon_button_pushed: String::new(),
            beacon_button_disabled: String::new(),
            general_button_enable: String::new(),
            general_button_hightlited: String::new(),
            general_button_pushed: String::new(),
            general_button_disabled: String::new(),
            u_attack_button_enable: String::new(),
            u_attack_button_hightlited: String::new(),
            u_attack_button_pushed: String::new(),
            min_max_button_enable: String::new(),
            min_max_button_hightlited: String::new(),
            min_max_button_pushed: String::new(),
            toggle_button_up_in: String::new(),
            toggle_button_up_on: String::new(),
            toggle_button_up_pushed: String::new(),
            toggle_button_down_in: String::new(),
            toggle_button_down_on: String::new(),
            toggle_button_down_pushed: String::new(),
            gen_bar_button_in: String::new(),
            gen_bar_button_on: String::new(),
            queue_button_image: String::new(),
            right_hud_image: String::new(),
            exp_bar_foreground_image: String::new(),
            gen_arrow: String::new(),
            command_marker_image: String::new(),
            power_purchase_image: String::new(),
            min_max_ul: ICoord2D { x: 0, y: 0 },
            min_max_lr: ICoord2D { x: 0, y: 0 },
            general_ul: ICoord2D { x: 0, y: 0 },
            general_lr: ICoord2D { x: 0, y: 0 },
            u_attack_ul: ICoord2D { x: 0, y: 0 },
            u_attack_lr: ICoord2D { x: 0, y: 0 },
            options_ul: ICoord2D { x: 0, y: 0 },
            options_lr: ICoord2D { x: 0, y: 0 },
            worker_ul: ICoord2D { x: 0, y: 0 },
            worker_lr: ICoord2D { x: 0, y: 0 },
            chat_ul: ICoord2D { x: 0, y: 0 },
            chat_lr: ICoord2D { x: 0, y: 0 },
            beacon_ul: ICoord2D { x: 0, y: 0 },
            beacon_lr: ICoord2D { x: 0, y: 0 },
            power_bar_ul: ICoord2D { x: 0, y: 0 },
            power_bar_lr: ICoord2D { x: 0, y: 0 },
            money_ul: ICoord2D { x: 0, y: 0 },
            money_lr: ICoord2D { x: 0, y: 0 },
        }
    }
}

impl ControlBarScheme {
    /// Create a new control bar scheme with the given name
    pub fn new(name: String) -> Self {
        Self {
            name: name.trim().to_lowercase(),
            ..Default::default()
        }
    }

    /// Get the name of this control bar scheme
    pub fn get_name(&self) -> &str {
        &self.name
    }

    /// Parse control bar scheme from INI
    pub fn parse_from_ini(ini: &mut INI, name: String) -> INIResult<Self> {
        let mut scheme = Self::new(name);
        scheme.parse_scheme_fields(ini)?;
        Ok(scheme)
    }

    /// Parse control bar scheme fields
    fn parse_scheme_fields(&mut self, ini: &mut INI) -> INIResult<()> {
        loop {
            ini.read_line()?;
            if ini.is_end_of_file() {
                return Err(INIError::EndOfFile);
            }

            let line = ini.get_buffer().to_string();
            let mut parts = line.split_whitespace();
            let Some(key) = parts.next() else {
                continue;
            };

            if key.eq_ignore_ascii_case("End") {
                break;
            }

            if key.eq_ignore_ascii_case("ImagePart") {
                let mut image_part = Self::parse_image_part_block(ini)?;
                self.add_parsed_image(&mut image_part.image);
                self.image_parts.push(image_part);
                continue;
            }

            if key.eq_ignore_ascii_case("AnimatingPart") {
                let mut animation_part = Self::parse_animating_part_block(ini)?;
                self.add_parsed_image(&mut animation_part.image);
                self.animation_parts.push(animation_part);
                continue;
            }

            if key.eq_ignore_ascii_case("VideoPart") {
                let mut video_part = Self::parse_video_part_block(ini)?;
                if !video_part.image.image_name.is_empty() {
                    self.add_parsed_image(&mut video_part.image);
                }
                self.video_parts.push(video_part);
                continue;
            }

            let mut value_tokens: Vec<&str> = parts.collect();
            value_tokens.retain(|token| *token != "=");

            for field in Self::get_field_parse() {
                if field.token.eq_ignore_ascii_case(key) {
                    (field.parse)(ini, self, &value_tokens)?;
                    break;
                }
            }
        }

        Ok(())
    }

    /// Match C++ `ControlBarScheme::addImage`: invalid layers assert in debug
    /// builds and fall back to the foreground layer in release builds.
    fn add_parsed_image(&mut self, image: &mut SchemeImage) {
        if !(0..MAX_CONTROL_BAR_SCHEME_IMAGE_LAYERS as i32).contains(&image.layer) {
            crate::debug_assert_crash!(
                false,
                "ControlBarScheme {} has invalid image layer {} (expected 0..{})",
                self.name,
                image.layer,
                MAX_CONTROL_BAR_SCHEME_IMAGE_LAYERS - 1
            );
        }
        image.layer = cpp_add_image_layer(image.layer);
        self.scheme_images.push(image.clone());
    }

    fn parse_image_part_block(ini: &mut INI) -> INIResult<ControlBarSchemeImagePart> {
        let mut image_part = ControlBarSchemeImagePart::default();

        loop {
            ini.read_line()?;
            if ini.is_end_of_file() {
                return Err(INIError::EndOfFile);
            }

            let line = ini.get_buffer().to_string();
            let mut parts = line.split_whitespace();
            let Some(key) = parts.next() else {
                continue;
            };

            if key.eq_ignore_ascii_case("End") {
                break;
            }

            let mut value_tokens: Vec<&str> = parts.collect();
            value_tokens.retain(|token| *token != "=");
            if value_tokens.is_empty() {
                continue;
            }

            match key.to_ascii_lowercase().as_str() {
                "position" => {
                    let (x, y) = parse_icoord2d(&value_tokens)?;
                    image_part.image.position = ICoord2D { x, y };
                }
                "size" => {
                    let (x, y) = parse_icoord2d(&value_tokens)?;
                    image_part.image.size = ICoord2D { x, y };
                }
                "imagename" => {
                    image_part.image.image_name = value_tokens[0].to_string();
                }
                "layer" => {
                    image_part.image.layer = INI::parse_int(value_tokens[0])?;
                }
                _ => {}
            }
        }

        Ok(image_part)
    }

    fn parse_animating_part_block(ini: &mut INI) -> INIResult<ControlBarSchemeAnimationPart> {
        let mut animation_part = ControlBarSchemeAnimationPart::default();

        loop {
            ini.read_line()?;
            if ini.is_end_of_file() {
                return Err(INIError::EndOfFile);
            }

            let line = ini.get_buffer().to_string();
            let mut parts = line.split_whitespace();
            let Some(key) = parts.next() else {
                continue;
            };

            if key.eq_ignore_ascii_case("End") {
                break;
            }

            if key.eq_ignore_ascii_case("ImagePart") {
                animation_part.image = Self::parse_scheme_image_block(ini)?;
                continue;
            }

            let mut value_tokens: Vec<&str> = parts.collect();
            value_tokens.retain(|token| *token != "=");
            if value_tokens.is_empty() {
                continue;
            }

            match key.to_ascii_lowercase().as_str() {
                "name" => animation_part.name = value_tokens[0].to_string(),
                "animation" => animation_part.animation_name = value_tokens[0].to_string(),
                "duration" => {
                    animation_part.duration_ms = INI::parse_unsigned_int(value_tokens[0])?
                }
                "finalpos" => {
                    let (x, y) = parse_icoord2d(&value_tokens)?;
                    animation_part.final_pos = ICoord2D { x, y };
                }
                _ => {}
            }
        }

        Ok(animation_part)
    }

    fn parse_video_part_block(ini: &mut INI) -> INIResult<ControlBarSchemeVideoPart> {
        let mut video_part = ControlBarSchemeVideoPart::default();

        loop {
            ini.read_line()?;
            if ini.is_end_of_file() {
                return Err(INIError::EndOfFile);
            }

            let line = ini.get_buffer().to_string();
            let mut parts = line.split_whitespace();
            let Some(key) = parts.next() else {
                continue;
            };

            if key.eq_ignore_ascii_case("End") {
                break;
            }

            if key.eq_ignore_ascii_case("ImagePart") {
                let image = Self::parse_scheme_image_block(ini)?;
                video_part.image = image;
                continue;
            }

            let mut value_tokens: Vec<&str> = parts.collect();
            value_tokens.retain(|token| *token != "=");
            if value_tokens.is_empty() {
                continue;
            }

            let value = value_tokens.join(" ");
            if key.eq_ignore_ascii_case("Name") {
                video_part.name = value.clone();
            }
            video_part.properties.insert(key.to_string(), value);
        }

        Ok(video_part)
    }

    fn parse_scheme_image_block(ini: &mut INI) -> INIResult<SchemeImage> {
        let mut image = SchemeImage::default();

        loop {
            ini.read_line()?;
            if ini.is_end_of_file() {
                return Err(INIError::EndOfFile);
            }

            let line = ini.get_buffer().to_string();
            let mut parts = line.split_whitespace();
            let Some(key) = parts.next() else {
                continue;
            };

            if key.eq_ignore_ascii_case("End") {
                break;
            }

            let mut value_tokens: Vec<&str> = parts.collect();
            value_tokens.retain(|token| *token != "=");
            if value_tokens.is_empty() {
                continue;
            }

            match key.to_ascii_lowercase().as_str() {
                "position" => {
                    let (x, y) = parse_icoord2d(&value_tokens)?;
                    image.position = ICoord2D { x, y };
                }
                "size" => {
                    let (x, y) = parse_icoord2d(&value_tokens)?;
                    image.size = ICoord2D { x, y };
                }
                "imagename" => {
                    image.image_name = value_tokens[0].to_string();
                }
                "layer" => {
                    image.layer = INI::parse_int(value_tokens[0])?;
                }
                _ => {}
            }
        }

        Ok(image)
    }

    /// Get the field parsing table for control bar schemes
    pub fn get_field_parse() -> &'static [FieldParse<Self>] {
        CONTROL_BAR_SCHEME_FIELDS
    }

    /// Check if this scheme supports the given screen resolution
    pub fn supports_resolution(&self, width: u32, height: u32) -> bool {
        self.screen_width == width && self.screen_height == height
    }

    /// Get the aspect ratio of this scheme
    pub fn get_aspect_ratio(&self) -> f32 {
        self.screen_width as f32 / self.screen_height as f32
    }

    /// Check if coordinates are within the control bar area
    pub fn is_in_control_bar(&self, x: i32, y: i32) -> bool {
        x >= self.control_bar_x
            && x < (self.control_bar_x + self.control_bar_width as i32)
            && y >= self.control_bar_y
            && y < (self.control_bar_y + self.control_bar_height as i32)
    }

    /// Check if coordinates are within the minimap area
    pub fn is_in_minimap(&self, x: i32, y: i32) -> bool {
        x >= self.minimap_x
            && x < (self.minimap_x + self.minimap_width as i32)
            && y >= self.minimap_y
            && y < (self.minimap_y + self.minimap_height as i32)
    }

    /// Get text color as RGBA tuple
    pub fn get_text_color(&self) -> (f32, f32, f32, f32) {
        (
            self.text_color_r,
            self.text_color_g,
            self.text_color_b,
            self.text_color_a,
        )
    }

    /// Get border color as RGBA tuple
    pub fn get_border_color(&self) -> (f32, f32, f32, f32) {
        (
            self.border_color_r,
            self.border_color_g,
            self.border_color_b,
            self.border_color_a,
        )
    }

    /// Get highlight color as RGBA tuple
    pub fn get_highlight_color(&self) -> (f32, f32, f32, f32) {
        (
            self.highlight_color_r,
            self.highlight_color_g,
            self.highlight_color_b,
            self.highlight_color_a,
        )
    }

    /// Set text color from RGBA tuple
    pub fn set_text_color(&mut self, r: f32, g: f32, b: f32, a: f32) {
        self.text_color_r = r;
        self.text_color_g = g;
        self.text_color_b = b;
        self.text_color_a = a;
    }

    /// Set border color from RGBA tuple
    pub fn set_border_color(&mut self, r: f32, g: f32, b: f32, a: f32) {
        self.border_color_r = r;
        self.border_color_g = g;
        self.border_color_b = b;
        self.border_color_a = a;
    }

    /// Set highlight color from RGBA tuple
    pub fn set_highlight_color(&mut self, r: f32, g: f32, b: f32, a: f32) {
        self.highlight_color_r = r;
        self.highlight_color_g = g;
        self.highlight_color_b = b;
        self.highlight_color_a = a;
    }

    /// Validate the control bar scheme configuration
    pub fn validate(&self) -> INIResult<()> {
        // Check for reasonable screen dimensions
        if self.screen_width == 0 || self.screen_height == 0 {
            eprintln!(
                "ControlBarScheme {} has invalid screen dimensions",
                self.name
            );
            return Err(INIError::InvalidData);
        }

        // Check that UI elements fit within screen bounds
        if (self.control_bar_x + self.control_bar_width as i32) > self.screen_width as i32 {
            eprintln!(
                "ControlBarScheme {} control bar extends beyond screen width",
                self.name
            );
            return Err(INIError::InvalidData);
        }

        if (self.control_bar_y + self.control_bar_height as i32) > self.screen_height as i32 {
            eprintln!(
                "ControlBarScheme {} control bar extends beyond screen height",
                self.name
            );
            return Err(INIError::InvalidData);
        }

        // Validate color values (should be 0.0 to 1.0)
        let colors = [
            (self.text_color_r, "text_color_r"),
            (self.text_color_g, "text_color_g"),
            (self.text_color_b, "text_color_b"),
            (self.text_color_a, "text_color_a"),
            (self.border_color_r, "border_color_r"),
            (self.border_color_g, "border_color_g"),
            (self.border_color_b, "border_color_b"),
            (self.border_color_a, "border_color_a"),
            (self.highlight_color_r, "highlight_color_r"),
            (self.highlight_color_g, "highlight_color_g"),
            (self.highlight_color_b, "highlight_color_b"),
            (self.highlight_color_a, "highlight_color_a"),
        ];

        for (value, name) in colors.iter() {
            if *value < 0.0 || *value > 1.0 {
                eprintln!(
                    "ControlBarScheme {} has invalid color value for {}: {}",
                    self.name, name, value
                );
                return Err(INIError::InvalidData);
            }
        }

        Ok(())
    }
}

/// Control bar scheme manager for handling collections of control bar schemes
#[derive(Debug, Clone)]
pub struct ControlBarSchemeManager {
    schemes: HashMap<String, ControlBarScheme>,
    scheme_order: Vec<String>,
    active_scheme: Option<String>,
    background_marker_pos: ICoord2D,
    foreground_marker_pos: ICoord2D,
    /// C++ ControlBar.cpp:1222-1225 captures both marker bases at init,
    /// before any stage moves the ControlBar parent.
    marker_base_captured: bool,
    multiplier_x: f32,
    multiplier_y: f32,
}

impl ControlBarSchemeManager {
    /// Create a new control bar scheme manager
    pub fn new() -> Self {
        Self {
            schemes: HashMap::new(),
            scheme_order: Vec::new(),
            active_scheme: None,
            background_marker_pos: ICoord2D { x: 0, y: 0 },
            marker_base_captured: false,
            foreground_marker_pos: ICoord2D { x: 0, y: 0 },
            multiplier_x: 1.0,
            multiplier_y: 1.0,
        }
    }

    /// Get the background marker base position
    pub fn get_background_marker_pos(&self) -> ICoord2D {
        self.background_marker_pos
    }

    /// Get the foreground marker base position
    pub fn get_foreground_marker_pos(&self) -> ICoord2D {
        self.foreground_marker_pos
    }

    /// True once the init-time marker base position has been captured.
    pub fn marker_base_captured(&self) -> bool {
        self.marker_base_captured
    }

    /// Capture both C++ marker bases from BackgroundMarker before the bar
    /// moves. Repeated stage changes must preserve the first base.
    pub fn capture_marker_base_once(&mut self, x: i32, y: i32) {
        if self.marker_base_captured {
            return;
        }
        self.background_marker_pos = ICoord2D { x, y };
        self.foreground_marker_pos = ICoord2D { x, y };
        self.marker_base_captured = true;
    }

    /// Draw the background layers at the given offset
    /// Layers 3-5 are background (matches C++ ControlBarScheme::drawBackground)
    pub fn draw_background(&self, offset: ICoord2D) {
        let Some(scheme) = self.get_active_scheme() else {
            return;
        };
        let Some(draw) = SCHEME_DRAW_FUNC.get() else {
            return;
        };
        // Background layers: iterate layers 5 down to 3 (matches C++ loop)
        for layer_idx in (CONTROL_BAR_SCHEME_FOREGROUND_IMAGE_LAYERS as i32
            ..MAX_CONTROL_BAR_SCHEME_IMAGE_LAYERS as i32)
            .rev()
        {
            for image in &scheme.scheme_images {
                if image.layer != layer_idx {
                    continue;
                }
                if image.image_name.is_empty() {
                    continue;
                }
                let sx = (image.position.x as f32 * self.multiplier_x) as i32 + offset.x;
                let sy = (image.position.y as f32 * self.multiplier_y) as i32 + offset.y;
                let ex = ((image.position.x + image.size.x) as f32 * self.multiplier_x) as i32
                    + offset.x;
                let ey = ((image.position.y + image.size.y) as f32 * self.multiplier_y) as i32
                    + offset.y;
                (draw)(&image.image_name, sx, sy, ex, ey);
            }
        }
    }
    pub fn draw_background_with(
        &self,
        offset: ICoord2D,
        draw: &mut dyn FnMut(&str, i32, i32, i32, i32),
    ) {
        let Some(scheme) = self.get_active_scheme() else {
            return;
        };
        // Background layers: iterate layers 5 down to 3 (matches C++ loop)
        for layer_idx in (CONTROL_BAR_SCHEME_FOREGROUND_IMAGE_LAYERS as i32
            ..MAX_CONTROL_BAR_SCHEME_IMAGE_LAYERS as i32)
            .rev()
        {
            for image in &scheme.scheme_images {
                if image.layer != layer_idx {
                    continue;
                }
                if image.image_name.is_empty() {
                    continue;
                }
                let sx = (image.position.x as f32 * self.multiplier_x) as i32 + offset.x;
                let sy = (image.position.y as f32 * self.multiplier_y) as i32 + offset.y;
                let ex = ((image.position.x + image.size.x) as f32 * self.multiplier_x) as i32
                    + offset.x;
                let ey = ((image.position.y + image.size.y) as f32 * self.multiplier_y) as i32
                    + offset.y;
                (draw)(&image.image_name, sx, sy, ex, ey);
            }
        }
    }

    /// Draw the foreground layers at the given offset
    /// Layers 0-2 are foreground (matches C++ ControlBarScheme::drawForeground)
    pub fn draw_foreground(&self, offset: ICoord2D) {
        let Some(scheme) = self.get_active_scheme() else {
            return;
        };
        let Some(draw) = SCHEME_DRAW_FUNC.get() else {
            return;
        };
        // Foreground layers: iterate layers 2 down to 0 (matches C++ loop)
        for layer_idx in (0..CONTROL_BAR_SCHEME_FOREGROUND_IMAGE_LAYERS as i32).rev() {
            for image in &scheme.scheme_images {
                if image.layer != layer_idx {
                    continue;
                }
                if image.image_name.is_empty() {
                    continue;
                }
                let sx = (image.position.x as f32 * self.multiplier_x) as i32 + offset.x;
                let sy = (image.position.y as f32 * self.multiplier_y) as i32 + offset.y;
                let ex = ((image.position.x + image.size.x) as f32 * self.multiplier_x) as i32
                    + offset.x;
                let ey = ((image.position.y + image.size.y) as f32 * self.multiplier_y) as i32
                    + offset.y;
                (draw)(&image.image_name, sx, sy, ex, ey);
            }
        }
    }
    pub fn draw_foreground_with(
        &self,
        offset: ICoord2D,
        draw: &mut dyn FnMut(&str, i32, i32, i32, i32),
    ) {
        let Some(scheme) = self.get_active_scheme() else {
            return;
        };
        // Foreground layers: iterate layers 2 down to 0 (matches C++ loop)
        for layer_idx in (0..CONTROL_BAR_SCHEME_FOREGROUND_IMAGE_LAYERS as i32).rev() {
            for image in &scheme.scheme_images {
                if image.layer != layer_idx {
                    continue;
                }
                if image.image_name.is_empty() {
                    continue;
                }
                let sx = (image.position.x as f32 * self.multiplier_x) as i32 + offset.x;
                let sy = (image.position.y as f32 * self.multiplier_y) as i32 + offset.y;
                let ex = ((image.position.x + image.size.x) as f32 * self.multiplier_x) as i32
                    + offset.x;
                let ey = ((image.position.y + image.size.y) as f32 * self.multiplier_y) as i32
                    + offset.y;
                (draw)(&image.image_name, sx, sy, ex, ey);
            }
        }
    }

    /// Add a scheme image to the active scheme
    pub fn add_scheme_image(&mut self, image: SchemeImage) {
        if let Some(scheme) = self.get_active_scheme_mut() {
            scheme.scheme_images.push(image);
        }
    }

    /// A new display size invalidates the marker base captured in display
    /// coordinates. Stage changes alone must never reset this anchor.
    pub fn resize_display(&mut self, width: i32, height: i32) {
        self.marker_base_captured = false;
        if let Some(scheme) = self.get_active_scheme() {
            let res = scheme.screen_creation_res;
            if res.x > 0 && res.y > 0 {
                self.set_multiplier(width as f32 / res.x as f32, height as f32 / res.y as f32);
            }
        }
    }

    /// Set the position/size multiplier (screen_size / creation_res)
    pub fn set_multiplier(&mut self, x: f32, y: f32) {
        self.multiplier_x = x;
        self.multiplier_y = y;
    }

    /// Get the current multiplier
    pub fn get_multiplier(&self) -> (f32, f32) {
        (self.multiplier_x, self.multiplier_y)
    }

    /// Find a control bar scheme by name
    pub fn find_scheme(&self, name: &str) -> Option<&ControlBarScheme> {
        self.schemes.get(&name.trim().to_lowercase())
    }

    /// Find a mutable control bar scheme by name
    pub fn find_scheme_mut(&mut self, name: &str) -> Option<&mut ControlBarScheme> {
        self.schemes.get_mut(&name.trim().to_lowercase())
    }

    /// Create a new control bar scheme (or return existing cleared one)
    pub fn new_control_bar_scheme(&mut self, name: String) -> &mut ControlBarScheme {
        let normalized_name = name.trim().to_lowercase();
        let scheme = ControlBarScheme::new(normalized_name.clone());
        match self.schemes.entry(normalized_name) {
            std::collections::hash_map::Entry::Occupied(mut entry) => {
                entry.insert(scheme);
                entry.into_mut()
            }
            std::collections::hash_map::Entry::Vacant(entry) => {
                self.scheme_order.push(entry.key().clone());
                entry.insert(scheme)
            }
        }
    }

    /// Remove a control bar scheme
    pub fn remove_scheme(&mut self, name: &str) -> Option<ControlBarScheme> {
        let normalized_name = name.trim().to_lowercase();
        // If removing the active scheme, clear the active reference
        if let Some(ref active_name) = self.active_scheme {
            if active_name == &normalized_name {
                self.active_scheme = None;
            }
        }
        let removed = self.schemes.remove(&normalized_name);
        if removed.is_some() {
            self.scheme_order
                .retain(|scheme_name| scheme_name != &normalized_name);
        }
        removed
    }

    /// Set the active control bar scheme
    pub fn set_active_scheme(&mut self, name: String) -> Result<(), &'static str> {
        let normalized_name = name.trim().to_lowercase();
        if self.schemes.contains_key(&normalized_name) {
            self.active_scheme = Some(normalized_name);
            Ok(())
        } else {
            self.active_scheme = None;
            Err("Scheme not found")
        }
    }

    /// Match C++ `ControlBarSchemeManager::setControlBarSchemeByPlayerTemplate`
    /// (`ControlBarScheme.cpp:1078-1137`):
    /// - Appends `"Small"` to the trimmed side when `use_small` is true.
    /// - Keeps the active scheme unchanged when its `side` matches the
    ///   effective side case-sensitively (`m_side.compare(side) == 0`, lines
    ///   1085-1091, checked before the empty-to-`"Observer"` fallback).
    /// - Empty side (when `use_small` is false) falls back to `"Observer"`.
    /// - Selects the scheme whose `side` matches case-insensitively with the
    ///   highest `screen_creation_res.x` (first in `scheme_order` on ties).
    /// - Falls back to `find_scheme("Default")` (`ControlBarScheme.cpp:1131`)
    ///   before failing closed with `active_scheme = None` and
    ///   `Err("No scheme for side")`.
    ///
    /// Display-size multiplier updates remain the caller's responsibility
    /// because this manager does not own `TheDisplay`.
    pub fn set_active_scheme_for_side_with_size(
        &mut self,
        side: &str,
        use_small: bool,
    ) -> Result<(), &'static str> {
        let trimmed = side.trim();
        let mut effective_side = trimmed.to_string();
        if use_small {
            effective_side.push_str("Small");
        }
        if self
            .get_active_scheme()
            .is_some_and(|scheme| scheme.side == effective_side)
        {
            return Ok(());
        }
        if effective_side.is_empty() {
            effective_side = "Observer".to_string();
        }
        if let Some(name) = self.find_best_scheme_name_for_side(&effective_side) {
            return self.set_active_scheme(name);
        }
        self.activate_default_or_err()
    }

    /// Match C++ `ControlBarSchemeManager::setControlBarSchemeByPlayer`
    /// (`ControlBarScheme.cpp:1152-1204`) and `setControlBarSchemeByPlayerTemplate`
    /// (`ControlBarScheme.cpp:1082-1137`):
    /// - Empty/whitespace side falls back to `"Observer"`.
    /// - Prefer schemes whose `side` matches case-insensitively, picking the
    ///   highest `screen_creation_res.x` (first in `scheme_order` on ties).
    /// - When no scheme matches by `side`, fall back to legacy `<side>8x6` and
    ///   then first prefix match in `scheme_order`, considering only schemes
    ///   whose `side` is empty.
    /// - When still unmatched, fall back to `find_scheme("Default")`
    ///   (`ControlBarScheme.cpp:1199`).
    /// Fails closed with no active scheme when nothing matches.
    pub fn set_active_scheme_for_side(&mut self, side: &str) -> Result<(), &'static str> {
        let trimmed = side.trim();
        let effective_side = if trimmed.is_empty() {
            "Observer"
        } else {
            trimmed
        };

        if let Some(name) = self.find_best_scheme_name_for_side(effective_side) {
            return self.set_active_scheme(name);
        }

        let side_lower = effective_side.to_lowercase();
        let preferred = format!("{side_lower}8x6");
        if self
            .schemes
            .get(&preferred)
            .is_some_and(|scheme| scheme.side.is_empty())
        {
            return self.set_active_scheme(preferred);
        }
        let candidate = self
            .scheme_order
            .iter()
            .find(|name| {
                name.starts_with(&side_lower)
                    && self
                        .schemes
                        .get(*name)
                        .is_some_and(|scheme| scheme.side.is_empty())
            })
            .cloned();
        match candidate {
            Some(name) => self.set_active_scheme(name),
            None => self.activate_default_or_err(),
        }
    }

    fn find_best_scheme_name_for_side(&self, effective_side: &str) -> Option<String> {
        let mut best: Option<(&str, i32)> = None;
        for name in &self.scheme_order {
            let Some(scheme) = self.schemes.get(name) else {
                continue;
            };
            if scheme.side.eq_ignore_ascii_case(effective_side) {
                let is_better = match best {
                    None => true,
                    Some((_, best_x)) => best_x < scheme.screen_creation_res.x,
                };
                if is_better {
                    best = Some((name.as_str(), scheme.screen_creation_res.x));
                }
            }
        }
        best.map(|(name, _)| name.to_owned())
    }

    fn activate_default_or_err(&mut self) -> Result<(), &'static str> {
        if self.schemes.contains_key("default") {
            self.set_active_scheme("Default".to_string())
        } else {
            self.active_scheme = None;
            Err("No scheme for side")
        }
    }

    /// Get the active control bar scheme
    pub fn get_active_scheme(&self) -> Option<&ControlBarScheme> {
        self.active_scheme
            .as_ref()
            .and_then(|name| self.schemes.get(name))
    }

    /// Get the active control bar scheme (mutable)
    pub fn get_active_scheme_mut(&mut self) -> Option<&mut ControlBarScheme> {
        let active_name = self.active_scheme.clone()?;
        self.schemes.get_mut(&active_name)
    }

    /// Get all scheme names
    pub fn get_scheme_names(&self) -> Vec<&String> {
        self.scheme_order.iter().collect()
    }

    /// Get the number of schemes
    pub fn count(&self) -> usize {
        self.schemes.len()
    }

    /// Clear all schemes
    pub fn clear(&mut self) {
        self.schemes.clear();
        self.scheme_order.clear();
        self.active_scheme = None;
        self.background_marker_pos = ICoord2D { x: 0, y: 0 };
        self.foreground_marker_pos = ICoord2D { x: 0, y: 0 };
        self.marker_base_captured = false;
    }

    /// Find the best scheme for a given resolution
    pub fn find_scheme_for_resolution(&self, width: u32, height: u32) -> Option<&ControlBarScheme> {
        // First try to find exact match
        for scheme in self
            .scheme_order
            .iter()
            .filter_map(|name| self.schemes.get(name))
        {
            if scheme.supports_resolution(width, height) {
                return Some(scheme);
            }
        }

        // If no exact match, find closest aspect ratio
        let target_aspect = width as f32 / height as f32;
        let mut best_scheme = None;
        let mut best_diff = f32::INFINITY;

        for scheme in self
            .scheme_order
            .iter()
            .filter_map(|name| self.schemes.get(name))
        {
            let scheme_aspect = scheme.get_aspect_ratio();
            let diff = (scheme_aspect - target_aspect).abs();
            if diff < best_diff {
                best_diff = diff;
                best_scheme = Some(scheme);
            }
        }

        best_scheme
    }

    /// Get the field parsing table for control bar scheme manager
    pub fn get_field_parse() -> &'static [FieldParse<ControlBarScheme>] {
        CONTROL_BAR_SCHEME_FIELDS
    }
}

fn parse_u32_token(args: &[&str]) -> INIResult<u32> {
    let token = args.first().ok_or(INIError::InvalidData)?;
    INI::parse_unsigned_int(token)
}

fn parse_i32_token(args: &[&str]) -> INIResult<i32> {
    let token = args.first().ok_or(INIError::InvalidData)?;
    INI::parse_int(token)
}

fn parse_string_token(args: &[&str]) -> INIResult<String> {
    let token = args.first().ok_or(INIError::InvalidData)?;
    INI::parse_ascii_string(token)
}

fn cpp_add_image_layer(layer: i32) -> i32 {
    if (0..MAX_CONTROL_BAR_SCHEME_IMAGE_LAYERS as i32).contains(&layer) {
        layer
    } else {
        0
    }
}

fn parse_icoord2d(args: &[&str]) -> INIResult<(i32, i32)> {
    let mut x = 0i32;
    let mut y = 0i32;

    let mut i = 0usize;
    while i < args.len() {
        let token = args[i];
        if let Some(rest) = token.strip_prefix("X:") {
            let value_str = if rest.is_empty() && i + 1 < args.len() {
                i += 1;
                args[i]
            } else {
                rest
            };
            x = INI::parse_int(value_str)?;
        } else if let Some(rest) = token.strip_prefix("Y:") {
            let value_str = if rest.is_empty() && i + 1 < args.len() {
                i += 1;
                args[i]
            } else {
                rest
            };
            y = INI::parse_int(value_str)?;
        }
        i += 1;
    }

    Ok((x, y))
}

fn parse_rgba_tokens(args: &[&str]) -> INIResult<(f32, f32, f32, f32)> {
    if args.len() >= 4 {
        return Ok((
            INI::parse_real(args[0])?,
            INI::parse_real(args[1])?,
            INI::parse_real(args[2])?,
            INI::parse_real(args[3])?,
        ));
    }

    // Allow packed ARGB/RGBA integer values for compatibility.
    if args.len() == 1 {
        let packed = INI::parse_unsigned_int(args[0])?;
        let a = ((packed >> 24) & 0xff) as f32 / 255.0;
        let r = ((packed >> 16) & 0xff) as f32 / 255.0;
        let g = ((packed >> 8) & 0xff) as f32 / 255.0;
        let b = (packed & 0xff) as f32 / 255.0;
        return Ok((r, g, b, a));
    }

    Err(INIError::InvalidData)
}

macro_rules! parse_u32_field {
    ($fn_name:ident, $field:ident) => {
        fn $fn_name(_ini: &mut INI, scheme: &mut ControlBarScheme, args: &[&str]) -> INIResult<()> {
            scheme.$field = parse_u32_token(args)?;
            Ok(())
        }
    };
}

macro_rules! parse_i32_field {
    ($fn_name:ident, $field:ident) => {
        fn $fn_name(_ini: &mut INI, scheme: &mut ControlBarScheme, args: &[&str]) -> INIResult<()> {
            scheme.$field = parse_i32_token(args)?;
            Ok(())
        }
    };
}

macro_rules! parse_string_field {
    ($fn_name:ident, $field:ident) => {
        fn $fn_name(_ini: &mut INI, scheme: &mut ControlBarScheme, args: &[&str]) -> INIResult<()> {
            scheme.$field = parse_string_token(args)?;
            Ok(())
        }
    };
}

parse_u32_field!(parse_screen_width, screen_width);
parse_u32_field!(parse_screen_height, screen_height);
parse_u32_field!(parse_side_panel_width, side_panel_width);
parse_u32_field!(parse_side_panel_height, side_panel_height);
parse_u32_field!(parse_button_panel_width, button_panel_width);
parse_u32_field!(parse_button_panel_height, button_panel_height);
parse_u32_field!(parse_command_bar_width, command_bar_width);
parse_u32_field!(parse_command_bar_height, command_bar_height);
parse_i32_field!(parse_control_bar_x, control_bar_x);
parse_i32_field!(parse_control_bar_y, control_bar_y);
parse_u32_field!(parse_control_bar_width, control_bar_width);
parse_u32_field!(parse_control_bar_height, control_bar_height);
parse_i32_field!(parse_minimap_x, minimap_x);
parse_i32_field!(parse_minimap_y, minimap_y);
parse_u32_field!(parse_minimap_width, minimap_width);
parse_u32_field!(parse_minimap_height, minimap_height);
parse_i32_field!(parse_power_bar_x, power_bar_x);
parse_i32_field!(parse_power_bar_y, power_bar_y);
parse_u32_field!(parse_power_bar_width, power_bar_width);
parse_u32_field!(parse_power_bar_height, power_bar_height);
parse_i32_field!(parse_money_display_x, money_display_x);
parse_i32_field!(parse_money_display_y, money_display_y);
parse_u32_field!(parse_money_display_width, money_display_width);
parse_u32_field!(parse_money_display_height, money_display_height);
parse_i32_field!(parse_general_exp_bar_x, general_exp_bar_x);
parse_i32_field!(parse_general_exp_bar_y, general_exp_bar_y);
parse_u32_field!(parse_general_exp_bar_width, general_exp_bar_width);
parse_u32_field!(parse_general_exp_bar_height, general_exp_bar_height);
parse_i32_field!(parse_chat_panel_x, chat_panel_x);
parse_i32_field!(parse_chat_panel_y, chat_panel_y);
parse_u32_field!(parse_chat_panel_width, chat_panel_width);
parse_u32_field!(parse_chat_panel_height, chat_panel_height);
parse_i32_field!(parse_beacon_panel_x, beacon_panel_x);
parse_i32_field!(parse_beacon_panel_y, beacon_panel_y);
parse_u32_field!(parse_beacon_panel_width, beacon_panel_width);
parse_u32_field!(parse_beacon_panel_height, beacon_panel_height);
parse_i32_field!(parse_popup_message_x, popup_message_x);
parse_i32_field!(parse_popup_message_y, popup_message_y);
parse_u32_field!(parse_popup_message_width, popup_message_width);
parse_u32_field!(parse_popup_message_height, popup_message_height);
parse_string_field!(parse_background_image, background_image);
parse_string_field!(parse_button_layout, button_layout);
parse_string_field!(parse_font_name, font_name);
parse_u32_field!(parse_font_size, font_size);
macro_rules! parse_coord_field {
    ($fn_name:ident, $field:ident) => {
        fn $fn_name(_ini: &mut INI, scheme: &mut ControlBarScheme, args: &[&str]) -> INIResult<()> {
            let (x, y) = parse_icoord2d(args)?;
            scheme.$field = ICoord2D { x, y };
            Ok(())
        }
    };
}

fn parse_build_up_clock_color(
    _ini: &mut INI,
    scheme: &mut ControlBarScheme,
    args: &[&str],
) -> INIResult<()> {
    scheme.build_up_clock_color = INI::parse_color_int_ordered(args)?;
    Ok(())
}

fn parse_command_bar_border_color(
    _ini: &mut INI,
    scheme: &mut ControlBarScheme,
    args: &[&str],
) -> INIResult<()> {
    scheme.command_bar_border_color = INI::parse_color_int_ordered(args)?;
    Ok(())
}

macro_rules! parse_button_border_color {
    ($fn_name:ident, $field:ident) => {
        fn $fn_name(_ini: &mut INI, scheme: &mut ControlBarScheme, args: &[&str]) -> INIResult<()> {
            scheme.$field = Some(INI::parse_color_int_ordered(args)?);
            Ok(())
        }
    };
}

parse_button_border_color!(parse_button_border_build_color, button_border_build_color);
parse_button_border_color!(parse_button_border_action_color, button_border_action_color);
parse_button_border_color!(parse_button_border_upgrade_color, button_border_upgrade_color);
parse_button_border_color!(parse_button_border_system_color, button_border_system_color);

parse_string_field!(parse_queue_button_image, queue_button_image);
parse_string_field!(parse_right_hud_image, right_hud_image);
parse_string_field!(parse_options_button_enable, options_button_enable);
parse_string_field!(parse_options_button_hightlited, options_button_hightlited);
parse_string_field!(parse_options_button_pushed, options_button_pushed);
parse_string_field!(parse_options_button_disabled, options_button_disabled);
parse_string_field!(parse_idle_worker_button_enable, idle_worker_button_enable);
parse_string_field!(
    parse_idle_worker_button_hightlited,
    idle_worker_button_hightlited
);
parse_string_field!(parse_idle_worker_button_pushed, idle_worker_button_pushed);
parse_string_field!(
    parse_idle_worker_button_disabled,
    idle_worker_button_disabled
);
parse_string_field!(parse_buddy_button_enable, buddy_button_enable);
parse_string_field!(parse_buddy_button_hightlited, buddy_button_hightlited);
parse_string_field!(parse_buddy_button_pushed, buddy_button_pushed);
parse_string_field!(parse_buddy_button_disabled, buddy_button_disabled);
parse_string_field!(parse_beacon_button_enable, beacon_button_enable);
parse_string_field!(parse_beacon_button_hightlited, beacon_button_hightlited);
parse_string_field!(parse_beacon_button_pushed, beacon_button_pushed);
parse_string_field!(parse_beacon_button_disabled, beacon_button_disabled);
parse_string_field!(parse_general_button_enable, general_button_enable);
parse_string_field!(parse_general_button_hightlited, general_button_hightlited);
parse_string_field!(parse_general_button_pushed, general_button_pushed);
parse_string_field!(parse_general_button_disabled, general_button_disabled);
parse_string_field!(parse_u_attack_button_enable, u_attack_button_enable);
parse_string_field!(parse_u_attack_button_hightlited, u_attack_button_hightlited);
parse_string_field!(parse_u_attack_button_pushed, u_attack_button_pushed);
parse_string_field!(parse_min_max_button_enable, min_max_button_enable);
parse_string_field!(parse_min_max_button_hightlited, min_max_button_hightlited);
parse_string_field!(parse_min_max_button_pushed, min_max_button_pushed);
parse_string_field!(parse_toggle_button_up_in, toggle_button_up_in);
parse_string_field!(parse_toggle_button_up_on, toggle_button_up_on);
parse_string_field!(parse_toggle_button_up_pushed, toggle_button_up_pushed);
parse_string_field!(parse_toggle_button_down_in, toggle_button_down_in);
parse_string_field!(parse_toggle_button_down_on, toggle_button_down_on);
parse_string_field!(parse_toggle_button_down_pushed, toggle_button_down_pushed);
parse_string_field!(parse_gen_bar_button_in, gen_bar_button_in);
parse_string_field!(parse_gen_bar_button_on, gen_bar_button_on);
parse_string_field!(parse_exp_bar_foreground_image, exp_bar_foreground_image);
parse_string_field!(parse_gen_arrow, gen_arrow);
parse_string_field!(parse_command_marker_image, command_marker_image);
parse_string_field!(parse_power_purchase_image, power_purchase_image);
parse_coord_field!(parse_min_max_ul, min_max_ul);
parse_coord_field!(parse_min_max_lr, min_max_lr);
parse_coord_field!(parse_general_ul, general_ul);
parse_coord_field!(parse_general_lr, general_lr);
parse_coord_field!(parse_u_attack_ul, u_attack_ul);
parse_coord_field!(parse_u_attack_lr, u_attack_lr);
parse_coord_field!(parse_options_ul, options_ul);
parse_coord_field!(parse_options_lr, options_lr);
parse_coord_field!(parse_worker_ul, worker_ul);
parse_coord_field!(parse_worker_lr, worker_lr);
parse_coord_field!(parse_chat_ul, chat_ul);
parse_coord_field!(parse_chat_lr, chat_lr);
parse_coord_field!(parse_beacon_ul, beacon_ul);
parse_coord_field!(parse_beacon_lr, beacon_lr);
parse_coord_field!(parse_power_bar_ul, power_bar_ul);
parse_coord_field!(parse_power_bar_lr, power_bar_lr);
parse_coord_field!(parse_money_ul, money_ul);
parse_coord_field!(parse_money_lr, money_lr);

fn parse_text_color(_ini: &mut INI, scheme: &mut ControlBarScheme, args: &[&str]) -> INIResult<()> {
    let (r, g, b, a) = parse_rgba_tokens(args)?;
    scheme.set_text_color(r, g, b, a);
    Ok(())
}

fn parse_border_color(
    _ini: &mut INI,
    scheme: &mut ControlBarScheme,
    args: &[&str],
) -> INIResult<()> {
    let (r, g, b, a) = parse_rgba_tokens(args)?;
    scheme.set_border_color(r, g, b, a);
    Ok(())
}

fn parse_highlight_color(
    _ini: &mut INI,
    scheme: &mut ControlBarScheme,
    args: &[&str],
) -> INIResult<()> {
    let (r, g, b, a) = parse_rgba_tokens(args)?;
    scheme.set_highlight_color(r, g, b, a);
    Ok(())
}

/// C++ ControlBarScheme `ScreenCreationRes` (ControlBarScheme.cpp field table):
/// the resolution the scheme authored its coordinates at; the scheme-manager
/// multiplier is screen_size / creation_res (ControlBarScheme.cpp:1124-1125).
fn parse_screen_creation_res(
    _ini: &mut INI,
    scheme: &mut ControlBarScheme,
    args: &[&str],
) -> INIResult<()> {
    let (x, y) = parse_icoord2d(args)?;
    scheme.screen_creation_res = ICoord2D { x, y };
    Ok(())
}

/// C++ `ControlBarScheme` `"Side"` field (`ControlBarScheme.cpp:60`,
/// `INI::parseAsciiString` at `INI.cpp:629-633`, `740-752`).
/// Missing token clears `side` to empty string to match `getNextAsciiString`.
fn parse_side(_ini: &mut INI, scheme: &mut ControlBarScheme, args: &[&str]) -> INIResult<()> {
    scheme.side = match args.first() {
        Some(token) => INI::parse_ascii_string(token)?,
        None => String::new(),
    };
    Ok(())
}

const CONTROL_BAR_SCHEME_FIELDS: &[FieldParse<ControlBarScheme>] = &[
    FieldParse {
        token: "ScreenCreationRes",
        parse: parse_screen_creation_res,
    },
    FieldParse {
        token: "Side",
        parse: parse_side,
    },
    FieldParse {
        token: "ScreenWidth",
        parse: parse_screen_width,
    },
    FieldParse {
        token: "ScreenHeight",
        parse: parse_screen_height,
    },
    FieldParse {
        token: "SidePanelWidth",
        parse: parse_side_panel_width,
    },
    FieldParse {
        token: "SidePanelHeight",
        parse: parse_side_panel_height,
    },
    FieldParse {
        token: "ButtonPanelWidth",
        parse: parse_button_panel_width,
    },
    FieldParse {
        token: "ButtonPanelHeight",
        parse: parse_button_panel_height,
    },
    FieldParse {
        token: "CommandBarWidth",
        parse: parse_command_bar_width,
    },
    FieldParse {
        token: "CommandBarHeight",
        parse: parse_command_bar_height,
    },
    FieldParse {
        token: "ControlBarX",
        parse: parse_control_bar_x,
    },
    FieldParse {
        token: "ControlBarY",
        parse: parse_control_bar_y,
    },
    FieldParse {
        token: "ControlBarWidth",
        parse: parse_control_bar_width,
    },
    FieldParse {
        token: "ControlBarHeight",
        parse: parse_control_bar_height,
    },
    FieldParse {
        token: "MinimapX",
        parse: parse_minimap_x,
    },
    FieldParse {
        token: "MinimapY",
        parse: parse_minimap_y,
    },
    FieldParse {
        token: "MinimapWidth",
        parse: parse_minimap_width,
    },
    FieldParse {
        token: "MinimapHeight",
        parse: parse_minimap_height,
    },
    FieldParse {
        token: "PowerBarX",
        parse: parse_power_bar_x,
    },
    FieldParse {
        token: "PowerBarY",
        parse: parse_power_bar_y,
    },
    FieldParse {
        token: "PowerBarWidth",
        parse: parse_power_bar_width,
    },
    FieldParse {
        token: "PowerBarHeight",
        parse: parse_power_bar_height,
    },
    FieldParse {
        token: "MoneyDisplayX",
        parse: parse_money_display_x,
    },
    FieldParse {
        token: "MoneyDisplayY",
        parse: parse_money_display_y,
    },
    FieldParse {
        token: "MoneyDisplayWidth",
        parse: parse_money_display_width,
    },
    FieldParse {
        token: "MoneyDisplayHeight",
        parse: parse_money_display_height,
    },
    FieldParse {
        token: "GeneralExpBarX",
        parse: parse_general_exp_bar_x,
    },
    FieldParse {
        token: "GeneralExpBarY",
        parse: parse_general_exp_bar_y,
    },
    FieldParse {
        token: "GeneralExpBarWidth",
        parse: parse_general_exp_bar_width,
    },
    FieldParse {
        token: "GeneralExpBarHeight",
        parse: parse_general_exp_bar_height,
    },
    FieldParse {
        token: "ChatPanelX",
        parse: parse_chat_panel_x,
    },
    FieldParse {
        token: "ChatPanelY",
        parse: parse_chat_panel_y,
    },
    FieldParse {
        token: "QueueButtonImage",
        parse: parse_queue_button_image,
    },
    FieldParse {
        token: "BuildUpClockColor",
        parse: parse_build_up_clock_color,
    },
    FieldParse {
        token: "CommandBarBorderColor",
        parse: parse_command_bar_border_color,
    },
    FieldParse {
        token: "ButtonBorderBuildColor",
        parse: parse_button_border_build_color,
    },
    FieldParse {
        token: "ButtonBorderActionColor",
        parse: parse_button_border_action_color,
    },
    FieldParse {
        token: "ButtonBorderUpgradeColor",
        parse: parse_button_border_upgrade_color,
    },
    FieldParse {
        token: "ButtonBorderSystemColor",
        parse: parse_button_border_system_color,
    },
    FieldParse {
        token: "RightHUDImage",
        parse: parse_right_hud_image,
    },
    FieldParse {
        token: "OptionsButtonEnable",
        parse: parse_options_button_enable,
    },
    FieldParse {
        token: "OptionsButtonHightlited",
        parse: parse_options_button_hightlited,
    },
    FieldParse {
        token: "OptionsButtonPushed",
        parse: parse_options_button_pushed,
    },
    FieldParse {
        token: "OptionsButtonDisabled",
        parse: parse_options_button_disabled,
    },
    FieldParse {
        token: "IdleWorkerButtonEnable",
        parse: parse_idle_worker_button_enable,
    },
    FieldParse {
        token: "IdleWorkerButtonHightlited",
        parse: parse_idle_worker_button_hightlited,
    },
    FieldParse {
        token: "IdleWorkerButtonPushed",
        parse: parse_idle_worker_button_pushed,
    },
    FieldParse {
        token: "IdleWorkerButtonDisabled",
        parse: parse_idle_worker_button_disabled,
    },
    FieldParse {
        token: "BuddyButtonEnable",
        parse: parse_buddy_button_enable,
    },
    FieldParse {
        token: "BuddyButtonHightlited",
        parse: parse_buddy_button_hightlited,
    },
    FieldParse {
        token: "BuddyButtonPushed",
        parse: parse_buddy_button_pushed,
    },
    FieldParse {
        token: "BuddyButtonDisabled",
        parse: parse_buddy_button_disabled,
    },
    FieldParse {
        token: "BeaconButtonEnable",
        parse: parse_beacon_button_enable,
    },
    FieldParse {
        token: "BeaconButtonHightlited",
        parse: parse_beacon_button_hightlited,
    },
    FieldParse {
        token: "BeaconButtonPushed",
        parse: parse_beacon_button_pushed,
    },
    FieldParse {
        token: "BeaconButtonDisabled",
        parse: parse_beacon_button_disabled,
    },
    FieldParse {
        token: "GenBarButtonIn",
        parse: parse_gen_bar_button_in,
    },
    FieldParse {
        token: "GenBarButtonOn",
        parse: parse_gen_bar_button_on,
    },
    FieldParse {
        token: "ToggleButtonUpIn",
        parse: parse_toggle_button_up_in,
    },
    FieldParse {
        token: "ToggleButtonUpOn",
        parse: parse_toggle_button_up_on,
    },
    FieldParse {
        token: "ToggleButtonUpPushed",
        parse: parse_toggle_button_up_pushed,
    },
    FieldParse {
        token: "ToggleButtonDownIn",
        parse: parse_toggle_button_down_in,
    },
    FieldParse {
        token: "ToggleButtonDownOn",
        parse: parse_toggle_button_down_on,
    },
    FieldParse {
        token: "ToggleButtonDownPushed",
        parse: parse_toggle_button_down_pushed,
    },
    FieldParse {
        token: "GeneralButtonEnable",
        parse: parse_general_button_enable,
    },
    FieldParse {
        token: "GeneralButtonHightlited",
        parse: parse_general_button_hightlited,
    },
    FieldParse {
        token: "GeneralButtonPushed",
        parse: parse_general_button_pushed,
    },
    FieldParse {
        token: "GeneralButtonDisabled",
        parse: parse_general_button_disabled,
    },
    FieldParse {
        token: "UAttackButtonEnable",
        parse: parse_u_attack_button_enable,
    },
    FieldParse {
        token: "UAttackButtonHightlited",
        parse: parse_u_attack_button_hightlited,
    },
    FieldParse {
        token: "UAttackButtonPushed",
        parse: parse_u_attack_button_pushed,
    },
    FieldParse {
        token: "MinMaxButtonEnable",
        parse: parse_min_max_button_enable,
    },
    FieldParse {
        token: "MinMaxButtonHightlited",
        parse: parse_min_max_button_hightlited,
    },
    FieldParse {
        token: "MinMaxButtonPushed",
        parse: parse_min_max_button_pushed,
    },
    FieldParse {
        token: "MinMaxUL",
        parse: parse_min_max_ul,
    },
    FieldParse {
        token: "MinMaxLR",
        parse: parse_min_max_lr,
    },
    FieldParse {
        token: "GeneralUL",
        parse: parse_general_ul,
    },
    FieldParse {
        token: "GeneralLR",
        parse: parse_general_lr,
    },
    FieldParse {
        token: "UAttackUL",
        parse: parse_u_attack_ul,
    },
    FieldParse {
        token: "UAttackLR",
        parse: parse_u_attack_lr,
    },
    FieldParse {
        token: "OptionsUL",
        parse: parse_options_ul,
    },
    FieldParse {
        token: "OptionsLR",
        parse: parse_options_lr,
    },
    FieldParse {
        token: "WorkerUL",
        parse: parse_worker_ul,
    },
    FieldParse {
        token: "WorkerLR",
        parse: parse_worker_lr,
    },
    FieldParse {
        token: "ChatUL",
        parse: parse_chat_ul,
    },
    FieldParse {
        token: "ChatLR",
        parse: parse_chat_lr,
    },
    FieldParse {
        token: "BeaconUL",
        parse: parse_beacon_ul,
    },
    FieldParse {
        token: "BeaconLR",
        parse: parse_beacon_lr,
    },
    FieldParse {
        token: "PowerBarUL",
        parse: parse_power_bar_ul,
    },
    FieldParse {
        token: "PowerBarLR",
        parse: parse_power_bar_lr,
    },
    FieldParse {
        token: "MoneyUL",
        parse: parse_money_ul,
    },
    FieldParse {
        token: "MoneyLR",
        parse: parse_money_lr,
    },
    FieldParse {
        token: "CommandMarkerImage",
        parse: parse_command_marker_image,
    },
    FieldParse {
        token: "ExpBarForegroundImage",
        parse: parse_exp_bar_foreground_image,
    },
    FieldParse {
        token: "PowerPurchaseImage",
        parse: parse_power_purchase_image,
    },
    FieldParse {
        token: "GenArrow",
        parse: parse_gen_arrow,
    },
    FieldParse {
        token: "ChatPanelWidth",
        parse: parse_chat_panel_width,
    },
    FieldParse {
        token: "ChatPanelHeight",
        parse: parse_chat_panel_height,
    },
    FieldParse {
        token: "BeaconPanelX",
        parse: parse_beacon_panel_x,
    },
    FieldParse {
        token: "BeaconPanelY",
        parse: parse_beacon_panel_y,
    },
    FieldParse {
        token: "BeaconPanelWidth",
        parse: parse_beacon_panel_width,
    },
    FieldParse {
        token: "BeaconPanelHeight",
        parse: parse_beacon_panel_height,
    },
    FieldParse {
        token: "PopupMessageX",
        parse: parse_popup_message_x,
    },
    FieldParse {
        token: "PopupMessageY",
        parse: parse_popup_message_y,
    },
    FieldParse {
        token: "PopupMessageWidth",
        parse: parse_popup_message_width,
    },
    FieldParse {
        token: "PopupMessageHeight",
        parse: parse_popup_message_height,
    },
    FieldParse {
        token: "BackgroundImage",
        parse: parse_background_image,
    },
    FieldParse {
        token: "ButtonLayout",
        parse: parse_button_layout,
    },
    FieldParse {
        token: "FontName",
        parse: parse_font_name,
    },
    FieldParse {
        token: "FontSize",
        parse: parse_font_size,
    },
    FieldParse {
        token: "TextColor",
        parse: parse_text_color,
    },
    FieldParse {
        token: "BorderColor",
        parse: parse_border_color,
    },
    FieldParse {
        token: "HighlightColor",
        parse: parse_highlight_color,
    },
];

impl Default for ControlBarSchemeManager {
    fn default() -> Self {
        Self::new()
    }
}

/// Ensure the control bar scheme manager exists and return a handle to it
pub fn ensure_control_bar_scheme_manager() -> crate::common::owned_lock::ProjectedRwLock<
    crate::common::ini_stores::UiIniDefs,
    ControlBarSchemeManager,
> {
    crate::common::common_services::common_services()
        .ini
        .control_bar_scheme_handle()
}

/// Initialize (or reinitialize) the global control bar scheme manager
pub fn initialize_control_bar_scheme_manager() {
    let manager = ensure_control_bar_scheme_manager();
    manager.write().clear();
    load_control_bar_scheme_files();
}

fn load_control_bar_scheme_files() {
    let mut ini = INI::new();
    for path in [
        "Data/INI/Default/ControlBarScheme.ini",
        "Data/INI/ControlBarScheme.ini",
    ] {
        if let Err(err) = ini.load(path, INILoadType::Overwrite) {
            warn!("Failed to load control bar scheme INI '{}': {}", path, err);
        }
    }
}

/// Get the control bar scheme manager if it has been initialized
pub fn get_control_bar_scheme_manager() -> Option<
    crate::common::owned_lock::ProjectedRwLock<
        crate::common::ini_stores::UiIniDefs,
        ControlBarSchemeManager,
    >,
> {
    Some(
        crate::common::common_services::common_services()
            .ini
            .control_bar_scheme_handle(),
    )
}

/// Parse control bar scheme definition from INI file
/// This is the main entry point called by the INI parser
pub fn parse_control_bar_scheme_definition(ini: &mut INI) -> INIResult<()> {
    // Read the scheme name
    let name = match ini.get_next_value_token().or_else(|| ini.get_first_token()) {
        Some(token) => token,
        None => return Err(INIError::InvalidData),
    };
    if name.trim().is_empty() {
        return Err(INIError::InvalidData);
    }

    let manager_handle = ensure_control_bar_scheme_manager();
    let mut manager = manager_handle.write();

    // Create new control bar scheme (or clear existing one)
    let scheme = manager.new_control_bar_scheme(name);

    // Parse the scheme fields using the field parsing table
    scheme.parse_scheme_fields(ini)?;

    // Validate the scheme
    scheme.validate()?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_control_bar_scheme_creation() {
        let scheme = ControlBarScheme::new("TestScheme".to_string());
        assert_eq!(scheme.get_name(), "testscheme");
        assert_eq!(scheme.screen_width, 1024);
        assert_eq!(scheme.screen_height, 768);
    }

    fn parse_scheme_fixture(name: &str, image_layers: &[i32]) -> ControlBarScheme {
        use crate::common::common_services::{CommonServices, with_common_services};
        use std::sync::Arc;

        let root = tempfile::tempdir().unwrap();
        let mut source = format!(
            "ControlBarScheme {name}\n CommandBarBorderColor R:124 G:62 B:0 A:255\n"
        );
        for (index, layer) in image_layers.iter().enumerate() {
            source.push_str(&format!(
                "ImagePart\n  Position = 0 0\n  Size = 8 8\n  ImageName = Layer{index}\n  Layer = {layer}\nEnd\n"
            ));
        }
        source.push_str("End\n");
        let path = root.path().join("ControlBarScheme.ini");
        std::fs::write(&path, source).unwrap();

        let common = Arc::new(CommonServices::new());
        with_common_services(&common, || {
            let mut ini = INI::new();
            ini.load(&path, INILoadType::Overwrite).unwrap();
            get_control_bar_scheme_manager()
                .unwrap()
                .read()
                .find_scheme(name)
                .unwrap()
                .clone()
        })
    }

    #[test]
    fn control_bar_scheme_ini_keeps_valid_image_layers() {
        let name = format!("TestImageLayers_{}", std::process::id());
        let scheme = parse_scheme_fixture(&name, &[0, 3, 5]);
        assert_eq!(scheme.command_bar_border_color, 0xff7c_3e00);
        assert_eq!(
            scheme
                .scheme_images
                .iter()
                .map(|image| image.layer)
                .collect::<Vec<_>>(),
            vec![0, 3, 5]
        );
    }

    #[test]
    fn control_bar_scheme_ini_matches_cpp_invalid_layer_diagnostic_and_fallback() {
        for invalid_layer in [-1, 6] {
            let name = format!(
                "TestInvalidImageLayer_{}_{}",
                std::process::id(),
                invalid_layer
            );
            let parsed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                parse_scheme_fixture(&name, &[invalid_layer])
            }));

            if cfg!(debug_assertions) {
                assert!(
                    parsed.is_err(),
                    "debug parse should assert on invalid layer"
                );
            } else {
                assert_eq!(parsed.unwrap().scheme_images[0].layer, 0);
            }
        }
    }

    #[test]
    fn test_control_bar_scheme_resolution_support() {
        let scheme = ControlBarScheme::new("TestScheme".to_string());
        assert!(scheme.supports_resolution(1024, 768));
        assert!(!scheme.supports_resolution(1280, 720));
    }

    #[test]
    fn test_control_bar_scheme_aspect_ratio() {
        let scheme = ControlBarScheme::new("TestScheme".to_string());
        let aspect_ratio = scheme.get_aspect_ratio();
        assert_eq!(aspect_ratio, 1024.0 / 768.0);
    }

    #[test]
    fn test_control_bar_scheme_area_checks() {
        let scheme = ControlBarScheme::new("TestScheme".to_string());

        // Test control bar area (default: x=0, y=568, w=1024, h=200)
        assert!(scheme.is_in_control_bar(100, 600));
        assert!(scheme.is_in_control_bar(0, 568));
        assert!(!scheme.is_in_control_bar(-1, 600));
        assert!(!scheme.is_in_control_bar(100, 567));

        // Test minimap area (default: x=10, y=578, w=160, h=120)
        assert!(scheme.is_in_minimap(50, 600));
        assert!(scheme.is_in_minimap(10, 578));
        assert!(!scheme.is_in_minimap(5, 600));
        assert!(!scheme.is_in_minimap(50, 577));
    }

    #[test]
    fn test_control_bar_scheme_colors() {
        let mut scheme = ControlBarScheme::new("TestScheme".to_string());

        // Test default colors
        let (r, g, b, a) = scheme.get_text_color();
        assert_eq!((r, g, b, a), (1.0, 1.0, 1.0, 1.0));

        // Test setting colors
        scheme.set_text_color(0.5, 0.6, 0.7, 0.8);
        let (r, g, b, a) = scheme.get_text_color();
        assert_eq!((r, g, b, a), (0.5, 0.6, 0.7, 0.8));
    }

    #[test]
    fn test_control_bar_scheme_validation_valid() {
        let scheme = ControlBarScheme::new("TestScheme".to_string());
        assert!(scheme.validate().is_ok());
    }

    #[test]
    fn test_control_bar_scheme_validation_invalid_dimensions() {
        let mut scheme = ControlBarScheme::new("TestScheme".to_string());
        scheme.screen_width = 0;
        assert!(scheme.validate().is_err());
    }

    #[test]
    fn test_control_bar_scheme_validation_invalid_colors() {
        let mut scheme = ControlBarScheme::new("TestScheme".to_string());
        scheme.text_color_r = 2.0; // Invalid color value
        assert!(scheme.validate().is_err());
    }

    #[test]
    fn test_control_bar_scheme_manager() {
        let mut manager = ControlBarSchemeManager::new();
        assert_eq!(manager.count(), 0);

        // Add a scheme
        let scheme = manager.new_control_bar_scheme("TestScheme".to_string());
        scheme.screen_width = 1280;

        assert_eq!(manager.count(), 1);

        // Find the scheme
        let found = manager.find_scheme("TestScheme");
        assert!(found.is_some());
        assert_eq!(found.unwrap().screen_width, 1280);

        // Set active scheme
        assert!(manager.set_active_scheme("TestScheme".to_string()).is_ok());
        let active = manager.get_active_scheme();
        assert!(active.is_some());
        assert_eq!(active.unwrap().screen_width, 1280);
    }

    #[test]
    fn marker_base_is_captured_once_before_stage_motion() {
        let mut manager = ControlBarSchemeManager::new();
        manager.capture_marker_base_once(6, 476);
        manager.capture_marker_base_once(6, 576);
        assert!(manager.marker_base_captured());
        assert_eq!(
            manager.get_background_marker_pos(),
            ICoord2D { x: 6, y: 476 }
        );
        assert_eq!(
            manager.get_foreground_marker_pos(),
            ICoord2D { x: 6, y: 476 }
        );
        manager.clear();
        assert!(!manager.marker_base_captured());
        assert_eq!(manager.get_background_marker_pos(), ICoord2D { x: 0, y: 0 });
    }

    #[test]
    fn control_bar_scheme_manager_preserves_cpp_list_order() {
        let mut manager = ControlBarSchemeManager::new();

        manager.new_control_bar_scheme("FirstScheme".to_string());
        manager.new_control_bar_scheme("SecondScheme".to_string());
        manager.new_control_bar_scheme("ThirdScheme".to_string());

        let names: Vec<&str> = manager
            .get_scheme_names()
            .into_iter()
            .map(String::as_str)
            .collect();
        assert_eq!(names, vec!["firstscheme", "secondscheme", "thirdscheme"]);

        manager
            .new_control_bar_scheme("SecondScheme".to_string())
            .screen_width = 1600;
        let names_after_overwrite: Vec<&str> = manager
            .get_scheme_names()
            .into_iter()
            .map(String::as_str)
            .collect();
        assert_eq!(
            names_after_overwrite,
            vec!["firstscheme", "secondscheme", "thirdscheme"]
        );
        assert_eq!(
            manager
                .find_scheme("SecondScheme")
                .map(|scheme| scheme.screen_width),
            Some(1600)
        );

        assert!(manager.remove_scheme("FirstScheme").is_some());
        let names_after_remove: Vec<&str> = manager
            .get_scheme_names()
            .into_iter()
            .map(String::as_str)
            .collect();
        assert_eq!(names_after_remove, vec!["secondscheme", "thirdscheme"]);
    }

    #[test]
    fn control_bar_scheme_resolution_ties_keep_cpp_list_order() {
        let mut manager = ControlBarSchemeManager::new();

        let first = manager.new_control_bar_scheme("FirstMatch".to_string());
        first.screen_width = 1024;
        first.screen_height = 768;

        let second = manager.new_control_bar_scheme("SecondMatch".to_string());
        second.screen_width = 1024;
        second.screen_height = 768;

        let found = manager.find_scheme_for_resolution(1024, 768);
        assert!(found.is_some());
        assert_eq!(found.unwrap().get_name(), "firstmatch");
    }

    #[test]
    fn test_control_bar_scheme_manager_resolution_matching() {
        let mut manager = ControlBarSchemeManager::new();

        // Add schemes for different resolutions
        let scheme1 = manager.new_control_bar_scheme("1024x768".to_string());
        scheme1.screen_width = 1024;
        scheme1.screen_height = 768;

        let scheme2 = manager.new_control_bar_scheme("1280x720".to_string());
        scheme2.screen_width = 1280;
        scheme2.screen_height = 720;

        // Test exact match
        let found = manager.find_scheme_for_resolution(1024, 768);
        assert!(found.is_some());
        assert_eq!(found.unwrap().get_name(), "1024x768");

        // Test no exact match (should find closest aspect ratio)
        let found = manager.find_scheme_for_resolution(1920, 1080);
        assert!(found.is_some());
        // 1920/1080 = 1.77, 1280/720 = 1.77, 1024/768 = 1.33
        // So 1280x720 should be closer
        assert_eq!(found.unwrap().get_name(), "1280x720");
    }

    #[test]
    fn field_table_recognizes_cpp_fixed_hud_button_tokens() {
        // C++ ControlBarScheme.cpp:55-138 field table. These tokens feed
        // ControlBarScheme::init (ControlBarScheme.cpp:401-662) which binds
        // the fixed HUD button art (options / idle worker / beacon /
        // communicator / general / toggle / queue / exp bar); dropping any of
        // them silently leaves the matching ControlBar.wnd button unbound.
        let cpp_tokens = [
            "QueueButtonImage",
            "RightHUDImage",
            "OptionsButtonEnable",
            "OptionsButtonHightlited",
            "OptionsButtonPushed",
            "OptionsButtonDisabled",
            "IdleWorkerButtonEnable",
            "IdleWorkerButtonHightlited",
            "IdleWorkerButtonPushed",
            "IdleWorkerButtonDisabled",
            "BuddyButtonEnable",
            "BuddyButtonHightlited",
            "BuddyButtonPushed",
            "BuddyButtonDisabled",
            "BeaconButtonEnable",
            "BeaconButtonHightlited",
            "BeaconButtonPushed",
            "BeaconButtonDisabled",
            "GeneralButtonEnable",
            "GeneralButtonHightlited",
            "GeneralButtonPushed",
            "GeneralButtonDisabled",
            "UAttackButtonEnable",
            "UAttackButtonHightlited",
            "UAttackButtonPushed",
            "MinMaxButtonEnable",
            "MinMaxButtonHightlited",
            "MinMaxButtonPushed",
            "ToggleButtonUpIn",
            "ToggleButtonUpOn",
            "ToggleButtonUpPushed",
            "ToggleButtonDownIn",
            "ToggleButtonDownOn",
            "ToggleButtonDownPushed",
            "GenBarButtonIn",
            "GenBarButtonOn",
            "MinMaxUL",
            "MinMaxLR",
            "GeneralUL",
            "GeneralLR",
            "UAttackUL",
            "UAttackLR",
            "OptionsUL",
            "OptionsLR",
            "WorkerUL",
            "WorkerLR",
            "ChatUL",
            "ChatLR",
            "BeaconUL",
            "BeaconLR",
            "PowerBarUL",
            "PowerBarLR",
            "MoneyUL",
            "MoneyLR",
            "CommandMarkerImage",
            "ExpBarForegroundImage",
            "PowerPurchaseImage",
            "GenArrow",
        ];
        for token in cpp_tokens {
            assert!(
                CONTROL_BAR_SCHEME_FIELDS
                    .iter()
                    .any(|field| field.token.eq_ignore_ascii_case(token)),
                "ControlBarScheme field table is missing C++ token {token}"
            );
        }
    }

    #[test]
    fn field_table_parses_america8x6_button_art_and_slots() {
        let mut scheme = ControlBarScheme::default();
        for field in CONTROL_BAR_SCHEME_FIELDS {
            let args: &[&str] = match field.token.to_ascii_lowercase().as_str() {
                "queuebuttonimage" => &["SCBigButton"],
                "optionsbuttonenable" => &["SAOptions"],
                "optionsbuttonhightlited" => &["SAOptionsH"],
                "idleworkerbuttonenable" => &["SAWorker"],
                "generalbuttonenable" => &["SAGeneral"],
                "expbarforegroundimage" => &["SAExpBar"],
                "optionsul" => &["X:184", "Y:490"],
                "optionslr" => &["X:220", "Y:514"],
                "generalul" => &["X:719", "Y:432"],
                "generallr" => &["X:799", "Y:463"],
                _ => continue,
            };
            (field.parse)(&mut INI::new(), &mut scheme, args)
                .unwrap_or_else(|err| panic!("parse {} failed: {err:?}", field.token));
        }
        assert_eq!(scheme.queue_button_image, "SCBigButton");
        assert_eq!(scheme.options_button_enable, "SAOptions");
        assert_eq!(scheme.options_button_hightlited, "SAOptionsH");
        assert_eq!(scheme.idle_worker_button_enable, "SAWorker");
        assert_eq!(scheme.general_button_enable, "SAGeneral");
        assert_eq!(scheme.exp_bar_foreground_image, "SAExpBar");
        assert_eq!((scheme.options_ul.x, scheme.options_ul.y), (184, 490));
        assert_eq!((scheme.options_lr.x, scheme.options_lr.y), (220, 514));
        assert_eq!((scheme.general_ul.x, scheme.general_ul.y), (719, 432));
        assert_eq!((scheme.general_lr.x, scheme.general_lr.y), (799, 463));
    }

    #[test]
    fn parse_scheme_side_field_from_ini_and_overwrite_clears_side() {
        use crate::common::common_services::{with_common_services, CommonServices};
        use std::sync::Arc;

        assert!(
            CONTROL_BAR_SCHEME_FIELDS
                .iter()
                .any(|field| field.token.eq_ignore_ascii_case("Side")),
            "ControlBarScheme field table is missing C++ token Side"
        );

        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("ControlBarScheme.ini");
        let source = "\
ControlBarScheme CustomAmerica
  Side = America
End
ControlBarScheme QuotedObserver
  Side = \"Observer\"
End
ControlBarScheme ClearedSide
  Side = America
  Side =
End
";
        std::fs::write(&path, source).unwrap();

        let common = Arc::new(CommonServices::new());
        with_common_services(&common, || {
            let mut ini = INI::new();
            ini.load(&path, INILoadType::Overwrite).unwrap();
            let manager_handle = get_control_bar_scheme_manager().unwrap();
            {
                let manager = manager_handle.read();
                assert_eq!(
                    manager.find_scheme("CustomAmerica").unwrap().side,
                    "America"
                );
                assert_eq!(
                    manager.find_scheme("QuotedObserver").unwrap().side,
                    "Observer"
                );
                assert_eq!(manager.find_scheme("ClearedSide").unwrap().side, "");
            }
            {
                let mut manager = manager_handle.write();
                let overwritten = manager.new_control_bar_scheme("CustomAmerica".to_string());
                assert_eq!(overwritten.side, "");
            }
        });
    }

    #[test]
    fn set_active_scheme_for_side_prefers_side_field_and_highest_creation_res() {
        let mut manager = ControlBarSchemeManager::new();

        let low = manager.new_control_bar_scheme("CustomLow".to_string());
        low.side = "America".to_string();
        low.screen_creation_res = ICoord2D { x: 800, y: 600 };

        let high_first = manager.new_control_bar_scheme("CustomHighFirst".to_string());
        high_first.side = "AMERICA".to_string();
        high_first.screen_creation_res = ICoord2D { x: 1024, y: 768 };

        let high_second = manager.new_control_bar_scheme("CustomHighSecond".to_string());
        high_second.side = "america".to_string();
        high_second.screen_creation_res = ICoord2D { x: 1024, y: 768 };

        // Even a legacy-named scheme with empty side must not beat an explicit side match.
        let legacy = manager.new_control_bar_scheme("America8x6".to_string());
        legacy.screen_creation_res = ICoord2D { x: 1600, y: 1200 };

        assert!(manager.set_active_scheme_for_side("america").is_ok());
        assert_eq!(
            manager.get_active_scheme().unwrap().get_name(),
            "customhighfirst"
        );
    }

    #[test]
    fn set_active_scheme_for_side_empty_falls_back_to_observer() {
        let mut manager = ControlBarSchemeManager::new();

        let obs_small = manager.new_control_bar_scheme("ObsSmall".to_string());
        obs_small.side = "Observer".to_string();
        obs_small.screen_creation_res = ICoord2D { x: 800, y: 600 };

        let obs_large = manager.new_control_bar_scheme("ObsLarge".to_string());
        obs_large.side = "observer".to_string();
        obs_large.screen_creation_res = ICoord2D { x: 1280, y: 1024 };

        assert!(manager.set_active_scheme_for_side("").is_ok());
        assert_eq!(manager.get_active_scheme().unwrap().get_name(), "obslarge");

        assert!(manager.set_active_scheme_for_side("   ").is_ok());
        assert_eq!(manager.get_active_scheme().unwrap().get_name(), "obslarge");
    }

    #[test]
    fn set_active_scheme_for_side_legacy_fallback_only_for_empty_scheme_side() {
        let mut manager = ControlBarSchemeManager::new();

        // Explicit non-matching side must not be hijacked by name-prefix or <side>8x6 fallback.
        let wrong_side = manager.new_control_bar_scheme("America8x6".to_string());
        wrong_side.side = "China".to_string();

        let subfaction = manager.new_control_bar_scheme("AmericaSW".to_string());
        subfaction.side = "AmericaSuperWeaponGeneral".to_string();

        assert!(manager.set_active_scheme_for_side("America").is_err());
        assert!(manager.get_active_scheme().is_none());

        // Legacy schemes with empty side still resolve via prefix in scheme_order, then <side>8x6.
        let prefix_first = manager.new_control_bar_scheme("GLACustomA".to_string());
        prefix_first.side = String::new();
        let prefix_second = manager.new_control_bar_scheme("GLACustomB".to_string());
        prefix_second.side = String::new();

        assert!(manager.set_active_scheme_for_side("GLA").is_ok());
        assert_eq!(
            manager.get_active_scheme().unwrap().get_name(),
            "glacustoma"
        );

        let exact_legacy = manager.new_control_bar_scheme("GLA8x6".to_string());
        exact_legacy.side = String::new();

        assert!(manager.set_active_scheme_for_side("GLA").is_ok());
        assert_eq!(manager.get_active_scheme().unwrap().get_name(), "gla8x6");
    }

    #[test]
    fn set_active_scheme_for_side_falls_back_to_default_scheme() {
        let mut manager = ControlBarSchemeManager::new();

        let _default = manager.new_control_bar_scheme("Default".to_string());
        let china = manager.new_control_bar_scheme("China8x6".to_string());
        china.side = "China".to_string();
        let gla = manager.new_control_bar_scheme("GLACustom".to_string());
        gla.side = String::new();

        assert_eq!(manager.set_active_scheme_for_side("America"), Ok(()));
        assert_eq!(
            manager.get_active_scheme().map(ControlBarScheme::get_name),
            Some("default")
        );

        assert_eq!(manager.set_active_scheme_for_side("China"), Ok(()));
        assert_eq!(
            manager.get_active_scheme().map(ControlBarScheme::get_name),
            Some("china8x6")
        );

        assert_eq!(manager.set_active_scheme_for_side("GLA"), Ok(()));
        assert_eq!(
            manager.get_active_scheme().map(ControlBarScheme::get_name),
            Some("glacustom")
        );
    }

    #[test]
    fn set_active_scheme_for_side_with_size_matches_small_suffix_and_fallbacks() {
        let mut manager = ControlBarSchemeManager::new();

        let america_full = manager.new_control_bar_scheme("AmericaFull".to_string());
        america_full.side = "America".to_string();
        america_full.screen_creation_res = ICoord2D { x: 1024, y: 768 };

        let small_low = manager.new_control_bar_scheme("AmericaSmallLow".to_string());
        small_low.side = "AmericaSmall".to_string();
        small_low.screen_creation_res = ICoord2D { x: 800, y: 600 };

        let small_high = manager.new_control_bar_scheme("AmericaSmallHigh".to_string());
        small_high.side = "americasmall".to_string();
        small_high.screen_creation_res = ICoord2D { x: 1280, y: 1024 };

        let small_tie = manager.new_control_bar_scheme("AmericaSmallTie".to_string());
        small_tie.side = "AMERICASMALL".to_string();
        small_tie.screen_creation_res = ICoord2D { x: 1280, y: 1024 };

        let observer = manager.new_control_bar_scheme("ObserverFull".to_string());
        observer.side = "Observer".to_string();
        observer.screen_creation_res = ICoord2D { x: 800, y: 600 };

        let small_only = manager.new_control_bar_scheme("OnlySmall".to_string());
        small_only.side = "Small".to_string();
        small_only.screen_creation_res = ICoord2D { x: 800, y: 600 };

        let default = manager.new_control_bar_scheme("Default".to_string());
        default.side = "Default".to_string();
        default.screen_creation_res = ICoord2D { x: 800, y: 600 };

        assert_eq!(
            manager.set_active_scheme_for_side_with_size("America", true),
            Ok(())
        );
        assert_eq!(
            manager.get_active_scheme().map(ControlBarScheme::get_name),
            Some("americasmallhigh")
        );

        assert_eq!(
            manager.set_active_scheme_for_side_with_size("America", false),
            Ok(())
        );
        assert_eq!(
            manager.get_active_scheme().map(ControlBarScheme::get_name),
            Some("americafull")
        );

        assert_eq!(
            manager.set_active_scheme_for_side_with_size("China", true),
            Ok(())
        );
        assert_eq!(
            manager.get_active_scheme().map(ControlBarScheme::get_name),
            Some("default")
        );

        // C++ ControlBarScheme.cpp:1085-1091 returns early on exact case-sensitive side match.
        assert_eq!(
            manager.set_active_scheme("AmericaSmallLow".to_string()),
            Ok(())
        );
        assert_eq!(
            manager.set_active_scheme_for_side_with_size("America", true),
            Ok(())
        );
        assert_eq!(
            manager.get_active_scheme().map(ControlBarScheme::get_name),
            Some("americasmalllow")
        );

        assert_eq!(
            manager.set_active_scheme_for_side_with_size("", false),
            Ok(())
        );
        assert_eq!(
            manager.get_active_scheme().map(ControlBarScheme::get_name),
            Some("observerfull")
        );

        // C++ ControlBarScheme.cpp:1082-1095 concatenates "Small" before checking isEmpty().
        assert_eq!(
            manager.set_active_scheme_for_side_with_size("", true),
            Ok(())
        );
        assert_eq!(
            manager.get_active_scheme().map(ControlBarScheme::get_name),
            Some("onlysmall")
        );

        assert!(manager.remove_scheme("Default").is_some());
        assert_eq!(
            manager.set_active_scheme_for_side_with_size("China", true),
            Err("No scheme for side")
        );
        assert!(manager.get_active_scheme().is_none());
    }

    #[test]
    fn parse_anim_type_matches_cpp_lookup_table() {
        assert_eq!(AnimType::SlideRight as i32, 0);
        assert_eq!(parse_anim_type("SLIDE_RIGHT"), Some(AnimType::SlideRight));
        assert_eq!(parse_anim_type("slide_right"), Some(AnimType::SlideRight));
        assert_eq!(
            parse_anim_type("  Slide_Right  "),
            Some(AnimType::SlideRight)
        );
        assert_eq!(parse_anim_type("SLIDE_LEFT"), None);
        assert_eq!(parse_anim_type(""), None);
    }

    #[test]
    fn duration_frames_from_ms_rounds_up_at_30_fps() {
        assert_eq!(duration_frames_from_ms(0), 0);
        assert_eq!(duration_frames_from_ms(1), 1);
        assert_eq!(duration_frames_from_ms(33), 1);
        assert_eq!(duration_frames_from_ms(34), 2);
        assert_eq!(duration_frames_from_ms(250), 8);
        assert_eq!(duration_frames_from_ms(500), 15);
        assert_eq!(duration_frames_from_ms(1000), 30);
    }

    #[test]
    fn slide_right_progress_matches_cpp_anim_slide_right() {
        let final_pos = ICoord2D { x: 110, y: 99 };

        // Zero duration is a no-op.
        assert_eq!(
            slide_right_progress(
                ICoord2D { x: 10, y: 25 },
                ICoord2D { x: 5, y: 6 },
                final_pos,
                0,
                0,
            ),
            (ICoord2D { x: 10, y: 25 }, ICoord2D { x: 5, y: 6 }, 0)
        );

        // Frame 0 captures start_pos, interpolates x, and leaves y untouched.
        let (pos, start, frame) = slide_right_progress(
            ICoord2D { x: 10, y: 25 },
            ICoord2D { x: 0, y: 0 },
            final_pos,
            0,
            4,
        );
        assert_eq!(pos, ICoord2D { x: 35, y: 25 });
        assert_eq!(start, ICoord2D { x: 10, y: 25 });
        assert_eq!(frame, 1);

        let (pos, start, frame) = slide_right_progress(pos, start, final_pos, frame, 4);
        assert_eq!((pos, start, frame), (ICoord2D { x: 60, y: 25 }, ICoord2D { x: 10, y: 25 }, 2));

        let (pos, start, frame) = slide_right_progress(pos, start, final_pos, frame, 4);
        assert_eq!((pos, start, frame), (ICoord2D { x: 85, y: 25 }, ICoord2D { x: 10, y: 25 }, 3));

        let (pos, start, frame) = slide_right_progress(pos, start, final_pos, frame, 4);
        assert_eq!((pos, start, frame), (ICoord2D { x: 110, y: 25 }, ICoord2D { x: 10, y: 25 }, 4));

        // Wrap step restores both x and y to start_pos and resets frame to 0.
        assert_eq!(
            slide_right_progress(ICoord2D { x: pos.x, y: 40 }, start, final_pos, frame, 4),
            (ICoord2D { x: 10, y: 25 }, ICoord2D { x: 10, y: 25 }, 0)
        );

        // Integer division truncates toward zero.
        let (pos, start, frame) = slide_right_progress(
            ICoord2D { x: 0, y: 10 },
            ICoord2D { x: 0, y: 0 },
            ICoord2D { x: 10, y: 10 },
            0,
            3,
        );
        assert_eq!((pos, frame), (ICoord2D { x: 3, y: 10 }, 1));
        let (pos, _start, frame) =
            slide_right_progress(pos, start, ICoord2D { x: 10, y: 10 }, frame, 3);
        assert_eq!((pos, frame), (ICoord2D { x: 6, y: 10 }, 2));

        // Negative delta avoids unsigned wraparound.
        let (pos, start, frame) = slide_right_progress(
            ICoord2D { x: 100, y: 10 },
            ICoord2D { x: 0, y: 0 },
            ICoord2D { x: 0, y: 10 },
            0,
            4,
        );
        assert_eq!((pos, start, frame), (ICoord2D { x: 75, y: 10 }, ICoord2D { x: 100, y: 10 }, 1));
    }
}
