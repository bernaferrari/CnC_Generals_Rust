//! Player Money System for Special Powers
//!
//! Manages player money/resources and cost handling for special power activation.
//! Matches C++ Player class money management.

use crate::common::*;
use std::collections::HashMap;

/// Player money/resource tracker
#[derive(Debug, Clone)]
pub struct PlayerMoney {
    /// Player ID
    pub player_id: ObjectID,
    /// Current money amount
    pub current_money: Int,
    /// Total money earned (for statistics)
    pub total_earned: Int,
    /// Total money spent (for statistics)
    pub total_spent: Int,
    /// Money income rate per second
    pub income_rate: Real,
}

impl PlayerMoney {
    /// Get current money amount
    pub fn get_money(&self) -> Int {
        self.current_money
    }

    /// Check if player can afford cost
    /// Matches C++ Player::canAfford(int cost)
    pub fn can_afford(&self, cost: Int) -> bool {
        self.current_money >= cost
    }

    /// Add money to player
    /// Matches C++ Player::addMoney(int amount)
    pub fn add_money(&mut self, amount: Int) {
        self.current_money += amount;
        self.total_earned += amount;
        log::debug!(
            "Player {} received ${}, now has ${}",
            self.player_id,
            amount,
            self.current_money
        );
    }
}

/// Money transaction record (for logging/debugging)
#[derive(Debug, Clone)]
pub struct MoneyTransaction {
    pub player_id: ObjectID,
    pub amount: Int,
    pub transaction_type: TransactionType,
    pub description: AsciiString,
    pub frame: UnsignedInt,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransactionType {
    Income,
    Expense,
    Bounty,
    Hack,
}


/// Manager for all player money systems
#[derive(Debug)]
pub struct PlayerMoneyManager {
    players: HashMap<ObjectID, PlayerMoney>,
    transaction_log: Vec<MoneyTransaction>,
    log_enabled: bool,
}

impl PlayerMoneyManager {
    pub fn new() -> Self {
        Self {
            players: HashMap::new(),
            transaction_log: Vec::new(),
            log_enabled: false,
        }
    }

    /// Get player's current money
    pub fn get_money(&self, player_id: ObjectID) -> Int {
        self.players
            .get(&player_id)
            .map(|p| p.get_money())
            .unwrap_or(0)
    }

    /// Transfer money between players (for Cash Hack power)
    pub fn transfer_money(
        &mut self,
        from_player: ObjectID,
        to_player: ObjectID,
        amount: Int,
        current_frame: UnsignedInt,
    ) -> bool {
        // Check if source has enough money
        let can_transfer = self
            .players
            .get(&from_player)
            .map(|p| p.can_afford(amount))
            .unwrap_or(false);

        if !can_transfer {
            return false;
        }

        // Deduct from source
        if let Some(source) = self.players.get_mut(&from_player) {
            source.current_money -= amount;
            source.total_spent += amount;
        }

        // Add to target
        if let Some(target) = self.players.get_mut(&to_player) {
            target.add_money(amount);
        }

        if self.log_enabled {
            self.transaction_log.push(MoneyTransaction {
                player_id: to_player,
                amount,
                transaction_type: TransactionType::Hack,
                description: format!("Stolen from player {}", from_player).into(),
                frame: current_frame,
            });
        }

        log::info!(
            "Transferred ${} from player {} to player {}",
            amount,
            from_player,
            to_player
        );

        true
    }
}

impl Default for PlayerMoneyManager {
    fn default() -> Self {
        Self::new()
    }
}

pub fn initialize_player_money() {}

pub fn get_player_money_manager() -> Option<
    game_engine::common::owned_lock::ProjectedRwLock<
        crate::system::engine_stores::SpecialPowerStores,
        PlayerMoneyManager,
    >,
> {
    Some(crate::system::engine_stores::active_services().player_money())
}
