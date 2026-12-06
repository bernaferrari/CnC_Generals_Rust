use crate::{ObjectId, ObjectiveDisplay, Team};
use serde::{Deserialize, Serialize};

const fn default_presentation_alliance_team() -> i32 {
    -1
}

/// Frozen player roster residual for defeat/alliance UI and radar team identity.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PresentationPlayerInfo {
    pub id: u32,
    pub name: String,
    pub team: Team,
    #[serde(default = "default_presentation_alliance_team")]
    pub alliance_team: i32,
    pub is_alive: bool,
    pub is_local: bool,
    pub is_ai: bool,
    pub color_rgb: (u8, u8, u8),
}

/// Frozen script popup residual (C++ ScriptPopupMessageRequest parity).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PresentationPopupMessage {
    pub message: String,
    pub x_percent: i32,
    pub y_percent: i32,
    pub width: i32,
    pub pause: bool,
    pub pause_music: bool,
}

/// Frozen InGameUI PublicTimer superweapon countdown residual.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PresentationSuperweaponTimer {
    pub name: String,
    pub template_name: String,
    pub icon: String,
    pub recharge_time: f32,
    pub remaining: f32,
    pub unlocked: bool,
    pub ready: bool,
    pub power_key: String,
}

/// A focused borrowed HUD read view over a completed presentation frame.
/// The source `PresentationFrame` stays flat to preserve its existing serde layout.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PresentationHudFrame<'a> {
    pub total_play_time_seconds: f32,
    pub local_player_id: u32,
    pub local_team: Team,
    pub players: &'a [PresentationPlayerInfo],
    pub selected: &'a [ObjectId],
    pub local_supplies: u32,
    pub local_power: i32,
    pub local_power_produced: i32,
    pub local_power_consumed: i32,
    pub local_color_rgb: (u8, u8, u8),
    pub local_is_alive: bool,
    pub local_radar_count: i32,
    pub local_radar_disabled: bool,
    pub radar_ui_enabled: bool,
    pub radar_forced: bool,
    pub superweapon_timers: &'a [PresentationSuperweaponTimer],
    pub objectives: &'a [ObjectiveDisplay],
    pub pending_popup_messages: &'a [PresentationPopupMessage],
}

impl<'a> PresentationHudFrame<'a> {
    /// Look up a roster entry frozen for this presentation frame.
    #[inline]
    pub fn player_info(&self, id: u32) -> Option<&'a PresentationPlayerInfo> {
        self.players.iter().find(|player| player.id == id)
    }
}

/// C++ `Drawable::drawHealthBar` color (`Drawable.cpp:3871-3916`).
pub fn health_bar_colors(
    health_ratio: f32,
    under_construction_or_disabled: bool,
    really_damaged: bool,
    damaged: bool,
) -> ([f32; 4], [f32; 4]) {
    let ratio = health_ratio.clamp(0.0, 1.0);
    if under_construction_or_disabled {
        return ([0.0, ratio, 1.0, 1.0], [0.0, ratio * 0.5, 0.5, 1.0]);
    }
    let (mut red, mut green) = if ratio >= 0.5 {
        (1.0 - ((ratio - 0.5) / 0.5), 1.0)
    } else {
        (1.0, 1.0 - ((0.5 - ratio) / 0.5))
    };
    let outline = [red * 0.5, green * 0.5, 0.0, 1.0];
    if really_damaged {
        red = (1.0 + red) * 0.5;
        green *= 0.5;
    } else if !damaged {
        green = (1.0 + green) * 0.5;
        red *= 0.5;
    }
    ([red, green, 0.0, 1.0], outline)
}

/// Format the OCL timer text and progress for display.
///
/// Returns `(formatted_text, progress_percent)` where:
/// - `formatted_text` is a "M:SS" string suitable for UI display.
/// - `progress_percent` is 0.0–100.0.
pub fn format_ocl_timer_display(total_seconds: u32, percent: f32) -> (String, f32) {
    let minutes = total_seconds / 60;
    let seconds = total_seconds % 60;
    let text = if seconds < 10 {
        format!("{}:0{}", minutes, seconds)
    } else {
        format!("{}:{}", minutes, seconds)
    };
    (text, (percent * 100.0).clamp(0.0, 100.0))
}

/// C++ ControlBarOCLTimer.cpp:71-104 sell / rally / hide choice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OclTimerButtonKind {
    Sell,
    RallyPoint,
    Hidden,
}

/// C++ `populateOCLTimer`: !TECH_BUILDING → Sell; TECH+AUTO_RALLYPOINT → Rally; else hide.
pub fn ocl_timer_button_kind(
    is_tech_building: bool,
    is_auto_rallypoint: bool,
) -> OclTimerButtonKind {
    if !is_tech_building {
        OclTimerButtonKind::Sell
    } else if is_auto_rallypoint {
        OclTimerButtonKind::RallyPoint
    } else {
        OclTimerButtonKind::Hidden
    }
}

/// C++ `MAX_STRUCTURE_INVENTORY_BUTTONS` (ControlBar.h:389).
pub const MAX_STRUCTURE_INVENTORY_BUTTONS: usize = 10;
/// C++ `STOP_ID` / `EVACUATE_ID` (ControlBarStructureInventory.cpp:29-30).
pub const STRUCTURE_INVENTORY_STOP_ID: usize = 10;
pub const STRUCTURE_INVENTORY_EVACUATE_ID: usize = 11;

/// Occupant portrait assigned to an inventory exit slot.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StructureInventoryOccupant {
    pub object_id: u32,
    pub button_image: String,
    pub overlay_image: Option<String>,
}

pub const STRUCTURE_INVENTORY_EXIT_COMMAND_NAME: &str = "Command_StructureExit";
pub const STRUCTURE_INVENTORY_EVACUATE_COMMAND_NAME: &str = "Command_Evacuate";
pub const STRUCTURE_INVENTORY_STOP_COMMAND_NAME: &str = "Command_Stop";
