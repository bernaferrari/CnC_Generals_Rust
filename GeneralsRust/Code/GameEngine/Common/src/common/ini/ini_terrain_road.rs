////////////////////////////////////////////////////////////////////////////////
//                                                                            //
//  (c) 2001-2003 Electronic Arts Inc.                                       //
//                                                                            //
////////////////////////////////////////////////////////////////////////////////

//! FILE: ini_terrain_road.rs
//! Author: Colin Day, December 2001 (Converted to Rust)
//! Desc:   Terrain road INI loading

use crate::common::ascii_string::AsciiString;
use crate::common::ini::ini_terrain_bridge::{TerrainRoadType, get_terrain_roads};
use crate::debug_assert_crash;
use std::collections::HashMap;

/// Result type for terrain road parsing operations
pub type TerrainRoadResult<T> = Result<T, TerrainRoadError>;

/// Errors that can occur during terrain road parsing
#[derive(Debug, Clone, PartialEq)]
pub enum TerrainRoadError {
    InvalidName,
    AllocationError,
    ParseError(String),
    InvalidData,
    NotFound,
    AlreadyExists,
    ConflictingType,
}

impl std::fmt::Display for TerrainRoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TerrainRoadError::InvalidName => write!(f, "Invalid road name"),
            TerrainRoadError::AllocationError => write!(f, "Failed to allocate road"),
            TerrainRoadError::ParseError(msg) => write!(f, "Parse error: {}", msg),
            TerrainRoadError::InvalidData => write!(f, "Invalid road data"),
            TerrainRoadError::NotFound => write!(f, "Road not found"),
            TerrainRoadError::AlreadyExists => write!(f, "Road already exists"),
            TerrainRoadError::ConflictingType => write!(f, "Conflicting road/bridge type"),
        }
    }
}

impl std::error::Error for TerrainRoadError {}

/// Parse a boolean value from string
pub fn parse_bool(value: &str) -> Result<bool, String> {
    match value.trim().to_lowercase().as_str() {
        "true" | "yes" | "1" => Ok(true),
        "false" | "no" | "0" => Ok(false),
        _ => Err(format!("Invalid boolean value: {}", value)),
    }
}

fn parse_f32_field(field_name: &str, value: &str) -> TerrainRoadResult<f32> {
    value.parse::<f32>().map_err(|e| {
        TerrainRoadError::ParseError(format!("Invalid {} value '{}': {}", field_name, value, e))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_bool() {
        assert_eq!(parse_bool("true"), Ok(true));
        assert_eq!(parse_bool("TRUE"), Ok(true));
        assert_eq!(parse_bool("yes"), Ok(true));
        assert_eq!(parse_bool("1"), Ok(true));

        assert_eq!(parse_bool("false"), Ok(false));
        assert_eq!(parse_bool("FALSE"), Ok(false));
        assert_eq!(parse_bool("no"), Ok(false));
        assert_eq!(parse_bool("0"), Ok(false));

        assert!(parse_bool("invalid").is_err());
    }

}
