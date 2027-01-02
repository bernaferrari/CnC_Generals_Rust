//! Drawable opacity, model conditions, transforms, and bone/animation queries.
//!
//! The methods stay on `Drawable` to preserve the public surface and are
//! grouped here by their transform/model-state responsibilities.

use super::*;

impl Drawable {
    /// C++ `Drawable::setDrawableOpacity` — sets explicit/override alpha.
    pub(crate) fn set_drawable_opacity(&mut self, opacity: Real) {
        self.material.alpha = opacity.clamp(0.0, 1.0);
    }

    /// C++ `Drawable::fadeIn` (Drawable.cpp:1059-1065).
    /// OCL GenericObjectCreationNugget calls this when `FadeIn` is set.
    pub(crate) fn fade_in(&mut self, frames: UnsignedInt) {
        self.set_drawable_opacity(0.0);
        self.fade.start_in(frames);
    }

    /// C++ `Drawable::fadeOut` (Drawable.cpp:1048-1054).
    pub(crate) fn fade_out(&mut self, frames: UnsignedInt) {
        self.set_drawable_opacity(1.0);
        self.fade.start_out(frames);
    }

    /// Set stealth appearance mode and hidden state (C++ Drawable::setStealthLook parity).
    pub(crate) fn set_stealth_look(&mut self, look: StealthLookType) {
        if look == self.stealth.stealth_look {
            return;
        }

        // C++ parity: reset stealth floor before applying look-specific behavior.
        self.stealth.stealth_factor = 1.0;

        let is_mine = self
            .object_ref
            .as_ref()
            .and_then(|weak| weak.upgrade())
            .and_then(|object| {
                object
                    .read()
                    .ok()
                    .map(|guard| guard.is_kind_of(KindOf::Mine))
            })
            .unwrap_or(false);

        self.stealth.stealth_look = look;
        self.visibility.hidden_by_stealth = matches!(look, StealthLookType::Invisible);
        self.material.second_material_pass_opacity = match look {
            StealthLookType::VisibleDetected if !is_mine => 1.0,
            StealthLookType::VisibleFriendlyDetected if !is_mine => 1.0,
            _ => 0.0,
        };

        // C++ parity: disable shadows while in globally detected visualization state.
        self.set_shadows_enabled(!matches!(look, StealthLookType::VisibleDetected));

        self.update_hidden_status();
    }

    pub(crate) fn get_stealth_look(&self) -> StealthLookType {
        self.stealth.stealth_look
    }

    /// Helper to update the model based on conditional model settings
    pub(super) fn update_conditional_model(&mut self) {
        // Check if we need to switch models based on conditions
        for (flags, model_name) in &self.material.conditional_models {
            if self.material.model_conditions.intersects(*flags) {
                self.geometry.model_name = model_name.clone();
                return;
            }
        }
    }

    pub(super) fn model_draw_context(&self) -> ModelDrawContext {
        ModelDrawContext {
            instance_scale: self.get_instance_scale(),
            state_particles: !self.test_drawable_status(
                crate::object::draw::w3d_model_draw::DRAWABLE_STATUS_NO_STATE_PARTICLES,
            ),
        }
    }

    pub(super) fn propagate_model_condition_state_to_draw_modules(&mut self) {
        let conditions = self.material.model_conditions;
        let facts = self.model_draw_context();
        for entry in self.draw_entries() {
            entry.with_object_draw_interface(|draw| {
                draw.replace_model_condition_state_with_context(&conditions, &facts);
            });
        }
    }

    /// Clear model condition flags
    /// Updates the model conditions by clearing the specified flags
    pub(crate) fn clear_model_condition_flags(&mut self, clear: ModelConditionFlags) {
        self.material.model_conditions &= !clear;
        self.update_conditional_model();
    }

    /// Get the current world position of the drawable
    pub(crate) fn get_position(&self) -> Coord3D {
        self.pose.world_position
    }

    /// Get the current world transform matrix.
    pub fn get_transform_matrix(&self) -> Matrix3D {
        self.pose.transform
    }

    /// Get decomposed world scale used by bone-space conversions.
    pub(crate) fn get_world_scale(&self) -> Coord3D {
        self.pose.world_scale
    }

    /// Get the object associated with this drawable
    pub(crate) fn get_object(&self) -> Option<Arc<std::sync::RwLock<crate::object::Object>>> {
        self.object_ref.as_ref().and_then(|weak| weak.upgrade())
    }

    /// Get current worldspace client bone positions
    /// Returns the transform matrix for a specific bone in worldspace
    pub(crate) fn get_current_worldspace_client_bone_positions(
        &self,
        bone_name: &str,
    ) -> Option<Matrix3D> {
        self.get_current_worldspace_client_bone_positions_for_active(None, bone_name)
    }

    pub(super) fn get_current_worldspace_client_bone_positions_for_active(
        &self,
        active: Option<(&DrawModuleEntry, &dyn ObjectDrawInterface)>,
        bone_name: &str,
    ) -> Option<Matrix3D> {
        let bone_name_ascii = AsciiString::from(bone_name);
        let mut saw_draw_interface = false;
        for entry in &self.modules {
            let mut world_bone = Matrix3D::IDENTITY;
            let owner = DrawableRenderOwner::new(self, entry);
            let found = if let Some((_, interface)) =
                active.filter(|(current, _)| std::ptr::eq(entry.as_ref(), *current))
            {
                saw_draw_interface = true;
                interface.client_only_get_render_obj_bone_transform_for_owner(
                    &owner,
                    &bone_name_ascii,
                    &mut world_bone,
                )
            } else {
                entry.with_module(|module| {
                    let mut found = false;
                    with_draw_module_mut(module, |draw| {
                        if let Some(interface) = draw.get_object_draw_interface_mut() {
                            saw_draw_interface = true;
                            found = if active.is_some() {
                                interface.client_only_get_render_obj_bone_transform_for_owner(
                                    &owner,
                                    &bone_name_ascii,
                                    &mut world_bone,
                                )
                            } else {
                                interface.client_only_get_render_obj_bone_transform(
                                    &bone_name_ascii,
                                    &mut world_bone,
                                )
                            };
                        }
                    });
                    found
                })
            };

            if found {
                return Some(world_bone);
            }
        }

        // C++ returns false on bone index 0. The skeleton fallback is only for
        // drawables that have no object-draw interface yet.
        if saw_draw_interface {
            return None;
        }
        self.get_bone_transform(bone_name)
    }
}
