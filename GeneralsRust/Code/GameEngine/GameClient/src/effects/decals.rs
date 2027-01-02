//! Ground decals ready to draw.

use glam::Vec3;

#[derive(Debug, Clone, Default)]
pub struct DecalRenderItem {
    pub position: Vec3,
    pub size: f32,
    pub size_x: f32,
    pub size_y: f32,
    pub rotation: f32,
    pub color: [f32; 4],
    pub texture_name: String,
    pub shadow_type: u32,
    /// C++ `m_decalOffsetU/V`.
    pub uv_offset: [f32; 2],
    /// C++ `W3DProjectedShadow.cpp:821, 1018-1035`: non-ground bridge/layer height clamp.
    pub layer_height: Option<f32>,
}
