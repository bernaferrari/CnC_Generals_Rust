//! # Gamepad Input Module
//!
//! Gamepad input handling with support for multiple controllers,
//! button mapping, and analog stick processing.

use gilrs::{
    Axis as GilrsAxis, Button as GilrsButton, Event, EventType, Gamepad as GilrsGamepad, Gilrs,
};
use std::collections::HashMap;
use crate::ClientInstant as Instant;

use super::InputStats;
use crate::system::SubsystemInterface;

/// Unique identifier for gamepad instances
pub type GamepadId = usize;

/// Gamepad button identifiers
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GamepadButton {
    // Face buttons (Xbox naming)
    A,
    B,
    X,
    Y,

    // Shoulder buttons
    LeftBumper,
    RightBumper,
    LeftTrigger,
    RightTrigger,

    // Stick buttons
    LeftStick,
    RightStick,

    // D-pad
    DPadUp,
    DPadDown,
    DPadLeft,
    DPadRight,

    // System buttons
    Start,
    Select,
    Home,

    // Other buttons
    Other(u8),
}

/// Gamepad axis identifiers
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GamepadAxis {
    LeftStickX,
    LeftStickY,
    RightStickX,
    RightStickY,
    LeftTrigger,
    RightTrigger,
    Other(u8),
}

