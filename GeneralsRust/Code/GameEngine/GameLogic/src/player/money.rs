use super::*;

/// Player money/resource management (matching C++ Money class)
#[derive(Debug, Clone)]
pub struct PlayerMoney {
    pub(super) amount: Int,
}

impl PlayerMoney {
    pub(crate) fn new(player_index: PlayerIndex) -> Self {
        Self {
            amount: 0,
        }
    }

    /// Set money to an exact amount (matching C++ Player::setMoney)
    pub(crate) fn set_money(&mut self, amount: Int) {
        self.amount = amount;
    }
}

/// Money operations execute through the player that owns both cash and statistics.
/// This borrow cannot escape as mutable cash storage or rediscover its owner.
pub struct PlayerMoneyMut<'a> {
    player: &'a mut Player,
}

impl<'a> PlayerMoneyMut<'a> {
    pub(super) fn new(player: &'a mut Player) -> Self {
        Self {
            player,
        }
    }

    /// Existing direct setter interface; no sound or income callback.
    pub fn deposit_money(&mut self, amount: Int) {
        self.player.money.amount = self.player.money.amount.saturating_add(amount);
    }
}

impl std::ops::Deref for PlayerMoneyMut<'_> {
    type Target = PlayerMoney;
    fn deref(&self) -> &Self::Target {
        &self.player.money
    }
}
