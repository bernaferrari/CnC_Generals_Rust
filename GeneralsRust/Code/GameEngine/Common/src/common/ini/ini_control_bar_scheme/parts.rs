use super::*;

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
    let delta_x =
        ((final_pos.x as i64 - next_start.x as i64) * next_frame as i64) / duration_frames as i64;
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
