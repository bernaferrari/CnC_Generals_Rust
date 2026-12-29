use super::*;

#[test]
fn deduplicate_stage_uv_layers_merges_duplicate_channels() {
    let stage0 = vec![[0.0, 0.0], [1.0, 0.0]];
    let stage1 = stage0.clone();
    let stage2 = vec![[0.5, 0.5], [0.75, 0.75]];
    let layers = vec![stage0.clone(), stage1, stage2.clone()];
    let (unique_layers, stage_channels) = deduplicate_stage_uv_layers(layers);

    assert_eq!(unique_layers.len(), 2);
    assert_eq!(unique_layers[0], stage0);
    assert_eq!(unique_layers[1], stage2);
    assert_eq!(stage_channels, vec![0, 0, 1]);
}

#[test]
fn apply_material_stage_mappings_sets_texture_and_uv_source() {
    let mut material = W3DMaterial::default();
    let mut mesh = W3DMesh::new("TestMesh".to_string());
    mesh.stage_uv_channels = vec![0, 2];
    mesh.per_pass_stage_texture_names = vec![vec![
        vec!["base.dds".to_string()],
        vec!["detail.dds".to_string()],
    ]];

    W3DLoader::apply_material_stage_mappings(&mut material, &mesh);

    assert_eq!(
        material.stage0_mapping.texture_name.as_deref(),
        Some("base.dds")
    );
    assert!(matches!(material.stage0_mapping.uv_source, UVSource::UV0));
    let stage1 = material
        .stage1_mapping
        .as_ref()
        .expect("stage 1 mapping missing");
    assert_eq!(stage1.texture_name.as_deref(), Some("detail.dds"));
    assert!(matches!(stage1.uv_source, UVSource::UV2));
}

#[test]
fn archive_probe_order_keeps_the_requested_model_ahead_of_its_alias() {
    assert_eq!(
        w3d_archive_path_variants(r"Art\W3D\AmericaCommandCenter.W3D"),
        [
            "art/w3d/AmericaCommandCenter.w3d",
            "AmericaCommandCenter.w3d",
            "Art/W3D/AmericaCommandCenter.w3d",
            "Art/W3D/AmericaCommandCenter.W3D",
            "art/w3d/AmericaCommandCenter.W3D",
            "art/w3d/ABBtCmdHQ.W3D",
            "ABBtCmdHQ.W3D",
            "Art/W3D/ABBtCmdHQ.W3D",
            "art/w3d/ABBtCmdHQ.w3d",
            "ABBtCmdHQ.w3d",
            "Art/W3D/ABBtCmdHQ.w3d",
            "art/w3d/abbtcmdhq.w3d",
            "abbtcmdhq.w3d",
            "Art/W3D/abbtcmdhq.w3d",
            "Art/W3D/abbtcmdhq.W3D",
            "art/w3d/abbtcmdhq.W3D",
        ]
    );
}

#[test]
fn w3d_archive_path_variants_include_retail_art_w3d_casing() {
    for name in ["AmericaCommandCenter", "airanger_s"] {
        let paths = w3d_archive_path_variants(name);
        assert!(
            paths.iter().any(|p| p.contains("Art/W3D/")),
            "{name} must include Art/W3D/: {paths:?}"
        );
        assert!(
            paths.iter().any(|p| p.ends_with(".W3D")),
            "{name} must include .W3D: {paths:?}"
        );
    }

    let cmd = w3d_archive_path_variants("AmericaCommandCenter");
    assert_eq!(cmd[0], "art/w3d/AmericaCommandCenter.w3d");
    assert_eq!(cmd[1], "AmericaCommandCenter.w3d");
    assert!(
        cmd.iter().any(|p| p == "Art/W3D/ABBtCmdHQ.W3D"),
        "AmericaCommandCenter must include Art/W3D/ABBtCmdHQ.W3D: {cmd:?}"
    );
    assert!(
        cmd.iter().any(|p| p.contains("ABBtCmdHQ")),
        "AmericaCommandCenter must include retail ABBtCmdHQ: {cmd:?}"
    );

    let ranger = w3d_archive_path_variants("airanger_s");
    assert_eq!(ranger[0], "art/w3d/airanger_s.w3d");
    assert_eq!(ranger[1], "airanger_s.w3d");
    assert!(
        ranger.iter().any(|p| p == "Art/W3D/AIRanger_S.W3D"),
        "airanger_s must include Art/W3D/AIRanger_S.W3D: {ranger:?}"
    );
    assert!(
        ranger.iter().any(|p| p.contains("AIRanger_S")),
        "airanger_s must include retail AIRanger_S: {ranger:?}"
    );
}

#[test]
fn load_model_from_bytes_rejects_empty() {
    let loader = W3DLoader::new();
    assert!(loader.load_model_from_bytes(&[], "empty").is_err());
    assert!(
        loader
            .load_model_from_bytes(&[], "AmericaCommandCenter")
            .is_err()
    );
}

#[test]
fn mesh_header_retains_authored_object_bounds_without_affecting_culling() {
    let mut bytes = mesh_with_vertex_influence_chunks(0x0004_0002, &[]);
    let loader = W3DLoader::new();
    let baseline = loader.load_model_from_bytes(&bytes, "baseline").unwrap();
    let header_payload = 16;
    bytes[header_payload + 4..header_payload + 8]
        .copy_from_slice(&W3D_MESH_FLAG_GEOMETRY_TYPE_CAMERA_ALIGNED.to_le_bytes());
    let min = Vec3::new(-7.0, -2.0, 3.0);
    let max = Vec3::new(5.0, 15.0, 29.0);
    for (field, value) in bytes[header_payload + 76..header_payload + 100]
        .chunks_exact_mut(4)
        .zip(min.to_array().into_iter().chain(max.to_array()))
    {
        field.copy_from_slice(&value.to_le_bytes());
    }

    let model = loader
        .load_model_from_bytes(&bytes, "authored_bounds")
        .unwrap();
    let mesh = &model.meshes[0];
    assert_eq!(
        mesh.source_object_bounds,
        Some(SourceMeshBounds { min, max })
    );
    assert_eq!(model.bounding_box_min, baseline.bounding_box_min);
    assert_eq!(model.bounding_box_max, baseline.bounding_box_max);
    assert!(!W3DModel::mesh_declares_camera_aligned(mesh));
    assert!(mesh.header.is_none());

    // The shorter compatibility header still loads without invented bounds.
    bytes.drain(header_payload + 76..header_payload + 116);
    bytes[12..16].copy_from_slice(&76u32.to_le_bytes());
    let mesh_payload_size = (bytes.len() - 8) as u32 | 0x8000_0000;
    bytes[4..8].copy_from_slice(&mesh_payload_size.to_le_bytes());
    let model = loader
        .load_model_from_bytes(&bytes, "short_header")
        .unwrap();
    assert!(model.meshes[0].source_object_bounds.is_none());
    assert_eq!(model.bounding_box_min, baseline.bounding_box_min);
    assert_eq!(model.bounding_box_max, baseline.bounding_box_max);
}

#[test]
fn mesh_vertex_influences_retain_exact_eight_byte_records_and_ignore_trailing_data() {
    let records = [
        (2u16, [1, 2, 3, 4, 5, 6]),
        (0u16, [7, 8, 9, 10, 11, 12]),
        (u16::MAX, [13, 14, 15, 16, 17, 18]),
    ];
    let bytes = mesh_with_vertex_influence_chunks(
        0x0004_0002,
        &[vertex_influence_payload(&records, &[0xAA, 0xBB, 0xCC])],
    );
    let model = W3DLoader::new()
        .load_model_from_bytes(&bytes, "exact_vertex_influences")
        .expect("a complete W3dVertInfStruct array with trailing bytes is source-valid");
    let influences = model.meshes[0]
        .vertex_influences
        .as_ref()
        .expect("the source SKIN chunk must survive parsing");

    assert_eq!(influences.len(), 3);
    assert_eq!(influences[0].bone_idx, 2);
    assert_eq!(influences[0].pad, [1, 2, 3, 4, 5, 6]);
    assert_eq!(influences[1].bone_idx, 0);
    assert_eq!(influences[1].pad, [7, 8, 9, 10, 11, 12]);
    assert_eq!(influences[2].bone_idx, u16::MAX);
    assert_eq!(influences[2].pad, [13, 14, 15, 16, 17, 18]);
}

#[test]
fn mesh_vertex_influences_use_last_complete_chunk_and_only_pre3_indices_wrap_forward() {
    let first = vertex_influence_payload(&[(9, [1; 6]), (9, [2; 6]), (9, [3; 6])], &[]);
    let last = vertex_influence_payload(&[(0, [4; 6]), (1, [5; 6]), (u16::MAX, [6; 6])], &[]);
    let repeated = W3DLoader::new()
        .load_model_from_bytes(
            &mesh_with_vertex_influence_chunks(0x0004_0002, &[first, last]),
            "repeated_vertex_influences",
        )
        .expect("each complete source influence chunk can overwrite the prior link array");
    let repeated = repeated.meshes[0]
        .vertex_influences
        .as_ref()
        .expect("the final complete chunk remains");
    assert_eq!(
        repeated
            .iter()
            .map(|influence| influence.bone_idx)
            .collect::<Vec<_>>(),
        vec![0, 1, u16::MAX],
        "modern W3D indices must stay exactly as written"
    );
    assert_eq!(repeated[0].pad, [4; 6]);
    assert_eq!(repeated[2].pad, [6; 6]);

    let legacy_records = [(0, [7; 6]), (1, [8; 6]), (u16::MAX, [9; 6])];
    let pre3 = W3DLoader::new()
        .load_model_from_bytes(
            &mesh_with_vertex_influence_chunks(
                W3D_HTREE_ROOT_VERSION - 1,
                &[vertex_influence_payload(&legacy_records, &[])],
            ),
            "pre3_vertex_influences",
        )
        .expect("a complete pre-3.0 source influence chunk parses");
    let pre3 = pre3.meshes[0]
        .vertex_influences
        .as_ref()
        .expect("pre-3.0 links are retained after C++ root fixup");
    assert_eq!(
        pre3.iter()
            .map(|influence| influence.bone_idx)
            .collect::<Vec<_>>(),
        vec![1, 2, 0],
        "the C++ uint16 root insertion fixup wraps after a successful load"
    );
    assert_eq!(pre3[0].pad, [7; 6]);
    assert_eq!(pre3[2].pad, [9; 6]);
}

#[test]
fn mesh_vertex_influences_short_chunk_invalidates_the_mesh_without_partial_skin_data() {
    let only_two_records =
        vertex_influence_payload(&[(0, [0; 6]), (1, [0; 6])], &[0xFE, 0xED, 0xFA, 0xCE]);
    assert!(
        W3DLoader::new()
            .load_model_from_bytes(
                &mesh_with_vertex_influence_chunks(0x0004_0002, &[only_two_records]),
                "short_vertex_influences",
            )
            .is_err(),
        "a file whose only mesh has a short W3dVertInfStruct array must fail closed instead of preserving partial links"
    );
}

#[test]
fn hlod_rigid_binding_uses_authored_bone_once_without_name_heuristics() {
    let model = W3DLoader::new()
        .load_model_from_bytes(&rigid_hlod_fixture(1, &[], &[]), "rigid_hlod")
        .expect("source-shaped HLOD fixture should parse");

    assert_eq!(model.hlods.len(), 1);
    assert_eq!(model.hlods[0].name, "HLODROOT");
    assert_eq!(model.hlods[0].hierarchy_name, "RIG_HIER");
    assert_eq!(model.hlods[0].lods.len(), 1);
    assert_eq!(model.hlods[0].lods[0].subobjects[0].name, "HLODROOT.RIGID");
    assert_eq!(model.hlods[0].lods[0].subobjects[0].bone_index, 1);
    assert_eq!(model.meshes[0].name, "RIGID");
    assert_eq!(model.meshes[0].container_name, "HLODROOT");
    assert_ne!(model.meshes[0].name, "AUTHORED_BONE");

    // Import converts source [1, 2, 3] to Main render [1, 3, 2], but it
    // must remain unbaked.  The HLOD local matrix applies source translation
    // [10, 20, 30] exactly once, becoming Main render [10, 30, 20].
    assert_eq!(model.meshes[0].vertices[0].position, [1.0, 3.0, 2.0]);
    let local = model
        .mesh_local_transform_for_animation(0, 0, 0.0)
        .expect("authored HLOD child should resolve through BoneIndex");
    let transformed =
        local.transform_point3(Vec3::from_array(model.meshes[0].vertices[0].position));
    assert!(
        (transformed - Vec3::new(11.0, 33.0, 22.0)).length() < 0.0001,
        "single HLOD transform produced {transformed:?}"
    );
}

#[test]
fn hmodel_parser_retains_exact_typed_connections_and_its_named_htree_pose() {
    let model = W3DLoader::new()
        .load_model_from_bytes(
            &rigid_hmodel_fixture(
                0x0004_0002,
                &[
                    (W3D_CHUNK_HMODEL_NODE, "RigidBody", 1),
                    (W3D_CHUNK_HMODEL_COLLISION_NODE, "Collision", 0),
                    (W3D_CHUNK_HMODEL_SKIN_NODE, "Skin", 1),
                ],
            ),
            "rigid_hmodel",
        )
        .expect("source-shaped HMODEL fixture should parse");

    assert_eq!(model.hmodels.len(), 1);
    assert_eq!(
        model.hierarchies.len(),
        1,
        "the named source HTree is retained"
    );
    let hmodel = &model.hmodels[0];
    assert_eq!(hmodel.name, "RIG_HMODEL");
    assert_eq!(hmodel.hierarchy_name, "RIG_HIER");
    assert!(!hmodel.has_invalid_records);
    assert_eq!(
        hmodel
            .nodes
            .iter()
            .map(|node| (node.name.as_str(), node.bone_index, node.kind))
            .collect::<Vec<_>>(),
        vec![
            ("RIG_HMODEL.RigidBody", 1, W3dHmodelNodeKind::Node),
            ("RIG_HMODEL.Collision", 0, W3dHmodelNodeKind::CollisionNode),
            ("RIG_HMODEL.Skin", 1, W3dHmodelNodeKind::SkinNode),
        ],
        "HModelDefClass::read_connection always forms <ModelName>.<RenderObjName>"
    );

    let poses = model
        .hmodel_rigid_node_poses(0)
        .expect("valid HMODEL uses only its explicitly named HTree");
    assert_eq!(poses.len(), 2, "SKIN_NODE must not enter the rigid path");
    assert_eq!(poses[0].name, "RIG_HMODEL.RigidBody");
    assert_eq!(poses[0].bone_index, 1);
    assert!(
        (poses[0].parent_transform.w_axis.truncate() - Vec3::new(10.0, 30.0, 20.0)).length()
            < 0.0001,
        "the HMODEL child uses its own source HTree pivot in render basis"
    );
    assert_eq!(poses[1].name, "RIG_HMODEL.Collision");
    assert_eq!(poses[1].parent_transform, Mat4::IDENTITY);

    let skin_palette = model
        .hmodel_bind_pose_palette(0)
        .expect("a valid HMODEL owns its named HTree bind palette");
    assert_eq!(skin_palette.len(), 2);
    assert_eq!(skin_palette[0], Mat4::IDENTITY);
    assert!(
        (skin_palette[1].w_axis.truncate() - Vec3::new(10.0, 30.0, 20.0)).length() < 0.0001,
        "SKIN_NODE must use the HMODEL's named HTree, not a whole-file palette"
    );
    assert_eq!(
        model
            .hmodel_skin_node_bindings(0)
            .expect("the valid skin connection has an HMODEL-local palette"),
        vec![W3dHmodelSkinNodeBinding {
            name: "RIG_HMODEL.Skin".to_string(),
            bone_index: 1,
        }]
    );
}

#[test]
fn hmodel_pre30_pivots_normalize_exactly_like_hmdldef() {
    let model = W3DLoader::new()
        .load_model_from_bytes(
            &rigid_hmodel_fixture(
                2 << 16,
                &[
                    (W3D_CHUNK_HMODEL_NODE, "LegacyRoot", u16::MAX),
                    (W3D_CHUNK_HMODEL_NODE, "LegacyChild", 0),
                ],
            ),
            "legacy_hmodel",
        )
        .expect("pre-3.0 HMODEL fixture should normalize safely");

    let hmodel = &model.hmodels[0];
    assert_eq!(hmodel.nodes[0].bone_index, 0);
    assert_eq!(hmodel.nodes[1].bone_index, 1);
    let poses = model
        .hmodel_rigid_node_poses(0)
        .expect("normalized HMODEL nodes use the corresponding HTree pivots");
    assert_eq!(poses[0].parent_transform, Mat4::IDENTITY);
    assert!(
        (poses[1].parent_transform.w_axis.truncate() - Vec3::new(10.0, 30.0, 20.0)).length()
            < 0.0001
    );
}

#[test]
fn hmodel_header_names_follow_cxx_fifteen_byte_termination() {
    let bytes = [
        rigid_hlod_fixture(1, &[], &[]),
        hmodel_fixture_chunk(
            0x0004_0002,
            "0123456789ABCDEF",
            "ABCDEFGHIJKLMNOP",
            &[(W3D_CHUNK_HMODEL_NODE, "Body", 0)],
        ),
    ]
    .concat();
    let model = W3DLoader::new()
        .load_model_from_bytes(&bytes, "truncated_hmodel")
        .expect("HMODEL header remains source-shaped when its fixed fields fill 16 bytes");

    assert_eq!(model.hmodels[0].name, "0123456789ABCDE");
    assert_eq!(model.hmodels[0].hierarchy_name, "ABCDEFGHIJKLMNO");
    assert_eq!(model.hmodels[0].nodes[0].name, "0123456789ABCDE.Body");
}

#[test]
fn hmodel_points_retain_source_vectors_without_consuming_connections() {
    let expected_points = [[1.25, -2.5, 3.75], [-4.0, 5.5, 6.25]];
    let bytes = [
        rigid_hlod_fixture(1, &[], &[]),
        hmodel_fixture_chunk_with_trailing(
            0x0004_0002,
            "TRAILING_HMODEL",
            "RIG_HIER",
            &[(W3D_CHUNK_HMODEL_NODE, "Body", 1)],
            &[
                // C++ `HModelDefClass::Load_W3D` loads snap points but
                // does not increment SubObjectCount for them.
                (
                    W3D_CHUNK_POINTS,
                    hmodel_snap_points_payload(&expected_points, &[]),
                ),
                // Both old HMODEL extension records are skipped by the
                // documented source parser and cannot become aliases.
                (W3D_CHUNK_HMODEL_OBSOLETE_AUX_DATA, vec![1, 2, 3, 4]),
                (W3D_CHUNK_HMODEL_OBSOLETE_SHADOW_NODE, vec![5, 6]),
            ],
        ),
    ]
    .concat();
    let model = W3DLoader::new()
        .load_model_from_bytes(&bytes, "trailing_hmodel")
        .expect("non-connection HMODEL chunks remain source-shaped metadata");

    assert_eq!(model.hmodels.len(), 1);
    assert!(!model.hmodels[0].has_invalid_records);
    assert_eq!(model.hmodels[0].nodes.len(), 1);
    assert_eq!(model.hmodels[0].nodes[0].name, "TRAILING_HMODEL.Body");
    assert_eq!(
        model
            .hmodel_source_snap_points(0)
            .expect("a valid HMODEL exposes its source definition points"),
        [
            W3dHmodelSnapPoint {
                source_position: expected_points[0],
            },
            W3dHmodelSnapPoint {
                source_position: expected_points[1],
            },
        ]
    );
    assert_eq!(
        model.hmodel_source_snap_point(0, 1),
        Some(W3dHmodelSnapPoint {
            source_position: expected_points[1],
        })
    );
    assert_eq!(model.hmodel_source_snap_point(0, 2), None);
}

#[test]
fn hmodel_later_points_replaces_prior_points_and_ignores_remainder() {
    let first_points = [[1.0, 2.0, 3.0]];
    let replacement_points = [[-4.0, 5.0, -6.0], [7.0, -8.0, 9.0]];
    let bytes = [
        rigid_hlod_fixture(1, &[], &[]),
        hmodel_fixture_chunk_with_trailing(
            0x0004_0002,
            "REPLACED_POINTS",
            "RIG_HIER",
            &[(W3D_CHUNK_HMODEL_NODE, "Body", 1)],
            &[
                (
                    W3D_CHUNK_POINTS,
                    hmodel_snap_points_payload(&first_points, &[]),
                ),
                (
                    W3D_CHUNK_POINTS,
                    hmodel_snap_points_payload(&replacement_points, &[0xDE, 0xAD, 0xBE]),
                ),
            ],
        ),
    ]
    .concat();
    let model = W3DLoader::new()
        .load_model_from_bytes(&bytes, "replaced_hmodel_points")
        .expect("C++ source-shaped HMODEL points should parse");

    let hmodel = &model.hmodels[0];
    assert!(!hmodel.has_invalid_records);
    assert_eq!(
        hmodel.nodes.len(),
        1,
        "POINTS records cannot consume a declared HMODEL connection"
    );
    assert_eq!(
        model
            .hmodel_source_snap_points(0)
            .expect("valid HMODEL source points"),
        [
            W3dHmodelSnapPoint {
                source_position: replacement_points[0],
            },
            W3dHmodelSnapPoint {
                source_position: replacement_points[1],
            },
        ],
        "the later C++ SnapPointsClass allocation replaces the prior definition vector"
    );
}

#[test]
fn hmodel_rejects_twenty_byte_connection_payloads_from_the_wrong_u32_layout() {
    let mut malformed_node = fixed_name("Body", W3D_NAME_LEN);
    malformed_node.extend_from_slice(&1u16.to_le_bytes());
    // This extra dword-tail shape comes from the incorrect u32 helper
    // struct, not `sizeof(W3dHModelNodeStruct)` in the original MSVC C++.
    malformed_node.extend_from_slice(&[0u8; 2]);
    assert_eq!(malformed_node.len(), 20);
    let bytes = [
        rigid_hlod_fixture(1, &[], &[]),
        hmodel_fixture_chunk_with_trailing(
            0x0004_0002,
            "BAD_NODE_LAYOUT",
            "RIG_HIER",
            &[],
            &[(W3D_CHUNK_HMODEL_NODE, malformed_node)],
        ),
    ]
    .concat();
    let model = W3DLoader::new()
        .load_model_from_bytes(&bytes, "bad_hmodel_node_layout")
        .expect("malformed HMODEL remains inspectable but cannot render");

    assert!(model.hmodels[0].has_invalid_records);
    assert!(model.hmodels[0].nodes.is_empty());
    assert!(model.hmodel_rigid_node_poses(0).is_none());
    assert!(model.hmodel_bind_pose_palette(0).is_none());
    assert!(model.hmodel_skin_node_bindings(0).is_none());
}

#[test]
fn hmodel_missing_named_htree_uses_only_default_root_and_never_an_inferred_palette() {
    let mut model = W3DModel::new("hmodel_default_root".to_string());
    model.hierarchy = Some(W3dHierarchy {
        name: "UNRELATED_TREE".to_string(),
        pivots: vec![
            W3dPivot {
                name: "ROOT".to_string(),
                parent_idx: u32::MAX,
                translation: [0.0; 3],
                euler_angles: [0.0; 3],
                rotation: [0.0, 0.0, 0.0, 1.0],
            },
            W3dPivot {
                name: "UNRELATED_BONE".to_string(),
                parent_idx: 0,
                translation: [99.0, 88.0, 77.0],
                euler_angles: [0.0; 3],
                rotation: [0.0, 0.0, 0.0, 1.0],
            },
        ],
        pivot_fixups: Vec::new(),
    });
    model.hmodels.push(W3dHmodel {
        version: 0x0004_0002,
        name: "DEFAULT_ROOT_HMODEL".to_string(),
        hierarchy_name: "MISSING_TREE".to_string(),
        nodes: vec![
            W3dHmodelNode {
                name: "DEFAULT_ROOT_HMODEL.RootChild".to_string(),
                bone_index: 0,
                kind: W3dHmodelNodeKind::Node,
            },
            W3dHmodelNode {
                name: "DEFAULT_ROOT_HMODEL.InvalidChild".to_string(),
                bone_index: 1,
                kind: W3dHmodelNodeKind::Node,
            },
            W3dHmodelNode {
                name: "DEFAULT_ROOT_HMODEL.RootSkin".to_string(),
                bone_index: 0,
                kind: W3dHmodelNodeKind::SkinNode,
            },
            W3dHmodelNode {
                name: "DEFAULT_ROOT_HMODEL.InvalidSkin".to_string(),
                bone_index: 1,
                kind: W3dHmodelNodeKind::SkinNode,
            },
        ],
        source_snap_points: Vec::new(),
        has_invalid_records: false,
    });

    let poses = model
        .hmodel_rigid_node_poses(0)
        .expect("C++ Animatable3DObjClass creates a default HTree on a miss");
    assert_eq!(poses.len(), 1);
    assert_eq!(poses[0].name, "DEFAULT_ROOT_HMODEL.RootChild");
    assert_eq!(poses[0].parent_transform, Mat4::IDENTITY);
    assert_eq!(
        model
            .hmodel_bind_pose_palette(0)
            .expect("missing named HTree uses only C++ Init_Default"),
        vec![Mat4::IDENTITY],
        "an unrelated whole-file hierarchy must never become an HMODEL skin palette"
    );
    assert_eq!(
        model
            .hmodel_skin_node_bindings(0)
            .expect("valid root skin remains independent from invalid siblings"),
        vec![W3dHmodelSkinNodeBinding {
            name: "DEFAULT_ROOT_HMODEL.RootSkin".to_string(),
            bone_index: 0,
        }],
        "the out-of-range skin connection must fail closed without a root alias"
    );
}

#[test]
fn hmodel_skin_mesh_requires_one_valid_influence_for_each_vertex() {
    let mut mesh = W3DMesh::new("strict_skin".to_string());
    mesh.vertices = vec![
        W3DVertex {
            position: [0.0; 3],
            normal: [0.0, 0.0, 1.0],
            uv: [0.0; 2],
            color: [1.0; 4],
        },
        W3DVertex {
            position: [1.0, 0.0, 0.0],
            normal: [0.0, 0.0, 1.0],
            uv: [1.0, 0.0],
            color: [1.0; 4],
        },
    ];
    mesh.vertex_influences = Some(vec![
        W3dVertInfStruct {
            bone_idx: 0,
            pad: [0; 6],
        },
        W3dVertInfStruct {
            bone_idx: 1,
            pad: [0; 6],
        },
    ]);

    assert!(mesh.has_complete_skin_influences_for_palette(2));
    assert!(
        !mesh.has_complete_skin_influences_for_palette(1),
        "an influence outside the owning HMODEL palette is not a root fallback"
    );

    mesh.vertex_influences
        .as_mut()
        .expect("fixture influences")
        .pop();
    assert!(
        !mesh.has_complete_skin_influences_for_palette(2),
        "C++ reads exactly one W3dVertInfStruct per source vertex"
    );
}

#[test]
fn hmodel_modern_invalid_pivot_fails_closed_without_partial_rigid_rendering() {
    let model = W3DLoader::new()
        .load_model_from_bytes(
            &rigid_hmodel_fixture(3 << 16, &[(W3D_CHUNK_HMODEL_NODE, "BadPivot", u16::MAX)]),
            "invalid_hmodel",
        )
        .expect("invalid source topology remains inspectable");

    assert!(model.hmodels[0].has_invalid_records);
    assert!(
        model.hmodel_rigid_node_poses(0).is_none(),
        "modern 0xffff pivot is an assertion violation in C++; Main must not guess"
    );
    assert!(
        model.hmodel_bind_pose_palette(0).is_none(),
        "a malformed HMODEL cannot still donate a skin palette"
    );
}
