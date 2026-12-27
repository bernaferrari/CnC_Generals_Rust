//! Behavior suite extracted from `parachute_and_rebuild`.
use generals_sim::scripting::events::PlayerEventKind;
use super::*;

/// Fixture helper: author one retail-style SpecialPowerModule on a template.
/// C++ SpecialPower.ini / Object INI `Behavior = SpecialPowerModule` pairs
/// (command button power, RequiredScience, SharedNSync, PublicTimer, reload).
fn sw_module_fixture(
    tag: &str,
    template: &str,
    power: crate::command_system::SpecialPowerType,
    reload_frames: u32,
    science: Option<&str>,
    shared: bool,
) -> crate::game_logic::SpecialPowerModuleMetadata {
    crate::game_logic::SpecialPowerModuleMetadata {
        source_index: 0,
        module_tag: Some(tag.into()),
        module_kind: crate::game_logic::SpecialPowerModuleKind::SpecialAbility,
        special_power_template: template.into(),
        special_power_template_id: 1,
        command_power: Some(power),
        reload_time_frames: reload_frames,
        required_science: science.map(|s| s.to_string()),
        public_timer: !shared,
        shared_n_sync: shared,
        shortcut_power: false,
        update_module_starts_attack: false,
        starts_paused: false,
        scripted_special_power_only: false,
        cash_bounty: None,
        reference_object: None,
    }
}

mod construction_tasks;
mod structure_placement;
mod superweapon_timers;
mod science_and_rewards;
mod aircraft_and_drones;
mod power_dispatch;
