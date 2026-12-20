//! Squish collide module (stubbed to match external signatures).

use super::{CollideModule, CollisionError, Coord3D, GameObject, ObjectId};
use game_engine::common::thing::module::ModuleDataHandle;

pub use generals_sim::object::collide_data::SquishCollideModuleData;

/// Minimal no-op stub matching the external `SquishCollide` surface.
#[derive(Debug)]
pub struct SquishCollide;

impl SquishCollide {
    pub fn new(_owner_id: ObjectId, _module_data: ModuleDataHandle) -> Self {
        Self
    }
}

impl CollideModule for SquishCollide {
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
