//! Lossless geometry interchange for the model loader. The actor still owns
//! its HTree, skin links, material passes, per-face UVs and attachment names.
//! Each GLB is a single indexed primitive in the renderer's coordinate system.
use super::{ModelSource, W3DMesh, W3DVertex};
use sha2::{Digest, Sha256};
use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
};

const MAX_SIZE: usize = 64 << 20;
const STRIDE: usize = std::mem::size_of::<W3DVertex>();
const _: () = assert!(STRIDE == 48);

pub(super) struct Geometry {
    vertices: Vec<W3DVertex>,
    indices: Vec<u32>,
    colors: bool,
}

impl Geometry {
    pub(super) fn install(self, mesh: &mut W3DMesh) {
        mesh.vertices = self.vertices;
        mesh.indices = self.indices;
        mesh.vertices_in_render_space = true;
        mesh.has_explicit_vertex_colors = self.colors;
    }
}

pub(super) struct Cache(PathBuf);

impl Cache {
    pub(super) fn discover() -> Option<Self> {
        if cfg!(target_arch = "wasm32")
            || cfg!(target_endian = "big")
            || ModelSource::configured() == ModelSource::Westwood
        {
            return None;
        }
        Some(Self(ModelSource::library().join("original/v1")))
    }

    pub(super) fn entry(&self, source: &[u8]) -> Entry {
        use std::fmt::Write as _;
        let mut key = String::with_capacity(64);
        for byte in Sha256::digest(source).iter() {
            write!(key, "{byte:02x}").unwrap();
        }
        Entry {
            path: self.0.join(format!("{key}.glb")),
            key,
        }
    }
}

pub(super) struct Entry {
    path: PathBuf,
    key: String,
}

impl Entry {
    pub(super) fn read(&self) -> Option<Geometry> {
        let file = std::fs::File::open(&self.path).ok()?;
        let mut bytes = Vec::new();
        file.take(MAX_SIZE as u64 + 1)
            .read_to_end(&mut bytes)
            .ok()?;
        let result = decode(&bytes, &self.key)?;
        log::debug!("GLB geometry hit {}", self.path.display());
        Some(result)
    }

    pub(super) fn store(&self, mesh: &W3DMesh) {
        let Some(bytes) = encode(mesh, &self.key) else {
            return;
        };
        if let Err(error) = publish(&self.path, &bytes) {
            log::debug!("Skipping geometry cache {}: {error}", self.path.display());
        } else {
            log::debug!("GLB geometry built {}", self.path.display());
        }
    }
}

fn publish(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let dir = path.parent().unwrap();
    std::fs::create_dir_all(dir)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    tmp.write_all(bytes)?;
    tmp.persist(path)?;
    Ok(())
}

fn encode(mesh: &W3DMesh, key: &str) -> Option<Vec<u8>> {
    let n = mesh.vertices.len();
    let count = mesh.indices.len();
    let start = n.checked_mul(STRIDE)?;
    let len = start.checked_add(count.checked_mul(4)?)?;
    if n == 0
        || count == 0
        || count % 3 != 0
        || len > MAX_SIZE
        || mesh.indices.iter().any(|&i| i as usize >= n)
    {
        return None;
    }
    let vertices: &[u8] = bytemuck::cast_slice(&mesh.vertices);
    let indices: &[u8] = bytemuck::cast_slice(&mesh.indices);
    if bytemuck::cast_slice::<_, f32>(&mesh.vertices)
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
    let mut json = serde_json::to_vec(&serde_json::json!({
        "asset":{"version":"2.0","generator":"Generals geometry v1"},
        "scene":0,"scenes":[{"nodes":[0]}],"nodes":[{"mesh":0,"name":mesh.name}],
        "extras":{"source":key,"explicitColors":mesh.has_explicit_vertex_colors},
        "meshes":[{"primitives":[{"attributes":{"POSITION":0,"NORMAL":1,"TEXCOORD_0":2,"COLOR_0":3},"indices":4}]}],
        "buffers":[{"byteLength":len}],
        "bufferViews":[{"buffer":0,"byteLength":start,"byteStride":STRIDE,"target":34962},
            {"buffer":0,"byteOffset":start,"byteLength":indices.len(),"target":34963}],
        "accessors":[
            {"bufferView":0,"componentType":5126,"type":"VEC3","count":n,"min":lo,"max":hi},
            {"bufferView":0,"byteOffset":12,"componentType":5126,"type":"VEC3","count":n},
            {"bufferView":0,"byteOffset":24,"componentType":5126,"type":"VEC2","count":n},
            {"bufferView":0,"byteOffset":32,"componentType":5126,"type":"VEC4","count":n},
            {"bufferView":1,"componentType":5125,"type":"SCALAR","count":count}
        ]
    })).ok()?;
    json.resize(json.len().next_multiple_of(4), b' ');
    // glTF readers skip unknown chunks. Cover the JSON and binary together
    // so a torn or edited cache entry can never partially override the source.
    let total = 28 + json.len() + len + 12;
    if total > MAX_SIZE {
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
    out.extend_from_slice(vertices);
    out.extend_from_slice(indices);
    let crc = crc32fast::hash(&out);
    out.extend_from_slice(b"\x04\0\0\0GCRC");
    out.extend_from_slice(&crc.to_le_bytes());
    Some(out)
}

// Only consume our versioned layout. Authored GLBs have their own importer.
fn decode(bytes: &[u8], key: &str) -> Option<Geometry> {
    let word = |i: usize| Some(u32::from_le_bytes(bytes.get(i..i + 4)?.try_into().ok()?) as usize);
    let end = bytes.len().checked_sub(12)?;
    if bytes.len() > MAX_SIZE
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
    if json["extras"]["source"].as_str()? != key
        || word(j)? != bin.len()
        || json["bufferViews"][0]["byteStride"].as_u64()? != STRIDE as u64
    {
        return None;
    }
    let offset = usize::try_from(json["bufferViews"][1]["byteOffset"].as_u64()?).ok()?;
    let (v, i) = bin.split_at_checked(offset)?;
    if v.is_empty()
        || i.is_empty()
        || v.len() % STRIDE != 0
        || i.len() % 12 != 0
        || json["accessors"][0]["count"].as_u64()? != (v.len() / STRIDE) as u64
        || json["accessors"][4]["count"].as_u64()? != (i.len() / 4) as u64
    {
        return None;
    }
    let vertices: Vec<W3DVertex> = v
        .chunks_exact(STRIDE)
        .map(bytemuck::pod_read_unaligned)
        .collect();
    let indices: Vec<u32> = i
        .chunks_exact(4)
        .map(bytemuck::pod_read_unaligned)
        .collect();
    if indices.iter().any(|&i| i as usize >= vertices.len())
        || bytemuck::cast_slice::<_, f32>(&vertices)
            .iter()
            .any(|v| !v.is_finite())
    {
        return None;
    }
    Some(Geometry {
        vertices,
        indices,
        colors: json["extras"]["explicitColors"].as_bool()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::models::{W3DLoader, tests::mesh_with_vertex_influence_chunks};

    #[test]
    fn cold_warm_corrupt_and_changed_geometry_preserve_actor_links() {
        let dir = tempfile::tempdir().unwrap();
        let source = mesh_with_vertex_influence_chunks(0x0002_0000, &[vec![0; 24]]);
        let load = || {
            let loader = W3DLoader {
                geometry: Some(Cache(dir.path().into())),
            };
            loader
                .load_model_from_bytes(&source, "skin")
                .unwrap()
                .meshes
                .remove(0)
        };
        let cold = load();
        let cache = Cache(dir.path().into());
        let entry = cache.entry(&source[8..]);
        let bytes = std::fs::read(&entry.path).unwrap();
        assert_eq!(&bytes[..4], b"glTF");
        assert!(entry.read().is_some());
        assert!(decode(&bytes, "wrong key").is_none());
        assert!(cache.entry(&source).read().is_none());
        let stamp = entry.path.metadata().unwrap().modified().unwrap();
        let warm = load();
        assert_eq!(entry.path.metadata().unwrap().modified().unwrap(), stamp);
        let mut damaged = bytes.clone();
        damaged[24] ^= 1;
        std::fs::write(&entry.path, damaged).unwrap();
        assert!(entry.read().is_none());
        let repaired = load();
        assert_eq!(std::fs::read(&entry.path).unwrap(), bytes);
        for mesh in [warm, repaired] {
            assert_eq!(
                bytemuck::cast_slice::<_, u8>(&mesh.vertices),
                bytemuck::cast_slice::<_, u8>(&cold.vertices)
            );
            assert_eq!(mesh.indices, cold.indices);
            assert_eq!(mesh.vertex_influences.as_ref().unwrap()[0].bone_idx, 1);
            assert!(mesh.vertices_in_render_space);
        }
    }
}
