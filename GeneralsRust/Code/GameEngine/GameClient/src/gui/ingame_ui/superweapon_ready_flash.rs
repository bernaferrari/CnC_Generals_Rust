//! C++ InGameUI.cpp:3654-3666 READY strip flash (not static yellow 0:00).

/// C++ `m_superweaponUsedFlashColor` / last-flash-frame pair.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SuperweaponFlashState {
    pub used_flash_color: bool,
    pub last_flash_frame: u32,
}

/// C++ drawName/drawTime color 0 → default white.
pub const SUPERWEAPON_NORMAL_RGBA: [f32; 4] = [1.0, 1.0, 1.0, 1.0];
/// C++ `InGameUI.cpp:984`: `m_superweaponNormalPointSize = 10`.
pub const SUPERWEAPON_NORMAL_POINT_SIZE: f32 = 10.0;
/// C++ `InGameUI.cpp:987`: `m_superweaponReadyPointSize = 10`.
pub const SUPERWEAPON_READY_POINT_SIZE: f32 = 10.0;

/// C++ InGameUI.cpp:3629, :3654-3666 — READY blinks flash color vs default
/// using the admitted normal/ready point sizes from `InGameUI.ini` / `Language.ini`.
pub fn superweapon_ready_draw_style_with_sizes(
    frame: u32,
    ready: bool,
    flash_duration: u32,
    flash_rgba: [f32; 4],
    normal_point_size: f32,
    ready_point_size: f32,
    state: &mut SuperweaponFlashState,
) -> ([f32; 4], f32) {
    if !ready {
        return (SUPERWEAPON_NORMAL_RGBA, normal_point_size);
    }
    if flash_duration != 0 && frame >= state.last_flash_frame.saturating_add(flash_duration) {
        state.used_flash_color = !state.used_flash_color;
        state.last_flash_frame = frame;
    }
    let color = if flash_duration == 0 || state.used_flash_color {
        SUPERWEAPON_NORMAL_RGBA
    } else {
        flash_rgba
    };
    (color, ready_point_size)
}

