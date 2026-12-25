//! Animatable3DObjClass - Direct C++ Port
//!
//! This module implements the `Animatable3DObjClass` from animobj.cpp, providing
//! the classic WW3D animation playback system with exact C++ fidelity.
//!
//! Reference: animobj.h lines 24-147, animobj.cpp lines 1-1086

use crate::combo::HAnimCombo;
use crate::hanim::{AnimationMode, HAnimClass};
use crate::htree::HTreeClass;
use crate::{AnimatedSoundMgr, embedded_sound_bone, has_embedded_sounds, trigger_sound};
use glam::Mat4;
use std::sync::Arc;

/// Current animation mode for the object
/// Reference: animobj.h:38-43
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)] // C++ parity
enum MotionMode {
    /// No animation
    #[allow(dead_code)] // C++ parity
    None,
    /// Base pose only
    BasePose,
    /// Single animation
    SingleAnim,
    /// Double animation blend
    DoubleAnim,
    /// Multiple animation blend (combo)
    MultipleAnim,
}

/// Single animation state
/// Reference: animobj.h:45-52
#[derive(Debug, Clone)]
struct ModeAnimData {
    motion: Option<Arc<HAnimClass>>,
    frame: f32,
    prev_frame: f32,
    last_sync_time: f64,
    anim_mode: AnimationMode,
    frame_rate_multiplier: f32,
    anim_direction: f32,
}

impl Default for ModeAnimData {
    fn default() -> Self {
        Self {
            motion: None,
            frame: 0.0,
            prev_frame: 0.0,
            last_sync_time: 0.0,
            anim_mode: AnimationMode::Loop,
            frame_rate_multiplier: 1.0,
            anim_direction: 1.0,
        }
    }
}

/// Double animation blend state
/// Reference: animobj.h:54-63
#[derive(Debug, Clone)]
struct ModeInterpData {
    motion0: Option<Arc<HAnimClass>>,
    motion1: Option<Arc<HAnimClass>>,
    frame0: f32,
    frame1: f32,
    prev_frame0: f32,
    prev_frame1: f32,
    percentage: f32,
}

impl Default for ModeInterpData {
    fn default() -> Self {
        Self {
            motion0: None,
            motion1: None,
            frame0: 0.0,
            frame1: 0.0,
            prev_frame0: 0.0,
            prev_frame1: 0.0,
            percentage: 0.0,
        }
    }
}

/// Multiple animation blend state (combo)
/// Reference: animobj.h:65-68
#[derive(Debug, Clone, Default)]
struct ModeComboData {
    anim_combo: Option<HAnimCombo>,
}

/// Animatable 3D object with hierarchical animation support
/// This is a direct port of C++ Animatable3DObjClass
/// Reference: animobj.h:24-147, animobj.cpp:1-1086
#[derive(Debug, Clone)]
pub struct Animatable3DObjClass {
    /// Hierarchy tree for skeletal structure
    pub htree: HTreeClass,

    /// Current motion mode
    cur_motion_mode: MotionMode,

    /// Single animation mode data
    mode_anim: ModeAnimData,

    /// Double animation blend data
    mode_interp: ModeInterpData,

    /// Multiple animation combo data
    mode_combo: ModeComboData,

    /// Object transform
    transform: Mat4,

    /// Hierarchy validity flag
    is_tree_valid: bool,
    pub sound_mgr: Arc<AnimatedSoundMgr>,
}

impl Animatable3DObjClass {
    /// Create a new animatable object with the specified hierarchy
    /// Reference: animobj.cpp:24-62 (Animatable3DObjClass::Animatable3DObjClass)
    pub fn new(htree: HTreeClass) -> Self {
        Self {
            htree,
            cur_motion_mode: MotionMode::BasePose,
            mode_anim: ModeAnimData::default(),
            mode_interp: ModeInterpData::default(),
            mode_combo: ModeComboData::default(),
            transform: Mat4::IDENTITY,
            is_tree_valid: false,
            sound_mgr: Arc::new(AnimatedSoundMgr::new()),
        }
    }

    /// Set the object transform
    /// Reference: animobj.cpp:287-291 (Animatable3DObjClass::Set_Transform)
    pub fn set_transform(&mut self, transform: Mat4) {
        self.transform = transform;
        self.is_tree_valid = false;
    }

    /// Get the object transform
    pub fn get_transform(&self) -> Mat4 {
        self.transform
    }

    /// Set position (shortcut for transform)
    /// Reference: animobj.cpp:306-310 (Animatable3DObjClass::Set_Position)
    pub fn set_position(&mut self, position: glam::Vec3) {
        self.transform.w_axis = position.extend(1.0);
        self.is_tree_valid = false;
    }

    /// Get bone index by name
    /// Reference: animobj.cpp:369-376 (Animatable3DObjClass::Get_Bone_Index)
    pub fn get_bone_index(&self, bone_name: &str) -> usize {
        self.htree.get_bone_index(bone_name)
    }

    /// Set a single animation with frame and mode.
    /// Embedded sound bones are resolved against this object's hierarchy during updates.
    /// Reference: animobj.cpp:412-445 (Animatable3DObjClass::Set_Animation single)
    pub fn set_animation(
        &mut self,
        motion: Option<Arc<HAnimClass>>,
        frame: f32,
        mode: AnimationMode,
        sync_time: f64,
    ) {
        if let Some(anim) = motion {
            self.release();

            self.cur_motion_mode = MotionMode::SingleAnim;
            self.mode_anim.motion = Some(anim);
            self.mode_anim.prev_frame = self.mode_anim.frame;
            self.mode_anim.frame = frame;
            self.mode_anim.last_sync_time = sync_time;
            self.mode_anim.frame_rate_multiplier = 1.0;
            self.mode_anim.anim_mode = mode;

            // Set animation direction based on mode
            // Reference: animobj.cpp:429-432
            self.mode_anim.anim_direction = match mode {
                AnimationMode::LoopBackwards | AnimationMode::OnceBackwards => -1.0,
                _ => 1.0,
            };
        } else {
            self.cur_motion_mode = MotionMode::BasePose;
            self.release();
        }

        self.is_tree_valid = false;
    }

    /// Get bone transform in world space
    /// Reference: animobj.cpp:572-615 (Animatable3DObjClass::Get_Bone_Transform)
    pub fn get_bone_transform(&mut self, bone_index: usize) -> Option<Mat4> {
        // Ensure hierarchy is valid
        if !self.is_tree_valid {
            self.update_sub_object_transforms();
        }

        self.htree.get_transform(bone_index)
    }

    /// Update sub-object transforms and advance each combo sound's previous
    /// marker frame, so repeated hierarchy evaluations do not replay it.
    /// Reference: animobj.cpp:720-794 (Animatable3DObjClass::Update_Sub_Object_Transforms)
    pub fn update_sub_object_transforms(&mut self) {
        match self.cur_motion_mode {
            MotionMode::None | MotionMode::BasePose => {
                // Base pose update
                // Reference: animobj.cpp:733-735
                self.htree.base_update(self.transform);
            }

            MotionMode::SingleAnim => {
                // Single animation update
                // Reference: animobj.cpp:737-750

                // Progress animation if not manual
                if self.mode_anim.anim_mode != AnimationMode::Manual {
                    self.single_anim_progress(0.0); // Will use stored sync time
                }

                // Apply animation to hierarchy
                if let Some(motion) = self.mode_anim.motion.as_deref() {
                    let current_frame = self.mode_anim.frame;
                    let prev_frame = self.mode_anim.prev_frame;

                    Self::anim_update(&mut self.htree, self.transform, motion, current_frame);

                    // Trigger embedded sounds
                    // Reference: animobj.cpp:747-749
                    if has_embedded_sounds(&self.sound_mgr, motion) {
                        if let Some(bone_name) = embedded_sound_bone(&self.sound_mgr, motion) {
                            let bone_index = self.htree.get_bone_index(&bone_name);
                            if let Some(bone_transform) = self.htree.get_transform(bone_index) {
                                self.mode_anim.prev_frame = trigger_sound(
                                    &self.sound_mgr,
                                    motion,
                                    prev_frame,
                                    current_frame,
                                    &bone_transform,
                                );
                            }
                        }
                    }
                }
            }

            MotionMode::DoubleAnim => {
                // Double animation blend update
                // Reference: animobj.cpp:752-767
                let motion0_opt = self.mode_interp.motion0.as_deref();
                let motion1_opt = self.mode_interp.motion1.as_deref();
                let frame0 = self.mode_interp.frame0;
                let frame1 = self.mode_interp.frame1;
                let percentage = self.mode_interp.percentage;
                let prev_frame0 = self.mode_interp.prev_frame0;
                let prev_frame1 = self.mode_interp.prev_frame1;

                if let (Some(motion0), Some(motion1)) = (motion0_opt, motion1_opt) {
                    Self::blend_update(&mut self.htree, self.transform, motion0, frame0, motion1, frame1, percentage);

                    // Trigger embedded sounds for both animations
                    // Reference: animobj.cpp:758-766
                    if has_embedded_sounds(&self.sound_mgr, motion0) {
                        if let Some(bone_name) = embedded_sound_bone(&self.sound_mgr, motion0) {
                            let bone_index = self.htree.get_bone_index(&bone_name);
                            if let Some(bone_transform) = self.htree.get_transform(bone_index) {
                                self.mode_interp.prev_frame0 = trigger_sound(
                                    &self.sound_mgr,
                                    motion0,
                                    prev_frame0,
                                    frame0,
                                    &bone_transform,
                                );
                            }
                        }
                    }

                    if has_embedded_sounds(&self.sound_mgr, motion1) {
                        if let Some(bone_name) = embedded_sound_bone(&self.sound_mgr, motion1) {
                            let bone_index = self.htree.get_bone_index(&bone_name);
                            if let Some(bone_transform) = self.htree.get_transform(bone_index) {
                                self.mode_interp.prev_frame1 = trigger_sound(
                                    &self.sound_mgr,
                                    motion1,
                                    prev_frame1,
                                    frame1,
                                    &bone_transform,
                                );
                            }
                        }
                    }
                }
            }

            MotionMode::MultipleAnim => {
                // Multiple animation combo update
                // Reference: animobj.cpp:769-788
                if let Some(combo) = &mut self.mode_combo.anim_combo {
                    self.htree.combo_update(self.transform, combo);

                    // Trigger embedded sounds for all animations in combo
                    // Reference: animobj.cpp:776-786
                    let count = combo.num_anims();
                    for index in 0..count {
                        if let Some(motion) = combo.peek_motion(index) {
                            if has_embedded_sounds(&self.sound_mgr, motion) {
                                if let Some(bone_name) = embedded_sound_bone(&self.sound_mgr, motion) {
                                    let bone_index = self.htree.get_bone_index(&bone_name);
                                    if let Some(bone_transform) = self.htree.get_transform(bone_index) {
                                        if let (Some(prev_frame), Some(current_frame)) = (
                                            combo.get_prev_frame(index),
                                            combo.get_frame(index),
                                        ) {
                                            let new_prev_frame = trigger_sound(
                                                &self.sound_mgr,
                                                motion,
                                                prev_frame,
                                                current_frame,
                                                &bone_transform,
                                            );
                                            combo.set_prev_frame(index, new_prev_frame);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        self.is_tree_valid = true;
    }

    /// Apply single animation to hierarchy
    /// Reference: htree.cpp Anim_Update logic
    fn anim_update(htree: &mut HTreeClass, transform: Mat4, motion: &HAnimClass, frame: f32) {
        htree.anim_update_sampled(transform, |index| {
            (index < motion.num_pivots()).then(|| (
                motion.get_translation(index, frame),
                motion.get_orientation(index, frame),
                motion.get_visibility(index, frame),
            ))
        });
    }

    /// Blend two animations
    /// Reference: htree.cpp Blend_Update logic
    fn blend_update(
        htree: &mut HTreeClass,
        transform: Mat4,
        motion0: &HAnimClass,
        frame0: f32,
        motion1: &HAnimClass,
        frame1: f32,
        percentage: f32,
    ) {
        let pivot_count = motion0.num_pivots().min(motion1.num_pivots());
        htree.anim_update_sampled(transform, |index| {
            (index < pivot_count).then(|| (
                motion0.get_translation(index, frame0).lerp(
                    motion1.get_translation(index, frame1), percentage,
                ),
                motion0.get_orientation(index, frame0).slerp(
                    motion1.get_orientation(index, frame1), percentage,
                ),
                motion0.get_visibility(index, frame0) || motion1.get_visibility(index, frame1),
            ))
        });
    }

    /// Compute current frame based on sync time and animation mode
    /// Reference: animobj.cpp:889-974 (Animatable3DObjClass::Compute_Current_Frame)
    fn compute_current_frame(&self, sync_time: f64) -> (f32, f32) {
        let mut frame = self.mode_anim.frame;
        let mut direction = self.mode_anim.anim_direction;

        if self.cur_motion_mode == MotionMode::SingleAnim
            && self.mode_anim.anim_mode != AnimationMode::Manual
        {
            if let Some(ref motion) = self.mode_anim.motion {
                // Calculate frame delta from time
                // Reference: animobj.cpp:904-906
                let sync_time_diff = sync_time - self.mode_anim.last_sync_time;
                let delta = motion.frame_rate
                    * self.mode_anim.frame_rate_multiplier
                    * self.mode_anim.anim_direction
                    * (sync_time_diff as f32)
                    * 0.001; // Convert ms to seconds

                frame += delta;

                // Wrap frame based on animation mode
                // Reference: animobj.cpp:911-964
                let max_frame = motion.num_frames as f32 - 1.0;
                match self.mode_anim.anim_mode {
                    AnimationMode::Once => {
                        // Reference: animobj.cpp:913-917
                        if frame >= max_frame {
                            frame = max_frame;
                        }
                    }
                    AnimationMode::Loop => {
                        // Reference: animobj.cpp:918-926
                        if frame >= max_frame {
                            frame -= max_frame;
                        }
                        if frame >= max_frame {
                            frame = 0.0;
                        }
                    }
                    AnimationMode::OnceBackwards => {
                        // Reference: animobj.cpp:927-930
                        if frame < 0.0 {
                            frame = 0.0;
                        }
                    }
                    AnimationMode::LoopBackwards => {
                        // Reference: animobj.cpp:931-939
                        if frame < 0.0 {
                            frame += max_frame;
                        }
                        if frame < 0.0 {
                            frame = max_frame;
                        }
                    }
                    AnimationMode::PingPong => {
                        // Reference: animobj.cpp:941-964
                        if self.mode_anim.anim_direction >= 1.0 {
                            // Playing forwards, check if we need to reverse
                            if frame >= max_frame {
                                frame = max_frame * 2.0 - frame;
                                if frame >= max_frame {
                                    frame = max_frame;
                                }
                                direction = -1.0;
                            }
                        } else {
                            // Playing backwards, check if we need to reverse
                            if frame < 0.0 {
                                frame = -frame;
                                if frame >= max_frame {
                                    frame = 0.0;
                                }
                                direction = 1.0;
                            }
                        }
                    }
                    AnimationMode::Manual => {}
                }
            }
        }

        (frame, direction)
    }

    /// Progress animation frame based on time
    /// Reference: animobj.cpp:988-1014 (Animatable3DObjClass::Single_Anim_Progress)
    fn single_anim_progress(&mut self, sync_time: f64) {
        if self.cur_motion_mode == MotionMode::SingleAnim {
            let old_prev = self.mode_anim.prev_frame;
            self.mode_anim.prev_frame = self.mode_anim.frame;

            let (new_frame, new_direction) = self.compute_current_frame(sync_time);
            self.mode_anim.frame = new_frame;
            self.mode_anim.anim_direction = new_direction;
            self.mode_anim.last_sync_time = sync_time;

            // Handle duplicate calls in same frame
            // Reference: animobj.cpp:1003-1008
            if self.mode_anim.frame == self.mode_anim.prev_frame {
                self.mode_anim.prev_frame = old_prev;
            }

            self.is_tree_valid = false;
        }
    }

    /// Check if animation is complete (for ONCE mode)
    /// Reference: animobj.cpp:1029-1042 (Animatable3DObjClass::Is_Animation_Complete)
    pub fn is_animation_complete(&self) -> bool {
        if self.cur_motion_mode == MotionMode::SingleAnim {
            if let Some(ref motion) = self.mode_anim.motion {
                match self.mode_anim.anim_mode {
                    AnimationMode::Once => self.mode_anim.frame >= (motion.num_frames as f32 - 1.0),
                    AnimationMode::OnceBackwards => self.mode_anim.frame <= 0.0,
                    _ => false,
                }
            } else {
                false
            }
        } else {
            false
        }
    }

    /// Update animation (call this every frame)
    pub fn update(&mut self, _delta_time: f32, sync_time: f64) {
        if self.cur_motion_mode == MotionMode::SingleAnim
            && self.mode_anim.anim_mode != AnimationMode::Manual
        {
            self.single_anim_progress(sync_time);
        }

        if !self.is_tree_valid {
            self.update_sub_object_transforms();
        }
    }

    /// Release current animation
    /// Reference: animobj.cpp:182-214 (Animatable3DObjClass::Release)
    fn release(&mut self) {
        match self.cur_motion_mode {
            MotionMode::BasePose | MotionMode::None => {}
            MotionMode::SingleAnim => {
                self.mode_anim.motion = None;
            }
            MotionMode::DoubleAnim => {
                self.mode_interp.motion0 = None;
                self.mode_interp.motion1 = None;
            }
            MotionMode::MultipleAnim => {
                self.mode_combo.anim_combo = None;
            }
        }
    }
}

impl Default for Animatable3DObjClass {
    fn default() -> Self {
        Self::new(HTreeClass::default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_transform_management() {
        let htree = HTreeClass::default();
        let mut obj = Animatable3DObjClass::new(htree);

        let new_transform = Mat4::from_translation(glam::Vec3::new(1.0, 2.0, 3.0));
        obj.set_transform(new_transform);

        assert_eq!(obj.get_transform(), new_transform);
    }
}
