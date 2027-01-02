//! Control-bar observer helpers.
//!
//! Ported from `ControlBarObserver.cpp`.

use super::ControlBarContext;
use super::control_bar::ControlBar;
use crate::game_text::GameText;
use game_engine::common::name_key_generator::NameKeyGenerator;
use gamelogic::helpers::{ClientVisualHandle, TheGameLogic};
use gamelogic::player::player_list as logic_player_list;
use generals_game_domain::primitives::PlayerType;

const MAX_OBSERVER_BUTTONS: usize = 8;

/// KindOf bits matching C++ KindOf.h (`ALLOW_SURRENDER` off) used by
/// `populateObserverInfoWindow`.
const KINDOF_SCORE: u128 = 1u128 << 35;
const KINDOF_STRUCTURE: u128 = 1u128 << 7;
const KINDOF_SCORE_CREATE: u128 = 1u128 << 36;
const KINDOF_SCORE_DESTROY: u128 = 1u128 << 37;

/// Populate observer-specific commands.
///
/// The legacy C++ observer UI primarily drives a player-list window; command buttons are sourced
/// from an observer command set when present.
pub(super) fn populate_observer_commands(
    context: &mut ControlBarContext,
    bar: &ControlBar,
) -> Result<(), Box<dyn std::error::Error>> {
    // Ownerless-harness fallback gate: an unbound bar never populates, even
    // when its canonical catalog is bound without the world bridge.
    if bar.control_bar_bridge().is_none() {
        return Ok(());
    }
    let Some(definitions) = bar.command_definitions() else {
        return Ok(());
    };

    let observer_set_names = [
        "Observer",
        "OBSERVER",
        "MultiPlayerObserver",
        "MULTIPLAYEROBSERVER",
    ];

    for set_name in observer_set_names {
        // C++ `TheControlBar->findCommandSet` exact lookup against this
        // engine's own parsed catalog (the four names cover the authored
        // case variants); slot contents apply this bar's synced overrides.
        let Some(set) = definitions.find_command_set(set_name) else {
            continue;
        };

        for slot in 0..set.buttons.len() {
            let Some(name) = bar.receiving_command_slot(&set, slot) else {
                continue;
            };
            // C++ rejects missing slot buttons at parse time; a name with no
            // authored definition contributes nothing rather than a degraded
            // fallback button.
            if let Some(definition) = definitions.find_command_button(name) {
                ControlBar::push_command_if_missing(
                    context,
                    ControlBar::command_from_definition(&definition),
                );
            }
        }
        break;
    }

    Ok(())
}

/// Record the observed player on the receiving `InGameUISubsystem` (when the
/// caller holds it) and on the standalone Core ingress.
pub fn set_observer_look_at_player(
    ui: Option<&mut crate::core::subsystems::InGameUISubsystem>,
    index: Option<i32>,
) {
    let mut published_to_world = false;
    if let Some(ui) = ui {
        ui.control_bar_observer_look_at = index;
        if let Some(world) = ui.logic_world() {
            ClientVisualHandle::new(world)
                .observer_target_port()
                .set_observer_look_at(index);
            published_to_world = true;
        }
    }
    if !published_to_world {
        crate::helpers::set_legacy_core_control_bar_observer_look_at(index);
    }
}

pub fn observer_look_at_player_index(
    ui: Option<&crate::core::subsystems::InGameUISubsystem>,
) -> Option<i32> {
    if let Some(ui) = ui {
        return ui.control_bar_observer_look_at;
    }
    // Standalone Core / callers without the receiving UI: legacy ingress.
    crate::helpers::legacy_core_control_bar_observer_look_at()
}

/// Immutable receiving roster admitted for one native UI operation. It is never
/// retained by ControlBar or published through the standalone Core observer.
#[derive(Clone, Debug, Default)]
pub struct NativeObserverPlayer {
    pub index: i32,
    pub slot_index: i32,
    pub team_key: Option<String>,
    pub observer: bool,
    pub human: bool,
    pub display_name: String,
    pub color_rgba: u32,
    pub enabled_image: String,
    pub flag_water_mark: String,
    pub money: i32,
    pub power_produced: i32,
    pub power_consumed: i32,
    pub num_units: i32,
    pub num_buildings: i32,
    pub units_killed: i32,
    pub units_lost: i32,
}
#[derive(Clone, Debug)]
pub struct NativeObserverRoster {
    pub players: Vec<NativeObserverPlayer>,
    /// Actual Recorder metadata; GameMode::Replay does not imply multiplayer.
    pub multiplayer: bool,
    pub frame: u32,
}
impl NativeObserverRoster {
    pub fn selectable(&self) -> impl Iterator<Item = &NativeObserverPlayer> {
        self.players
            .iter()
            .filter(|p| !p.observer && (self.multiplayer || p.human))
            .take(if self.multiplayer {
                MAX_OBSERVER_BUTTONS
            } else {
                1
            })
    }
    pub fn contains_target(&self, index: i32) -> bool {
        self.players.iter().any(|p| p.index == index && !p.observer)
    }
}

/// Convert the exact logic-world observer scan into the same immutable
/// presentation roster used by native Main admission. No Player, Object,
/// roster, or world handle crosses into GameClient.
pub(crate) fn native_roster_from_exact_scan(
    scan: &generals_presentation::client_dto::ClientControlBarObserverRosterScan,
) -> NativeObserverRoster {
    NativeObserverRoster {
        players: scan
            .players
            .iter()
            .map(|player| NativeObserverPlayer {
                index: player.index,
                slot_index: player.index,
                team_key: None,
                observer: player.observer,
                human: player.human,
                display_name: player.display_name.clone(),
                color_rgba: u32::from_be_bytes([player.color.a, player.color.r, player.color.g, player.color.b]),
                enabled_image: player.enabled_image.clone(),
                flag_water_mark: player.flag_water_mark.clone(),
                money: player.money,
                power_produced: player.power_produced,
                power_consumed: player.power_consumed,
                num_units: player.num_units,
                num_buildings: player.num_buildings,
                units_killed: player.units_killed,
                units_lost: player.units_lost,
            })
            .collect(),
        multiplayer: scan.multiplayer,
        frame: scan.frame,
    }
}

#[cfg(test)]
mod owner_isolation_tests {
    use super::*;
    use crate::core::subsystems::InGameUISubsystem;

    #[test]
    fn observer_look_at_is_per_in_game_ui() {
        let mut a = InGameUISubsystem::default();
        let b = InGameUISubsystem::default();
        set_observer_look_at_player(Some(&mut a), Some(3));
        assert_eq!(observer_look_at_player_index(Some(&a)), Some(3));
        assert_eq!(observer_look_at_player_index(Some(&b)), None);
    }
}
