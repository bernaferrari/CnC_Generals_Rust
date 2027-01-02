//! World box the camera can see, used to cull particles and snow.

mod frustum;
pub use frustum::clipped_visible_box_z_up;

/// Terrain-and-sky AABB used by particle cull (C++ getMaximumVisibleBox(..., TRUE)).
#[derive(Debug, Clone, Copy)]
pub struct VisibleBox {
    pub center: [f32; 3],
    pub extent: [f32; 3],
}
