use glam::{Mat3, Vec3};

use super::geometry::{
    ray_sphere_intersection_local, ray_triangle_intersection, update_closest_ray_hit,
};
use super::rigid_body::{CollisionShape, RigidBody};
use super::types::RayCastInfo;

impl RigidBody {
    pub(super) fn ray_cast(
        &self,
        origin: Vec3,
        direction: Vec3,
        max_distance: f32,
    ) -> Option<RayCastInfo> {
        match &self.shape {
            CollisionShape::Sphere { radius } => {
                self.sphere_ray_cast(origin, direction, max_distance, *radius)
            }
            CollisionShape::Box { half_extents } => {
                self.box_ray_cast(origin, direction, max_distance, *half_extents)
            }
            CollisionShape::Capsule { radius, height } => {
                self.capsule_ray_cast(origin, direction, max_distance, *radius, *height)
            }
            CollisionShape::Mesh { vertices, indices } => {
                self.mesh_ray_cast(origin, direction, max_distance, vertices, indices)
            }
        }
    }

    fn sphere_ray_cast(
        &self,
        origin: Vec3,
        direction: Vec3,
        max_distance: f32,
        radius: f32,
    ) -> Option<RayCastInfo> {
        let oc = origin - self.position;
        let a = direction.dot(direction);
        let b = 2.0 * oc.dot(direction);
        let c = oc.dot(oc) - radius * radius;
        let discriminant = b * b - 4.0 * a * c;

        if discriminant < 0.0 {
            return None;
        }

        let sqrt_disc = discriminant.sqrt();
        let t1 = (-b - sqrt_disc) / (2.0 * a);
        let t2 = (-b + sqrt_disc) / (2.0 * a);

        let t = if t1 >= 0.0 { t1 } else { t2 };

        if t >= 0.0 && t <= max_distance {
            let point = origin + direction * t;
            let normal = (point - self.position).normalize();

            Some(RayCastInfo {
                point,
                normal,
                distance: t,
            })
        } else {
            None
        }
    }

    fn box_ray_cast(
        &self,
        origin: Vec3,
        direction: Vec3,
        max_distance: f32,
        half_extents: Vec3,
    ) -> Option<RayCastInfo> {
        let rot_mat = Mat3::from_quat(self.rotation);
        let inv_basis = rot_mat.transpose();
        let local_origin = inv_basis * (origin - self.position);
        let local_direction = inv_basis * direction;

        let mut tmin: f32 = 0.0;
        let mut tmax: f32 = max_distance;
        let mut hit_axis: Option<usize> = None;
        let mut hit_side = 0.0;

        for axis in 0..3 {
            let origin_axis = local_origin[axis];
            let direction_axis = local_direction[axis];
            let min_axis = -half_extents[axis];
            let max_axis = half_extents[axis];

            if direction_axis.abs() <= 0.0001 {
                if origin_axis < min_axis || origin_axis > max_axis {
                    return None;
                }
                continue;
            }

            let inv_dir = 1.0 / direction_axis;
            let t1 = (min_axis - origin_axis) * inv_dir;
            let t2 = (max_axis - origin_axis) * inv_dir;
            let (near, far, side) = if t1 < t2 {
                (t1, t2, -1.0)
            } else {
                (t2, t1, 1.0)
            };

            if near > tmin {
                tmin = near;
                hit_axis = Some(axis);
                hit_side = side;
            }

            tmax = tmax.min(far);
            if tmax <= tmin {
                return None;
            }
        }

        if tmin > max_distance {
            return None;
        }

        let point = origin + direction * tmin;
        let normal = if let Some(axis) = hit_axis {
            let mut local_normal = Vec3::ZERO;
            local_normal[axis] = hit_side;
            (rot_mat * local_normal).normalize()
        } else {
            Vec3::ZERO
        };

        Some(RayCastInfo {
            point,
            normal,
            distance: tmin,
        })
    }

    fn mesh_ray_cast(
        &self,
        origin: Vec3,
        direction: Vec3,
        max_distance: f32,
        vertices: &[Vec3],
        indices: &[u32],
    ) -> Option<RayCastInfo> {
        let rot_mat = Mat3::from_quat(self.rotation);
        let inv_basis = rot_mat.transpose();
        let local_origin = inv_basis * (origin - self.position);
        let local_direction = inv_basis * direction;

        let mut closest: Option<RayCastInfo> = None;
        let mut closest_distance = max_distance;

        for tri in indices.as_chunks::<3>().0 {
            let Some(v0) = vertices.get(tri[0] as usize).copied() else {
                continue;
            };
            let Some(v1) = vertices.get(tri[1] as usize).copied() else {
                continue;
            };
            let Some(v2) = vertices.get(tri[2] as usize).copied() else {
                continue;
            };

            if let Some((distance, local_normal)) =
                ray_triangle_intersection(local_origin, local_direction, v0, v1, v2)
                && distance < closest_distance
            {
                closest_distance = distance;
                let point = origin + direction * distance;
                let normal = (rot_mat * local_normal).normalize();
                closest = Some(RayCastInfo {
                    point,
                    normal,
                    distance,
                });
            }
        }

        closest
    }

    fn capsule_ray_cast(
        &self,
        origin: Vec3,
        direction: Vec3,
        max_distance: f32,
        radius: f32,
        height: f32,
    ) -> Option<RayCastInfo> {
        let rot_mat = Mat3::from_quat(self.rotation);
        let inv_basis = rot_mat.transpose();
        let local_origin = inv_basis * (origin - self.position);
        let local_direction = inv_basis * direction;
        let half_height = height * 0.5;

        let mut closest: Option<(f32, Vec3)> = None;

        let a = local_direction.x * local_direction.x + local_direction.z * local_direction.z;
        if a > 0.000001 {
            let b = 2.0 * (local_origin.x * local_direction.x + local_origin.z * local_direction.z);
            let c =
                local_origin.x * local_origin.x + local_origin.z * local_origin.z - radius * radius;
            let discriminant = b * b - 4.0 * a * c;

            if discriminant >= 0.0 {
                let sqrt_disc = discriminant.sqrt();
                for t in [(-b - sqrt_disc) / (2.0 * a), (-b + sqrt_disc) / (2.0 * a)] {
                    if t >= 0.0 && t <= max_distance {
                        let hit = local_origin + local_direction * t;
                        if hit.y >= -half_height && hit.y <= half_height {
                            let normal = Vec3::new(hit.x, 0.0, hit.z).normalize_or_zero();
                            update_closest_ray_hit(&mut closest, t, normal);
                        }
                    }
                }
            }
        }

        for cap_center in [
            Vec3::new(0.0, -half_height, 0.0),
            Vec3::new(0.0, half_height, 0.0),
        ] {
            if let Some((t, normal)) = ray_sphere_intersection_local(
                local_origin,
                local_direction,
                cap_center,
                radius,
                max_distance,
            ) {
                update_closest_ray_hit(&mut closest, t, normal);
            }
        }

        closest.map(|(distance, local_normal)| RayCastInfo {
            point: origin + direction * distance,
            normal: (rot_mat * local_normal).normalize(),
            distance,
        })
    }
}
