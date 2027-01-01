//! Colors shared by every GPUI screen.
use super::*;

/// A page has no system fonts. This one is the interface's own.
#[cfg(target_arch = "wasm32")]
fn add_page_font(app: &mut App) {
    const DEFAULT: &[u8] = include_bytes!("../../web/fonts/IBMPlexSans.ttf");
    if let Err(error) = app.text_system().add_fonts(vec![DEFAULT.into()]) {
        log::error!("Could not load the interface font: {error:#}");
    }
}

pub(crate) fn configure_menu_theme(app: &mut App) {
    KitTheme::change(ThemeMode::Dark, None, app);
    KitTheme::update(app, |theme| {
        theme.background = rgb(0x09111d).into();
        theme.border = rgb(0x3f5b85).into();
        theme.foreground = rgb(0xedf2fa).into();
        theme.popover = rgb(0x0b1628).into();
        theme.popover_foreground = theme.foreground;
        theme.primary = rgb(0x7acef5).into();
        theme.primary_foreground = rgb(0x071421).into();
        theme.secondary = rgb(0x283b56).into();
        theme.accent = rgb(0x21456e).into();
        theme.accent_foreground = theme.foreground;
        theme.muted_foreground = rgb(0xb0c2d7).into();
        theme.input = rgb(0x3f5b85).into();
        theme.ring = rgb(0x7acef5).into();
        theme.selection = rgb(0x3b659e).into();
        theme.radius = px(4.);
    });
    #[cfg(target_arch = "wasm32")]
    add_page_font(app);
}
