//! C++-style Color utilities.

/// Packed RGBA color value.
pub type Color = u32;

/// Pack RGBA into a color.
pub fn game_make_color(red: u8, green: u8, blue: u8, alpha: u8) -> Color {
    ((alpha as u32) << 24) | ((red as u32) << 16) | ((green as u32) << 8) | blue as u32
}

/// Unpack color into RGBA components.
pub fn game_get_color_components(color: Color) -> (u8, u8, u8, u8) {
    let alpha = ((color >> 24) & 0xFF) as u8;
    let red = ((color >> 16) & 0xFF) as u8;
    let green = ((color >> 8) & 0xFF) as u8;
    let blue = (color & 0xFF) as u8;
    (red, green, blue, alpha)
}

