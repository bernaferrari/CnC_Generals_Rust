//! Persistent Object::xfer residuals that were Main-only flattened fields.
//!
//! C++ citations: Object.cpp:3995-4364 (v9 object fields + tagged module
//! snapshots). Also ActiveBody.cpp:1513-1573 crush/indestructible,
//! PhysicsUpdate.cpp:1830-1875 stun/overlap, RailroadGuideAIUpdate.cpp:1503-1576.

use super::Object;
use crate::command_system::SpecialPowerType;
use crate::game_logic::ObjectId;
use crate::game_logic::object::WeaponLockType;
use generals_sim::collision_interaction::CollisionInteractionState;
use generals_sim::shock::ShockPhysicsContinuation;
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub(crate) struct FireWeaponWhenDeadResidual {
    pub fired: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub(crate) struct CreateObjectDieTransfer {
    pub transfer_damage: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub(crate) struct SpecialPowerCooldown {
    pub ready: bool,
    pub cooldown: f32,
    pub remaining: f32,
    pub per_power: BTreeMap<SpecialPowerType, f32>,
    pub paused: BTreeMap<SpecialPowerType, u32>,
    pub public_timer_registrations: BTreeMap<u32, bool>,
    pub override_destination: Option<Vec3>,
    pub override_type: Option<SpecialPowerType>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub(crate) struct WeaponLockResidual {
    pub lock_type: WeaponLockType,
    pub slot: u8,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub(crate) struct EmoticonSurrender {
    pub emoticon_name: String,
    pub frames_left: i32,
    pub surrendered: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub(crate) struct ActiveBodyCrush {
    pub front_crushed: bool,
    pub back_crushed: bool,
    pub indestructible: bool,
    pub last_damage_source: Option<ObjectId>,
    pub last_damage_timestamp: Option<u32>,
    pub last_healing_timestamp: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub(crate) struct PhysicsBehaviorResidual {
    pub owner: ObjectId,
    pub pending_velocity_change: glam::Vec3,
    pub last_velocity_change: glam::Vec3,
    pub turning: super::PhysicsTurningType,
    pub mass: f32,
    pub extra_bounciness: f32,
    pub apply_friction_2d_when_airborne: bool,
    pub stick_to_ground: bool,
    pub allow_to_fall: bool,
    pub is_in_freefall: bool,
    pub was_airborne_last_frame: bool,
    pub immune_to_falling_damage: bool,
    pub pending_ground_collide: bool,
    pub landing_splat_done: bool,
    pub shock: ShockPhysicsContinuation,
    pub collision: CollisionInteractionState,
    pub motive_force_expires: u32,
    pub extra_friction: f32,
}

impl FireWeaponWhenDeadResidual {
    pub(crate) fn present(object: &Object) -> bool {
        object.death_effects.fire_weapon_when_dead_fired
    }

    pub(crate) fn from_object(object: &Object) -> Self {
        Self {
            fired: object.death_effects.fire_weapon_when_dead_fired,
        }
    }

    pub(crate) fn apply(self, object: &mut Object) {
        object.death_effects.fire_weapon_when_dead_fired = self.fired;
    }
}

impl CreateObjectDieTransfer {
    pub(crate) fn present(object: &Object) -> bool {
        object.death_effects.create_object_die_transfer_damage != 0.0
    }

    pub(crate) fn from_object(object: &Object) -> Self {
        Self {
            transfer_damage: object.death_effects.create_object_die_transfer_damage,
        }
    }

    pub(crate) fn apply(self, object: &mut Object) {
        object.death_effects.create_object_die_transfer_damage = self.transfer_damage;
    }
}

impl SpecialPowerCooldown {
    pub(crate) fn present(object: &Object) -> bool {
        !object.powers.special_power_ready
            || object.powers.special_power_cooldown != 0.0
            || object.powers.special_power_cooldown_remaining != 0.0
            || !object.special_powers.cooldowns.is_empty()
            || !object.special_powers.paused.is_empty()
            || !object.special_powers.authored_public_timer_registered.is_empty()
            || object.special_powers.override_destination.is_some()
            || object.special_powers.override_type.is_some()
    }

    pub(crate) fn from_object(object: &Object) -> Self {
        Self {
            ready: object.powers.special_power_ready,
            cooldown: object.powers.special_power_cooldown,
            remaining: object.powers.special_power_cooldown_remaining,
            per_power: object
                .special_powers.cooldowns
                .iter()
                .filter(|(_, remaining)| **remaining > 0.0)
                .map(|(power, &remaining)| (power.clone(), remaining))
                .collect(),
            paused: object
                .special_powers.paused
                .iter()
                .filter(|(_, count)| **count > 0)
                .map(|(power, &count)| (power.clone(), count))
                .collect(),
            public_timer_registrations: object
                .special_powers.authored_public_timer_registered
                .iter()
                .map(|&index| {
                    (index, object.special_powers.authored_public_timer_hidden_by_science.contains(&index))
                })
                .collect(),
            override_destination: object.special_powers.override_destination,
            override_type: object.special_powers.override_type.clone(),
        }
    }

    pub(crate) fn apply(self, object: &mut Object) {
        object.powers.special_power_ready = self.ready;
        object.powers.special_power_cooldown = self.cooldown;
        object.powers.special_power_cooldown_remaining = self.remaining;
        object.special_powers.cooldowns = self.per_power.into_iter().collect();
        object.special_powers.paused = self.paused.into_iter().collect();
        object.special_powers.authored_public_timer_registered =
            self.public_timer_registrations.keys().copied().collect();
        object.special_powers.authored_public_timer_hidden_by_science = self
            .public_timer_registrations
            .into_iter()
            .filter_map(|(index, hidden)| hidden.then_some(index))
            .collect();
        object.special_powers.override_destination = self.override_destination;
        object.special_powers.override_type = self.override_type;
    }
}

impl WeaponLockResidual {
    pub(crate) fn present(object: &Object) -> bool {
        object.firing.weapon_lock_type != WeaponLockType::NotLocked || object.firing.weapon_lock_slot != 0
    }

    pub(crate) fn from_object(object: &Object) -> Self {
        Self {
            lock_type: object.firing.weapon_lock_type,
            slot: object.firing.weapon_lock_slot,
        }
    }

    pub(crate) fn apply(self, object: &mut Object) {
        object.firing.weapon_lock_type = self.lock_type;
        object.firing.weapon_lock_slot = self.slot;
    }
}

impl EmoticonSurrender {
    pub(crate) fn present(object: &Object) -> bool {
        !object.appearance.emoticon.name.is_empty()
            || object.appearance.emoticon.frames_left != 0
            || object.orders.is_surrendered
    }

    pub(crate) fn from_object(object: &Object) -> Self {
        Self {
            emoticon_name: object.appearance.emoticon.name.clone(),
            frames_left: object.appearance.emoticon.frames_left,
            surrendered: object.orders.is_surrendered,
        }
    }

    pub(crate) fn apply(self, object: &mut Object) {
        object.appearance.emoticon.name = self.emoticon_name;
        object.appearance.emoticon.frames_left = self.frames_left;
        object.orders.is_surrendered = self.surrendered;
    }
}

impl ActiveBodyCrush {
    pub(crate) fn present(object: &Object) -> bool {
        object.active_body_ledger.front_crushed
            || object.active_body_ledger.back_crushed
            || object.active_body_ledger.indestructible
            || object.damage.last_damage_source.is_some()
            || object.active_body_ledger.last_damage_timestamp.is_some()
            || object.active_body_ledger.last_healing_timestamp.is_some()
    }

    pub(crate) fn from_object(object: &Object) -> Self {
        Self {
            front_crushed: object.active_body_ledger.front_crushed,
            back_crushed: object.active_body_ledger.back_crushed,
            indestructible: object.active_body_ledger.indestructible,
            last_damage_source: object.damage.last_damage_source,
            last_damage_timestamp: object.active_body_ledger.last_damage_timestamp,
            last_healing_timestamp: object.active_body_ledger.last_healing_timestamp,
        }
    }

    pub(crate) fn apply(self, object: &mut Object) {
        object.active_body_ledger.front_crushed = self.front_crushed;
        object.active_body_ledger.back_crushed = self.back_crushed;
        object.active_body_ledger.indestructible = self.indestructible;
        object.damage.last_damage_source = self.last_damage_source;
        object.active_body_ledger.last_damage_timestamp = self.last_damage_timestamp;
        object.active_body_ledger.last_healing_timestamp = self.last_healing_timestamp;
        object.apply_crush_die_model_conditions();
    }
}

impl PhysicsBehaviorResidual {
    pub(crate) fn valid_for_owner(&self, owner: ObjectId) -> bool {
        self.owner == owner
            && self.pending_velocity_change.length_squared().is_finite()
            && self.last_velocity_change.length_squared().is_finite()
            && self.mass.is_finite()
            && self.mass > 0.0
            && self.extra_bounciness.is_finite()
            && self.extra_friction.is_finite()
            && self.shock.yaw_rate.is_finite()
            && self.shock.pitch_rate.is_finite()
            && self.shock.roll_rate.is_finite()
            && self.shock.up_z.is_finite()
    }

    pub(crate) fn from_object(object: &Object) -> Self {
        Self {
            owner: object.id,
            pending_velocity_change: object.physics.pending_velocity_change,
            last_velocity_change: object.physics.last_velocity_change,
            turning: object.physics.physics_turning,
            mass: object.physics.physics_mass,
            extra_bounciness: object.physics_motion.extra_bounciness,
            apply_friction_2d_when_airborne: object.physics_motion.apply_friction_2d_when_airborne,
            stick_to_ground: object.physics_motion.stick_to_ground,
            allow_to_fall: object.physics_motion.allow_to_fall,
            is_in_freefall: object.physics_motion.is_in_freefall,
            was_airborne_last_frame: object.physics_motion.was_airborne_last_frame,
            immune_to_falling_damage: object.collision.immune_to_falling_damage,
            pending_ground_collide: object.physics_motion.pending_ground_collide,
            landing_splat_done: object.physics_motion.landing_splat_done,
            shock: object.shock.continuation(),
            collision: object.collision.collision_interaction,
            motive_force_expires: object.physics.motive_force_expires,
            extra_friction: object.physics_motion.extra_friction,
        }
    }

    pub(crate) fn apply(self, object: &mut Object) {
        object.physics.pending_velocity_change = self.pending_velocity_change;
        object.physics.last_velocity_change = self.last_velocity_change;
        object.physics.physics_turning = self.turning;
        object.physics.physics_mass = self.mass;
        object.physics_motion.extra_bounciness = self.extra_bounciness;
        object.physics_motion.apply_friction_2d_when_airborne = self.apply_friction_2d_when_airborne;
        object.physics_motion.stick_to_ground = self.stick_to_ground;
        object.physics_motion.allow_to_fall = self.allow_to_fall;
        object.physics_motion.is_in_freefall = self.is_in_freefall;
        object.physics_motion.was_airborne_last_frame = self.was_airborne_last_frame;
        object.collision.immune_to_falling_damage = self.immune_to_falling_damage;
        object.physics_motion.pending_ground_collide = self.pending_ground_collide;
        object.physics_motion.landing_splat_done = self.landing_splat_done;
        object.shock.apply_continuation(self.shock);
        object.collision.collision_interaction = self.collision;
        object.physics.motive_force_expires = self.motive_force_expires;
        object.physics_motion.extra_friction = self.extra_friction;
        object.refresh_model_condition_bits();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::host_enum_table_residual::{
        MC_BIT_STUNNED_FLAILING, host_model_condition_has,
    };
    use crate::game_logic::host_neutron_missile_slow_death::MC_BIT_FRONTCRUSHED;
    use crate::game_logic::object::Object;
    use crate::game_logic::{ObjectId, Team, ThingTemplate};

    fn test_object() -> Object {
        Object::new(ThingTemplate::new("SaveACar"), ObjectId(21), Team::USA)
    }

    #[test]
    fn active_body_crush_and_indestructible_round_trip() {
        let mut src = test_object();
        src.front_crushed = true;
        src.indestructible = true;
        src.damage.last_damage_source = Some(ObjectId(9));
        src.last_damage_timestamp = Some(44);
        src.apply_crush_die_model_conditions();
        let envelope = src
            .capture_object_lifecycle()
            .expect("valid lifecycle capture");
        assert!(envelope.components.active_body.is_some());

        let mut dst = test_object();
        dst.apply_object_lifecycle(&envelope)
            .expect("apply");
        assert!(dst.front_crushed);
        assert!(!dst.back_crushed);
        assert!(dst.indestructible);
        assert_eq!(dst.damage.last_damage_source, Some(ObjectId(9)));
        assert_eq!(dst.last_damage_timestamp, Some(44));
        assert!(host_model_condition_has(
            dst.model_condition_bits,
            MC_BIT_FRONTCRUSHED
        ));
    }

    #[test]
    fn physics_stun_and_overlap_round_trip() {
        let mut src = test_object();
        src.shock.stun_frames = 40;
        src.shock.yaw_rate = 0.3;
        src.shock.pitch_rate = -0.1;
        src.collision.collision_interaction.current_overlap = Some(ObjectId(7));
        src.collision.collision_interaction.previous_overlap = Some(ObjectId(8));
        src.collision.collision_interaction.ignore_collisions_with = Some(ObjectId(3));
        src.physics.motive_force_expires = 5;
        src.physics_motion.extra_friction = -0.02;
        src.refresh_model_condition_bits();
        let envelope = src
            .capture_object_lifecycle()
            .expect("valid lifecycle capture");
        assert!(envelope.components.physics.is_some());

        let mut dst = test_object();
        dst.apply_object_lifecycle(&envelope)
            .expect("apply");
        assert_eq!(dst.shock.stun_frames, 40);
        assert!((dst.shock.yaw_rate - 0.3).abs() < 1e-6);
        assert_eq!(dst.collision.collision_interaction.current_overlap, Some(ObjectId(7)));
        assert_eq!(dst.collision.collision_interaction.previous_overlap, Some(ObjectId(8)));
        assert_eq!(dst.collision.collision_interaction.ignore_collisions_with, Some(ObjectId(3)));
        assert_eq!(dst.physics.motive_force_expires, 5);
        assert!((dst.physics_motion.extra_friction + 0.02).abs() < 1e-6);
        assert!(host_model_condition_has(
            dst.model_condition_bits,
            MC_BIT_STUNNED_FLAILING
        ));
    }

    #[test]
    fn invalid_physics_is_rejected_before_other_modules_mutate_owner() {
        let mut source = test_object();
        source.front_crushed = true;
        let envelope = source.capture_object_lifecycle().unwrap();
        for owner in [false, true] {
            let mut invalid = envelope.clone();
            let physics = invalid.components.physics.as_mut().unwrap();
            if owner {
                physics.owner = ObjectId(22);
            } else {
                physics.pending_velocity_change.x = f32::NAN;
            }
            let mut receiver = test_object();
            assert!(receiver.apply_object_lifecycle(&invalid).is_err());
            assert!(!receiver.front_crushed);
        }
    }
}
