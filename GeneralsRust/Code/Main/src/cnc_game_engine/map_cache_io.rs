//! Receiving archive/local file facts for one native MapCache owner.

use super::*;
use game_client::map_util::{DiskMapCacheIo, MapCacheIo};
use game_engine::common::system::file_system::FileInfo;
use std::collections::BTreeMap;

pub(crate) struct ReceivingMapCacheIo {
    assets: Arc<Mutex<crate::assets::manager::AssetManager>>,
}

impl std::fmt::Debug for ReceivingMapCacheIo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReceivingMapCacheIo").finish_non_exhaustive()
    }
}

impl ReceivingMapCacheIo {
    pub(crate) fn new(assets: Arc<Mutex<crate::assets::manager::AssetManager>>) -> Self {
        Self { assets }
    }

    fn normalize(path: &str) -> String {
        path.replace('\\', "/")
    }

    fn host_path(path: &str) -> PathBuf {
        PathBuf::from(Self::normalize(path))
    }

    fn direct_file(path: &str) -> Option<PathBuf> {
        let path = Self::host_path(path);
        path.is_file().then_some(path)
    }

    fn metadata_info(metadata: &std::fs::Metadata) -> FileInfo {
        let size = metadata.len();
        let timestamp = metadata
            .modified()
            .or_else(|_| metadata.created())
            .map(|time| {
                time.duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs()
            })
            .unwrap_or(0);
        FileInfo {
            size_high: ((size >> 32) & 0xffff_ffff) as i32,
            size_low: (size & 0xffff_ffff) as i32,
            timestamp_high: ((timestamp >> 32) & 0xffff_ffff) as i32,
            timestamp_low: (timestamp & 0xffff_ffff) as i32,
        }
    }

    fn scan_local_root(
        root: &Path,
        virtual_prefix: &str,
        out: &mut BTreeMap<String, String>,
    ) {
        let mut pending = vec![root.to_path_buf()];
        while let Some(dir) = pending.pop() {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    pending.push(path);
                    continue;
                }
                if !path
                    .extension()
                    .and_then(|extension| extension.to_str())
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("map"))
                {
                    continue;
                }
                let Ok(relative) = path.strip_prefix(root) else {
                    continue;
                };
                let relative = relative.to_string_lossy().replace('\\', "/");
                let virtual_path = format!(
                    "{}/{}",
                    virtual_prefix.trim_end_matches(['/', '\\']),
                    relative
                );
                out.entry(virtual_path.to_ascii_lowercase())
                    .or_insert(virtual_path);
            }
        }
    }
}

impl MapCacheIo for ReceivingMapCacheIo {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn create_directory(&mut self, path: &str) -> bool {
        std::fs::create_dir_all(Self::host_path(path)).is_ok()
    }

    fn does_file_exist(&mut self, path: &str) -> bool {
        if Self::direct_file(path).is_some() {
            return true;
        }
        let mut assets = self.assets.lock().unwrap_or_else(|e| e.into_inner());
        let archive = assets.archive_file_system_mut();
        archive.resolve_local_file(path).is_some() || archive.does_file_exist(path)
    }

    fn file_info(&mut self, path: &str) -> Option<FileInfo> {
        if let Some(path) = Self::direct_file(path) {
            return std::fs::metadata(path)
                .ok()
                .map(|metadata| Self::metadata_info(&metadata));
        }
        let mut assets = self.assets.lock().unwrap_or_else(|e| e.into_inner());
        let archive = assets.archive_file_system_mut();
        if let Some(local) = archive.resolve_local_file(path) {
            return std::fs::metadata(local)
                .ok()
                .map(|metadata| Self::metadata_info(&metadata));
        }
        // BIG entries carry no timestamp in the original archive index. Size is
        // the only metadata updateCache consumes before the CRC short-circuit.
        let bytes = archive.open_file_sync(path).ok()?;
        let size = bytes.len() as u64;
        Some(FileInfo {
            size_high: ((size >> 32) & 0xffff_ffff) as i32,
            size_low: (size & 0xffff_ffff) as i32,
            timestamp_high: 0,
            timestamp_low: 0,
        })
    }

    fn list_map_files(&mut self, directory: &str) -> Vec<String> {
        let normalized = Self::normalize(directory);
        let mut files = BTreeMap::new();
        let direct_root = Self::host_path(directory);
        Self::scan_local_root(&direct_root, &normalized, &mut files);

        let mut assets = self.assets.lock().unwrap_or_else(|e| e.into_inner());
        let archive = assets.archive_file_system_mut();
        if !Path::new(&normalized).is_absolute() {
            let roots = archive.local_search_roots().to_vec();
            for root in roots {
                Self::scan_local_root(&root.join(&normalized), &normalized, &mut files);
            }
        }
        let prefix = format!("{}/", normalized.trim_end_matches('/').to_ascii_lowercase());
        for path in archive.list_all_files() {
            let virtual_path = Self::normalize(&path);
            let key = virtual_path.to_ascii_lowercase();
            if key.starts_with(&prefix) && key.ends_with(".map") {
                files.entry(key).or_insert(virtual_path);
            }
        }
        files.into_values().collect()
    }

    fn read_file(&mut self, path: &str) -> Option<Vec<u8>> {
        if let Some(path) = Self::direct_file(path) {
            return std::fs::read(path).ok();
        }
        let mut assets = self.assets.lock().unwrap_or_else(|e| e.into_inner());
        assets.archive_file_system_mut().open_file_sync(path).ok()
    }

    fn write_text_file(&mut self, path: &str, contents: &str) -> bool {
        DiskMapCacheIo.write_text_file(path, contents)
    }
}

impl CnCGameEngine {
    /// Bind the one cache used by native replay/score startup paths to this
    /// application's admitted user-data root, text catalog, build policy, and
    /// archive service. Construction itself only stores those inputs; the
    /// original callback phase decides when updateCache runs.
    pub(crate) fn ensure_receiving_map_cache(
        &mut self,
    ) -> Arc<Mutex<game_client::map_util::MapCache>> {
        let inputs = {
            let recorder = self.game_logic.replay_pending.recorder_owned();
            recorder
                .owner_inputs()
                .expect("receiving Recorder inputs")
                .clone()
        };
        let user_map_dir = inputs
            .replay_directory
            .parent()
            .unwrap_or_else(|| std::path::Path::new("UserData"))
            .join("Maps")
            .to_string_lossy()
            .into_owned();
        let text_store = self.game_client.ensure_game_text_store();
        let text_lookup: game_client::map_util::MapCacheTextLookup =
            std::sync::Arc::new(move |tag| {
                text_store
                    .write()
                    .unwrap_or_else(|e| e.into_inner())
                    .fetch_csf_owned(tag)
            });
        let build_map_cache = self.command_line.options.contains_key("buildmapcache")
            || self.command_line.options.contains_key("buildcache");
        let application_assets = std::sync::Arc::clone(&self.application_assets);
        self.game_client.ensure_map_cache_manager_with(|| {
            game_client::map_util::MapCache::new_owned_with_policy(
                game_client::map_util::MapCachePolicy {
                    map_dir: "Maps".into(),
                    user_map_dir,
                    build_map_cache,
                    text_lookup,
                },
                Box::new(ReceivingMapCacheIo::new(application_assets)),
            )
        })
    }
}
