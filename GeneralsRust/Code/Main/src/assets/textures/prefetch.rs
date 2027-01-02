//! TextureLoader.cpp separates CPU loading from foreground publication.
//! Both paths use the same candidate order and decoder. Workers cannot mutate
//! the receiving manager, write packages, report misses, or upload GPU data.
use super::*;
use crate::assets::{
    archive::TextureDirectories, models::packages::Entry, ww3d_asset_manager::SharedRetailContent,
};
use std::path::PathBuf;

struct Lookup {
    requested: String,
    candidates: Vec<String>,
    package: Option<Entry>,
    offline: Option<Vec<Entry>>,
}

struct Decoded {
    raw: Arc<RawTexture>,
    shared_key: Option<String>,
    store: Option<Entry>,
}

impl Decoded {
    fn packaged(raw: RawTexture) -> Self {
        Self {
            raw: Arc::new(raw),
            shared_key: None,
            store: None,
        }
    }
}

struct Source {
    bytes: Vec<u8>,
    archive_only: bool,
}

impl Lookup {
    fn decode(
        self,
        shared: Option<&SharedRetailContent>,
        mut read: impl FnMut(&str) -> Result<Option<Source>>,
    ) -> Result<Option<Decoded>> {
        if let Some(raw) = self.package.as_ref().and_then(Entry::read) {
            return Ok(Some(Decoded::packaged(raw)));
        }
        if let Some(aliases) = self.offline {
            for alias in aliases {
                if let Some(mut raw) = alias.read::<RawTexture>() {
                    raw.name = self.requested;
                    return Ok(Some(Decoded::packaged(raw)));
                }
            }
            return Ok(None);
        }
        for candidate in self.candidates {
            let Some(Source {
                bytes,
                archive_only,
            }) = read(&candidate)?
            else {
                continue;
            };
            let key = (archive_only && shared.is_some()).then(|| {
                ArchiveFileSystem::texture_archive_key(&candidate, &self.requested, &bytes)
            });
            if let Some(raw) = shared
                .zip(key.as_deref())
                .and_then(|(cache, k)| cache.retail_texture_raw(k))
            {
                return Ok(Some(Decoded {
                    raw,
                    shared_key: key,
                    store: None,
                }));
            }
            let parse = match TextureFormat::from_filename(&candidate) {
                TextureFormat::TGA => TextureManager::parse_tga,
                TextureFormat::DDS => TextureManager::parse_dds,
                TextureFormat::BMP => TextureManager::parse_bmp,
                _ => {
                    warn!(
                        "Unsupported texture format for '{}', using fallback",
                        self.requested
                    );
                    return Ok(None);
                }
            };
            match parse(&bytes, self.requested.clone()) {
                Ok(raw) => {
                    return Ok(Some(Decoded {
                        raw: Arc::new(raw),
                        shared_key: key,
                        store: self.package,
                    }));
                }
                Err(err) => warn!(
                    "Texture parse failed for '{}' from '{candidate}': {err}",
                    self.requested
                ),
            }
        }
        Ok(None)
    }
}

fn local_path(
    archive: &ArchiveFileSystem,
    name: &str,
    dirs: Option<&mut TextureDirectories>,
) -> Option<PathBuf> {
    match dirs {
        Some(dirs) => archive.resolve_texture(name, dirs),
        None => archive.resolve_local_file(name),
    }
}

impl TextureManager {
    fn lookup(
        &self,
        archive: &ArchiveFileSystem,
        requested: &str,
        key: &str,
        mut dirs: Option<&mut TextureDirectories>,
    ) -> Lookup {
        let candidates = texture_paths_in(requested, &self.localized_root);
        let package = self.packages.entry("texture", key, || {
            crate::assets::models::packages::origin_with_local(archive, &candidates, |name| {
                local_path(archive, name, dirs.as_deref_mut())
            })
        });
        // Offline conversion stores physical filenames, including DDS/TGA aliases.
        let offline = self.packages.offline.then(|| {
            let mut tried = HashSet::from([key.to_owned()]);
            candidates
                .iter()
                .filter_map(|path| {
                    let alias = path.rsplit('/').next()?.to_ascii_lowercase();
                    if !tried.insert(alias.clone()) {
                        return None;
                    }
                    self.packages.entry("texture", &alias, || None)
                })
                .collect()
        });
        Lookup {
            requested: requested.to_owned(),
            candidates,
            package,
            offline,
        }
    }

    fn publish(&mut self, key: &str, requested: &str, decoded: Option<&Decoded>) {
        let Some(decoded) = decoded else {
            self.cache_missing_fallback(key, requested);
            return;
        };
        if let Some(entry) = &decoded.store {
            entry.store(decoded.raw.as_ref());
        }
        let mut raw = decoded.raw.clone();
        if let Some((cache, id)) = self.shared.as_ref().zip(decoded.shared_key.as_ref()) {
            raw = cache.publish_retail_texture_raw(id, raw);
            #[cfg(feature = "game_client")]
            self.shared_keys.insert(key.to_owned(), id.clone());
        }
        self.raw_cache.insert(key.to_owned(), raw);
    }

    fn resolved(&self, key: &str) -> bool {
        self.raw_cache.contains_key(key) || self.known_missing_textures.contains_key(key)
    }

    pub(in crate::assets) fn ensure_raw_texture_cached_sync(
        &mut self,
        archive: &mut ArchiveFileSystem,
        name: &str,
        mut dirs: Option<&mut TextureDirectories>,
    ) -> Result<String> {
        let requested = name.trim();
        if requested.is_empty() || requested.eq_ignore_ascii_case("none") {
            return Ok(MISSING_TEXTURE.to_owned());
        }
        let key = Self::normalize_texture_lookup_key(requested);
        if self.resolved(&key) {
            return Ok(key);
        }
        // Foreground requests can overtake a queued load without ever waiting.
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(job) = self.prefetch.remove(&key)
            && let Some(Ok(result)) = job.done.get()
            && job.snapshot.still_current(archive)
        {
            self.publish(&key, requested, result.as_ref());
            return Ok(key);
        }
        let plan = self.lookup(archive, requested, &key, dirs.as_deref_mut());
        let result = plan.decode(self.shared.as_ref(), |candidate| {
            let local = local_path(archive, candidate, dirs.as_deref_mut());
            let archive_only = local.is_none();
            Ok(archive
                .open_with_local(candidate, local)
                .ok()
                .map(|bytes| Source {
                    bytes,
                    archive_only,
                }))
        })?;
        self.publish(&key, requested, result.as_ref());
        Ok(key)
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) struct Pending {
    snapshot: crate::assets::archive::ArchiveReadSnapshot,
    done: Arc<std::sync::OnceLock<Result<Option<Decoded>>>>,
}

#[cfg(not(target_arch = "wasm32"))]
impl TextureManager {
    const PREFETCH_LIMIT: usize = 4;

    pub(in crate::assets) fn prefetch_frame_textures<'a>(
        &mut self,
        archive: &mut ArchiveFileSystem,
        names: impl Iterator<Item = &'a str>,
    ) {
        let mut dirs = TextureDirectories::default();
        for name in names {
            if self.prefetch.len() >= Self::PREFETCH_LIMIT {
                break;
            }
            let requested = name.trim();
            let key = Self::normalize_texture_lookup_key(requested);
            if key.is_empty()
                || key == "none"
                || self.resolved(&key)
                || self.prefetch.contains_key(&key)
            {
                continue;
            }
            let plan = self.lookup(archive, requested, &key, Some(&mut dirs));
            let snapshot = archive.concurrent_read_snapshot();
            let shared = self.shared.clone();
            let done = Arc::new(std::sync::OnceLock::new());
            self.prefetch.insert(
                key,
                Pending {
                    snapshot: snapshot.clone(),
                    done: done.clone(),
                },
            );
            rayon::spawn_fifo(move || {
                if Arc::strong_count(&done) == 1 {
                    return;
                }
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    plan.decode(shared.as_ref(), |candidate| {
                        let local = snapshot.resolve_texture(candidate);
                        Ok(snapshot
                            .read_texture(candidate, local.as_deref())?
                            .map(|bytes| Source {
                                bytes,
                                archive_only: local.is_none(),
                            }))
                    })
                }))
                .unwrap_or_else(|_| Err(anyhow!("background texture load panicked")));
                let _ = done.set(result);
            });
        }
    }

    pub(in crate::assets) fn try_prime_frame_texture(
        &mut self,
        archive: &mut ArchiveFileSystem,
        name: &str,
        dirs: &mut TextureDirectories,
    ) -> bool {
        let key = Self::normalize_texture_lookup_key(name);
        if key.is_empty() || key == "none" || self.resolved(&key) {
            return true;
        }
        if let Some(job) = self.prefetch.get(&key) {
            if job.snapshot.still_current(archive) {
                if job.done.get().is_none() {
                    return false;
                }
                // A snapshot I/O error must replay the complete serial search.
                return self
                    .ensure_raw_texture_cached_sync(archive, name, Some(dirs))
                    .is_ok();
            }
            self.prefetch.remove(&key);
        }
        // A replaced stream can leave four abandoned jobs. Always admit its head.
        if self.prefetch.len() >= Self::PREFETCH_LIMIT {
            self.prefetch.clear();
        }
        self.prefetch_frame_textures(archive, std::iter::once(name));
        false
    }
}
