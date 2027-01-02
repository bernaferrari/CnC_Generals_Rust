//! Split-out inherent `queries, containment, player/group, stealth helpers` methods for [`Object`].
//!
//! Child of `object` so private `Object` fields remain visible.

#![allow(unused_imports)]

use super::object_impl_imports::*;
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

    /// AI helper: idle if AI present.
    pub fn ai_idle(&mut self) {
        if let Some(ai) = &self.installed.ai
            && let Ok(mut guard) = ai.lock()
                && let Err(err) = guard.ai_idle() {
                    log::debug!("Object::ai_idle failed: {err}");
                }
    }

    pub fn get_template_name(&self) -> &str {
        self.thing_template.get_name().as_str()
    }

    pub fn enter_group(&mut self, group: &AIGroup) {
        self.group_id = Some(group.get_id());
    }

    pub fn get_group_id(&self) -> Option<u32> {
        self.group_id
    }

    pub fn get_controlling_player_id(&self) -> Option<UnsignedInt> {
        self.get_team()
            .as_ref()
            .and_then(|team| team.read().ok()?.get_controlling_player_id())
    }

    pub fn get_controlling_player(&self) -> Option<Arc<RwLock<Player>>> {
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
    pub fn with_controlling_player<R>(&self, f: impl FnOnce(&Player) -> R) -> Option<R> {
        let player = self.get_controlling_player()?;
        let player = player.read().ok()?;
        Some(f(&player))
    }

    /// Run `f` with exclusive access to this object's controlling player.
    ///
    /// Scoped counterpart of [`Object::with_controlling_player`]; see that
    /// method for the C++ mapping.
    pub fn with_controlling_player_mut<R>(&self, f: impl FnOnce(&mut Player) -> R) -> Option<R> {
        let player = self.get_controlling_player()?;
        let mut player = player.write().ok()?;
        Some(f(&mut player))
    }

    pub fn get_player_id(&self) -> Option<PlayerId> {
        self.get_controlling_player_id()
            .and_then(|raw| PlayerId::new(raw as u8))
    }

    pub fn is_neutral_controlled(&self) -> bool {
        self.with_controlling_player(|guard| guard.get_player_type() == PlayerType::Neutral)
            .unwrap_or(false)
    }

    /// Relationship observation over the admitted team's exact pin and the
    /// supplied player roster, without resolving a same-ID ambient team.
    pub fn relationship_to_with_players(
        &self,
        other: &Object,
        players: &crate::player::PlayerList,
    ) -> Relationship {
        let (Some(my_team), Some(their_team)) = (&self.membership.pin, &other.membership.pin)
        else {
            return Relationship::Neutral;
        };
        if self.is_undetected_defector() {
            return Relationship::Neutral;
        }
        if other.is_undetected_defector() {
            return Relationship::Allies;
        }
        let (Ok(my_team), Ok(their_team)) = (my_team.read(), their_team.read()) else {
            return Relationship::Neutral;
        };
        if let Some(override_relation) = my_team.override_relationship_with_team(&their_team) {
            return override_relation;
        }
        let Some(controller) = my_team
            .get_controlling_player_id()
            .and_then(|index| players.get_player(index as Int))
        else {
            return Relationship::Neutral;
        };
        controller
            .read()
            .map(|player| player.get_relationship_with_team(&their_team))
            .unwrap_or(Relationship::Neutral)
    }

    pub fn relationship_to(&self, other: &Object) -> Relationship {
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

    pub fn get_formation_id(&self) -> FormationID {
        self.formation_id
    }

    pub fn is_locally_controlled(&self) -> bool {
        self.with_controlling_player(|guard| guard.is_local_player())
            .unwrap_or(false)
    }

    /// Check if object is detected (for stealth mechanics)
    pub fn is_detected(&self) -> bool {
        if !self.is_stealthed() {
            return true;
        }

        // Stealthed units are considered detected only when the DETECTED status is set.
        self.test_status(ObjectStatusTypes::Detected)
    }

    /// Get the current goal object (target) for this object's AI
    /// Returns None if no AI module exists or no goal is set
    /// C++ Reference: Object.cpp - getGoalObject()
    pub fn get_goal_object_id(&self) -> Option<ObjectID> {
        let ai = self.installed.ai.as_ref()?;
        let guard = ai.lock().ok()?;
        let id = guard.get_goal_object_id();
        if id != INVALID_ID { Some(id) } else { None }
    }

    pub fn get_goal_object(&self) -> Option<Arc<RwLock<Object>>> {
        // Wave 264: empty dual-world → None.
        if dual_world_registry_unavailable() {
            return None;
        }

        let goal_id = self.get_goal_object_id()?;
        crate::object::registry::OBJECT_REGISTRY.get_object(goal_id)
    }

    /// Get the thing template for this object
    /// Returns reference to the template that defines this object's type
    pub fn get_template(&self) -> &Arc<dyn ThingTemplate> {
        &self.thing_template
    }

    /// Returns the unmodified build cost from the object's template.
    pub fn get_build_cost(&self) -> crate::common::Int {
        self.thing_template.get_build_cost()
    }

    /// Get the frame when this object was contained by another object
    /// Used for healing timers and containment tracking
    pub fn get_contained_by_frame(&self) -> UnsignedInt {
        self.passenger.map_or(0, |link| link.entered)
    }

    /// Get the object ID of the container this object is inside, if any
    /// Returns None if the object is not contained
    /// C++ Reference: Object.cpp - getContainedBy()
    pub fn get_contained_by(&self) -> Option<ObjectID> {
        self.passenger.map(|link| link.container)
    }

    /// Check if this object is inside a container
    ///
    /// Matches C++ Object::isContained() from Object.h line 421
    pub fn is_contained(&self) -> bool {
        self.passenger.is_some()
    }

    /// C++ ControlBarCommand.cpp:1140 `dozerAI->isTaskPending(DOZER_TASK_BUILD)`.
    pub fn is_dozer_task_pending(&self) -> bool {
        let Some(ai) = self.get_ai_update_interface() else {
            return false;
        };
        let Ok(mut guard) = ai.lock() else {
            return false;
        };
        guard
            .get_dozer_ai_update_interface_mut()
            .is_some_and(|dozer| {
                dozer.is_task_pending(
                    crate::object::update::ai_update::dozer_ai_update::DozerTask::Build,
                )
            })
    }

    /// Distance to another object
    pub fn distance_to(&self, other: &Object) -> f32 {
        let pos1 = self.get_position();
        let pos2 = other.get_position();
        ((pos1.x - pos2.x).powi(2) + (pos1.y - pos2.y).powi(2) + (pos1.z - pos2.z).powi(2)).sqrt()
    }

    /// Check if the controlling player's power grid can cover an additional demand.
    ///
    /// C++ callers ultimately query `Player::getEnergy()->hasSufficientPower()`.
    /// The optional amount is a Rust-side helper extension for callers that want
    /// to test a prospective drain before applying it.
    pub fn has_sufficient_power(&self, amount: f32) -> bool {
        self.with_controlling_player(|player_guard| {
            let energy = player_guard.get_energy();
            if energy.is_power_sabotaged() {
                return false;
            }

            let requested = amount.max(0.0).ceil() as Int;
            energy.get_power() >= requested
        })
        .unwrap_or(false)
    }

    /// Play visual effect
    pub fn play_fx(&self, fx_name: &str) -> Result<(), String> {
        // Implementation would create particle effects
        log::trace!("Object {} playing FX: {}", self.id, fx_name);
        Ok(())
    }

    /// Play sound effect
    pub fn play_sound(&self, sound_name: &str) -> Result<(), String> {
        // Implementation would play audio
        log::trace!("Object {} playing sound: {}", self.id, sound_name);
        Ok(())
    }

    /// Check if can detect stealth
    pub fn can_detect_stealth(&self) -> bool {
        self.find_update_module("StealthDetectorUpdate").is_some()
    }

    /// Get drawable reference
    /// C++ Reference: Object.h line 163 - getDrawable()
    pub fn get_drawable(&self) -> Option<Arc<RwLock<Drawable>>> {
        // Return the drawable associated with this object
        // Matches C++ Object::getDrawable() which returns m_drawable
        self.drawable.clone()
    }

    /// Get command set string for this object
    /// C++ Reference: Object.cpp - Command set string accessor
    pub fn get_command_set_string(&self) -> &str {
        // Check for override first (set by special behaviors or scripts)
        // Matches C++ Object::getCommandSetString() behavior
        if !self.command_set_string_override.is_empty() {
            return &self.command_set_string_override;
        }

        self.thing_template.get_command_set_string().as_str()
    }

    //=========================================================================
    // CONTAINER AND PARTITION METHODS
    // Container and spatial partition management
    //=========================================================================

    /// Set the container that contains this object
    /// C++ Reference: Object.cpp - Container management
    ///
    /// # Arguments
    /// * `container` - Optional reference to the containing object
    ///
    /// # Returns
    /// * `Ok(())` - Container reference set successfully
    /// * `Err(ObjectError)` - Failed to set container
    pub fn set_contained_by(&mut self, container_id: Option<ObjectID>) -> Result<(), ObjectError> {
        self.set_contained_by_id(container_id.unwrap_or(INVALID_ID))
    }

    /// ID-first container association.
    pub fn set_contained_by_id(&mut self, container_id: ObjectID) -> Result<(), ObjectError> {
        self.passenger = (container_id != INVALID_ID).then(|| PassengerLink {
            container: container_id,
            entered: self.observation_frame(),
        });
        Ok(())
    }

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
    pub fn on_removed_from(&mut self, _container_id: ObjectID) -> Result<(), ObjectError> {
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

    pub fn get_container_id(&self) -> Option<ObjectID> {
        self.get_contained_by()
    }

    pub fn get_indicator_color(&self) -> Color {
        self.with_controlling_player(|guard| guard.get_player_color())
            .unwrap_or(Color::black())
    }

    pub fn get_night_indicator_color(&self) -> Color {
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

    /// Handle collision with another object or terrain
    /// C++ Reference: Object.cpp line 253 - onCollide
    ///
    /// # Arguments
    /// * `other` - Optional other object involved in collision
    /// * `loc` - Location of collision
    /// * `normal` - Normal vector at collision point
    pub fn on_collide(&mut self, other: Option<&Object>, loc: &Coord3D, normal: &Coord3D) {
        if self.test_status(ObjectStatusTypes::NoCollisions) {
            return;
        }
        let other_handle =
            other.and_then(|obj| crate::helpers::TheGameLogic::find_object_by_id(obj.get_id()));
        let other_game_object = other_handle
            .as_ref()
            .map(|handle| handle as &dyn crate::object::collide::GameObject);
        let collide_loc = crate::object::collide::Coord3D::new(loc.x, loc.y, loc.z);
        let collide_normal = crate::object::collide::Coord3D::new(normal.x, normal.y, normal.z);

        if let Err(err) = crate::object::collide::world_collision_manager().handle_collision(
            self.id,
            other_game_object,
            &collide_loc,
            &collide_normal,
        ) {
            log::warn!(
                "Object {} collision handling failed at ({}, {}, {}): {}",
                self.id,
                loc.x,
                loc.y,
                loc.z,
                err
            );
        }
    }

    pub fn get_group(&self) -> Option<Arc<RwLock<crate::ai::AiGroup>>> {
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

    pub fn get_health_box_position(&self) -> Coord3D {
        let pos = *self.get_position();
        let mut result = Coord3D::new(
            pos.x + self.pose.health_box_offset.x,
            pos.y + self.pose.health_box_offset.y,
            pos.z
                + self.pose.geometry.get_max_height_above_position()
                + 10.0
                + self.pose.health_box_offset.z,
        );

        if self.is_kind_of(KindOf::MobNexus) {
            result.z += 20.0;
        }

        result
    }

    pub fn get_health_box_dimensions(&self) -> (f32, f32) {
        // C++ Object.cpp:3402-3413 (`CALC_HEALTHBAR_FROM_HITPOINTS` is undefined).
        // The ifdef HP path used `min(3, max(5, hp/50))`, which is always 3.0.
        if self.is_kind_of(KindOf::IgnoredInGui) {
            (0.0, 0.0)
        } else {
            let size = (self.pose.geometry.get_major_radius()
                + self.pose.geometry.get_minor_radius())
            .clamp(20.0, 150.0);
            (3.0, (size * 2.0).max(20.0))
        }
    }

    /// Try to get a read reference to this object (for compatibility with Arc<RwLock<Object>>).
    pub fn try_read(&self) -> Result<&Self, String> {
        Ok(self)
    }
}
