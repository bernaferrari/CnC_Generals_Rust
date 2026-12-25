use crate::lock_or_recover;
use std::env;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextureFilterQuality {
    Bilinear,
    Trilinear,
    Anisotropic,
}

#[derive(Debug, Clone, Copy)]
pub struct RendererConfig {
    pub prefer_16bit_textures: bool,
    pub force_srgb_textures: bool,
    pub filter_quality: TextureFilterQuality,
    pub max_anisotropy: u16,
}

impl Default for RendererConfig {
    fn default() -> Self {
        Self {
            prefer_16bit_textures: false,
            force_srgb_textures: false,
            filter_quality: TextureFilterQuality::Anisotropic,
            max_anisotropy: 8,
        }
    }
}

pub fn get(r3d: &crate::process_state::Renderer3dState) -> RendererConfig {
    lock_or_recover(&r3d.config).clone()
}

pub fn set(r3d: &crate::process_state::Renderer3dState, cfg: RendererConfig) {
    let mut cfg = cfg;
    cfg.max_anisotropy = cfg.max_anisotropy.clamp(1, 16);
    *lock_or_recover(&r3d.config) = cfg;
}
