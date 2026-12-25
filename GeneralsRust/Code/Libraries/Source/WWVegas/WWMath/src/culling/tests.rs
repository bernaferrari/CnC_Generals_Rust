//! Comprehensive tests for the culling system implementations

#[cfg(test)]
use crate::{AABox, Cullable, Frustum, Matrix3D, Sphere, Vector2, Vector3};
#[cfg(test)]
use std::sync::Arc;

#[cfg(test)]
#[derive(Debug)]
pub struct TestCullable {
    id: u64,
    bbox: AABox,
}

#[cfg(test)]
impl TestCullable {
    pub fn new(id: u64, center: Vector3, extent: Vector3) -> Self {
        Self {
            id,
            bbox: AABox::new(center, extent),
        }
    }
}

#[cfg(test)]
impl Cullable for TestCullable {
    fn get_cull_box(&self) -> AABox {
        self.bbox
    }

    fn set_cull_box(&mut self, box_: AABox, _just_loaded: bool) {
        self.bbox = box_;
    }

    fn get_id(&self) -> u64 {
        self.id
    }
}

#[cfg(test)]
mod tests {
    use super::TestCullable;
    use crate::culling::{CollisionMath, CullStats, Cullable};
    use crate::{AABox, Frustum, Matrix3D, Sphere, Vector2, Vector3};
    use std::sync::Arc;

    #[test]
    fn test_cull_stats_default() {
        let stats = CullStats::new();
        assert_eq!(stats.node_count, 0);
        assert_eq!(stats.nodes_accepted, 0);
        assert_eq!(stats.nodes_trivially_accepted, 0);
        assert_eq!(stats.nodes_rejected, 0);
    }

    #[test]
    fn test_cull_stats_reset() {
        let mut stats = CullStats::new();
        stats.node_count = 100;
        stats.nodes_accepted = 50;
        stats.nodes_trivially_accepted = 25;
        stats.nodes_rejected = 25;

        stats.reset();

        assert_eq!(stats.node_count, 100); // node_count should not reset
        assert_eq!(stats.nodes_accepted, 0);
        assert_eq!(stats.nodes_trivially_accepted, 0);
        assert_eq!(stats.nodes_rejected, 0);
    }

    #[test]
    fn test_cullable_trait() {
        let mut obj = TestCullable::new(42, Vector3::ZERO, Vector3::new(1.0, 1.0, 1.0));

        assert_eq!(obj.get_id(), 42);
        assert_eq!(obj.get_cull_box().center, Vector3::ZERO);
        assert_eq!(obj.get_cull_box().extent, Vector3::new(1.0, 1.0, 1.0));

        let new_box = AABox::new(Vector3::new(5.0, 5.0, 5.0), Vector3::new(2.0, 2.0, 2.0));
        obj.set_cull_box(new_box, false);
        assert_eq!(obj.get_cull_box().center, Vector3::new(5.0, 5.0, 5.0));
        assert_eq!(obj.get_cull_box().extent, Vector3::new(2.0, 2.0, 2.0));
    }
}
