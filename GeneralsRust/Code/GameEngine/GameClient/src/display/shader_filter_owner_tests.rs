//! Actual owned WGPU resource admission; no Engine/window or tactical adapter.
use super::*;
use crate::display::view::{Point3, Vector2};
use crate::display::view_filter::ViewFilterState;

#[test]
fn filter_gpu_resource_slots_are_distinct_without_gpu_initialization() {
    crate::test_support::ensure_ambient_host();
    let a = ShaderFilterResources::default();
    let b = ShaderFilterResources::default();
    assert!(!std::ptr::eq(&a, &b));
    assert!(a.scene_view().is_none());
    assert!(b.scene_view().is_none());
    assert!(!a.has_scene_capture_for(8, 8, wgpu::TextureFormat::Rgba8Unorm));
    assert!(!b.has_scene_capture_for(8, 8, wgpu::TextureFormat::Rgba8Unorm));
}

