//! PLAYER INITIALIZATION SYSTEM
//!
//! Complete player initialization from map data based on:
//! - /GeneralsMD/Code/GameEngine/Include/Common/PlayerList.h
//! - /GeneralsMD/Code/GameEngine/Include/Common/PlayerTemplate.h
//! - /GeneralsMD/Code/GameEngine/Source/GameLogic/GameLogic.cpp
//!
//! This module handles creating players from map data, setting colors,
//! resources, alliances, and handicaps.

use game_engine::common::rts::Money;
use game_engine::common::rts::player_template::PlayerTemplate;
use std::collections::HashMap;

/// Maximum number of player slots
pub const MAX_PLAYER_COUNT: usize = game_engine::common::game_common::MAX_PLAYER_COUNT;

/// Default starting money amounts (from C++ PlayerTemplate.ini)
pub const DEFAULT_STARTING_MONEY: u32 = 10000;

/// Player color type (RGBA format)
pub type PlayerColor = u32;

/// Player index type
pub type PlayerIndex = usize;

/// Default player colors (from C++ player templates)
/// Matches colors from PlayerTemplate.ini
pub const DEFAULT_PLAYER_COLORS: [PlayerColor; 8] = [
    0xFFFF0000, // Red
    0xFF0000FF, // Blue
    0xFF00FF00, // Green
    0xFFFFFF00, // Yellow
    0xFFFF8000, // Orange
    0xFF00FFFF, // Cyan
    0xFFFF00FF, // Magenta
    0xFFFFFFFF, // White
];

/// Player relationship types
/// Matches C++ Relationship enum
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayerRelationship {
    Ally,
    Enemy,
    Neutral,
}

/// Player difficulty/handicap level
/// Matches C++ Difficulty enum from GameLogic
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Difficulty {
    Easy,
    Normal,
    Hard,
}

impl Difficulty {
    /// Get resource multiplier for difficulty
    /// Easy players get more resources, Hard players get less
    pub fn get_resource_multiplier(&self) -> f32 {
        match self {
            Difficulty::Easy => 1.5,   // 50% more resources
            Difficulty::Normal => 1.0, // Normal resources
            Difficulty::Hard => 0.75,  // 25% less resources
        }
    }

    /// Get build time multiplier for difficulty
    /// Easy builds faster, Hard builds slower
    pub fn get_build_time_multiplier(&self) -> f32 {
        match self {
            Difficulty::Easy => 0.75,  // 25% faster
            Difficulty::Normal => 1.0, // Normal speed
            Difficulty::Hard => 1.25,  // 25% slower
        }
    }
}

/// Create a player template seeded from defaults, matching C++ PlayerTemplate.ini usage.
pub fn make_player_template(name: &str, side: &str) -> PlayerTemplate {
    let mut template = PlayerTemplate::new(name.to_string());
    template.display_name = name.to_string();
    template.side = side.to_string();
    template.base_side = side.to_string();
    // C++ PlayerTemplate.ini sets PlayableSide = Yes for faction templates.
    // Common default is false to match PlayerTemplate::PlayerTemplate().
    template.playable = true;
    template.preferred_color = DEFAULT_PLAYER_COLORS[0];
    template.starting_money = Money::new_with_amount(DEFAULT_STARTING_MONEY);
    template
}

/// Player instance in a game
/// Matches C++ Player class from Player.h
#[derive(Debug)]
pub struct Player {
    pub index: PlayerIndex,
    pub name: String,
    pub original_name: String,
    pub template: PlayerTemplate,
    pub color: PlayerColor,
    pub night_color: PlayerColor,
    pub current_money: u32,
    pub is_human: bool,
    pub is_ai: bool,
    pub difficulty: Difficulty,
    pub relationships: HashMap<PlayerIndex, PlayerRelationship>,
    pub handicap: f32, // 1.0 = normal, >1.0 = advantage, <1.0 = disadvantage
    pub start_position: Option<(f32, f32, f32)>,
    pub is_defeated: bool,
    pub is_observer: bool,
    pub mp_start_index: i32,
    pub is_preorder: bool,
    pub is_skirmish: bool,
    pub skirmish_difficulty: Option<Difficulty>,
}

impl Player {
    pub fn new(index: PlayerIndex, template: PlayerTemplate, is_human: bool) -> Self {
        let color = if template.preferred_color == 0 {
            DEFAULT_PLAYER_COLORS[0]
        } else {
            template.preferred_color
        };
        let starting_money = template.starting_money.count_money();
        let is_observer = template.is_observer;

        Self {
            index,
            name: template.name.clone(),
            original_name: template.name.clone(),
            template,
            color,
            night_color: color,
            current_money: starting_money,
            is_human,
            is_ai: !is_human,
            difficulty: Difficulty::Normal,
            relationships: HashMap::new(),
            handicap: 1.0,
            start_position: None,
            is_defeated: false,
            is_observer,
            mp_start_index: 0,
            is_preorder: false,
            is_skirmish: false,
            skirmish_difficulty: None,
        }
    }

    /// Set relationship with another player
    pub fn set_relationship(&mut self, other_index: PlayerIndex, relationship: PlayerRelationship) {
        self.relationships.insert(other_index, relationship);
    }

    /// Get relationship with another player
    pub fn get_relationship(&self, other_index: PlayerIndex) -> PlayerRelationship {
        *self
            .relationships
            .get(&other_index)
            .unwrap_or(&PlayerRelationship::Neutral)
    }

    /// Set difficulty/handicap
    pub fn set_difficulty(&mut self, difficulty: Difficulty) {
        self.difficulty = difficulty;

        // Apply difficulty multipliers
        let resource_mult = difficulty.get_resource_multiplier();
        self.current_money =
            (self.template.starting_money.count_money() as f32 * resource_mult) as u32;
    }

    pub fn set_mp_start_index(&mut self, index: i32) {
        self.mp_start_index = index;
    }

    pub fn set_preorder(&mut self, value: bool) {
        self.is_preorder = value;
    }

    pub fn set_skirmish(&mut self, value: bool) {
        self.is_skirmish = value;
    }

    pub fn set_skirmish_difficulty(&mut self, difficulty: Option<Difficulty>) {
        self.skirmish_difficulty = difficulty;
    }

    /// Mark player as defeated
    pub fn set_defeated(&mut self, defeated: bool) {
        self.is_defeated = defeated;
    }

    /// Check if player is still in the game
    pub fn is_active(&self) -> bool {
        !self.is_defeated && !self.is_observer
    }
}

/// Player list manager
/// Matches C++ PlayerList from PlayerList.h
pub struct PlayerList {
    players: Vec<Player>,
    local_player_index: Option<PlayerIndex>,
}

impl PlayerList {
    pub fn new() -> Self {
        Self {
            players: Vec::with_capacity(MAX_PLAYER_COUNT),
            local_player_index: None,
        }
    }

    /// Add a player to the list
    pub fn add_player(&mut self, player: Player) -> PlayerIndex {
        let index = player.index;
        self.players.push(player);
        index
    }

    /// Get player by index
    pub fn get_player(&self, index: PlayerIndex) -> Option<&Player> {
        self.players.iter().find(|p| p.index == index)
    }

    /// Get mutable player by index
    pub fn get_player_mut(&mut self, index: PlayerIndex) -> Option<&mut Player> {
        self.players.iter_mut().find(|p| p.index == index)
    }

    /// Get all players
    pub fn get_all_players(&self) -> &[Player] {
        &self.players
    }

    /// Get all mutable players
    pub fn get_all_players_mut(&mut self) -> &mut [Player] {
        &mut self.players
    }

    /// Set local player index
    pub fn set_local_player(&mut self, index: PlayerIndex) {
        self.local_player_index = Some(index);
    }

    /// Get local player index
    pub fn get_local_player_index(&self) -> Option<PlayerIndex> {
        self.local_player_index
    }

    /// Get local player
    pub fn get_local_player(&self) -> Option<&Player> {
        self.local_player_index.and_then(|idx| self.get_player(idx))
    }

    /// Get number of players
    pub fn len(&self) -> usize {
        self.players.len()
    }

    /// Check if list is empty
    pub fn is_empty(&self) -> bool {
        self.players.is_empty()
    }

    /// Get all AI players
    pub fn get_ai_players(&self) -> Vec<&Player> {
        self.players.iter().filter(|p| p.is_ai).collect()
    }

    /// Clear all players
    pub fn clear(&mut self) {
        self.players.clear();
        self.local_player_index = None;
    }

    /// Initialize team alliances (all players on same team are allies)
    /// Matches C++ logic from PlayerList initialization
    pub fn init_team_alliances(&mut self) {
        // Prefer explicit template relationship directives when available.
        self.init_relationships_from_allies_enemies();
    }

    fn enforce_observer_neutral_relations(&mut self) {
        let player_count = self.players.len();

        for i in 0..player_count {
            for j in 0..player_count {
                if i == j {
                    continue;
                }

                // Observers should not be forced into enemy relationships.
                let either_observer = self.players[i].is_observer || self.players[j].is_observer;
                if either_observer
                    && let Some(player) = self.get_player_mut(i)
                {
                    player.set_relationship(j, PlayerRelationship::Neutral);
                }
            }
        }
    }

    pub fn init_relationships_from_allies_enemies(&mut self) {
        let player_count = self.players.len();

        // C++ PlayerList.cpp:160-200 only overlays named Enemies/Allies.
        // Unmapped pairs stay unset so get_relationship returns Neutral.

        for i in 0..player_count {
            let allies = self.players[i].template.player_allies.clone();
            let enemies = self.players[i].template.player_enemies.clone();

            if !allies.is_empty() {
                for token in allies.split_whitespace() {
                    if let Some(index) = self.find_player_index_by_name(token)
                        && let Some(player) = self.get_player_mut(i)
                    {
                        player.set_relationship(index, PlayerRelationship::Ally);
                    }
                }
            }

            if !enemies.is_empty() {
                for token in enemies.split_whitespace() {
                    if let Some(index) = self.find_player_index_by_name(token)
                        && let Some(player) = self.get_player_mut(i)
                    {
                        player.set_relationship(index, PlayerRelationship::Enemy);
                    }
                }
            }

            let neutral_index = self.get_neutral_player_index();
            if let Some(player) = self.get_player_mut(i) {
                player.set_relationship(i, PlayerRelationship::Ally);
                if let Some(neutral_index) = neutral_index
                    && neutral_index != i
                {
                    player.set_relationship(neutral_index, PlayerRelationship::Neutral);
                }
            }
        }

        self.enforce_observer_neutral_relations();
    }

    fn get_neutral_player_index(&self) -> Option<PlayerIndex> {
        self.players
            .iter()
            .position(|player| player.name.eq_ignore_ascii_case("Neutral"))
    }

    fn find_player_index_by_name(&self, name: &str) -> Option<PlayerIndex> {
        self.players
            .iter()
            .position(|player| player.original_name.eq_ignore_ascii_case(name))
    }
}

impl Default for PlayerList {
    fn default() -> Self {
        Self::new()
    }
}

/// Player initialization helper
/// Handles creating players from map data and templates
pub struct PlayerInitializer;

impl PlayerInitializer {

    /// Initialize players with optional human flags (from SidesList).
    pub fn init_from_map_with_human_flags(
        num_players: usize,
        player_templates: &[PlayerTemplate],
        start_positions: &[(f32, f32, f32)],
        human_flags: Option<&[bool]>,
    ) -> PlayerList {
        let mut player_list = PlayerList::new();

        let player_count = num_players.min(MAX_PLAYER_COUNT);

        for i in 0..player_count {
            // Get template for this player
            let template = player_templates
                .get(i)
                .cloned()
                .unwrap_or_else(|| make_player_template(&format!("Player {}", i + 1), "USA"));

            // Create player (first player is human by default)
            let is_human = human_flags
                .and_then(|flags| flags.get(i).copied())
                .unwrap_or(i == 0);
            let mut player = Player::new(i, template, is_human);

            // Assign color (preferred color if specified, else cycle defaults)
            let preferred = player.template.preferred_color;
            player.color = if preferred != 0 {
                preferred
            } else {
                DEFAULT_PLAYER_COLORS[i % DEFAULT_PLAYER_COLORS.len()]
            };

            // Assign start position if available
            if let Some(&pos) = start_positions.get(i) {
                player.start_position = Some(pos);
            }

            player_list.add_player(player);
        }

        // Set first player as local
        if !player_list.is_empty() {
            player_list.set_local_player(0);
        }

        // Initialize alliances
        player_list.init_team_alliances();

        player_list
    }

}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_difficulty_multipliers() {
        assert_eq!(Difficulty::Easy.get_resource_multiplier(), 1.5);
        assert_eq!(Difficulty::Normal.get_resource_multiplier(), 1.0);
        assert_eq!(Difficulty::Hard.get_resource_multiplier(), 0.75);
    }

    #[test]
    fn test_player_creation() {
        let template = make_player_template("Player 1", "USA");
        let player = Player::new(0, template, true);

        assert_eq!(player.index, 0);
        assert!(player.is_human);
        assert!(!player.is_ai);
        assert_eq!(player.current_money, DEFAULT_STARTING_MONEY);
        assert!(!player.is_defeated);
    }

    #[test]
    fn test_unlisted_relationships_default_neutral() {
        let mut player_list = PlayerList::new();
        player_list.add_player(Player::new(0, make_player_template("USA", "USA"), true));
        player_list.add_player(Player::new(
            1,
            make_player_template("China", "China"),
            false,
        ));
        let mut civilian = make_player_template("Civilian", "Civilian");
        civilian.playable = false;
        player_list.add_player(Player::new(2, civilian, false));

        player_list.init_relationships_from_allies_enemies();

        let usa = player_list.get_player(0).unwrap();
        let china = player_list.get_player(1).unwrap();
        let civ = player_list.get_player(2).unwrap();
        assert_eq!(usa.get_relationship(1), PlayerRelationship::Neutral);
        assert_eq!(usa.get_relationship(2), PlayerRelationship::Neutral);
        assert_eq!(china.get_relationship(0), PlayerRelationship::Neutral);
        assert_eq!(civ.get_relationship(0), PlayerRelationship::Neutral);
        assert_eq!(usa.get_relationship(0), PlayerRelationship::Ally);
    }
}
