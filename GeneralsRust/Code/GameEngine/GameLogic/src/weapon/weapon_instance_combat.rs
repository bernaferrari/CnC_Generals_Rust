//! Legacy object delivery. Sim decides travel, blast eligibility and damage.
//! The receiving world owns target identities and the deferred impact queue.

use super::{WeaponBonus, WeaponTemplate};
use crate::common::ObjectID;
use crate::object::{Object, ObjectError};
use crate::system::engine_stores::WorldServices;
use glam::Vec3;
use std::sync::{Arc, RwLock, Weak};

use super::shell_flight::{Flight,};

type Actor = Arc<RwLock<Object>>;

// Only a failure *before* the first damage callback may be retried.
pub(super) fn impact_lock_error<T>(err: std::sync::TryLockError<T>) -> ObjectError {
    match err {
        std::sync::TryLockError::WouldBlock => ObjectError::WeaponImpactBusy,
        std::sync::TryLockError::Poisoned(_) => ObjectError::LockPoisoned,
    }
}

/// A delayed shot must never follow a recycled numeric ID into a new unit.
#[derive(Debug)]
pub(super) struct Recipient {
    pub(super) id: ObjectID,
    pub(super) actor: Weak<RwLock<Object>>,
}

impl Recipient {
    pub(super) fn resolve(&self, world: &WorldServices) -> Option<Actor> {
        let actor = world.object_registry().get_object(self.id)?;
        self.actor.ptr_eq(&Arc::downgrade(&actor)).then_some(actor)
    }
}

#[derive(Debug)]
pub(crate) struct WeaponDelayedDamageInfo {
    pub(super) frame: u32,
    pub(super) template: Arc<WeaponTemplate>,
    pub(super) origin: ObjectID,
    pub(super) launcher: Weak<RwLock<Object>>,
    pub(super) target: Option<Recipient>,
    pub(super) point: Vec3,
    pub(super) bonus: WeaponBonus,
}

impl super::WeaponStore {
}

impl WeaponDelayedDamageInfo {
}

/// A missile can linger for its contrail after detonation. Taking its
/// payload transfers exactly one impact to the normal damage queue.
#[derive(Debug)]
pub(super) struct LiveProjectile {
    pub(super) id: ObjectID,
    pub(super) flight: Flight,
    pub(super) updated: u32,
    pub(super) actor: Option<super::interception::FlightActor>,
    pub(super) payload: Option<WeaponDelayedDamageInfo>,
}

/// Immutable render observation. No actor references or flight path copies.
#[derive(Clone, Debug)]
pub struct VisibleProjectile {
    pub id: ObjectID,
    pub shooter: ObjectID,
    pub target: Option<ObjectID>,
    pub position: Vec3,
    pub velocity: Vec3,
    pub goal: Vec3,
    pub homing: bool,
    pub age: f32,
    pub max_lifetime: f32,
    pub damage: f32,
    pub object_name: String,
    pub exhaust_name: String,
}

impl LiveProjectile {
    pub(super) fn visible(&self) -> Option<VisibleProjectile> {
        // MissileAIUpdate::detonate hides the mesh immediately, even while
        // KillSelfDelay keeps the projectile alive for the stream.
        let payload = self.payload.as_ref()?;
        let (motion, age, max_lifetime) = self.flight.presentation();
        Some(VisibleProjectile {
            id: self.id,
            shooter: payload.origin,
            target: payload.target.as_ref().map(|target| target.id),
            position: motion.position,
            velocity: motion.velocity,
            goal: motion.goal,
            homing: motion.homing,
            age,
            max_lifetime,
            damage: payload.template.get_primary_damage(&payload.bonus),
            object_name: payload.template.projectile_name.clone(),
            exhaust_name: payload.template.projectile_exhaust_names[0]
                .clone()
                .unwrap_or_default(),
        })
    }

    pub(super) fn sample(&self) -> (ObjectID, Vec3) {
        (self.id, self.flight.position())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::GeometryInfo;
    use crate::system::engine_stores::new_world_services;
    use game_engine::common::system::GeometryType;

    #[test]
    fn splash_uses_3d_sphere_edges_for_victim_and_shooter() {
        // PartitionManager.cpp:863-908 and Weapon.cpp:1283,1438. Both actors
        // have their origin at zero, sphere center at Z=4 and sphere radius 5.
        for (point, expected_health) in [
            (Vec3::new(10.0, 0.0, 4.0), 75.0),  // exactly on the primary edge
            (Vec3::new(10.0, 0.0, 0.0), 90.0),  // height moves it into secondary
            (Vec3::new(18.0, 0.0, 4.0), 90.0),  // only the sphere overlaps
            (Vec3::new(20.0, 0.0, 4.0), 100.0), // outer edge is excluded
        ] {
            let world = new_world_services();
            let actor = |id| {
                let mut object = Object::new_test(id, 100.0);
                object.bind_owner_world_for_test(&world);
                let mut geometry = GeometryInfo::default();
                geometry
                    .shape
                    .set(GeometryType::Cylinder, false, 8.0, 5.0, 5.0);
                object.set_geometry_info(geometry);
                let actor = Arc::new(RwLock::new(object));
                world.object_registry().register_object(id, &actor);
                actor
            };
            let source = actor(1);
            let victim = actor(2);
            let mut rule = WeaponTemplate::new("Splash".into());
            rule.primary_damage = 25.0;
            rule.primary_damage_radius = 5.0;
            rule.secondary_damage = 10.0;
            rule.secondary_damage_radius = 15.0;
            rule.affects_mask.insert(WeaponAffectsMask::SELF);
            let impact = WeaponDelayedDamageInfo {
                frame: 0,
                template: Arc::new(rule),
                origin: 1,
                launcher: Arc::downgrade(&source),
                target: None,
                point,
                bonus: WeaponBonus::new(),
            };
            impact.resolve(&world).unwrap();
            assert_eq!(
                [
                    victim.read().unwrap().get_health(),
                    source.read().unwrap().get_health()
                ],
                [expected_health; 2],
                "blast at {point:?}"
            );
        }
    }
}
