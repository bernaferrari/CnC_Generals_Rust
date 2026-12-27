use super::super::prelude::{Mat4, Vec3, W3dVertInfStruct};
use super::super::{
    W3DMesh, W3DModel, W3dHierarchy, W3dHlod, W3dHlodLod, W3dHlodSubObject, W3dPivot,
};
#[test]
fn texture_dependencies_include_mesh_local_tables_without_changing_ids() {
    let mut model = W3DModel::new("Factory".into());
    let mut mesh = W3DMesh::new("Wall".into());
    mesh.texture_library.push("roof.dds".into());
    mesh.material.texture_name = Some("wall.dds".into());
    mesh.per_pass_stage_texture_names.push(vec![vec!["detail.dds".into()]]);
    model.meshes.push(mesh);
    assert_eq!(model.texture_dependencies().collect::<Vec<_>>(), ["roof.dds", "wall.dds", "detail.dds"]);
    assert!(model.texture_names.is_empty());
}

fn test_pivot(name: &str, parent_idx: u32, translation: [f32; 3]) -> W3dPivot {
    W3dPivot {
        name: name.to_string(),
        parent_idx,
        translation,
        euler_angles: [0.0; 3],
        rotation: [0.0, 0.0, 0.0, 1.0],
    }
}

fn named_hlod_model(hierarchy: W3dHierarchy, bone_index: u32) -> W3DModel {
    let hierarchy_name = hierarchy.name.clone();
    let mut model = W3DModel::new("named_hlod".to_string());
    model.retain_source_hierarchy(hierarchy);
    model.hlods.push(W3dHlod {
        version: 0x0001_0000,
        name: "HLODROOT".to_string(),
        hierarchy_name,
        lods: vec![W3dHlodLod {
            max_screen_size: f32::MAX,
            subobjects: vec![W3dHlodSubObject {
                name: "HLODROOT.RIGID".to_string(),
                bone_index,
            }],
        }],
        aggregates: None,
        proxies: None,
        has_unrendered_aggregates: false,
        has_invalid_trailing_records: false,
    });
    let mut mesh = W3DMesh::new("RIGID".to_string());
    mesh.container_name = "HLODROOT".to_string();
    mesh.transform = Mat4::from_translation(Vec3::new(7.0, 8.0, 9.0));
    model.meshes.push(mesh);
    model
}

#[test]
fn failed_hlod_bind_skips_instead_of_identity_draw() {
    // C++ `HLodClass::Update_Sub_Object_Transforms` (`hlod.cpp:3236-3245`)
    // only walks created LOD children. A failed bone bind is not
    // `Set_Transform(IDENTITY)`.
    let hierarchy = W3dHierarchy {
        name: "RIG_HIER".to_string(),
        pivots: vec![
            test_pivot("ROOT", u32::MAX, [0.0; 3]),
            test_pivot("BONE", 0, [10.0, 20.0, 30.0]),
        ],
        pivot_fixups: Vec::new(),
    };
    let mut model = named_hlod_model(hierarchy, 1);
    model.meshes[0].container_name = "OTHER".to_string();
    assert!(
        model
            .mesh_local_transform_and_visibility_for_binding(0, None, 0.0)
            .is_none(),
        "an unresolved HLOD child must skip, not draw at mesh.transform/identity"
    );

    let mut missing_tree = named_hlod_model(
        W3dHierarchy {
            name: "OTHER_TREE".to_string(),
            pivots: vec![
                test_pivot("ROOT", u32::MAX, [0.0; 3]),
                test_pivot("BONE", 0, [99.0, 88.0, 77.0]),
            ],
            pivot_fixups: Vec::new(),
        },
        1,
    );
    missing_tree.hlods[0].hierarchy_name = "MISSING_TREE".to_string();
    assert!(
        missing_tree
            .mesh_local_transform_and_visibility_for_binding(0, None, 0.0)
            .is_none(),
        "a missing named HTree must not identity-draw HLOD children"
    );
}

#[test]
fn rigid_hlod_uses_named_htree_not_last_parsed_unrelated_tree() {
    // C++ `Animatable3DObjClass` clones `Get_HTree(hierarchy_name)`.
    let named = W3dHierarchy {
        name: "RIG_HIER".to_string(),
        pivots: vec![
            test_pivot("ROOT", u32::MAX, [0.0; 3]),
            test_pivot("BONE", 0, [10.0, 20.0, 30.0]),
        ],
        pivot_fixups: Vec::new(),
    };
    let mut model = named_hlod_model(named, 1);
    model.hierarchy = Some(W3dHierarchy {
        name: "UNRELATED".to_string(),
        pivots: vec![
            test_pivot("ROOT", u32::MAX, [0.0; 3]),
            test_pivot("BONE", 0, [99.0, 88.0, 77.0]),
        ],
        pivot_fixups: Vec::new(),
    });

    let (transform, visible) = model
        .mesh_local_transform_and_visibility_for_binding(0, None, 0.0)
        .expect("named HTree must resolve the authored child");
    assert!(visible);
    let pos = transform.w_axis.truncate();
    assert!(
        (pos - Vec3::new(10.0, 30.0, 20.0)).length() < 0.0001,
        "named HTree translation must win over the last-parsed tree, got {pos:?}"
    );
}

#[test]
fn companion_named_htree_import_enables_failed_bind_to_resolve() {
    let mut model = W3DModel::new("geometry".to_string());
    model.hlods.push(W3dHlod {
        version: 0x0001_0000,
        name: "HLODROOT".to_string(),
        hierarchy_name: "COMPANION".to_string(),
        lods: vec![W3dHlodLod {
            max_screen_size: f32::MAX,
            subobjects: vec![W3dHlodSubObject {
                name: "HLODROOT.RIGID".to_string(),
                bone_index: 1,
            }],
        }],
        aggregates: None,
        proxies: None,
        has_unrendered_aggregates: false,
        has_invalid_trailing_records: false,
    });
    let mut mesh = W3DMesh::new("RIGID".to_string());
    mesh.container_name = "HLODROOT".to_string();
    model.meshes.push(mesh);

    assert_eq!(
        model.missing_named_hlod_hierarchy_names(),
        vec!["COMPANION".to_string()]
    );
    assert!(
        model
            .mesh_local_transform_and_visibility_for_binding(0, None, 0.0)
            .is_none(),
        "before companion load the named HTree miss must skip"
    );

    let mut companion = W3DModel::new("COMPANION".to_string());
    companion.retain_source_hierarchy(W3dHierarchy {
        name: "companion".to_string(),
        pivots: vec![
            test_pivot("ROOT", u32::MAX, [0.0; 3]),
            test_pivot("BONE", 0, [4.0, 5.0, 6.0]),
        ],
        pivot_fixups: Vec::new(),
    });
    model.import_named_hierarchy_from(&companion, "COMPANION");
    assert!(model.missing_named_hlod_hierarchy_names().is_empty());

    let (transform, visible) = model
        .mesh_local_transform_and_visibility_for_binding(0, None, 0.0)
        .expect("case-insensitive companion HTree must become the named source");
    assert!(visible);
    let pos = transform.w_axis.truncate();
    assert!(
        (pos - Vec3::new(4.0, 6.0, 5.0)).length() < 0.0001,
        "companion HTree translation, got {pos:?}"
    );
}

#[test]
fn skin_hlod_child_uses_identity_local_after_valid_bind() {
    // C++ `MeshClass::Render` (`mesh.cpp:746-771`) draws SKIN with
    // `Set_World_Identity` after a successful HLOD child create.
    let hierarchy = W3dHierarchy {
        name: "SKIN_HIER".to_string(),
        pivots: vec![
            test_pivot("ROOT", u32::MAX, [0.0; 3]),
            test_pivot("BONE", 0, [10.0, 20.0, 30.0]),
        ],
        pivot_fixups: Vec::new(),
    };
    let mut model = named_hlod_model(hierarchy, 1);
    model.meshes[0].vertex_influences = Some(vec![W3dVertInfStruct {
        bone_idx: 1,
        pad: [0; 6],
    }]);

    let (transform, visible) = model
        .mesh_local_transform_and_visibility_for_binding(0, None, 0.0)
        .expect("a created SKIN LOD child must still be walked");
    assert!(visible);
    assert_eq!(
        transform,
        Mat4::IDENTITY,
        "SKIN mesh-local must stay identity; HTree is the palette"
    );
    assert!(
        W3DModel::mesh_declares_skin(&model.meshes[0]),
        "influence array is enough to stamp HierarchyBindPose"
    );
}
