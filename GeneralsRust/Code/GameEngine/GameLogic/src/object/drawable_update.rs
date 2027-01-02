//! Per-frame drawable updates: animation, particles, effects, and attachments.
//!
//! This is the GameLogic-side update loop corresponding to the C++ drawable
//! update path; it deliberately keeps frame ordering and fail-open behavior.

use super::*;

impl Drawable {

    /// Set the world transform
    pub(crate) fn set_transform(&mut self, transform: Matrix3D) {
        let old_mtx = self.pose.transform;
        let old_pos = self.pose.world_position;
        let old_angle = self.pose.world_rotation.y;

        self.pose.transform = transform;
        let (scale, rotation, translation) = transform.to_scale_rotation_translation();
        self.pose.world_position = translation;
        self.pose.world_scale = scale;
        let (rx, ry, rz) = rotation.to_euler(EulerRot::XYZ);
        self.pose.world_rotation = Coord3D::new(rx, ry, rz);

        // Update bounding volumes
        self.update_bounding_volumes();

        self.react_to_transform_change(&old_mtx, &old_pos, old_angle);
    }

    /// Notify draw modules that the world transform changed.
    ///
    /// Mirrors C++ `Drawable::reactToTransformChange`.
    pub(crate) fn react_to_transform_change(
        &mut self,
        old_mtx: &Matrix3D,
        old_pos: &Coord3D,
        old_angle: Real,
    ) {
        self.for_each_draw_module_mut(|draw| {
            draw.react_to_transform_change(old_mtx, old_pos, old_angle);
        });
    }

    pub(crate) fn set_selected(&mut self, selected: bool) {
        self.selection.is_selected = selected;

        if selected && self.selection.selection_circle.is_none() {
            // Create default selection circle
            self.selection.selection_circle = Some(SelectionCircle {
                radius: self.geometry.bounding_sphere.radius * 1.2,
                color: Color::new(0, 255, 0, 204),
                texture: "SelectionRing.tga".to_string(),
                animation_speed: 2.0,
            });
        } else if !selected {
            self.selection.selection_circle = None;
        }
    }

    /// Get bone world transform by name
    pub(crate) fn get_bone_transform(&self, bone_name: &str) -> Option<Matrix3D> {
        // Find bone index
        for (index, bone) in self.animation.skeleton.iter().enumerate() {
            if bone.name == bone_name {
                if index < self.animation.bone_transforms.len() {
                    let local_transform = self.animation.bone_transforms[index];
                    return Some(self.pose.transform * local_transform);
                }
                break;
            }
        }
        None
    }

    /// Get bone local transform by name (without applying object transform).
    pub(crate) fn get_bone_local_transform(&self, bone_name: &str) -> Option<Matrix3D> {
        for (index, bone) in self.animation.skeleton.iter().enumerate() {
            if bone.name == bone_name {
                if index < self.animation.bone_transforms.len() {
                    return Some(self.animation.bone_transforms[index]);
                }
                break;
            }
        }
        None
    }

    /// Get pristine bone positions (local space) from ordered draw-module results.
    pub(crate) fn get_pristine_bone_positions(
        &self,
        bone_name_prefix: &str,
        start_index: usize,
        max_bones: usize,
    ) -> Vec<Coord3D> {
        self.get_pristine_bone_positions_for_active(None, bone_name_prefix, start_index, max_bones)
    }

    pub(super) fn get_pristine_bone_positions_for_active(
        &self,
        active: Option<(&DrawModuleEntry, &dyn ObjectDrawInterface)>,
        bone_name_prefix: &str,
        start_index: usize,
        max_bones: usize,
    ) -> Vec<Coord3D> {
        self.query_pristine_bones_for_active(active, bone_name_prefix, start_index, max_bones)
            .0
    }

    /// C++ Drawable.cpp:747-770 appends both outputs in the original module
    /// order. Every module receives the same condition and start index; only
    /// its output cursor and remaining capacity change after a positive result.
    fn query_pristine_bones_for_active(
        &self,
        active: Option<(&DrawModuleEntry, &dyn ObjectDrawInterface)>,
        bone_name_prefix: &str,
        start_index: usize,
        max_bones: usize,
    ) -> (Vec<Coord3D>, Vec<Matrix3D>) {
        let condition = self.material.model_conditions;
        let mut positions = vec![Coord3D::origin(); max_bones];
        let mut transforms = vec![Matrix3D::IDENTITY; max_bones];
        let mut total = 0;
        for entry in &self.modules {
            let remaining = max_bones - total;
            if remaining == 0 {
                break;
            }
            let count = if let Some((_, interface)) =
                active.filter(|(current, _)| std::ptr::eq(entry.as_ref(), *current))
            {
                interface.get_pristine_bone_positions(
                    &condition,
                    bone_name_prefix,
                    start_index as i32,
                    &mut positions[total..],
                    &mut transforms[total..],
                    remaining,
                )
            } else {
                entry.with_module(|module| {
                    let mut count = 0;
                    with_object_draw_interface_mut(module, |draw_module| {
                        count = draw_module.get_pristine_bone_positions(
                            &condition,
                            bone_name_prefix,
                            start_index as i32,
                            &mut positions[total..],
                            &mut transforms[total..],
                            remaining,
                        );
                    });
                    count
                })
            };
            // A module may only return the prefix it filled in the supplied
            // slices. Keep the cursor bounded even if a module violates that contract.
            total += count.min(remaining);
        }
        positions.truncate(total);
        transforms.truncate(total);
        (positions, transforms)
    }

    // Private helper methods

    fn update_bounding_volumes(&mut self) {
        // Update bounding sphere center
        self.geometry.bounding_sphere.center = self.pose.world_position;

        // Update bounding box (simplified)
        let half_size = Coord3D::new(1.0, 1.0, 1.0); // Would be calculated from model
        self.geometry.bounding_box.min = self.pose.world_position - half_size;
        self.geometry.bounding_box.max = self.pose.world_position + half_size;
    }
}
