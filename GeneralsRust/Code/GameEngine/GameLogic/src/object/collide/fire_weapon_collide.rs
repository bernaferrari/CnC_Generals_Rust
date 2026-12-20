//! Fire Weapon Collision Module (stubbed to match external signatures).

use super::{CollideModule, CollisionError, Coord3D, GameObject, ObjectId};
use game_engine::common::thing::module::ModuleDataHandle;

pub use generals_sim::object::collide_data::FireWeaponCollideModuleData;

/// Minimal no-op stub matching the external `FireWeaponCollide` surface.
pub struct FireWeaponCollide;

impl FireWeaponCollide {
    pub fn new(
        _object_id: ObjectId,
        _module_data: ModuleDataHandle,
    ) -> Result<Self, CollisionError> {
        Ok(Self)
    }
}

impl CollideModule for FireWeaponCollide {
    fn on_collide(
        &mut self,
        _other: Option<&dyn GameObject>,
        _loc: &Coord3D,
        _normal: &Coord3D,
    ) -> Result<(), CollisionError> {
        Ok(())
    }

    fn would_like_to_collide_with(&self, _other: &dyn GameObject) -> bool {
        false
    }
}
