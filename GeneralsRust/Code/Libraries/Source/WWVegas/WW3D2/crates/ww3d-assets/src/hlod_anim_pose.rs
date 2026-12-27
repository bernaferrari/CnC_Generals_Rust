//! Scratch `HTreeClass::Anim_Update` evaluation for HLOD ghost freeze.
//!
//! C++ `W3DGhostObject.cpp:113-120` Peek_Animation_And_Info then
//! `Set_Animation(hanim, frame)` MANUAL on the clone. The clone later
//! renders via `HTreeClass::Anim_Update` (`htree.cpp:509-554`) and
//! `HLodClass::Update_Sub_Object_Transforms` (`hlod.cpp:3242`).
//!
//! This module evaluates that pose without mutating prototypes or the
//! cached `HlodInstance`. Empty channels / missing hierarchy fail closed.

use crate::assets::AssetManager;
use crate::prototypes::{
    AnimationChannelData, AnimationPrototype, HierarchyPrototype, HlodInstance,
};
use glam::{Mat4, Quat, Vec3};

fn raw_frame_index(frame: f32, num_frames: u32) -> Option<i32> {
    if !frame.is_finite() || num_frames == 0 {
        return None;
    }
    let rounded = frame.round_ties_even();
    if rounded < i32::MIN as f32 || rounded > i32::MAX as f32 {
        return None;
    }
    let frame = rounded as i32;
    let num_frames = i32::try_from(num_frames).ok()?;
    if frame >= num_frames {
        Some(0)
    } else {
        Some(frame)
    }
}
