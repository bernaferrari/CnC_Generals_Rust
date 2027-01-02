use super::*;

impl Player {

    pub fn apply_handicap_from_dict(&mut self, dict: &crate::common::Dict) {
        self.handicap.read_from_dict(dict);
    }

    pub fn get_money_mut(&mut self) -> PlayerMoneyMut<'_> {
        PlayerMoneyMut::new(self)
    }

    pub fn get_energy(&self) -> &PlayerEnergy {
        &self.energy
    }

    pub(crate) fn get_player_type(&self) -> PlayerType {
        self.player_type
    }

    pub fn set_player_type(&mut self, player_type: PlayerType, skirmish: Bool) {
        self.player_type = player_type;
        self.is_skirmish_ai = match player_type {
            PlayerType::Computer => skirmish,
            _ => false,
        };
    }

    pub fn get_player_index(&self) -> PlayerIndex {
        self.player_index
    }

    pub(crate) fn get_player_difficulty(&self) -> GameDifficulty {
        self.difficulty
    }

    pub fn set_difficulty(&mut self, difficulty: GameDifficulty) {
        self.difficulty = difficulty;
    }

    /// Check if player has the given science
    pub(crate) fn has_science(&self, science: ScienceType) -> Bool {
        science != SCIENCE_INVALID && self.sciences.contains(&science)
    }

    /// Check if science is disabled
    pub fn is_science_disabled(&self, science: ScienceType) -> Bool {
        science != SCIENCE_INVALID && self.sciences_disabled.contains(&science)
    }

    /// Check if science is hidden
    pub fn is_science_hidden(&self, science: ScienceType) -> Bool {
        science != SCIENCE_INVALID && self.sciences_hidden.contains(&science)
    }

    pub(crate) fn is_player_active(&self) -> Bool {
        !self.is_player_dead && !self.is_observer
    }
}
