//! Screen-space coordinate conversions between W3D logical coordinates and pixel coordinates.
//!
//! C++ source:
//! - `GeneralsMD/Code/GameEngineDevice/Include/W3DDevice/Common/W3DConvert.h` (lines 23-28)
//! - `GeneralsMD/Code/GameEngineDevice/Source/W3DDevice/Common/W3DConvert.cpp` (lines 48-78)

use game_engine::base_type::real_to_int;

/// Translate a W3D logical pixel coord with `(-1, -1)` at the lower left and
/// `(1, 1)` at the upper right to a pixel screen coord with `(0, 0)` at the
/// upper left.
///
/// Mirrors C++ `W3DLogicalScreenToPixelScreen`
/// (`W3DConvert.cpp:54-61`, using `REAL_TO_INT` from `Lib/BaseType.h:213`).
/// Values are not clamped to the viewport bounds.
#[inline]
pub fn w3d_logical_screen_to_pixel_screen(
    log_x: f32,
    log_y: f32,
    screen_width: i32,
    screen_height: i32,
) -> (i32, i32) {
    // W3DConvert.cpp:58-59:
    //   *screenX = REAL_TO_INT((screenWidth  * (logX + 1.0f)) / 2.0f);
    //   *screenY = REAL_TO_INT((screenHeight * (-logY + 1.0f)) / 2.0f);
    let screen_x = real_to_int(((screen_width as f32) * (log_x + 1.0)) / 2.0);
    let screen_y = real_to_int(((screen_height as f32) * (-log_y + 1.0)) / 2.0);
    (screen_x, screen_y)
}

/// Translate a pixel coord with `(0, 0)` at the upper left to the W3D logical
/// coord system with `(-1, -1)` in the lower left corner and `(1, 1)` in the
/// upper right corner.
///
/// Mirrors C++ `PixelScreenToW3DLogicalScreen` (`W3DConvert.cpp:70-78`).
/// Out-of-bounds pixels and zero dimensions follow raw IEEE-754 `f32`
/// arithmetic without clamping.
#[inline]
pub fn pixel_screen_to_w3d_logical_screen(
    screen_x: i32,
    screen_y: i32,
    screen_width: i32,
    screen_height: i32,
) -> (f32, f32) {
    // W3DConvert.cpp:75-76:
    //   *logX = ((2.0f * screenX) / (Real)screenWidth) - 1.0f;
    //   *logY = -(((2.0f * screenY) / (Real)screenHeight) - 1.0f);
    let log_x = ((2.0 * (screen_x as f32)) / (screen_width as f32)) - 1.0;
    let log_y = -(((2.0 * (screen_y as f32)) / (screen_height as f32)) - 1.0);
    (log_x, log_y)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logical_to_pixel_maps_corners_and_center() {
        for (width, height) in [(640, 480), (800, 600), (1024, 768), (1920, 1080)] {
            assert_eq!(
                w3d_logical_screen_to_pixel_screen(-1.0, -1.0, width, height),
                (0, height)
            );
            assert_eq!(
                w3d_logical_screen_to_pixel_screen(1.0, 1.0, width, height),
                (width, 0)
            );
            assert_eq!(
                w3d_logical_screen_to_pixel_screen(-1.0, 1.0, width, height),
                (0, 0)
            );
            assert_eq!(
                w3d_logical_screen_to_pixel_screen(1.0, -1.0, width, height),
                (width, height)
            );
            assert_eq!(
                w3d_logical_screen_to_pixel_screen(0.0, 0.0, width, height),
                (width / 2, height / 2)
            );
        }
    }

    #[test]
    fn pixel_to_logical_maps_corners_and_center_with_cpp_signs() {
        for (width, height) in [(640, 480), (800, 600), (1024, 768), (1920, 1080)] {
            assert_eq!(
                pixel_screen_to_w3d_logical_screen(0, height, width, height),
                (-1.0, -1.0)
            );
            assert_eq!(
                pixel_screen_to_w3d_logical_screen(width, 0, width, height),
                (1.0, 1.0)
            );
            assert_eq!(
                pixel_screen_to_w3d_logical_screen(0, 0, width, height),
                (-1.0, 1.0)
            );
            assert_eq!(
                pixel_screen_to_w3d_logical_screen(width, height, width, height),
                (1.0, -1.0)
            );
            let (cx, cy) =
                pixel_screen_to_w3d_logical_screen(width / 2, height / 2, width, height);
            assert_eq!(cx.to_bits(), 0.0_f32.to_bits());
            assert_eq!(cy.to_bits(), (-0.0_f32).to_bits());
        }
    }

    #[test]
    fn logical_to_pixel_truncates_toward_zero_like_real_to_int() {
        // Odd dimension center: 101.0 * 1.0 / 2.0 == 50.5 -> 50 (not 51).
        assert_eq!(w3d_logical_screen_to_pixel_screen(0.0, 0.0, 101, 101), (50, 50));

        // Exact binary fractions:
        //   100.0 * (-1.03125 + 1.0) / 2.0 == -1.5625 -> -1 (not -2)
        //   100.0 * (-1.03125 + 1.0) / 2.0 == -1.5625 -> -1 (not -2)
        assert_eq!(
            w3d_logical_screen_to_pixel_screen(-1.03125, 1.03125, 100, 100),
            (-1, -1)
        );

        //   100.0 * (1.03125 + 1.0) / 2.0 == 101.5625 -> 101 (not 102)
        assert_eq!(
            w3d_logical_screen_to_pixel_screen(1.03125, -1.03125, 100, 100),
            (101, 101)
        );
    }

    #[test]
    fn conversions_do_not_clamp_out_of_bounds_coordinates() {
        assert_eq!(
            pixel_screen_to_w3d_logical_screen(-200, 600, 800, 400),
            (-1.5, -2.0)
        );
        assert_eq!(
            w3d_logical_screen_to_pixel_screen(-1.5, -2.0, 800, 400),
            (-200, 600)
        );
    }

    #[test]
    fn exact_quarter_points_round_trip() {
        for (px, py, width, height) in [
            (256, 128, 1024, 512),
            (768, 384, 1024, 512),
            (100, 150, 800, 600),
            (600, 450, 800, 600),
        ] {
            let (lx, ly) = pixel_screen_to_w3d_logical_screen(px, py, width, height);
            assert_eq!(
                w3d_logical_screen_to_pixel_screen(lx, ly, width, height),
                (px, py)
            );
        }
    }

    #[test]
    fn zero_dimensions_and_non_finite_values_follow_cpp_semantics() {
        let (nan_x, nan_y) = pixel_screen_to_w3d_logical_screen(0, 0, 0, 0);
        assert!(nan_x.is_nan());
        assert!(nan_y.is_nan());

        let (inf_x, inf_y) = pixel_screen_to_w3d_logical_screen(10, 10, 0, 0);
        assert_eq!(inf_x, f32::INFINITY);
        assert_eq!(inf_y, f32::NEG_INFINITY);

        assert_eq!(
            w3d_logical_screen_to_pixel_screen(f32::NAN, -1.0e30, 800, 600),
            (i32::MIN, i32::MIN)
        );
    }
}
