//! Swept contact for virtual projectiles. Sim owns both shape intersection
//! and Weapon.cpp:642-731 mask admission. Legacy world coordinates are Z-up.

use crate::common::{KindOf, ObjectID, ObjectStatusTypes};
use crate::object::Object;
use crate::system::engine_stores::WorldServices;
use crate::weapon::{
    WeaponCollideMask,
    weapon_instance_combat::{LiveProjectile, Recipient, WeaponDelayedDamageInfo},
};
use generals_game_domain::{ObjectId, Team};
use generals_sim::combat::projectile_contact::{
    ProjectileCollision, ProjectileContactObject, VerticalExtents, VirtualProjectileContact,
};
use generals_sim::damage::CombatDamage;
use generals_sim::kind_of::KindOf as SimKind;
use glam::{Vec3, Vec3Swizzles};
use std::sync::{Arc, RwLock};

impl ProjectileContactObject for Object {
    fn object_id(&self) -> ObjectId {
        ObjectId(self.get_id())
    }
    fn position(&self) -> Vec3 {
        self.get_position().xzy()
    }
    fn controller(&self) -> (Option<u32>, Team) {
        // Core stores exact player IDs. Objects without a controller are neutral.
        (self.get_controlling_player_id(), Team::Neutral)
    }
    fn contained_by(&self) -> Option<ObjectId> {
        self.get_contained_by().map(ObjectId)
    }
    fn producer(&self) -> Option<ObjectId> {
        Some(ObjectId(self.get_producer_id()))
    }
    fn is_kind_of(&self, kind: SimKind) -> bool {
        self.is_kind_of(match kind {
            SimKind::Structure => KindOf::Structure,
            SimKind::Projectile => KindOf::Projectile,
            SimKind::SmallMissile => KindOf::SmallMissile,
            SimKind::BallisticMissile => KindOf::BallisticMissile,
            SimKind::Shrubbery => KindOf::Shrubbery,
            SimKind::FSAirfield => KindOf::FSAirfield,
            _ => return false,
        })
    }
    fn is_fence(&self) -> bool {
        self.get_template().get_fence_width() > 0.0
    }
    fn has_parking_place(&self) -> bool {
        self.with_parking_place_behavior(|_| ()).is_some()
    }
    fn is_burned(&self) -> bool {
        self.test_status(ObjectStatusTypes::Burned)
    }
    fn is_sneaky_at(&self, _frame: u32) -> bool {
        self.get_ai().is_some_and(|ai| {
            ai.try_lock()
                .is_ok_and(|a| a.get_sneaky_targeting_offset(&mut Vec3::default()))
        })
    }
    fn is_alive(&self) -> bool {
        !self.is_effectively_dead() && !self.is_destroyed()
    }
    fn is_under_construction(&self) -> bool {
        self.is_under_construction()
    }
    fn selection_radius(&self) -> f32 {
        self.get_geometry_info().get_bounding_circle_radius()
    }
    fn vertical_extents(&self) -> VerticalExtents {
        let shape = self.get_geometry_info();
        VerticalExtents {
            below: shape.get_max_height_below_position(),
            above: shape.get_max_height_above_position(),
        }
    }
}

struct Candidate {
    id: ObjectId,
    actor: Arc<RwLock<Object>>,
    min: glam::Vec2,
    max: glam::Vec2,
}

#[derive(Default)]
pub(crate) struct ContactScene(Vec<Candidate>);

impl ContactScene {
    /// Bound the search once per update, not once per flight sample. Preserve
    /// stable object order for exact ties between two eligible contacts.
    pub(crate) fn capture(world: &WorldServices, shots: &[LiveProjectile]) -> Self {
        let bits = shots
            .iter()
            .filter_map(|s| s.payload.as_ref())
            .fold(0, |bits, hit| bits | hit.template.collide_mask.bits());
        if bits == 0 {
            return Self::default();
        }
        let registry = world.object_registry();
        let mut candidates = Vec::new();
        let ordinary = WeaponCollideMask::new(bits)
            .contains(WeaponCollideMask::ALLIES | WeaponCollideMask::ENEMIES);
        for id in registry.get_all_object_ids() {
            let Some(actor) = registry.get_object(id) else {
                continue;
            };
            let Ok(unit) = actor.try_read() else { continue };
            if !unit.is_alive()
                || unit.is_under_construction()
                || unit.test_status(ObjectStatusTypes::NoCollisions)
                || unit.is_kind_of(KindOf::NoCollide)
                || (!ordinary
                    && !unit.is_fence()
                    && !unit.is_any_kind_of(&[
                        KindOf::Structure,
                        KindOf::Projectile,
                        KindOf::Shrubbery,
                        KindOf::SmallMissile,
                        KindOf::BallisticMissile,
                    ]))
            {
                continue;
            }
            let center = unit.get_position().truncate();
            let pad = glam::Vec2::splat(unit.selection_radius().max(8.0));
            drop(unit);
            candidates.push(Candidate {
                id: ObjectId(id),
                actor,
                min: center - pad,
                max: center + pad,
            });
        }
        candidates.sort_unstable_by_key(|c| c.id);
        Self(candidates)
    }

    pub(crate) fn first(
        &self,
        id: ObjectID,
        hit: &WeaponDelayedDamageInfo,
        projectile: Option<&Object>,
        target: Option<&Object>,
        frame: u32,
        travel: [Vec3; 2],
    ) -> Option<(Recipient, Vec3)> {
        let [from, to] = travel;
        if self.0.is_empty() || from == to || hit.template.collide_mask.bits() == 0 {
            return None;
        }
        let launcher = hit.launcher.upgrade();
        let launcher = launcher.as_ref().and_then(|actor| actor.try_read().ok());
        let body = projectile.or(launcher.as_deref())?;
        let rule = ProjectileCollision {
            id: ObjectId(id),
            launcher: ObjectId(hit.origin),
            intended: target.map(Object::object_id),
            mask: hit.template.collide_mask,
            damage_type: CombatDamage::from_store(hit.template.damage_type),
        };
        let sweep = VirtualProjectileContact {
            prev_position: from.xzy(),
            position: to.xzy(),
            vertical_extents: Some(projectile.map_or(
                VerticalExtents {
                    below: 0.,
                    above: 0.,
                },
                Object::vertical_extents,
            )),
            launch_controller: body.controller(),
        };
        let min = from.min(to).truncate();
        let max = from.max(to).truncate();
        let mut best: Option<(f32, &Candidate)> = None;
        for other in &self.0 {
            if other.id == rule.id
                || other.id == rule.launcher
                || Some(other.id) == rule.intended
                || other.max.cmplt(min).any()
                || other.min.cmpgt(max).any()
            {
                continue;
            }
            let Ok(unit) = other.actor.try_read() else {
                continue;
            };
            let Some(fraction) = sweep.segment_hit_t(&*unit) else {
                continue;
            };
            if best.is_some_and(|(t, _)| t <= fraction) {
                continue;
            }
            if rule.accepts_object(
                other.id,
                frame,
                |query| {
                    if query == rule.id {
                        Some(body)
                    } else if query == other.id {
                        Some(&unit)
                    } else if query == rule.launcher {
                        launcher.as_deref()
                    } else {
                        target.filter(|unit| unit.object_id() == query)
                    }
                },
                |a, b| Some(a.relationship_to(b)),
            ) {
                best = Some((fraction, other));
            }
        }
        let (fraction, other) = best?;
        Some((
            Recipient {
                id: other.id.0,
                actor: Arc::downgrade(&other.actor),
            },
            from.lerp(to, fraction),
        ))
    }
}
