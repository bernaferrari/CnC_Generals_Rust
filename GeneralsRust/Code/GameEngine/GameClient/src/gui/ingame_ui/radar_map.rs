/// Borrowed receiving UI query services. The radar is the admitted immutable
/// presentation for this instance; absence explicitly means no radar surface.
pub struct InGameUiInputContext<'a> {
    pub manager: &'a crate::gui::ui_state::UiState,
    pub radar: Option<&'a game_engine::common::system::radar::RadarPresentation>,
    pub mouse_position: (i32, i32),
}

// C++ Radar::localPixelToRadar / screenPixelToWorld (Radar.cpp:692-788).
// Included by ingame_ui/mod.rs.

/// C++ `Radar::screenPixelToWorld`.
pub fn radar_screen_pixel_to_world(
    mx: i32,
    my: i32,
    input: &InGameUiInputContext<'_>,
) -> Option<Coord3D> {
    let radar = input.radar?;
    if !radar.is_radar_shown() {
        return None;
    }
    let key = game_engine::common::name_key_generator::NameKeyGenerator::name_to_key(
        "ControlBar.wnd:LeftHUD",
    );
    {
        let manager = input.manager;
        return None;
    }
}
