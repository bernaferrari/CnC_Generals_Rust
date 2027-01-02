//! Economy and Resource Management System
//!
//! This module provides a comprehensive economy system for Command & Conquer Generals Zero Hour,
//! including resource gathering, power management, supply lines, and economic analysis.
//!
//! Integrates with the supply_system module for complete supply collection gameplay.



/// Resource types in the game
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum ResourceType {
    /// Cash/Money - primary resource
    Money,
    /// Power/Electricity
    Power,
    /// Command points for unit limits
    Command,
    /// Experience points
    Experience,
    /// General's promotion points
    GeneralPoints,
}

