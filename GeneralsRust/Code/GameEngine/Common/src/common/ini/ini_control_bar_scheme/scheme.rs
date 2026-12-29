use super::*;

include!("scheme_parts.rs");

/// Control bar scheme structure for UI layout configuration
#[derive(Debug, Clone)]
pub struct ControlBarScheme {
    pub name: String,
    pub layout: HudLayout,
    pub control_bar: HudRect,
    pub minimap: HudRect,
    pub power_bar: HudRect,
    pub money_display: HudRect,
    pub general_exp_bar: HudRect,
    pub chat_panel: HudRect,
    pub beacon_panel: HudRect,
    pub popup_message: HudRect,
    pub skin: HudSkin,
    pub text_color: HudColor,
    pub border_color: HudColor,
    pub highlight_color: HudColor,
    pub options_button: HudButtonArt,
    pub idle_worker_button: HudButtonArt,
    pub buddy_button: HudButtonArt,
    pub beacon_button: HudButtonArt,
    pub general_button: HudButtonArt,
    pub u_attack_button: HudActionArt,
    pub min_max_button: HudActionArt,
    pub toggles: HudToggleArt,
    pub indicators: HudIndicatorArt,
    pub anchors: HudAnchors,
}

impl Default for ControlBarScheme {
    fn default() -> Self {
        Self {
            name: String::new(),
            layout: Default::default(),
            control_bar: HudRect::new(0, 568, 1024, 200),
            minimap: HudRect::new(10, 578, 160, 120),
            power_bar: HudRect::new(180, 700, 64, 64),
            money_display: HudRect::new(250, 578, 100, 20),
            general_exp_bar: HudRect::new(360, 578, 100, 16),
            chat_panel: HudRect::new(10, 10, 400, 100),
            beacon_panel: HudRect::new(500, 10, 200, 50),
            popup_message: HudRect::new(200, 200, 400, 100),
            skin: Default::default(),
            text_color: HudColor::new(1.0, 1.0, 1.0, 1.0),
            border_color: HudColor::new(0.5, 0.5, 0.5, 1.0),
            highlight_color: HudColor::new(1.0, 1.0, 0.0, 1.0),
            options_button: Default::default(),
            idle_worker_button: Default::default(),
            buddy_button: Default::default(),
            beacon_button: Default::default(),
            general_button: Default::default(),
            u_attack_button: Default::default(),
            min_max_button: Default::default(),
            toggles: Default::default(),
            indicators: Default::default(),
            anchors: Default::default(),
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
                self.skin.image_parts.push(image_part);
                continue;
            }

            if key.eq_ignore_ascii_case("AnimatingPart") {
                let mut animation_part = Self::parse_animating_part_block(ini)?;
                self.add_parsed_image(&mut animation_part.image);
                self.skin.animation_parts.push(animation_part);
                continue;
            }

            if key.eq_ignore_ascii_case("VideoPart") {
                let mut video_part = Self::parse_video_part_block(ini)?;
                if !video_part.image.image_name.is_empty() {
                    self.add_parsed_image(&mut video_part.image);
                }
                self.skin.video_parts.push(video_part);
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
        self.skin.scheme_images.push(image.clone());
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

    /// Get text color as RGBA tuple
    pub fn get_text_color(&self) -> (f32, f32, f32, f32) {
        (
            self.text_color.r,
            self.text_color.g,
            self.text_color.b,
            self.text_color.a,
        )
    }

    /// Set text color from RGBA tuple
    pub fn set_text_color(&mut self, r: f32, g: f32, b: f32, a: f32) {
        self.text_color.r = r;
        self.text_color.g = g;
        self.text_color.b = b;
        self.text_color.a = a;
    }

    /// Set border color from RGBA tuple
    pub fn set_border_color(&mut self, r: f32, g: f32, b: f32, a: f32) {
        self.border_color.r = r;
        self.border_color.g = g;
        self.border_color.b = b;
        self.border_color.a = a;
    }

    /// Set highlight color from RGBA tuple
    pub fn set_highlight_color(&mut self, r: f32, g: f32, b: f32, a: f32) {
        self.highlight_color.r = r;
        self.highlight_color.g = g;
        self.highlight_color.b = b;
        self.highlight_color.a = a;
    }

    /// Validate the control bar scheme configuration
    pub fn validate(&self) -> INIResult<()> {
        // Check for reasonable screen dimensions
        if self.layout.screen_width == 0 || self.layout.screen_height == 0 {
            eprintln!(
                "ControlBarScheme {} has invalid screen dimensions",
                self.name
            );
            return Err(INIError::InvalidData);
        }

        // Check that UI elements fit within screen bounds
        if (self.control_bar.x + self.control_bar.width as i32) > self.layout.screen_width as i32 {
            eprintln!(
                "ControlBarScheme {} control bar extends beyond screen width",
                self.name
            );
            return Err(INIError::InvalidData);
        }

        if (self.control_bar.y + self.control_bar.height as i32) > self.layout.screen_height as i32 {
            eprintln!(
                "ControlBarScheme {} control bar extends beyond screen height",
                self.name
            );
            return Err(INIError::InvalidData);
        }

        // Validate color values (should be 0.0 to 1.0)
        let colors = [
            (self.text_color.r, "text_color_r"),
            (self.text_color.g, "text_color_g"),
            (self.text_color.b, "text_color_b"),
            (self.text_color.a, "text_color_a"),
            (self.border_color.r, "border_color_r"),
            (self.border_color.g, "border_color_g"),
            (self.border_color.b, "border_color_b"),
            (self.border_color.a, "border_color_a"),
            (self.highlight_color.r, "highlight_color_r"),
            (self.highlight_color.g, "highlight_color_g"),
            (self.highlight_color.b, "highlight_color_b"),
            (self.highlight_color.a, "highlight_color_a"),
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

include!("scheme_defaults.rs");
