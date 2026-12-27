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
