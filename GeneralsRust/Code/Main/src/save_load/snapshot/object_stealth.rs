//! Save the Object's stealth capability and its StealthUpdate continuation.

use crate::game_logic::Object;
use crate::save_load::{SaveLoadError, SaveLoadResult};
use generals_sim::object::stealth_update::StealthUpdateRuntime;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct ObjectStealthSnapshot {
    /// Object::xfer persists CAN_STEALTH independently of StealthUpdate.
    pub can_stealth: bool,
    pub awake: bool,
    pub runtime: StealthUpdateRuntime,
}

impl ObjectStealthSnapshot {
    pub(super) fn capture(object: &Object) -> SaveLoadResult<Self> {
        let saved = Self {
            can_stealth: object.sensors.concealment.innate_stealth,
            awake: object.sensors.concealment.stealth_update_awake,
            runtime: object.sensors.stealth_update.saved_state(),
        };
        saved.validate()?;
        Ok(saved)
    }

    pub(super) fn validate(&self) -> SaveLoadResult<()> {
        if !self.runtime.pulse_phase_rate.is_finite() || !self.runtime.pulse_phase.is_finite() {
            return Err(SaveLoadError::Corrupted(
                "invalid StealthUpdate pulse phase".into(),
            ));
        }
        Ok(())
    }

    /// Overlay grant, scheduler, and pulse state after restore installs upgrades.
    pub(super) fn apply(self, object: &mut Object) {
        object.sensors.concealment.innate_stealth = self.can_stealth;
        object.sensors.concealment.stealth_update_awake = self.awake;
        object.sensors.stealth_update = self.runtime.saved_state();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{GameLogic, Player, Team, ThingTemplate};
    use glam::Vec3;

    #[test]
    fn snapshot_round_trips_temporary_stealth_grant() {
        let mut source = GameLogic::new();
        source.definitions.templates.insert(
            "GLAInfantryWorker".to_string(),
            ThingTemplate::new("GLAInfantryWorker"),
        );
        source.add_player(Player::new(0, Team::GLA, "GLA", true));
        let id = source
            .create_object("GLAInfantryWorker", Team::GLA, Vec3::new(6.0, 0.0, 4.0))
            .expect("worker");
        {
            let object = source.host_object_mut(id).expect("worker obj");
            object.sensors.stealth_update.frames_granted = 600;
        }

        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        assert_eq!(snapshot.objects[&id].stealth.runtime.frames_granted, 600);

        let mut restored = GameLogic::new();
        restored.add_player(Player::new(0, Team::GLA, "GLA", true));
        restored.definitions.templates = source.definitions.templates.clone();
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");

        let loaded = restored.host_object(id).expect("restored worker");
        assert_eq!(loaded.sensors.stealth_update.frames_granted, 600);
    }

    #[test]
    fn snapshot_preserves_capability_independently_of_visible_stealth_and_template() {
        use crate::game_logic::object::StealthUpdateData;

        let mut source = GameLogic::new();
        let mut innate = ThingTemplate::new("Innate");
        innate.stealth.stealth_update = Some(StealthUpdateData {
            innate_stealth: true,
            ..Default::default()
        });
        source.definitions.templates.insert("Innate".into(), innate);
        let mut special = ThingTemplate::new("Granted");
        special.stealth.stealth_update = Some(StealthUpdateData {
            innate_stealth: false,
            granted_by_special_power: true,
            ..Default::default()
        });
        source.definitions.templates.insert("Granted".into(), special);
        source.add_player(Player::new(0, Team::GLA, "GLA", true));
        let revoked = source
            .create_object("Innate", Team::GLA, Vec3::ZERO)
            .unwrap();
        let granted = source
            .create_object("Granted", Team::GLA, Vec3::ZERO)
            .unwrap();
        let sleeping = source
            .create_object("Granted", Team::GLA, Vec3::ZERO)
            .unwrap();
        source
            .host_object_mut(revoked)
            .unwrap()
            .revoke_grant_stealth();
        let object = source.host_object_mut(granted).unwrap();
        object.apply_grant_stealth(0);
        object.set_status_stealthed(false);
        object.sensors.stealth_update.frames_granted = 2;
        object.sensors.stealth_update.pulse_phase = 1.25;

        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).unwrap();
        let mut restored = GameLogic::new();
        restored.definitions.templates = source.definitions.templates.clone();
        restored.add_player(Player::new(0, Team::GLA, "GLA", true));
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .unwrap();

        let object = restored.host_object(revoked).unwrap();
        assert!(
            !object.sensors.concealment.innate_stealth,
            "revocation overrides innate constructor"
        );
        assert!(!object.sensors.stealth_update.enabled);
        let object = restored.host_object(granted).unwrap();
        assert!(object.sensors.concealment.innate_stealth, "grant survives while revealed");
        assert!(object.sensors.stealth_update.enabled);
        assert!(object.sensors.concealment.stealth_update_awake);
        assert!(!object.status.stealthed);
        assert_eq!(object.sensors.stealth_update.frames_granted, 2);
        assert_eq!(object.sensors.stealth_update.pulse_phase, 1.25);
        let object = restored.host_object(sleeping).unwrap();
        assert!(object.sensors.stealth_update.enabled);
        assert!(!object.sensors.concealment.stealth_update_awake);
        assert!(!object.sensors.concealment.innate_stealth);

        restored.timing.frame += 1;
        restored.update_stealth_and_detection().unwrap();
        let object = restored.host_object(granted).unwrap();
        assert_eq!(object.sensors.stealth_update.frames_granted, 1);
        assert!(object.sensors.concealment.innate_stealth);
        assert!((object.sensors.stealth_update.pulse_phase - 1.45).abs() < 1e-5);
        restored.timing.frame += 1;
        restored.update_stealth_and_detection().unwrap();
        let object = restored.host_object(granted).unwrap();
        assert_eq!(object.sensors.stealth_update.frames_granted, 0);
        assert!(!object.sensors.concealment.innate_stealth);
    }

    #[test]
    fn typed_stealth_checkpoint_preserves_pulse_bits_and_resets_the_market_deadline() {
        let snapshot = ObjectStealthSnapshot {
            can_stealth: true,
            awake: true,
            runtime: StealthUpdateRuntime {
                allowed_frame: 20,
                detection_expires_frame: 77,
                next_black_market_check_frame: 1234,
                frames_granted: 42,
                enabled: true,
                pulse_phase_rate: 0.2,
                pulse_phase: -0.0,
            },
        };
        let encoded = generals_save::codec::encode(&snapshot).unwrap();
        let restored: ObjectStealthSnapshot = generals_save::codec::decode_exact(&encoded).unwrap();
        assert_eq!(restored.runtime, snapshot.runtime.saved_state());
        assert_eq!(restored.runtime.pulse_phase.to_bits(), (-0.0f32).to_bits());
        assert!(restored.can_stealth && restored.awake);
        assert_eq!(restored.runtime.next_black_market_check_frame, 0);
    }

    #[test]
    fn malformed_typed_stealth_grant_rejects_before_receiver_mutation() {
        let mut source = GameLogic::new();
        source.definitions.templates.insert(
            "GLAInfantryWorker".to_string(),
            ThingTemplate::new("GLAInfantryWorker"),
        );
        source.add_player(Player::new(0, Team::GLA, "GLA", true));
        let id = source
            .create_object("GLAInfantryWorker", Team::GLA, Vec3::ZERO)
            .unwrap();
        source
            .host_object_mut(id)
            .unwrap()
            .sensors.stealth_update
            .frames_granted = 42;
        let builder = super::super::SnapshotBuilder::new();
        let mut snapshot = builder.create_world_snapshot(&source).unwrap();
        snapshot
            .objects
            .get_mut(&id)
            .unwrap()
            .stealth
            .runtime
            .pulse_phase = f32::NAN;

        let mut receiving = GameLogic::new();
        receiving.definitions.templates = source.definitions.templates.clone();
        receiving.add_player(Player::new(0, Team::GLA, "GLA", true));
        let receiving_id = receiving
            .create_object("GLAInfantryWorker", Team::GLA, Vec3::ZERO)
            .unwrap();
        receiving
            .host_object_mut(receiving_id)
            .unwrap()
            .sensors.stealth_update
            .frames_granted = 900;
        let error = builder
            .restore_from_snapshot(&snapshot, &mut receiving)
            .unwrap_err();
        assert!(
            error
                .to_string()
                .contains("invalid StealthUpdate pulse phase"),
            "{error}"
        );
        assert_eq!(
            receiving
                .host_object(receiving_id)
                .unwrap()
                .sensors.stealth_update
                .frames_granted,
            900
        );
    }
}
