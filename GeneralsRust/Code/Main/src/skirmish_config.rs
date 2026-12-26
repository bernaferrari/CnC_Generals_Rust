//! Full skirmish match configuration propagated from UI to match start.
//!
//! Previously the skirmish menu only emitted mode/faction/map. This type carries
//! all eight slots, difficulties, colors, teams, starting positions, and rules.

pub use game_engine::common::system::skirmish_game_info::MatchExtras;
use crate::ai::AIDifficulty;
use crate::game_logic::{GameLogic, GameMode, Player, PlayerTemplateIdentity, Team};
use crate::ui::skirmish_menu::{Faction, GameRules, GameSlot, MAX_SLOTS, PlayerType};
use game_engine::common::rts::player_template::PlayerTemplateStore;
use serde::{Deserialize, Serialize};

mod admission;
mod builders;
#[cfg(feature = "game_client")]
mod fallback_admission;
pub(crate) mod replay_admission;
pub(crate) mod saved_admission;
mod start_positions;
mod template_resolution;

pub use admission::{
    apply_skirmish_config, apply_skirmish_config_with_multiplayer_settings,
    local_faction_from_config,
};
pub(crate) use admission::{
    apply_skirmish_config_for_mode, apply_skirmish_config_for_mode_with_effects,
};
use admission::{admit_resolved_slots, resolve_skirmish_slots_for_owner_with_settings};
#[cfg(test)]
use admission::resolve_skirmish_slots_for_owner;

pub use builders::{config_from_skirmish_menu, golden_skirmish_config};
pub(crate) use builders::golden_skirmish_config_in;
#[cfg(feature = "game_client")]
pub use builders::{config_from_client_skirmish_setup, config_from_skirmish_launch_in};
#[cfg(feature = "game_client")]
pub(crate) use builders::{
    config_from_client_lan_setup_with_definitions,
    config_from_client_skirmish_setup_with_definitions,
    config_from_skirmish_launch_with_definitions,
};
use builders::parse_difficulty;
#[cfg(test)]
use builders::golden_skirmish_config_with;

pub use start_positions::{
    populate_random_start_position, populate_random_start_position_with_player_count,
};
use start_positions::skirmish_num_teams;

use template_resolution::{
    ResolvedSkirmishColor, ResolvedSkirmishEntry, random_skirmish_template_candidates_in,
    resolve_exact_skirmish_template_in, resolve_observer_skirmish_template,
    resolve_random_skirmish_template,
};
#[cfg(test)]
use template_resolution::{random_skirmish_template_candidates, resolve_exact_skirmish_template};

/// The exact C++ `GameSlot::m_playerTemplate` selection for an occupied
/// offline Skirmish slot.
///
/// `GameInfo` stores an index, but accepting the index by itself would let a
/// reordered PlayerTemplate store launch a plausible-looking *different*
/// General.  Retaining the canonical name with it is therefore intentional:
/// GameLogic validates the pair again immediately before it binds the player.
///
/// This type is deliberately local to the offline `SkirmishMatchConfig`.
/// Multiplayer/GameNetwork transport remains deferred.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum SkirmishPlayerTemplateSelection {
    /// A concrete `PlayerTemplateStore` record selected by the UI.
    Exact {
        template_name: String,
        template_index: i32,
    },
    /// C++ `PLAYERTEMPLATE_RANDOM`; it is resolved one time before map load.
    Random,
    /// C++ PLAYERTEMPLATE_OBSERVER (-2), resolved by the named immutable
    /// FactionObserver definition rather than interpreting -2 as a store index.
    /// Appended to preserve the historical Exact/Random serde discriminants.
    Observer,
}

impl SkirmishPlayerTemplateSelection {
    /// Build an indexed exact selection from a Main fallback-menu base faction.
    ///
    /// That menu currently exposes only USA/China/GLA/Random, unlike the C++
    /// WND which exposes individual General sides.  Even its base-side choice
    /// must still become a concrete PlayerTemplate rather than falling through
    /// to `Team`-only bootstrap state.
    pub fn base_faction(faction: &str) -> Self {
        let template_name = match faction.trim().to_ascii_lowercase().as_str() {
            "usa" | "america" => "FactionAmerica",
            "china" => "FactionChina",
            "gla" => "FactionGLA",
            // Keep malformed locally-authored configuration fail-closed at
            // the authority boundary instead of guessing USA.
            _ => faction.trim(),
        };
        Self::exact_template_name(template_name)
    }

    /// Resolve a canonical store name into the name/index pair accepted by
    /// `PlayerTemplateIdentity::from_exact_indexed_name`.  If the source is
    /// absent, retain an invalid pair so `apply_skirmish_config` reports the
    /// selected identity failure before changing the simulation; do not turn
    /// it into a different base faction.
    pub fn exact_template_name(template_name: &str) -> Self {
        // Config builders may run before a GameLogic bind; use a temporary
        // CommonServices so PlayerTemplate lookup is not ambient-dependent.
        let _common = if game_engine::common::common_services::try_common_services().is_none() {
            Some(game_engine::common::common_services::CommonServicesScope::new())
        } else {
            None
        };
        game_engine::common::ini::ensure_player_templates_loaded();
        let store = game_engine::common::rts::player_template::get_player_template_store();
        Self::exact_template_name_in(template_name, &store)
    }

    pub(crate) fn exact_template_name_in(template_name: &str, store: &PlayerTemplateStore) -> Self {
        let requested_name = template_name.trim().to_string();
        let Some(template_index) = store
            .find_template_index(&requested_name)
            .and_then(|index| i32::try_from(index).ok())
        else {
            return Self::Exact {
                template_name: requested_name,
                template_index: -1,
            };
        };
        let template_name = store
            .get_nth_player_template_signed(template_index)
            .map(|template| template.get_name().to_string())
            .unwrap_or(requested_name);
        Self::Exact {
            template_name,
            template_index,
        }
    }
}

/// One configured skirmish slot as pure data (no UI types required by GameLogic).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SkirmishSlotConfig {
    pub slot_index: usize,
    pub is_human: bool,
    pub is_active: bool,
    /// Exact selected General/base PlayerTemplate; this, rather than
    /// `faction`, is the authoritative gameplay identity.
    pub player_template: SkirmishPlayerTemplateSelection,
    /// Presentation/legacy faction label retained for menu text and callers
    /// that only need a base-side display string. It must not select gameplay
    /// state in `apply_skirmish_config`.
    pub faction: String,
    pub color_rgb: (u8, u8, u8),
    pub team: i32,
    pub start_position: i32,
    pub player_name: String,
    pub ai_difficulty: Option<String>,
}

/// Complete skirmish start configuration.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SkirmishMatchConfig {
    /// Frozen real Client GameInfo observation at Start, never an active slot.
    /// Native configs retain their own exact fields when this is unavailable.
    /// It is not part of the historical positional config encoding.
    #[serde(skip)]
    pub source_game_info: Option<(
        game_engine::common::system::skirmish_game_info::SkirmishGameInfo,
        i32,
    )>,
    /// Palette indices observed in a replay header, distinct from complete
    /// original GameInfo provenance. Persist resolved selections with the match.
    pub recorded_palette: Option<[i32; MAX_SLOTS]>,
    pub map: String,
    /// C++ `GameInfo::getSeed()` bit pattern used to seed the GameLogic ADC
    /// stream before resolving any `PLAYERTEMPLATE_RANDOM` slots.
    pub random_seed: u32,
    /// C++ `GameInfo::oldFactionsOnly()`. It restricts the candidate list for
    /// `PLAYERTEMPLATE_RANDOM`; exact selected identities remain name/index
    /// authoritative.
    pub old_factions_only: bool,
    pub rules: GameRulesSnapshot,
    pub slots: Vec<SkirmishSlotConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct GameRulesSnapshot {
    pub starting_cash: i32,
    pub game_speed: f32,
    pub limit_superweapons: bool,
    pub allow_tech_buildings: bool,
    pub crates_enabled: bool,
    pub fog_of_war: bool,
    #[serde(default)]
    pub extras: MatchExtras,
}

impl From<&GameRules> for GameRulesSnapshot {
    fn from(r: &GameRules) -> Self {
        Self {
            starting_cash: r.starting_cash,
            game_speed: r.game_speed,
            limit_superweapons: r.limit_superweapons,
            allow_tech_buildings: r.allow_tech_buildings,
            crates_enabled: r.crates_enabled,
            fog_of_war: r.fog_of_war,
            extras: MatchExtras::default(),
        }
    }
}

impl GameRulesSnapshot {
    pub fn default_rules() -> Self {
        Self::from(&GameRules::default())
    }
}

#[cfg(test)]
pub(crate) mod lobby_definition_tests;

#[cfg(test)]
mod tests;

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "skirmish_config/template_identity_tests.rs"]
mod template_identity_tests;

#[cfg(test)]
#[path = "skirmish_config/observer_admission_tests.rs"]
mod observer_admission_tests;

#[cfg(test)]
mod resolved_player_identity_tests {
    use super::*;
    #[test]
    fn actual_resolved_lobby_creates_observer_after_real_slots_without_bootstrap_prototype() {
        crate::game_logic::game_logic::pose_owner_tests::isolated_at(
            module_path!(),
            "actual_resolved_lobby_creates_observer_after_real_slots_without_bootstrap_prototype",
            || {
                let mut world = crate::skirmish_config::lobby_definition_tests::slot_world();
                let config = golden_skirmish_config("ObserverIdentity.map");
                let config = crate::skirmish_config::lobby_definition_tests::slot_config(&world, &config);
                apply_skirmish_config(&mut world, &config).unwrap();
                let observer = world.replay_observer_player_id().unwrap();
                assert_eq!(observer, 2);
                let factory = world.team_factory.lock().unwrap();
                let teams = factory.instances().snapshot_for_prototype("teamReplayObserver");
                assert_eq!(teams.len(), 1);
                assert_eq!(
                    teams[0].read().unwrap().get_controlling_player_id(),
                    Some(observer)
                );
                for id in [0, 1, 2] {
                    assert!(
                        factory
                            .find_team_prototype(&format!("teamRustPlayer{id}"))
                            .is_none()
                    );
                }
                assert!(factory.find_team_prototype("teamplayer0").is_some());
                assert!(factory.find_team_prototype("teamplayer1").is_some());
            },
        );
    }
}

#[cfg(test)]
mod multiplayer_admission_owner_tests;
