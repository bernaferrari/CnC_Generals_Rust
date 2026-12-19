// ============================================================================
// MONEY SYSTEM
// ============================================================================

/// Player's money account retained for `crate::economy::EconomyManager`.
#[derive(Debug)]
pub struct Money {
    money: u32,
    player_index: PlayerIndex,
}

impl Money {
    pub fn new(player_index: PlayerIndex, starting_money: u32) -> Self {
        Self {
            money: starting_money,
            player_index,
        }
    }
}
