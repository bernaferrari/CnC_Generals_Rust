#![allow(
    unused_imports,
    unused_variables,
    dead_code,
    non_snake_case,
    unused_mut,
    unused_assignments,
    clippy::all
)]
use super::*;
use ww3d_collision::{box_triangle, intersection::CastResult, segment_cast};

impl MeshModelClass {
    /// MeshGeometryClass::cast_ray_brute_force delegates bounded segments to
    /// WWMath and changes the surface only when a triangle improves the result.
    pub fn cast_ray(&self, ray: &mut RayCollisionTestClass) -> bool {
        let displacement = ray.line.end - ray.line.start;
        let mut result = CastResult {
            start_bad: ray.result.start_bad,
            fraction: ray.result.fraction,
            normal: ray.result.normal,
            surface_type: ray.result.surface_type,
            compute_contact_point: ray.result.compute_contact_point,
            contact_point: ray.result.contact_point,
        };
        let mut hit = false;
        for triangle in &self.triangles {
            let Some(verts) = triangle_vertices(triangle, &self.vertices) else {
                continue;
            };
            // Preserve the supplied polygon normal, including its magnitude;
            // neither meshgeometry.cpp nor colmathline.cpp normalizes it here.
            if segment_cast::cast_triangle(
                ray.line.start,
                displacement,
                &verts,
                w3d_to_vec3(&triangle.normal),
                &mut result,
            ) {
                hit = true;
                result.surface_type = triangle.attributes;
            }
        }
        if hit {
            ray.result.fraction = result.fraction;
            ray.result.normal = result.normal;
            ray.result.surface_type = result.surface_type;
            if result.compute_contact_point {
                ray.result.contact_point = result.contact_point;
            }
        }
        hit
    }

    pub fn cast_aabox(&self, boxtest: &mut AABoxCollisionTestClass) -> bool {
        let aligned_box = AABoxClass::from_center_extent(
            boxtest.box_obj.center,
            boxtest.box_obj.extent.abs(),
        );
        let movement = boxtest.move_vector;

        let mut best: Option<CastResult> = None;

        for triangle in &self.triangles {
            let Some(vertices) = triangle_vertices(triangle, &self.vertices) else {
                continue;
            };

            let mut result = CastResult::new();
            result.compute_contact_point = true;
            if box_triangle::cast_aabox(
                &aligned_box,
                &movement,
                &vertices,
                box_cast_triangle_normal(triangle, &vertices),
                &mut result,
            ) {
                let replace = match &best {
                    None => true,
                    Some(existing) => {
                        if result.start_bad && !existing.start_bad {
                            true
                        } else if !result.start_bad && existing.start_bad {
                            false
                        } else {
                            result.fraction < existing.fraction
                        }
                    }
                };

                if replace {
                    best = Some(result.clone());
                }
            }
        }

        if let Some(best_hit) = best {
            let mut contact_points = Vec::new();
            if best_hit.compute_contact_point {
                contact_points.push(best_hit.contact_point);
            }

            boxtest.result = Some(AABoxCollisionResult {
                intersection: true,
                contact_points,
            });
            return true;
        }

        boxtest.result = Some(AABoxCollisionResult {
            intersection: false,
            contact_points: Vec::new(),
        });
        false
    }

    pub fn intersect_aabox(&self, boxtest: &AABoxIntersectionTestClass) -> bool {
        let aligned_box = AABoxClass::from_center_extent(
            boxtest.box_obj.center,
            boxtest.box_obj.extent.abs(),
        );
        for triangle in &self.triangles {
            let Some(vertices) = triangle_vertices(triangle, &self.vertices) else {
                continue;
            };

            if box_triangle::intersects_aabox(&aligned_box, &vertices) {
                return true;
            }
        }
        false
    }

    /// C++ meshgeometry.cpp Cast_OBBox / CollisionMath::Collide(OBBox, move, Tri)
    pub fn cast_obbox(&self, boxtest: &mut OBBoxCollisionTestClass) -> bool {
        let oriented_box = OBBoxClass::new(
            boxtest.box_obj.center,
            boxtest.box_obj.extent.abs(),
            boxtest.box_obj.basis,
        );
        let movement = boxtest.move_vector;

        let mut best: Option<CastResult> = None;

        for triangle in &self.triangles {
            let Some(vertices) = triangle_vertices(triangle, &self.vertices) else {
                continue;
            };

            let mut result = CastResult::new();
            result.compute_contact_point = true;
            if box_triangle::cast_obbox(
                &oriented_box,
                &movement,
                &vertices,
                &Vec3::ZERO,
                &mut result,
            ) {
                let replace = match &best {
                    None => true,
                    Some(existing) => {
                        if result.start_bad && !existing.start_bad {
                            true
                        } else if !result.start_bad && existing.start_bad {
                            false
                        } else {
                            result.fraction < existing.fraction
                        }
                    }
                };

                if replace {
                    best = Some(result.clone());
                }
            }
        }

        if let Some(best_hit) = best {
            let mut contact_points = Vec::new();
            if best_hit.compute_contact_point {
                contact_points.push(best_hit.contact_point);
            }

            boxtest.result = Some(OBBoxCollisionResult {
                intersection: true,
                contact_points,
            });
            return true;
        }

        boxtest.result = Some(OBBoxCollisionResult {
            intersection: false,
            contact_points: Vec::new(),
        });
        false
    }

    pub fn intersect_obbox(&self, boxtest: &OBBoxIntersectionTestClass) -> bool {
        let center = boxtest.box_obj.center;
        let axes = boxtest.box_obj.basis.map(Vec3::normalize);
        let aligned_box =
            AABoxClass::from_center_extent(Vec3::ZERO, boxtest.box_obj.extent.abs());

        for triangle in &self.triangles {
            let Some(verts) = triangle_vertices(triangle, &self.vertices) else {
                continue;
            };

            let local_vertices = verts.map(|vertex| box_local_vertex(vertex, center, axes));
            if box_triangle::intersects_aabox(&aligned_box, &local_vertices) {
                return true;
            }
        }

        false
    }

    pub fn generate_rigid_apt(&self, volume: &OBBoxClass, apt: &mut Vec<u32>) {
        apt.clear();

        let center = volume.center;
        let extents = Vec3::new(
            volume.extent.x.abs(),
            volume.extent.y.abs(),
            volume.extent.z.abs(),
        );
        let axes = [
            normalize_or(volume.basis[0], Vec3::X),
            normalize_or(volume.basis[1], Vec3::Y),
            normalize_or(volume.basis[2], Vec3::Z),
        ];
        let aligned_box = AABoxClass::from_center_extent(Vec3::ZERO, extents);

        for (index, triangle) in self.triangles.iter().enumerate() {
            let Some(verts) = triangle_vertices(triangle, &self.vertices) else {
                continue;
            };

            let local_vertices = verts.map(|vertex| box_local_vertex(vertex, center, axes));
            if box_triangle::intersects_aabox(&aligned_box, &local_vertices) {
                apt.push(index as u32);
            }
        }
    }

    pub fn generate_skin_apt(
        &self,
        world_box: &OBBoxClass,
        apt: &mut Vec<u32>,
        world_vertices: &[Vec3],
    ) {
        apt.clear();
        if world_vertices.len() < self.vertices.len() {
            return;
        }

        let center = world_box.center;
        let extents = Vec3::new(
            world_box.extent.x.abs(),
            world_box.extent.y.abs(),
            world_box.extent.z.abs(),
        );
        let axes = [
            normalize_or(world_box.basis[0], Vec3::X),
            normalize_or(world_box.basis[1], Vec3::Y),
            normalize_or(world_box.basis[2], Vec3::Z),
        ];
        let aligned_box = AABoxClass::from_center_extent(Vec3::ZERO, extents);

        for (index, triangle) in self.triangles.iter().enumerate() {
            let idx0 = triangle.vindex[0] as usize;
            let idx1 = triangle.vindex[1] as usize;
            let idx2 = triangle.vindex[2] as usize;
            if idx0 >= world_vertices.len()
                || idx1 >= world_vertices.len()
                || idx2 >= world_vertices.len()
            {
                continue;
            }

            let world_positions = [
                world_vertices[idx0],
                world_vertices[idx1],
                world_vertices[idx2],
            ];

            let local_vertices = world_positions.map(|vertex| box_local_vertex(vertex, center, axes));
            if box_triangle::intersects_aabox(&aligned_box, &local_vertices) {
                apt.push(index as u32);
            }
        }
    }
}

fn box_local_vertex(vertex: Vec3, center: Vec3, axes: [Vec3; 3]) -> Vec3 {
    let offset = vertex - center;
    Vec3::new(offset.dot(axes[0]), offset.dot(axes[1]), offset.dot(axes[2]))
}

#[cfg(test)]
mod ray_cast_tests {
    use super::*;
    use crate::render_object_system::RenderObjClass;
    use std::sync::Arc;
    use ww3d_geometry::LineSegment;

    fn cast(mesh: &MeshClass, ray: &mut RayCollisionTestClass, through_trait: bool) -> bool {
        if through_trait {
            let object: &dyn RenderObjClass = mesh;
            object.cast_ray(ray)
        } else {
            mesh.cast_ray(ray)
        }
    }

    fn ray(start: Vec3, end: Vec3) -> RayCollisionTestClass {
        RayCollisionTestClass::new(LineSegment::new(start, end), 1)
    }

}
