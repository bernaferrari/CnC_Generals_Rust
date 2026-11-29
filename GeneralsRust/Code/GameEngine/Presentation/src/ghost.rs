//! W3D-specific ghost object snapshot contracts.
//!
//! Frozen records handed from the logic-owned ghost layer to the client scene
//! boundary. Moved verbatim from `gamelogic::object::w3d_ghost_object` under
//! hq-z1ahpj.1; the ghost object and its manager remain in gamelogic.

use serde::{Deserialize, Serialize};

pub const INVALID_OBJECT_ID: u32 = u32::MAX;
pub const INVALID_DRAWABLE_ID: u32 = 0;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Matrix3x4 {
    pub rows: [[f32; 4]; 3],
}

impl Matrix3x4 {
    pub const IDENTITY: Self = Self {
        rows: [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
        ],
    };

    /// Reconstruct the structural affine row used by C++ Matrix3D.
    pub fn to_logic_matrix(self) -> glam::Mat4 {
        glam::Mat4::from_cols_array(&[
            self.rows[0][0],
            self.rows[1][0],
            self.rows[2][0],
            0.0,
            self.rows[0][1],
            self.rows[1][1],
            self.rows[2][1],
            0.0,
            self.rows[0][2],
            self.rows[1][2],
            self.rows[2][2],
            0.0,
            self.rows[0][3],
            self.rows[1][3],
            self.rows[2][3],
            1.0,
        ])
    }

    /// Copy the affine portion of the logic-side matrix without changing its
    /// row/column convention.  The active GameLogic `Matrix3D` is a glam
    /// `Mat4`; this adapter transposes its column-major storage into the
    /// row-major three-row payload used by the C++ ghost snapshot. It does
    /// not derive any mesh-local transform.
    pub fn from_logic_matrix(matrix: glam::Mat4) -> Self {
        let columns = matrix.to_cols_array_2d();
        Self {
            rows: [
                [columns[0][0], columns[1][0], columns[2][0], columns[3][0]],
                [columns[0][1], columns[1][1], columns[2][1], columns[3][1]],
                [columns[0][2], columns[1][2], columns[2][2], columns[3][2]],
            ],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RenderSubObjectSnapshot {
    pub name: String,
    pub visible: bool,
    /// C++ Get_Sub_Object(i)->Get_Transform: complete world matrix, not local.
    pub transform: Matrix3x4,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RenderObjectState {
    pub name: String,
    /// Original Get_ObjectScale metadata, serialized by the named ghost block.
    pub scale: f32,
    /// Runtime-only geometry/prototype scale. C++ Clone copies scaled mesh/
    /// HTree data independently while RenderObjClass resets ObjectScale to1.
    /// Loading recreates geometry with the saved metadata scale.
    pub geometry_scale: f32,
    pub color: u32,
    pub transform: Matrix3x4,
    pub sub_objects: Vec<RenderSubObjectSnapshot>,
    pub class_id: RenderObjectClass,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenderObjectClass {
    Mesh,
    HLod,
    Other,
}

// `W3DRenderObjectSnapshot` stays in gamelogic: it carries a `Snapshotable`
// impl (foreign trait — orphan rule), so `FrozenW3DGhostSnapshot` and
// `FrozenW3DGhostSceneEvent`, which embed it, stay there as well.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GhostSceneEvent {
    RemoveParentObject(u32),
    RestoreParentObject(u32),
    AddSnapshot {
        player_index: usize,
        snapshot: usize,
    },
    RemoveSnapshot {
        player_index: usize,
        snapshot: usize,
    },
}

/// Stable identity for one pooled W3D ghost. Vector positions are not identities:
/// the C++ manager inserts at the list head and recycles modules from a free list.
pub type W3DGhostSceneId = u64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct W3DGhostSnapshotKey {
    pub ghost_id: W3DGhostSceneId,
    pub player_index: usize,
    pub snapshot_index: usize,
}

/// Exact device-owned state required when PartitionData crosses into fog.
/// The partition layer accepts this payload but never derives it from a model
/// name or asset defaults.
#[derive(Debug, Clone, PartialEq)]
pub struct W3DGhostSnapshotCapture {
    /// Renderer-owned generation of the exact flushed W3DModelDraw handoff
    /// that produced this capture.  A value is required by the device-side
    /// final hook; logic-only fixtures may leave it absent until a renderer
    /// has matched the source to a committed submission.
    pub capture_window_generation: Option<u64>,
    pub drawable_effectively_hidden: bool,
    pub render_objects: Vec<RenderObjectState>,
    pub geometry: ParentGeometrySnapshot,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct W3DDrawableInfo {
    pub drawable_id: u32,
    pub flags: i32,
    pub shroud_status_object_id: u32,
}

impl Default for W3DDrawableInfo {
    fn default() -> Self {
        Self {
            drawable_id: INVALID_DRAWABLE_ID,
            flags: 0,
            shroud_status_object_id: INVALID_OBJECT_ID,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ParentGeometrySnapshot {
    pub geometry_type: u32,
    pub is_small: bool,
    pub major_radius: f32,
    pub minor_radius: f32,
    pub position: [f32; 3],
    pub angle: f32,
}
