//! Drawable visibility, terrain, shadows, stealth, and ambient-audio state.
//!
//! These methods preserve the C++ state transitions while isolating effects
//! that are orthogonal to construction and animation updates.

use super::*;

impl Drawable {

    pub(crate) fn set_terrain_decal(&mut self, decal_type: TerrainDecalType) {
        if self.decal.kind == decal_type {
            return;
        }
        self.decal.kind = decal_type;
        // C++ Drawable::setTerrainDecal: only the first draw module gets a decal.
        if let Some(first) = self.first_draw_entry() {
            first.with_module(|module| set_decal_on_draw_module(module, decal_type));
        }
    }

    pub(crate) fn set_terrain_decal_size(&mut self, x: Real, y: Real) {
        self.for_each_draw_module_mut(|draw| draw.set_terrain_decal_size(x, y));
    }

    pub(crate) fn set_terrain_decal_fade_target(&mut self, target: Real, rate: Real) {
        if (self.decal.opacity_fade_target - target).abs() > f32::EPSILON {
            self.decal.opacity_fade_target = target;
            self.decal.opacity_fade_rate = rate;
        }
    }

    pub(crate) fn test_drawable_status(&self, flag: u32) -> bool {
        (self.drawable_status_bits & flag) != 0
    }

    pub(crate) fn set_drawable_status(&mut self, flag: u32) {
        self.drawable_status_bits |= flag;
    }

    pub(crate) fn clear_drawable_status(&mut self, flag: u32) {
        self.drawable_status_bits &= !flag;
    }

    /// C++ parity: `Drawable::setShadowsEnabled(Bool)`.
    ///
    /// Sets DRAWABLE_STATUS_SHADOWS and dispatches to draw modules. Fail-closed:
    /// modules record enable state only — not full shadow mesh GPU allocation.
    pub(crate) fn set_shadows_enabled(&mut self, enabled: bool) {
        if enabled {
            self.set_drawable_status(0x00000002); // DRAWABLE_STATUS_SHADOWS
        } else {
            self.clear_drawable_status(0x00000002);
        }
        self.for_each_draw_module_mut(|draw| draw.set_shadows_enabled(enabled));
    }

    /// C++ `Drawable::getFullyObscuredByShroud`.
    pub fn fully_obscured_by_shroud(&self) -> bool {
        self.visibility.fully_obscured_by_shroud
    }

    /// Mirror C++ Drawable::changedTeam.
    pub(crate) fn changed_team(&mut self, object: &crate::object::Object) {
        let time_of_day = TheGlobalData::get()
            .map(|data| data.get_time_of_day())
            .unwrap_or(TimeOfDay::Day);
        let indicator = match time_of_day {
            TimeOfDay::Night => object.get_night_indicator_color(),
            _ => object.get_indicator_color(),
        };
        self.set_indicator_color(indicator);

        if object.is_kind_of(KindOf::FSFake) {
            let __player_list_arc = ThePlayerList();
                let relationship = __player_list_arc.read()
                .ok()
                .and_then(|list| list.get_local_player().cloned())
                .and_then(|player| {
                    let guard = player.read().ok()?;
                    let team = object.get_team()?;
                    let team_guard = team.read().ok()?;
                    Some(guard.get_relationship_with_team(&team_guard))
                })
                .unwrap_or(Relationship::Enemies);

            if matches!(relationship, Relationship::Allies | Relationship::Neutral) {
                self.set_terrain_decal(TerrainDecalType::ShadowTexture);
            } else {
                self.set_terrain_decal(TerrainDecalType::None);
            }
        }
    }

    // C++ has separate query and explicit-state overloads. Body callbacks
    // supply their current state while the body is already borrowed.

    /// Set whether the drawable is hidden
    pub(crate) fn set_drawable_hidden(&mut self, hidden: bool) -> Result<(), GameError> {
        self.visibility.hidden = hidden;
        self.visibility.is_visible = !hidden;
        self.update_hidden_status();
        Ok(())
    }

    /// Clear pending drawable dependency state before an explicit draw.
    /// Matches C++ Drawable::notifyDrawableDependencyCleared used by W3DOverlordTankDraw.
    pub(crate) fn notify_drawable_dependency_cleared(&mut self) {
        for entry in self.draw_entries() {
            entry.with_object_draw_interface(|draw| draw.notify_draw_module_dependency_cleared());
        }
    }

    /// Check if the drawable is effectively hidden (by explicit hide or stealth)
    /// Matches C++ Drawable.h line 305: isDrawableEffectivelyHidden()
    /// Returns true if hidden via setDrawableHidden OR fully stealthed
    pub(crate) fn is_drawable_effectively_hidden(&self) -> bool {
        self.visibility.hidden || self.visibility.hidden_by_stealth
    }

    /// Update hidden state on draw modules and selection data.
    pub(super) fn update_hidden_status(&mut self) {
        let hidden = self.visibility.hidden || self.visibility.hidden_by_stealth;
        if hidden {
            self.set_selected(false);
        }
        self.for_each_draw_module_mut(|draw| draw.set_hidden(hidden));
    }

    /// Set a specific model condition state flag
    /// Updates the model conditions by setting the specified flag
    pub(crate) fn set_model_condition_state(&mut self, state: ModelConditionFlags) {
        self.material.model_conditions |= state;
        self.update_conditional_model();
        self.propagate_model_condition_state_to_draw_modules();
    }

    /// Clear a specific model condition state flag
    /// Updates the model conditions by clearing the specified flag
    pub(crate) fn clear_model_condition_state(&mut self, state: ModelConditionFlags) {
        self.material.model_conditions &= !state;
        self.update_conditional_model();
        self.propagate_model_condition_state_to_draw_modules();
    }

    /// Clear one set of flags and set another atomically
    /// This is used to transition between states cleanly
    pub(crate) fn clear_and_set_model_condition_state(
        &mut self,
        clear: ModelConditionFlags,
        set: ModelConditionFlags,
    ) {
        self.material.model_conditions &= !clear;
        self.material.model_conditions |= set;
        self.update_conditional_model();
        self.propagate_model_condition_state_to_draw_modules();
    }
}
