//! In-Game HUD (Heads-Up Display)
//!
//! This module implements the in-game user interface including resource display,
//! mini-map, unit selection panel, building construction interface, and all
//! RTS interface elements that appear during gameplay.

use super::{
    BeaconDot, ControlBarSelectionPanelState, Interactive, KeyCode, MinimapUIState, MouseButton,
    Renderable, UIEvent, UIRenderContext, UnitDisplayInfo, color_for_player, layout, utils,
};
use crate::game_logic::ObjectId;
use crate::localization;
use crate::ui::RadarPingKind;
use glam::Vec3;
use std::{borrow::Borrow, time::Duration};

mod construction;
mod input_render;
mod presentation;
mod resources_minimap;
#[cfg(test)]
mod tests;

pub use construction::{BuildQueueItem, ConstructionPanel, ConstructionTab};
#[cfg(test)]
use construction::ConstructionButton;
pub(crate) use presentation::{localized_command, localized_entry};
#[cfg(test)]
use presentation::{hotkey_char_from_ampersand, keycode_from_hotkey_char};
pub use resources_minimap::{MiniMap, ResourceDisplay, ResourceState, ResourceType};
use resources_minimap::{minimap_position, minimap_size};

/// Snapshot-owned PublicTimer residual for HUD superweapon strip.
#[derive(Debug, Clone)]
pub struct PresentationSwTimer {
    pub name: String,
    pub template_name: String,
    pub remaining: f32,
    pub recharge_time: f32,
    pub ready: bool,
    pub unlocked: bool,
}

/// Main HUD implementation
pub struct GameHUD {
    /// The owning engine's GameClient text catalog (C++ `TheGameText` of that
    /// instance), lent by the application once its client exists.
    game_text: Option<std::sync::Arc<dyn super::GameTextLookup>>,
    /// Resource display
    resource_display: ResourceDisplay,
    /// Mini-map component
    minimap: MiniMap,
    /// Minimap UI state (FOW/camera-aware)
    minimap_panel: MinimapUIState,
    /// Construction panel
    pub(crate) construction_panel: ConstructionPanel,
    /// Selected units
    selected_units: Vec<ObjectId>,
    /// Selected unit identity (health/name) from PresentationFrame when available.
    selected_unit_infos: super::hud_state::SelectionRows,
    /// ControlBar/WND selection panel display (portrait + health) from presentation.
    selection_panel: ControlBarSelectionPanelState,
    /// Screen dimensions
    screen_size: (u32, u32),
    /// HUD visibility
    visible: bool,
    /// Command panel for selected units
    command_buttons: Vec<CommandButton>,
    /// UI events raised from hotkeys (drained by UIManager).
    pending_ui_events: Vec<crate::ui::UIEvent>,
    /// GUI sounds the HUD asked for; its engine plays them in its TheAudio.
    pending_gui_sounds: Vec<&'static str>,
    /// InGameUI PublicTimer residual freeze from PresentationFrame.
    presentation_superweapon_timers: Vec<PresentationSwTimer>,
    /// Options residual: show health on selection strip.
    show_selection_health: bool,
    /// Message log
    messages: Vec<GameMessage>,
    /// Active beacon markers for minimap rendering
    beacon_markers: Vec<(f32, f32, u8)>,
    /// Recent beacon/radar notifications displayed on HUD
    beacon_events: Vec<GameMessage>,
    /// Current game time
    game_time: Duration,
    /// Last PresentationFrame::frame whose events were enqueued on this HUD.
    /// `apply_to_game_hud` re-runs every render on the same freeze; events apply once.
    applied_presentation_event_frame: Option<u32>,
    presentation_world_epoch: Option<u64>,
}

#[derive(Debug, Clone)]
struct CommandButton {
    command: String,
    position: (i32, i32),
    size: (u32, u32),
    icon: String,
    hotkey: Option<KeyCode>,
    enabled: bool,
    hovered: bool,
    not_ready: bool,
    active: bool,
    button_image: String,
    overlay_image: Option<String>,
    exit_object_id: Option<u32>,
}

#[derive(Debug, Clone)]
struct GameMessage {
    text: String,
    spawn_time: f32,
    message_type: MessageType,
    position: Option<Vec3>,
    radar_kind: RadarPingKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MessageType {
    Info,
    Warning,
    Error,
    Combat,
    Construction,
    Radar,
    Script,
}

impl Default for GameHUD {
    fn default() -> Self {
        Self::new()
    }
}
