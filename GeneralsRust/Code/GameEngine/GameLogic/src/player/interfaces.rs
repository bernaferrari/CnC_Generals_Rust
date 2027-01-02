use super::*;

impl Default for Player {
    fn default() -> Self {
        Player::new(0)
    }
}

impl ScienceAccess for Player {
    fn has_science(&self, science: ScienceType) -> bool {
        science != SCIENCE_INVALID && self.sciences.contains(&science)
    }
}
