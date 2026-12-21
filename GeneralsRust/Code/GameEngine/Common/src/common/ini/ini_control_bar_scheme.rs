//! INI Control Bar Scheme parsing module
//! Created: Apr 2002
//! Filename: INIControlBarScheme.cpp
//! Author: Chris Huybregts
//! Purpose: Parse a control Bar Scheme

use super::ini::INILoadType;
use super::ini::{FieldParse, INI, INIError, INIResult};
use super::ini_mapped_image::ICoord2D;
use log::warn;
use std::collections::HashMap;
use std::sync::OnceLock;

/// Maximum control bar scheme image layers (matches C++ MAX_CONTROL_BAR_SCHEME_IMAGE_LAYERS)
const MAX_CONTROL_BAR_SCHEME_IMAGE_LAYERS: usize = 6;
/// Foreground image layer boundary (layers 0-2 are foreground, 3-5 are background)
const CONTROL_BAR_SCHEME_FOREGROUND_IMAGE_LAYERS: usize = 3;

/// Default from ControlBarScheme.cpp and ControlBar.cpp.
pub const DEFAULT_BUILD_UP_CLOCK_COLOR: u32 = 0x6400_0000;

mod field_parse;
mod parts;
mod scheme;

use field_parse::{CONTROL_BAR_SCHEME_FIELDS, cpp_add_image_layer, parse_icoord2d};
pub use parts::*;
pub use scheme::ControlBarScheme;

/// Draw function callback type: (image_name, start_x, start_y, end_x, end_y) -> ()
pub type SchemeDrawFunc = fn(&str, i32, i32, i32, i32);

/// Global draw function for scheme images (set once from the rendering layer)
static SCHEME_DRAW_FUNC: OnceLock<SchemeDrawFunc> = OnceLock::new();

/// Set the global draw callback for scheme image rendering.
/// Must be called once before any scheme drawing occurs.
pub fn set_scheme_draw_func(func: SchemeDrawFunc) {
    let _ = SCHEME_DRAW_FUNC.set(func);
}

/// Control bar scheme manager for handling collections of control bar schemes
#[derive(Debug, Clone)]
pub struct ControlBarSchemeManager {
    schemes: HashMap<String, ControlBarScheme>,
    scheme_order: Vec<String>,
    active_scheme: Option<String>,
    background_marker_pos: ICoord2D,
    foreground_marker_pos: ICoord2D,
    /// C++ ControlBar.cpp:1222-1225 captures both marker bases at init,
    /// before any stage moves the ControlBar parent.
    marker_base_captured: bool,
    multiplier_x: f32,
    multiplier_y: f32,
}

impl ControlBarSchemeManager {
    /// Create a new control bar scheme manager
    pub fn new() -> Self {
        Self {
            schemes: HashMap::new(),
            scheme_order: Vec::new(),
            active_scheme: None,
            background_marker_pos: ICoord2D { x: 0, y: 0 },
            marker_base_captured: false,
            foreground_marker_pos: ICoord2D { x: 0, y: 0 },
            multiplier_x: 1.0,
            multiplier_y: 1.0,
        }
    }

    /// Get the background marker base position
    pub fn get_background_marker_pos(&self) -> ICoord2D {
        self.background_marker_pos
    }

    /// Get the foreground marker base position
    pub fn get_foreground_marker_pos(&self) -> ICoord2D {
        self.foreground_marker_pos
    }

    /// True once the init-time marker base position has been captured.
    pub fn marker_base_captured(&self) -> bool {
        self.marker_base_captured
    }

    /// Capture both C++ marker bases from BackgroundMarker before the bar
    /// moves. Repeated stage changes must preserve the first base.
    pub fn capture_marker_base_once(&mut self, x: i32, y: i32) {
        if self.marker_base_captured {
            return;
        }
        self.background_marker_pos = ICoord2D { x, y };
        self.foreground_marker_pos = ICoord2D { x, y };
        self.marker_base_captured = true;
    }

    /// Draw the background layers at the given offset
    /// Layers 3-5 are background (matches C++ ControlBarScheme::drawBackground)
    pub fn draw_background(&self, offset: ICoord2D) {
        let Some(scheme) = self.get_active_scheme() else {
            return;
        };
        let Some(draw) = SCHEME_DRAW_FUNC.get() else {
            return;
        };
        // Background layers: iterate layers 5 down to 3 (matches C++ loop)
        for layer_idx in (CONTROL_BAR_SCHEME_FOREGROUND_IMAGE_LAYERS as i32
            ..MAX_CONTROL_BAR_SCHEME_IMAGE_LAYERS as i32)
            .rev()
        {
            for image in &scheme.scheme_images {
                if image.layer != layer_idx {
                    continue;
                }
                if image.image_name.is_empty() {
                    continue;
                }
                let sx = (image.position.x as f32 * self.multiplier_x) as i32 + offset.x;
                let sy = (image.position.y as f32 * self.multiplier_y) as i32 + offset.y;
                let ex = ((image.position.x + image.size.x) as f32 * self.multiplier_x) as i32
                    + offset.x;
                let ey = ((image.position.y + image.size.y) as f32 * self.multiplier_y) as i32
                    + offset.y;
                (draw)(&image.image_name, sx, sy, ex, ey);
            }
        }
    }
    pub fn draw_background_with(
        &self,
        offset: ICoord2D,
        draw: &mut dyn FnMut(&str, i32, i32, i32, i32),
    ) {
        let Some(scheme) = self.get_active_scheme() else {
            return;
        };
        // Background layers: iterate layers 5 down to 3 (matches C++ loop)
        for layer_idx in (CONTROL_BAR_SCHEME_FOREGROUND_IMAGE_LAYERS as i32
            ..MAX_CONTROL_BAR_SCHEME_IMAGE_LAYERS as i32)
            .rev()
        {
            for image in &scheme.scheme_images {
                if image.layer != layer_idx {
                    continue;
                }
                if image.image_name.is_empty() {
                    continue;
                }
                let sx = (image.position.x as f32 * self.multiplier_x) as i32 + offset.x;
                let sy = (image.position.y as f32 * self.multiplier_y) as i32 + offset.y;
                let ex = ((image.position.x + image.size.x) as f32 * self.multiplier_x) as i32
                    + offset.x;
                let ey = ((image.position.y + image.size.y) as f32 * self.multiplier_y) as i32
                    + offset.y;
                (draw)(&image.image_name, sx, sy, ex, ey);
            }
        }
    }

    /// Draw the foreground layers at the given offset
    /// Layers 0-2 are foreground (matches C++ ControlBarScheme::drawForeground)
    pub fn draw_foreground(&self, offset: ICoord2D) {
        let Some(scheme) = self.get_active_scheme() else {
            return;
        };
        let Some(draw) = SCHEME_DRAW_FUNC.get() else {
            return;
        };
        // Foreground layers: iterate layers 2 down to 0 (matches C++ loop)
        for layer_idx in (0..CONTROL_BAR_SCHEME_FOREGROUND_IMAGE_LAYERS as i32).rev() {
            for image in &scheme.scheme_images {
                if image.layer != layer_idx {
                    continue;
                }
                if image.image_name.is_empty() {
                    continue;
                }
                let sx = (image.position.x as f32 * self.multiplier_x) as i32 + offset.x;
                let sy = (image.position.y as f32 * self.multiplier_y) as i32 + offset.y;
                let ex = ((image.position.x + image.size.x) as f32 * self.multiplier_x) as i32
                    + offset.x;
                let ey = ((image.position.y + image.size.y) as f32 * self.multiplier_y) as i32
                    + offset.y;
                (draw)(&image.image_name, sx, sy, ex, ey);
            }
        }
    }
    pub fn draw_foreground_with(
        &self,
        offset: ICoord2D,
        draw: &mut dyn FnMut(&str, i32, i32, i32, i32),
    ) {
        let Some(scheme) = self.get_active_scheme() else {
            return;
        };
        // Foreground layers: iterate layers 2 down to 0 (matches C++ loop)
        for layer_idx in (0..CONTROL_BAR_SCHEME_FOREGROUND_IMAGE_LAYERS as i32).rev() {
            for image in &scheme.scheme_images {
                if image.layer != layer_idx {
                    continue;
                }
                if image.image_name.is_empty() {
                    continue;
                }
                let sx = (image.position.x as f32 * self.multiplier_x) as i32 + offset.x;
                let sy = (image.position.y as f32 * self.multiplier_y) as i32 + offset.y;
                let ex = ((image.position.x + image.size.x) as f32 * self.multiplier_x) as i32
                    + offset.x;
                let ey = ((image.position.y + image.size.y) as f32 * self.multiplier_y) as i32
                    + offset.y;
                (draw)(&image.image_name, sx, sy, ex, ey);
            }
        }
    }

    /// Add a scheme image to the active scheme
    pub fn add_scheme_image(&mut self, image: SchemeImage) {
        if let Some(scheme) = self.get_active_scheme_mut() {
            scheme.scheme_images.push(image);
        }
    }

    /// A new display size invalidates the marker base captured in display
    /// coordinates. Stage changes alone must never reset this anchor.
    pub fn resize_display(&mut self, width: i32, height: i32) {
        self.marker_base_captured = false;
        if let Some(scheme) = self.get_active_scheme() {
            let res = scheme.screen_creation_res;
            if res.x > 0 && res.y > 0 {
                self.set_multiplier(width as f32 / res.x as f32, height as f32 / res.y as f32);
            }
        }
    }

    /// Set the position/size multiplier (screen_size / creation_res)
    pub fn set_multiplier(&mut self, x: f32, y: f32) {
        self.multiplier_x = x;
        self.multiplier_y = y;
    }

    /// Get the current multiplier
    pub fn get_multiplier(&self) -> (f32, f32) {
        (self.multiplier_x, self.multiplier_y)
    }

    /// Find a control bar scheme by name
    pub fn find_scheme(&self, name: &str) -> Option<&ControlBarScheme> {
        self.schemes.get(&name.trim().to_lowercase())
    }

    /// Find a mutable control bar scheme by name
    pub fn find_scheme_mut(&mut self, name: &str) -> Option<&mut ControlBarScheme> {
        self.schemes.get_mut(&name.trim().to_lowercase())
    }

    /// Create a new control bar scheme (or return existing cleared one)
    pub fn new_control_bar_scheme(&mut self, name: String) -> &mut ControlBarScheme {
        let normalized_name = name.trim().to_lowercase();
        let scheme = ControlBarScheme::new(normalized_name.clone());
        match self.schemes.entry(normalized_name) {
            std::collections::hash_map::Entry::Occupied(mut entry) => {
                entry.insert(scheme);
                entry.into_mut()
            }
            std::collections::hash_map::Entry::Vacant(entry) => {
                self.scheme_order.push(entry.key().clone());
                entry.insert(scheme)
            }
        }
    }

    /// Remove a control bar scheme
    pub fn remove_scheme(&mut self, name: &str) -> Option<ControlBarScheme> {
        let normalized_name = name.trim().to_lowercase();
        // If removing the active scheme, clear the active reference
        if let Some(ref active_name) = self.active_scheme {
            if active_name == &normalized_name {
                self.active_scheme = None;
            }
        }
        let removed = self.schemes.remove(&normalized_name);
        if removed.is_some() {
            self.scheme_order
                .retain(|scheme_name| scheme_name != &normalized_name);
        }
        removed
    }

    /// Set the active control bar scheme
    pub fn set_active_scheme(&mut self, name: String) -> Result<(), &'static str> {
        let normalized_name = name.trim().to_lowercase();
        if self.schemes.contains_key(&normalized_name) {
            self.active_scheme = Some(normalized_name);
            Ok(())
        } else {
            self.active_scheme = None;
            Err("Scheme not found")
        }
    }

    /// Match C++ `ControlBarSchemeManager::setControlBarSchemeByPlayerTemplate`
    /// (`ControlBarScheme.cpp:1078-1137`):
    /// - Appends `"Small"` to the trimmed side when `use_small` is true.
    /// - Keeps the active scheme unchanged when its `side` matches the
    ///   effective side case-sensitively (`m_side.compare(side) == 0`, lines
    ///   1085-1091, checked before the empty-to-`"Observer"` fallback).
    /// - Empty side (when `use_small` is false) falls back to `"Observer"`.
    /// - Selects the scheme whose `side` matches case-insensitively with the
    ///   highest `screen_creation_res.x` (first in `scheme_order` on ties).
    /// - Falls back to `find_scheme("Default")` (`ControlBarScheme.cpp:1131`)
    ///   before failing closed with `active_scheme = None` and
    ///   `Err("No scheme for side")`.
    ///
    /// Display-size multiplier updates remain the caller's responsibility
    /// because this manager does not own `TheDisplay`.
    pub fn set_active_scheme_for_side_with_size(
        &mut self,
        side: &str,
        use_small: bool,
    ) -> Result<(), &'static str> {
        let trimmed = side.trim();
        let mut effective_side = trimmed.to_string();
        if use_small {
            effective_side.push_str("Small");
        }
        if self
            .get_active_scheme()
            .is_some_and(|scheme| scheme.side == effective_side)
        {
            return Ok(());
        }
        if effective_side.is_empty() {
            effective_side = "Observer".to_string();
        }
        if let Some(name) = self.find_best_scheme_name_for_side(&effective_side) {
            return self.set_active_scheme(name);
        }
        self.activate_default_or_err()
    }

    /// Match C++ `ControlBarSchemeManager::setControlBarSchemeByPlayer`
    /// (`ControlBarScheme.cpp:1152-1204`) and `setControlBarSchemeByPlayerTemplate`
    /// (`ControlBarScheme.cpp:1082-1137`):
    /// - Empty/whitespace side falls back to `"Observer"`.
    /// - Prefer schemes whose `side` matches case-insensitively, picking the
    ///   highest `screen_creation_res.x` (first in `scheme_order` on ties).
    /// - When no scheme matches by `side`, fall back to legacy `<side>8x6` and
    ///   then first prefix match in `scheme_order`, considering only schemes
    ///   whose `side` is empty.
    /// - When still unmatched, fall back to `find_scheme("Default")`
    ///   (`ControlBarScheme.cpp:1199`).
    /// Fails closed with no active scheme when nothing matches.
    pub fn set_active_scheme_for_side(&mut self, side: &str) -> Result<(), &'static str> {
        let trimmed = side.trim();
        let effective_side = if trimmed.is_empty() {
            "Observer"
        } else {
            trimmed
        };

        if let Some(name) = self.find_best_scheme_name_for_side(effective_side) {
            return self.set_active_scheme(name);
        }

        let side_lower = effective_side.to_lowercase();
        let preferred = format!("{side_lower}8x6");
        if self
            .schemes
            .get(&preferred)
            .is_some_and(|scheme| scheme.side.is_empty())
        {
            return self.set_active_scheme(preferred);
        }
        let candidate = self
            .scheme_order
            .iter()
            .find(|name| {
                name.starts_with(&side_lower)
                    && self
                        .schemes
                        .get(*name)
                        .is_some_and(|scheme| scheme.side.is_empty())
            })
            .cloned();
        match candidate {
            Some(name) => self.set_active_scheme(name),
            None => self.activate_default_or_err(),
        }
    }

    fn find_best_scheme_name_for_side(&self, effective_side: &str) -> Option<String> {
        let mut best: Option<(&str, i32)> = None;
        for name in &self.scheme_order {
            let Some(scheme) = self.schemes.get(name) else {
                continue;
            };
            if scheme.side.eq_ignore_ascii_case(effective_side) {
                let is_better = match best {
                    None => true,
                    Some((_, best_x)) => best_x < scheme.screen_creation_res.x,
                };
                if is_better {
                    best = Some((name.as_str(), scheme.screen_creation_res.x));
                }
            }
        }
        best.map(|(name, _)| name.to_owned())
    }

    fn activate_default_or_err(&mut self) -> Result<(), &'static str> {
        if self.schemes.contains_key("default") {
            self.set_active_scheme("Default".to_string())
        } else {
            self.active_scheme = None;
            Err("No scheme for side")
        }
    }

    /// Get the active control bar scheme
    pub fn get_active_scheme(&self) -> Option<&ControlBarScheme> {
        self.active_scheme
            .as_ref()
            .and_then(|name| self.schemes.get(name))
    }

    /// Get the active control bar scheme (mutable)
    pub fn get_active_scheme_mut(&mut self) -> Option<&mut ControlBarScheme> {
        let active_name = self.active_scheme.clone()?;
        self.schemes.get_mut(&active_name)
    }

    /// Get all scheme names
    pub fn get_scheme_names(&self) -> Vec<&String> {
        self.scheme_order.iter().collect()
    }

    /// Get the number of schemes
    pub fn count(&self) -> usize {
        self.schemes.len()
    }

    /// Clear all schemes
    pub fn clear(&mut self) {
        self.schemes.clear();
        self.scheme_order.clear();
        self.active_scheme = None;
        self.background_marker_pos = ICoord2D { x: 0, y: 0 };
        self.foreground_marker_pos = ICoord2D { x: 0, y: 0 };
        self.marker_base_captured = false;
    }

    /// Find the best scheme for a given resolution
    pub fn find_scheme_for_resolution(&self, width: u32, height: u32) -> Option<&ControlBarScheme> {
        // First try to find exact match
        for scheme in self
            .scheme_order
            .iter()
            .filter_map(|name| self.schemes.get(name))
        {
            if scheme.supports_resolution(width, height) {
                return Some(scheme);
            }
        }

        // If no exact match, find closest aspect ratio
        let target_aspect = width as f32 / height as f32;
        let mut best_scheme = None;
        let mut best_diff = f32::INFINITY;

        for scheme in self
            .scheme_order
            .iter()
            .filter_map(|name| self.schemes.get(name))
        {
            let scheme_aspect = scheme.get_aspect_ratio();
            let diff = (scheme_aspect - target_aspect).abs();
            if diff < best_diff {
                best_diff = diff;
                best_scheme = Some(scheme);
            }
        }

        best_scheme
    }

    /// Get the field parsing table for control bar scheme manager
    pub fn get_field_parse() -> &'static [FieldParse<ControlBarScheme>] {
        CONTROL_BAR_SCHEME_FIELDS
    }
}

impl Default for ControlBarSchemeManager {
    fn default() -> Self {
        Self::new()
    }
}

/// Ensure the control bar scheme manager exists and return a handle to it
pub fn ensure_control_bar_scheme_manager() -> crate::common::owned_lock::ProjectedRwLock<
    crate::common::ini_stores::UiIniDefs,
    ControlBarSchemeManager,
> {
    crate::common::common_services::common_services()
        .ini
        .control_bar_scheme_handle()
}

/// Initialize (or reinitialize) the global control bar scheme manager
pub fn initialize_control_bar_scheme_manager() {
    let manager = ensure_control_bar_scheme_manager();
    manager.write().clear();
    load_control_bar_scheme_files();
}

fn load_control_bar_scheme_files() {
    let mut ini = INI::new();
    for path in [
        "Data/INI/Default/ControlBarScheme.ini",
        "Data/INI/ControlBarScheme.ini",
    ] {
        if let Err(err) = ini.load(path, INILoadType::Overwrite) {
            warn!("Failed to load control bar scheme INI '{}': {}", path, err);
        }
    }
}

/// Get the control bar scheme manager if it has been initialized
pub fn get_control_bar_scheme_manager() -> Option<
    crate::common::owned_lock::ProjectedRwLock<
        crate::common::ini_stores::UiIniDefs,
        ControlBarSchemeManager,
    >,
> {
    Some(
        crate::common::common_services::common_services()
            .ini
            .control_bar_scheme_handle(),
    )
}

/// Parse control bar scheme definition from INI file
/// This is the main entry point called by the INI parser
pub fn parse_control_bar_scheme_definition(ini: &mut INI) -> INIResult<()> {
    // Read the scheme name
    let name = match ini.get_next_value_token().or_else(|| ini.get_first_token()) {
        Some(token) => token,
        None => return Err(INIError::InvalidData),
    };
    if name.trim().is_empty() {
        return Err(INIError::InvalidData);
    }

    let manager_handle = ensure_control_bar_scheme_manager();
    let mut manager = manager_handle.write();

    // Create new control bar scheme (or clear existing one)
    let scheme = manager.new_control_bar_scheme(name);

    // Parse the scheme fields using the field parsing table
    scheme.parse_scheme_fields(ini)?;

    // Validate the scheme
    scheme.validate()?;

    Ok(())
}

#[cfg(test)]
mod tests;
