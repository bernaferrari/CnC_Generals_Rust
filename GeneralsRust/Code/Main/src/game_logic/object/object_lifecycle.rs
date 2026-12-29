//! Capture and restore the native Object lifecycle record.

use super::Object;
use super::entity_behavior_records::ObjectBehaviorRecords;
use super::entity_lifecycle_inventory::ObjectLifecycleComponents;
use crate::save_load::snapshot::object_lifecycle::{ObjectLifecycleError, ObjectLifecycleSnapshot, ObjectPrivateStatusSnapshot, RepairDockSnapshot};

impl Object {
    pub(crate) fn capture_object_lifecycle(
        &self,
    ) -> Result<ObjectLifecycleSnapshot, ObjectLifecycleError> {
        use generals_sim::pathfinding::{LAYER_LAST, PathfindLayerEnum};

        if self.motion.pathfind_layer > LAYER_LAST {
            return Err(ObjectLifecycleError::InvalidOwnerComponent {
                component: "Object current layer",
            });
        }
        let repair_dock = self.thing().template.docking.repair_dock_frames_for_full_heal;
        if repair_dock.is_some_and(|frames| !frames.is_finite()) {
            return Err(ObjectLifecycleError::InvalidOwnerComponent {
                component: "RepairDock authored duration",
            });
        }
        if self.life.native_lifecycle.as_ref().is_some_and(|runtime| !runtime.validate()) {
            return Err(ObjectLifecycleError::InvalidOwnerComponent {
                component: "native lifecycle runtime",
            });
        }
        let snapshot = ObjectLifecycleSnapshot {
            object_status_bits: self.core.object_status_bits,
            runtime: Default::default(),
            private_status: ObjectPrivateStatusSnapshot {
                off_map: self.status.off_map,
                on_die_started: self.status.death.started,
                effectively_dead: self.status.effectively_dead,
                keep_as_rubble: self.status.death.keep_as_rubble,
            },
            armor_set_second_life: self.armament.upgrades.armor_set_second_life,
            special_ability: None,
            hijacker: self.abilities.interactions.hijacker.has_persisted_state().then_some(*self.abilities.interactions.hijacker),
            weapon_set: crate::save_load::snapshot::object_weapon_sets::ObjectWeaponSetSnapshot::capture(self),
            upgrades: crate::save_load::snapshot::object_upgrades::ObjectUpgradeSnapshot::capture(self),
            body_kind: self.thing().template.body.body_kind,
            geometry_shape: Some(*self.geometry_info()),
            current_layer: (self.motion.pathfind_layer != PathfindLayerEnum::Ground as u8)
                .then_some(self.motion.pathfind_layer),
            frame_exit_not_busy: self.transit.passengers.frame_exit_not_busy,
            initial_transport_payload_created: self.transit.passengers.initial_transport_payload_created,
            native_lifecycle: self.life.native_lifecycle.clone(),
            repair_dock: repair_dock.map(|frames| RepairDockSnapshot {
                frames_bits: frames.to_bits(),
                last_repair: self.work.docking.repair.last_repair,
                health_per_frame_bits: self.work.docking.repair.health_per_frame.to_bits(),
            }),
            proximity_updates: None,
            behaviors: Box::new(ObjectBehaviorRecords::capture(self)?),
            components: ObjectLifecycleComponents::capture(self)?,
        };
        snapshot.validate_slow_death()?;
        snapshot.validate_battle_bus()?;
        Ok(snapshot)
    }

    pub(crate) fn apply_object_lifecycle(
        &mut self,
        saved: &ObjectLifecycleSnapshot,
    ) -> Result<(), ObjectLifecycleError> {
        saved.components.validate_for(self)?;
        saved.behaviors.validate_for(self)?;
        let projected =
            crate::game_logic::host_status_bits_upgrade::object_status_mask_from_names(&[
                "STEALTHED",
                "DETECTED",
                "BOOBY_TRAPPED",
            ]);
        self.core.object_status_bits = saved.object_status_bits & !projected;
        saved.behaviors.as_ref().clone().apply(self)?;
        saved.components.apply(self);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::host_poisoned_behavior::HostPoisonedBehaviorData;
    use crate::game_logic::host_slow_death::{HostSlowDeathData, HostSlowDeathPhase};
    use crate::game_logic::host_topple::{HostToppleData, HostToppleState};
    use crate::game_logic::object::{
        CaptureChannelPhase, CaptureChannelState, HackerDisableChannelPhase,
        HackerDisableChannelState, Object,
    };
    use crate::game_logic::{ObjectId, Team, ThingTemplate};
    use generals_sim::object::lifetime::LifetimeTimer;

    fn test_object() -> Object {
        Object::new(ThingTemplate::new("TestUnit"), ObjectId(7), Team::USA)
    }

    #[test]
    fn roundtrip_is_lossless_for_owned_groups() {
        let mut src = test_object();
        src.life.slow_death = Some(Box::new(HostSlowDeathData {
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
        }));
        src.life.demise.lifetime_update = Some(LifetimeTimer {
            expire_at_frame: 90,
            active: true,
        });
        src.condition.damage.poisoned_behavior = Some(HostPoisonedBehaviorData {
            poison_damage_frame: 11,
            poison_overall_stop_frame: 40,
            poison_damage_amount: 3.5,
            tint_poisoned: true,
            tick_count: 2,
            total_dot_damage: 7.0,
            needs_frame_sync: false,
            ..HostPoisonedBehaviorData::default()
        });
        src.display.collapse.topple_data = Some(Box::new(HostToppleData {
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
        }));
        src.abilities.interactions.capture_channel = Some(CaptureChannelState::new(
            CaptureChannelPhase::Preparing,
            1500,
        ));
        src.abilities.interactions.hacker_disable_channel = Some(HackerDisableChannelState::new(
            ObjectId(99),
            HackerDisableChannelPhase::Approaching,
            800,
        ));

        let envelope = src
            .capture_object_lifecycle()
            .expect("valid lifecycle capture");
        let bytes = generals_save::codec::encode(&envelope).unwrap();
        let envelope: ObjectLifecycleSnapshot = generals_save::codec::decode_exact(&bytes).unwrap();

        let mut dst = test_object();
        dst.apply_object_lifecycle(&envelope).expect("apply");
        let again = dst
            .capture_object_lifecycle()
            .expect("valid lifecycle capture");
        assert_eq!(generals_save::codec::encode(&again).unwrap(), bytes);
        assert_eq!(
            dst.life.slow_death.as_ref().map(|s| s.destroy_at_frame),
            Some(20)
        );
        assert_eq!(
            dst.life.demise.lifetime_update.as_ref().map(|l| l.expire_at_frame),
            Some(90)
        );
    }

    #[test]
    fn persistent_gap_clusters_round_trip() {
        use crate::command_system::SpecialPowerType;
        use crate::game_logic::object::WeaponLockType;
        use glam::Vec3;

        let mut src = test_object();
        src.life.death_effects.fire_weapon_when_dead_fired = true;
        src.life.death_effects.create_object_die_transfer_damage = 17.5;
        src.abilities.powers.special_power_ready = false;
        src.abilities.powers.special_power_cooldown = 30.0;
        src.abilities.powers.special_power_cooldown_remaining = 12.0;
        src.abilities.special_powers.cooldowns
            .insert(SpecialPowerType::DaisyCutter, 8.0);
        src.abilities.special_powers.authored_special_power_timers.insert(17, (8.0, 2));
        src.abilities.special_powers.override_destination = Some(Vec3::new(1.0, 2.0, 3.0));
        src.armament.firing.weapon_lock_type = WeaponLockType::LockedPermanently;
        src.armament.firing.weapon_lock_slot = 1;
        src.display.appearance.emoticon.name = "Cheer".to_string();
        src.display.appearance.emoticon.frames_left = 45;
        src.orders.is_surrendered = true;
        src.effects.payload.carpet_bomb_payload = true;
        src.effects.payload.booby_trap_attached_to = Some(ObjectId(22));
        src.effects.payload.helix_napalm_bomb_projectile = true;

        let envelope = src
            .capture_object_lifecycle()
            .expect("valid lifecycle capture");
        let bytes = generals_save::codec::encode(&envelope).unwrap();
        let envelope: ObjectLifecycleSnapshot = generals_save::codec::decode_exact(&bytes).unwrap();

        let mut dst = test_object();
        dst.apply_object_lifecycle(&envelope).expect("apply");
        assert!(dst.life.death_effects.fire_weapon_when_dead_fired);
        assert_eq!(dst.life.death_effects.create_object_die_transfer_damage, 17.5);
        assert!(!dst.abilities.powers.special_power_ready);
        assert_eq!(
            dst.abilities.special_powers.cooldowns
                .get(&SpecialPowerType::DaisyCutter)
                .copied(),
            Some(8.0)
        );
        assert_eq!(dst.abilities.special_powers.authored_special_power_timers.get(&17), Some(&(8.0, 2)));
        assert_eq!(dst.armament.firing.weapon_lock_type, WeaponLockType::LockedPermanently);
        assert_eq!(dst.display.appearance.emoticon.frames_left, 45);
        assert!(dst.orders.is_surrendered);
        assert!(dst.effects.payload.carpet_bomb_payload);
        assert_eq!(dst.effects.payload.booby_trap_attached_to, Some(ObjectId(22)));
        assert!(dst.effects.payload.helix_napalm_bomb_projectile);
    }
}
