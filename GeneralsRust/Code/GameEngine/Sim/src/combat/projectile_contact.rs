//! Weapon.cpp contact admission and the contact search for virtual projectiles.

use crate::damage::CombatDamage;
use crate::kind_of::KindOf;
use crate::weapon::WeaponCollideMask;
use game_engine::common::game_common::Relationship;
use generals_game_domain::{ObjectId, Team};
use glam::Vec3;

/// Queries against objects in the world receiving the projectile callback.
pub trait ProjectileContactObject {
    fn object_id(&self) -> ObjectId;
    fn position(&self) -> Vec3;
    fn controller(&self) -> (Option<u32>, Team);
    fn contained_by(&self) -> Option<ObjectId>;
    fn producer(&self) -> Option<ObjectId>;
    fn is_kind_of(&self, kind: KindOf) -> bool;
    fn is_fence(&self) -> bool;
    fn has_parking_place(&self) -> bool;
    fn is_burned(&self) -> bool;
    fn is_sneaky_at(&self, frame: u32) -> bool;
    fn is_alive(&self) -> bool;
    fn is_under_construction(&self) -> bool;
    fn selection_radius(&self) -> f32;
    fn vertical_extents(&self) -> VerticalExtents;
}

/// Distances from the object's origin to its lower and upper bounds.
#[derive(Clone, Copy)]
pub struct VerticalExtents {
    pub below: f32,
    pub above: f32,
}

/// Weapon contact inputs shared by registered and virtual projectiles.
#[derive(Clone, Copy)]
pub struct ProjectileCollision {
    pub id: ObjectId,
    pub launcher: ObjectId,
    pub intended: Option<ObjectId>,
    pub mask: WeaponCollideMask,
    pub damage_type: CombatDamage,
}

impl ProjectileCollision {
    /// WeaponTemplate::shouldProjectileCollideWith (Weapon.cpp:642–731).
    /// The partition has already confirmed geometric contact.
    pub fn accepts_object<'a, T: ProjectileContactObject + 'a>(
        &self,
        target: ObjectId,
        frame: u32,
        object: impl Fn(ObjectId) -> Option<&'a T>,
        relationship: impl FnOnce(&T, &T) -> Option<Relationship>,
    ) -> bool {
        let (Some(projectile), Some(other)) = (object(self.id), object(target)) else {
            return false;
        };
        if self.intended == Some(target) {
            return true;
        }
        if target == self.launcher
            || object(self.launcher).and_then(T::contained_by) == Some(target)
        {
            return false;
        }
        if self.ignores_burned(other) {
            return false;
        }
        if shields_parked_target(target, other, || self.intended.and_then(&object)) {
            return false;
        }
        if other.is_sneaky_at(frame) {
            return false;
        }
        let mask = self.mask;
        let matches_kind = self.accepts_structure_or_fence(projectile.controller(), other)
            || (mask.contains(WeaponCollideMask::SHRUBBERY) && other.is_kind_of(KindOf::Shrubbery))
            || (mask.contains(WeaponCollideMask::PROJECTILE)
                && other.is_kind_of(KindOf::Projectile))
            || (mask.contains(WeaponCollideMask::SMALL_MISSILES)
                && other.is_kind_of(KindOf::SmallMissile))
            || (mask.contains(WeaponCollideMask::BALLISTIC_MISSILES)
                && other.is_kind_of(KindOf::BallisticMissile));
        matches_kind
            || (mask.contains(WeaponCollideMask::ALLIES | WeaponCollideMask::ENEMIES)
                && match relationship(projectile, other) {
                    Some(Relationship::Allies) => mask.contains(WeaponCollideMask::ALLIES),
                    Some(Relationship::Enemies) => mask.contains(WeaponCollideMask::ENEMIES),
                    _ => false,
                })
    }

    /// Select the nearest eligible obstacle along `prev_position -> position`
    /// (structures/fences and, when permitted by `WeaponCollideMask`, enemy/ally
    /// units). A virtual shot can then hit its intended target by proximity.
    pub fn find_virtual_contact<'a, T, I>(
        &self,
        flight: VirtualProjectileContact,
        frame: u32,
        object: impl Fn(ObjectId) -> Option<&'a T>,
        relationship: impl Fn((Option<u32>, Team), &T) -> Option<Relationship>,
        registered: impl FnOnce() -> I,
    ) -> Option<(ObjectId, Vec3)>
    where
        T: ProjectileContactObject + 'a,
        I: Iterator<Item = (&'a ObjectId, &'a T)>,
    {
        let intended = self.intended.and_then(&object);
        let check_structures = projectile_collides_structures_or_fences(self.mask.bits());
        let check_allies = self.mask.contains(WeaponCollideMask::ALLIES);
        let check_enemies = self.mask.contains(WeaponCollideMask::ENEMIES);
        if check_structures || check_allies || check_enemies {
            let launcher = object(self.launcher);
            let (owner, team) = launcher.map_or(flight.launch_controller, T::controller);
            let controller = (owner.or(flight.launch_controller.0), team);
            let launcher_container = launcher.and_then(T::contained_by);
            let seg_min_x = flight.prev_position.x.min(flight.position.x);
            let seg_max_x = flight.prev_position.x.max(flight.position.x);
            let seg_min_z = flight.prev_position.z.min(flight.position.z);
            let seg_max_z = flight.prev_position.z.max(flight.position.z);
            let mut best: Option<(f32, ObjectId, Vec3)> = None;
            for (&id, other) in registered() {
                if id == self.id
                    || id == self.launcher
                    || Some(id) == self.intended
                    || Some(id) == launcher_container
                    || !other.is_alive()
                    || other.is_under_construction()
                {
                    continue;
                }
                let other_pos = other.position();
                let pad = other.selection_radius().max(8.0);
                if other_pos.x + pad < seg_min_x
                    || other_pos.x - pad > seg_max_x
                    || other_pos.z + pad < seg_min_z
                    || other_pos.z - pad > seg_max_z
                {
                    continue;
                }
                let structure_hit =
                    check_structures && self.accepts_structure_or_fence(controller, other);
                let unit_hit = !structure_hit
                    && (check_allies || check_enemies)
                    && !other.is_kind_of(KindOf::Structure)
                    && !other.is_fence()
                    && !other.is_kind_of(KindOf::Projectile)
                    && match relationship(controller, other) {
                        Some(Relationship::Allies) => check_allies,
                        Some(Relationship::Enemies) => check_enemies,
                        _ => false,
                    };
                if !structure_hit && !unit_hit {
                    continue;
                }
                let Some(t) = flight.segment_hit_t(other) else {
                    continue;
                };
                if self.ignores_burned(other)
                    || other.is_sneaky_at(frame)
                    || shields_parked_target(id, other, || intended)
                {
                    continue;
                }
                if best.is_none_or(|(best_t, _, _)| t < best_t) {
                    let hit_pos = flight.prev_position.lerp(flight.position, t);
                    best = Some((t, id, hit_pos));
                }
            }
            if let Some((_, id, hit_pos)) = best {
                return Some((id, hit_pos));
            }
        }
        let target = intended?;
        if let Some(t) = flight.segment_hit_t(target) {
            return Some((
                target.object_id(),
                flight.prev_position.lerp(flight.position, t),
            ));
        }
        (flight.position.distance(target.position()) <= 5.0)
            .then_some((target.object_id(), flight.position))
    }

    fn accepts_structure_or_fence(
        &self,
        (owner, team): (Option<u32>, Team),
        other: &impl ProjectileContactObject,
    ) -> bool {
        let (other_owner, other_team) = other.controller();
        projectile_collides_with_structure_or_fence(
            self.mask.bits(),
            other.is_kind_of(KindOf::Structure),
            other.is_fence(),
            projectile_structure_same_controller(owner, other_owner, team == other_team),
        )
    }

    fn ignores_burned(&self, other: &impl ProjectileContactObject) -> bool {
        matches!(
            self.damage_type,
            CombatDamage::Flame | CombatDamage::ParticleBeam
        ) && other.is_burned()
    }
}

fn shields_parked_target<'a, T: ProjectileContactObject + 'a>(
    id: ObjectId,
    other: &T,
    intended: impl FnOnce() -> Option<&'a T>,
) -> bool {
    other.is_kind_of(KindOf::FSAirfield)
        && other.has_parking_place()
        && intended().is_some_and(|target| {
            target.producer() == Some(id) || target.contained_by() == Some(id)
        })
}

/// Pose and launch controller kept by a projectile without a registered actor.
pub struct VirtualProjectileContact {
    pub prev_position: Vec3,
    pub position: Vec3,
    pub vertical_extents: Option<VerticalExtents>,
    pub launch_controller: (Option<u32>, Team),
}

impl VirtualProjectileContact {
    /// Swept 3D segment test (`prev_position -> position`) against `other`'s
    /// horizontal cylinder and vertical extents, returning the earliest
    /// normalized impact parameter `t in [0, 1]`.
    pub fn segment_hit_t(&self, other: &impl ProjectileContactObject) -> Option<f32> {
        let a = self.prev_position;
        let b = self.position;
        let other_pos = other.position();
        let ab_x = b.x - a.x;
        let ab_z = b.z - a.z;
        let len_sq = ab_x * ab_x + ab_z * ab_z;
        let t = if len_sq > 1e-6 {
            (((other_pos.x - a.x) * ab_x + (other_pos.z - a.z) * ab_z) / len_sq).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let closest = a.lerp(b, t);
        let dx = closest.x - other_pos.x;
        let dz = closest.z - other_pos.z;
        let radius = if other.is_kind_of(KindOf::Structure) || other.is_fence() {
            other.selection_radius().max(8.0)
        } else {
            other.selection_radius().max(4.0)
        };
        if dx * dx + dz * dz > radius * radius {
            return None;
        }
        let Some(geometry) = self.vertical_extents else {
            return Some(t);
        };
        let other_geometry = other.vertical_extents();
        let top = closest.y + geometry.above;
        let bottom = closest.y - geometry.below;
        let other_top = other_pos.y + other_geometry.above;
        let other_bottom = other_pos.y - other_geometry.below;
        (top >= other_bottom && bottom <= other_top).then_some(t)
    }
}

/// Whether a structure or a fence can intercept a virtual shot.
pub fn projectile_collides_structures_or_fences(mask: u32) -> bool {
    WeaponCollideMask::new(mask).contains(
        WeaponCollideMask::STRUCTURES
            | WeaponCollideMask::WALLS
            | WeaponCollideMask::CONTROLLED_STRUCTURES,
    )
}

/// C++ controlling-player equality. Runtime objects without a player use team identity.
pub fn projectile_structure_same_controller(
    projectile_owner: Option<u32>,
    structure_owner: Option<u32>,
    same_team: bool,
) -> bool {
    match (projectile_owner, structure_owner) {
        (Some(a), Some(b)) => a == b,
        _ => same_team,
    }
}

/// C++ Weapon.cpp:716–730 treats FenceWidth independently of structure kind and controller.
pub fn projectile_collides_with_structure_or_fence(
    mask: u32,
    is_structure: bool,
    is_fence: bool,
    same_controller: bool,
) -> bool {
    let mask = WeaponCollideMask::new(mask);
    let structure_bit = if same_controller {
        WeaponCollideMask::CONTROLLED_STRUCTURES
    } else {
        WeaponCollideMask::STRUCTURES
    };
    (is_structure && mask.contains(structure_bit))
        || (is_fence && mask.contains(WeaponCollideMask::WALLS))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TestObj {
        id: ObjectId,
        pos: Vec3,
        team: Team,
        structure: bool,
        radius: f32,
        height: f32,
    }

    impl ProjectileContactObject for TestObj {
        fn object_id(&self) -> ObjectId {
            self.id
        }
        fn position(&self) -> Vec3 {
            self.pos
        }
        fn controller(&self) -> (Option<u32>, Team) {
            (None, self.team)
        }
        fn contained_by(&self) -> Option<ObjectId> {
            None
        }
        fn producer(&self) -> Option<ObjectId> {
            None
        }
        fn is_kind_of(&self, kind: KindOf) -> bool {
            self.structure && kind == KindOf::Structure
        }
        fn is_fence(&self) -> bool {
            false
        }
        fn has_parking_place(&self) -> bool {
            false
        }
        fn is_burned(&self) -> bool {
            false
        }
        fn is_sneaky_at(&self, _frame: u32) -> bool {
            false
        }
        fn is_alive(&self) -> bool {
            true
        }
        fn is_under_construction(&self) -> bool {
            false
        }
        fn selection_radius(&self) -> f32 {
            self.radius
        }
        fn vertical_extents(&self) -> VerticalExtents {
            VerticalExtents {
                below: 0.0,
                above: self.height,
            }
        }
    }

    fn rel((_o, src_team): (Option<u32>, Team), other: &TestObj) -> Option<Relationship> {
        Some(if src_team == other.team {
            Relationship::Allies
        } else {
            Relationship::Enemies
        })
    }

    #[test]
    fn swept_segment_catches_fast_shell_passing_through_building_or_enemy_unit() {
        let building = TestObj {
            id: ObjectId(10),
            pos: Vec3::new(25.0, 0.0, 0.0),
            team: Team::GLA,
            structure: true,
            radius: 8.0,
            height: 20.0,
        };
        let enemy_tank = TestObj {
            id: ObjectId(11),
            pos: Vec3::new(15.0, 0.0, 0.0),
            team: Team::GLA,
            structure: false,
            radius: 6.0,
            height: 10.0,
        };
        let ally_tank = TestObj {
            id: ObjectId(12),
            pos: Vec3::new(10.0, 0.0, 0.0),
            team: Team::USA,
            structure: false,
            radius: 6.0,
            height: 10.0,
        };
        let target = TestObj {
            id: ObjectId(20),
            pos: Vec3::new(100.0, 0.0, 0.0),
            team: Team::GLA,
            structure: false,
            radius: 6.0,
            height: 10.0,
        };
        let objs = [
            (building.id, &building),
            (enemy_tank.id, &enemy_tank),
            (ally_tank.id, &ally_tank),
            (target.id, &target),
        ];
        let lookup = |id| objs.iter().find(|(oid, _)| *oid == id).map(|(_, o)| *o);

        // Fast shell jumps x = 0 -> x = 50 in one tick (completely past both x=15 and x=25).
        let flight = VirtualProjectileContact {
            prev_position: Vec3::new(0.0, 5.0, 0.0),
            position: Vec3::new(50.0, 5.0, 0.0),
            vertical_extents: Some(VerticalExtents {
                below: 0.5,
                above: 0.5,
            }),
            launch_controller: (None, Team::USA),
        };

        // ENEMIES + STRUCTURES mask: hits nearest enemy tank at x=15 (not ally at x=10, not building behind at x=25).
        let collision = ProjectileCollision {
            id: ObjectId(99),
            launcher: ObjectId(1),
            intended: Some(target.id),
            mask: WeaponCollideMask::new(WeaponCollideMask::STRUCTURES | WeaponCollideMask::ENEMIES),
            damage_type: CombatDamage::Explosive,
        };
        let hit = collision
            .find_virtual_contact(
                flight,
                1,
                lookup,
                rel,
                || objs.iter().map(|(id, o)| (id, *o)),
            )
            .expect("swept shell must hit intervening enemy tank");
        assert_eq!(hit.0, enemy_tank.id);
        assert!((hit.1.x - 15.0).abs() < 1e-3);

        // STRUCTURES-only mask: passes through units, still intercepts the building at x=25.
        let structs_only = ProjectileCollision {
            mask: WeaponCollideMask::new(WeaponCollideMask::STRUCTURES),
            ..collision
        };
        let hit_struct = structs_only
            .find_virtual_contact(
                VirtualProjectileContact {
                    prev_position: Vec3::new(0.0, 5.0, 0.0),
                    position: Vec3::new(50.0, 5.0, 0.0),
                    vertical_extents: Some(VerticalExtents {
                        below: 0.5,
                        above: 0.5,
                    }),
                    launch_controller: (None, Team::USA),
                },
                1,
                lookup,
                rel,
                || objs.iter().map(|(id, o)| (id, *o)),
            )
            .expect("swept shell must hit building between prev and curr positions");
        assert_eq!(hit_struct.0, building.id);
        assert!((hit_struct.1.x - 25.0).abs() < 1e-3);
    }
}
