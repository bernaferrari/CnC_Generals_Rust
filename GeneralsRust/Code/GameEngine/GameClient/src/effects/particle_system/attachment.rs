//! Receiving attachment resolution at the original particle preparation phase.
use super::*;

impl ParticleSystem {
    pub(super) fn resolve_attached_parent(
        &mut self,
        drawable_pose: Option<&dyn Fn(DrawableId) -> Option<DrawableParticlePose>>,
        object_pose: Option<&dyn Fn(u32) -> Option<generals_presentation::fx::HostFxObjectPose>>,
    ) {
        if self.attached_drawable_id.is_valid() {
            if let Some(resolve) = drawable_pose {
                if let Some(pose) = resolve(self.attached_drawable_id) {
                    self.last_position = self.position;
                    let (rotation, translation) =
                        affine_from_glam_cols(pose.transform.to_cols_array());
                    self.parent_transform = Some(rotation);
                    self.position = Vec3::from(translation);
                    self.is_shrouded = pose.is_shrouded;
                } else {
                    self.attached_drawable_id = DrawableId::INVALID;
                    self.destroy();
                }
                return;
            }
            self.attached_drawable_id = DrawableId::INVALID;
            self.destroy();
            return;
        }

        if self.attached_object_id != 0 {
            if let Some(resolve) = object_pose {
                if let Some(pose) = resolve(self.attached_object_id) {
                    self.apply_host_fx_object_pose(&pose);
                } else {
                    self.attached_object_id = 0;
                    self.destroy();
                }
                return;
            }

            self.attached_object_id = 0;
            self.destroy();
        }
    }

    fn apply_host_fx_object_pose(&mut self, pose: &generals_presentation::fx::HostFxObjectPose) {
        self.last_position = self.position;
        let (rot, trans) = affine_from_glam_cols(pose.transform.to_cols_array());
        self.parent_transform = Some(rot);
        self.position = Vec3::new(pose.position.x, pose.position.y, pose.position.z);
        // C++ ParticleSys.cpp:1880-1905 object-attach Fogged+ emit gate.
        self.is_shrouded = pose.is_shrouded;
    }
}
