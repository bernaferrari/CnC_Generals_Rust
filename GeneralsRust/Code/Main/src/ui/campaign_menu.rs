//! Campaign Mission Select Screen
//!
//! This module implements the campaign selection and mission browser
//! matching the C&C Generals campaign structure.

use super::{
    layout, utils, Interactive, KeyCode, MouseButton, Renderable, Screen, UIEvent, UIRenderContext,
};
use crate::localization;
use log::info;

/// Mission in a campaign
#[derive(Debug, Clone)]
pub struct Mission {
    pub id: String,
    pub name: String,
    pub description: String,
    pub map_name: String,
    pub unlocked: bool,
    pub completed: bool,
    pub medal: Option<MedalType>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MedalType {
    Bronze,
    Silver,
    Gold,
}

