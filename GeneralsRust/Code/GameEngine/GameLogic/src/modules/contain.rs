// ContainModuleInterface and Arc extension
//
// Split from `modules.rs` for module-size parity.
// Observable behavior is unchanged.

use std::borrow::Cow;

pub(crate) trait ContainModuleInterface: Send + Sync + std::fmt::Debug {

    fn release_object(&mut self, object_id: ObjectID) -> Result<(), String>;
    fn get_contained_objects(&self) -> Cow<'_, [ObjectID]>;

    /// Whether this container can be garrisoned (default: false).
    fn is_garrisonable(&self) -> bool {
        false
    }

    /// Returns the apparent controlling player when the container is garrisoned/stealth-contained.
    fn get_apparent_controlling_player(
        &self,
        _observing_player: Option<&Player>,
    ) -> Option<Arc<RwLock<Player>>> {
        None
    }

    /// Whether the container passes weapon bonus flags to passengers.
    fn passes_weapon_bonus_to_passengers(&self) -> bool {
        false
    }



    /// Return the special rider object for Overlord-style containers.
    fn friend_get_rider(&self) -> Option<ObjectID> {
        None
    }

    /// Get the rider ID for Overlord-style containers (alias for friend_get_rider).
    fn get_rider_id(&self) -> Option<ObjectID> {
        self.friend_get_rider()
    }
}

