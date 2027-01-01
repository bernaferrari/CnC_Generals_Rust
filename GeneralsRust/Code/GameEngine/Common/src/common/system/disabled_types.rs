////////////////////////////////////////////////////////////////////////////////
//																																						//
//  (c) 2001-2003 Electronic Arts Inc.																				//
//																																						//
////////////////////////////////////////////////////////////////////////////////

//! Disabled Types System Implementation
//!
//! Manages runtime disabling of game objects, units, buildings, and other
//! game elements. Used for balancing, debugging, and content control.
//!
//! Rust conversion: 2025

use std::collections::{HashMap, HashSet};
use std::hash::Hash;

use crate::common::ascii_string::AsciiString;

/// Types of objects that can be disabled
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DisableableType {
    Unit,
    Building,
    Upgrade,
    SpecialPower,
    Weapon,
    Module,
    Science,
    CommandButton,
}

impl DisableableType {
    /// Convert from string representation
    pub fn from_str(s: &str) -> Option<Self> {
        match s.to_lowercase().as_str() {
            "unit" => Some(Self::Unit),
            "building" => Some(Self::Building),
            "upgrade" => Some(Self::Upgrade),
            "specialpower" => Some(Self::SpecialPower),
            "weapon" => Some(Self::Weapon),
            "module" => Some(Self::Module),
            "science" => Some(Self::Science),
            "commandbutton" => Some(Self::CommandButton),
            _ => None,
        }
    }

    /// Convert to string representation
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Unit => "Unit",
            Self::Building => "Building",
            Self::Upgrade => "Upgrade",
            Self::SpecialPower => "SpecialPower",
            Self::Weapon => "Weapon",
            Self::Module => "Module",
            Self::Science => "Science",
            Self::CommandButton => "CommandButton",
        }
    }
}

/// Reason for disabling an object
#[derive(Debug, Clone, PartialEq)]
pub enum DisableReason {
    Balance,        // Game balance adjustment
    Debug,          // Debug/testing purposes
    ContentFilter,  // Content filtering/restriction
    Performance,    // Performance optimization
    Experimental,   // Experimental features
    UserRequest,    // User/admin requested
    Custom(String), // Custom reason
}

impl DisableReason {
    pub fn as_str(&self) -> &str {
        match self {
            Self::Balance => "Balance",
            Self::Debug => "Debug",
            Self::ContentFilter => "ContentFilter",
            Self::Performance => "Performance",
            Self::Experimental => "Experimental",
            Self::UserRequest => "UserRequest",
            Self::Custom(s) => s,
        }
    }
}

/// Information about a disabled object
#[derive(Debug, Clone)]
pub struct DisableInfo {
    pub name: AsciiString,
    pub object_type: DisableableType,
    pub reason: DisableReason,
    pub description: AsciiString,
    pub disabled_time: u64, // Timestamp when disabled
}

impl DisableInfo {
    pub fn new(name: AsciiString, object_type: DisableableType, reason: DisableReason) -> Self {
        Self {
            name,
            object_type,
            reason,
            description: AsciiString::new(),
            disabled_time: crate::common::clock::wall_time()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs(),
        }
    }

    pub fn with_description(mut self, description: AsciiString) -> Self {
        self.description = description;
        self
    }
}

/// Manager for disabled types system
pub struct DisabledTypesManager {
    disabled_objects: HashMap<AsciiString, DisableInfo>,
    disabled_by_type: HashMap<DisableableType, HashSet<AsciiString>>,
    enabled: bool,
}

impl Default for DisabledTypesManager {
    fn default() -> Self {
        Self::new()
    }
}

impl DisabledTypesManager {
    /// Create a new disabled types manager
    pub fn new() -> Self {
        Self {
            disabled_objects: HashMap::new(),
            disabled_by_type: HashMap::new(),
            enabled: true,
        }
    }

    /// Enable or disable the entire system
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    /// Check if the system is enabled
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Check if an object is disabled
    pub fn is_disabled(&self, name: &AsciiString) -> bool {
        self.enabled && self.disabled_objects.contains_key(name)
    }

    /// Clear all disabled objects
    pub fn clear_all(&mut self) {
        self.disabled_objects.clear();
        self.disabled_by_type.clear();
    }

    /// Get statistics about disabled objects
    pub fn get_statistics(&self) -> DisabledTypesStatistics {
        let mut stats = DisabledTypesStatistics::default();

        stats.total_disabled = self.disabled_objects.len();

        for info in self.disabled_objects.values() {
            *stats.by_type.entry(info.object_type).or_insert(0) += 1;

            let reason_key = info.reason.as_str().to_string();
            *stats.by_reason.entry(reason_key).or_insert(0) += 1;
        }

        stats
    }
}

/// Statistics about disabled objects
#[derive(Debug, Default)]
pub struct DisabledTypesStatistics {
    pub total_disabled: usize,
    pub by_type: HashMap<DisableableType, usize>,
    pub by_reason: HashMap<String, usize>,
}

/// C++ startup entrypoint (`initDisabledMasks`).
///
/// C++ initializes `DISABLEDMASK_ALL` by clearing and flipping its thirteen
/// declared bits. Rust's `DisabledMaskType::all()` and `empty()` already provide
/// these values without mutable publication or per-thread initialization.
/// Content-name restrictions, when needed, belong to an owned
/// `DisabledTypesManager`; they are independent of the gameplay disabled mask.
pub fn init_disabled_masks() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_disableable_type_from_str() {
        assert_eq!(
            DisableableType::from_str("unit"),
            Some(DisableableType::Unit)
        );
        assert_eq!(
            DisableableType::from_str("BUILDING"),
            Some(DisableableType::Building)
        );
        assert_eq!(DisableableType::from_str("invalid"), None);
    }

    #[test]
    fn test_disable_info() {
        let name = AsciiString::from("TestUnit");
        let info = DisableInfo::new(name.clone(), DisableableType::Unit, DisableReason::Balance)
            .with_description(AsciiString::from("Too powerful"));

        assert_eq!(info.name, name);
        assert_eq!(info.object_type, DisableableType::Unit);
        assert_eq!(info.reason, DisableReason::Balance);
        assert_eq!(info.description.as_str(), "Too powerful");
    }

}
