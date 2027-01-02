//! Swept contact for virtual projectiles. Sim owns both shape intersection
//! and Weapon.cpp:642-731 mask admission. Legacy world coordinates are Z-up.

use crate::common::{KindOf, ObjectStatusTypes};
use crate::object::Object;
use generals_game_domain::{ObjectId, Team};
use generals_sim::combat::projectile_contact::{
    ProjectileContactObject, VerticalExtents,
};
use generals_sim::kind_of::KindOf as SimKind;
use glam::{Vec3, Vec3Swizzles};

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

