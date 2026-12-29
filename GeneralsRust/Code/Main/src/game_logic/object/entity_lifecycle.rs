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
        object.life.death_effects.fire_weapon_when_dead_fired
    }

    pub(crate) fn from_object(object: &Object) -> Self {
        Self {
            fired: object.life.death_effects.fire_weapon_when_dead_fired,
        }
    }

    pub(crate) fn apply(self, object: &mut Object) {
        object.life.death_effects.fire_weapon_when_dead_fired = self.fired;
    }
}

impl CreateObjectDieTransfer {
    pub(crate) fn present(object: &Object) -> bool {
        object.life.death_effects.create_object_die_transfer_damage != 0.0
    }

    pub(crate) fn from_object(object: &Object) -> Self {
        Self {
            transfer_damage: object.life.death_effects.create_object_die_transfer_damage,
        }
    }

    pub(crate) fn apply(self, object: &mut Object) {
        object.life.death_effects.create_object_die_transfer_damage = self.transfer_damage;
    }
}

impl SpecialPowerCooldown {
    pub(crate) fn present(object: &Object) -> bool {
        !object.abilities.powers.special_power_ready
            || object.abilities.powers.special_power_cooldown != 0.0
            || object.abilities.powers.special_power_cooldown_remaining != 0.0
            || !object.abilities.special_powers.cooldowns.is_empty()
            || !object.abilities.special_powers.paused.is_empty()
            || !object.abilities.special_powers.authored_public_timer_registered.is_empty()
            || object.abilities.special_powers.override_destination.is_some()
            || object.abilities.special_powers.override_type.is_some()
    }

    pub(crate) fn from_object(object: &Object) -> Self {
        Self {
            ready: object.abilities.powers.special_power_ready,
            cooldown: object.abilities.powers.special_power_cooldown,
            remaining: object.abilities.powers.special_power_cooldown_remaining,
            per_power: object
                .abilities.special_powers.cooldowns
                .iter()
                .filter(|(_, remaining)| **remaining > 0.0)
                .map(|(power, &remaining)| (power.clone(), remaining))
                .collect(),
            paused: object
                .abilities.special_powers.paused
                .iter()
                .filter(|(_, count)| **count > 0)
                .map(|(power, &count)| (power.clone(), count))
                .collect(),
            public_timer_registrations: object
                .abilities.special_powers.authored_public_timer_registered
                .iter()
                .map(|&index| {
                    (index, object.abilities.special_powers.authored_public_timer_hidden_by_science.contains(&index))
                })
                .collect(),
            override_destination: object.abilities.special_powers.override_destination,
            override_type: object.abilities.special_powers.override_type.clone(),
        }
    }

    pub(crate) fn apply(self, object: &mut Object) {
        object.abilities.powers.special_power_ready = self.ready;
        object.abilities.powers.special_power_cooldown = self.cooldown;
        object.abilities.powers.special_power_cooldown_remaining = self.remaining;
        object.abilities.special_powers.cooldowns = self.per_power.into_iter().collect();
        object.abilities.special_powers.paused = self.paused.into_iter().collect();
        object.abilities.special_powers.authored_public_timer_registered =
            self.public_timer_registrations.keys().copied().collect();
        object.abilities.special_powers.authored_public_timer_hidden_by_science = self
            .public_timer_registrations
            .into_iter()
            .filter_map(|(index, hidden)| hidden.then_some(index))
            .collect();
        object.abilities.special_powers.override_destination = self.override_destination;
        object.abilities.special_powers.override_type = self.override_type;
    }
}

impl WeaponLockResidual {
    pub(crate) fn present(object: &Object) -> bool {
        object.armament.firing.weapon_lock_type != WeaponLockType::NotLocked || object.armament.firing.weapon_lock_slot != 0
    }

    pub(crate) fn from_object(object: &Object) -> Self {
        Self {
            lock_type: object.armament.firing.weapon_lock_type,
            slot: object.armament.firing.weapon_lock_slot,
        }
    }

    pub(crate) fn apply(self, object: &mut Object) {
        object.armament.firing.weapon_lock_type = self.lock_type;
        object.armament.firing.weapon_lock_slot = self.slot;
    }
}

impl EmoticonSurrender {
    pub(crate) fn present(object: &Object) -> bool {
        !object.display.appearance.emoticon.name.is_empty()
            || object.display.appearance.emoticon.frames_left != 0
            || object.orders.is_surrendered
    }

    pub(crate) fn from_object(object: &Object) -> Self {
        Self {
            emoticon_name: object.display.appearance.emoticon.name.clone(),
            frames_left: object.display.appearance.emoticon.frames_left,
            surrendered: object.orders.is_surrendered,
        }
    }

    pub(crate) fn apply(self, object: &mut Object) {
        object.display.appearance.emoticon.name = self.emoticon_name;
        object.display.appearance.emoticon.frames_left = self.frames_left;
        object.orders.is_surrendered = self.surrendered;
    }
}

impl ActiveBodyCrush {
    pub(crate) fn present(object: &Object) -> bool {
        object.active_body_ledger.front_crushed
            || object.active_body_ledger.back_crushed
            || object.active_body_ledger.indestructible
            || object.condition.damage.last_damage_source.is_some()
            || object.active_body_ledger.last_damage_timestamp.is_some()
            || object.active_body_ledger.last_healing_timestamp.is_some()
    }

    pub(crate) fn from_object(object: &Object) -> Self {
        Self {
            front_crushed: object.active_body_ledger.front_crushed,
            back_crushed: object.active_body_ledger.back_crushed,
            indestructible: object.active_body_ledger.indestructible,
            last_damage_source: object.condition.damage.last_damage_source,
            last_damage_timestamp: object.active_body_ledger.last_damage_timestamp,
            last_healing_timestamp: object.active_body_ledger.last_healing_timestamp,
        }
    }

    pub(crate) fn apply(self, object: &mut Object) {
        object.active_body_ledger.front_crushed = self.front_crushed;
        object.active_body_ledger.back_crushed = self.back_crushed;
        object.active_body_ledger.indestructible = self.indestructible;
        object.condition.damage.last_damage_source = self.last_damage_source;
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
            pending_velocity_change: object.motion.physics.pending_velocity_change,
            last_velocity_change: object.motion.physics.last_velocity_change,
            turning: object.motion.physics.physics_turning,
            mass: object.motion.physics.physics_mass,
            extra_bounciness: object.motion.physics_motion.extra_bounciness,
            apply_friction_2d_when_airborne: object.motion.physics_motion.apply_friction_2d_when_airborne,
            stick_to_ground: object.motion.physics_motion.stick_to_ground,
            allow_to_fall: object.motion.physics_motion.allow_to_fall,
            is_in_freefall: object.motion.physics_motion.is_in_freefall,
            was_airborne_last_frame: object.motion.physics_motion.was_airborne_last_frame,
            immune_to_falling_damage: object.motion.collision.immune_to_falling_damage,
            pending_ground_collide: object.motion.physics_motion.pending_ground_collide,
            landing_splat_done: object.motion.physics_motion.landing_splat_done,
            shock: object.motion.shock.continuation(),
            collision: object.motion.collision.collision_interaction,
            motive_force_expires: object.motion.physics.motive_force_expires,
            extra_friction: object.motion.physics_motion.extra_friction,
        }
    }

    pub(crate) fn apply(self, object: &mut Object) {
        object.motion.physics.pending_velocity_change = self.pending_velocity_change;
        object.motion.physics.last_velocity_change = self.last_velocity_change;
        object.motion.physics.physics_turning = self.turning;
        object.motion.physics.physics_mass = self.mass;
        object.motion.physics_motion.extra_bounciness = self.extra_bounciness;
        object.motion.physics_motion.apply_friction_2d_when_airborne = self.apply_friction_2d_when_airborne;
        object.motion.physics_motion.stick_to_ground = self.stick_to_ground;
        object.motion.physics_motion.allow_to_fall = self.allow_to_fall;
        object.motion.physics_motion.is_in_freefall = self.is_in_freefall;
        object.motion.physics_motion.was_airborne_last_frame = self.was_airborne_last_frame;
        object.motion.collision.immune_to_falling_damage = self.immune_to_falling_damage;
        object.motion.physics_motion.pending_ground_collide = self.pending_ground_collide;
        object.motion.physics_motion.landing_splat_done = self.landing_splat_done;
        object.motion.shock.apply_continuation(self.shock);
        object.motion.collision.collision_interaction = self.collision;
        object.motion.physics.motive_force_expires = self.motive_force_expires;
        object.motion.physics_motion.extra_friction = self.extra_friction;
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
        src.active_body_ledger.front_crushed = true;
        src.active_body_ledger.indestructible = true;
        src.condition.damage.last_damage_source = Some(ObjectId(9));
        src.active_body_ledger.last_damage_timestamp = Some(44);
        src.apply_crush_die_model_conditions();
        let envelope = src
            .capture_object_lifecycle()
            .expect("valid lifecycle capture");
        assert!(envelope.components.active_body.is_some());

        let mut dst = test_object();
        dst.apply_object_lifecycle(&envelope)
            .expect("apply");
        assert!(dst.active_body_ledger.front_crushed);
        assert!(!dst.active_body_ledger.back_crushed);
        assert!(dst.active_body_ledger.indestructible);
        assert_eq!(dst.condition.damage.last_damage_source, Some(ObjectId(9)));
        assert_eq!(dst.active_body_ledger.last_damage_timestamp, Some(44));
        assert!(host_model_condition_has(
            dst.model_condition_bits,
            MC_BIT_FRONTCRUSHED
        ));
    }

    #[test]
    fn physics_stun_and_overlap_round_trip() {
        let mut src = test_object();
        src.motion.shock.stun_frames = 40;
        src.motion.shock.yaw_rate = 0.3;
        src.motion.shock.pitch_rate = -0.1;
        src.motion.collision.collision_interaction.current_overlap = Some(ObjectId(7));
        src.motion.collision.collision_interaction.previous_overlap = Some(ObjectId(8));
        src.motion.collision.collision_interaction.ignore_collisions_with = Some(ObjectId(3));
        src.motion.physics.motive_force_expires = 5;
        src.motion.physics_motion.extra_friction = -0.02;
        src.refresh_model_condition_bits();
        let envelope = src
            .capture_object_lifecycle()
            .expect("valid lifecycle capture");
        assert!(envelope.components.physics.is_some());

        let mut dst = test_object();
        dst.apply_object_lifecycle(&envelope)
            .expect("apply");
        assert_eq!(dst.motion.shock.stun_frames, 40);
        assert!((dst.motion.shock.yaw_rate - 0.3).abs() < 1e-6);
        assert_eq!(dst.motion.collision.collision_interaction.current_overlap, Some(ObjectId(7)));
        assert_eq!(dst.motion.collision.collision_interaction.previous_overlap, Some(ObjectId(8)));
        assert_eq!(dst.motion.collision.collision_interaction.ignore_collisions_with, Some(ObjectId(3)));
        assert_eq!(dst.motion.physics.motive_force_expires, 5);
        assert!((dst.motion.physics_motion.extra_friction + 0.02).abs() < 1e-6);
        assert!(host_model_condition_has(
            dst.model_condition_bits,
            MC_BIT_STUNNED_FLAILING
        ));
    }

    #[test]
    fn invalid_physics_is_rejected_before_other_modules_mutate_owner() {
        let mut source = test_object();
        source.active_body_ledger.front_crushed = true;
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
            assert!(!receiver.active_body_ledger.front_crushed);
        }
    }
}
