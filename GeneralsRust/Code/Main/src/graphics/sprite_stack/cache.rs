//! Persistent disk cache for converted 2D sprite-stack slice strips.
//!
//! Converts each W3D mesh **only once** and stores:
//! - `<cache_dir>/<safe_key>.png`       — horizontal RGBA8 slice strip (directly
//!   compatible with `danielwh2/sprite-stacking/scripts/viewer.html`)
//! - `<cache_dir>/<safe_key>.meta.json` — world-space AABB + slice dimensions
//! - `<cache_dir>/manifest.json`        — lightweight catalog of all cached
//!   models for instant Chrome web loading.

#[path = "pack.rs"]
pub mod pack;

use super::slicer::{
    SLICE_CACHE_SCHEMA_VERSION, SlicedSpriteStrip, SpriteStripMeta, is_non_structural_helper_mesh,
};
use image::ImageFormat;
use log::{debug, warn};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};

/// One entry in `manifest.json` describing a cached 2D sprite-stack asset.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ManifestEntry {
    pub key: String,
    pub png_file: String,
    pub model_name: String,
    pub mesh_index: usize,
    pub mesh_name: String,
    pub slice_width: u32,
    pub slice_height: u32,
    pub slice_count: u32,
    pub bounds_min: [f32; 3],
    pub bounds_max: [f32; 3],
    pub has_house_color: bool,
    pub png_bytes: u64,
    #[serde(default)]
    pub voxel_world_size: f32,
    #[serde(default)]
    pub is_primary_mesh: bool,
}

/// Top-level `manifest.json` for desktop warm-start and Chrome web player.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SpriteCacheManifest {
    pub version: u32,
    #[serde(default)]
    pub max_res: u32,
    #[serde(default)]
    pub max_slices: u32,
    pub total_png_bytes: u64,
    pub entries: Vec<ManifestEntry>,
}

/// Deterministic, path-traversal-proof cache file stem for `(model_name, mesh_index)`.
pub fn sanitize_cache_key(model_name: &str, mesh_index: usize) -> String {
    let normalized = model_name.trim().to_ascii_lowercase();
    let mut stem = String::with_capacity(normalized.len().min(48));
    for ch in normalized.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
            stem.push(ch);
        } else {
            stem.push('_');
        }
        if stem.len() >= 48 {
            break;
        }
    }
    let stem = stem.trim_matches('_');
    let stem = if stem.is_empty() { "model" } else { stem };

    // Stable FNV-1a 32-bit hash prevents collisions between differently punctuated names.
    let mut hash: u32 = 0x811c_9dc5;
    for byte in normalized.as_bytes() {
        hash ^= u32::from(*byte);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    format!("{stem}__m{mesh_index:02}_{hash:08x}")
}

/// Atomic file write via uniquely named temp sibling + rename so partial writes never corrupt files.
pub(crate) fn write_file_atomic(path: &Path, bytes: &[u8], seq: u64) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let pid = std::process::id();
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("sprite");
    let tmp = path.with_file_name(format!(".{file_name}.tmp.{pid}.{seq}"));
    fs::write(&tmp, bytes)?;
    #[cfg(windows)]
    {
        let _ = fs::remove_file(path);
    }
    fs::rename(&tmp, path)?;
    Ok(())
}

fn classify_primary_mesh(mesh_name: &str, bounds_min: [f32; 3], bounds_max: [f32; 3]) -> bool {
    let leaf = mesh_name
        .rsplit('.')
        .next()
        .unwrap_or(mesh_name)
        .trim()
        .to_ascii_uppercase();
    if leaf.starts_with("CHASSIS")
        || leaf.starts_with("BODY")
        || leaf.starts_with("HULL")
        || leaf.starts_with("BASE")
        || leaf.starts_with("MAIN")
    {
        return true;
    }
    let ex = (bounds_max[0] - bounds_min[0]).abs();
    let ey = (bounds_max[1] - bounds_min[1]).abs();
    let ez = (bounds_max[2] - bounds_min[2]).abs();
    ex.max(ez) >= 12.0 && ey >= 4.0
}

/// Disk-backed cache manager owned per `SpriteStackRenderer` (zero globals).
pub struct DiskSliceCache {
    root: PathBuf,
    pack: Option<pack::Pack>,
    max_res: u32,
    max_slices: u32,
    manifest_entries: BTreeMap<String, ManifestEntry>,
    manifest_dirty: bool,
    write_seq: u64,
    pub disk_hits: u64,
    pub disk_misses: u64,
}

impl DiskSliceCache {
    pub fn new(root: PathBuf, max_res: u32, max_slices: u32) -> Self {
        if let Err(err) = fs::create_dir_all(&root) {
            warn!(
                "SpriteStackCache: failed to create cache dir '{}': {err}",
                root.display()
            );
        }
        let pack = std::env::var_os("GENERALS_SPRITE_STACK_PACK")
            .filter(|_| std::env::var_os("GENERALS_SPRITE_STACK_EXPORT_WEB").is_none())
            .and_then(|path| match pack::Pack::open(Path::new(&path), max_res, max_slices) {
                Ok(pack) => Some(pack),
                Err(err) => {
                    warn!("Sprite pack unavailable, using disk cache: {err}");
                    None
                }
            });
        let mut cache = Self {
            pack,
            root,
            max_res,
            max_slices,
            manifest_entries: BTreeMap::new(),
            manifest_dirty: false,
            write_seq: 0,
            disk_hits: 0,
            disk_misses: 0,
        };
        cache.load_existing_manifest();
        cache
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn entries(&self) -> impl Iterator<Item = &ManifestEntry> {
        self.manifest_entries.values()
    }

    pub fn entry_count(&self) -> usize {
        self.manifest_entries.len()
    }

    pub fn is_manifest_dirty(&self) -> bool {
        self.manifest_dirty
    }

    fn next_seq(&mut self) -> u64 {
        self.write_seq = self.write_seq.wrapping_add(1);
        self.write_seq
    }

    fn png_path(&self, key: &str) -> PathBuf {
        self.root.join(format!("{key}.png"))
    }

    fn meta_path(&self, key: &str) -> PathBuf {
        self.root.join(format!("{key}.meta.json"))
    }

    fn load_existing_manifest(&mut self) {
        let path = self.root.join("manifest.json");
        let Ok(raw) = fs::read_to_string(&path) else {
            return;
        };
        if let Ok(manifest) = serde_json::from_str::<SpriteCacheManifest>(&raw) {
            if manifest.version == SLICE_CACHE_SCHEMA_VERSION
                && manifest.max_res == self.max_res
                && manifest.max_slices == self.max_slices
            {
                for entry in manifest.entries {
                    if self.current_resolution(&entry.model_name, entry.slice_width, entry.slice_height)
                        && !is_non_structural_helper_mesh(&entry.mesh_name)
                        && self.root.join(&entry.png_file).is_file()
                    {
                        self.manifest_entries.insert(entry.key.clone(), entry);
                    } else {
                        self.manifest_dirty = true;
                    }
                }
            } else {
                self.manifest_dirty = true;
            }
        }
    }

    fn current_resolution(&self, name: &str, width: u32, height: u32) -> bool {
        let limit = super::slicer::horizontal_limit(name, self.max_res);
        limit <= self.max_res || width.max(height) == limit
    }

    /// Try loading a previously converted 2D slice strip from disk.
    pub fn load(&mut self, key: &str) -> Option<SlicedSpriteStrip> {
        if let Some(strip) = self.pack.as_mut().and_then(|pack| pack.load(key))
            && self.current_resolution(&strip.meta.model_name, strip.meta.slice_width, strip.meta.slice_height)
        {
            self.disk_hits += 1;
            return Some(strip);
        }
        let meta_raw = fs::read_to_string(self.meta_path(key)).ok()?;
        let meta: SpriteStripMeta = serde_json::from_str(&meta_raw).ok()?;
        if meta.version != SLICE_CACHE_SCHEMA_VERSION
            || meta.max_res_setting != self.max_res
            || meta.max_slices_setting != self.max_slices
            || meta.slice_width == 0
            || meta.slice_height == 0
            || !self.current_resolution(&meta.model_name, meta.slice_width, meta.slice_height)
            || meta.slice_count == 0
            || is_non_structural_helper_mesh(&meta.mesh_name)
        {
            return None;
        }

        let png_path = self.png_path(key);
        let png_bytes = fs::read(&png_path).ok()?;
        let img = image::load_from_memory_with_format(&png_bytes, ImageFormat::Png)
            .ok()?
            .into_rgba8();

        // Validate strip width == slice_width * slice_count (per sprite-stacking rule).
        if img.width() != meta.strip_width() || img.height() != meta.strip_height() {
            warn!(
                "SpriteStackCache: dimension mismatch for '{key}' ({}x{} vs {}x{}); rebuilding",
                img.width(),
                img.height(),
                meta.strip_width(),
                meta.strip_height()
            );
            return None;
        }

        self.disk_hits += 1;
        self.record_manifest_entry(key, &meta, png_bytes.len() as u64);
        Some(SlicedSpriteStrip {
            meta,
            rgba: img.into_raw(),
        })
    }

    /// Persist a newly sliced 2D strip PNG + JSON sidecar atomically without cloning RGBA pixels.
    pub fn store(&mut self, key: &str, strip: &SlicedSpriteStrip) -> bool {
        let mut png_bytes = Vec::new();
        if let Err(err) = image::write_buffer_with_format(
            &mut Cursor::new(&mut png_bytes),
            &strip.rgba,
            strip.meta.strip_width(),
            strip.meta.strip_height(),
            image::ExtendedColorType::Rgba8,
            ImageFormat::Png,
        ) {
            warn!("SpriteStackCache: PNG encode failed for '{key}': {err}");
            return false;
        }

        let meta_bytes = match serde_json::to_vec_pretty(&strip.meta) {
            Ok(bytes) => bytes,
            Err(err) => {
                warn!("SpriteStackCache: JSON encode failed for '{key}': {err}");
                return false;
            }
        };

        let seq1 = self.next_seq();
        if let Err(err) = write_file_atomic(&self.png_path(key), &png_bytes, seq1) {
            warn!("SpriteStackCache: failed writing PNG for '{key}': {err}");
            return false;
        }
        let seq2 = self.next_seq();
        if let Err(err) = write_file_atomic(&self.meta_path(key), &meta_bytes, seq2) {
            warn!("SpriteStackCache: failed writing meta for '{key}': {err}");
            return false;
        }

        self.disk_misses += 1;
        self.record_manifest_entry(key, &strip.meta, png_bytes.len() as u64);
        debug!(
            "SpriteStackCache: cached '{}' ({}x{} x{} slices, {:.1} KB)",
            key,
            strip.meta.slice_width,
            strip.meta.slice_height,
            strip.meta.slice_count,
            png_bytes.len() as f64 / 1024.0
        );
        true
    }

    fn record_manifest_entry(&mut self, key: &str, meta: &SpriteStripMeta, png_bytes: u64) {
        let entry = ManifestEntry {
            key: key.to_owned(),
            png_file: format!("{key}.png"),
            model_name: meta.model_name.clone(),
            mesh_index: meta.mesh_index,
            mesh_name: meta.mesh_name.clone(),
            slice_width: meta.slice_width,
            slice_height: meta.slice_height,
            slice_count: meta.slice_count,
            bounds_min: meta.bounds_min,
            bounds_max: meta.bounds_max,
            has_house_color: meta.has_house_color,
            png_bytes,
            voxel_world_size: meta.voxel_world_size,
            is_primary_mesh: classify_primary_mesh(
                &meta.mesh_name,
                meta.bounds_min,
                meta.bounds_max,
            ),
        };
        if self.manifest_entries.get(key) != Some(&entry) {
            self.manifest_entries.insert(key.to_owned(), entry);
            self.manifest_dirty = true;
        }
    }

    /// Build a manifest snapshot of all cached entries.
    pub fn snapshot_manifest(&self) -> SpriteCacheManifest {
        let total_png_bytes: u64 = self.manifest_entries.values().map(|e| e.png_bytes).sum();
        SpriteCacheManifest {
            version: SLICE_CACHE_SCHEMA_VERSION,
            max_res: self.max_res,
            max_slices: self.max_slices,
            total_png_bytes,
            entries: self.manifest_entries.values().cloned().collect(),
        }
    }

    /// Write `manifest.json` if any entries changed since last flush.
    /// Returns `(manifest, did_write)`.
    pub fn flush_manifest(&mut self) -> std::io::Result<(SpriteCacheManifest, bool)> {
        let manifest_path = self.root.join("manifest.json");
        let needs_write = self.manifest_dirty || !manifest_path.exists();
        let manifest = self.snapshot_manifest();
        if needs_write {
            let bytes = serde_json::to_vec_pretty(&manifest)
                .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
            let seq = self.next_seq();
            write_file_atomic(&manifest_path, &bytes, seq)?;
            self.manifest_dirty = false;
        }
        Ok((manifest, needs_write))
    }
}

impl Drop for DiskSliceCache {
    fn drop(&mut self) {
        if self.manifest_dirty {
            let _ = self.flush_manifest();
        }
    }
}
