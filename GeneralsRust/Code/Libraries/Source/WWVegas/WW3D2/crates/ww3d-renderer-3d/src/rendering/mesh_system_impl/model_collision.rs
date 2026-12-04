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

    fn triangle_mesh() -> MeshClass {
        let mut model = MeshModelClass::new("ray contract");
        model.vertices = vec![
            W3dVectorStruct { x: -1.0, y: -1.0, z: 0.0 },
            W3dVectorStruct { x: 1.0, y: -1.0, z: 0.0 },
            W3dVectorStruct { x: 0.0, y: 1.0, z: 0.0 },
        ];
        model.triangles = vec![W3dTriangleStruct {
            vindex: [0, 1, 2],
            attributes: 37,
            // Deliberately non-unit and opposite to the winding.
            normal: W3dVectorStruct { x: 0.0, y: 0.0, z: -2.0 },
            distance: 0.0,
        }];
        let mut mesh = MeshClass::new();
        mesh.set_collision_type(1);
        mesh.model = Some(Arc::new(model));
        mesh
    }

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

    #[test]
    fn mesh_box_queries_preserve_contact_and_polygon_selection() {
        let mesh = triangle_mesh();
        let model = mesh.model.as_deref().unwrap();
        let extent = Vec3::splat(0.25);
        let center = Vec3::Z;
        let movement = -2.0 * Vec3::Z;
        let basis = [Vec3::Y, Vec3::NEG_X, Vec3::Z];
        let mut aligned = AABoxCollisionTestClass::new(
            AABoxClass::from_center_extent(center, extent),
            movement,
            1,
        );
        let mut oriented = OBBoxCollisionTestClass::new(
            OBBoxClass::new(center, extent, basis),
            movement,
            1,
        );
        assert!(model.cast_aabox(&mut aligned));
        assert!(model.cast_obbox(&mut oriented));
        assert_eq!(aligned.result.unwrap().contact_points, [Vec3::Z * 0.25]);
        assert_eq!(oriented.result.unwrap().contact_points, [Vec3::Z * 0.25]);

        let world_vertices: Vec<_> = model.vertices.iter().map(w3d_to_vec3).collect();
        for (center, intersects) in [(Vec3::ZERO, true), (Vec3::Z * 0.25, false)] {
            let aligned = AABoxClass::from_center_extent(center, extent);
            let oriented = OBBoxClass::new(center, extent, basis);
            assert_eq!(
                model.intersect_aabox(&AABoxIntersectionTestClass::new(aligned, 1)),
                intersects
            );
            assert_eq!(
                model.intersect_obbox(&OBBoxIntersectionTestClass::new(oriented, 1)),
                intersects
            );
            let expected: &[u32] = if intersects { &[0] } else { &[] };
            let mut indices = vec![99];
            model.generate_rigid_apt(&oriented, &mut indices);
            assert_eq!(indices, expected);
            model.generate_skin_apt(&oriented, &mut indices, &world_vertices);
            assert_eq!(indices, expected);
        }
    }

    #[test]
    fn mesh_ray_preserves_nearer_and_equal_incoming_results() {
        let mesh = triangle_mesh();
        for through_trait in [false, true] {
            for fraction in [0.25, 0.5] {
                let mut test = ray(Vec3::Z, -Vec3::Z);
                test.result.fraction = fraction;
                test.result.normal = Vec3::X;
                test.result.surface_type = 91;
                test.result.contact_point = Vec3::splat(7.0);
                test.result.compute_contact_point = true;
                test.collided_render_obj = Some(123);
                assert!(!cast(&mesh, &mut test, through_trait));
                assert_eq!(test.result.fraction, fraction);
                assert_eq!(test.result.normal, Vec3::X);
                assert_eq!(test.result.surface_type, 91);
                assert_eq!(test.result.contact_point, Vec3::splat(7.0));
                assert!(test.result.compute_contact_point);
                assert!(!test.result.start_bad);
                assert_eq!(test.collided_render_obj, Some(123));
            }
        }
    }

    #[test]
    fn mesh_ray_uses_exact_segment_and_parallel_boundaries() {
        let mesh = triangle_mesh();
        for through_trait in [false, true] {
            for (start, end, limit, expected) in [
                (Vec3::ZERO, -Vec3::Z, 1.0, Some(0.0)),
                (Vec3::Z, Vec3::ZERO, 1.0, None),
                (Vec3::Z, Vec3::ZERO, 2.0, Some(1.0)),
                (Vec3::Z, Vec3::new(0.0, 0.0, 0.000001), 2.0, None),
                (-Vec3::Z * 0.000001, -Vec3::Z, 1.0, None),
                (Vec3::ZERO, Vec3::ZERO, 1.0, None),
                (Vec3::ZERO, Vec3::X, 1.0, None),
                (
                    Vec3::new(-0.25, 0.0, 0.0000001),
                    Vec3::new(0.25, 0.0, -0.0000001),
                    1.0,
                    Some(0.5),
                ),
                (Vec3::Z * 0.0000001, -Vec3::Z * 0.0000001, 1.0, Some(0.5)),
            ] {
                let mut test = ray(start, end);
                test.result.fraction = limit;
                test.result.compute_contact_point = true;
                assert_eq!(cast(&mesh, &mut test, through_trait), expected.is_some());
                assert_eq!(test.result.fraction, expected.unwrap_or(limit));
                assert!(!test.result.start_bad);
                if expected.is_some() {
                    assert_eq!(test.result.contact_point, Vec3::ZERO);
                    assert_eq!(test.result.normal, -Vec3::Z * 2.0);
                    assert_eq!(test.result.surface_type, 37);
                }
            }
        }
    }

    #[test]
    fn mesh_ray_preserves_contact_flag_and_supplied_normal_in_world_space() {
        let mut mesh = triangle_mesh();
        mesh.transform = Mat4::from_translation(Vec3::new(3.0, 4.0, 5.0))
            * Mat4::from_rotation_x(std::f32::consts::FRAC_PI_2);
        for through_trait in [false, true] {
            for compute_contact_point in [false, true] {
                let mut test = ray(
                    mesh.transform.transform_point3(Vec3::Z),
                    mesh.transform.transform_point3(-Vec3::Z),
                );
                let sentinel = Vec3::new(11.0, 12.0, 13.0);
                test.result.contact_point = sentinel;
                test.result.compute_contact_point = compute_contact_point;
                assert!(cast(&mesh, &mut test, through_trait));
                assert_eq!(test.result.compute_contact_point, compute_contact_point);
                assert!(!test.result.start_bad);
                assert!((test.result.fraction - 0.5).abs() < 0.000001);
                assert_eq!(test.result.surface_type, 37);
                assert_eq!(
                    test.result.normal,
                    mesh.transform.transform_vector3(-Vec3::Z * 2.0),
                );
                if compute_contact_point {
                    assert!((test.result.contact_point - mesh.transform.w_axis.truncate()).length() < 0.000001);
                } else {
                    assert_eq!(test.result.contact_point, sentinel);
                }
                assert_eq!(test.collided_render_obj, Some(&mesh as *const MeshClass as usize));
            }
        }
    }

    #[test]
    fn mesh_ray_updates_surface_only_for_the_closest_accepted_triangle() {
        let mut mesh = triangle_mesh();
        let model = Arc::get_mut(mesh.model.as_mut().unwrap()).unwrap();
        for (z, attributes) in [(0.5, 52), (0.5, 99), (-0.5, 73)] {
            let first = model.vertices.len() as u32;
            model.vertices.extend([
                W3dVectorStruct { x: -1.0, y: -1.0, z },
                W3dVectorStruct { x: 1.0, y: -1.0, z },
                W3dVectorStruct { x: 0.0, y: 1.0, z },
            ]);
            model.triangles.push(W3dTriangleStruct {
                vindex: [first, first + 1, first + 2],
                attributes,
                normal: W3dVectorStruct { x: 0.0, y: 0.0, z: -2.0 },
                distance: 2.0 * z,
            });
        }
        for through_trait in [false, true] {
            let mut test = ray(Vec3::Z, -Vec3::Z);
            assert!(cast(&mesh, &mut test, through_trait));
            assert_eq!(test.result.fraction, 0.25);
            assert_eq!(test.result.surface_type, 52);
        }
    }

    #[test]
    fn mesh_ray_public_callers_reject_start_bad_without_mutation() {
        let mesh = triangle_mesh();
        for through_trait in [false, true] {
            let mut test = ray(Vec3::Z, -Vec3::Z);
            test.result.start_bad = true;
            test.result.contact_point = Vec3::X;
            test.result.surface_type = 91;
            assert!(!cast(&mesh, &mut test, through_trait));
            assert!(test.result.start_bad);
            assert_eq!(test.result.fraction, 1.0);
            assert_eq!(test.result.contact_point, Vec3::X);
            assert_eq!(test.result.surface_type, 91);
            assert_eq!(test.collided_render_obj, None);
        }
    }

    #[test]
    fn mesh_ray_public_callers_share_source_admission_rules() {
        for through_trait in [false, true] {
            let mut mesh = triangle_mesh();
            let mut test = ray(Vec3::Z, -Vec3::Z);
            test.collision_type = 2;
            assert!(!cast(&mesh, &mut test, through_trait));
            test.collision_type = 1;
            mesh.is_hidden = true;
            assert!(!cast(&mesh, &mut test, through_trait));
            test.check_hidden = true;
            assert!(cast(&mesh, &mut test, through_trait));
            test.result = RayCollisionResult::default();
            mesh.is_animation_hidden = true;
            assert!(!cast(&mesh, &mut test, through_trait));
            mesh.is_hidden = false;
            mesh.is_animation_hidden = false;
            mesh.set_presentation_opacity(0.5);
            test.check_translucent = true;
            assert!(!cast(&mesh, &mut test, through_trait));
            test.check_translucent = false;
            assert!(cast(&mesh, &mut test, through_trait));
        }
    }
}
