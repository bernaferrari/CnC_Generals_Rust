//! Mechanical split from `assets/models.rs`. No behavior change.
#![allow(dead_code, unused_imports)]
use super::prelude::*;
use super::w3d_anim::*;
use super::w3d_loader::*;
use super::w3d_loader_parse::*;
use super::w3d_mesh::*;
use super::w3d_mesh_build::*;
use super::w3d_model::*;
use super::*;

pub(super) const W3D_CHUNK_MESH: u32 = 0x00000000;
pub(super) const W3D_CHUNK_MESH_HEADER: u32 = 0x0000001F; // W3dMeshHeader3Struct
pub(super) const W3D_CHUNK_VERTICES: u32 = 0x00000002;
pub(super) const W3D_CHUNK_VERTEX_NORMALS: u32 = 0x00000003;
pub(super) const W3D_CHUNK_VERTEX_INFLUENCES: u32 = 0x0000000E;
/// `sizeof(W3dVertInfStruct)` in the original MSVC W3D loader: one u16
/// `BoneIdx` followed by six opaque padding bytes, once per mesh vertex.
pub(super) const W3D_VERTEX_INFLUENCE_RECORD_SIZE: usize = 8;
pub(super) const W3D_CHUNK_TRIANGLES: u32 = 0x00000020;
pub(super) const W3D_CHUNK_VERTEX_SHADE_INDICES: u32 = 0x00000022;
// w3d_file.h prelit material wrappers (mesh sub-chunks) and header flags.
pub(super) const W3D_CHUNK_PRELIT_UNLIT: u32 = 0x00000023;
pub(super) const W3D_CHUNK_PRELIT_VERTEX: u32 = 0x00000024;
pub(super) const W3D_CHUNK_PRELIT_LIGHTMAP_MULTI_PASS: u32 = 0x00000025;
pub(super) const W3D_CHUNK_PRELIT_LIGHTMAP_MULTI_TEXTURE: u32 = 0x00000026;
pub(super) const W3D_MESH_FLAG_PRELIT_MASK: u32 = 0x0F00_0000;
pub(super) const W3D_MESH_FLAG_PRELIT_VERTEX: u32 = 0x0200_0000;
pub(super) const W3D_MESH_FLAG_PRELIT_LIGHTMAP_MULTI_PASS: u32 = 0x0400_0000;
pub(super) const W3D_CHUNK_MATERIAL_INFO: u32 = 0x00000028;
pub(super) const W3D_CHUNK_SHADERS: u32 = 0x00000029;
pub(super) const W3D_CHUNK_VERTEX_MATERIALS: u32 = 0x0000002A;
pub(super) const W3D_CHUNK_VERTEX_MATERIAL: u32 = 0x0000002B;
pub(super) const W3D_CHUNK_VERTEX_MATERIAL_NAME: u32 = 0x0000002C;
pub(super) const W3D_CHUNK_VERTEX_MATERIAL_INFO: u32 = 0x0000002D;
pub(super) const W3D_CHUNK_VERTEX_MAPPER_ARGS0: u32 = 0x0000002E;
pub(super) const W3D_CHUNK_VERTEX_MAPPER_ARGS1: u32 = 0x0000002F;
// Obsolete v3 material chunks from w3d_obsolete.h (still used by shipped content).
pub(super) const W3D_CHUNK_MATERIALS3: u32 = 0x00000015;
pub(super) const W3D_CHUNK_MATERIAL3: u32 = 0x00000016;
pub(super) const W3D_CHUNK_MATERIAL3_NAME: u32 = 0x00000017;
pub(super) const W3D_CHUNK_MATERIAL3_INFO: u32 = 0x00000018;
pub(super) const W3D_CHUNK_MATERIAL3_DC_MAP: u32 = 0x00000019;
pub(super) const W3D_CHUNK_MAP3_FILENAME: u32 = 0x0000001A;
pub(super) const W3D_CHUNK_TEXTURES: u32 = 0x00000030; // FIXED: Was 0x32
pub(super) const W3D_CHUNK_TEXTURE: u32 = 0x00000031; // FIXED: Was 0x33
pub(super) const W3D_CHUNK_TEXTURE_NAME: u32 = 0x00000032; // FIXED: Was 0x34
pub(super) const W3D_CHUNK_TEXTURE_INFO: u32 = 0x00000033; // FIXED: Was 0x35
pub(super) const W3D_CHUNK_MATERIAL_PASS: u32 = 0x00000038;
pub(super) const W3D_CHUNK_VERTEX_MATERIAL_IDS: u32 = 0x00000039;
pub(super) const W3D_CHUNK_SHADER_IDS: u32 = 0x0000003A;
pub(super) const W3D_CHUNK_DCG: u32 = 0x0000003B;
pub(super) const W3D_CHUNK_DIG: u32 = 0x0000003C;
pub(super) const W3D_CHUNK_TEXTURE_STAGE: u32 = 0x00000048;
pub(super) const W3D_CHUNK_TEXTURE_IDS: u32 = 0x00000049; // NEW: Texture index array
pub(super) const W3D_CHUNK_STAGE_TEXCOORDS: u32 = 0x0000004A;
pub(super) const W3D_CHUNK_PER_FACE_TEXCOORD_IDS: u32 = 0x0000004B;

// Additional W3D chunks
pub(super) const W3D_CHUNK_VERTEX_COLORS: u32 = 0x00000008;
pub(super) const W3D_CHUNK_TEXCOORDS: u32 = 0x00000005;
pub(super) const W3D_CHUNK_HIERARCHY: u32 = 0x00000100;
pub(super) const W3D_CHUNK_ANIMATION: u32 = 0x00000200;
pub(super) const W3D_CHUNK_HMODEL: u32 = 0x00000300;
pub(super) const W3D_CHUNK_HMODEL_HEADER: u32 = 0x00000301;
pub(super) const W3D_CHUNK_HMODEL_NODE: u32 = 0x00000302;
pub(super) const W3D_CHUNK_HMODEL_COLLISION_NODE: u32 = 0x00000303;
pub(super) const W3D_CHUNK_HMODEL_SKIN_NODE: u32 = 0x00000304;
#[cfg(test)]
pub(super) const W3D_CHUNK_HMODEL_OBSOLETE_AUX_DATA: u32 = 0x00000305;
#[cfg(test)]
pub(super) const W3D_CHUNK_HMODEL_OBSOLETE_SHADOW_NODE: u32 = 0x00000306;
pub(super) const W3D_CHUNK_LODMODEL: u32 = 0x00000400;
pub(super) const W3D_CHUNK_LODMODEL_HEADER: u32 = 0x00000401;
pub(super) const W3D_CHUNK_LOD: u32 = 0x00000402;
pub(super) const W3D_CHUNK_COLLECTION: u32 = 0x00000420;
pub(super) const W3D_CHUNK_COLLECTION_HEADER: u32 = 0x00000421;
pub(super) const W3D_CHUNK_COLLECTION_OBJ_NAME: u32 = 0x00000422;
pub(super) const W3D_CHUNK_EMITTER: u32 = 0x00000500;
pub(super) const W3D_CHUNK_EMITTER_HEADER: u32 = 0x00000501;
pub(super) const W3D_CHUNK_EMITTER_INFO: u32 = 0x00000503;
pub(super) const W3D_CHUNK_EMITTER_INFOV2: u32 = 0x00000504;
pub(super) const W3D_CHUNK_AGGREGATE: u32 = 0x00000600;
pub(super) const W3D_CHUNK_AGGREGATE_HEADER: u32 = 0x00000601;
pub(super) const W3D_CHUNK_AGGREGATE_INFO: u32 = 0x00000602;
pub(super) const W3D_CHUNK_BOX: u32 = 0x00000740;
pub(super) const W3D_CHUNK_SPHERE: u32 = 0x00000741;
pub(super) const W3D_CHUNK_RING: u32 = 0x00000742;
pub(super) const W3D_CHUNK_NULL_OBJECT: u32 = 0x00000750;
pub(super) const W3D_CHUNK_DAZZLE: u32 = 0x00000900;
pub(super) const W3D_CHUNK_DAZZLE_NAME: u32 = 0x00000901;
pub(super) const W3D_CHUNK_DAZZLE_TYPENAME: u32 = 0x00000902;
pub(super) const W3D_CHUNK_POINTS: u32 = 0x00000440;
pub(super) const W3D_CHUNK_HLOD: u32 = 0x00000700;
pub(super) const W3D_CHUNK_HLOD_HEADER: u32 = 0x00000701;
pub(super) const W3D_CHUNK_HLOD_LOD_ARRAY: u32 = 0x00000702;
pub(super) const W3D_CHUNK_HLOD_SUB_OBJECT_ARRAY_HEADER: u32 = 0x00000703;
pub(super) const W3D_CHUNK_HLOD_SUB_OBJECT: u32 = 0x00000704;
pub(super) const W3D_CHUNK_HLOD_AGGREGATE_ARRAY: u32 = 0x00000705;
pub(super) const W3D_CHUNK_HLOD_PROXY_ARRAY: u32 = 0x00000706;

// Hierarchy sub-chunk types
pub(super) const W3D_CHUNK_HIERARCHY_HEADER: u32 = 0x00000101;
pub(super) const W3D_CHUNK_PIVOTS: u32 = 0x00000102;
pub(super) const W3D_CHUNK_PIVOT_FIXUPS: u32 = 0x00000103;

// Animation sub-chunk types
#[cfg(test)]
pub(super) const W3D_CHUNK_ANIMATION_HEADER: u32 = 0x00000201;
#[cfg(test)]
pub(super) const W3D_CHUNK_ANIMATION_CHANNEL: u32 = 0x00000202;
#[cfg(test)]
pub(super) const W3D_CHUNK_BIT_CHANNEL: u32 = 0x00000203;

// Compressed animation chunk types (timecoded and adaptive delta)
pub(super) const W3D_CHUNK_COMPRESSED_ANIMATION: u32 = 0x00000280;
#[cfg(test)]
pub(super) const W3D_CHUNK_COMPRESSED_ANIMATION_HEADER: u32 = 0x00000281;
pub(super) const W3D_CHUNK_COMPRESSED_ANIMATION_CHANNEL: u32 = 0x00000282;
pub(super) const W3D_CHUNK_COMPRESSED_BIT_CHANNEL: u32 = 0x00000283;

/// W3D fixed-length name size (matches C++ W3D_NAME_LEN = 16)
pub(super) const W3D_NAME_LEN: usize = 16;

/// C++ `W3D_MAKE_VERSION(3, 0)`.  WW3D introduced an explicit external
/// HTree root at this file-format boundary; older hierarchy/animation records
/// must be normalized by inserting and addressing that root during load.
pub(super) const W3D_HTREE_ROOT_VERSION: u32 = 3 << 16;

/// C++ `W3D_CURRENT_HTREE_VERSION` / `W3D_CURRENT_HANIM_VERSION`.  These are
/// used only by source-shaped modern fixtures; production parsing accepts any
/// version and applies the pre-3.0 compatibility rule above where required.
#[cfg(test)]
pub(super) const W3D_CURRENT_HTREE_VERSION: u32 = (4 << 16) | 1;
#[cfg(test)]
pub(super) const W3D_CURRENT_HANIM_VERSION: u32 = (4 << 16) | 1;

/// Bone pivot from W3D hierarchy chunk. C++ parity: W3dPivotStruct (w3d_file.h:1322)
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone)]
pub struct W3dPivot {
    pub name: String,
    pub parent_idx: u32, // 0xFFFFFFFF = root
    pub translation: [f32; 3],
    pub euler_angles: [f32; 3],
    pub rotation: [f32; 4], // Quaternion [x,y,z,w]
}

/// W3D hierarchy data. C++ parity: W3dHierarchyStruct + W3dPivotStruct array
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone)]
pub struct W3dHierarchy {
    pub name: String,
    pub pivots: Vec<W3dPivot>,
    pub pivot_fixups: Vec<[[f32; 3]; 4]>,
}

/// One source-authored rigid child reference from a W3D HLOD LOD array.
///
/// C++ `W3dHLodSubObjectStruct` stores the render-object identity and the HTree
/// pivot that owns it.  The pivot is authoritative; the mesh name alone is not.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct W3dHlodSubObject {
    pub name: String,
    pub bone_index: u32,
}

/// A single source-authored HLOD level.
///
/// `max_screen_size` is retained verbatim.  Main mirrors C++ construction by
/// selecting the minimum allowed level at a screen area of one pixel, but it
/// deliberately does not run C++'s normally per-view `Prepare_LOD` path: the
/// Generals RTS scene has that dynamic optimization disabled.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct W3dHlodLod {
    pub max_screen_size: f32,
    pub subobjects: Vec<W3dHlodSubObject>,
}

/// One source-authored HLOD attachment array.
///
/// C++ reuses `W3dHLodArrayHeaderStruct` and `W3dHLodSubObjectStruct` for
/// both aggregate render objects and non-rendering application proxies. Keep
/// the otherwise-unused header threshold intact rather than collapsing the
/// two array kinds into a generic boolean.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct W3dHlodAttachmentArray {
    pub max_screen_size: f32,
    pub subobjects: Vec<W3dHlodSubObject>,
}

/// One C++ `HLodClass::AdditionalModels` attachment resolved against the
/// current parent HTree pose.
///
/// `parent_transform` is in Main's render basis but remains local to the
/// parent model. A renderer must compose it with the parent's world transform
/// and draw the independently resolved child model; this type intentionally
/// does not flatten external aggregate geometry into the parent W3D file.
#[derive(Debug, Clone, PartialEq)]
pub struct W3dHlodAggregatePose {
    pub name: String,
    pub bone_index: u32,
    pub parent_transform: Mat4,
    pub visible: bool,
}

/// Bind-pose topology for one exact C++ `HLodPrototypeClass` definition.
///
/// A W3D file can register several independent `W3D_CHUNK_HLOD` records.
/// `HLodPrototypeClass::Create` constructs the definition selected by its
/// prototype token, not an inferred whole-file HLOD.  Preserve the two C++
/// render groups separately: the constructor-selected LOD children render
/// first, followed by `AdditionalModels` from the aggregate array.
///
/// Both vectors use [`W3dHlodAggregatePose`] because the render-object child
/// wire records have the same `name`/`bone_index` shape. Their ordering and
/// ownership remain distinct here so a caller cannot turn an aggregate into a
/// selected LOD child or borrow a different HLOD's hierarchy.
#[derive(Debug, Clone, PartialEq)]
pub struct W3dHlodPrototypeBindPose {
    pub selected_lod_children: Vec<W3dHlodAggregatePose>,
    pub additional_models: Vec<W3dHlodAggregatePose>,
}

/// Parsed W3D HLOD metadata.
///
/// HLOD aggregate and proxy arrays use the same source record shape as an LOD
/// array, but their semantics differ: aggregates are external render objects
/// attached to a parent HTree bone, while proxies are non-rendering
/// application-facing name/bone records.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct W3dHlod {
    pub version: u32,
    pub name: String,
    pub hierarchy_name: String,
    pub lods: Vec<W3dHlodLod>,
    pub aggregates: Option<W3dHlodAttachmentArray>,
    pub proxies: Option<W3dHlodAttachmentArray>,
    /// Whether this source HLOD still has external C++ `AdditionalModels` to
    /// resolve. The marker is presentation metadata only: C++ keeps the
    /// selected parent LOD visible while it independently creates or skips
    /// each aggregate render object. Empty aggregate arrays do not set it.
    pub has_unrendered_aggregates: bool,
    /// A malformed, repeated, or unknown trailing record makes this HLOD's
    /// authoritative source topology ambiguous. Keep its geometry disabled
    /// rather than guessing which partial array C++ happened to retain.
    pub has_invalid_trailing_records: bool,
}

/// The exact source connection kind stored in a C++ `W3D_CHUNK_HMODEL`.
///
/// `HModelDefClass` attaches all three kinds through `Create_Render_Obj`, but
/// a skin node needs its own HMODEL HTree palette at draw time.  Main retains
/// the distinction so the currently complete rigid path cannot accidentally
/// draw skinned geometry with an unrelated whole-file palette.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum W3dHmodelNodeKind {
    /// `W3D_CHUNK_NODE`: an ordinary rigid render object connection.
    Node,
    /// `W3D_CHUNK_COLLISION_NODE`: a collision render object connection.
    CollisionNode,
    /// `W3D_CHUNK_SKIN_NODE`: a skinned render object connection.
    SkinNode,
}

impl W3dHmodelNodeKind {
    pub(super) fn is_currently_rigid(self) -> bool {
        matches!(self, Self::Node | Self::CollisionNode)
    }
}

/// One C++ `HmdlNodeDefStruct` retained from an HMODEL definition.
///
/// `name` is already the exact `"<HModelName>.<RenderObjName>"` identity
/// assembled by `HModelDefClass::read_connection`; it is never a whole-file
/// fallback or a mesh-name suffix.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct W3dHmodelNode {
    pub name: String,
    pub bone_index: u32,
    pub kind: W3dHmodelNodeKind,
}

/// One source-space point retained from an HMODEL `W3D_CHUNK_POINTS` record.
///
/// `SnapPointsClass::Load_W3D` reads `W3dVectorStruct` records directly, so
/// this deliberately preserves the file's X/Y/Z basis. It is definition
/// metadata, not a render-basis vertex or an HMODEL child connection.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq)]
pub struct W3dHmodelSnapPoint {
    pub source_position: [f32; 3],
}

/// One exact C++ `HModelDefClass` source definition.
///
/// C++ creates an `HLodClass` with one LOD from this record and attaches each
/// node at its declared HTree pivot.  The definition is intentionally kept
/// separate from ordinary whole-file `W3DModel` mesh transforms.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct W3dHmodel {
    pub version: u32,
    pub name: String,
    pub hierarchy_name: String,
    pub nodes: Vec<W3dHmodelNode>,
    /// Immutable source metadata loaded by `HModelDefClass::Load_W3D` from
    /// its last `W3D_CHUNK_POINTS` record. C++ `HLodClass(HModelDefClass)`
    /// leaves its separate `SnapPoints` pointer null rather than copying this
    /// field, so this must not be exposed as active render-object ownership.
    pub source_snap_points: Vec<W3dHmodelSnapPoint>,
    /// A malformed header or node-count topology cannot safely be projected
    /// into a render tree.  Its prototype remains registered by exact name,
    /// but rendering and recursive prewarm fail closed.
    pub has_invalid_records: bool,
}

/// One rigid HMODEL node evaluated in its own default HTree pose.
///
/// The transform is local to the instantiated HMODEL.  The renderer composes
/// the parent render-object world transform before this pivot transform,
/// matching `HLodClass::Update_Sub_Object_Transforms`.
#[derive(Debug, Clone, PartialEq)]
pub struct W3dHmodelNodePose {
    pub name: String,
    pub bone_index: u32,
    pub parent_transform: Mat4,
}

/// One valid HMODEL `SKIN_NODE` connection bound to its owning HTree.
///
/// The connection's `bone_index` validates that the node belongs to the
/// HMODEL tree, but it is not an outer mesh transform. C++ skin deformation
/// reads every per-vertex bone from the container HTree; the caller must keep
/// the HMODEL attachment root separate from this local palette.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct W3dHmodelSkinNodeBinding {
    pub name: String,
    pub bone_index: u32,
}

/// One exact validated C++ `WeaponBarrelInfo`-shaped hierarchy binding.
///
/// These indices remain renderer-local source topology, not save data. The
/// saved client Drawable record identifies its source Draw state; a fresh
/// `W3DModel` must rebuild and validate these indices before it can restore a
/// recoil phase against a newly loaded asset.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct W3dWeaponBarrelBinding {
    /// C++ `m_fxBone`; a later numbered muzzle may reuse the previous exact
    /// FX pivot when its own indexed FX base is absent.
    pub fire_fx_pivot_index: Option<u32>,
    /// C++ `m_recoilBone`.
    pub recoil_pivot_index: Option<u32>,
    /// C++ `m_muzzleFlashBone`.
    pub muzzle_flash_pivot_index: Option<u32>,
    /// C++ `m_projectileOffsetMtx` source pivot, represented as its exact
    /// pristine HTree index until a future projectile-offset path needs the
    /// matrix itself.
    pub launch_pivot_index: Option<u32>,
}

impl W3dWeaponBarrelBinding {
    /// C++ starts visual recoil only when this barrel has a real recoil bone
    /// or muzzle flash. Fire/launch-only bindings still count as a concrete
    /// weapon barrel but must not invent recoil motion.
    pub fn has_recoil_or_muzzle(self) -> bool {
        self.recoil_pivot_index.is_some() || self.muzzle_flash_pivot_index.is_some()
    }

    pub(super) fn has_any_binding(self) -> bool {
        self.fire_fx_pivot_index.is_some()
            || self.recoil_pivot_index.is_some()
            || self.muzzle_flash_pivot_index.is_some()
            || self.launch_pivot_index.is_some()
    }
}

/// All exact W3DModelDraw barrel bindings for one currently selected Draw
/// state. The fixed three slots match C++ `WEAPONSLOT_COUNT`; each vector is
/// the ordered C++ `m_weaponBarrelInfoVec[slot]` result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct W3dWeaponBarrelTopology {
    pub slots: [Vec<W3dWeaponBarrelBinding>; 3],
}

impl W3dWeaponBarrelTopology {
    pub fn slot(&self, slot: u8) -> Option<&[W3dWeaponBarrelBinding]> {
        self.slots.get(usize::from(slot)).map(Vec::as_slice)
    }

    /// A count is meaningful only for a concrete retained C++ slot. It is
    /// capped at `u8` because the active host barrel cursor has that source
    /// width; W3DModelDraw itself scans at most 99 numbered entries.
    pub fn barrel_count(&self, slot: u8) -> Option<u8> {
        self.slot(slot)
            .and_then(|barrels| u8::try_from(barrels.len()).ok())
            .filter(|count| *count > 0)
    }
}

/// One renderer-local control reconstructed from a validated
/// [`W3dWeaponBarrelTopology`] record.  It deliberately carries only pristine
/// HTree pivot indices and already-evolved recoil state; authored names,
/// template names, and gameplay weapon identities remain outside the mesh
/// transform path.
///
/// The control vector is ordered by C++ weapon slot then barrel.  When a
/// malformed source aliases two controls to one pivot, later controls replace
/// earlier ones just like sequential `Control_Bone` calls in
/// `W3DModelDraw::handleClientRecoil`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct W3dWeaponVisualControl {
    pub recoil_pivot_index: Option<u32>,
    pub recoil_shift: f32,
    pub muzzle_flash_pivot_index: Option<u32>,
    /// C++ samples muzzle visibility from `RECOIL_START` before advancing recoil.
    pub muzzle_flash_visible: bool,
}

#[derive(Debug)]
pub(super) struct W3dChunkRef<'a> {
    pub(super) chunk_type: u32,
    pub(super) is_container: bool,
    pub(super) data: &'a [u8],
    /// The bounds reader consumes the original header as well as the payload.
    pub(super) encoded: &'a [u8],
}

/// Decode one bounded ChunkLoadClass record. A partial header has no type.
/// An incomplete payload retains its header for the caller's error policy.
fn read_chunk(
    data: &[u8],
) -> Option<Result<W3dChunkRef<'_>, ww3d_assets::chunk_reader::ChunkHeader>> {
    let (&[a, b, c, d, e, f, g, h], _) = data.split_first_chunk::<8>()?;
    let header = ww3d_assets::chunk_reader::ChunkHeader {
        chunk_type: u32::from_le_bytes([a, b, c, d]),
        chunk_size: u32::from_le_bytes([e, f, g, h]),
    };
    let encoded = data.get(..8 + header.actual_size() as usize);
    Some(
        encoded
            .map(|bytes| W3dChunkRef {
                chunk_type: header.chunk_type,
                is_container: header.chunk_size & 0x8000_0000 != 0,
                data: &bytes[8..],
                encoded: bytes,
            })
            .ok_or(header),
    )
}

/// A malformed trailing record ends the legacy walk after the valid prefix.
pub(super) fn checked_chunks(
    mut data: &[u8],
) -> impl Iterator<Item = Result<W3dChunkRef<'_>, ww3d_assets::chunk_reader::ChunkHeader>> {
    std::iter::from_fn(move || {
        let result = read_chunk(data)?;
        data = match &result {
            Ok(chunk) => &data[chunk.encoded.len()..],
            Err(_) => &[],
        };
        Some(result)
    })
}

pub(super) fn sub_chunks(data: &[u8]) -> impl Iterator<Item = W3dChunkRef<'_>> {
    checked_chunks(data).map_while(Result::ok)
}

/// HLOD and HMODEL bindings require exact boundaries. Report malformed
/// trailing records and advance the cursor only on success.
pub(super) fn next_w3d_chunk<'a>(
    data: &'a [u8],
    offset: &mut usize,
    context: &str,
) -> Result<Option<W3dChunkRef<'a>>> {
    if *offset == data.len() {
        return Ok(None);
    }
    let result = data.get(*offset..).and_then(read_chunk).ok_or_else(|| {
        anyhow!(
            "{context} has {} trailing bytes without a chunk header",
            data.len().saturating_sub(*offset)
        )
    })?;
    let chunk = result.map_err(|header| {
        let end = *offset as u64 + 8 + u64::from(header.actual_size());
        anyhow!(
            "{context} chunk 0x{:08X} extends past its container: {end} > {}",
            header.chunk_type,
            data.len()
        )
    })?;
    *offset += chunk.encoded.len();
    Ok(Some(chunk))
}

/// Match `HModelDefClass::Load_W3D`'s `strncpy(..., W3D_NAME_LEN)` followed
/// by an unconditional `buffer[W3D_NAME_LEN - 1] = 0`. HMODEL header names
/// therefore retain at most fifteen source bytes even when a malformed fixed
/// field lacks a terminator; using the generic sixteen-byte W3D helper here
/// would create a prototype name C++ never registers.
pub(super) fn hmodel_cxx_header_name(bytes: &[u8]) -> String {
    let capped_len = bytes.len().min(W3D_NAME_LEN.saturating_sub(1));
    w3d_string_from_bytes(&bytes[..capped_len])
}

/// W3D animation data. C++ parity: W3dAnimHeaderStruct + channels.
///
/// The channels themselves are owned by `ww3d-animation`; Main keeps only
/// the header fields its draw bindings match on.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone)]
pub struct W3dAnimation {
    pub name: String,
    pub hierarchy_name: String,
    pub num_frames: u32,
    pub frame_rate: u32,
    pub motion: W3dAnimationMotion,
}

/// Which source animation class owns the channels; each keeps its own
/// sampling semantics.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone)]
pub enum W3dAnimationMotion {
    /// `HRawAnimClass`, sampled by Generals' specialized integer-frame
    /// `HTreeClass::Anim_Update(HRawAnimClass*)`.
    Raw(ww3d_animation::HRawAnimClass),
    /// `HCompressedAnimClass`, sampled by the generic interpolated update.
    Compressed(ww3d_animation::HCompressedAnimClass),
}

impl W3dAnimation {
    pub(crate) fn pose_sample_key(&self, frame: f32) -> Option<u32> {
        match &self.motion {
            W3dAnimationMotion::Raw(raw) => raw_frame_index(raw, frame).map(|i| i as u32),
            W3dAnimationMotion::Compressed(_) => Some(frame.to_bits()),
        }
    }

    /// Header fields come from the canonical raw owner.
    pub fn raw(raw: ww3d_animation::HRawAnimClass) -> Self {
        Self {
            name: raw.get_name().to_string(),
            hierarchy_name: raw.get_hierarchy_name().to_string(),
            num_frames: raw.get_num_frames(),
            frame_rate: raw.get_frame_rate(),
            motion: W3dAnimationMotion::Raw(raw),
        }
    }

    /// `frame_rate` is the authored header integer.
    pub fn compressed(compressed: ww3d_animation::HCompressedAnimClass, frame_rate: u32) -> Self {
        Self {
            name: compressed.get_name().to_string(),
            hierarchy_name: compressed.get_hname().to_string(),
            num_frames: compressed.get_num_frames(),
            frame_rate,
            motion: W3dAnimationMotion::Compressed(compressed),
        }
    }

    /// Match the name by which C++ `HAnimManagerClass` registers raw W3D
    /// motions: `<HierarchyName>.<AnimationName>`.  A Draw state carries this
    /// qualified identity, so accepting either half independently would turn a
    /// missing motion into an unrelated animation.
    #[inline]
    pub fn matches_draw_identity(&self, identity: &str) -> bool {
        let expected_hierarchy = self.hierarchy_name.as_bytes();
        let expected_animation = self.name.as_bytes();
        let candidate = identity.as_bytes();
        let h_len = expected_hierarchy.len();
        let a_len = expected_animation.len();
        if h_len > 0
            && a_len > 0
            && !candidate.is_empty()
            && h_len
                .checked_add(a_len)
                .is_some_and(|sum| sum == candidate.len() - 1)
            && candidate[h_len] == b'.'
            && is_definitely_non_whitespace(candidate[0])
            && is_definitely_non_whitespace(candidate[h_len - 1])
            && is_definitely_non_whitespace(candidate[h_len + 1])
            && is_definitely_non_whitespace(candidate[candidate.len() - 1])
        {
            return match_w3d_identity_part(expected_hierarchy, &candidate[..h_len], true)
                && match_w3d_identity_part(expected_animation, &candidate[h_len + 1..], false);
        }
        let Some((hierarchy, animation)) = split_w3d_draw_animation_identity(identity) else {
            return false;
        };
        expected_hierarchy.len() == hierarchy.len()
            && expected_animation.len() == animation.len()
            && expected_hierarchy.eq_ignore_ascii_case(hierarchy.as_bytes())
            && expected_animation.eq_ignore_ascii_case(animation.as_bytes())
    }

    /// Return the source HTree visibility for one pivot, or `None` when the
    /// query frame cannot be sampled.
    pub(super) fn visibility_for_pivot(&self, pivot: usize, frame: f32) -> Option<bool> {
        // `HTreeClass::{Base,Anim}_Update` overwrites pivot zero with the
        // external RenderObj root and forces it visible before it considers
        // any source HAnim data.  Its W3D visibility channel therefore cannot
        // hide the object root.
        if pivot == 0 {
            return Some(true);
        }
        match &self.motion {
            W3dAnimationMotion::Compressed(compressed) => {
                if !frame.is_finite() || frame < 0.0 || self.num_frames == 0 {
                    return None;
                }
                let frame = frame.min((self.num_frames - 1) as f32);
                Some(compressed.get_visibility(pivot, frame))
            }
            W3dAnimationMotion::Raw(raw) => {
                Some(raw.raw_pivot_pose(pivot, raw_frame_index(raw, frame)?).visible)
            }
        }
    }
}

/// Generals routes raw W3D HAnims through its specialized
/// `HTreeClass::Anim_Update(HRawAnimClass*, frame)`; the canonical owner
/// chooses its integer frame. Main fails closed on a non-finite query or a
/// zero-frame animation instead of sampling the x87 indefinite integer.
pub(super) fn raw_frame_index(raw: &ww3d_animation::HRawAnimClass, frame: f32) -> Option<i32> {
    (frame.is_finite() && raw.get_num_frames() != 0).then(|| raw.raw_frame_index(frame))
}

/// Split the qualified raw-animation name C++ hands to
/// `WW3DAssetManager::Get_HAnim`.
///
/// The C++ fallback takes the substring after the *first* dot and appends
/// `.w3d`; the portion before that dot remains the exact hierarchy identity.
/// Do not accept a path here: Draw `Animation` is an HAnim identity, not an
/// archive filename escape hatch.
#[inline]
fn is_definitely_non_whitespace(byte: u8) -> bool {
    // 0x21..=0x7F excludes all ASCII whitespace (0x09..=0x0D, 0x20) and non-ASCII bytes.
    byte.wrapping_sub(0x21) < 0x5F
}

#[inline]
fn trim_w3d_identity(value: &str) -> &str {
    let bytes = value.as_bytes();
    if let (Some(&first), Some(&last)) = (bytes.first(), bytes.last()) {
        if is_definitely_non_whitespace(first) && is_definitely_non_whitespace(last) {
            return value;
        }
    } else {
        return value;
    }
    value.trim()
}

#[inline]
fn is_invalid_w3d_identity_part(part: &str) -> bool {
    part.is_empty()
        || (part.len() == 4 && part.eq_ignore_ascii_case("none"))
        || part.as_bytes().iter().any(|&b| b == b'/' || b == b'\\')
}

#[inline]
fn match_w3d_identity_part(expected: &[u8], candidate: &[u8], reject_dot: bool) -> bool {
    if expected.is_empty() || expected.len() != candidate.len() {
        return false;
    }
    if expected.len() == 4 && candidate.eq_ignore_ascii_case(b"none") {
        return false;
    }
    expected.iter().zip(candidate.iter()).all(|(&e, &c)| {
        c != b'/' && c != b'\\' && (!reject_dot || c != b'.') && e.eq_ignore_ascii_case(&c)
    })
}

pub(crate) fn split_w3d_draw_animation_identity(identity: &str) -> Option<(&str, &str)> {
    let identity = trim_w3d_identity(identity);
    let (hierarchy, animation) = identity.split_once('.')?;
    let hierarchy = trim_w3d_identity(hierarchy);
    let animation = trim_w3d_identity(animation);
    if is_invalid_w3d_identity_part(hierarchy) || is_invalid_w3d_identity_part(animation) {
        return None;
    }
    Some((hierarchy, animation))
}

/// A frozen `W3DModelDraw` animation selection carried from collection through
/// the final GPU palette upload.
///
/// C++ keeps model geometry and `HAnimClass` assets separate: on a miss,
/// `WW3DAssetManager::Get_HAnim` derives an exact companion `Animation.w3d`
/// file from `Hierarchy.Animation`.  Main therefore must not reduce a selected
/// companion to an index into the geometry file's local animation array.
#[derive(Debug, Clone)]
pub enum W3dAnimationBinding {
    /// A motion authored in the geometry W3D itself.
    Local { index: usize },
    /// A motion loaded from the exact companion W3D named by the frozen Draw
    /// identity.  The shared clip stays render-only and is not merged into the
    /// geometry model or selected through filename-family heuristics.
    Companion {
        identity: String,
        animation: Arc<W3dAnimation>,
    },
}

/// Stable state key for one selected W3D motion.  Animation playback state
/// needs identity equality without comparing raw floating-point channel data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum W3dAnimationBindingKey {
    Local(usize),
    Companion(String),
}

impl W3dAnimationBinding {
    pub fn local(index: usize) -> Self {
        Self::Local { index }
    }

    pub fn companion(identity: impl Into<String>, animation: Arc<W3dAnimation>) -> Self {
        Self::Companion {
            identity: identity.into(),
            animation,
        }
    }

    pub fn state_key(&self) -> W3dAnimationBindingKey {
        match self {
            Self::Local { index } => W3dAnimationBindingKey::Local(*index),
            Self::Companion { identity, .. } => {
                W3dAnimationBindingKey::Companion(identity.to_ascii_lowercase())
            }
        }
    }

    /// Same key as the actual HAnim sampler. Only raw channels sample
    /// integer frames. Compressed clips retain all fractional frame bits.
    pub(crate) fn pose_sample_key(&self, model: &W3DModel, frame: f32) -> Option<u32> {
        self.animation(model)?.pose_sample_key(frame)
    }

    /// Only HRawAnim has an integer frame lattice. Compressed channels
    /// must keep the original fractional timing and interpolation.
    pub(crate) fn raw_frame_count(&self, model: &W3DModel) -> Option<u32> {
        let anim = self.animation(model)?;
        matches!(anim.motion, W3dAnimationMotion::Raw(_)).then_some(anim.num_frames)
    }

    pub(super) fn animation<'a>(&'a self, model: &'a W3DModel) -> Option<&'a W3dAnimation> {
        match self {
            Self::Local { index } => model.animations.get(*index),
            Self::Companion { animation, .. } => Some(animation.as_ref()),
        }
    }
}

#[derive(Debug, Default)]
pub(super) struct ParsedTextureStage {
    pub(super) texture_ids: Vec<u32>,
    pub(super) texcoords: Vec<[f32; 2]>,
    pub(super) per_face_texcoord_ids: Vec<[u32; 3]>,
}

#[derive(Debug, Default)]
pub(super) struct ParsedMaterialPass {
    pub(super) stage_texture_ids: Vec<Vec<u32>>,
    pub(super) stage_texcoords: Vec<Vec<[f32; 2]>>,
    pub(super) stage_per_face_texcoord_ids: Vec<Vec<[u32; 3]>>,
    pub(super) vertex_material_ids: Vec<u32>,
    pub(super) shader_ids: Vec<u32>,
    pub(super) dcg_colors: Vec<W3dRGBAStruct>,
    pub(super) dig_colors: Vec<W3dRGBAStruct>,
}

/// Fixture builders over the canonical `ww3d-animation` channel owner.
#[cfg(test)]
pub(crate) mod test_animation {
    use super::W3dAnimation;
    use ww3d_animation::{AnimChannelKind, BitChannelClass, HRawAnimClass, MotionChannelClass};

    /// A raw `W3dAnimChannelStruct` with source `Flags`.
    pub(crate) fn motion(pivot: u32, flags: u16, first: u16, last: u16, data: Vec<f32>) -> MotionChannelClass {
        let kind = AnimChannelKind::from_flags(flags).expect("installed raw channel kind");
        MotionChannelClass::try_new(pivot, kind, first, last, data).expect("valid raw channel")
    }

    /// A raw `BIT_CHANNEL_VIS` channel.
    pub(crate) fn visibility(pivot: u32, default_val: u8, first: u16, last: u16, bits: Vec<u8>) -> BitChannelClass {
        BitChannelClass::try_new(pivot, default_val, first, last, bits).expect("valid raw bit channel")
    }

    pub(crate) fn raw_animation(
        name: impl AsRef<str>,
        hierarchy: impl AsRef<str>,
        num_frames: u32,
        frame_rate: u32,
        motions: Vec<MotionChannelClass>,
        bits: Vec<BitChannelClass>,
    ) -> W3dAnimation {
        let mut raw = HRawAnimClass::new(name.as_ref(), hierarchy.as_ref(), num_frames, frame_rate);
        motions.into_iter().for_each(|channel| raw.add_channel(channel));
        bits.into_iter().for_each(|channel| raw.add_bit_channel(channel));
        W3dAnimation::raw(raw)
    }
}

#[cfg(test)]
mod draw_identity_tests {
    use super::test_animation::raw_animation;
    use super::split_w3d_draw_animation_identity;

    #[test]
    fn matches_draw_identity_handles_case_dots_whitespace_and_invalid_tokens() {
        let anim = raw_animation("AIRngr_ATB", "AIRngr_SKL", 1, 30, Vec::new(), Vec::new());
        assert!(anim.matches_draw_identity("AIRngr_SKL.AIRngr_ATB"));
        assert!(anim.matches_draw_identity("airngr_skl.airngr_atb"));
        assert!(anim.matches_draw_identity("  AIRNGR_SKL . airngr_atb \t"));
        assert!(anim.matches_draw_identity("\u{00A0}AIRngr_SKL.\x0BAIRngr_ATB\u{00A0}"));
        assert!(!anim.matches_draw_identity("AIRngr_SKL.AIRngr_ATD"));
        assert!(!anim.matches_draw_identity("AIRngr_SKL"));
        assert!(!anim.matches_draw_identity(""));
        assert!(!anim.matches_draw_identity("."));
        assert!(!anim.matches_draw_identity("AIRngr_SKL."));
        assert!(!anim.matches_draw_identity(".AIRngr_ATB"));

        let dotted_anim = raw_animation("EXT.PART2", "VIS_HIER", 1, 30, Vec::new(), Vec::new());
        assert!(dotted_anim.matches_draw_identity("vis_hier.ext.part2"));
        assert_eq!(
            split_w3d_draw_animation_identity("vis_hier.ext.part2"),
            Some(("vis_hier", "ext.part2"))
        );

        let dotted_hier = raw_animation("EXT", "VIS.HIER", 1, 30, Vec::new(), Vec::new());
        assert!(!dotted_hier.matches_draw_identity("VIS.HIER.EXT"));
        assert!(!dotted_hier.matches_draw_identity("vis.hier.ext"));

        let padded_hier = raw_animation("EXT", "VIS ", 1, 30, Vec::new(), Vec::new());
        assert!(!padded_hier.matches_draw_identity("VIS .EXT"));
        let padded_lead = raw_animation("EXT", " VIS", 1, 30, Vec::new(), Vec::new());
        assert!(!padded_lead.matches_draw_identity(" VIS.EXT"));

        let none_hier = raw_animation("EXT", "none", 1, 30, Vec::new(), Vec::new());
        assert!(!none_hier.matches_draw_identity("NONE.EXT"));
        let none_anim = raw_animation("None", "HIER", 1, 30, Vec::new(), Vec::new());
        assert!(!none_anim.matches_draw_identity("HIER.none"));

        let slash_hier = raw_animation("EXT", "A/B", 1, 30, Vec::new(), Vec::new());
        assert!(!slash_hier.matches_draw_identity("A/B.EXT"));
        let slash_anim = raw_animation("A\\B", "HIER", 1, 30, Vec::new(), Vec::new());
        assert!(!slash_anim.matches_draw_identity("HIER.a\\b"));

        let empty_hier = raw_animation("EXT", "", 1, 30, Vec::new(), Vec::new());
        assert!(!empty_hier.matches_draw_identity(".EXT"));
        let unicode_anim = raw_animation("café", "Hİ", 1, 30, Vec::new(), Vec::new());
        assert!(unicode_anim.matches_draw_identity("Hİ.CAFé"));
        assert!(!unicode_anim.matches_draw_identity("Hİ.CAFE"));
    }
}
