//! Obsolete W3D chunk IDs and legacy structs (ported from w3d_obsolete.h).

use crate::w3d_format::{W3D_NAME_LEN, W3dTexCoordStruct, W3dVectorStruct};

pub const W3D_CHUNK_MESH_HEADER: u32 = 0x00000001;
pub const W3D_CHUNK_TEXCOORDS: u32 = 0x00000005;
pub const W3D_CHUNK_VERTEX_COLORS: u32 = 0x0000000D;
pub const W3D_CHUNK_MATERIALS3: u32 = 0x00000015;
pub const W3D_CHUNK_MATERIAL3: u32 = 0x00000016;
pub const W3D_CHUNK_MATERIAL3_NAME: u32 = 0x00000017;
pub const W3D_CHUNK_MATERIAL3_INFO: u32 = 0x00000018;
pub const W3D_CHUNK_MATERIAL3_DC_MAP: u32 = 0x00000019;
pub const W3D_CHUNK_MAP3_FILENAME: u32 = 0x0000001A;
pub const W3D_CHUNK_MATERIAL3_SI_MAP: u32 = 0x0000001E;

pub const W3DMAPPING_UV: u16 = 0;
pub const W3DMAPPING_ENVIRONMENT: u16 = 1;

