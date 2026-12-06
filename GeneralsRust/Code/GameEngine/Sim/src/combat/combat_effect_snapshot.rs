//! Match-owned effects that can straddle a save at any stage of shot delivery.
use super::{
    PendingCombatSnapshot,
    historic_damage::{HistoricDamageHistory, HistoricDamageSnapshot},
};
use crate::object::ObjectStatusTypes;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CombatEffectSnapshot {
    history: HistoricDamageSnapshot,
    queued_statuses: Vec<Option<u32>>,
}

impl CombatEffectSnapshot {
    pub fn capture(history: &HistoricDamageHistory, queue: &PendingCombatSnapshot) -> Self {
        Self {
            history: history.snapshot(),
            queued_statuses: queue.damage_statuses(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.history.is_empty() && self.queued_statuses.iter().all(Option::is_none)
    }

    pub fn queued_statuses(&self) -> &[Option<u32>] {
        &self.queued_statuses
    }

    pub fn restore_history(&self) -> Result<HistoricDamageHistory, &'static str> {
        if self
            .queued_statuses
            .iter()
            .flatten()
            .any(|&status| ObjectStatusTypes::from_u32(status) as u32 != status)
        {
            return Err("invalid queued damage status");
        }
        self.history.restore()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_queued_damage_status_rejects_combat_effects() {
        let mut snapshot = CombatEffectSnapshot::capture(&Default::default(), &Default::default());
        assert!(snapshot.restore_history().is_ok());
        snapshot.queued_statuses = vec![Some(u32::MAX)];
        assert!(snapshot.restore_history().is_err());
    }
}
