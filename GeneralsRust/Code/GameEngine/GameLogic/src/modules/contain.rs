// ContainModuleInterface and Arc extension
//
// Split from `modules.rs` for module-size parity.
// Observable behavior is unchanged.

use std::borrow::Cow;

pub(crate) trait ContainModuleInterface: Send + Sync + std::fmt::Debug {

    fn release_object(&mut self, object_id: ObjectID) -> Result<(), String>;
    fn get_contained_objects(&self) -> Cow<'_, [ObjectID]>;

    /// Whether this container encloses (hides/masks) the given contained object.
    ///
    /// C++ reference: `ContainModuleInterface::isEnclosingContainerFor`.
    ///
    /// Most containers enclose their passengers; specialized riders (e.g. Overlord/Helix payloads)
    /// are expected to override this to return `false` for visible riders.
    fn is_enclosing_container_for(&self, _obj: &Object) -> bool {
        true
    }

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

    /// Notify container that its owning object has been captured.
    /// Matches C++ `ContainModuleInterface::onCapture`.
    fn on_capture(
        &mut self,
        _owner: &Object,
        _old_owner: Option<&Arc<RwLock<Player>>>,
        _new_owner: Option<&Arc<RwLock<Player>>>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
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

