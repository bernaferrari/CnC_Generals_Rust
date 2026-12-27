//! Mechanical split from `assets/models.rs` tests.
#![allow(dead_code, unused_imports)]
use crate::assets::models::test_animation::{motion, raw_animation, visibility};
use super::prelude::*;
use super::w3d_anim::*;
use super::w3d_format::*;
use super::w3d_loader::*;
use super::w3d_loader_parse::*;
use super::w3d_mesh::*;
use super::w3d_mesh_build::*;
use super::w3d_model::*;
use super::*;

fn find_filesystem_w3d(key: &str) -> Option<std::path::PathBuf> {
    let mut resolver =
        crate::assets::LiveAssetResolver::new(crate::assets::resolver::default_asset_roots());
    crate::assets::mesh_asset_resolve::find_filesystem_w3d_with_resolver(key, &mut resolver)
}

fn chunk(chunk_type: u32, payload: Vec<u8>, container: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(8 + payload.len());
    out.extend_from_slice(&chunk_type.to_le_bytes());
    let raw_size = (payload.len() as u32) | if container { 0x8000_0000 } else { 0 };
    out.extend_from_slice(&raw_size.to_le_bytes());
    out.extend_from_slice(&payload);
    out
}

fn fixed_name(name: &str, len: usize) -> Vec<u8> {
    let mut out = vec![0; len];
    let bytes = name.as_bytes();
    let copy_len = bytes.len().min(len);
    out[..copy_len].copy_from_slice(&bytes[..copy_len]);
    out
}

fn vertex_influence_payload(records: &[(u16, [u8; 6])], trailing: &[u8]) -> Vec<u8> {
    let mut payload =
        Vec::with_capacity(records.len() * W3D_VERTEX_INFLUENCE_RECORD_SIZE + trailing.len());
    for (bone_idx, pad) in records {
        payload.extend_from_slice(&bone_idx.to_le_bytes());
        payload.extend_from_slice(pad);
    }
    payload.extend_from_slice(trailing);
    payload
}

/// Small source-shaped mesh container for the exact C++ skin-link loader.
/// It deliberately has three vertices because the chunk reader must use
/// `NumVertices`, not derive a record count from the payload length.
fn mesh_with_vertex_influence_chunks(version: u32, influence_chunks: &[Vec<u8>]) -> Vec<u8> {
    let mut mesh_header = vec![0; 116];
    mesh_header[0..4].copy_from_slice(&version.to_le_bytes());
    mesh_header[8..24].copy_from_slice(&fixed_name("SKIN", W3D_NAME_LEN));
    mesh_header[40..44].copy_from_slice(&1u32.to_le_bytes());
    mesh_header[44..48].copy_from_slice(&3u32.to_le_bytes());

    let mut vertices = Vec::new();
    for vertex in [[0.0f32, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]] {
        for value in vertex {
            vertices.extend_from_slice(&value.to_le_bytes());
        }
    }
    let mut triangle = Vec::with_capacity(32);
    triangle.extend_from_slice(&0u32.to_le_bytes());
    triangle.extend_from_slice(&1u32.to_le_bytes());
    triangle.extend_from_slice(&2u32.to_le_bytes());
    triangle.extend_from_slice(&[0u8; 20]);

    let mut mesh_payload = [
        chunk(W3D_CHUNK_MESH_HEADER, mesh_header, false),
        chunk(W3D_CHUNK_VERTICES, vertices, false),
        chunk(W3D_CHUNK_TRIANGLES, triangle, false),
    ]
    .concat();
    for influence_chunk in influence_chunks {
        mesh_payload.extend_from_slice(&chunk(
            W3D_CHUNK_VERTEX_INFLUENCES,
            influence_chunk.clone(),
            false,
        ));
    }
    chunk(W3D_CHUNK_MESH, mesh_payload, true)
}

fn pivot(name: &str, parent: u32, translation: [f32; 3]) -> Vec<u8> {
    let mut out = fixed_name(name, W3D_NAME_LEN);
    out.extend_from_slice(&parent.to_le_bytes());
    for value in translation {
        out.extend_from_slice(&value.to_le_bytes());
    }
    // Euler angles.
    out.extend_from_slice(&[0u8; 12]);
    // Identity quaternion [x, y, z, w].
    out.extend_from_slice(&0.0f32.to_le_bytes());
    out.extend_from_slice(&0.0f32.to_le_bytes());
    out.extend_from_slice(&0.0f32.to_le_bytes());
    out.extend_from_slice(&1.0f32.to_le_bytes());
    assert_eq!(out.len(), 60);
    out
}

fn hlod_attachment_array(chunk_type: u32, entries: &[(&str, u32)]) -> Vec<u8> {
    assert!(
        matches!(
            chunk_type,
            W3D_CHUNK_HLOD_AGGREGATE_ARRAY | W3D_CHUNK_HLOD_PROXY_ARRAY
        ),
        "synthetic attachment must be an aggregate or proxy array"
    );
    assert!(
        !entries.is_empty(),
        "C++ HLOD exporter omits empty aggregate/proxy arrays"
    );

    let mut array_header = Vec::with_capacity(8);
    array_header.extend_from_slice(&(entries.len() as u32).to_le_bytes());
    // C++ `HLodSaveClass` writes zero here for aggregate/proxy arrays.
    // It is metadata, not an attachment-LOD threshold.
    array_header.extend_from_slice(&0.0f32.to_le_bytes());
    let mut payload = chunk(W3D_CHUNK_HLOD_SUB_OBJECT_ARRAY_HEADER, array_header, false);
    for (name, bone_index) in entries {
        let mut subobject = Vec::with_capacity(36);
        subobject.extend_from_slice(&bone_index.to_le_bytes());
        subobject.extend_from_slice(&fixed_name(name, 32));
        payload.extend_from_slice(&chunk(W3D_CHUNK_HLOD_SUB_OBJECT, subobject, false));
    }
    chunk(chunk_type, payload, true)
}

pub(crate) fn rigid_hlod_fixture(
    lod_count: usize,
    aggregate_entries: &[(&str, u32)],
    proxy_entries: &[(&str, u32)],
) -> Vec<u8> {
    let mut hierarchy_header = Vec::with_capacity(36);
    hierarchy_header.extend_from_slice(&W3D_CURRENT_HTREE_VERSION.to_le_bytes());
    hierarchy_header.extend_from_slice(&fixed_name("RIG_HIER", W3D_NAME_LEN));
    hierarchy_header.extend_from_slice(&2u32.to_le_bytes());
    hierarchy_header.extend_from_slice(&[0u8; 12]);
    let mut pivots = pivot("ROOT", u32::MAX, [0.0, 0.0, 0.0]);
    // Deliberately does not match the mesh name.  HLOD BoneIndex, not a
    // pivot-name heuristic, must produce this child transform.
    pivots.extend_from_slice(&pivot("AUTHORED_BONE", 0, [10.0, 20.0, 30.0]));
    let hierarchy = chunk(
        W3D_CHUNK_HIERARCHY,
        [
            chunk(W3D_CHUNK_HIERARCHY_HEADER, hierarchy_header, false),
            chunk(W3D_CHUNK_PIVOTS, pivots, false),
        ]
        .concat(),
        true,
    );

    let mut mesh_header = vec![0; 116];
    mesh_header[0..4].copy_from_slice(&1u32.to_le_bytes());
    mesh_header[8..24].copy_from_slice(&fixed_name("RIGID", W3D_NAME_LEN));
    mesh_header[24..40].copy_from_slice(&fixed_name("HLODROOT", W3D_NAME_LEN));
    mesh_header[40..44].copy_from_slice(&1u32.to_le_bytes());
    mesh_header[44..48].copy_from_slice(&3u32.to_le_bytes());
    let mut vertices = Vec::new();
    for vertex in [[1.0f32, 2.0, 3.0], [0.0, 0.0, 0.0], [0.0, 1.0, 0.0]] {
        for value in vertex {
            vertices.extend_from_slice(&value.to_le_bytes());
        }
    }
    let mut normals = Vec::new();
    for _ in 0..3 {
        normals.extend_from_slice(&0.0f32.to_le_bytes());
        normals.extend_from_slice(&0.0f32.to_le_bytes());
        normals.extend_from_slice(&1.0f32.to_le_bytes());
    }
    let mut triangle = Vec::with_capacity(32);
    triangle.extend_from_slice(&0u32.to_le_bytes());
    triangle.extend_from_slice(&1u32.to_le_bytes());
    triangle.extend_from_slice(&2u32.to_le_bytes());
    triangle.extend_from_slice(&[0u8; 20]);
    let mesh = chunk(
        W3D_CHUNK_MESH,
        [
            chunk(W3D_CHUNK_MESH_HEADER, mesh_header, false),
            chunk(W3D_CHUNK_VERTICES, vertices, false),
            chunk(W3D_CHUNK_VERTEX_NORMALS, normals, false),
            chunk(W3D_CHUNK_TRIANGLES, triangle, false),
        ]
        .concat(),
        true,
    );

    let mut hlod_header = Vec::with_capacity(40);
    hlod_header.extend_from_slice(&0x0001_0000u32.to_le_bytes());
    hlod_header.extend_from_slice(&(lod_count as u32).to_le_bytes());
    hlod_header.extend_from_slice(&fixed_name("HLODROOT", W3D_NAME_LEN));
    hlod_header.extend_from_slice(&fixed_name("RIG_HIER", W3D_NAME_LEN));
    let mut hlod_payload = chunk(W3D_CHUNK_HLOD_HEADER, hlod_header, false);
    for _ in 0..lod_count {
        let mut array_header = Vec::with_capacity(8);
        array_header.extend_from_slice(&1u32.to_le_bytes());
        array_header.extend_from_slice(&f32::MAX.to_le_bytes());
        let mut subobject = Vec::with_capacity(36);
        subobject.extend_from_slice(&1u32.to_le_bytes());
        subobject.extend_from_slice(&fixed_name("HLODROOT.RIGID", 32));
        let lod_payload = [
            chunk(W3D_CHUNK_HLOD_SUB_OBJECT_ARRAY_HEADER, array_header, false),
            chunk(W3D_CHUNK_HLOD_SUB_OBJECT, subobject, false),
        ]
        .concat();
        hlod_payload.extend_from_slice(&chunk(W3D_CHUNK_HLOD_LOD_ARRAY, lod_payload, true));
    }
    if !aggregate_entries.is_empty() {
        hlod_payload.extend_from_slice(&hlod_attachment_array(
            W3D_CHUNK_HLOD_AGGREGATE_ARRAY,
            aggregate_entries,
        ));
    }
    if !proxy_entries.is_empty() {
        hlod_payload.extend_from_slice(&hlod_attachment_array(
            W3D_CHUNK_HLOD_PROXY_ARRAY,
            proxy_entries,
        ));
    }

    [hierarchy, mesh, chunk(W3D_CHUNK_HLOD, hlod_payload, true)].concat()
}

/// Build one source-shaped C++ `HModelDefClass` container. The HMODEL
/// structs use the original MSVC `sizeof` payloads (40-byte header,
/// 18-byte connection) because `hmdldef.cpp` reads them directly.
fn hmodel_fixture_chunk(
    version: u32,
    model_name: &str,
    hierarchy_name: &str,
    nodes: &[(u32, &str, u16)],
) -> Vec<u8> {
    hmodel_fixture_chunk_with_trailing(version, model_name, hierarchy_name, nodes, &[])
}

fn hmodel_fixture_chunk_with_trailing(
    version: u32,
    model_name: &str,
    hierarchy_name: &str,
    nodes: &[(u32, &str, u16)],
    trailing_chunks: &[(u32, Vec<u8>)],
) -> Vec<u8> {
    let mut header = Vec::with_capacity(40);
    header.extend_from_slice(&version.to_le_bytes());
    header.extend_from_slice(&fixed_name(model_name, W3D_NAME_LEN));
    header.extend_from_slice(&fixed_name(hierarchy_name, W3D_NAME_LEN));
    header.extend_from_slice(&(nodes.len() as u16).to_le_bytes());
    header.extend_from_slice(&[0u8; 2]);
    assert_eq!(header.len(), 40);

    let mut payload = chunk(W3D_CHUNK_HMODEL_HEADER, header, false);
    for (chunk_type, leaf_name, pivot_index) in nodes {
        assert!(
            matches!(
                *chunk_type,
                W3D_CHUNK_HMODEL_NODE
                    | W3D_CHUNK_HMODEL_COLLISION_NODE
                    | W3D_CHUNK_HMODEL_SKIN_NODE
            ),
            "fixture may only create HMODEL connection chunks"
        );
        let mut node = fixed_name(leaf_name, W3D_NAME_LEN);
        node.extend_from_slice(&pivot_index.to_le_bytes());
        assert_eq!(node.len(), 18);
        payload.extend_from_slice(&chunk(*chunk_type, node, false));
    }
    for (chunk_type, trailing_payload) in trailing_chunks {
        payload.extend_from_slice(&chunk(*chunk_type, trailing_payload.clone(), false));
    }
    chunk(W3D_CHUNK_HMODEL, payload, true)
}

fn hmodel_snap_points_payload(points: &[[f32; 3]], trailing: &[u8]) -> Vec<u8> {
    let mut payload = Vec::with_capacity(points.len() * 12 + trailing.len());
    for point in points {
        for component in point {
            payload.extend_from_slice(&component.to_le_bytes());
        }
    }
    payload.extend_from_slice(trailing);
    payload
}

fn rigid_hmodel_fixture(version: u32, nodes: &[(u32, &str, u16)]) -> Vec<u8> {
    [
        rigid_hlod_fixture(1, &[], &[]),
        hmodel_fixture_chunk(version, "RIG_HMODEL", "RIG_HIER", nodes),
    ]
    .concat()
}

pub(crate) fn visibility_hlod_fixture() -> Vec<u8> {
    let mut hierarchy_header = Vec::with_capacity(36);
    hierarchy_header.extend_from_slice(&W3D_CURRENT_HTREE_VERSION.to_le_bytes());
    hierarchy_header.extend_from_slice(&fixed_name("VIS_HIER", W3D_NAME_LEN));
    hierarchy_header.extend_from_slice(&2u32.to_le_bytes());
    hierarchy_header.extend_from_slice(&[0u8; 12]);
    let mut pivots = pivot("ROOT", u32::MAX, [0.0, 0.0, 0.0]);
    pivots.extend_from_slice(&pivot("NOT_A_MESH_NAME", 0, [3.0, 4.0, 5.0]));
    let hierarchy = chunk(
        W3D_CHUNK_HIERARCHY,
        [
            chunk(W3D_CHUNK_HIERARCHY_HEADER, hierarchy_header, false),
            chunk(W3D_CHUNK_PIVOTS, pivots, false),
        ]
        .concat(),
        true,
    );

    let mut mesh_header = vec![0; 116];
    mesh_header[0..4].copy_from_slice(&1u32.to_le_bytes());
    mesh_header[8..24].copy_from_slice(&fixed_name("body_d", W3D_NAME_LEN));
    mesh_header[24..40].copy_from_slice(&fixed_name("VIS_HLOD", W3D_NAME_LEN));
    mesh_header[40..44].copy_from_slice(&1u32.to_le_bytes());
    mesh_header[44..48].copy_from_slice(&3u32.to_le_bytes());
    let mut vertices = Vec::new();
    for vertex in [[0.0f32, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]] {
        for value in vertex {
            vertices.extend_from_slice(&value.to_le_bytes());
        }
    }
    let mut normals = Vec::new();
    for _ in 0..3 {
        normals.extend_from_slice(&0.0f32.to_le_bytes());
        normals.extend_from_slice(&0.0f32.to_le_bytes());
        normals.extend_from_slice(&1.0f32.to_le_bytes());
    }
    let mut triangle = Vec::with_capacity(32);
    triangle.extend_from_slice(&0u32.to_le_bytes());
    triangle.extend_from_slice(&1u32.to_le_bytes());
    triangle.extend_from_slice(&2u32.to_le_bytes());
    triangle.extend_from_slice(&[0u8; 20]);
    let mesh = chunk(
        W3D_CHUNK_MESH,
        [
            chunk(W3D_CHUNK_MESH_HEADER, mesh_header, false),
            chunk(W3D_CHUNK_VERTICES, vertices, false),
            chunk(W3D_CHUNK_VERTEX_NORMALS, normals, false),
            chunk(W3D_CHUNK_TRIANGLES, triangle, false),
        ]
        .concat(),
        true,
    );

    let mut animation_header = Vec::with_capacity(44);
    animation_header.extend_from_slice(&W3D_CURRENT_HANIM_VERSION.to_le_bytes());
    animation_header.extend_from_slice(&fixed_name("VIS_CLIP", W3D_NAME_LEN));
    animation_header.extend_from_slice(&fixed_name("VIS_HIER", W3D_NAME_LEN));
    animation_header.extend_from_slice(&4u32.to_le_bytes());
    animation_header.extend_from_slice(&30u32.to_le_bytes());
    // first=2, last=4, flags=BIT_CHANNEL_VIS, pivot=1, default=visible;
    // bits 0b0000_0101 make frames [2, 3, 4] => [true, false, true].
    let mut raw_bit_channel = Vec::new();
    raw_bit_channel.extend_from_slice(&2u16.to_le_bytes());
    raw_bit_channel.extend_from_slice(&4u16.to_le_bytes());
    raw_bit_channel.extend_from_slice(&0u16.to_le_bytes());
    raw_bit_channel.extend_from_slice(&1u16.to_le_bytes());
    raw_bit_channel.push(1);
    raw_bit_channel.push(0b0000_0101);
    let animation = chunk(
        W3D_CHUNK_ANIMATION,
        [
            chunk(W3D_CHUNK_ANIMATION_HEADER, animation_header, false),
            chunk(W3D_CHUNK_BIT_CHANNEL, raw_bit_channel, false),
        ]
        .concat(),
        true,
    );

    let mut hlod_header = Vec::with_capacity(40);
    hlod_header.extend_from_slice(&0x0001_0000u32.to_le_bytes());
    hlod_header.extend_from_slice(&1u32.to_le_bytes());
    hlod_header.extend_from_slice(&fixed_name("VIS_HLOD", W3D_NAME_LEN));
    hlod_header.extend_from_slice(&fixed_name("VIS_HIER", W3D_NAME_LEN));
    let mut array_header = Vec::with_capacity(8);
    array_header.extend_from_slice(&1u32.to_le_bytes());
    array_header.extend_from_slice(&f32::MAX.to_le_bytes());
    let mut subobject = Vec::with_capacity(36);
    subobject.extend_from_slice(&1u32.to_le_bytes());
    subobject.extend_from_slice(&fixed_name("VIS_HLOD.body_d", 32));
    let lod_payload = [
        chunk(W3D_CHUNK_HLOD_SUB_OBJECT_ARRAY_HEADER, array_header, false),
        chunk(W3D_CHUNK_HLOD_SUB_OBJECT, subobject, false),
    ]
    .concat();
    let hlod = chunk(
        W3D_CHUNK_HLOD,
        [
            chunk(W3D_CHUNK_HLOD_HEADER, hlod_header, false),
            chunk(W3D_CHUNK_HLOD_LOD_ARRAY, lod_payload, true),
        ]
        .concat(),
        true,
    );

    [hierarchy, mesh, animation, hlod].concat()
}

/// A source-shaped single-HLOD fixture with a parent, a descendant, and a
/// sibling.  Mesh and pivot names intentionally differ; only retained
/// `HLOD.Name.Child -> BoneIndex` records are legal visibility bindings.
pub(crate) fn hide_show_subobjects_hlod_model() -> W3DModel {
    let mut model = W3DModel::new("hide_show_subobjects".to_string());
    model.hierarchy = Some(W3dHierarchy {
        name: "VIS_HIER".to_string(),
        pivots: vec![
            W3dPivot {
                name: "ROOT".to_string(),
                parent_idx: u32::MAX,
                translation: [0.0; 3],
                euler_angles: [0.0; 3],
                rotation: [0.0, 0.0, 0.0, 1.0],
            },
            W3dPivot {
                name: "PARENT_BONE".to_string(),
                parent_idx: 0,
                translation: [0.0; 3],
                euler_angles: [0.0; 3],
                rotation: [0.0, 0.0, 0.0, 1.0],
            },
            W3dPivot {
                name: "CHILD_BONE".to_string(),
                parent_idx: 1,
                translation: [0.0; 3],
                euler_angles: [0.0; 3],
                rotation: [0.0, 0.0, 0.0, 1.0],
            },
            W3dPivot {
                name: "SIBLING_BONE".to_string(),
                parent_idx: 0,
                translation: [0.0; 3],
                euler_angles: [0.0; 3],
                rotation: [0.0, 0.0, 0.0, 1.0],
            },
        ],
        pivot_fixups: Vec::new(),
    });
    model.hlods.push(W3dHlod {
        version: 0x0001_0000,
        name: "VIS_HLOD".to_string(),
        hierarchy_name: "VIS_HIER".to_string(),
        lods: vec![W3dHlodLod {
            max_screen_size: f32::MAX,
            subobjects: vec![
                W3dHlodSubObject {
                    name: "VIS_HLOD.ParentMesh".to_string(),
                    bone_index: 1,
                },
                W3dHlodSubObject {
                    // C++ only hides the directly named RenderObj on a
                    // bone, not another direct sibling sharing that bone.
                    name: "VIS_HLOD.SameBoneMesh".to_string(),
                    bone_index: 1,
                },
                W3dHlodSubObject {
                    name: "VIS_HLOD.ChildMesh".to_string(),
                    bone_index: 2,
                },
                W3dHlodSubObject {
                    name: "VIS_HLOD.SiblingMesh".to_string(),
                    bone_index: 3,
                },
            ],
        }],
        aggregates: None,
        proxies: None,
        has_unrendered_aggregates: false,
        has_invalid_trailing_records: false,
    });
    model.meshes = ["ParentMesh", "SameBoneMesh", "ChildMesh", "SiblingMesh"]
        .into_iter()
        .map(|name| {
            let mut mesh = W3DMesh::new(name.to_string());
            mesh.container_name = "VIS_HLOD".to_string();
            mesh
        })
        .collect();
    model
}

/// One exact supported HLOD tree for primary-turret control tests. Mesh
/// names deliberately differ from pivot names: only the source HLOD child
/// records and exact source `Turret`/`TurretPitch` pivot names may bind.
fn primary_turret_hlod_model() -> W3DModel {
    fn test_pivot(name: &str, parent_idx: u32, translation: [f32; 3]) -> W3dPivot {
        W3dPivot {
            name: name.to_string(),
            parent_idx,
            translation,
            euler_angles: [0.0; 3],
            rotation: [0.0, 0.0, 0.0, 1.0],
        }
    }

    let mut model = W3DModel::new("primary_turret_hlod".to_string());
    model.hierarchy = Some(W3dHierarchy {
        name: "TURRET_HIER".to_string(),
        pivots: vec![
            test_pivot("ROOT", u32::MAX, [0.0, 0.0, 0.0]),
            test_pivot("HULL_PIVOT", 0, [-4.0, 0.0, 0.0]),
            test_pivot("YAW_PIVOT", 0, [0.0, 10.0, 0.0]),
            test_pivot("PITCH_PIVOT", 2, [5.0, 0.0, 0.0]),
            test_pivot("MUZZLE_PIVOT", 3, [3.0, 0.0, 0.0]),
        ],
        pivot_fixups: Vec::new(),
    });
    model.hlods.push(W3dHlod {
        version: 0x0001_0000,
        name: "TURRET_HLOD".to_string(),
        hierarchy_name: "TURRET_HIER".to_string(),
        lods: vec![W3dHlodLod {
            max_screen_size: f32::MAX,
            subobjects: vec![
                W3dHlodSubObject {
                    name: "TURRET_HLOD.ChassisMesh".to_string(),
                    bone_index: 1,
                },
                W3dHlodSubObject {
                    name: "TURRET_HLOD.GunHousingMesh".to_string(),
                    bone_index: 2,
                },
                W3dHlodSubObject {
                    name: "TURRET_HLOD.BarrelMesh".to_string(),
                    bone_index: 3,
                },
                W3dHlodSubObject {
                    name: "TURRET_HLOD.FlashMesh".to_string(),
                    bone_index: 4,
                },
            ],
        }],
        aggregates: None,
        proxies: None,
        has_unrendered_aggregates: false,
        has_invalid_trailing_records: false,
    });
    model.meshes = ["ChassisMesh", "GunHousingMesh", "BarrelMesh", "FlashMesh"]
        .into_iter()
        .map(|name| {
            let mut mesh = W3DMesh::new(name.to_string());
            mesh.container_name = "TURRET_HLOD".to_string();
            mesh
        })
        .collect();
    // A selected source HAnim changes YAW_PIVOT's X translation at frame
    // one. The turret control must apply to that sampled pose and then
    // propagate through PITCH_PIVOT and MUZZLE_PIVOT, not to a separate
    // global hull matrix.
    model.animations.push(raw_animation("TURRET_POSE".to_string(), "TURRET_HIER".to_string(), 2, 30, vec![motion(2, 0, 0, 1, vec![0.0, 2.0])], Vec::new()));
    model
}

/// The exact turret fixture with one external C++ `AdditionalModels`
/// record attached to the recoil/barrel pivot. It lets the aggregate
/// projection prove that parent mesh and external child share one HTree
/// control sequence without involving a renderer or asset lookup.
fn primary_turret_hlod_model_with_barrel_aggregate() -> W3DModel {
    let mut model = primary_turret_hlod_model();
    model.hlods[0].aggregates = Some(W3dHlodAttachmentArray {
        max_screen_size: 0.0,
        subobjects: vec![W3dHlodSubObject {
            name: "EXTERNAL_BARREL_ATTACHMENT".to_string(),
            bone_index: 3,
        }],
    });
    model.hlods[0].has_unrendered_aggregates = true;
    model
}

/// An animation-only companion W3D, shaped like the raw HAnim files C++
/// loads on a `Get_HAnim(Hierarchy.Animation)` miss.
fn companion_animation_fixture(
    hierarchy_name: &str,
    animation_name: &str,
    first_x: f32,
    last_x: f32,
) -> Vec<u8> {
    let mut animation_header = Vec::with_capacity(44);
    animation_header.extend_from_slice(&W3D_CURRENT_HANIM_VERSION.to_le_bytes());
    animation_header.extend_from_slice(&fixed_name(animation_name, W3D_NAME_LEN));
    animation_header.extend_from_slice(&fixed_name(hierarchy_name, W3D_NAME_LEN));
    animation_header.extend_from_slice(&2u32.to_le_bytes());
    animation_header.extend_from_slice(&30u32.to_le_bytes());

    // X translation, pivot 1, frames [0, 1]. The companion contains no
    // geometry or hierarchy chunk; the geometry W3D supplies the HTree.
    let mut channel = Vec::with_capacity(20);
    channel.extend_from_slice(&0u16.to_le_bytes());
    channel.extend_from_slice(&1u16.to_le_bytes());
    channel.extend_from_slice(&1u16.to_le_bytes());
    channel.extend_from_slice(&0u16.to_le_bytes());
    channel.extend_from_slice(&1u16.to_le_bytes());
    channel.extend_from_slice(&0u16.to_le_bytes());
    channel.extend_from_slice(&first_x.to_le_bytes());
    channel.extend_from_slice(&last_x.to_le_bytes());
    chunk(
        W3D_CHUNK_ANIMATION,
        [
            chunk(W3D_CHUNK_ANIMATION_HEADER, animation_header, false),
            chunk(W3D_CHUNK_ANIMATION_CHANNEL, channel, false),
        ]
        .concat(),
        true,
    )
}

fn compressed_visibility_animation(bit_payload: Vec<u8>) -> anyhow::Result<W3dAnimation> {
    let mut header = Vec::new();
    header.extend_from_slice(&W3D_CURRENT_HANIM_VERSION.to_le_bytes());
    header.extend_from_slice(&fixed_name("VIS_CLIP", W3D_NAME_LEN));
    header.extend_from_slice(&fixed_name("VIS_HIER", W3D_NAME_LEN));
    header.extend_from_slice(&6u32.to_le_bytes());
    header.extend_from_slice(&30u16.to_le_bytes());
    header.extend_from_slice(&0u16.to_le_bytes());
    let payload = [
        chunk(W3D_CHUNK_COMPRESSED_ANIMATION_HEADER, header, false),
        chunk(W3D_CHUNK_COMPRESSED_BIT_CHANNEL, bit_payload, false),
    ].concat();
    W3DLoader::new().parse_compressed_animation_chunk(&payload)
}

fn compressed_visibility_payload(count: u32, pivot: u16, words: &[u32]) -> Vec<u8> {
    let mut payload = Vec::new();
    payload.extend_from_slice(&count.to_le_bytes());
    payload.extend_from_slice(&pivot.to_le_bytes());
    payload.push(0); // BIT_CHANNEL_VIS
    payload.push(1); // The C++ timecoded lookup uses key values, not DefaultVal.
    for word in words {
        payload.extend_from_slice(&word.to_le_bytes());
    }
    payload
}

mod canonical_compressed_fixture {
    include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../Libraries/Source/WWVegas/WW3D2/crates/ww3d-animation/tests/support/compressed_fixture.rs"));
}

fn canonical_compressed_model() -> W3DModel {
    let mut model = W3DModel::new("compressed_consumer".into());
    model.hierarchy = Some(W3dHierarchy {
        name: "TEST".into(), pivot_fixups: Vec::new(),
        pivots: [u32::MAX, 0].into_iter().enumerate().map(|(index, parent_idx)| W3dPivot {
            name: format!("PIVOT{index}"), parent_idx, translation: [0.0; 3],
            euler_angles: [0.0; 3], rotation: [0.0, 0.0, 0.0, 1.0],
        }).collect(),
    });
    model
}

/// One triangle mesh whose header carries `attributes`, followed by the given
/// prelit wrappers, each holding MATERIAL_PASS chunks with one shader id.
fn prelit_mesh(attributes: u32, wrappers: &[(u32, &[u32])]) -> Vec<u8> {
    let mut mesh_header = vec![0; 116];
    mesh_header[0..4].copy_from_slice(&0x0004_0002u32.to_le_bytes());
    mesh_header[4..8].copy_from_slice(&attributes.to_le_bytes());
    mesh_header[8..24].copy_from_slice(&fixed_name("PRELIT", W3D_NAME_LEN));
    mesh_header[40..44].copy_from_slice(&1u32.to_le_bytes());
    mesh_header[44..48].copy_from_slice(&3u32.to_le_bytes());
    let mut vertices = Vec::new();
    for value in [0.0f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0] {
        vertices.extend_from_slice(&value.to_le_bytes());
    }
    let mut triangle = Vec::new();
    for index in [0u32, 1, 2] {
        triangle.extend_from_slice(&index.to_le_bytes());
    }
    triangle.extend_from_slice(&[0u8; 20]);
    let mut payload = [
        chunk(W3D_CHUNK_MESH_HEADER, mesh_header, false),
        chunk(W3D_CHUNK_VERTICES, vertices, false),
        chunk(W3D_CHUNK_TRIANGLES, triangle, false),
    ]
    .concat();
    for (wrapper, shader_ids) in wrappers {
        let passes = shader_ids
            .iter()
            .map(|id| {
                chunk(
                    W3D_CHUNK_MATERIAL_PASS,
                    chunk(W3D_CHUNK_SHADER_IDS, id.to_le_bytes().to_vec(), false),
                    true,
                )
            })
            .collect::<Vec<_>>()
            .concat();
        payload.extend_from_slice(&chunk(*wrapper, passes, true));
    }
    chunk(W3D_CHUNK_MESH, payload, true)
}

fn loaded_pass_shaders(bytes: &[u8]) -> Vec<u32> {
    W3DLoader::new()
        .load_model_from_bytes(bytes, "prelit")
        .expect("prelit mesh parses")
        .meshes[0]
        .passes
        .iter()
        .map(|pass| pass.shader_id)
        .collect()
}

mod mesh_and_hierarchy;
mod hlod_and_turret_pose;
mod animation_binding;
mod visibility_and_compression;
mod materials_and_geometry;
