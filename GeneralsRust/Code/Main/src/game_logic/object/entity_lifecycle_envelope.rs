//! Main Object producer/applier and opt-in save/load block for the envelope.

use super::Object;
use super::entity_lifecycle_apply::apply_module_states;
use super::entity_lifecycle_inventory::collect_module_states;
use crate::save_load::snapshot::lifecycle_envelope::{
    ENTITY_LIFECYCLE_ENVELOPE_VERSION, EntityLifecycleCodecError, EntityLifecycleEnvelope,
};

impl Object {
    /// Inventory residual groups the Main object owns today. Additive only.
    pub fn entity_lifecycle_envelope(
        &self,
    ) -> Result<EntityLifecycleEnvelope, EntityLifecycleCodecError> {
        self.entity_lifecycle_envelope_with_railroad(None)
    }

    /// Capture the driving session's immutable conductor continuation.
    pub fn entity_lifecycle_envelope_with_railroad(
        &self,
        railroad: Option<&crate::game_logic::host_railroad::HostRailroadCar>,
    ) -> Result<EntityLifecycleEnvelope, EntityLifecycleCodecError> {
        Ok(EntityLifecycleEnvelope {
            version: ENTITY_LIFECYCLE_ENVELOPE_VERSION,
            entity_id: self.id.0,
            destroyed: self.status.destroyed,
            destroyed_at_frame: 0,
            module_states: collect_module_states(self, railroad)?,
        })
    }

    /// Restore only groups this Main object actually owns. Unknown tags skip.
    pub fn entity_apply_lifecycle_envelope(
        &mut self,
        envelope: &EntityLifecycleEnvelope,
    ) -> Result<(), EntityLifecycleCodecError> {
        if envelope
            .module_states
            .iter()
            .any(|module| module.tag == super::entity_lifecycle_tags::TAG_RAILROAD)
        {
            return Err(EntityLifecycleCodecError::InvalidOwnerComponent {
                component: "railroad",
            });
        }
        self.entity_apply_lifecycle_envelope_with_railroad(envelope)
            .map(|_| ())
    }

    /// Decode conductor data without publishing it; the session admits it.
    pub fn entity_apply_lifecycle_envelope_with_railroad(
        &mut self,
        envelope: &EntityLifecycleEnvelope,
    ) -> Result<Option<crate::game_logic::host_railroad::HostRailroadCar>, EntityLifecycleCodecError>
    {
        if envelope.entity_id != self.id.0 {
            return Err(EntityLifecycleCodecError::InvalidOwnerComponent {
                component: "entity identity",
            });
        }
        let railroad = apply_module_states(self, &envelope.module_states)?;
        self.status.destroyed = envelope.destroyed;
        Ok(railroad)
    }
}

#[cfg(test)]
mod tests {
    use super::super::entity_lifecycle_tags::{
        INVENTORY_TAGS, TAG_CAPTURE_CHANNEL, TAG_HACKER_DISABLE_CHANNEL, TAG_LIFETIME,
        TAG_PHYSICS_BEHAVIOR, TAG_POISONED, TAG_SLOW_DEATH, TAG_STATUS_BITS, TAG_TOPPLE,
    };
    use super::*;
    use generals_sim::object::lifetime::LifetimeTimer;
    use crate::game_logic::host_poisoned_behavior::HostPoisonedBehaviorData;
    use crate::game_logic::host_slow_death::{HostSlowDeathData, HostSlowDeathPhase};
    use crate::game_logic::host_topple::{HostToppleData, HostToppleState};
    use crate::game_logic::object::{
        CaptureChannelPhase, CaptureChannelState, HackerDisableChannelPhase,
        HackerDisableChannelState, Object,
    };
    use crate::game_logic::{ObjectId, Team, ThingTemplate};
    use crate::save_load::snapshot::lifecycle_envelope::EntityModuleState;

    fn test_object() -> Object {
        Object::new(ThingTemplate::new("TestUnit"), ObjectId(7), Team::USA)
    }

    #[test]
    fn residual_roundtrip_is_lossless_for_owned_groups() {
        let mut src = test_object();
        src.status.destroyed = true;
        src.slow_death = Some(HostSlowDeathData {
            phase: HostSlowDeathPhase::Sinking,
            begin_frame: 4,
            sink_at_frame: 8,
            destroy_at_frame: 20,
            sink_rate_per_frame: 0.25,
            sink_offset: -1.5,
            destruction_altitude: -10.0,
            fling_vx: 1.0,
            fling_vz: 0.0,
            fling_vy: 2.0,
            fling_applied: true,
            ..HostSlowDeathData::default()
        });
        src.lifetime_update = Some(LifetimeTimer {
            expire_at_frame: 90,
            active: true,
        });
        src.poisoned_behavior = Some(HostPoisonedBehaviorData {
            poison_damage_frame: 11,
            poison_overall_stop_frame: 40,
            poison_damage_amount: 3.5,
            tint_poisoned: true,
            tick_count: 2,
            total_dot_damage: 7.0,
            needs_frame_sync: false,
            ..HostPoisonedBehaviorData::default()
        });
        src.topple_data = Some(HostToppleData {
            state: HostToppleState::Falling,
            dir_x: 1.0,
            dir_y: 0.0,
            angular_velocity: 0.2,
            angular_acceleration: 0.01,
            angular_accumulation: 0.4,
            options: 0,
            kill_when_toppled: true,
            kill_when_start_toppled: false,
            lean_radians: 0.3,
            ..Default::default()
        });
        src.capture_channel = Some(CaptureChannelState::new(
            CaptureChannelPhase::Preparing,
            1500,
        ));
        src.hacker_disable_channel = Some(HackerDisableChannelState::new(
            ObjectId(99),
            HackerDisableChannelPhase::Approaching,
            800,
        ));

        let envelope = src
            .entity_lifecycle_envelope()
            .expect("valid lifecycle capture");
        assert!(envelope.destroyed);
        let tags: Vec<&str> = envelope
            .module_states
            .iter()
            .map(|m| m.tag.as_str())
            .collect();
        assert_eq!(
            tags,
            vec![
                TAG_STATUS_BITS,
                TAG_CAPTURE_CHANNEL,
                TAG_HACKER_DISABLE_CHANNEL,
                TAG_TOPPLE,
                TAG_POISONED,
                TAG_LIFETIME,
                TAG_SLOW_DEATH,
                TAG_PHYSICS_BEHAVIOR,
            ]
        );

        let mut dst = test_object();
        dst.entity_apply_lifecycle_envelope(&envelope)
            .expect("apply");
        let again = dst
            .entity_lifecycle_envelope()
            .expect("valid lifecycle capture");
        assert_eq!(again.module_states, envelope.module_states);
        assert!(dst.status.destroyed);
        assert_eq!(
            dst.slow_death.as_ref().map(|s| s.destroy_at_frame),
            Some(20)
        );
        assert_eq!(
            dst.lifetime_update.as_ref().map(|l| l.expire_at_frame),
            Some(90)
        );
    }

    #[test]
    fn mismatched_entity_envelope_is_rejected_before_owner_mutation() {
        let mut source = test_object();
        source.status.destroyed = true;
        source.lifetime_update = Some(LifetimeTimer {
            expire_at_frame: 77,
            active: true,
        });
        let mut envelope = source.entity_lifecycle_envelope().expect("capture");
        envelope.entity_id = 8;

        let mut receiving = test_object();
        let before = receiving.entity_lifecycle_envelope().expect("before");
        assert!(matches!(
            receiving.entity_apply_lifecycle_envelope(&envelope),
            Err(EntityLifecycleCodecError::InvalidOwnerComponent {
                component: "entity identity"
            })
        ));
        assert_eq!(receiving.entity_lifecycle_envelope().expect("after"), before);
    }

    #[test]
    fn unknown_tag_is_skipped_and_known_groups_still_apply() {
        let mut env = test_object()
            .entity_lifecycle_envelope()
            .expect("valid lifecycle capture");
        env.module_states.push(EntityModuleState {
            tag: "FutureUnknownModule".to_string(),
            payload: vec![1, 2, 3, 4],
        });
        env.module_states.push(EntityModuleState {
            tag: TAG_LIFETIME.to_string(),
            payload: super::super::entity_lifecycle_inventory::encode_payload(
                &LifetimeTimer {
                    expire_at_frame: 5,
                    active: true,
                },
            )
            .expect("encode"),
        });
        let mut dst = test_object();
        dst.entity_apply_lifecycle_envelope(&env).expect("apply");
        let life = dst.lifetime_update.expect("lifetime restored");
        assert_eq!(life.expire_at_frame, 5);
        assert!(life.active);
    }

    #[test]
    fn inventory_tag_table_is_declaration_order() {
        assert_eq!(
            INVENTORY_TAGS,
            super::super::entity_lifecycle_wire_tests::EXPECTED_INVENTORY_TAGS
        );
        assert_eq!(INVENTORY_TAGS[0], "StatusBits");
        assert_eq!(INVENTORY_TAGS[1], "WeaponSlots");
        assert_eq!(*INVENTORY_TAGS.last().expect("tags"), "OverlordAddon");
    }

    #[test]
    fn persistent_gap_clusters_round_trip() {
        use crate::command_system::SpecialPowerType;
        use crate::game_logic::object::WeaponLockType;
        use glam::Vec3;

        let mut src = test_object();
        src.fire_weapon_when_dead_fired = true;
        src.create_object_die_transfer_damage = 17.5;
        src.special_power_ready = false;
        src.special_power_cooldown = 30.0;
        src.special_power_cooldown_remaining = 12.0;
        src.special_power_cooldowns
            .insert(SpecialPowerType::DaisyCutter, 8.0);
        src.authored_special_power_timers.insert(17, (8.0, 2));
        src.special_power_override_destination = Some(Vec3::new(1.0, 2.0, 3.0));
        src.weapon_lock_type = WeaponLockType::LockedPermanently;
        src.weapon_lock_slot = 1;
        src.emoticon_name = "Cheer".to_string();
        src.emoticon_frames_left = 45;
        src.is_surrendered = true;
        src.carpet_bomb_payload = true;
        src.booby_trap_attached_to = Some(ObjectId(22));
        src.helix_napalm_bomb_projectile = true;

        let envelope = src
            .entity_lifecycle_envelope()
            .expect("valid lifecycle capture");
        let tags: Vec<&str> = envelope
            .module_states
            .iter()
            .map(|m| m.tag.as_str())
            .collect();
        assert!(tags.contains(&"FireWeaponWhenDead"));
        assert!(tags.contains(&"CreateObjectDieTransfer"));
        assert!(tags.contains(&"SpecialPowerCooldown"));
        assert!(tags.contains(&"AuthoredSpecialPowerTimers"));
        assert!(tags.contains(&"WeaponLock"));
        assert!(tags.contains(&"EmoticonSurrender"));
        assert!(tags.contains(&"ProjectileFlightResiduals.v2"));

        let mut dst = test_object();
        dst.entity_apply_lifecycle_envelope(&envelope)
            .expect("apply");
        assert!(dst.fire_weapon_when_dead_fired);
        assert_eq!(dst.create_object_die_transfer_damage, 17.5);
        assert!(!dst.special_power_ready);
        assert_eq!(
            dst.special_power_cooldowns
                .get(&SpecialPowerType::DaisyCutter)
                .copied(),
            Some(8.0)
        );
        assert_eq!(dst.authored_special_power_timers.get(&17), Some(&(8.0, 2)));
        assert_eq!(dst.weapon_lock_type, WeaponLockType::LockedPermanently);
        assert_eq!(dst.emoticon_frames_left, 45);
        assert!(dst.is_surrendered);
        assert!(dst.carpet_bomb_payload);
        assert_eq!(dst.booby_trap_attached_to, Some(ObjectId(22)));
        assert!(dst.helix_napalm_bomb_projectile);
    }
}
