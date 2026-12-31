#![allow(dead_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used))]
//! WW3D Collision Detection System
//!
//! This crate provides collision detection and spatial partitioning for the WW3D engine.
//! It includes ray casting, bounding volume hierarchies, and collision queries.
//!
//! Mesh collision dispatch belongs to renderer mesh/model owners, mirroring
//! C++ `MeshClass` and `MeshGeometryClass`; this crate does not expose a separate
//! world collision dispatcher.


pub mod aabtree;
pub mod aabtree_builder;
pub mod aabtree_extended;
pub mod bounding_volumes;
pub mod box_triangle;
pub mod collision_math;
pub mod collision_tests;
pub mod intersection;
pub mod physics_integration;
pub mod screen_picking;
pub mod segment_cast;
pub mod w3d_io;

pub mod tree {
    pub use crate::aabtree::*;
}

pub mod volumes {
    pub use crate::bounding_volumes::*;
}

pub mod test_support {
    pub use crate::collision_tests::*;
}

pub mod intersection_api {
    pub use crate::intersection::*;
}

pub mod spatial {
}

pub use crate::bounding_volumes::{AABox, OBBox, Plane, Sphere, aabox::AABoxClass, obbox::OBBoxClass, plane::PlaneClass, sphere::SphereClass};

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3;

    #[test]
    fn test_sphere_ray_intersect() {
        let sphere = Sphere::new(Vec3::ZERO, 1.0);
        // Ray through center should hit
        assert!(sphere.ray_intersects(Vec3::new(-2.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0)));
        // Ray missing sphere should not hit
        assert!(!sphere.ray_intersects(Vec3::new(0.0, 2.0, 0.0), Vec3::new(1.0, 0.0, 0.0)));
    }

    #[test]
    fn test_sphere_sphere_intersect() {
        let a = Sphere::new(Vec3::ZERO, 1.0);
        let b = Sphere::new(Vec3::new(1.5, 0.0, 0.0), 1.0);
        // Should intersect (touching)
        assert!(a.intersects_sphere(&b));

        let c = Sphere::new(Vec3::new(3.0, 0.0, 0.0), 1.0);
        // Should not intersect
        assert!(!a.intersects_sphere(&c));
    }

}
