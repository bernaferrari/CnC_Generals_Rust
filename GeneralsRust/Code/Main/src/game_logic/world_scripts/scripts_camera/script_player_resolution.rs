//! Resolve script side names and area aliases from the world running the script.
use super::HostScriptExecutionDriver;
use crate::game_logic::{GameLogic, GameMode, Player};
use game_engine::common::rts::science::{ScienceNameFacts, ScienceType};

impl HostScriptExecutionDriver<'_> {
    pub(super) fn player_script_name(player: &Player) -> &str {
        &player.map_side.map_player_name
    }

    pub(in super::super) fn script_player_id(
        &self,
        token: &str,
        current_player: Option<&str>,
    ) -> Option<u32> {
        use generals_sim::scripting::program::{
            LOCAL_PLAYER, THE_PLAYER, THIS_PLAYER, THIS_PLAYER_ENEMY,
        };
        match token {
            THIS_PLAYER => self.world.authored_script_player_id(current_player?),
            LOCAL_PLAYER => self.world.local_player_id(),
            THIS_PLAYER_ENEMY => {
                let current = self.world.authored_script_player_id(current_player?)?;
                self.world
                    .ai_manager
                    .ai_players
                    .get(&current)
                    .and_then(|ai| ai.enemy_player_id)
                    .filter(|id| self.world.players.contains_key(id))
                    .or_else(|| self.world.first_human_script_enemy())
            }
            // Retain the existing Challenge classification. Campaign metadata
            // ownership is separate from this query's player/geometry owner.
            THE_PLAYER if self.world.is_challenge_session() => self.world.local_player_id(),
            _ => self.world.authored_script_player_id(token),
        }
    }

    /// ScriptEngine.cpp:5779–5807. Defensive placement asks the script's
    /// actual current Player for its enemy, independently of the action's
    /// named receiving Player. Ordinary players have no acquired enemy.
    pub(super) fn supply_build_script_enemy(&mut self, current_player: Option<&str>) -> Option<u32> {
        let current = self.world.authored_script_player_id(current_player?)?;
        self.world.owned_skirmish_script_enemy(current)
    }

    pub(super) fn query_script_player_id(
        &mut self,
        token: &str,
        current_player: Option<&str>,
    ) -> Option<u32> {
        if token == generals_sim::scripting::program::THIS_PLAYER_ENEMY
            && let Some(current) =
                current_player.and_then(|name| self.world.authored_script_player_id(name))
        {
            self.world.query_owned_ai_enemy(current);
        }
        self.script_player_id(token, current_player)
    }

    pub(super) fn query_condition_player_id(
        &mut self,
        token: &str,
        player_mask: u32,
        current_player: Option<&str>,
    ) -> Option<u32> {
        if player_mask == 0 {
            self.query_script_player_id(token, current_player)
        } else if player_mask.is_power_of_two() {
            Some(player_mask.trailing_zeros())
        } else {
            None
        }
    }

    pub(super) fn script_science_source(
        &mut self,
        player: &str,
        player_mask: u32,
        science: &str,
        current_player: Option<&str>,
    ) -> Option<(&Player, &ScienceNameFacts, ScienceType)> {
        // CPP playerFromParam resolves an existing single-player mask before
        // consulting the authored side name.
        let id = self.query_condition_player_id(player, player_mask, current_player)?;
        let player = self.world.get_player(id)?;
        let facts = self
            .world
            .receiving_module_content
            .as_ref()?
            .science_facts_ref();
        Some((player, facts, facts.science(science)?))
    }
}

impl GameLogic {
    pub(in crate::game_logic) fn uses_legacy_script_bindings(&self) -> bool {
        matches!(
            self.game_mode,
            GameMode::Multiplayer | GameMode::Lan | GameMode::Internet | GameMode::Replay
        )
    }

    pub(in super::super) fn owned_skirmish_script_enemy(&mut self, current: u32) -> Option<u32> {
        self.query_owned_ai_enemy(current)
            .filter(|&enemy| self.get_player(enemy).is_some())
            .or_else(|| self.first_human_script_enemy())
    }

    fn first_human_script_enemy(&self) -> Option<u32> {
        use generals_sim::scripting::program::THE_PLAYER;
        self.players
            .values()
            .filter(|player| {
                player.is_human
                    && !(self.is_challenge_session()
                        && player.script_identity() == Some(THE_PLAYER))
            })
            .min_by_key(|player| player.id)
            .map(|player| player.id)
    }

    pub(super) fn has_qualified_script_area(&self, name: &str) -> bool {
        self.host_trigger_world
            .lock()
            .expect("owned player polygon census")
            .trigger_area_by_canonical_name(name)
            .is_some()
    }

    pub(super) fn authored_script_player_id(&self, name: &str) -> Option<u32> {
        // CPP Player::initFromDict stores displayName and playerName
        // separately; PlayerList::findPlayerWithNameKey selects the latter.
        if name.is_empty() {
            return None;
        }
        self.players
            .values()
            .find(|player| player.map_side.map_player_name == name)
            .map(|player| player.id)
    }

    pub(in super::super) fn qualified_script_area(
        &mut self,
        area: &str,
        current_player: Option<&str>,
    ) -> Option<String> {
        let (enemy, perimeter) = match area {
            "[Skirmish]MyInnerPerimeter" => (false, "InnerPerimeter"),
            "[Skirmish]MyOuterPerimeter" => (false, "OuterPerimeter"),
            "[Skirmish]EnemyInnerPerimeter" => (true, "InnerPerimeter"),
            "[Skirmish]EnemyOuterPerimeter" => (true, "OuterPerimeter"),
            _ => return Some(area.into()),
        };
        let current = current_player.and_then(|name| self.authored_script_player_id(name));
        let player = if enemy {
            // ScriptEngine.cpp:5908 uses Player::getCurrentEnemy here.
            // This query can advance the receiving AI's check deadline.
            current.and_then(|id| self.query_owned_ai_enemy(id))
        } else {
            Some(current?)
        };
        let index = player
            .and_then(|id| self.players.get(&id))
            .map(|p| p.start_position + 1);
        Some(format!("{perimeter}{}", index.unwrap_or(-1)))
    }
}
