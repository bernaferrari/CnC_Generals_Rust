#![allow(non_snake_case)]

/*
** Command & Conquer Generals Zero Hour(tm) - Game Logic System
** Copyright 2025 Electronic Arts Inc.
**
** Main GameLogic singleton - manages all objects, simulation, and game state
** Ported from GeneralsMD/Code/GameEngine/Include/GameLogic/GameLogic.h
*/

pub(crate) mod named_script_cache;
mod prelude;
use prelude::*;

pub(crate) mod ai_group_owner;
mod ambient_sound_retries;
mod authority;
mod beacon_client_state;
mod camera_continuation;
pub(crate) mod command_overrides;
mod construct;
mod crate_tick;
pub(crate) use crate_tick::score_kind_of;
mod host;
#[cfg(test)]
mod observations;
pub(crate) use host::{ReceivingTemplateBaseline, TickWork};
mod host_object_store;
mod map_loading;
mod navigation;
mod weather;
#[path = "../kill_credit.rs"]
pub(crate) mod kill_credit;
mod player;
#[path = "../score_academy.rs"]
mod score_academy;
mod script_camera;
pub(crate) use camera_continuation::LogicCameraContinuation;

use ambient_sound_retries::AmbientSoundRetries;
pub(crate) use authority::DestructionEvent;
pub(crate) use authority::{AcceptedGatherCommand, SupplyDropoffEvent};
pub use authority::{
    CommandPipelineOp, DirectPlayerOrder, HordeGrantCounter, HostObjectIdOp, HostObjectIdResult,
    HostStateChange, HostSupportOp, HostSupportResult, ObjectLifecycleOp, ObjectLifecycleResult,
    ProductionAuthorityOp, ProductionAuthorityResult, SessionControlOp, SpawnedPayloadKind,
};
pub use crate_tick::{
    AICommand, AudioEventRequest, FixedStepDiagnostics, GameMode, PendingSpecialAbility,
    PlayerStatistics, SimTimingSnapshot,
};
use generals_sim::airfield_parking::ParkingSlot;
pub(crate) use generals_sim::object::ActorHandle;
pub(crate) use generals_sim::terrain::CoarseTerrainHeights as PathfindingHeightSamples;
pub use host::{CampaignSessionKind, GameLogic, RuntimeWeatherState};
pub use host_object_store::{HostObjectRead, HostObjectStore};
/// C++ PlayerList.cpp traverses players in ascending slot order. Storing the
/// order here keeps combat, scoring, replay and save readers in agreement,
/// including sparse restored worlds and several players of the same faction.
pub type PlayersById = std::collections::BTreeMap<u32, Player>;

pub(crate) use player::PlayerSideRole;
#[cfg(test)]
pub(self) use player::capture_upgrade_names_for_team;
pub use player::{
    AuthoredRank, AuthoredRanks, HostAuthoredBuild, Player, PlayerMapSideState,
    PlayerTemplateIdentity, SkirmishRulesState,
};
use player::{
    REBUILD_HOLE_HEALTH_REGEN_PERCENT_PER_SEC, REBUILD_HOLE_MAX_HEALTH,
    REBUILD_HOLE_WORKER_RESPAWN_FRAMES, REBUILD_HOLE_WORKER_TEMPLATE, normalize_upgrade_name,
};
pub use script_camera::{
    ATTACK_PRIORITY_DISTANCE_MODIFIER, AbleToAttackType, AttackAimResult, AttackFireResult,
    AttackMachineResult, AttackPriorityInfo, CanAttackResult, MoodMatrixAction, find_enemy_flags,
    mood_action_adjust,
};
use script_camera::{ScriptBroadcast, mission_objective_to_display};

// Split `impl GameLogic` chunks as real child modules (type-checked separately).
// Combat lives in world_combat/*.rs (#[path] because this file is a directory).
// Sibling private methods use pub(super) / pub(in super::super).
#[path = "../world_combat/mod.rs"]
pub(in crate::game_logic) mod world_combat;
pub(crate) use world_combat::weapon_visual_capture::{
    PendingWeaponVisualDispatchCapture, source_is_locally_controlled,
};
#[path = "../world_objects/mod.rs"]
pub(crate) mod world_objects;
#[path = "../world_save.rs"]
mod world_save;
#[path = "../world_scripts/mod.rs"]
pub(super) mod world_scripts;
pub(crate) use world_scripts::StickyBombInitPosition;
#[path = "../world_tick/mod.rs"]
pub(super) mod world_tick;
pub(crate) use world_tick::FlightTerrainView;
#[cfg(feature = "game_client")]
pub(crate) use world_tick::VisibleShelterHulls;
pub(super) use world_tick::{FrameTravel, StructureAirCache, host_geom_collides, host_object_footprint};
pub(crate) use world_tick::{
    NativeCommandAction, NativeCommandCompletion, NativeTickContinuation, NativeTickProgress,
};

impl GameLogic {
    pub(crate) fn is_scoring_enabled(&self) -> bool {
        self.rules.match_rules.is_scoring_enabled
    }

    pub(crate) fn set_scoring_enabled(&mut self, enabled: bool) {
        self.rules.match_rules.is_scoring_enabled = enabled;
    }

    /// Unique W3D names for objects already spawned on this world.
    pub fn live_drawable_model_names(&self) -> Vec<String> {
        let mut names = std::collections::BTreeSet::new();
        for obj in self.objects.registered_values() {
            let name = obj.current_visual_model_name();
            let name = name.as_str();
            let trimmed = name.trim();
            if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("none") {
                continue;
            }
            names.insert(trimmed.to_string());
        }
        names.into_iter().collect()
    }

    pub fn evaluate_victory_condition(&mut self) -> generals_sim::GameLogicResult<Option<VictoryCondition>> {
        self.evaluate_victory_condition_with_effects(&mut Default::default())
    }

    pub(crate) fn evaluate_victory_condition_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Option<VictoryCondition>> {
        // C++ Player.cpp:2035/3919-3928: m_isPlayerDead is a per-player latched
        // flag owned by Player::killPlayer (with the solo-mission computer
        // resurrection at :2047-2049), never a live object census — a player
        // whose army is momentarily empty stays active until VictoryConditions
        // kills them, and a killed player stays dead. `is_alive` therefore
        // holds that latch already; there is nothing to recompute here.
        let outcome = super::victory_conditions::evaluate_host_victory_with_factory(
            &mut self.scenario.victory.victory_conditions,
            &self.roster.players,
            self.objects.read(),
            self.timing.frame,
            self.rules.match_rules.game_mode,
            &self.definitions.player_setup.player_template_bindings,
            self.definitions.player_setup.player_template_definitions.as_ref(),
            Some(&self.team_factory),
        );
        // C++ VictoryConditions.cpp:196 p->killPlayer() on first defeat frame.
        let pending = self.scenario.victory.victory_conditions.take_pending_kills();
        for player_id in pending {
            // C++ VictoryConditions.cpp:172-196 reveals the defeated player's
            // map before killPlayer callbacks. This is gameplay state owned by
            // this session, independent of script loading or UI notification.
            if self.timing.frame > 1 {
                self.partition_manager.reveal_map_for_player_permanently(
                    &mut crate::lock_or_recover(self.services.world_services.shroud()),
                    player_id,
                );
            }
            self.kill_player_for_victory_with_effects(player_id, effects)?;
        }
        // Publish only after defeat callbacks complete. C++ GameLogic.cpp:3769
        // owns the update; observers must not rerun its player census or kills.
        self.scenario.victory.completed_victory_observation = Some((
            self.rules.match_rules.game_mode,
            VictoryObservation {
                match_over: super::victory_conditions::is_multiplayer_or_skirmish_victory(
                    self.rules.match_rules.game_mode,
                ) && self.scenario.victory.victory_conditions.end_frame().is_some(),
                outcome,
            },
        ));
        Ok(outcome)
    }

    /// Read the last completed update, including a later update returning None.
    /// This is a presentation projection, not C++'s live per-player victory query.
    #[cfg(test)]
    pub(crate) fn current_victory_condition(&self) -> Option<VictoryCondition> {
        self.current_victory_observation().outcome
    }

    /// Match completion and the current outcome are distinct in C++.
    pub(crate) fn current_victory_observation(&self) -> VictoryObservation {
        self.scenario.victory.completed_victory_observation
            .filter(|(mode, _)| *mode == self.rules.match_rules.game_mode)
            .map(|(_, result)| result)
            .unwrap_or_default()
    }

    /// Reset/load must not display a result from the previously observed world.
    pub(crate) fn clear_victory_observation(&mut self) {
        self.scenario.victory.completed_victory_observation = None;
        self.scenario.victory.player_eliminations.clear();
    }

    /// Prepare the runtime-only VictoryConditions subsystem for a replacement
    /// save timeline. C++ has no VictoryConditions Xfer block: engine reset
    /// clears its latch/defeat runtime and the loaded world is evaluated anew.
    /// Preserve the already-admitted rule flags here because this snapshot
    /// format likewise does not own that setup value.
    pub(crate) fn reset_victory_runtime_for_load(&mut self) {
        let victory_type = self.scenario.victory.victory_conditions.victory_type();
        self.scenario.victory.victory_conditions.reset();
        self.scenario.victory.victory_conditions.set_victory_conditions(victory_type);
    }

    pub fn victory_type(&self) -> VictoryType {
        self.scenario.victory.victory_conditions.victory_type()
    }

    pub fn peek_defeat_events(&self) -> &[u32] {
        self.scenario.victory.victory_conditions.peek_defeat_events()
    }

    pub fn take_defeat_events(&mut self) -> Vec<u32> {
        self.scenario.victory.victory_conditions.take_defeat_events()
    }

    pub fn peek_alliance_events(&self) -> &[AllianceNotification] {
        self.scenario.victory.victory_conditions.peek_alliance_events()
    }

    pub fn take_alliance_events(&mut self) -> Vec<AllianceNotification> {
        self.scenario.victory.victory_conditions.take_alliance_events()
    }
}

/// Detailed object information for UI display
#[derive(Debug, Clone)]
pub struct ObjectInfo {
    pub id: ObjectId,
    pub name: String,
    pub team: Team,
    pub object_type: ObjectType,
    pub health: Health,
    pub max_health: f32,
    pub position: Vec3,
    pub is_selected: bool,
    pub is_moving: bool,
    pub is_attacking: bool,
    pub under_construction: bool,
    pub construction_percent: f32,
    pub experience_level: VeterancyLevel,
    pub ai_state: AIState,
    pub can_attack: bool,
    pub can_move: bool,
}

#[derive(Clone)]
struct ShroudVisibilitySnapshot {
    visible_objects: HashSet<u32>,
    explored_objects: HashSet<u32>,
}

#[cfg(test)]
#[path = "../world_tests/mod.rs"]
mod tests;

#[cfg(test)]
mod historic_bonus_owner_tests;

#[cfg(test)]
mod materialization_frame_tests;

#[cfg(test)]
#[path = "../builder_catalog_tests.rs"]
mod builder_catalog_tests;

#[cfg(test)]
#[path = "../world_skirmish_tests.rs"]
mod skirmish_starting_unit_tests;

#[cfg(test)]
pub(in crate::game_logic) mod accepted_projectile_owner_tests;

#[cfg(test)]
mod radius_decal_clock_owner_tests;

#[cfg(test)]
pub(crate) mod pose_owner_tests;

#[cfg(test)]
mod world_read_owner_tests;

#[cfg(test)]
#[path = "../victory_owner_tests.rs"]
mod victory_owner_tests;

#[path = "../radar_owner.rs"]
mod radar_owner;

#[cfg(test)]
#[path = "../containment_audio_owner_tests.rs"]
pub(crate) mod containment_audio_owner_tests;

#[path = "../partition_find_position.rs"]
mod partition_find_position;
