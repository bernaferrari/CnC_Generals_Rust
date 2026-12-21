//! Per-loader package policy. The GLB-only path never invokes a source loader,
//! even when a package is missing, corrupt, or was converted on another host.
use super::{
    ModelSource,
    geometry_glb::{self, Record},
};
use crate::assets::archive::ArchiveFileSystem;
use anyhow::{Result, anyhow};
use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
};

#[derive(Debug, Default)]
pub(crate) struct Packages {
    root: Option<PathBuf>,
    pub(crate) offline: bool,
}

impl Packages {
    pub(super) fn enabled(&self) -> bool {
        self.root.is_some()
    }

    pub(crate) fn discover() -> Self {
        let source = ModelSource::configured();
        Self {
            root: (source != ModelSource::Westwood
                && cfg!(target_endian = "little")
                && !cfg!(target_arch = "wasm32"))
            .then(|| ModelSource::library().join("original/v2")),
            offline: source == ModelSource::Glb,
        }
    }

    pub(crate) fn entry(
        &self,
        kind: &str,
        name: &str,
        source: impl FnOnce() -> Option<PathBuf>,
    ) -> Option<Entry> {
        let root = self.root.as_ref()?;
        let name = name.trim().replace('\\', "/").to_ascii_lowercase();
        let key = format!("{kind}/{name}");
        let path = root.join(kind).join(format!(
            "{}.glb",
            super::model_source::digest(key.as_bytes())
        ));
        let stamp = if self.offline {
            None
        } else {
            let file = source()?;
            let attrs = file.metadata().ok()?;
            let modified = attrs
                .modified()
                .ok()?
                .duration_since(std::time::UNIX_EPOCH)
                .ok()?;
            Some(format!(
                "{}:{}:{}",
                super::model_source::digest(file.as_os_str().as_encoded_bytes()),
                attrs.len(),
                modified.as_nanos()
            ))
        };
        Some(Entry { path, key, stamp })
    }

    pub(crate) fn load<T: Record>(
        &self,
        entry: Option<Entry>,
        load: impl FnOnce() -> Result<T>,
    ) -> Result<T> {
        if let Some(value) = entry.as_ref().and_then(Entry::read) {
            return Ok(value);
        }
        if self.offline {
            return Err(anyhow!(
                "GLB-only asset missing or invalid: {}",
                entry.as_ref().map_or("unknown", |e| e.key.as_str())
            ));
        }
        let value = load()?;
        if let Some(entry) = entry {
            entry.store(&value);
        }
        Ok(value)
    }
}

pub(crate) fn origin(archive: &ArchiveFileSystem, candidates: &[String]) -> Option<PathBuf> {
    origin_with_local(archive, candidates, |name| archive.resolve_local_file(name))
}

/// The GLB source stamp must use the same loose-file priority as the read.
pub(crate) fn origin_with_local(
    archive: &ArchiveFileSystem,
    candidates: &[String],
    mut local: impl FnMut(&str) -> Option<PathBuf>,
) -> Option<PathBuf> {
    candidates.iter().find_map(|name| {
        local(name).or_else(|| {
            let path = archive.get_archive_filename_for_file(name)?;
            archive
                .find_archive(&path)
                .or_else(|| Some(PathBuf::from(path)))
        })
    })
}

pub(crate) struct Entry {
    path: PathBuf,
    key: String,
    stamp: Option<String>,
}
impl Entry {
    pub(crate) fn read<T: Record>(&self) -> Option<T> {
        let file = std::fs::File::open(&self.path).ok()?;
        // A limited reader hides the file length from read_to_end. Reserve
        // the exact package plus an EOF probe to avoid repeated small reads
        // and copies on the render thread. Keep growth and truncation invalid.
        let len = usize::try_from(file.metadata().ok()?.len()).ok()?;
        if !(32..=geometry_glb::LIMIT).contains(&len) {
            return None;
        }
        let mut bytes = Vec::with_capacity(len + 1);
        if file.take((len + 1) as u64).read_to_end(&mut bytes).ok()? != len {
            return None;
        }
        let record = geometry_glb::decode(&bytes, &self.key, self.stamp.as_deref())?;
        log::debug!("GLB hit {}", self.key);
        Some(record)
    }
    pub(crate) fn store<T: Record>(&self, record: &T) {
        if let Err(e) = self.write(record) {
            log::warn!("Cannot save {}: {e}", self.key);
        }
    }
    pub(super) fn write<T: Record>(&self, record: &T) -> Result<()> {
        let stamp = self
            .stamp
            .as_deref()
            .ok_or_else(|| anyhow!("read-only package"))?;
        let bytes = geometry_glb::encode(record, &self.key, stamp)
            .ok_or_else(|| anyhow!("Cannot encode {}", self.key))?;
        publish(&self.path, &bytes)?;
        log::debug!("GLB built {}", self.key);
        Ok(())
    }
}
fn publish(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let dir = path.parent().ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "package path has no parent directory",
        )
    })?;
    std::fs::create_dir_all(dir)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    tmp.write_all(bytes)?;
    tmp.persist(path)?;
    Ok(())
}

#[cfg(test)]
impl Packages {
    pub(crate) fn fixture(root: &Path, offline: bool) -> Self {
        Self {
            root: Some(root.to_owned()),
            offline,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::textures::RawTexture;

    #[test]
    fn geometry_glb_texture_preserves_mips_and_offline_never_falls_back() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("source");
        std::fs::write(&file, b"v1").unwrap();
        let packages = Packages::fixture(dir.path(), false);
        let entry = packages
            .entry("texture", "A.TGA", || Some(file.clone()))
            .unwrap();
        let mut tex = RawTexture::solid_color("A.TGA".into(), 2, 2, [1, 2, 3, 4]);
        tex.dds_levels = vec![(0, 16)];
        entry.write(&tex).unwrap();
        let path = entry.path.clone();
        std::fs::write(&file, b"different source").unwrap();
        assert!(
            packages
                .entry("texture", "A.TGA", || Some(file.clone()))
                .unwrap()
                .read::<RawTexture>()
                .is_none()
        );
        std::fs::remove_file(&file).unwrap();
        let store = Packages::fixture(dir.path(), true);
        let load = || {
            store.load::<RawTexture>(
                store.entry("texture", "a.tga", || panic!("source probed")),
                || panic!("source read"),
            )
        };
        let cached = load().unwrap();
        assert_eq!(cached.data, tex.data);
        assert_eq!(cached.dds_levels, tex.dds_levels);
        let mut broken = std::fs::read(&path).unwrap();
        broken[30] ^= 1;
        std::fs::write(path, broken).unwrap();
        assert!(load().is_err());
    }
}
