//! Apply `CAMERA_ALIGNED` / `CAMERA_ORIENTED` geometry flags from a W3D header.
//!
//! C++ `MeshGeometryClass` load (`meshgeometry.cpp:1552-1566`) sets ALIGNED /
//! ORIENTED from `W3D_MESH_FLAG_GEOMETRY_TYPE_*` when the header version is
//! at least 4.1.

use super::{MeshGeometryClass, MeshModelClass};
use ww3d_core::w3d_format::{W3D_MESH_FLAG_GEOMETRY_TYPE_CAMERA_ALIGNED, W3D_MESH_FLAG_GEOMETRY_TYPE_MASK, W3dMeshHeader3Struct};

pub fn mesh_is_camera_aligned(model: &MeshModelClass) -> bool {
    model.get_flag(MeshGeometryClass::ALIGNED)
}

pub fn mesh_is_camera_oriented(model: &MeshModelClass) -> bool {
    model.get_flag(MeshGeometryClass::ORIENTED)
}

pub fn mesh_is_billboard(model: &MeshModelClass) -> bool {
    mesh_is_camera_aligned(model) || mesh_is_camera_oriented(model)
}
