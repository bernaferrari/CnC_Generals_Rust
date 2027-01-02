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
