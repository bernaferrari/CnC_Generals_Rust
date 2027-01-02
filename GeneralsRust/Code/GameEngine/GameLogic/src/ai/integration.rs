//! AI Integration Module
//!
//! This module provides the integration layer between the enhanced AI systems
//! and the existing GameLogic framework, ensuring seamless interoperation
//! between modern Rust AI components and legacy systems.
//!
//! Author: Created by Claude for AI system integration

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, RwLock};

use crate::common::ObjectID;
use crate::common::types::{Coord3D, Real};
use crate::player::GameDifficulty;

use super::AiError;

/// Minimal no-op stub replacing the deleted `ai_player::AIPlayer`.
#[derive(Debug)]
pub(crate) struct AIPlayer {
    player_id: u32,
    difficulty: GameDifficulty,
    skillset_selector: i32,
    team_seconds: Real,
    team_delay: u32,
    build_delay: u32,
    structures_to_repair: [Option<ObjectID>; 2],
    structures_in_queue: i32,
}

impl AIPlayer {

    pub(crate) fn new_map(&mut self) {}

    pub(crate) fn get_ai_difficulty(&self) -> GameDifficulty {
        self.difficulty
    }

    pub(crate) fn build_ai_base_defense(&mut self, _flank: bool) -> Result<(), AiError> {
        Ok(())
    }

    pub(crate) fn build_ai_base_defense_structure(
        &mut self,
        _structure_name: &str,
        _flank: bool,
    ) -> Result<(), AiError> {
        Ok(())
    }

    pub(crate) fn build_specific_ai_building(&mut self, _building_name: &str) -> Result<(), AiError> {
        Ok(())
    }

    pub(crate) fn build_specific_ai_team(
        &mut self,
        _team_name: &str,
        _priority_build: bool,
    ) -> Result<(), AiError> {
        Ok(())
    }

    pub(crate) fn recruit_specific_ai_team(
        &mut self,
        _team_name: &str,
        _recruit_radius: Real,
    ) -> Result<(), AiError> {
        Ok(())
    }

    pub(crate) fn build_by_supplies(
        &mut self,
        _minimum_cash: i32,
        _building_name: &str,
    ) -> Result<(), AiError> {
        Ok(())
    }

    pub(crate) fn build_upgrade(&mut self, _upgrade_name: &str) -> Result<(), AiError> {
        Ok(())
    }

    pub(crate) fn build_specific_building_nearest_team(
        &mut self,
        _thing_name: &str,
        _team_name: &str,
    ) -> Result<(), AiError> {
        Ok(())
    }

    pub(crate) fn calc_closest_construction_zone_near_base(
        &self,
        _template_name: &str,
    ) -> Result<Option<Coord3D>, AiError> {
        Ok(None)
    }

    pub(crate) fn ai_pre_team_destroy(&mut self, _deleted: &Arc<RwLock<crate::team::Team>>) {}
}

/// Minimal no-op stub replacing the deleted `skirmish_player::AISkirmishPlayer`.
#[derive(Debug)]
pub(crate) struct AISkirmishPlayer {
    base: AIPlayer,
}

impl AISkirmishPlayer {

    pub(crate) fn new_map(&mut self) {}

    pub(crate) fn get_ai_difficulty(&self) -> GameDifficulty {
        self.base.get_ai_difficulty()
    }

    pub(crate) fn build_base_defense(&mut self, _flank: bool) -> Result<(), AiError> {
        Ok(())
    }

    pub(crate) fn build_base_defense_structure(
        &mut self,
        _structure_name: &str,
        _flank: bool,
    ) -> Result<(), AiError> {
        Ok(())
    }

    pub(crate) fn build_specific_building(&mut self, _building_name: &str) -> Result<(), AiError> {
        Ok(())
    }

    pub(crate) fn build_specific_ai_team_by_name(&mut self, _team_name: &str, _priority_build: bool) {}

    pub(crate) fn recruit_specific_ai_team_by_name(&mut self, _team_name: &str, _recruit_radius: f32) {}

    pub(crate) fn build_by_supplies(
        &mut self,
        _minimum_cash: i32,
        _building_name: &str,
    ) -> Result<(), AiError> {
        Ok(())
    }

    pub(crate) fn build_upgrade(&mut self, _upgrade_name: &str) -> Result<(), AiError> {
        Ok(())
    }

    pub(crate) fn build_specific_building_nearest_team(
        &mut self,
        _thing_name: &str,
        _team_name: &str,
    ) -> Result<(), AiError> {
        Ok(())
    }

    pub(crate) fn get_ai_enemy(&mut self) -> Option<Arc<RwLock<crate::player::Player>>> {
        None
    }

    pub(crate) fn calc_closest_construction_zone_near_base(
        &self,
        _template_name: &str,
    ) -> Result<Option<Coord3D>, AiError> {
        Ok(None)
    }

    pub(crate) fn ai_pre_team_destroy(&mut self, _deleted: &Arc<RwLock<crate::team::Team>>) {}
}

pub(crate) enum IntegratedAiPlayer {
    Standard(AIPlayer),
    Skirmish(AISkirmishPlayer),
}

impl IntegratedAiPlayer {

    pub(crate) fn build_base_defense(&mut self, flank: bool) -> Result<(), AiError> {
        match self {
            IntegratedAiPlayer::Standard(player) => player.build_ai_base_defense(flank),
            IntegratedAiPlayer::Skirmish(player) => player.build_base_defense(flank),
        }
    }

    pub(crate) fn build_base_defense_structure(
        &mut self,
        structure_name: &str,
        flank: bool,
    ) -> Result<(), AiError> {
        match self {
            IntegratedAiPlayer::Standard(player) => {
                player.build_ai_base_defense_structure(structure_name, flank)
            }
            IntegratedAiPlayer::Skirmish(player) => {
                player.build_base_defense_structure(structure_name, flank)
            }
        }
    }

    pub(crate) fn build_specific_building(&mut self, building_name: &str) -> Result<(), AiError> {
        match self {
            IntegratedAiPlayer::Standard(player) => {
                player.build_specific_ai_building(building_name)
            }
            IntegratedAiPlayer::Skirmish(player) => player.build_specific_building(building_name),
        }
    }

    pub(crate) fn build_specific_ai_team(
        &mut self,
        team_name: &str,
        priority_build: bool,
    ) -> Result<(), AiError> {
        match self {
            IntegratedAiPlayer::Standard(player) => {
                player.build_specific_ai_team(team_name, priority_build)
            }
            IntegratedAiPlayer::Skirmish(player) => {
                player.build_specific_ai_team_by_name(team_name, priority_build);
                Ok(())
            }
        }
    }

    pub(crate) fn recruit_specific_ai_team(
        &mut self,
        team_name: &str,
        recruit_radius: Real,
    ) -> Result<(), AiError> {
        match self {
            IntegratedAiPlayer::Standard(player) => {
                player.recruit_specific_ai_team(team_name, recruit_radius)
            }
            IntegratedAiPlayer::Skirmish(player) => {
                player.recruit_specific_ai_team_by_name(team_name, recruit_radius);
                Ok(())
            }
        }
    }

    pub(crate) fn build_by_supplies(
        &mut self,
        minimum_cash: i32,
        building_name: &str,
    ) -> Result<(), AiError> {
        match self {
            IntegratedAiPlayer::Standard(player) => {
                player.build_by_supplies(minimum_cash, building_name)
            }
            IntegratedAiPlayer::Skirmish(player) => {
                player.build_by_supplies(minimum_cash, building_name)
            }
        }
    }

    pub(crate) fn build_upgrade(&mut self, upgrade_name: &str) -> Result<(), AiError> {
        match self {
            IntegratedAiPlayer::Standard(player) => player.build_upgrade(upgrade_name),
            IntegratedAiPlayer::Skirmish(player) => player.build_upgrade(upgrade_name),
        }
    }

    pub(crate) fn new_map(&mut self) {
        match self {
            IntegratedAiPlayer::Standard(player) => player.new_map(),
            IntegratedAiPlayer::Skirmish(player) => player.new_map(),
        }
    }

    pub(crate) fn is_skirmish_ai(&self) -> bool {
        matches!(self, IntegratedAiPlayer::Skirmish(_))
    }

    pub(crate) fn get_ai_difficulty(&self) -> GameDifficulty {
        match self {
            IntegratedAiPlayer::Standard(player) => player.get_ai_difficulty(),
            IntegratedAiPlayer::Skirmish(player) => player.get_ai_difficulty(),
        }
    }

    pub(crate) fn get_ai_enemy_index(&mut self) -> Option<i32> {
        match self {
            IntegratedAiPlayer::Standard(_) => None,
            IntegratedAiPlayer::Skirmish(player) => player
                .get_ai_enemy()
                .and_then(|arc| arc.read().ok().map(|guard| guard.get_player_index())),
        }
    }

    pub(crate) fn build_specific_building_nearest_team(
        &mut self,
        thing_name: &str,
        team_id: i32,
    ) -> Result<(), AiError> {
        let team_name = team_id.to_string();
        match self {
            IntegratedAiPlayer::Standard(player) => {
                player.build_specific_building_nearest_team(thing_name, &team_name)
            }
            IntegratedAiPlayer::Skirmish(player) => {
                player.build_specific_building_nearest_team(thing_name, &team_name)
            }
        }
    }

    pub(crate) fn calc_closest_construction_zone(&self, template_name: &str) -> Option<Coord3D> {
        match self {
            IntegratedAiPlayer::Standard(player) => player
                .calc_closest_construction_zone_near_base(template_name)
                .ok()
                .flatten(),
            IntegratedAiPlayer::Skirmish(player) => player
                .calc_closest_construction_zone_near_base(template_name)
                .ok()
                .flatten(),
        }
    }
}

/// Per-player AI controllers (C++ `Player::m_ai`) plus the Common
/// `AIPlayerInterface` bridges handed to `Player::set_ai`.
pub(crate) struct AiIntegrationManager {
    /// AI players by player ID (C++-faithful player controllers)
    ai_players: BTreeMap<u32, IntegratedAiPlayer>,
    /// Common `AIPlayerInterface` handles kept alive for Player::set_ai.
    player_interfaces: HashMap<u32, Arc<AiPlayerBridge>>,
}

impl AiIntegrationManager {
    pub(crate) fn new() -> Self {
        Self {
            ai_players: BTreeMap::new(),
            player_interfaces: HashMap::new(),
        }
    }

    fn with_player_mut<R>(
        &mut self,
        player_id: u32,
        f: impl FnOnce(&mut IntegratedAiPlayer) -> R,
    ) -> Option<R> {
        self.ai_players.get_mut(&player_id).map(f)
    }

    fn with_player<R>(
        &self,
        player_id: u32,
        f: impl FnOnce(&IntegratedAiPlayer) -> R,
    ) -> Option<R> {
        self.ai_players.get(&player_id).map(f)
    }

    pub(crate) fn with_ai_player_mut<F, R>(&mut self, player_id: u32, f: F) -> Option<R>
    where
        F: FnOnce(&mut IntegratedAiPlayer) -> R,
    {
        let ai_player = self.ai_players.get_mut(&player_id)?;
        Some(f(ai_player))
    }

    // Internal helper methods

    // Helper methods removed - functionality moved to public interface
}

impl Default for AiIntegrationManager {
    fn default() -> Self {
        Self::new()
    }
}

/// The published world's AI integration slot.
fn ai_integration_slot() -> Arc<RwLock<Option<AiIntegrationManager>>> {
    Arc::clone(&crate::system::engine_stores::active_services().logic_managers().ai_integration)
}

/// Replace the singleton for isolated legacy construction-callback fixtures.
#[cfg(test)]
pub(crate) fn replace_ai_integration_for_world_boundary(
    next: Option<AiIntegrationManager>,
) -> Option<AiIntegrationManager> {
    let slot = ai_integration_slot();
    let mut manager = crate::write_or_recover(&slot);
    std::mem::replace(&mut *manager, next)
}

/// Get reference to global AI integration manager
pub(crate) fn with_ai_integration<F, R>(f: F) -> Option<R>
where
    F: FnOnce(&AiIntegrationManager) -> R,
{
    crate::read_or_recover(&ai_integration_slot()).as_ref().map(f)
}

/// Get mutable reference to global AI integration manager
pub(crate) fn with_ai_integration_mut<F, R>(f: F) -> Option<R>
where
    F: FnOnce(&mut AiIntegrationManager) -> R,
{
    crate::write_or_recover(&ai_integration_slot()).as_mut().map(f)
}

/// Handle that implements Common `AIPlayerInterface` by forwarding into the
/// live GameLogic AI player owned by `AiIntegrationManager`.
#[derive(Debug)]
pub(crate) struct AiPlayerBridge {
    player_id: u32,
}

fn to_common_difficulty(
    difficulty: GameDifficulty,
) -> game_engine::common::rts::player::GameDifficulty {
    use game_engine::common::rts::player::GameDifficulty as CommonDifficulty;
    match difficulty {
        GameDifficulty::Easy => CommonDifficulty::Easy,
        GameDifficulty::Normal => CommonDifficulty::Normal,
        GameDifficulty::Hard => CommonDifficulty::Hard,
    }
}

impl game_engine::common::rts::player::AIPlayerInterface for AiPlayerBridge {
    fn new_map(&self) {
        let _ = with_ai_integration_mut(|mgr| {
            mgr.with_player_mut(self.player_id, |player| player.new_map())
        });
    }

    fn is_skirmish_ai(&self) -> bool {
        with_ai_integration(|mgr| {
            mgr.with_player(self.player_id, |player| player.is_skirmish_ai())
                .unwrap_or(false)
        })
        .unwrap_or(false)
    }

    fn get_ai_enemy(&self) -> Option<i32> {
        with_ai_integration_mut(|mgr| {
            mgr.with_player_mut(self.player_id, |player| player.get_ai_enemy_index())
                .flatten()
        })
        .flatten()
    }

    fn get_ai_difficulty(&self) -> game_engine::common::rts::player::GameDifficulty {
        with_ai_integration(|mgr| {
            mgr.with_player(self.player_id, |player| {
                to_common_difficulty(player.get_ai_difficulty())
            })
            .unwrap_or(game_engine::common::rts::player::GameDifficulty::Normal)
        })
        .unwrap_or(game_engine::common::rts::player::GameDifficulty::Normal)
    }

    fn build_specific_ai_team(&self, team_name: &str, priority: bool) {
        let _ = with_ai_integration_mut(|mgr| {
            mgr.with_player_mut(self.player_id, |player| {
                let _ = player.build_specific_ai_team(team_name, priority);
            })
        });
    }

    fn build_ai_base_defense(&self, flank: bool) {
        let _ = with_ai_integration_mut(|mgr| {
            mgr.with_player_mut(self.player_id, |player| {
                let _ = player.build_base_defense(flank);
            })
        });
    }

    fn build_ai_base_defense_structure(&self, thing_name: &str, flank: bool) {
        let _ = with_ai_integration_mut(|mgr| {
            mgr.with_player_mut(self.player_id, |player| {
                let _ = player.build_base_defense_structure(thing_name, flank);
            })
        });
    }

    fn build_specific_ai_building(&self, thing_name: &str) {
        let _ = with_ai_integration_mut(|mgr| {
            mgr.with_player_mut(self.player_id, |player| {
                let _ = player.build_specific_building(thing_name);
            })
        });
    }

    fn build_by_supplies(&self, minimum_cash: i32, thing_name: &str) {
        let _ = with_ai_integration_mut(|mgr| {
            mgr.with_player_mut(self.player_id, |player| {
                let _ = player.build_by_supplies(minimum_cash, thing_name);
            })
        });
    }

    fn build_specific_building_nearest_team(&self, thing_name: &str, team_id: i32) {
        let _ = with_ai_integration_mut(|mgr| {
            mgr.with_player_mut(self.player_id, |player| {
                let _ = player.build_specific_building_nearest_team(thing_name, team_id);
            })
        });
    }

    fn build_upgrade(&self, upgrade_name: &str) {
        let _ = with_ai_integration_mut(|mgr| {
            mgr.with_player_mut(self.player_id, |player| {
                let _ = player.build_upgrade(upgrade_name);
            })
        });
    }

    fn recruit_specific_ai_team(&self, team_name: &str, recruit_radius: f32) {
        let _ = with_ai_integration_mut(|mgr| {
            mgr.with_player_mut(self.player_id, |player| {
                let _ = player.recruit_specific_ai_team(team_name, recruit_radius);
            })
        });
    }

    fn calc_closest_construction_zone(
        &self,
        template_name: &str,
    ) -> Option<game_engine::common::rts::player::Coord3D> {
        with_ai_integration(|mgr| {
            mgr.with_player(self.player_id, |player| {
                player
                    .calc_closest_construction_zone(template_name)
                    .map(|p| game_engine::common::rts::player::Coord3D {
                        x: p.x,
                        y: p.y,
                        z: p.z,
                    })
            })
            .flatten()
        })
        .flatten()
    }
}

