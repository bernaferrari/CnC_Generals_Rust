//! Persistent Object::xfer residuals that were Main-only flattened fields.
//!
//! C++ citations: Object.cpp:3995-4364 (v9 object fields + tagged module
//! snapshots). Also ActiveBody.cpp:1513-1573 crush/indestructible,
//! PhysicsUpdate.cpp:1830-1875 stun/overlap, RailroadGuideAIUpdate.cpp:1503-1576.

use super::Object;
use crate::command_system::SpecialPowerType;
use crate::game_logic::ObjectId;
use crate::game_logic::object::WeaponLockType;
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub(crate) struct FireWeaponWhenDeadResidual {
    pub fired: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub(crate) struct CreateObjectDieTransferResidual {
    pub transfer_damage: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub(crate) struct SpecialPowerCooldownResidual {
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
pub(crate) struct EmoticonSurrenderResidual {
    pub emoticon_name: String,
    pub frames_left: i32,
    pub surrendered: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub(crate) struct ActiveBodyCrushResidual {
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
    pub accel: glam::Vec3,
    pub previous_accel: glam::Vec3,
    pub turning: super::PhysicsTurningType,
    pub mass: f32,
    pub extra_bounciness: f32,
    pub velocity_magnitude_cache: f32,
    pub apply_friction_2d_when_airborne: bool,
    pub stick_to_ground: bool,
    pub allow_to_fall: bool,
    pub is_in_freefall: bool,
    pub was_airborne_last_frame: bool,
    pub immune_to_falling_damage: bool,
    pub pending_ground_collide: bool,
    pub landing_splat_done: bool,
    pub shock_stun_frames: u32,
    pub shock_yaw_rate: f32,
    pub shock_pitch_rate: f32,
    pub shock_roll_rate: f32,
    pub shock_allow_bounce: bool,
    pub shock_was_airborne: bool,
    pub shock_grounded_once: bool,
    pub shock_up_z: f32,
    pub current_overlap: Option<ObjectId>,
    pub previous_overlap: Option<ObjectId>,
    pub ignore_collisions_with: Option<ObjectId>,
    pub last_collidee: Option<ObjectId>,
    pub motive_force_expires: u32,
    pub extra_friction: f32,
}

impl FireWeaponWhenDeadResidual {
    pub(crate) fn present(object: &Object) -> bool {
        object.fire_weapon_when_dead_fired
    }

    pub(crate) fn from_object(object: &Object) -> Self {
        Self {
            fired: object.fire_weapon_when_dead_fired,
        }
    }

    pub(crate) fn apply(self, object: &mut Object) {
        object.fire_weapon_when_dead_fired = self.fired;
    }
}

impl CreateObjectDieTransferResidual {
    pub(crate) fn present(object: &Object) -> bool {
        object.create_object_die_transfer_damage != 0.0
    }

    pub(crate) fn from_object(object: &Object) -> Self {
        Self {
            transfer_damage: object.create_object_die_transfer_damage,
        }
    }

    pub(crate) fn apply(self, object: &mut Object) {
        object.create_object_die_transfer_damage = self.transfer_damage;
    }
}

impl SpecialPowerCooldownResidual {
    pub(crate) fn present(object: &Object) -> bool {
        !object.special_power_ready
            || object.special_power_cooldown != 0.0
            || object.special_power_cooldown_remaining != 0.0
            || !object.special_power_cooldowns.is_empty()
            || !object.special_power_paused.is_empty()
            || !object.authored_public_timer_registered.is_empty()
            || object.special_power_override_destination.is_some()
            || object.special_power_override_type.is_some()
    }

    pub(crate) fn from_object(object: &Object) -> Self {
        Self {
            ready: object.special_power_ready,
            cooldown: object.special_power_cooldown,
            remaining: object.special_power_cooldown_remaining,
            per_power: object
                .special_power_cooldowns
                .iter()
                .filter(|(_, remaining)| **remaining > 0.0)
                .map(|(power, &remaining)| (power.clone(), remaining))
                .collect(),
            paused: object
                .special_power_paused
                .iter()
                .filter(|(_, count)| **count > 0)
                .map(|(power, &count)| (power.clone(), count))
                .collect(),
            public_timer_registrations: object
                .authored_public_timer_registered
                .iter()
                .map(|&index| {
                    (index, object.authored_public_timer_hidden_by_science.contains(&index))
                })
                .collect(),
            override_destination: object.special_power_override_destination,
            override_type: object.special_power_override_type.clone(),
        }
    }

    pub(crate) fn apply(self, object: &mut Object) {
        object.special_power_ready = self.ready;
        object.special_power_cooldown = self.cooldown;
        object.special_power_cooldown_remaining = self.remaining;
        object.special_power_cooldowns = self.per_power.into_iter().collect();
        object.special_power_paused = self.paused.into_iter().collect();
        object.authored_public_timer_registered =
            self.public_timer_registrations.keys().copied().collect();
        object.authored_public_timer_hidden_by_science = self
            .public_timer_registrations
            .into_iter()
            .filter_map(|(index, hidden)| hidden.then_some(index))
            .collect();
        object.special_power_override_destination = self.override_destination;
        object.special_power_override_type = self.override_type;
    }
}

impl WeaponLockResidual {
    pub(crate) fn present(object: &Object) -> bool {
        object.weapon_lock_type != WeaponLockType::NotLocked || object.weapon_lock_slot != 0
    }

    pub(crate) fn from_object(object: &Object) -> Self {
        Self {
            lock_type: object.weapon_lock_type,
            slot: object.weapon_lock_slot,
        }
    }

    pub(crate) fn apply(self, object: &mut Object) {
        object.weapon_lock_type = self.lock_type;
        object.weapon_lock_slot = self.slot;
    }
}

impl EmoticonSurrenderResidual {
    pub(crate) fn present(object: &Object) -> bool {
        !object.emoticon_name.is_empty()
            || object.emoticon_frames_left != 0
            || object.is_surrendered
    }

    pub(crate) fn from_object(object: &Object) -> Self {
        Self {
            emoticon_name: object.emoticon_name.clone(),
            frames_left: object.emoticon_frames_left,
            surrendered: object.is_surrendered,
        }
    }

    pub(crate) fn apply(self, object: &mut Object) {
        object.emoticon_name = self.emoticon_name;
        object.emoticon_frames_left = self.frames_left;
        object.is_surrendered = self.surrendered;
    }
}

impl ActiveBodyCrushResidual {
    pub(crate) fn present(object: &Object) -> bool {
        object.front_crushed
            || object.back_crushed
            || object.indestructible
            || object.last_damage_source.is_some()
            || object.last_damage_timestamp.is_some()
            || object.last_healing_timestamp.is_some()
    }

    pub(crate) fn from_object(object: &Object) -> Self {
        Self {
            front_crushed: object.front_crushed,
            back_crushed: object.back_crushed,
            indestructible: object.indestructible,
            last_damage_source: object.last_damage_source,
            last_damage_timestamp: object.last_damage_timestamp,
            last_healing_timestamp: object.last_healing_timestamp,
        }
    }

    pub(crate) fn apply(self, object: &mut Object) {
        object.front_crushed = self.front_crushed;
        object.back_crushed = self.back_crushed;
        object.indestructible = self.indestructible;
        object.last_damage_source = self.last_damage_source;
        object.last_damage_timestamp = self.last_damage_timestamp;
        object.last_healing_timestamp = self.last_healing_timestamp;
        object.apply_crush_die_model_conditions();
    }
}

impl PhysicsBehaviorResidual {
    pub(crate) fn valid_for_owner(&self, owner: ObjectId) -> bool {
        self.owner == owner
            && self.accel.is_finite()
            && self.previous_accel.is_finite()
            && self.mass.is_finite()
            && self.mass > 0.0
            && self.extra_bounciness.is_finite()
            && self.extra_friction.is_finite()
            && self.velocity_magnitude_cache.is_finite()
            && self.shock_yaw_rate.is_finite()
            && self.shock_pitch_rate.is_finite()
            && self.shock_roll_rate.is_finite()
            && self.shock_up_z.is_finite()
    }

    pub(crate) fn from_object(object: &Object) -> Self {
        Self {
            owner: object.id,
            accel: object.physics_accel,
            previous_accel: object.physics_previous_accel,
            turning: object.physics_turning,
            mass: object.physics_mass,
            extra_bounciness: object.physics_motion.extra_bounciness,
            velocity_magnitude_cache: object.velocity_magnitude_cache,
            apply_friction_2d_when_airborne: object.physics_motion.apply_friction_2d_when_airborne,
            stick_to_ground: object.physics_motion.stick_to_ground,
            allow_to_fall: object.physics_motion.allow_to_fall,
            is_in_freefall: object.physics_motion.is_in_freefall,
            was_airborne_last_frame: object.physics_motion.was_airborne_last_frame,
            immune_to_falling_damage: object.immune_to_falling_damage,
            pending_ground_collide: object.physics_motion.pending_ground_collide,
            landing_splat_done: object.physics_motion.landing_splat_done,
            shock_stun_frames: object.shock.stun_frames,
            shock_yaw_rate: object.shock.yaw_rate,
            shock_pitch_rate: object.shock.pitch_rate,
            shock_roll_rate: object.shock.roll_rate,
            shock_allow_bounce: object.shock.allow_bounce,
            shock_was_airborne: object.shock.was_airborne,
            shock_grounded_once: object.shock.grounded_once,
            shock_up_z: object.shock.up_z,
            current_overlap: object.collision_interaction.current_overlap,
            previous_overlap: object.collision_interaction.previous_overlap,
            ignore_collisions_with: object.collision_interaction.ignore_collisions_with,
            last_collidee: object.collision_interaction.last_collidee,
            motive_force_expires: object.motive_force_expires,
            extra_friction: object.physics_motion.extra_friction,
        }
    }

    pub(crate) fn apply(self, object: &mut Object) {
        object.physics_accel = self.accel;
        object.physics_previous_accel = self.previous_accel;
        object.physics_turning = self.turning;
        object.physics_mass = self.mass;
        object.physics_motion.extra_bounciness = self.extra_bounciness;
        object.velocity_magnitude_cache = self.velocity_magnitude_cache;
        object.physics_motion.apply_friction_2d_when_airborne = self.apply_friction_2d_when_airborne;
        object.physics_motion.stick_to_ground = self.stick_to_ground;
        object.physics_motion.allow_to_fall = self.allow_to_fall;
        object.physics_motion.is_in_freefall = self.is_in_freefall;
        object.physics_motion.was_airborne_last_frame = self.was_airborne_last_frame;
        object.immune_to_falling_damage = self.immune_to_falling_damage;
        object.physics_motion.pending_ground_collide = self.pending_ground_collide;
        object.physics_motion.landing_splat_done = self.landing_splat_done;
        object.shock.stun_frames = self.shock_stun_frames;
        object.shock.yaw_rate = self.shock_yaw_rate;
        object.shock.pitch_rate = self.shock_pitch_rate;
        object.shock.roll_rate = self.shock_roll_rate;
        object.shock.allow_bounce = self.shock_allow_bounce;
        object.shock.was_airborne = self.shock_was_airborne;
        object.shock.grounded_once = self.shock_grounded_once;
        object.shock.up_z = self.shock_up_z;
        object.collision_interaction.current_overlap = self.current_overlap;
        object.collision_interaction.previous_overlap = self.previous_overlap;
        object.collision_interaction.ignore_collisions_with = self.ignore_collisions_with;
        object.collision_interaction.last_collidee = self.last_collidee;
        object.motive_force_expires = self.motive_force_expires;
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
        src.last_damage_source = Some(ObjectId(9));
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
        assert_eq!(dst.last_damage_source, Some(ObjectId(9)));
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
        src.collision_interaction.current_overlap = Some(ObjectId(7));
        src.collision_interaction.previous_overlap = Some(ObjectId(8));
        src.collision_interaction.ignore_collisions_with = Some(ObjectId(3));
        src.motive_force_expires = 5;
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
        assert_eq!(dst.collision_interaction.current_overlap, Some(ObjectId(7)));
        assert_eq!(dst.collision_interaction.previous_overlap, Some(ObjectId(8)));
        assert_eq!(dst.collision_interaction.ignore_collisions_with, Some(ObjectId(3)));
        assert_eq!(dst.motive_force_expires, 5);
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
                physics.accel.x = f32::NAN;
            }
            let mut receiver = test_object();
            assert!(receiver.apply_object_lifecycle(&invalid).is_err());
            assert!(!receiver.front_crushed);
        }
    }
}
