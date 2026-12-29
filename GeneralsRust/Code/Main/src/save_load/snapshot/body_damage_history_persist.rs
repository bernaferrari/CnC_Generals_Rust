//! ActiveBody's retained damage history and once-only kill XP receipt.
use crate::game_logic::{Object, ObjectId, combat::DamageType};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(super) struct ObjectBodySnapshot {
    pub(super) source_id: Option<ObjectId>,
    pub(super) timestamp: Option<u32>,
    pub(super) previous_health: f32,
    pub(super) damage_state: u8,
    pub(super) initial_health: f32,
    /// Enhanced damage history for the +X, -X, +Z and -Z walls, in hit-point units.
    #[serde(default)]
    section_damage: [f32; 4],
    pub(super) kill_experience_awarded: bool,
    pub(super) next_fx_time: u32,
    pub(super) last_fx: Option<DamageType>,
    last_damage_type: Option<DamageType>,
    last_damage_cleared: bool,
}

impl ObjectBodySnapshot {
    pub(super) fn capture(object: &Object) -> Self {
        let ledger = &object.active_body_ledger;
        Self {
            source_id: object.condition.damage.last_damage_source,
            timestamp: ledger.last_damage_timestamp,
            previous_health: ledger.previous_health,
            damage_state: ledger.body_damage_state.ordinal(),
            initial_health: ledger.initial_health,
            section_damage: object.condition.damage.section_damage,
            kill_experience_awarded: ledger.kill_experience_awarded,
            next_fx_time: ledger.next_damage_fx_time,
            last_fx: ledger.last_damage_fx_done,
            last_damage_type: ledger.last_damage_info_type,
            last_damage_cleared: ledger.last_damage_cleared,
        }
    }

    pub(super) fn validate(&self) -> SaveLoadResult<()> {
        // C++ retains the source ID even if that attacker has since left the world.
        // Authored InitialHealth can be negative before regular damage clamping.
        if self.source_id == Some(ObjectId(0))
            || !self.previous_health.is_finite()
            || self.damage_state > 3
            || !self.initial_health.is_finite()
            || self
                .section_damage
                .iter()
                .any(|&hp| !hp.is_finite() || hp < 0.0)
        {
            return Err(SaveLoadError::Corrupted(
                "invalid saved body history".into(),
            ));
        }
        Ok(())
    }

    pub(super) fn apply(&self, object: &mut Object) {
        object.condition.damage.last_damage_source = self.source_id;
        object.active_body_ledger.last_damage_cleared = self.last_damage_cleared;
        object.active_body_ledger.last_damage_timestamp = self.timestamp;
        object.active_body_ledger.last_damage_info_type = self.last_damage_type;
        object.active_body_ledger.previous_health = self.previous_health;
        object.active_body_ledger.initial_health = self.initial_health;
        object.condition.damage.section_damage = self.section_damage;
        object.active_body_ledger.kill_experience_awarded = self.kill_experience_awarded;
        object.restore_body_observation(Some(generals_sim::object::BodyDamageType::from_ordinal(
            self.damage_state,
        )));
    }
}

#[cfg(test)]
#[path = "body_damage_history_persist/tests.rs"]
mod tests;
