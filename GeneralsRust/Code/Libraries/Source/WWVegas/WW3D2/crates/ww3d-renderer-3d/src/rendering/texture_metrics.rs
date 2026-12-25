//! Texture format decision logging for validation and diagnostics.
//!
//! The original DirectX renderer exposed rich diagnostic output around
//! `Get_Valid_Texture_Format` so tools could assert the runtime choices.
//! This module mirrors that behaviour for the WGPU port by recording the
//! format decisions taken whenever a texture is ingested.

use crate::core::ww3dformat::{FormatDecision, WW3DFormat};
use crate::lock_or_recover;

/// Recorded texture format decision.
#[cfg_attr(
    feature = "serde_support",
    derive(serde::Serialize, serde::Deserialize)
)]
#[derive(Clone, Debug)]
pub struct TextureDecisionRecord {
    pub name: String,
    pub source_format: WW3DFormat,
    pub preferred_format: WW3DFormat,
    pub resolved_format: WW3DFormat,
    pub requires_decompression: bool,
    pub mip_levels: u32,
}

/// Record a texture format decision for later analysis.
pub fn record_decision(
    r3d: &crate::process_state::Renderer3dState,
    name: impl Into<String>,
    decision: &FormatDecision,
    mip_levels: u32,
) {
    let record = TextureDecisionRecord {
        name: name.into(),
        source_format: decision.source_format,
        preferred_format: decision.preferred_format,
        resolved_format: decision.format,
        requires_decompression: decision.requires_decompression,
        mip_levels,
    };

    lock_or_recover(&r3d.texture_decisions).push(record);
}

