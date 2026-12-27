use ww3d_core::W3DChunkType;

/// W3D stores the child flag in bit 31 of the little-endian payload size.
pub(crate) fn chunk(
    kind: W3DChunkType,
    has_sub_chunks: bool,
    payload: impl AsRef<[u8]>,
) -> Vec<u8> {
    let payload = payload.as_ref();
    let mut bytes = Vec::with_capacity(8 + payload.len());
    let sub_chunk_flag = if has_sub_chunks { 0x8000_0000 } else { 0 };
    bytes.extend_from_slice(&kind.as_u32().to_le_bytes());
    bytes.extend_from_slice(&(payload.len() as u32 | sub_chunk_flag).to_le_bytes());
    bytes.extend_from_slice(payload);
    bytes
}

fn fixed_name(name: &str) -> [u8; 16] {
    let mut bytes = [0; 16];
    bytes[..name.len()].copy_from_slice(name.as_bytes());
    bytes
}

/// W3dHierarchyStruct ends with the 3D center of the hierarchy.
pub(crate) fn hierarchy_header(name: &str, version: u32, count: u32) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(36);
    bytes.extend_from_slice(&version.to_le_bytes());
    bytes.extend_from_slice(&fixed_name(name));
    bytes.extend_from_slice(&count.to_le_bytes());
    bytes.extend_from_slice(&[0; 12]);
    bytes
}

/// W3dPivotStruct stores Euler angles before the XYZW quaternion.
pub(crate) fn pivot(name: &str, parent: i32, position: [f32; 3], rotation: [f32; 4]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(60);
    bytes.extend_from_slice(&fixed_name(name));
    bytes.extend_from_slice(&parent.to_le_bytes());
    for component in position.into_iter().chain([0.; 3]).chain(rotation) {
        bytes.extend_from_slice(&component.to_le_bytes());
    }
    bytes
}
