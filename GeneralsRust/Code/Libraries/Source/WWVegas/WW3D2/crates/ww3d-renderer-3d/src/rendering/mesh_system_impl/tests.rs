use super::render_manager::material_batch_index_data;
use super::*;
use crate::rendering::camera_system::CameraClass;
use std::sync::Arc;
use ww3d_assets::prototypes::{HierarchyPrototype, MeshPrototype};
use ww3d_core::w3d_format::{W3dVectorStruct, W3dVertInfStruct};

fn source_mesh_prototype(name: &str) -> MeshPrototype {
    let mut prototype = MeshPrototype::new(name.to_string());
    prototype.vertices = vec![
        W3dVectorStruct {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
        W3dVectorStruct {
            x: 1.0,
            y: 0.0,
            z: 0.0,
        },
        W3dVectorStruct {
            x: 0.0,
            y: 1.0,
            z: 0.0,
        },
    ];
    prototype
}

#[test]
fn mesh_decal_generator_borrows_geometry_through_cleanup() {
    let mut model = MeshModelClass::new("decal triangle");
    model.vertices = vec![
        W3dVectorStruct { x: -0.5, y: -0.5, z: 0.0 },
        W3dVectorStruct { x: 0.0, y: 0.5, z: 0.0 },
        W3dVectorStruct { x: 0.5, y: -0.5, z: 0.0 },
    ];
    model.triangles = vec![W3dTriangleStruct {
        vindex: [0, 1, 2],
        attributes: 0,
        normal: W3dVectorStruct { x: 0.0, y: 0.0, z: -1.0 },
        distance: 0.0,
    }];
    let mut mesh = MeshClass::new();
    mesh.model = Some(Arc::new(model));

    {
        let mut generator = DecalGeneratorClass::new(MaterialPassClass::new(), Vec3::splat(2.0), 1.0);
        let id = generator.get_decal_id();
        let object: &mut dyn RenderObjClass = &mut mesh;
        object.create_decal(&mut generator);
        generator.for_each_mesh(|mesh| {
            assert_eq!(mesh.decal_records.len(), 1);
            assert_eq!(mesh.decal_records[0].indices, [0, 1, 2]);
            assert_eq!(mesh.decal_records[0].vertices.len(), 3);
            assert_eq!(mesh.decal_meshes.len(), 1);
            mesh.delete_decal(id);
            assert!(mesh.decal_records.is_empty());
            assert!(mesh.decal_meshes.is_empty());
        });
    }

    {
        let mut generator = DecalGeneratorClass::new(MaterialPassClass::new(), Vec3::splat(2.0), 1.0);
        mesh.create_decal(&mut generator);
        generator.for_each_mesh(|mesh| assert_eq!(mesh.decal_records.len(), 1));
        let moved_generator = generator;
        drop(moved_generator);
    }
    assert!(mesh.decal_records.is_empty());
    assert!(mesh.decal_meshes.is_empty());
    // The mesh can be moved and dropped safely after cleanup.
    drop(mesh);
}

fn hierarchy_that_must_not_supply_skin_links() -> HierarchyPrototype {
    let mut hierarchy = HierarchyPrototype::new("unrelated_hierarchy".to_string());
    hierarchy.bind_transforms = vec![Mat4::IDENTITY];
    hierarchy
}

#[test]
fn compute_pass_index_ranges_uses_vertex_count_for_non_indexed_meshes() {
    let mut model = MeshModelClass::new("no_indices");
    model.vertex_count = 24;

    let ranges = compute_pass_index_ranges(&model, &[]);
    assert_eq!(ranges, vec![(0, 24)]);
}

#[test]
fn material_batches_draw_each_authored_triangle_with_its_own_material() {
    let mut model = MeshModelClass::new("per_face_materials");
    model.triangles = [[0, 1, 2], [3, 4, 5], [6, 7, 8]]
        .into_iter()
        .map(|vindex| W3dTriangleStruct {
            vindex,
            attributes: 0,
            normal: W3dVectorStruct {
                x: 0.0,
                y: 1.0,
                z: 0.0,
            },
            distance: 0.0,
        })
        .collect();
    model.material_passes.push(MaterialPassClass::new());
    model.material_batches = vec![
        MeshMaterialBatch {
            source_pass_index: 0,
            material_pass: MaterialPassClass::new(),
            face_indices: vec![0, 2],
        },
        MeshMaterialBatch {
            source_pass_index: 0,
            material_pass: MaterialPassClass::new(),
            face_indices: vec![1],
        },
    ];

    let (indices, ranges, passes) = material_batch_index_data(&model).unwrap();
    assert_eq!(indices, vec![0, 1, 2, 6, 7, 8, 3, 4, 5]);
    assert_eq!(ranges, vec![(0, 6), (6, 3)]);
    assert_eq!(
        passes
            .iter()
            .map(MaterialPassClass::get_pass_index)
            .collect::<Vec<_>>(),
        vec![0, 1]
    );
    assert_eq!(
        model.get_pass_count(),
        1,
        "GPU batches do not create authored passes"
    );
}

#[test]
fn mesh_polygon_count_includes_every_material_pass() {
    let mut model = MeshModelClass::new("two_passes");
    model.triangles = vec![
        W3dTriangleStruct {
            vindex: [0, 1, 2],
            attributes: 0,
            normal: W3dVectorStruct {
                x: 0.0,
                y: 1.0,
                z: 0.0,
            },
            distance: 0.0,
        };
        2
    ];
    model.material_passes = vec![MaterialPassClass::new(), MaterialPassClass::new()];

    let mut mesh = MeshClass::new();
    mesh.model = Some(Arc::new(model));

    assert_eq!(mesh.get_num_polys(), 4);
    assert_eq!(RenderObjClass::get_num_polys(&mesh), 4);
}

#[test]
fn compute_pass_index_ranges_groups_polygon_renderers_by_material_pass() {
    let mut model = MeshModelClass::new("per_pass");

    let mut pass0 = MaterialPassClass::new();
    pass0.set_pass_index(0);
    let mut pass1 = MaterialPassClass::new();
    pass1.set_pass_index(1);
    model.material_passes = vec![pass0.clone(), pass1.clone()];

    let mut renderer_a = DX8PolygonRendererClass::new();
    renderer_a.index_count = 6;
    renderer_a.material_pass = Some(Arc::new(pass1.clone()));

    let mut renderer_b = DX8PolygonRendererClass::new();
    renderer_b.index_count = 3;
    renderer_b.material_pass = Some(Arc::new(pass1));

    let mut renderer_c = DX8PolygonRendererClass::new();
    renderer_c.index_count = 9;
    renderer_c.material_pass = Some(Arc::new(pass0));

    model.polygon_renderer_list = vec![
        Arc::new(renderer_a),
        Arc::new(renderer_b),
        Arc::new(renderer_c),
    ];

    let index_data = vec![0_u32; 18];
    let ranges = compute_pass_index_ranges(&model, &index_data);

    assert_eq!(ranges[1], (0, 9));
    assert_eq!(ranges[0], (9, 9));
}

#[test]
fn animation_hidden_state_affects_visibility_checks() {
    let mut mesh = MeshClass::new();
    assert!(!mesh.is_animation_hidden());
    assert!(mesh.is_not_hidden_at_all());

    mesh.set_animation_hidden(true);
    assert!(mesh.is_animation_hidden());
    assert!(!mesh.is_not_hidden_at_all());
}

#[test]
fn frozen_fow_visibility_is_clear_by_default_and_survives_mesh_clone() {
    let mut mesh = MeshClass::new();
    assert_eq!(mesh.frozen_fow_visibility(), FrozenFowVisibility::CLEAR);

    let frozen = FrozenFowVisibility::new(0.23, 0.61, 0.47);
    mesh.set_frozen_fow_visibility(frozen);

    assert_eq!(
        mesh.frozen_fow_visibility().model_uniform_values(),
        (0.23, 0.61, 0.47)
    );
    assert_eq!(mesh.clone_mesh().frozen_fow_visibility(), frozen);
}

#[test]
fn frozen_fow_visibility_propagates_to_existing_and_rebuilt_decal_meshes() {
    let mut parent = MeshClass::new();
    parent.decal_meshes.push(Arc::new(MeshClass::new()));
    let frozen = FrozenFowVisibility::new(0.23, 0.61, 0.47);

    parent.set_frozen_fow_visibility(frozen);
    assert_eq!(parent.decal_meshes[0].frozen_fow_visibility(), frozen);

    // Rebuilding uses the parent snapshot when it creates a new child.
    let mesh_source = include_str!("mesh.rs");
    assert!(mesh_source.contains("decal_mesh.frozen_fow_visibility = self.frozen_fow_visibility;"));
}

#[test]
fn projected_shroud_eligibility_is_exact_instance_state_not_scalar_fow() {
    let mut mesh = MeshClass::new();
    mesh.set_frozen_fow_visibility(FrozenFowVisibility::new(0.3, 1.0, 1.0));
    assert!(
        !mesh.projected_shroud_eligible(),
        "fog alpha alone cannot invent the C++ scene decision"
    );

    mesh.set_projected_shroud_eligible(true);
    assert!(mesh.projected_shroud_eligible());
    assert!(mesh.clone_mesh().projected_shroud_eligible());

    mesh.set_frozen_fow_visibility(FrozenFowVisibility::CLEAR);
    assert!(
        mesh.projected_shroud_eligible(),
        "exact PartialClear eligibility must survive a clear scalar value"
    );
}

#[test]
fn projected_shroud_draw_is_after_authored_passes_for_rigid_and_skinned_meshes() {
    let source = include_str!("render_manager.rs");
    let authored = source
        .find("for extra_pass in &render_info.additional_material_passes")
        .expect("authored additional passes must exist");
    let projected = source
        .find("self.draw_projected_shroud_pass(")
        .expect("eligible meshes must invoke the projected pass");
    assert!(
        authored < projected,
        "shroud pass must follow authored passes"
    );
    assert!(source.contains("VertexFormat::ProjectedShroudBasic"));
    assert!(source.contains("VertexFormat::ProjectedShroudSkinned"));
    assert!(source.contains("ProjectedShroudMaterialPassContract::CXX"));
    assert!(source.contains("create_projected_shroud_bind_group"));

    let fragment = include_str!("../shader_system/projected_shroud_fragment.wgsl");
    assert!(fragment.contains("world_position.xz"));
    assert!(fragment.contains("textureSample(shroud_texture"));
    assert!(fragment.contains("model.material_diffuse"));
    let skinned = include_str!("../shader_system/projected_shroud_skinned.wgsl");
    // The skinned shroud shader declares `bones` as a bare
    // `array<mat4x4<f32>>` storage (indexed `bones[bone_index]`), not a
    // wrapper struct — assert that actual contract.
    assert!(skinned.contains("array<mat4x4<f32>>"));
    assert!(skinned.contains("bones[bone_index]"));
}

#[test]
fn presentation_opacity_is_instance_alpha_without_changing_fow() {
    let mut mesh = MeshClass::new();
    assert!(!mesh.is_alpha());
    assert_eq!(mesh.frozen_fow_visibility(), FrozenFowVisibility::CLEAR);

    mesh.set_presentation_opacity(0.5);
    assert!(mesh.is_alpha());
    assert_eq!(mesh.sort_level, SORT_LEVEL_BIN1);
    assert_eq!(mesh.frozen_fow_visibility(), FrozenFowVisibility::CLEAR);

    let cloned = mesh.clone_mesh();
    assert!((cloned.presentation_opacity() - 0.5).abs() < f32::EPSILON);
    assert_eq!(cloned.frozen_fow_visibility(), FrozenFowVisibility::CLEAR);

    mesh.set_presentation_opacity(f32::NAN);
    assert!((mesh.presentation_opacity() - 1.0).abs() < f32::EPSILON);
}

#[test]
fn frozen_fow_opaque_fogged_output_has_rgb_darkening_even_with_replace_blending() {
    let fogged = FrozenFowVisibility::new(0.3, 1.0, 1.0);
    assert!(fogged.is_explored > 0.5 && fogged.visibility_alpha < 0.5);

    let opaque_shader = include_str!("../shader_system/opaque.wgsl");
    assert!(opaque_shader.contains("if is_explored > 0.5 && visibility_alpha < 0.5"));
    assert!(opaque_shader.contains("result.rgb * 0.5"));

    let pipeline_manager = include_str!("../wgpu_renderer/wgpu_pipeline_manager.rs");
    assert!(pipeline_manager.contains("wgpu::BlendState::REPLACE"));

    // The current scalar approximation leaves `visibility_falloff` as a
    // transported uniform. Do not invent a curve while C++ still uses a
    // projected terrain shroud texture instead.
    for shader in [
        opaque_shader,
        include_str!("../shader_system/alpha.wgsl"),
        include_str!("../shader_system/additive.wgsl"),
        include_str!("../shader_system/skinned.wgsl"),
        include_str!("../shader_system/decal.wgsl"),
    ] {
        assert!(!shader.contains("model.visibility_falloff"));
    }
}

#[test]
fn cutout_only_mesh_does_not_extrude_a_solid_shadow_volume() {
    use crate::rendering::shader_system::AlphaTestType;
    let mut model = MeshModelClass::new("foliage");
    model.triangles.push(W3dTriangleStruct {
        vindex: [0, 1, 2],
        attributes: 0,
        normal: W3dVectorStruct { x: 0.0, y: 0.0, z: 1.0 },
        distance: 0.0,
    });
    let mut pass = MaterialPassClass::new();
    pass.shader.set_alpha_test(AlphaTestType::Enable);
    model.material_passes.push(pass);
    let mut mesh = MeshClass::new();
    mesh.model = Some(Arc::new(model));
    assert!(!mesh.has_opaque_shadow_geometry());

    let model = Arc::get_mut(mesh.model.as_mut().unwrap()).unwrap();
    model.material_passes.push(MaterialPassClass::new());
    assert!(mesh.has_opaque_shadow_geometry());
}
