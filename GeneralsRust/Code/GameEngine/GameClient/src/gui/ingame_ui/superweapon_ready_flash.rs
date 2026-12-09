//! C++ InGameUI.cpp:3654-3666 READY strip flash (not static yellow 0:00).

/// C++ `m_superweaponUsedFlashColor` / last-flash-frame pair.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SuperweaponFlashState {
    pub used_flash_color: bool,
    pub last_flash_frame: u32,
}

/// C++ drawName/drawTime color 0 → default white.
pub const SUPERWEAPON_NORMAL_RGBA: [f32; 4] = [1.0, 1.0, 1.0, 1.0];
/// C++ `InGameUI.cpp:990`: `m_superweaponFlashColor = GameMakeColor(255, 255, 255, 255)`.
pub const SUPERWEAPON_FLASH_RGBA: [f32; 4] = [1.0, 1.0, 1.0, 1.0];
/// C++ `InGameUI.cpp:984`: `m_superweaponNormalPointSize = 10`.
pub const SUPERWEAPON_NORMAL_POINT_SIZE: f32 = 10.0;
/// C++ `InGameUI.cpp:987`: `m_superweaponReadyPointSize = 10`.
pub const SUPERWEAPON_READY_POINT_SIZE: f32 = 10.0;

/// C++ InGameUI.cpp:3654-3666 — READY blinks flash color vs default.
pub fn superweapon_ready_draw_style(
    frame: u32,
    ready: bool,
    flash_duration: u32,
    flash_rgba: [f32; 4],
    state: &mut SuperweaponFlashState,
) -> ([f32; 4], f32) {
    superweapon_ready_draw_style_with_sizes(
        frame,
        ready,
        flash_duration,
        flash_rgba,
        SUPERWEAPON_NORMAL_POINT_SIZE,
        SUPERWEAPON_READY_POINT_SIZE,
        state,
    )
}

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ready_strip_flashes_instead_of_static_yellow() {
        crate::test_support::ensure_ambient_host();
        // C++ constructor defaults (InGameUI.cpp:984, :987, :990): white flash, 10pt ready font.
        assert_eq!(SUPERWEAPON_FLASH_RGBA, [1.0, 1.0, 1.0, 1.0]);
        assert_eq!(SUPERWEAPON_NORMAL_POINT_SIZE, 10.0);
        assert_eq!(SUPERWEAPON_READY_POINT_SIZE, 10.0);

        // Given: authored flash color and 15-frame flash duration, usedFlashColor starts true.
        let authored_flash = [1.0, 1.0, 0.2, 1.0];
        let mut state = SuperweaponFlashState {
            used_flash_color: true,
            last_flash_frame: 0,
        };

        // When: countdown is not ready
        let (idle, idle_size) = superweapon_ready_draw_style_with_sizes(
            1,
            false,
            15,
            authored_flash,
            10.0,
            14.0,
            &mut state,
        );
        // Then: default white, normal font
        assert_eq!(idle, SUPERWEAPON_NORMAL_RGBA);
        assert_eq!(idle_size, 10.0);

        // When: READY at frame 1 (toggle window)
        let (ready0, ready_size) = superweapon_ready_draw_style_with_sizes(
            1,
            true,
            15,
            authored_flash,
            10.0,
            14.0,
            &mut state,
        );
        // Then: authored ready font, default color (not static yellow)
        assert_eq!(ready_size, 14.0);
        assert_eq!(ready0, SUPERWEAPON_NORMAL_RGBA);
        assert_ne!(ready0, authored_flash);

        // When: READY after flash duration
        let (ready1, _) = superweapon_ready_draw_style_with_sizes(
            16,
            true,
            15,
            authored_flash,
            10.0,
            14.0,
            &mut state,
        );
        // Then: flash color (blink)
        assert_eq!(ready1, authored_flash);

        // When: READY after another duration
        let (ready2, _) = superweapon_ready_draw_style_with_sizes(
            31,
            true,
            15,
            authored_flash,
            10.0,
            14.0,
            &mut state,
        );
        // Then: back to default
        assert_eq!(ready2, SUPERWEAPON_NORMAL_RGBA);
    }
}
