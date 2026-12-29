// Component defaults used when constructing the owning type.

impl Default for HudLayout {
    fn default() -> Self {
        Self {
            screen_width: 1024,
            screen_height: 768,
            side_panel_width: 256,
            side_panel_height: 768,
            button_panel_width: 200,
            button_panel_height: 150,
            command_bar_width: 768,
            command_bar_height: 200,
            screen_creation_res: ICoord2D { x: 800, y: 600 },
        }
    }
}

impl HudRect {
    fn new(x: i32, y: i32, width: u32, height: u32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }
}
impl HudColor {
    fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }
}
impl Default for HudSkin {
    fn default() -> Self {
        Self {
            background_image: String::new(),
            button_layout: "Grid3x6".to_string(),
            font_name: "Arial".to_string(),
            font_size: 12,
            scheme_images: Vec::new(),
            image_parts: Vec::new(),
            animation_parts: Vec::new(),
            video_parts: Vec::new(),
            side: String::new(),
            build_up_clock_color: DEFAULT_BUILD_UP_CLOCK_COLOR,
            command_bar_border_color: 0,
            button_border_build_color: None,
            button_border_action_color: None,
            button_border_upgrade_color: None,
            button_border_system_color: None,
        }
    }
}

impl Default for HudAnchors {
    fn default() -> Self {
        Self {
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
