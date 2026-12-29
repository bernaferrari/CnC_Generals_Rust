//! glTF geometry plus a versioned Generals payload. The vertex and index
//! streams are ordinary accessors and never duplicated in the extension.
//! The extension preserves multi-pass materials, joint-local binding,
//! visibility channels and compressed animation semantics without W3D bytes.
use super::{W3DMesh, W3DModel, W3DVertex, W3dAnimation};
use crate::assets::textures::RawTexture;
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::io::Read;

pub(super) const LIMIT: usize = 128 << 20;
const STRIDE: usize = std::mem::size_of::<W3DVertex>();
const _: () = assert!(STRIDE == 48);

pub(crate) trait Record: Serialize + DeserializeOwned {
    fn meshes(&self) -> &[W3DMesh] {
        &[]
    }
    fn meshes_mut(&mut self) -> &mut [W3DMesh] {
        &mut []
    }
}
impl Record for W3DModel {
    fn meshes(&self) -> &[W3DMesh] {
        &self.meshes
    }
    fn meshes_mut(&mut self) -> &mut [W3DMesh] {
        &mut self.meshes
    }
}
impl Record for W3dAnimation {}
impl Record for RawTexture {}

pub(super) fn encode<T: Record>(record: &T, key: &str, stamp: &str) -> Option<Vec<u8>> {
    let metadata = rmp_serde::to_vec(record).ok()?;
    if metadata.len() > LIMIT {
        return None;
    }
    let mut bin = zstd::bulk::compress(&metadata, 1).ok()?;
    let mut views = vec![json!({"buffer":0,"byteLength":bin.len()})];
    bin.resize(bin.len().next_multiple_of(4), 0);
    let mut accessors = Vec::new();
    let mut nodes = Vec::new();
    let mut meshes = Vec::new();
    for mesh in record.meshes() {
        let n = mesh.vertices.len();
        let count = mesh.indices.len();
        let start = bin.len();
        let vertices: &[u8] = bytemuck::cast_slice(&mesh.vertices);
        let indices: &[u8] = bytemuck::cast_slice(&mesh.indices);
        if n == 0
            || count == 0
            || count % 3 != 0
            || start + vertices.len() + indices.len() > LIMIT
            || mesh.indices.iter().any(|&i| i as usize >= n)
            || bytemuck::cast_slice::<_, f32>(&mesh.vertices)
                .iter()
                .any(|v| !v.is_finite())
        {
            return None;
        }
        let mut lo = mesh.vertices[0].position;
        let mut hi = lo;
        for v in &mesh.vertices {
            for j in 0..3 {
                lo[j] = lo[j].min(v.position[j]);
                hi[j] = hi[j].max(v.position[j]);
            }
        }
        let view = views.len();
        let a = accessors.len();
        views.push(json!({"buffer":0,"byteOffset":start,"byteLength":vertices.len(),"byteStride":STRIDE,"target":34962}));
        views.push(json!({"buffer":0,"byteOffset":start+vertices.len(),"byteLength":indices.len(),"target":34963}));
        bin.extend_from_slice(vertices);
        bin.extend_from_slice(indices);
        accessors.push(json!({"bufferView":view,"componentType":5126,"type":"VEC3","count":n,"min":lo,"max":hi}));
        for (offset, kind) in [(12, "VEC3"), (24, "VEC2"), (32, "VEC4")] {
            accessors.push(json!({"bufferView":view,"byteOffset":offset,"componentType":5126,"type":kind,"count":n}));
        }
        accessors
            .push(json!({"bufferView":view+1,"componentType":5125,"type":"SCALAR","count":count}));
        nodes.push(json!({"mesh":meshes.len(),"name":mesh.name}));
        meshes.push(json!({"primitives":[{"attributes":{"POSITION":a,"NORMAL":a+1,"TEXCOORD_0":a+2,"COLOR_0":a+3},"indices":a+4}]}));
    }
    let mut doc = json!({
        "asset":{"version":"2.0","generator":"Generals actor library"},
        "extensionsUsed":["GENERALS_actor"],
        "extensions":{"GENERALS_actor":{"version":2,"key":key,"source":stamp,"bufferView":0,"encoding":"msgpack+zstd"}},
        "buffers":[{"byteLength":bin.len()}],"bufferViews":views
    });
    if !nodes.is_empty() {
        doc["scene"] = json!(0);
        doc["scenes"] = json!([{"nodes":(0..nodes.len()).collect::<Vec<_>>()}]);
        doc["nodes"] = Value::Array(nodes);
        doc["accessors"] = Value::Array(accessors);
        doc["meshes"] = Value::Array(meshes);
    }
    let mut json = serde_json::to_vec(&doc).ok()?;
    json.resize(json.len().next_multiple_of(4), b' ');
    let len = bin.len();
    // glTF readers skip unknown chunks. Cover the JSON and binary together
    // so a torn or edited cache entry can never partially override the source.
    let total = 28 + json.len() + len + 12;
    if total > LIMIT {
        return None;
    }
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(b"glTF\x02\0\0\0");
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&(json.len() as u32).to_le_bytes());
    out.extend_from_slice(b"JSON");
    out.extend_from_slice(&json);
    out.extend_from_slice(&(len as u32).to_le_bytes());
    out.extend_from_slice(b"BIN\0");
    out.extend_from_slice(&bin);
    let crc = crc32fast::hash(&out);
    out.extend_from_slice(b"\x04\0\0\0GCRC");
    out.extend_from_slice(&crc.to_le_bytes());
    Some(out)
}
pub(super) fn decode<T: Record>(bytes: &[u8], key: &str, stamp: Option<&str>) -> Option<T> {
    let word = |i: usize| Some(u32::from_le_bytes(bytes.get(i..i + 4)?.try_into().ok()?) as usize);
    let end = bytes.len().checked_sub(12)?;
    if bytes.len() > LIMIT
        || bytes.get(..8)? != b"glTF\x02\0\0\0"
        || word(8)? != bytes.len()
        || bytes.get(16..20)? != b"JSON"
        || bytes.get(end..end + 8)? != b"\x04\0\0\0GCRC"
        || word(end + 8)? != crc32fast::hash(&bytes[..end]) as usize
    {
        return None;
    }
    let j = 20usize.checked_add(word(12)?)?;
    if j > end || j % 4 != 0 || bytes.get(j + 4..j + 8)? != b"BIN\0" {
        return None;
    }
    let json: serde_json::Value = serde_json::from_slice(bytes.get(20..j)?).ok()?;
    let bin = bytes.get(j + 8..end)?;
    let ext = &json["extensions"]["GENERALS_actor"];
    if ext["version"] != 2
        || ext["key"] != key
        || stamp.is_some_and(|s| ext["source"] != s)
        || bin.len() != word(j)?
    {
        return None;
    }
    let views = json["bufferViews"].as_array()?;
    let view = |idx: usize| {
        let v = views.get(idx)?;
        let offset = if idx == 0 {
            0
        } else {
            usize::try_from(v["byteOffset"].as_u64()?).ok()?
        };
        let size = usize::try_from(v["byteLength"].as_u64()?).ok()?;
        bin.get(offset..offset.checked_add(size)?)
    };
    let mut data = Vec::new();
    zstd::stream::Decoder::new(view(0)?)
        .ok()?
        .take(LIMIT as u64 + 1)
        .read_to_end(&mut data)
        .ok()?;
    if data.len() > LIMIT {
        return None;
    }
    let mut record: T = rmp_serde::from_slice(&data).ok()?;
    if views.len() != 1 + 2 * record.meshes().len() {
        return None;
    }
    let mut remaining = bin.len();
    for (idx, mesh) in record.meshes_mut().iter_mut().enumerate() {
        let v = view(1 + idx * 2)?;
        let i = view(2 + idx * 2)?;
        remaining = remaining.checked_sub(v.len() + i.len())?;
        if v.is_empty() || v.len() % STRIDE != 0 || i.is_empty() || i.len() % 12 != 0 {
            return None;
        }
        mesh.vertices = v
            .as_chunks::<STRIDE>().0.iter()
            .map(|bytes| bytemuck::pod_read_unaligned(bytes))
            .collect();
        mesh.indices = i
            .as_chunks::<4>().0.iter()
            .map(|bytes| bytemuck::pod_read_unaligned(bytes))
            .collect();
        if mesh
            .indices
            .iter()
            .any(|&i| i as usize >= mesh.vertices.len())
            || mesh
                .vertex_influences
                .as_ref()
                .is_some_and(|links| links.len() != mesh.vertices.len())
        {
            return None;
        }
    }
    Some(record)
}
