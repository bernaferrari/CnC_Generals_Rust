#[derive(Debug, Clone)]
pub struct HudLayout {
    pub screen_width: u32,
    pub screen_height: u32,
    pub side_panel_width: u32,
    pub side_panel_height: u32,
    pub button_panel_width: u32,
    pub button_panel_height: u32,
    pub command_bar_width: u32,
    pub command_bar_height: u32,
    /// Screen creation resolution (matches C++ m_ScreenCreationRes)
    pub screen_creation_res: ICoord2D,
}

#[derive(Debug, Clone)]
pub struct HudRect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone)]
pub struct HudSkin {
    pub background_image: String,
    pub button_layout: String,
    pub font_name: String,
    pub font_size: u32,
    /// Image layers (6 layers total, 0-2 foreground, 3-5 background)
    pub scheme_images: Vec<SchemeImage>,
    /// Parsed `ImagePart` entries, preserved for parity and inspection.
    pub image_parts: Vec<ControlBarSchemeImagePart>,
    /// Parsed `AnimatingPart` entries, preserved for parity and inspection.
    pub animation_parts: Vec<ControlBarSchemeAnimationPart>,
    /// Parsed `VideoPart` entries, preserved for parity and inspection.
    pub video_parts: Vec<ControlBarSchemeVideoPart>,
    /// Faction side this scheme targets (matches C++ `ControlBarScheme::m_side`,
    /// `ControlBarScheme.h:121`, parsed via `"Side"` at `ControlBarScheme.cpp:60`).
    pub side: String,
    pub build_up_clock_color: u32,
    pub command_bar_border_color: u32,
    pub button_border_build_color: Option<u32>,
    pub button_border_action_color: Option<u32>,
    pub button_border_upgrade_color: Option<u32>,
    pub button_border_system_color: Option<u32>,
}

#[derive(Debug, Clone)]
pub struct HudColor {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

#[derive(Debug, Clone, Default)]
pub struct HudButtonArt {
    // --- C++ ControlBarScheme fixed-HUD button art (ControlBarScheme.cpp field
    // table, "…ButtonEnable/Hightlited/Pushed/Disabled" mapped-image names) ---
    pub normal: String,
    pub highlighted: String,
    pub pushed: String,
    pub disabled: String,
}

#[derive(Debug, Clone, Default)]
pub struct HudActionArt {
    pub normal: String,
    pub highlighted: String,
    pub pushed: String,
}

#[derive(Debug, Clone, Default)]
pub struct HudToggleArt {
    pub toggle_button_up_in: String,
    pub toggle_button_up_on: String,
    pub toggle_button_up_pushed: String,
    pub toggle_button_down_in: String,
    pub toggle_button_down_on: String,
    pub toggle_button_down_pushed: String,
    pub gen_bar_button_in: String,
    pub gen_bar_button_on: String,
}

#[derive(Debug, Clone, Default)]
pub struct HudIndicatorArt {
    pub queue_button_image: String,
    pub right_hud_image: String,
    pub exp_bar_foreground_image: String,
    pub gen_arrow: String,
    pub command_marker_image: String,
    pub power_purchase_image: String,
}

#[derive(Debug, Clone)]
pub struct HudAnchors {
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
