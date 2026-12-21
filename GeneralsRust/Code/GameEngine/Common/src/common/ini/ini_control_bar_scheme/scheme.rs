use super::*;

/// Control bar scheme structure for UI layout configuration
#[derive(Debug, Clone)]
pub struct ControlBarScheme {
    pub name: String,
    pub screen_width: u32,
    pub screen_height: u32,
    pub side_panel_width: u32,
    pub side_panel_height: u32,
    pub button_panel_width: u32,
    pub button_panel_height: u32,
    pub command_bar_width: u32,
    pub command_bar_height: u32,
    pub control_bar_x: i32,
    pub control_bar_y: i32,
    pub control_bar_width: u32,
    pub control_bar_height: u32,
    pub minimap_x: i32,
    pub minimap_y: i32,
    pub minimap_width: u32,
    pub minimap_height: u32,
    pub power_bar_x: i32,
    pub power_bar_y: i32,
    pub power_bar_width: u32,
    pub power_bar_height: u32,
    pub money_display_x: i32,
    pub money_display_y: i32,
    pub money_display_width: u32,
    pub money_display_height: u32,
    pub general_exp_bar_x: i32,
    pub general_exp_bar_y: i32,
    pub general_exp_bar_width: u32,
    pub general_exp_bar_height: u32,
    pub chat_panel_x: i32,
    pub chat_panel_y: i32,
    pub chat_panel_width: u32,
    pub chat_panel_height: u32,
    pub beacon_panel_x: i32,
    pub beacon_panel_y: i32,
    pub beacon_panel_width: u32,
    pub beacon_panel_height: u32,
    pub popup_message_x: i32,
    pub popup_message_y: i32,
    pub popup_message_width: u32,
    pub popup_message_height: u32,
    pub background_image: String,
    pub button_layout: String,
    pub font_name: String,
    pub font_size: u32,
    pub text_color_r: f32,
    pub text_color_g: f32,
    pub text_color_b: f32,
    pub text_color_a: f32,
    pub border_color_r: f32,
    pub border_color_g: f32,
    pub border_color_b: f32,
    pub border_color_a: f32,
    pub highlight_color_r: f32,
    pub highlight_color_g: f32,
    pub highlight_color_b: f32,
    pub highlight_color_a: f32,
    /// Image layers (6 layers total, 0-2 foreground, 3-5 background)
    pub scheme_images: Vec<SchemeImage>,
    /// Parsed `ImagePart` entries, preserved for parity and inspection.
    pub image_parts: Vec<ControlBarSchemeImagePart>,
    /// Parsed `AnimatingPart` entries, preserved for parity and inspection.
    pub animation_parts: Vec<ControlBarSchemeAnimationPart>,
    /// Parsed `VideoPart` entries, preserved for parity and inspection.
    pub video_parts: Vec<ControlBarSchemeVideoPart>,
    /// Screen creation resolution (matches C++ m_ScreenCreationRes)
    pub screen_creation_res: ICoord2D,
    /// Faction side this scheme targets (matches C++ `ControlBarScheme::m_side`,
    /// `ControlBarScheme.h:121`, parsed via `"Side"` at `ControlBarScheme.cpp:60`).
    pub side: String,
    pub build_up_clock_color: u32,
    pub command_bar_border_color: u32,
    pub button_border_build_color: Option<u32>,
    pub button_border_action_color: Option<u32>,
    pub button_border_upgrade_color: Option<u32>,
    pub button_border_system_color: Option<u32>,
    // --- C++ ControlBarScheme fixed-HUD button art (ControlBarScheme.cpp field
    // table, "…ButtonEnable/Hightlited/Pushed/Disabled" mapped-image names) ---
    pub options_button_enable: String,
    pub options_button_hightlited: String,
    pub options_button_pushed: String,
    pub options_button_disabled: String,
    pub idle_worker_button_enable: String,
    pub idle_worker_button_hightlited: String,
    pub idle_worker_button_pushed: String,
    pub idle_worker_button_disabled: String,
    pub buddy_button_enable: String,
    pub buddy_button_hightlited: String,
    pub buddy_button_pushed: String,
    pub buddy_button_disabled: String,
    pub beacon_button_enable: String,
    pub beacon_button_hightlited: String,
    pub beacon_button_pushed: String,
    pub beacon_button_disabled: String,
    pub general_button_enable: String,
    pub general_button_hightlited: String,
    pub general_button_pushed: String,
    pub general_button_disabled: String,
    pub u_attack_button_enable: String,
    pub u_attack_button_hightlited: String,
    pub u_attack_button_pushed: String,
    pub min_max_button_enable: String,
    pub min_max_button_hightlited: String,
    pub min_max_button_pushed: String,
    pub toggle_button_up_in: String,
    pub toggle_button_up_on: String,
    pub toggle_button_up_pushed: String,
    pub toggle_button_down_in: String,
    pub toggle_button_down_on: String,
    pub toggle_button_down_pushed: String,
    pub gen_bar_button_in: String,
    pub gen_bar_button_on: String,
    pub queue_button_image: String,
    pub right_hud_image: String,
    pub exp_bar_foreground_image: String,
    pub gen_arrow: String,
    pub command_marker_image: String,
    pub power_purchase_image: String,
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

impl Default for ControlBarScheme {
    fn default() -> Self {
        Self {
            name: String::new(),
            screen_width: 1024,
            screen_height: 768,
            side_panel_width: 256,
            side_panel_height: 768,
            button_panel_width: 200,
            button_panel_height: 150,
            command_bar_width: 768,
            command_bar_height: 200,
            control_bar_x: 0,
            control_bar_y: 568,
            control_bar_width: 1024,
            control_bar_height: 200,
            minimap_x: 10,
            minimap_y: 578,
            minimap_width: 160,
            minimap_height: 120,
            power_bar_x: 180,
            power_bar_y: 700,
            power_bar_width: 64,
            power_bar_height: 64,
            money_display_x: 250,
            money_display_y: 578,
            money_display_width: 100,
            money_display_height: 20,
            general_exp_bar_x: 360,
            general_exp_bar_y: 578,
            general_exp_bar_width: 100,
            general_exp_bar_height: 16,
            chat_panel_x: 10,
            chat_panel_y: 10,
            chat_panel_width: 400,
            chat_panel_height: 100,
            beacon_panel_x: 500,
            beacon_panel_y: 10,
            beacon_panel_width: 200,
            beacon_panel_height: 50,
            popup_message_x: 200,
            popup_message_y: 200,
            popup_message_width: 400,
            popup_message_height: 100,
            background_image: String::new(),
            button_layout: "Grid3x6".to_string(),
            font_name: "Arial".to_string(),
            font_size: 12,
            text_color_r: 1.0,
            text_color_g: 1.0,
            text_color_b: 1.0,
            text_color_a: 1.0,
            border_color_r: 0.5,
            border_color_g: 0.5,
            border_color_b: 0.5,
            border_color_a: 1.0,
            highlight_color_r: 1.0,
            highlight_color_g: 1.0,
            highlight_color_b: 0.0,
            highlight_color_a: 1.0,
            scheme_images: Vec::new(),
            image_parts: Vec::new(),
            animation_parts: Vec::new(),
            video_parts: Vec::new(),
            screen_creation_res: ICoord2D { x: 800, y: 600 },
            side: String::new(),
            build_up_clock_color: DEFAULT_BUILD_UP_CLOCK_COLOR,
            command_bar_border_color: 0,
            button_border_build_color: None,
            button_border_action_color: None,
            button_border_upgrade_color: None,
            button_border_system_color: None,
            options_button_enable: String::new(),
            options_button_hightlited: String::new(),
            options_button_pushed: String::new(),
            options_button_disabled: String::new(),
            idle_worker_button_enable: String::new(),
            idle_worker_button_hightlited: String::new(),
            idle_worker_button_pushed: String::new(),
            idle_worker_button_disabled: String::new(),
            buddy_button_enable: String::new(),
            buddy_button_hightlited: String::new(),
            buddy_button_pushed: String::new(),
            buddy_button_disabled: String::new(),
            beacon_button_enable: String::new(),
            beacon_button_hightlited: String::new(),
            beacon_button_pushed: String::new(),
            beacon_button_disabled: String::new(),
            general_button_enable: String::new(),
            general_button_hightlited: String::new(),
            general_button_pushed: String::new(),
            general_button_disabled: String::new(),
            u_attack_button_enable: String::new(),
            u_attack_button_hightlited: String::new(),
            u_attack_button_pushed: String::new(),
            min_max_button_enable: String::new(),
            min_max_button_hightlited: String::new(),
            min_max_button_pushed: String::new(),
            toggle_button_up_in: String::new(),
            toggle_button_up_on: String::new(),
            toggle_button_up_pushed: String::new(),
            toggle_button_down_in: String::new(),
            toggle_button_down_on: String::new(),
            toggle_button_down_pushed: String::new(),
            gen_bar_button_in: String::new(),
            gen_bar_button_on: String::new(),
            queue_button_image: String::new(),
            right_hud_image: String::new(),
            exp_bar_foreground_image: String::new(),
            gen_arrow: String::new(),
            command_marker_image: String::new(),
            power_purchase_image: String::new(),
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

impl ControlBarScheme {
    /// Create a new control bar scheme with the given name
    pub fn new(name: String) -> Self {
        Self {
            name: name.trim().to_lowercase(),
            ..Default::default()
        }
    }

    /// Get the name of this control bar scheme
    pub fn get_name(&self) -> &str {
        &self.name
    }

    /// Parse control bar scheme from INI
    pub fn parse_from_ini(ini: &mut INI, name: String) -> INIResult<Self> {
        let mut scheme = Self::new(name);
        scheme.parse_scheme_fields(ini)?;
        Ok(scheme)
    }

    /// Parse control bar scheme fields
    pub(super) fn parse_scheme_fields(&mut self, ini: &mut INI) -> INIResult<()> {
        loop {
            ini.read_line()?;
            if ini.is_end_of_file() {
                return Err(INIError::EndOfFile);
            }

            let line = ini.get_buffer().to_string();
            let mut parts = line.split_whitespace();
            let Some(key) = parts.next() else {
                continue;
            };

            if key.eq_ignore_ascii_case("End") {
                break;
            }

            if key.eq_ignore_ascii_case("ImagePart") {
                let mut image_part = Self::parse_image_part_block(ini)?;
                self.add_parsed_image(&mut image_part.image);
                self.image_parts.push(image_part);
                continue;
            }

            if key.eq_ignore_ascii_case("AnimatingPart") {
                let mut animation_part = Self::parse_animating_part_block(ini)?;
                self.add_parsed_image(&mut animation_part.image);
                self.animation_parts.push(animation_part);
                continue;
            }

            if key.eq_ignore_ascii_case("VideoPart") {
                let mut video_part = Self::parse_video_part_block(ini)?;
                if !video_part.image.image_name.is_empty() {
                    self.add_parsed_image(&mut video_part.image);
                }
                self.video_parts.push(video_part);
                continue;
            }

            let mut value_tokens: Vec<&str> = parts.collect();
            value_tokens.retain(|token| *token != "=");

            for field in Self::get_field_parse() {
                if field.token.eq_ignore_ascii_case(key) {
                    (field.parse)(ini, self, &value_tokens)?;
                    break;
                }
            }
        }

        Ok(())
    }

    /// Match C++ `ControlBarScheme::addImage`: invalid layers assert in debug
    /// builds and fall back to the foreground layer in release builds.
    fn add_parsed_image(&mut self, image: &mut SchemeImage) {
        if !(0..MAX_CONTROL_BAR_SCHEME_IMAGE_LAYERS as i32).contains(&image.layer) {
            crate::debug_assert_crash!(
                false,
                "ControlBarScheme {} has invalid image layer {} (expected 0..{})",
                self.name,
                image.layer,
                MAX_CONTROL_BAR_SCHEME_IMAGE_LAYERS - 1
            );
        }
        image.layer = cpp_add_image_layer(image.layer);
        self.scheme_images.push(image.clone());
    }

    fn parse_image_part_block(ini: &mut INI) -> INIResult<ControlBarSchemeImagePart> {
        let mut image_part = ControlBarSchemeImagePart::default();

        loop {
            ini.read_line()?;
            if ini.is_end_of_file() {
                return Err(INIError::EndOfFile);
            }

            let line = ini.get_buffer().to_string();
            let mut parts = line.split_whitespace();
            let Some(key) = parts.next() else {
                continue;
            };

            if key.eq_ignore_ascii_case("End") {
                break;
            }

            let mut value_tokens: Vec<&str> = parts.collect();
            value_tokens.retain(|token| *token != "=");
            if value_tokens.is_empty() {
                continue;
            }

            match key.to_ascii_lowercase().as_str() {
                "position" => {
                    let (x, y) = parse_icoord2d(&value_tokens)?;
                    image_part.image.position = ICoord2D { x, y };
                }
                "size" => {
                    let (x, y) = parse_icoord2d(&value_tokens)?;
                    image_part.image.size = ICoord2D { x, y };
                }
                "imagename" => {
                    image_part.image.image_name = value_tokens[0].to_string();
                }
                "layer" => {
                    image_part.image.layer = INI::parse_int(value_tokens[0])?;
                }
                _ => {}
            }
        }

        Ok(image_part)
    }

    fn parse_animating_part_block(ini: &mut INI) -> INIResult<ControlBarSchemeAnimationPart> {
        let mut animation_part = ControlBarSchemeAnimationPart::default();

        loop {
            ini.read_line()?;
            if ini.is_end_of_file() {
                return Err(INIError::EndOfFile);
            }

            let line = ini.get_buffer().to_string();
            let mut parts = line.split_whitespace();
            let Some(key) = parts.next() else {
                continue;
            };

            if key.eq_ignore_ascii_case("End") {
                break;
            }

            if key.eq_ignore_ascii_case("ImagePart") {
                animation_part.image = Self::parse_scheme_image_block(ini)?;
                continue;
            }

            let mut value_tokens: Vec<&str> = parts.collect();
            value_tokens.retain(|token| *token != "=");
            if value_tokens.is_empty() {
                continue;
            }

            match key.to_ascii_lowercase().as_str() {
                "name" => animation_part.name = value_tokens[0].to_string(),
                "animation" => animation_part.animation_name = value_tokens[0].to_string(),
                "duration" => {
                    animation_part.duration_ms = INI::parse_unsigned_int(value_tokens[0])?
                }
                "finalpos" => {
                    let (x, y) = parse_icoord2d(&value_tokens)?;
                    animation_part.final_pos = ICoord2D { x, y };
                }
                _ => {}
            }
        }

        Ok(animation_part)
    }

    fn parse_video_part_block(ini: &mut INI) -> INIResult<ControlBarSchemeVideoPart> {
        let mut video_part = ControlBarSchemeVideoPart::default();

        loop {
            ini.read_line()?;
            if ini.is_end_of_file() {
                return Err(INIError::EndOfFile);
            }

            let line = ini.get_buffer().to_string();
            let mut parts = line.split_whitespace();
            let Some(key) = parts.next() else {
                continue;
            };

            if key.eq_ignore_ascii_case("End") {
                break;
            }

            if key.eq_ignore_ascii_case("ImagePart") {
                let image = Self::parse_scheme_image_block(ini)?;
                video_part.image = image;
                continue;
            }

            let mut value_tokens: Vec<&str> = parts.collect();
            value_tokens.retain(|token| *token != "=");
            if value_tokens.is_empty() {
                continue;
            }

            let value = value_tokens.join(" ");
            if key.eq_ignore_ascii_case("Name") {
                video_part.name = value.clone();
            }
            video_part.properties.insert(key.to_string(), value);
        }

        Ok(video_part)
    }

    fn parse_scheme_image_block(ini: &mut INI) -> INIResult<SchemeImage> {
        let mut image = SchemeImage::default();

        loop {
            ini.read_line()?;
            if ini.is_end_of_file() {
                return Err(INIError::EndOfFile);
            }

            let line = ini.get_buffer().to_string();
            let mut parts = line.split_whitespace();
            let Some(key) = parts.next() else {
                continue;
            };

            if key.eq_ignore_ascii_case("End") {
                break;
            }

            let mut value_tokens: Vec<&str> = parts.collect();
            value_tokens.retain(|token| *token != "=");
            if value_tokens.is_empty() {
                continue;
            }

            match key.to_ascii_lowercase().as_str() {
                "position" => {
                    let (x, y) = parse_icoord2d(&value_tokens)?;
                    image.position = ICoord2D { x, y };
                }
                "size" => {
                    let (x, y) = parse_icoord2d(&value_tokens)?;
                    image.size = ICoord2D { x, y };
                }
                "imagename" => {
                    image.image_name = value_tokens[0].to_string();
                }
                "layer" => {
                    image.layer = INI::parse_int(value_tokens[0])?;
                }
                _ => {}
            }
        }

        Ok(image)
    }

    /// Get the field parsing table for control bar schemes
    pub fn get_field_parse() -> &'static [FieldParse<Self>] {
        CONTROL_BAR_SCHEME_FIELDS
    }

    /// Check if this scheme supports the given screen resolution
    pub fn supports_resolution(&self, width: u32, height: u32) -> bool {
        self.screen_width == width && self.screen_height == height
    }

    /// Get the aspect ratio of this scheme
    pub fn get_aspect_ratio(&self) -> f32 {
        self.screen_width as f32 / self.screen_height as f32
    }

    /// Check if coordinates are within the control bar area
    pub fn is_in_control_bar(&self, x: i32, y: i32) -> bool {
        x >= self.control_bar_x
            && x < (self.control_bar_x + self.control_bar_width as i32)
            && y >= self.control_bar_y
            && y < (self.control_bar_y + self.control_bar_height as i32)
    }

    /// Check if coordinates are within the minimap area
    pub fn is_in_minimap(&self, x: i32, y: i32) -> bool {
        x >= self.minimap_x
            && x < (self.minimap_x + self.minimap_width as i32)
            && y >= self.minimap_y
            && y < (self.minimap_y + self.minimap_height as i32)
    }

    /// Get text color as RGBA tuple
    pub fn get_text_color(&self) -> (f32, f32, f32, f32) {
        (
            self.text_color_r,
            self.text_color_g,
            self.text_color_b,
            self.text_color_a,
        )
    }

    /// Get border color as RGBA tuple
    pub fn get_border_color(&self) -> (f32, f32, f32, f32) {
        (
            self.border_color_r,
            self.border_color_g,
            self.border_color_b,
            self.border_color_a,
        )
    }

    /// Get highlight color as RGBA tuple
    pub fn get_highlight_color(&self) -> (f32, f32, f32, f32) {
        (
            self.highlight_color_r,
            self.highlight_color_g,
            self.highlight_color_b,
            self.highlight_color_a,
        )
    }

    /// Set text color from RGBA tuple
    pub fn set_text_color(&mut self, r: f32, g: f32, b: f32, a: f32) {
        self.text_color_r = r;
        self.text_color_g = g;
        self.text_color_b = b;
        self.text_color_a = a;
    }

    /// Set border color from RGBA tuple
    pub fn set_border_color(&mut self, r: f32, g: f32, b: f32, a: f32) {
        self.border_color_r = r;
        self.border_color_g = g;
        self.border_color_b = b;
        self.border_color_a = a;
    }

    /// Set highlight color from RGBA tuple
    pub fn set_highlight_color(&mut self, r: f32, g: f32, b: f32, a: f32) {
        self.highlight_color_r = r;
        self.highlight_color_g = g;
        self.highlight_color_b = b;
        self.highlight_color_a = a;
    }

    /// Validate the control bar scheme configuration
    pub fn validate(&self) -> INIResult<()> {
        // Check for reasonable screen dimensions
        if self.screen_width == 0 || self.screen_height == 0 {
            eprintln!(
                "ControlBarScheme {} has invalid screen dimensions",
                self.name
            );
            return Err(INIError::InvalidData);
        }

        // Check that UI elements fit within screen bounds
        if (self.control_bar_x + self.control_bar_width as i32) > self.screen_width as i32 {
            eprintln!(
                "ControlBarScheme {} control bar extends beyond screen width",
                self.name
            );
            return Err(INIError::InvalidData);
        }

        if (self.control_bar_y + self.control_bar_height as i32) > self.screen_height as i32 {
            eprintln!(
                "ControlBarScheme {} control bar extends beyond screen height",
                self.name
            );
            return Err(INIError::InvalidData);
        }

        // Validate color values (should be 0.0 to 1.0)
        let colors = [
            (self.text_color_r, "text_color_r"),
            (self.text_color_g, "text_color_g"),
            (self.text_color_b, "text_color_b"),
            (self.text_color_a, "text_color_a"),
            (self.border_color_r, "border_color_r"),
            (self.border_color_g, "border_color_g"),
            (self.border_color_b, "border_color_b"),
            (self.border_color_a, "border_color_a"),
            (self.highlight_color_r, "highlight_color_r"),
            (self.highlight_color_g, "highlight_color_g"),
            (self.highlight_color_b, "highlight_color_b"),
            (self.highlight_color_a, "highlight_color_a"),
        ];

        for (value, name) in colors.iter() {
            if *value < 0.0 || *value > 1.0 {
                eprintln!(
                    "ControlBarScheme {} has invalid color value for {}: {}",
                    self.name, name, value
                );
                return Err(INIError::InvalidData);
            }
        }

        Ok(())
    }
}
