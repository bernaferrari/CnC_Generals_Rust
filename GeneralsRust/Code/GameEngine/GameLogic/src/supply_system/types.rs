/// Wave 298: host-only path has no dual-world factory objects.
#[inline]
fn dual_world_registry_unavailable() -> bool {
    crate::object::registry::OBJECT_REGISTRY.is_empty()
}

pub type ObjectID = u32;
pub type PlayerIndex = u32;
pub type Real = f32;

pub const INVALID_ID: ObjectID = 0;
pub const BASE_VALUE_PER_SUPPLY_BOX: i32 = 100; // Matches C++ GlobalData::m_baseValuePerSupplyBox

// ============================================================================
// EXTERNAL SYSTEM INTERFACES
// ============================================================================

/// Audio system interface
/// In production this would connect to the real audio system
pub trait AudioSystem: Send + Sync {
    /// Play money withdraw sound
    /// Matches C++ Money::withdraw() - TheAudio->addAudioEvent(&event)
    fn play_money_withdraw_sound(&self, player_index: PlayerIndex);

    /// Play money deposit sound
    /// Matches C++ Money::deposit() - TheAudio->addAudioEvent(&event)
    fn play_money_deposit_sound(&self, player_index: PlayerIndex);

    /// Play voice event
    /// Matches C++ SupplyTruckAIUpdate::gainOneBox() - TheAudio->addAudioEvent(&m_suppliesDepletedVoice)
    fn play_voice_event(&self, event_name: &str, object_id: ObjectID);
}

/// Upgrade system interface
/// Matches C++ Player::hasUpgradeComplete(upgradeTemplate)
pub trait UpgradeSystem: Send + Sync {
    /// Check if player has a specific upgrade
    /// Returns bonus amount if upgrade is present, 0 otherwise
    /// Matches C++ WorkerAIUpdate::getUpgradedSupplyBoost() - WorkerAIUpdate.cpp:1376
    fn get_supply_boost(&self, player_index: PlayerIndex) -> u32;
}

pub use crate::common::Coord3D;

/// C++ `TheGameText->fetch("GUI:AddCash")` of `world`'s engine, formatted
/// with the deposit value.
pub fn format_gui_add_cash(
    world: Option<&std::sync::Arc<crate::system::engine_stores::WorldServices>>,
    value: u32,
) -> String {
    format_gui_add_cash_with(&crate::helpers::TheGameText::fetch_from(world, "GUI:AddCash"), value)
}

/// Format an already fetched `GUI:AddCash` template with the deposit value.
pub fn format_gui_add_cash_with(template: &str, value: u32) -> String {
    let template = template.to_string();
    if template.contains("%d") {
        template.replace("%d", &value.to_string())
    } else if template.contains("%i") {
        template.replace("%i", &value.to_string())
    } else if template.is_empty() || template == "GUI:AddCash" {
        format!("+${}", value)
    } else {
        format!("{}{}", template, value)
    }
}
