use glam::{Mat3, Vec3};

use super::geometry::{
    capsule_segment_endpoints, closest_point_on_segment, closest_point_on_triangle,
    closest_points_between_segments, closest_segment_point_to_aabb,
    closest_segment_triangle_points, mesh_world_triangles, orient_normal,
    triangle_aabb_intersection, triangle_normal, triangles_intersect,
};
use super::rigid_body::{CollisionShape, RigidBody};
use super::types::CollisionInfo;

impl RigidBody {
    pub(super) fn collide_with(&self, other: &RigidBody) -> Option<CollisionInfo> {
        match (&self.shape, &other.shape) {
            (CollisionShape::Sphere { radius: r1 }, CollisionShape::Sphere { radius: r2 }) => {
                self.sphere_sphere_collision(other, *r1, *r2)
            }
            (
                CollisionShape::Box { half_extents: e1 },
                CollisionShape::Box { half_extents: e2 },
            ) => self.box_box_collision(other, *e1, *e2),
            (CollisionShape::Sphere { radius }, CollisionShape::Box { half_extents }) => {
                self.sphere_box_collision(other, *radius, *half_extents)
            }
            (CollisionShape::Box { half_extents }, CollisionShape::Sphere { radius }) => other
                .sphere_box_collision(self, *radius, *half_extents)
                .map(|mut info| {
                    info.normal = -info.normal;
                    info
                }),
            (
                CollisionShape::Sphere { radius },
                CollisionShape::Capsule {
                    radius: capsule_radius,
                    height,
                },
            ) => self.sphere_capsule_collision(other, *radius, *capsule_radius, *height),
            (
                CollisionShape::Capsule {
                    radius: capsule_radius,
                    height,
                },
                CollisionShape::Sphere { radius },
            ) => other
                .sphere_capsule_collision(self, *radius, *capsule_radius, *height)
                .map(|mut info| {
                    info.normal = -info.normal;
                    info
                }),
            (
                CollisionShape::Capsule {
                    radius: r1,
                    height: h1,
                },
                CollisionShape::Capsule {
                    radius: r2,
                    height: h2,
                },
            ) => self.capsule_capsule_collision(other, *r1, *h1, *r2, *h2),
            (CollisionShape::Box { half_extents }, CollisionShape::Capsule { radius, height }) => {
                self.box_capsule_collision(other, *half_extents, *radius, *height)
            }
            (CollisionShape::Capsule { radius, height }, CollisionShape::Box { half_extents }) => {
                other
                    .box_capsule_collision(self, *half_extents, *radius, *height)
                    .map(|mut info| {
                        info.normal = -info.normal;
                        info
                    })
            }
            (CollisionShape::Sphere { radius }, CollisionShape::Mesh { vertices, indices }) => {
                self.sphere_mesh_collision(other, *radius, vertices, indices)
            }
            (CollisionShape::Mesh { vertices, indices }, CollisionShape::Sphere { radius }) => {
                other
                    .sphere_mesh_collision(self, *radius, vertices, indices)
                    .map(|mut info| {
                        info.normal = -info.normal;
                        info
                    })
            }
            (CollisionShape::Box { half_extents }, CollisionShape::Mesh { vertices, indices }) => {
                self.box_mesh_collision(other, *half_extents, vertices, indices)
            }
            (CollisionShape::Mesh { vertices, indices }, CollisionShape::Box { half_extents }) => {
                other
                    .box_mesh_collision(self, *half_extents, vertices, indices)
                    .map(|mut info| {
                        info.normal = -info.normal;
                        info
                    })
            }
            (
                CollisionShape::Capsule { radius, height },
                CollisionShape::Mesh { vertices, indices },
            ) => self.capsule_mesh_collision(other, *radius, *height, vertices, indices),
            (
                CollisionShape::Mesh { vertices, indices },
                CollisionShape::Capsule { radius, height },
            ) => other
                .capsule_mesh_collision(self, *radius, *height, vertices, indices)
                .map(|mut info| {
                    info.normal = -info.normal;
                    info
                }),
            (
                CollisionShape::Mesh {
                    vertices: vertices_a,
                    indices: indices_a,
                },
                CollisionShape::Mesh {
                    vertices: vertices_b,
                    indices: indices_b,
                },
            ) => self.mesh_mesh_collision(other, vertices_a, indices_a, vertices_b, indices_b),
        }
    }

    fn sphere_sphere_collision(
        &self,
        other: &RigidBody,
        r1: f32,
        r2: f32,
    ) -> Option<CollisionInfo> {
        let direction = other.position - self.position;
        let distance = direction.length();
        let min_distance = r1 + r2;

        if distance < min_distance {
            let normal = direction.normalize();
            let contact_point = self.position + normal * r1;
            let penetration = min_distance - distance;

            Some(CollisionInfo {
                contact_point,
                normal,
                penetration,
            })
        } else {
            None
        }
    }

    fn box_box_collision(&self, other: &RigidBody, e1: Vec3, e2: Vec3) -> Option<CollisionInfo> {
        // OBB collision using SAT (Separating Axis Theorem)

        // Get rotation matrices
        let rot1 = Mat3::from_quat(self.rotation);
        let rot2 = Mat3::from_quat(other.rotation);

        // Box axes in world space
        let axes1 = [rot1.x_axis, rot1.y_axis, rot1.z_axis];
        let axes2 = [rot2.x_axis, rot2.y_axis, rot2.z_axis];

        // Center difference
        let t = other.position - self.position;

        // Test all 15 potential separating axes
        let mut min_penetration = f32::MAX;
        let mut best_axis = Vec3::ZERO;
        let mut best_axis_flipped = false;

        // Test box1's face normals (3 axes)
        for i in 0..3 {
            let axis = axes1[i];
            let (overlap, penetration) = self.test_obb_axis(axis, e1, e2, &axes1, &axes2, t);
            if !overlap {
                return None;
            }
            if penetration < min_penetration {
                min_penetration = penetration;
                best_axis = axis;
                best_axis_flipped = t.dot(axis) < 0.0;
            }
        }

        // Test box2's face normals (3 axes)
        for i in 0..3 {
            let axis = axes2[i];
            let (overlap, penetration) = self.test_obb_axis(axis, e1, e2, &axes1, &axes2, t);
            if !overlap {
                return None;
            }
            if penetration < min_penetration {
                min_penetration = penetration;
                best_axis = axis;
                best_axis_flipped = t.dot(axis) < 0.0;
            }
        }

        // Test edge cross products (9 axes)
        for i in 0..3 {
            for j in 0..3 {
                let axis = axes1[i].cross(axes2[j]);
                if axis.length_squared() < 0.001 {
                    continue; // Skip near-parallel axes
                }
                let axis_normalized = axis.normalize();
                let (overlap, penetration) =
                    self.test_obb_axis(axis_normalized, e1, e2, &axes1, &axes2, t);
                if !overlap {
                    return None;
                }
                if penetration < min_penetration {
                    min_penetration = penetration;
                    best_axis = axis_normalized;
                    best_axis_flipped = t.dot(axis_normalized) < 0.0;
                }
            }
        }

        // We have a collision - ensure penetration is valid
        let normal = if best_axis_flipped {
            -best_axis
        } else {
            best_axis
        };

        // Improved contact point calculation
        // Place contact point at the midpoint between boxes along the separation axis
        // Add a small offset to prevent re-penetration
        let contact_point = self.position + t * 0.5 + normal * (min_penetration * 0.5);

        Some(CollisionInfo {
            contact_point,
            normal,
            penetration: min_penetration,
        })
    }

    fn test_obb_axis(
        &self,
        axis: Vec3,
        e1: Vec3,
        e2: Vec3,
        axes1: &[Vec3; 3],
        axes2: &[Vec3; 3],
        t: Vec3,
    ) -> (bool, f32) {
        // Project half-extents onto axis
        let r1 = e1.x * axes1[0].dot(axis).abs()
            + e1.y * axes1[1].dot(axis).abs()
            + e1.z * axes1[2].dot(axis).abs();

        let r2 = e2.x * axes2[0].dot(axis).abs()
            + e2.y * axes2[1].dot(axis).abs()
            + e2.z * axes2[2].dot(axis).abs();

        let distance = t.dot(axis).abs();
        let penetration = r1 + r2 - distance;

        (penetration >= 0.0, penetration)
    }

    fn sphere_box_collision(
        &self,
        other: &RigidBody,
        radius: f32,
        half_extents: Vec3,
    ) -> Option<CollisionInfo> {
        // Transform sphere center to box local space
        let rot_mat = Mat3::from_quat(other.rotation);
        let sphere_local = rot_mat.transpose() * (self.position - other.position);

        // Find closest point on box (in local space)
        let closest = Vec3::new(
            sphere_local.x.clamp(-half_extents.x, half_extents.x),
            sphere_local.y.clamp(-half_extents.y, half_extents.y),
            sphere_local.z.clamp(-half_extents.z, half_extents.z),
        );

        let distance_vec = sphere_local - closest;
        let distance = distance_vec.length();

        if distance < radius {
            let normal = if distance > 0.0 {
                // Keep collision normals consistent with the rest of the solver:
                // `normal` points from `self` (sphere) towards `other` (box).
                // This ensures penetration correction moves bodies apart correctly.
                rot_mat * (-distance_vec.normalize())
            } else {
                // Sphere center inside box, use closest face
                Vec3::new(0.0, 1.0, 0.0)
            };

            // Contact point in world space
            let contact_point = other.position + rot_mat * closest;
            let penetration = radius - distance;

            Some(CollisionInfo {
                contact_point,
                normal,
                penetration,
            })
        } else {
            None
        }
    }

    fn sphere_capsule_collision(
        &self,
        other: &RigidBody,
        sphere_radius: f32,
        capsule_radius: f32,
        capsule_height: f32,
    ) -> Option<CollisionInfo> {
        let (cap_a, cap_b) = capsule_segment_endpoints(other, capsule_height);
        let closest = closest_point_on_segment(self.position, cap_a, cap_b);
        let sphere_to_capsule = closest - self.position;
        let distance = sphere_to_capsule.length();
        let min_distance = sphere_radius + capsule_radius;

        if distance < min_distance {
            let normal = if distance > 0.000001 {
                sphere_to_capsule / distance
            } else {
                (other.position - self.position)
                    .try_normalize()
                    .unwrap_or(Vec3::Y)
            };

            Some(CollisionInfo {
                contact_point: closest,
                normal,
                penetration: min_distance - distance,
            })
        } else {
            None
        }
    }

    fn capsule_capsule_collision(
        &self,
        other: &RigidBody,
        r1: f32,
        h1: f32,
        r2: f32,
        h2: f32,
    ) -> Option<CollisionInfo> {
        let (a0, a1) = capsule_segment_endpoints(self, h1);
        let (b0, b1) = capsule_segment_endpoints(other, h2);
        let (point_a, point_b) = closest_points_between_segments(a0, a1, b0, b1);
        let self_to_other = point_b - point_a;
        let distance = self_to_other.length();
        let min_distance = r1 + r2;

        if distance < min_distance {
            let normal = if distance > 0.000001 {
                self_to_other / distance
            } else {
                (other.position - self.position)
                    .try_normalize()
                    .unwrap_or(Vec3::Y)
            };

            Some(CollisionInfo {
                contact_point: (point_a + point_b) * 0.5,
                normal,
                penetration: min_distance - distance,
            })
        } else {
            None
        }
    }

    fn box_capsule_collision(
        &self,
        other: &RigidBody,
        half_extents: Vec3,
        capsule_radius: f32,
        capsule_height: f32,
    ) -> Option<CollisionInfo> {
        let box_rot = Mat3::from_quat(self.rotation);
        let inv_box_rot = box_rot.transpose();
        let (cap_a, cap_b) = capsule_segment_endpoints(other, capsule_height);
        let local_a = inv_box_rot * (cap_a - self.position);
        let local_b = inv_box_rot * (cap_b - self.position);
        let (local_segment_point, local_box_point) =
            closest_segment_point_to_aabb(local_a, local_b, half_extents);
        let local_delta = local_segment_point - local_box_point;
        let distance = local_delta.length();

        if distance < capsule_radius {
            let local_normal: Vec3 = if distance > 0.000001 {
                local_delta / distance
            } else {
                let local_center = inv_box_rot * (other.position - self.position);
                local_center.try_normalize().unwrap_or(Vec3::Y)
            };

            Some(CollisionInfo {
                contact_point: self.position + box_rot * local_box_point,
                normal: (box_rot * local_normal).normalize(),
                penetration: capsule_radius - distance,
            })
        } else {
            None
        }
    }

    fn sphere_mesh_collision(
        &self,
        other: &RigidBody,
        radius: f32,
        vertices: &[Vec3],
        indices: &[u32],
    ) -> Option<CollisionInfo> {
        let mesh_rot = Mat3::from_quat(other.rotation);
        let mut best: Option<CollisionInfo> = None;
        let mut best_distance = radius;

        for (v0, v1, v2) in mesh_world_triangles(other, vertices, indices) {
            let closest = closest_point_on_triangle(self.position, v0, v1, v2);
            let delta = closest - self.position;
            let distance = delta.length();

            if distance < best_distance {
                let tri_normal = triangle_normal(v0, v1, v2);
                let normal = if distance > 0.000001 {
                    delta / distance
                } else {
                    orient_normal(tri_normal, other.position - self.position)
                        .unwrap_or(mesh_rot * Vec3::Y)
                };

                best_distance = distance;
                best = Some(CollisionInfo {
                    contact_point: closest,
                    normal: normal.normalize_or_zero(),
                    penetration: radius - distance,
                });
            }
        }

        best
    }

    fn box_mesh_collision(
        &self,
        other: &RigidBody,
        half_extents: Vec3,
        vertices: &[Vec3],
        indices: &[u32],
    ) -> Option<CollisionInfo> {
        let box_rot = Mat3::from_quat(self.rotation);
        let inv_box_rot = box_rot.transpose();
        let mut best: Option<CollisionInfo> = None;
        let mut best_penetration = f32::MAX;

        for (v0, v1, v2) in mesh_world_triangles(other, vertices, indices) {
            let local_v0 = inv_box_rot * (v0 - self.position);
            let local_v1 = inv_box_rot * (v1 - self.position);
            let local_v2 = inv_box_rot * (v2 - self.position);

            if let Some(hit) =
                triangle_aabb_intersection(local_v0, local_v1, local_v2, half_extents)
                && hit.penetration < best_penetration
            {
                best_penetration = hit.penetration;
                best = Some(CollisionInfo {
                    contact_point: self.position + box_rot * hit.contact_point,
                    normal: (box_rot * hit.normal).normalize_or_zero(),
                    penetration: hit.penetration,
                });
            }
        }

        best
    }

    fn capsule_mesh_collision(
        &self,
        other: &RigidBody,
        radius: f32,
        height: f32,
        vertices: &[Vec3],
        indices: &[u32],
    ) -> Option<CollisionInfo> {
        let (seg_a, seg_b) = capsule_segment_endpoints(self, height);
        let mut best: Option<CollisionInfo> = None;
        let mut best_distance = radius;

        for (v0, v1, v2) in mesh_world_triangles(other, vertices, indices) {
            let (segment_point, triangle_point) =
                closest_segment_triangle_points(seg_a, seg_b, v0, v1, v2);
            let delta = triangle_point - segment_point;
            let distance = delta.length();

            if distance < best_distance {
                let tri_normal = triangle_normal(v0, v1, v2);
                let normal = if distance > 0.000001 {
                    delta / distance
                } else {
                    orient_normal(tri_normal, other.position - self.position).unwrap_or(Vec3::Y)
                };

                best_distance = distance;
                best = Some(CollisionInfo {
                    contact_point: triangle_point,
                    normal: normal.normalize_or_zero(),
                    penetration: radius - distance,
                });
            }
        }

        best
    }

    fn mesh_mesh_collision(
        &self,
        other: &RigidBody,
        vertices_a: &[Vec3],
        indices_a: &[u32],
        vertices_b: &[Vec3],
        indices_b: &[u32],
    ) -> Option<CollisionInfo> {
        let tris_a = mesh_world_triangles(self, vertices_a, indices_a);
        let tris_b = mesh_world_triangles(other, vertices_b, indices_b);

        for &(a0, a1, a2) in &tris_a {
            for &(b0, b1, b2) in &tris_b {
                if triangles_intersect(a0, a1, a2, b0, b1, b2) {
                    let center_a = (a0 + a1 + a2) / 3.0;
                    let center_b = (b0 + b1 + b2) / 3.0;
                    let tri_normal = triangle_normal(a0, a1, a2);
                    let normal = (center_b - center_a)
                        .try_normalize()
                        .or_else(|| orient_normal(tri_normal, other.position - self.position))
                        .unwrap_or(Vec3::Y);

                    return Some(CollisionInfo {
                        contact_point: (center_a + center_b) * 0.5,
                        normal,
                        penetration: 0.001,
                    });
                }
            }
        }

        None
    }
}
