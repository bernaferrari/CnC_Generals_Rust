//! Special power template value types shared between simulation and game logic.
//!
//! Port of `SpecialPower.h` / `SpecialPower.cpp` template data. Sound fields hold
//! authored event names as `String` so `generals-sim` stays independent of the
//! `GameLogic` audio wrapper.

use crate::special_power::SpecialPowerType;
use generals_game_domain::primitives::{LOGICFRAMES_PER_SECOND, SCIENCE_INVALID, ScienceType};
use serde::{Deserialize, Serialize};

/// Academy classification type for tracking player behavior.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AcademyClassificationType {
    Invalid,
    Tactical,
    Strategic,
    Superweapon,
    Defensive,
    Economic,
}

impl Default for AcademyClassificationType {
    fn default() -> Self {
        AcademyClassificationType::Invalid
    }
}

/// Special power template - defines a special power's properties.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpecialPowerTemplate {
    /// Unique name identifier
    name: String,

    /// Unique numeric identifier
    id: u32,

    /// Type enum for fast type checking
    power_type: SpecialPowerType,

    /// Reload time in frames after using special power
    reload_time: u32,

    /// Science required to execute this power
    required_science: ScienceType,

    /// Sound event name to play when initiated
    initiate_sound: String,

    /// Sound event name to play at target location
    initiate_at_location_sound: String,

    /// Academy classification for AI advice
    academy_classification: AcademyClassificationType,

    /// Detection time in frames for infiltration powers
    detection_time: u32,

    /// Lifetime of view object created
    view_object_duration: u32,

    /// Vision range of view object
    view_object_range: f32,

    /// Radius cursor size
    radius_cursor_radius: f32,

    /// Display countdown timer for all players
    public_timer: bool,

    /// Shared between all command centers
    shared_n_sync: bool,

    /// Can be fired from side panel
    shortcut_power: bool,
}

impl SpecialPowerTemplate {
    /// Create a new special power template.
    /// Default values match C++ SpecialPowerTemplate constructor (SpecialPower.cpp lines 189-211).
    pub fn new(name: String, id: u32) -> Self {
        Self {
            name,
            id,
            power_type: SpecialPowerType::Invalid,
            reload_time: 0,
            required_science: SCIENCE_INVALID,
            initiate_sound: String::new(),
            initiate_at_location_sound: String::new(),
            academy_classification: AcademyClassificationType::Invalid,
            // Default detection time matches C++ DEFAULT_DEFECTION_DETECTION_PROTECTION_TIME_LIMIT
            // which is LOGICFRAMES_PER_SECOND * 10
            detection_time: LOGICFRAMES_PER_SECOND * 10,
            view_object_duration: 0,
            view_object_range: 0.0,
            radius_cursor_radius: 0.0,
            public_timer: false,
            shared_n_sync: false,
            shortcut_power: false,
        }
    }

    // Getters
    pub fn get_name(&self) -> &str {
        &self.name
    }

    pub fn get_id(&self) -> u32 {
        self.id
    }

    pub fn get_special_power_type(&self) -> SpecialPowerType {
        self.power_type
    }

    pub fn get_reload_time(&self) -> u32 {
        self.reload_time
    }

    pub fn get_required_science(&self) -> ScienceType {
        self.required_science
    }

    pub fn get_initiate_sound(&self) -> &str {
        &self.initiate_sound
    }

    pub fn get_initiate_at_target_sound(&self) -> &str {
        &self.initiate_at_location_sound
    }

    pub fn has_public_timer(&self) -> bool {
        self.public_timer
    }

    pub fn is_shared_n_sync(&self) -> bool {
        self.shared_n_sync
    }

    pub fn get_detection_time(&self) -> u32 {
        self.detection_time
    }

    pub fn get_view_object_duration(&self) -> u32 {
        self.view_object_duration
    }

    pub fn get_view_object_range(&self) -> f32 {
        self.view_object_range
    }

    pub fn get_radius_cursor_radius(&self) -> f32 {
        self.radius_cursor_radius
    }

    pub fn is_shortcut_power(&self) -> bool {
        self.shortcut_power
    }

    pub fn get_academy_classification_type(&self) -> AcademyClassificationType {
        self.academy_classification
    }

    // Setters (builder pattern)
    pub fn with_power_type(mut self, power_type: SpecialPowerType) -> Self {
        self.power_type = power_type;
        self
    }

    pub fn with_reload_time(mut self, reload_time: u32) -> Self {
        self.reload_time = reload_time;
        self
    }

    pub fn with_required_science(mut self, science: ScienceType) -> Self {
        self.required_science = science;
        self
    }

    pub fn with_initiate_sound(mut self, sound: String) -> Self {
        self.initiate_sound = sound;
        self
    }

    pub fn with_initiate_at_location_sound(mut self, sound: String) -> Self {
        self.initiate_at_location_sound = sound;
        self
    }

    pub fn with_academy_classification(
        mut self,
        classification: AcademyClassificationType,
    ) -> Self {
        self.academy_classification = classification;
        self
    }

    pub fn with_detection_time(mut self, time: u32) -> Self {
        self.detection_time = time;
        self
    }

    pub fn with_view_object_duration(mut self, duration: u32) -> Self {
        self.view_object_duration = duration;
        self
    }

    pub fn with_view_object_range(mut self, range: f32) -> Self {
        self.view_object_range = range;
        self
    }

    pub fn with_radius_cursor_radius(mut self, radius: f32) -> Self {
        self.radius_cursor_radius = radius;
        self
    }

    pub fn with_public_timer(mut self, public_timer: bool) -> Self {
        self.public_timer = public_timer;
        self
    }

    pub fn with_shared_n_sync(mut self, shared: bool) -> Self {
        self.shared_n_sync = shared;
        self
    }

    pub fn with_shortcut_power(mut self, shortcut: bool) -> Self {
        self.shortcut_power = shortcut;
        self
    }
}
