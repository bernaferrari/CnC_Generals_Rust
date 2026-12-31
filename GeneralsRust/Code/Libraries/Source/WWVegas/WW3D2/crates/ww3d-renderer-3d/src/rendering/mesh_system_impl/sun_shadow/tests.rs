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
        caster.geometry.triangles().iter().any(|face| {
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
