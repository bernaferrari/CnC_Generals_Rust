use super::super::MeshMaterialBatch;
use super::*;
use crate::material_system::MaterialPassClass;
use crate::rendering::camera_system::CameraClass;
use crate::rendering::frame_graph::FrameGraphPreparedQueues;
use crate::rendering::lighting_system::{LightClass, LightEnvironmentClass};

fn triangle() -> MeshModelClass {
    let mut model = MeshModelClass::new("roof");
    model.vertices = [Vec3::ZERO, Vec3::X, Vec3::Z]
        .map(|p| W3dVectorStruct {
            x: p.x,
            y: p.y,
            z: p.z,
        })
        .to_vec();
    model.triangles.push(W3dTriangleStruct {
        vindex: [0, 2, 1],
        attributes: 0,
        normal: W3dVectorStruct {
            x: 0.,
            y: 1.,
            z: 0.,
        },
        distance: 0.,
    });
    model.material_batches.push(MeshMaterialBatch {
        source_pass_index: 3,
        material_pass: MaterialPassClass::new(),
        face_indices: vec![0],
    });
    model
}

// Deliberately consumes only the public scene inputs. A tiny two-sided
// ray/triangle query catches a missing transform, reversed sun or stale caster.
fn occluded(scene: SunShadowScene<'_>, origin: Vec3) -> bool {
    let ray = -scene.direction;
    scene.casters().any(|caster| {
        caster.geometry.opaque_triangles().any(|face| {
            let [a, b, c] = face.vindex.map(|i| {
                let v = &caster.geometry.vertices()[i as usize];
                caster
                    .world_from_local
                    .transform_point3(Vec3::new(v.x, v.y, v.z))
            });
            let normal = (b - a).cross(c - a);
            let denom = normal.dot(ray);
            if denom.abs() < 1e-6 {
                return false;
            }
            let t = normal.dot(a - origin) / denom;
            let p = origin + ray * t;
            t > 0.
                && [(a, b), (b, c), (c, a)]
                    .iter()
                    .all(|&(u, v)| normal.dot((v - u).cross(p - u)) >= 0.)
        })
    })
}

#[test]
fn shadow_only_instances_move_without_rebuilding_geometry() {
    let mut info = RenderInfoClass::new(Arc::new(CameraClass::new()));
    let mut lights = LightEnvironmentClass::new();
    let mut disabled = LightClass::directional(Vec3::X, Vec3::ONE, 1.);
    disabled.enabled = false;
    lights.lights.push(disabled);
    lights
        .lights
        .push(LightClass::directional(-Vec3::Y, Vec3::ONE, 1.));
    info.lighting = Some(lights);
    let mut queues = FrameGraphPreparedQueues::default();
    let mut roof = MeshClass::new();
    roof.model = Some(Arc::new(triangle()));
    roof.transform = Mat4::from_translation(Vec3::Y);
    let fog = FrozenFowVisibility::new(0.65, 1., 1.);
    roof.set_frozen_fow_visibility(fog);
    roof.set_projected_shroud_eligible(true);
    queues.shadow_casters.push(Arc::new(roof));
    let scene = queues.sun_shadows(&info);
    let caster = scene.casters().next().unwrap();
    assert_eq!(caster.visibility, fog);
    assert!(caster.projected_shroud);
    let MeshMaterials::FaceBatches(batches) = caster.geometry.materials() else {
        panic!("per-face materials lost");
    };
    assert_eq!(batches[0].source_pass_index, 3);
    assert_eq!(batches[0].face_indices, [0]);
    let key = caster.geometry.key();
    let point = Vec3::new(0.25, 0., 0.25);
    assert!(occluded(scene, point));
    assert!(!occluded(scene, point + Vec3::Y * 2.));
    let mesh = Arc::get_mut(&mut queues.shadow_casters[0]).unwrap();
    mesh.transform = Mat4::from_translation(Vec3::Y + Vec3::X);
    let scene = queues.sun_shadows(&info);
    assert!(!occluded(scene, point));
    assert!(occluded(scene, point + Vec3::X));
    assert!(scene.casters().next().unwrap().geometry.key() == key);
    let mesh = Arc::get_mut(&mut queues.shadow_casters[0]).unwrap();
    mesh.is_hidden = true;
    assert!(!occluded(queues.sun_shadows(&info), point + Vec3::X));
    queues.shadow_casters.clear();
    assert!(!key.is_live());
    assert!(ShadowGeometry(&Arc::new(triangle())).key() != key);
}

#[test]
fn never_trace_excluded_or_unposed_candidates() {
    let mut meshes = Vec::new();
    for i in 0..6 {
        let mut mesh = MeshClass::new();
        let mut model = triangle();
        match i {
            4 => mesh.is_disabled_by_debugger = true,
            0 => mesh.is_animation_hidden = true,
            1 => mesh.is_decal_instance = true,
            2 => mesh.presentation_opacity = 0.,
            3 => model
                .vertex_influences
                .push(super::super::W3dVertInfStruct {
                    bone_idx: 0,
                    pad: [0; 6],
                }),
            _ => {
                meshes.push(Arc::new(mesh));
                continue;
            }
        }
        mesh.model = Some(Arc::new(model));
        meshes.push(Arc::new(mesh));
    }
    assert_eq!(SunShadowScene::new(&meshes, -Vec3::Y).casters().count(), 0);
}

#[test]
fn whole_mesh_materials_survive_without_a_batch_table() {
    let mut model = triangle();
    model
        .material_passes
        .push(model.material_batches.pop().unwrap().material_pass);
    let model = Arc::new(model);
    let MeshMaterials::WholeMesh(passes) = ShadowGeometry(&model).materials() else {
        panic!("unbatched pass lost");
    };
    assert_eq!(passes.len(), 1);
    assert!(std::ptr::eq(&passes[0], &model.material_passes[0]));
}

#[test]
fn mixed_hull_keeps_only_solid_faces_in_original_order() {
    use crate::rendering::shader_system::{AlphaTestType, shader::ShaderClass};

    let mut model = triangle();
    let base = model.triangles[0];
    for x in 1..=4 {
        let start = model.vertices.len() as u32;
        model.vertices.extend_from_within(0..3);
        for vertex in &mut model.vertices[start as usize..] {
            vertex.x += x as f32;
        }
        model.triangles.push(W3dTriangleStruct {
            vindex: base.vindex.map(|index| index + start),
            ..base
        });
    }
    // Face 4 has no batch. The whole-mesh fallback must not cover it.
    model.material_passes.push(MaterialPassClass::new());
    model.material_batches[0].face_indices = vec![3, 0, 3, u32::MAX];
    let mut glass = MaterialPassClass::new();
    glass.shader = ShaderClass::get_alpha_shader();
    let mut cutout = MaterialPassClass::new();
    cutout.shader.set_alpha_test(AlphaTestType::Enable);
    for (pass, ids) in [
        (glass, vec![0, 1]),
        (cutout, vec![2]),
        (MaterialPassClass::new(), vec![0]),
    ] {
        model.material_batches.push(MeshMaterialBatch {
            source_pass_index: model.material_batches.len(),
            material_pass: pass,
            face_indices: ids,
        });
    }

    let mut mesh = MeshClass::new();
    mesh.model = Some(Arc::new(model));
    assert!(mesh.has_opaque_shadow_geometry());
    let meshes = [Arc::new(mesh)];
    let scene = SunShadowScene::new(&meshes, -Vec3::Y);
    let geometry = scene.casters().next().unwrap().geometry;
    assert_eq!(geometry.triangles().len(), 5);
    let mut solid = geometry.opaque_triangles();
    for index in [0, 3] {
        assert!(std::ptr::eq(
            solid.next().unwrap(),
            &geometry.triangles()[index]
        ));
    }
    assert!(solid.next().is_none());
    for x in 0..5 {
        let origin = Vec3::new(x as f32 + 0.25, -1., 0.25);
        assert_eq!(occluded(scene, origin), matches!(x, 0 | 3));
    }
}

#[test]
fn unbatched_defaults_and_invalid_vertices_respect_source_faces() {
    use crate::material_system::VertexMaterialClass;

    let mut model = triangle();
    model.material_batches.clear();
    let valid = model.triangles[0];
    model.triangles.insert(
        0,
        W3dTriangleStruct {
            vindex: [0, 2, 3],
            ..valid
        },
    );
    let mut model = Arc::new(model);
    let geometry = ShadowGeometry(&model);
    let mut solid = geometry.opaque_triangles();
    assert!(std::ptr::eq(
        solid.next().unwrap(),
        &geometry.triangles()[1]
    ));
    assert!(solid.next().is_none());
    drop(solid);

    let mut material = VertexMaterialClass::new("glass");
    material.opacity = 0.4;
    let mut pass = MaterialPassClass::new();
    pass.vertex_material = Some(Arc::new(material));
    Arc::get_mut(&mut model).unwrap().material_passes.push(pass);
    assert!(!model.has_opaque_shadow_geometry());
    assert_eq!(ShadowGeometry(&model).opaque_triangles().count(), 0);
    Arc::get_mut(&mut model)
        .unwrap()
        .material_passes
        .extend([MaterialPassClass::new(), MaterialPassClass::new()]);
    assert!(model.has_opaque_shadow_geometry());
    assert_eq!(ShadowGeometry(&model).opaque_triangles().count(), 1);
}

#[test]
fn ray_cache_shares_local_builds_but_refreshes_every_instance() {
    use crate::sun_occlusion::OpaqueCasterCache;
    let mut cache = OpaqueCasterCache::default();
    let model = Arc::new(triangle());
    let mut first = MeshClass::new();
    first.model = Some(model.clone());
    first.shadow_length_scale = 1.;
    first.transform = Mat4::from_cols_array(&[
        0., 2., 0., 0., -3., 0., 0., 0., 0., 0., 4., 0., 5., 6., 7., 1.,
    ]);
    let mut second = MeshClass::new();
    second.model = Some(model);
    second.shadow_length_scale = 0.;
    let mut queue = vec![Arc::new(first), Arc::new(second)];
    let scene = SunShadowScene::new(&queue, Vec3::X);
    let life = Arc::new(());
    let probe = Arc::downgrade(&life);
    let mut builds = 0;
    let instances = cache
        .prepare(scene, |data| {
            builds += 1;
            assert_eq!(data.triangles, [[0, 2, 1]]);
            assert_eq!(data.positions[2], [0., 0., 1.]);
            Some(life.clone())
        })
        .unwrap();
    assert_eq!(builds, 1);
    assert_eq!(instances.len(), 2);
    assert!(std::ptr::eq(instances[0].resource, instances[1].resource));
    assert_eq!(
        instances[0].transform_rows(),
        [0., -3., 0., 5., 2., 0., 0., 6., 0., 0., 4., 7.]
    );
    assert_eq!(instances[0].toward_sun, (Vec3::Y - Vec3::X).normalize());
    assert_eq!(instances[1].toward_sun, -Vec3::X);
    queue.pop();
    Arc::get_mut(&mut queue[0]).unwrap().transform = Mat4::from_translation(Vec3::X);
    let moved = cache
        .prepare(SunShadowScene::new(&queue, Vec3::X), |_| {
            panic!("duplicate build")
        })
        .unwrap();
    assert_eq!(moved.len(), 1);
    assert_eq!(moved[0].transform_rows()[3], 1.);
    drop(life);
    assert!(probe.upgrade().is_some());
    queue.clear();
    assert!(
        cache
            .prepare(SunShadowScene::new(&queue, Vec3::X), |_| unreachable!())
            .unwrap()
            .is_empty()
    );
    assert!(
        probe.upgrade().is_none(),
        "dead model retained ray resources"
    );
}

#[test]
fn ray_cache_declines_incomplete_draws_and_retries_failed_builds() {
    use crate::sun_occlusion::OpaqueCasterCache;
    let mut cache = OpaqueCasterCache::default();
    let mut queue: Vec<_> = (0..2)
        .map(|_| {
            let mut mesh = MeshClass::new();
            mesh.model = Some(Arc::new(triangle()));
            Arc::new(mesh)
        })
        .collect();
    let scene = SunShadowScene::new(&queue, Vec3::X);
    let mut attempts = 0;
    assert!(
        cache
            .prepare(scene, |_| {
                attempts += 1;
                (attempts == 1).then_some(1)
            })
            .is_none()
    );
    let complete = cache.prepare(scene, |_| Some(2)).unwrap();
    assert_eq!(
        complete.iter().map(|i| *i.resource).collect::<Vec<_>>(),
        [1, 2]
    );
    Arc::get_mut(&mut queue[1]).unwrap().transform = Mat4::from_scale(Vec3::ZERO);
    assert!(
        cache
            .prepare(SunShadowScene::new(&queue, Vec3::X), |_| unreachable!())
            .is_none()
    );
}
