use glam::{Mat4, Quat, Vec3};
use std::sync::Arc;
use ww3d_animation::{
    Animatable3DObjClass, AnimationMode, BitChannelClass, HAnimClass, HRawAnimClass, HTreeClass,
};

fn bit_anim(name: &str, hierarchy: &str, frames: u32, pivots: usize, bits: Vec<BitChannelClass>) -> HAnimClass {
    let mut raw = HRawAnimClass::new(name, hierarchy, frames, 30);
    bits.into_iter().for_each(|channel| raw.add_bit_channel(channel));
    HAnimClass::from_raw(raw.bind_to_hierarchy(pivots))
}

