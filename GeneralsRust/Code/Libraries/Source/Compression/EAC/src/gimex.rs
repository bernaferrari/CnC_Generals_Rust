//! GIMEX API definitions (ported from gimex.h).

use core::ffi::c_void;

pub type GCHANNEL = u8;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct ARGB {
    pub b: GCHANNEL,
    pub g: GCHANNEL,
    pub r: GCHANNEL,
    pub a: GCHANNEL,
}

