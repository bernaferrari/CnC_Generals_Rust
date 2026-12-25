//! Game type definitions
//!
//! This module provides enumerations and constants for various game types
//! such as time of day and weather conditions.

/// Time of day enumeration
///
/// Represents different times of day that can affect gameplay, lighting, etc.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TimeOfDay {
    Invalid = 0,
    Morning = 1,
    Afternoon = 2,
    Evening = 3,
    Night = 4,
}

impl TimeOfDay {
    /// Get all time of day variants as a slice
    pub const ALL: &'static [TimeOfDay] = &[
        TimeOfDay::Invalid,
        TimeOfDay::Morning,
        TimeOfDay::Afternoon,
        TimeOfDay::Evening,
        TimeOfDay::Night,
    ];

    /// Get the string name of this time of day
    pub fn name(&self) -> &'static str {
        match self {
            TimeOfDay::Invalid => "NONE",
            TimeOfDay::Morning => "MORNING",
            TimeOfDay::Afternoon => "AFTERNOON",
            TimeOfDay::Evening => "EVENING",
            TimeOfDay::Night => "NIGHT",
        }
    }

    /// Parse a time of day from a string name
    pub fn from_name(name: &str) -> Option<TimeOfDay> {
        match name.to_uppercase().as_str() {
            "NONE" => Some(TimeOfDay::Invalid),
            "MORNING" => Some(TimeOfDay::Morning),
            "AFTERNOON" => Some(TimeOfDay::Afternoon),
            "EVENING" => Some(TimeOfDay::Evening),
            "NIGHT" => Some(TimeOfDay::Night),
            _ => None,
        }
    }

    /// Get the numeric value of this time of day (for serialization/compatibility)
    pub fn value(&self) -> u32 {
        match self {
            TimeOfDay::Invalid => 0,
            TimeOfDay::Morning => 1,
            TimeOfDay::Afternoon => 2,
            TimeOfDay::Evening => 3,
            TimeOfDay::Night => 4,
        }
    }

    /// Create from numeric value
    pub fn from_value(value: u32) -> Option<TimeOfDay> {
        match value {
            0 => Some(TimeOfDay::Invalid),
            1 => Some(TimeOfDay::Morning),
            2 => Some(TimeOfDay::Afternoon),
            3 => Some(TimeOfDay::Evening),
            4 => Some(TimeOfDay::Night),
            _ => None,
        }
    }
}

impl Default for TimeOfDay {
    fn default() -> Self {
        TimeOfDay::Afternoon
    }
}

/// Weather condition enumeration
///
/// Represents different weather conditions that can affect gameplay, visuals, etc.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Weather {
    Normal,
    Snowy,
}

impl Weather {
    /// Get all weather variants as a slice
    pub const ALL: &'static [Weather] = &[Weather::Normal, Weather::Snowy];

    /// Get the string name of this weather condition
    pub fn name(&self) -> &'static str {
        match self {
            Weather::Normal => "NORMAL",
            Weather::Snowy => "SNOWY",
        }
    }

    /// Parse a weather condition from a string name
    pub fn from_name(name: &str) -> Option<Weather> {
        match name.to_uppercase().as_str() {
            "NORMAL" => Some(Weather::Normal),
            "SNOWY" => Some(Weather::Snowy),
            _ => None,
        }
    }

    /// Get the numeric value of this weather condition (for serialization/compatibility)
    pub fn value(&self) -> u32 {
        match self {
            Weather::Normal => 0,
            Weather::Snowy => 1,
        }
    }

    /// Create from numeric value
    pub fn from_value(value: u32) -> Option<Weather> {
        match value {
            0 => Some(Weather::Normal),
            1 => Some(Weather::Snowy),
            _ => None,
        }
    }
}

impl Default for Weather {
    fn default() -> Self {
        Weather::Normal
    }
}

/// Time of day names array (compatible with C++ code)
///
/// This matches the TimeOfDayNames array in the original C++ code.
pub const TIME_OF_DAY_NAMES: [&str; 6] = [
    "NONE",
    "MORNING",
    "AFTERNOON",
    "EVENING",
    "NIGHT",
    "", // NULL terminator equivalent
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_time_of_day_names() {
        assert_eq!(TimeOfDay::Invalid.name(), "NONE");
        assert_eq!(TimeOfDay::Morning.name(), "MORNING");
        assert_eq!(TimeOfDay::Afternoon.name(), "AFTERNOON");
        assert_eq!(TimeOfDay::Evening.name(), "EVENING");
        assert_eq!(TimeOfDay::Night.name(), "NIGHT");
    }

    #[test]
    fn test_time_of_day_from_name() {
        assert_eq!(TimeOfDay::from_name("NONE"), Some(TimeOfDay::Invalid));
        assert_eq!(TimeOfDay::from_name("morning"), Some(TimeOfDay::Morning)); // Case insensitive
        assert_eq!(
            TimeOfDay::from_name("AFTERNOON"),
            Some(TimeOfDay::Afternoon)
        );
        assert_eq!(TimeOfDay::from_name("invalid"), None);
    }

    #[test]
    fn test_time_of_day_values() {
        assert_eq!(TimeOfDay::Invalid.value(), 0);
        assert_eq!(TimeOfDay::Morning.value(), 1);
        assert_eq!(TimeOfDay::Night.value(), 4);

        assert_eq!(TimeOfDay::from_value(0), Some(TimeOfDay::Invalid));
        assert_eq!(TimeOfDay::from_value(4), Some(TimeOfDay::Night));
        assert_eq!(TimeOfDay::from_value(99), None);
    }

    #[test]
    fn test_weather_names() {
        assert_eq!(Weather::Normal.name(), "NORMAL");
        assert_eq!(Weather::Snowy.name(), "SNOWY");
    }

    #[test]
    fn test_weather_from_name() {
        assert_eq!(Weather::from_name("NORMAL"), Some(Weather::Normal));
        assert_eq!(Weather::from_name("snowy"), Some(Weather::Snowy)); // Case insensitive
        assert_eq!(Weather::from_name("rainy"), None);
    }

    #[test]
    fn test_weather_values() {
        assert_eq!(Weather::Normal.value(), 0);
        assert_eq!(Weather::Snowy.value(), 1);

        assert_eq!(Weather::from_value(0), Some(Weather::Normal));
        assert_eq!(Weather::from_value(1), Some(Weather::Snowy));
        assert_eq!(Weather::from_value(2), None);
    }

}
