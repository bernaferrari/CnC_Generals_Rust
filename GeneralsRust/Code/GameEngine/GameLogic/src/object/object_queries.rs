//! Split-out inherent `queries, containment, player/group, stealth helpers` methods for [`Object`].
//!
//! Child of `object` so private `Object` fields remain visible.


use super::*;

impl Object {
    /// Resolve only the retained team identity of this object; never select a global factory.
    pub(crate) fn controlling_player_id_from_pin(&self) -> Result<Option<u32>, String> {
        match (&self.membership.pin, self.membership.id) {
            (Some(team), _) => Ok(team
                .read()
                .map_err(|_| "owned team poisoned")?
                .get_controlling_player_id()),
            (None, Some(_)) => Err("owned object has an unresolved team identity".into()),
            (None, None) => Ok(None),
        }
    }

    pub(crate) fn retained_team(&self) -> Option<Arc<RwLock<Team>>> {
        self.membership.pin.clone()
    }

    pub(crate) fn get_template_name(&self) -> &str {
        self.thing_template.get_name().as_str()
    }

    pub(crate) fn get_controlling_player_id(&self) -> Option<UnsignedInt> {
        self.get_team()
            .as_ref()
            .and_then(|team| team.read().ok()?.get_controlling_player_id())
    }

    pub(crate) fn get_controlling_player(&self) -> Option<Arc<RwLock<Player>>> {
        let player_index = self.get_controlling_player_id()? as Int;
        let players = match self.membership.roster.as_ref() {
            Some(owner) => owner.upgrade()?,
            None => crate::player::try_player_list()?,
        };
        let list = players.read().ok()?;
        list.get_player(player_index).cloned()
    }

    /// Run `f` with shared access to this object's controlling player.
    ///
    /// Mirrors C++ `Object::getControllingPlayer()` scoped usage: gameplay
    /// resolves the player by id, uses it, and never stores the pointer.
    /// Returns `None` when the object has no controlling player or the
    /// player's lock is poisoned.
    pub(crate) fn with_controlling_player<R>(&self, f: impl FnOnce(&Player) -> R) -> Option<R> {
        let player = self.get_controlling_player()?;
        let player = player.read().ok()?;
        Some(f(&player))
    }

    /// Run `f` with exclusive access to this object's controlling player.
    ///
    /// Scoped counterpart of [`Object::with_controlling_player`]; see that
    /// method for the C++ mapping.
    pub(crate) fn with_controlling_player_mut<R>(&self, f: impl FnOnce(&mut Player) -> R) -> Option<R> {
        let player = self.get_controlling_player()?;
        let mut player = player.write().ok()?;
        Some(f(&mut player))
    }

    pub(crate) fn relationship_to(&self, other: &Object) -> Relationship {
        if let (Some(my_team), Some(other_team)) = (self.get_team(), other.get_team())
            && let (Ok(my_guard), Ok(other_guard)) = (my_team.read(), other_team.read()) {
                if self.is_undetected_defector() {
                    return Relationship::Neutral;
                }
                if other.is_undetected_defector() {
                    return Relationship::Allies;
                }
                return my_guard.get_relationship(&other_guard);
            }

        Relationship::Neutral
    }

    pub(crate) fn is_locally_controlled(&self) -> bool {
        self.with_controlling_player(|guard| guard.is_local_player())
            .unwrap_or(false)
    }

    /// Check if object is detected (for stealth mechanics)
    pub(crate) fn is_detected(&self) -> bool {
        if !self.is_stealthed() {
            return true;
        }

        // Stealthed units are considered detected only when the DETECTED status is set.
        self.test_status(ObjectStatusTypes::Detected)
    }

    /// Get the thing template for this object
    /// Returns reference to the template that defines this object's type
    pub(crate) fn get_template(&self) -> &Arc<dyn ThingTemplate> {
        &self.thing_template
    }

    /// Get the object ID of the container this object is inside, if any
    /// Returns None if the object is not contained
    /// C++ Reference: Object.cpp - getContainedBy()
    pub(crate) fn get_contained_by(&self) -> Option<ObjectID> {
        self.passenger.map(|link| link.container)
    }

    /// Check if this object is inside a container
    ///
    /// Matches C++ Object::isContained() from Object.h line 421
    pub(crate) fn is_contained(&self) -> bool {
        self.passenger.is_some()
    }

    /// Get drawable reference
    /// C++ Reference: Object.h line 163 - getDrawable()
    pub(crate) fn get_drawable(&self) -> Option<Arc<RwLock<Drawable>>> {
        // Return the drawable associated with this object
        // Matches C++ Object::getDrawable() which returns m_drawable
        self.drawable.clone()
    }

    //=========================================================================
    // CONTAINER AND PARTITION METHODS
    // Container and spatial partition management
    //=========================================================================

    /// Called when this object is removed from a container
    /// C++ Reference: Object.cpp lines 688-696
    ///
    /// This method handles all object-level container removal processing:
    /// - Clears MASKED and UNSELECTABLE status bits
    /// - Clears contained_by reference
    /// - Clears contained_by_frame
    /// - Handles partition cell maintenance (adds back to spatial queries)
    ///
    /// # Arguments
    /// * `container` - Reference to the container object this was removed from
    ///
    /// # Returns
    /// * `Ok(())` - Removal handled successfully
    /// * `Err(ObjectError)` - Failed to handle removal
    pub(crate) fn on_removed_from(&mut self, _container_id: ObjectID) -> Result<(), ObjectError> {
        self.finish_removed_from_local();

        // Handle partition cell maintenance (C++ line 694)
        // Get a clean look, now that we're outdoors again
        self.handle_partition_cell_maintenance();

        Ok(())
    }

    /// Local portion shared by compatibility and supplied Object::onRemovedFrom.
    pub(crate) fn finish_removed_from_local(&mut self) {
        self.clear_status(ObjectStatusMaskType::MASKED | ObjectStatusMaskType::UNSELECTABLE);
        self.passenger = None;
    }

    pub(crate) fn get_container_id(&self) -> Option<ObjectID> {
        self.get_contained_by()
    }

    pub(crate) fn get_indicator_color(&self) -> Color {
        self.with_controlling_player(|guard| guard.get_player_color())
            .unwrap_or(Color::black())
    }

    pub(crate) fn get_night_indicator_color(&self) -> Color {
        self.with_controlling_player(|guard| guard.get_player_night_color())
            .unwrap_or(Color::black())
    }

    pub(super) fn update_drawable_team_visuals(&self) {
        let Some(drawable) = &self.drawable else {
            return;
        };
        if let Ok(mut guard) = drawable.write() {
            guard.changed_team(self);
        }
    }

    pub(crate) fn get_group(&self) -> Option<Arc<RwLock<crate::ai::AiGroup>>> {
        let group_id = self.group_id?;
        crate::ai::the_ai()
            .read()
            .ok()
            .and_then(|ai_guard| ai_guard.find_group(group_id))
    }

    // ========================================================================
    // HEALTH BOX VISUAL (2 methods)
    // C++ Reference: Object.cpp getHealthBoxPosition, getHealthBoxDimensions
    // ========================================================================
}
