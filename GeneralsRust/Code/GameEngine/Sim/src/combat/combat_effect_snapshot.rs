//! Match-owned effects that can straddle a save at any stage of shot delivery.
use super::{
    PendingCombatSnapshot,
    historic_damage::{HistoricDamageHistory, HistoricDamageSnapshot},
    projectile::Projectile,
    projectile_arena::ValidatedLiveProjectileArena,
};
use crate::object::ObjectStatusTypes;
use generals_game_domain::ObjectId;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CombatEffectSnapshot {
    history: HistoricDamageSnapshot,
    flight_statuses: Vec<(ObjectId, u32)>,
    queued_statuses: Vec<Option<u32>>,
}

impl CombatEffectSnapshot {
    pub fn capture(
        history: &HistoricDamageHistory,
        flights: &[Projectile],
        queue: &PendingCombatSnapshot,
    ) -> Self {
        Self {
            history: history.snapshot(),
            flight_statuses: flights
                .iter()
                .filter_map(|shot| {
                    shot.damage_status_type
                        .map(|status| (shot.id, status as u32))
                })
                .collect(),
            queued_statuses: queue.damage_statuses(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.flight_statuses.is_empty()
            && self.history.is_empty()
            && self.queued_statuses.iter().all(Option::is_none)
    }

    pub fn queued_statuses(&self) -> &[Option<u32>] {
        &self.queued_statuses
    }

    pub fn restore_flight_effects(
        &self,
        mut arena: ValidatedLiveProjectileArena,
    ) -> Result<(ValidatedLiveProjectileArena, HistoricDamageHistory), &'static str> {
        if self
            .queued_statuses
            .iter()
            .flatten()
            .any(|&status| ObjectStatusTypes::from_u32(status) as u32 != status)
        {
            return Err("invalid queued damage status");
        }
        for &(id, status) in &self.flight_statuses {
            let value = ObjectStatusTypes::from_u32(status);
            if value as u32 != status || !arena.bind_damage_status(id, value) {
                return Err("invalid or duplicate flight damage status");
            }
        }
        Ok((arena, self.history.restore()?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combat::projectile_arena::LiveProjectileArenaSnapshot;
    use crate::damage::CombatDamage;
    use glam::Vec3;

    #[test]
    fn unknown_duplicate_and_invalid_statuses_reject_the_detached_arena() {
        let id = ObjectId(22);
        let mut shot = Projectile::new(
            id,
            Vec3::ZERO,
            Vec3::X,
            1.,
            CombatDamage::Bullet,
            ObjectId(1),
            None,
        );
        shot.damage_status_type = Some(ObjectStatusTypes::Wet);
        let mut snapshot = CombatEffectSnapshot::capture(
            &Default::default(),
            &[shot.clone()],
            &Default::default(),
        );
        shot.damage_status_type = None;
        let arena = || {
            LiveProjectileArenaSnapshot {
                projectiles: vec![shot.clone()],
                ..Default::default()
            }
            .validate()
            .unwrap()
        };
        assert!(snapshot.restore_flight_effects(arena()).is_ok());
        snapshot.flight_statuses.push(snapshot.flight_statuses[0]);
        assert!(snapshot.restore_flight_effects(arena()).is_err());
        snapshot.flight_statuses = vec![(ObjectId(99), 1)];
        assert!(snapshot.restore_flight_effects(arena()).is_err());
        snapshot.flight_statuses = vec![(id, u32::MAX)];
        assert!(snapshot.restore_flight_effects(arena()).is_err());
        snapshot.flight_statuses.clear();
        snapshot.queued_statuses = vec![Some(u32::MAX)];
        assert!(snapshot.restore_flight_effects(arena()).is_err());
    }
}
