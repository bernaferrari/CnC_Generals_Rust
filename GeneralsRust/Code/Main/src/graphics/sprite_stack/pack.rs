//! Optional read-only sidecar for native sprite stacks. Each record is a
//! little-endian JSON length, JSON metadata, compressed length and zstd RGBA.
//! Only the metadata and file offsets stay resident between cache misses.
use super::{
    DiskSliceCache, SLICE_CACHE_SCHEMA_VERSION, SlicedSpriteStrip, SpriteCacheManifest,
    SpriteStripMeta, is_non_structural_helper_mesh, sanitize_cache_key,
};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom, Write},
    path::Path,
};

const MAGIC: &[u8; 8] = b"ZHSTACK1";
const MAX_RECORD: u32 = 8 * 1024 * 1024;
struct Record {
    meta: SpriteStripMeta,
    offset: u64,
    len: u32,
}
pub(super) struct Pack {
    file: File,
    entries: BTreeMap<String, Record>,
}

fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "invalid or incompatible sprite pack",
    )
}
fn length(file: &mut File, limit: u32) -> io::Result<u32> {
    let mut bytes = [0; 4];
    file.read_exact(&mut bytes)?;
    let n = u32::from_le_bytes(bytes);
    (n > 0 && n <= limit).then_some(n).ok_or_else(invalid)
}

impl Pack {
    pub(super) fn open(path: &Path, res: u32, layers: u32) -> io::Result<Self> {
        let mut file = File::open(path)?;
        let end = file.metadata()?.len();
        let mut magic = [0; 8];
        file.read_exact(&mut magic)?;
        if &magic != MAGIC {
            return Err(invalid());
        }
        let mut entries = BTreeMap::new();
        let count = length(&mut file, 65536)?;
        for _ in 0..count {
            let n = length(&mut file, 16384)?;
            let mut json = vec![0; n as usize];
            file.read_exact(&mut json)?;
            let meta: SpriteStripMeta = serde_json::from_slice(&json)?;
            let limit = super::super::slicer::horizontal_limit(&meta.model_name, res);
            if meta.version != SLICE_CACHE_SCHEMA_VERSION
                || (meta.max_res_setting, meta.max_slices_setting) != (res, layers)
                || !(1..=limit).contains(&meta.slice_width)
                || !(1..=limit).contains(&meta.slice_height)
                || !(1..=layers.min(64)).contains(&meta.slice_count)
                || is_non_structural_helper_mesh(&meta.mesh_name)
            {
                return Err(invalid());
            }
            let key = sanitize_cache_key(&meta.model_name, meta.mesh_index);
            let len = length(&mut file, MAX_RECORD)?;
            let offset = file.stream_position()?;
            if file.seek(SeekFrom::Current(len.into()))? > end
                || entries.insert(key, Record { meta, offset, len }).is_some()
            {
                return Err(invalid());
            }
        }
        if file.stream_position()? != end {
            return Err(invalid());
        }
        Ok(Self { file, entries })
    }

    pub(super) fn load(&mut self, key: &str) -> Option<SlicedSpriteStrip> {
        let record = self.entries.get(key)?;
        let meta = record.meta.clone();
        let size = (meta.strip_width() * meta.strip_height() * 4) as usize;
        self.file.seek(SeekFrom::Start(record.offset)).ok()?;
        let mut bytes = vec![0; record.len as usize];
        self.file.read_exact(&mut bytes).ok()?;
        let rgba = zstd::bulk::decompress(&bytes, size).ok()?;
        (rgba.len() == size).then_some(SlicedSpriteStrip { meta, rgba })
    }
}

/// Bake deterministically from an existing cache without touching source art.
pub fn bake(root: &Path, output: &Path, budget: usize) -> io::Result<usize> {
    let mut manifest: SpriteCacheManifest =
        serde_json::from_slice(&fs::read(root.join("manifest.json"))?)?;
    if manifest.version != SLICE_CACHE_SCHEMA_VERSION || manifest.entries.is_empty() {
        return Err(invalid());
    }
    manifest.entries.sort_by(|a, b| a.key.cmp(&b.key));
    let mut cache = DiskSliceCache::new(root.to_owned(), manifest.max_res, manifest.max_slices);
    cache.pack = None;
    let mut bytes = MAGIC.to_vec();
    bytes.write_all(&(manifest.entries.len() as u32).to_le_bytes())?;
    for entry in manifest.entries {
        if entry.key != sanitize_cache_key(&entry.model_name, entry.mesh_index) {
            return Err(invalid());
        }
        let strip = cache.load(&entry.key).ok_or_else(invalid)?;
        let meta = serde_json::to_vec(&strip.meta)?;
        let pixels = zstd::bulk::compress(&strip.rgba, 12)?;
        for block in [meta, pixels] {
            bytes.write_all(&(block.len() as u32).to_le_bytes())?;
            bytes.extend(block);
        }
        if bytes.len() > budget {
            return Err(io::Error::other("sprite pack exceeds byte budget"));
        }
    }
    let mut file = File::create_new(output)?;
    file.write_all(&bytes)?;
    Ok(bytes.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vehicle_and_rock_footprints_preserve_higher_custom_resolutions() {
        use super::super::super::slicer::horizontal_limit;
        assert_eq!(horizontal_limit("prg02", 40), 80);
        assert_eq!(horizontal_limit("PRG17", 96), 128);
        assert_eq!(horizontal_limit("UVRockBug_D", 40), 64);
        assert_eq!(horizontal_limit("AVCONSTDOZ_A", 40), 64);
        assert_eq!(horizontal_limit("CVTractor", 40), 64);
        assert_eq!(horizontal_limit("NVConstDoz_A", 96), 96);
        assert_eq!(horizontal_limit("PRG02_extra", 40), 40);
    }

    #[test]
    fn stack_pack_preserves_pixels_and_rejects_invalid_inputs() {
        let root = tempfile::tempdir().unwrap();
        let output = root.path().join("compact.zhs");
        let mut cache = DiskSliceCache::new(root.path().to_owned(), 40, 32);
        let strip = SlicedSpriteStrip {
            meta: SpriteStripMeta {
                version: SLICE_CACHE_SCHEMA_VERSION,
                model_name: "Tank".into(),
                mesh_index: 0,
                mesh_name: "BODY".into(),
                slice_width: 2,
                slice_height: 1,
                slice_count: 2,
                bounds_min: [0.; 3],
                bounds_max: [1.; 3],
                max_res_setting: 40,
                max_slices_setting: 32,
                has_house_color: true,
                solid_voxels: 3,
                voxel_world_size: 1.0,
            },
            rgba: vec![12, 30, 85, 254, 0, 0, 0, 0, 42, 10, 3, 255, 5, 8, 33, 255],
        };
        let key = sanitize_cache_key("Tank", 0);
        assert!(cache.store(&key, &strip));
        cache.flush_manifest().unwrap();
        assert!(bake(root.path(), &output, 1).is_err());
        assert!(!output.exists());
        let len = bake(root.path(), &output, 20_000_000).unwrap();
        assert!(Pack::open(&output, 48, 32).is_err());
        let mut pack = Pack::open(&output, 40, 32).unwrap();
        assert!(pack.load("missing").is_none());
        let loaded = pack.load(&key).unwrap();
        assert_eq!(loaded.rgba, strip.rgba);
        assert!(loaded.meta.has_house_color);
        drop(pack);
        File::options()
            .write(true)
            .open(&output)
            .unwrap()
            .set_len(len as u64 - 1)
            .unwrap();
        assert!(Pack::open(&output, 40, 32).is_err());
    }
}
