//! Color conversion and manipulation utilities.
//!
//! Provides color format conversions, blending, and colorspace operations
//! ported from the C++ WW3D rendering system.

use glam::Vec3;

/// RGBA color represented as 4 bytes.
pub type ColorRGBA = [u8; 4];

/// Converts ARGB format (0xAARRGGBB) to RGBA bytes.
///
/// # C++ Reference
/// Common pattern in DX8 rendering code
#[inline]
pub fn argb_to_rgba(argb: u32) -> ColorRGBA {
    [
        ((argb >> 16) & 0xFF) as u8, // R
        ((argb >> 8) & 0xFF) as u8,  // G
        (argb & 0xFF) as u8,         // B
        ((argb >> 24) & 0xFF) as u8, // A
    ]
}

/// Converts RGB to HSV color space.
///
/// Returns (h, s, v) where:
/// - h: Hue in degrees [0, 360) (negative if undefined/monochrome)
/// - s: Saturation [0, 1]
/// - v: Value [0, 1]
///
/// # C++ Reference
/// `colorspace.h`: `RGB_To_HSV`
pub fn rgb_to_hsv(rgb: Vec3) -> Vec3 {
    let max = rgb.x.max(rgb.y).max(rgb.z);
    let min = rgb.x.min(rgb.y).min(rgb.z);

    // Value
    let v = max;

    // Saturation
    let s = if max != 0.0 { (max - min) / max } else { 0.0 };

    // Hue
    let h = if s == 0.0 {
        -1.0 // Undefined (monochrome)
    } else {
        let delta = max - min;
        let h_temp = if rgb.x == max {
            (rgb.y - rgb.z) / delta
        } else if rgb.y == max {
            2.0 + (rgb.z - rgb.x) / delta
        } else {
            4.0 + (rgb.x - rgb.y) / delta
        };

        let mut h_degrees = h_temp * 60.0;
        if h_degrees < 0.0 {
            h_degrees += 360.0;
        }
        h_degrees
    };

    Vec3::new(h, s, v)
}

/// Converts HSV to RGB color space.
///
/// Input (h, s, v) where:
/// - h: Hue in degrees [0, 360)
/// - s: Saturation [0, 1]
/// - v: Value [0, 1]
///
/// # C++ Reference
/// `colorspace.h`: `HSV_To_RGB`
pub fn hsv_to_rgb(hsv: Vec3) -> Vec3 {
    if hsv.y == 0.0 {
        // Monochrome
        return Vec3::new(hsv.z, hsv.z, hsv.z);
    }

    let mut h = hsv.x;
    if h == 360.0 {
        h = 0.0;
    }

    h /= 60.0;
    let i = h.floor() as i32;
    let f = h - i as f32;
    let p = hsv.z * (1.0 - hsv.y);
    let q = hsv.z * (1.0 - (hsv.y * f));
    let t = hsv.z * (1.0 - (hsv.y * (1.0 - f)));

    match i {
        0 => Vec3::new(hsv.z, t, p),
        1 => Vec3::new(q, hsv.z, p),
        2 => Vec3::new(p, hsv.z, t),
        3 => Vec3::new(p, q, hsv.z),
        4 => Vec3::new(t, p, hsv.z),
        _ => Vec3::new(hsv.z, p, q),
    }
}

/// Recolors an RGB value by shifting HSV components.
///
/// # Arguments
/// * `rgb` - Original RGB color (0.0-1.0)
/// * `hsv_shift` - HSV shift to apply (h in degrees, s and v in 0.0-1.0)
///
/// # C++ Reference
/// `colorspace.h`: `Recolor`
pub fn recolor(rgb: Vec3, hsv_shift: Vec3) -> Vec3 {
    let mut hsv = rgb_to_hsv(rgb);

    // If hue is undefined (monochrome), only shift value
    if hsv.x < 0.0 {
        hsv += Vec3::new(0.0, 0.0, hsv_shift.z);
    } else {
        hsv += hsv_shift;
    }

    // Angular modulo for hue
    if hsv.x < 0.0 {
        hsv.x += 360.0;
    }
    if hsv.x > 360.0 {
        hsv.x -= 360.0;
    }

    // Clamp saturation and value
    hsv.y = hsv.y.clamp(0.0, 1.0);
    hsv.z = hsv.z.clamp(0.0, 1.0);

    hsv_to_rgb(hsv)
}

#[cfg(test)]
mod tests {
    use super::*;

    const EPSILON: f32 = 1e-4;

    #[test]
    fn test_rgb_hsv_conversion() {
        let red = Vec3::new(1.0, 0.0, 0.0);
        let hsv = rgb_to_hsv(red);

        assert!((hsv.x - 0.0).abs() < EPSILON); // Hue = 0 (red)
        assert!((hsv.y - 1.0).abs() < EPSILON); // Saturation = 1
        assert!((hsv.z - 1.0).abs() < EPSILON); // Value = 1

        let rgb_back = hsv_to_rgb(hsv);
        assert!((rgb_back - red).length() < EPSILON);
    }

    #[test]
    fn test_rgb_hsv_gray() {
        let gray = Vec3::new(0.5, 0.5, 0.5);
        let hsv = rgb_to_hsv(gray);

        assert!(hsv.x < 0.0); // Hue undefined (monochrome)
        assert!((hsv.y - 0.0).abs() < EPSILON); // Saturation = 0
        assert!((hsv.z - 0.5).abs() < EPSILON); // Value = 0.5

        let rgb_back = hsv_to_rgb(hsv);
        assert!((rgb_back - gray).length() < EPSILON);
    }

    #[test]
    fn test_recolor() {
        let blue = Vec3::new(0.0, 0.0, 1.0);
        let shift = Vec3::new(120.0, 0.0, 0.0); // Shift hue by 120 degrees (blue 240° + 120° = 360°/red)

        let recolored = recolor(blue, shift);

        // Should be approximately red (blue hue 240° + 120° shift = 360°/0°)
        assert!(recolored.x > 0.9);
        assert!(recolored.y < 0.1);
        assert!(recolored.z < 0.1);
    }

}
