//! Map utility and cache helpers.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use crate::display::image::{Image, get_mapped_image_collection};
use crate::game_text::GameText;
use crate::gui::gadgets::{ListBox, ListBoxItemData};
use crate::gui::shell::Color as WindowColor;
use crate::message_stream::game_message::ICoord2D;

use game_engine::common::ascii_string::AsciiString;
use game_engine::common::crc::Crc;
use game_engine::common::global_data::global_data_arc;
use game_engine::common::ini::ini::{INI, INILoadType};
use game_engine::common::ini::ini_map_cache::{
    Coord3D, MapMetaData, Region3D, UnicodeString, WinTimeStamp,
    MapCache as CommonMapCache, get_map_cache, get_map_cache_mut, init_global_map_cache,
    set_game_text_provider,
};
use game_engine::common::skirmish_battle_honors::SkirmishBattleHonors;
use game_engine::common::system::file::FileAccess;
use game_engine::common::system::file_system::{FileInfo, FilenameList, get_file_system};
use game_engine::common::system::quoted_printable::ascii_string_to_quoted_printable;

use game_network::gamespy::ladder_defs::{
    LadderMapMeta, LadderMapProvider,
};
use game_engine::map_preview::{MapPreview, PreviewMarker};

const MAP_CACHE_NAME: &str = "MapCache.ini";
pub(crate) const MAP_EXTENSION: &str = "map";
const MAP_PREVIEW_DIR_SUFFIX: &str = "MapPreviews/";


/// Frozen file/policy admission for one MapCache owner.
pub type MapCacheTextLookup = Arc<dyn Fn(&str) -> (String, bool) + Send + Sync>;

#[derive(Clone)]
pub struct MapCachePolicy {
    pub map_dir: String,
    pub user_map_dir: String,
    pub build_map_cache: bool,
    /// CSF-first label lookup owned by the receiving application. The second
    /// result is the C++ `exists` flag.
    pub text_lookup: MapCacheTextLookup,
}

impl std::fmt::Debug for MapCachePolicy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MapCachePolicy")
            .field("map_dir", &self.map_dir)
            .field("user_map_dir", &self.user_map_dir)
            .field("build_map_cache", &self.build_map_cache)
            .finish_non_exhaustive()
    }
}

impl MapCachePolicy {
    fn legacy() -> Self {
        Self {
            map_dir: "Maps".into(),
            user_map_dir: build_user_map_dir(),
            build_map_cache: false,
            text_lookup: Arc::new(GameText::fetch_with_exists),
        }
    }

    fn isolated_fallback() -> Self {
        Self {
            map_dir: "Maps".into(),
            user_map_dir: "UserData/Maps".into(),
            build_map_cache: false,
            text_lookup: Arc::new(|tag| (format!("MISSING: '{tag}'"), false)),
        }
    }
}

/// Narrow file operations needed by the original updateCache pass. Production
/// implementations bind the receiving application's local/archive facts;
/// compatibility callers may still delegate to the legacy filesystem facade.
pub trait MapCacheIo: std::fmt::Debug + Send {
    fn as_any(&self) -> &dyn std::any::Any;
    fn create_directory(&mut self, path: &str) -> bool;
    fn does_file_exist(&mut self, path: &str) -> bool;
    fn file_info(&mut self, path: &str) -> Option<FileInfo>;
    fn list_map_files(&mut self, directory: &str) -> Vec<String>;
    fn read_file(&mut self, path: &str) -> Option<Vec<u8>>;
    fn write_text_file(&mut self, path: &str, contents: &str) -> bool;
}

#[derive(Debug, Default)]
struct CompatibilityMapCacheIo;

impl MapCacheIo for CompatibilityMapCacheIo {
    fn as_any(&self) -> &dyn std::any::Any { self }
    fn create_directory(&mut self, path: &str) -> bool {
        let file_system_ref = get_file_system();
        let mut file_system = file_system_ref.lock().unwrap_or_else(|e| e.into_inner());
        file_system.create_directory(AsciiString::from(path))
    }

    fn does_file_exist(&mut self, path: &str) -> bool {
        let file_system_ref = get_file_system();
        let file_system = file_system_ref.lock().unwrap_or_else(|e| e.into_inner());
        file_system.does_file_exist(path)
    }

    fn file_info(&mut self, path: &str) -> Option<FileInfo> {
        let file_system_ref = get_file_system();
        let file_system = file_system_ref.lock().unwrap_or_else(|e| e.into_inner());
        file_system.get_file_info(&AsciiString::from(path))
    }

    fn list_map_files(&mut self, directory: &str) -> Vec<String> {
        let _ = self;
        collect_map_files(directory)
    }

    fn read_file(&mut self, path: &str) -> Option<Vec<u8>> {
        read_file_bytes(path).ok()
    }

    fn write_text_file(&mut self, path: &str, contents: &str) -> bool {
        let file_system_ref = get_file_system();
        let mut file_system = file_system_ref.lock().unwrap_or_else(|e| e.into_inner());
        let Some(mut file) = file_system.open_file(
            path,
            FileAccess::WRITE
                .combine(FileAccess::CREATE)
                .combine(FileAccess::TRUNCATE)
                .combine(FileAccess::TEXT),
        ) else {
            return false;
        };
        file.print(contents).is_ok()
    }
}

/// Loose-disk owner used by isolated tests and headless standalone adapters.
/// Native receiving engines supply an archive-aware implementation instead.
#[derive(Debug, Default)]
pub struct DiskMapCacheIo;

impl DiskMapCacheIo {
    fn host_path(path: &str) -> PathBuf {
        PathBuf::from(path.replace('\\', "/"))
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
}

impl MapCacheIo for DiskMapCacheIo {
    fn as_any(&self) -> &dyn std::any::Any { self }
    fn create_directory(&mut self, path: &str) -> bool {
        std::fs::create_dir_all(Self::host_path(path)).is_ok()
    }

    fn does_file_exist(&mut self, path: &str) -> bool {
        Self::host_path(path).is_file()
    }

    fn file_info(&mut self, path: &str) -> Option<FileInfo> {
        std::fs::metadata(Self::host_path(path))
            .ok()
            .map(|metadata| Self::metadata_info(&metadata))
    }

    fn list_map_files(&mut self, directory: &str) -> Vec<String> {
        let root = Self::host_path(directory);
        let mut out = Vec::new();
        let mut pending = vec![root.clone()];
        while let Some(dir) = pending.pop() {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    pending.push(path);
                } else if path
                    .extension()
                    .and_then(|extension| extension.to_str())
                    .is_some_and(|extension| extension.eq_ignore_ascii_case(MAP_EXTENSION))
                {
                    out.push(path.to_string_lossy().replace('\\', "/"));
                }
            }
        }
        out.sort_by_key(|path| path.to_ascii_lowercase());
        out
    }

    fn read_file(&mut self, path: &str) -> Option<Vec<u8>> {
        std::fs::read(Self::host_path(path)).ok()
    }

    fn write_text_file(&mut self, path: &str, contents: &str) -> bool {
        let path = Self::host_path(path);
        if let Some(parent) = path.parent() {
            if std::fs::create_dir_all(parent).is_err() {
                return false;
            }
        }
        std::fs::write(path, contents).is_ok()
    }
}

#[derive(Default, Debug)]
pub struct TechAndSupplyImages {
    pub tech_positions: Vec<ICoord2D>,
    pub supply_positions: Vec<ICoord2D>,
}

#[cfg(test)]
thread_local! {
    static TEST_SUPPLY_AND_TECH_IMAGES: std::cell::RefCell<Option<Arc<Mutex<TechAndSupplyImages>>>> =
        const { std::cell::RefCell::new(None) };
    static TEST_MAP_CACHE: std::cell::RefCell<Option<Arc<Mutex<MapCache>>>> =
        const { std::cell::RefCell::new(None) };
}

pub fn get_supply_and_tech_image_locations() -> Arc<Mutex<TechAndSupplyImages>> {
    #[cfg(test)]
    {
        return TEST_SUPPLY_AND_TECH_IMAGES.with(|slot| {
            slot.borrow_mut()
                .get_or_insert_with(|| Arc::new(Mutex::new(TechAndSupplyImages::default())))
                .clone()
        });
    }
    #[cfg(not(test))]
    {
        Arc::new(Mutex::new(TechAndSupplyImages::default()))
    }
}

#[derive(Debug)]
enum MapCacheBacking {
    /// Compatibility facade for legacy callers that still expect C++ TheMapCache.
    Shared,
    /// Metadata owned by one receiving application/session.
    Owned(CommonMapCache),
}

#[derive(Debug)]
pub struct MapCache {
    policy: MapCachePolicy,
    io: Box<dyn MapCacheIo>,
    seen: HashMap<String, bool>,
    allowed_maps: HashSet<String>,
    backing: MapCacheBacking,
}

impl Default for MapCache {
    fn default() -> Self {
        Self::new()
    }
}

impl MapCache {
    pub fn new() -> Self {
        init_global_map_cache();
        let _ = set_game_text_provider(Arc::new(|tag| Some(GameText::fetch(tag))));
        Self::with_parts(
            MapCacheBacking::Shared,
            MapCachePolicy::legacy(),
            Box::new(CompatibilityMapCacheIo),
        )
    }

    /// Construct inert isolated metadata storage for tests/headless adapters.
    /// Native receiving engines use `new_owned_with_policy` so their admitted
    /// user-map root, cache policy, text catalog, and archive facts are explicit.
    pub fn new_owned() -> Self {
        Self::new_owned_with_policy(
            MapCachePolicy::isolated_fallback(),
            Box::<DiskMapCacheIo>::default(),
        )
    }

    pub fn new_owned_with_policy(policy: MapCachePolicy, io: Box<dyn MapCacheIo>) -> Self {
        Self::with_parts(MapCacheBacking::Owned(CommonMapCache::new()), policy, io)
    }

    fn with_parts(
        backing: MapCacheBacking,
        policy: MapCachePolicy,
        io: Box<dyn MapCacheIo>,
    ) -> Self {
        Self {
            policy,
            io,
            seen: HashMap::new(),
            allowed_maps: HashSet::new(),
            backing,
        }
    }

    fn with_cache<R>(&self, f: impl FnOnce(&CommonMapCache) -> R) -> R {
        match &self.backing {
            MapCacheBacking::Owned(cache) => f(cache),
            MapCacheBacking::Shared => {
                let cache = get_map_cache().expect("process map cache initialized");
                f(&cache)
            }
        }
    }

    fn with_cache_mut<R>(&mut self, f: impl FnOnce(&mut CommonMapCache) -> R) -> R {
        match &mut self.backing {
            MapCacheBacking::Owned(cache) => f(cache),
            MapCacheBacking::Shared => {
                let mut cache = get_map_cache_mut().expect("process map cache initialized");
                f(&mut cache)
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn insert_map_metadata_for_tests(&mut self, filename: String, metadata: MapMetaData) {
        self.with_cache_mut(|cache| cache.insert(filename, metadata));
    }

    pub fn update_cache(&mut self) {
        let _ = self.io.create_directory(&self.policy.user_map_dir.clone());

        let build_map_cache = match self.backing {
            MapCacheBacking::Owned(_) => self.policy.build_map_cache,
            // Preserve the legacy facade's live C++ GlobalData observation.
            MapCacheBacking::Shared => global_data_arc().read().writable.build_map_cache,
        };
        // MapUtil.cpp:441-453 — the first loadUserMaps() itself observes
        // m_buildMapCache; the later build-cache pass forces the same flag.
        if self.load_user_maps(build_map_cache) {
            self.write_cache_ini(true);
        }
        self.load_standard_maps();

        if build_map_cache {
            let _ = self.load_user_maps(true);
            self.write_cache_ini(false);
        }
    }

    pub fn get_map_dir(&self) -> &str {
        &self.policy.map_dir
    }

    pub fn get_user_map_dir(&self) -> &str {
        &self.policy.user_map_dir
    }

    pub fn get_map_extension(&self) -> &str {
        MAP_EXTENSION
    }

    pub fn add_shipping_map(&mut self, map_name: &str) {
        self.allowed_maps.insert(map_name.to_lowercase());
    }

    pub fn find_map(&self, map_name: &str) -> Option<MapMetaData> {
        // Cache keys are stored normalized (lowercase, forward slashes — the
        // shipping MapCache.ini decodes to backslash paths, the scan path
        // inserts forward-slash), so queries must normalize too. C++ Win32
        // lookups accept both separators case-insensitively.
        let map_name = normalize_path(map_name);
        self.with_cache(|cache| cache.get(&map_name).cloned())
    }

    /// The lobby needs only the limit, not a clone of every waypoint and label.
    pub(crate) fn player_limit(&self, map_name: &str) -> Option<i32> {
        let key = normalize_path(map_name);
        self.with_cache(|cache| cache.get(&key).map(|meta| meta.num_players))
    }

    pub(crate) fn default_map(&self, is_multiplayer: bool) -> String {
        self.with_cache(|cache| {
            cache.iter()
                .find(|(_, meta)| meta.is_multiplayer == is_multiplayer)
                .map(|(name, _)| name.clone())
                .unwrap_or_default()
        })
    }

    pub fn iter_maps(&self) -> Vec<(String, MapMetaData)> {
        self.with_cache(|cache| {
            cache
                .iter()
                .map(|(name, meta)| (name.clone(), meta.clone()))
                .collect()
        })
    }

    fn load_cache_ini(&mut self, path: &str) {
        let mut ini = INI::new();
        match &mut self.backing {
            MapCacheBacking::Owned(cache) => {
                let mut insert_map_metadata = |filename: String, mut metadata: MapMetaData| {
                    if !metadata.display_name.is_empty() {
                        metadata.file_name = filename.clone();
                        cache.insert(filename, metadata);
                    }
                };
                let text_lookup = self.policy.text_lookup.clone();
                let cache_lookup = move |tag: &str| {
                    let (text, _) = text_lookup(tag);
                    Some(text)
                };
                if let Some(bytes) = self.io.read_file(path) {
                    let contents = String::from_utf8_lossy(&bytes);
                    let _ = ini.with_inline_source_and_load_type(
                        &contents,
                        INILoadType::Overwrite,
                        |ini| {
                            ini.parse_current_file_with_map_cache_sink_and_lookup(
                                &mut insert_map_metadata,
                                &cache_lookup,
                            )
                        },
                    );
                }
            }
            MapCacheBacking::Shared => {
                let mut cache = get_map_cache_mut().expect("process map cache initialized");
                let mut insert_map_metadata = |filename: String, mut metadata: MapMetaData| {
                    if !metadata.display_name.is_empty() {
                        metadata.file_name = filename.clone();
                        cache.insert(filename, metadata);
                    }
                };
                let _ = ini.load_with_map_cache_sink(
                    path,
                    INILoadType::Overwrite,
                    &mut insert_map_metadata,
                );
            }
        }
    }

    fn load_standard_maps(&mut self) {
        let map_cache_path = PathBuf::from(&self.policy.map_dir).join(MAP_CACHE_NAME);
        let map_cache_path = map_cache_path.to_string_lossy().into_owned();
        let map_cache_exists = self.io.does_file_exist(&map_cache_path);
        if !map_cache_exists {
            return;
        }
        self.load_cache_ini(&map_cache_path);
    }

    fn load_user_maps(&mut self, build_map_cache: bool) -> bool {
        let map_dir = if build_map_cache {
            self.policy.map_dir.clone()
        } else {
            self.policy.user_map_dir.clone()
        };

        if !build_map_cache {
            let map_cache_path = PathBuf::from(&map_dir)
                .join(MAP_CACHE_NAME)
                .to_string_lossy()
                .into_owned();
            let map_cache_exists = self.io.does_file_exist(&map_cache_path);
            if map_cache_exists {
                self.load_cache_ini(&map_cache_path);
            }
        }

        self.mark_all_unseen();

        let file_list = self.io.list_map_files(&map_dir);
        let mut parsed_map = false;
        for filename in file_list {
            let map_path = normalize_path(&filename);
            if !is_map_in_expected_folder(&map_path) {
                continue;
            }

            let map_base = map_base_name(&map_path);
            if build_map_cache
                && !self.allowed_maps.is_empty()
                && !self.allowed_maps.contains(&map_base)
            {
                continue;
            }

            let file_info = self.io.file_info(&map_path);
            if let Some(info) = file_info {
                self.seen.insert(map_path.clone(), true);
                parsed_map |= self.add_map(&map_dir, &map_path, &info, build_map_cache);
            }
        }

        if self.clear_unseen_maps(&map_dir) {
            return true;
        }

        parsed_map
    }

    fn mark_all_unseen(&mut self) {
        self.seen.clear();
        let names = self.with_cache(|cache| {
            cache
                .get_map_names()
                .into_iter()
                .cloned()
                .collect::<Vec<String>>()
        });
        for name in names {
            self.seen.insert(name, false);
        }
    }

    fn clear_unseen_maps(&mut self, map_dir: &str) -> bool {
        let mut removed = false;
        let map_dir_norm = normalize_path(map_dir);
        let names = self.with_cache(|cache| {
            cache
                .get_map_names()
                .into_iter()
                .cloned()
                .collect::<Vec<String>>()
        });
        let mut remove_names = Vec::new();
        for name in names {
            let lower = normalize_path(&name);
            if !self.seen.get(&lower).copied().unwrap_or(false)
                && lower.starts_with(&map_dir_norm)
            {
                remove_names.push(lower);
            }
        }
        if !remove_names.is_empty() {
            self.with_cache_mut(|cache| {
                for name in &remove_names {
                    cache.remove(name);
                }
            });
            removed = true;
        }
        removed
    }

    fn add_map(
        &mut self,
        _dir_name: &str,
        map_path: &str,
        file_info: &FileInfo,
        is_official: bool,
    ) -> bool {
        let lower_path = normalize_path(map_path);

        if self.with_cache(|cache| {
            cache.get(&lower_path).is_some_and(|existing| {
                existing.filesize == file_info.size_low as u32 && existing.crc != 0
            })
        }) {
            return false;
        }

        let Some(file_bytes) = self.io.read_file(map_path) else {
            return false;
        };
        let Ok(preview) = read_map_preview(&file_bytes) else {
            return false;
        };

        let mut metadata = MapMetaData::new();
        metadata.file_name = lower_path.clone();
        metadata.filesize = file_info.size_low as u32;
        metadata.is_official = is_official;
        metadata.timestamp = WinTimeStamp::new(file_info.timestamp_low, file_info.timestamp_high);

        let num_players = preview.count_start_spots() as i32;
        metadata.num_players = num_players;
        metadata.is_multiplayer = num_players >= 2;
        metadata.extent = preview.extent;
        metadata.waypoints = preview
            .waypoints
            .into_iter()
            .map(|(name, position)| (name, to_ini_coord3d(position)))
            .collect();
        metadata.supply_positions = preview.supply_positions.into_iter().map(to_ini_coord3d).collect();
        metadata.tech_positions = preview.tech_positions.into_iter().map(to_ini_coord3d).collect();
        metadata.crc = Crc::from_buffer(&file_bytes).get();
        metadata.name_lookup_tag = preview.name_lookup_tag;

        let text_lookup = self.policy.text_lookup.clone();
        let display_name = compute_display_name(
            &metadata,
            map_path,
            &text_lookup,
            self.io.as_mut(),
        );
        metadata.display_name = display_name;

        self.with_cache_mut(|cache| cache.insert(lower_path, metadata));

        true
    }

    fn write_cache_ini(&mut self, user_dir: bool) {
        let map_dir = if !user_dir {
            self.policy.map_dir.clone()
        } else {
            self.policy.user_map_dir.clone()
        };

        let _ = self.io.create_directory(&map_dir);
        let map_cache_path = PathBuf::from(&map_dir).join(MAP_CACHE_NAME);
        let mut contents = format!(
            "; FILE: {} /////////////////////////////////////////////////////////////\n",
            map_cache_path.to_string_lossy()
        );
        contents.push_str("; This INI file is auto-generated - do not modify\n");
        contents.push_str(
            "; /////////////////////////////////////////////////////////////////////////////\n",
        );

        let map_dir_norm = normalize_path(&map_dir);
        self.with_cache(|cache| {
            for (name, meta) in cache.iter() {
                let lower = normalize_path(name);
                if !lower.starts_with(&map_dir_norm) {
                    continue;
                }
                let qp_name = ascii_string_to_quoted_printable(name);
                contents.push_str(&format!("\nMapCache {}\n", qp_name));
                contents.push_str(&format!("  fileSize = {}\n", meta.filesize));
                contents.push_str(&format!("  fileCRC = {}\n", meta.crc));
                contents.push_str(&format!(
                    "  timestampLo = {}\n",
                    meta.timestamp.low_time_stamp
                ));
                contents.push_str(&format!(
                    "  timestampHi = {}\n",
                    meta.timestamp.high_time_stamp
                ));
                contents.push_str(&format!(
                    "  isOfficial = {}\n",
                    if meta.is_official { "yes" } else { "no" }
                ));
                contents.push_str(&format!(
                    "  isMultiplayer = {}\n",
                    if meta.is_multiplayer { "yes" } else { "no" }
                ));
                contents.push_str(&format!("  numPlayers = {}\n", meta.num_players));
                contents.push_str(&format!(
                    "  extentMin = X:{:.2} Y:{:.2} Z:{:.2}\n",
                    meta.extent.lo.x, meta.extent.lo.y, meta.extent.lo.z
                ));
                contents.push_str(&format!(
                    "  extentMax = X:{:.2} Y:{:.2} Z:{:.2}\n",
                    meta.extent.hi.x, meta.extent.hi.y, meta.extent.hi.z
                ));
                contents.push_str(&format!("  nameLookupTag = {}\n", meta.name_lookup_tag));

                for (waypoint, pos) in &meta.waypoints {
                    contents.push_str(&format!(
                        "  {} = X:{:.2} Y:{:.2} Z:{:.2}\n",
                        waypoint, pos.x, pos.y, pos.z
                    ));
                }
                for pos in &meta.tech_positions {
                    contents.push_str(&format!(
                        "  techPosition = X:{:.2} Y:{:.2} Z:{:.2}\n",
                        pos.x, pos.y, pos.z
                    ));
                }
                for pos in &meta.supply_positions {
                    contents.push_str(&format!(
                        "  supplyPosition = X:{:.2} Y:{:.2} Z:{:.2}\n",
                        pos.x, pos.y, pos.z
                    ));
                }
                contents.push_str("END\n\n");
            }
        });
        let _ = self
            .io
            .write_text_file(map_cache_path.to_string_lossy().as_ref(), &contents);
    }

    #[cfg(test)]
    fn io_debug_events_for_tests(&self) -> Vec<String> {
        self.io
            .as_any()
            .downcast_ref::<owned_cache_tests::MemoryMapCacheIo>()
            .map(|io| io.events.clone())
            .unwrap_or_default()
    }

    #[cfg(test)]
    fn io_debug_file_for_tests(&self, path: &str) -> String {
        self.io
            .as_any()
            .downcast_ref::<owned_cache_tests::MemoryMapCacheIo>()
            .and_then(|io| io.files.get(&normalize_path(path)))
            .map(|bytes| String::from_utf8_lossy(bytes).into_owned())
            .unwrap_or_default()
    }

    pub fn has_map(&self, map_name: &str) -> bool {
        let map_name = normalize_path(map_name);
        self.with_cache(|cache| cache.get(&map_name).is_some())
    }

    pub fn has_map_cpp_key(&self, map_name: &str) -> bool {
        self.has_map(map_name)
    }
}

pub fn get_map_cache_manager() -> Arc<Mutex<MapCache>> {
    #[cfg(test)]
    let cache = TEST_MAP_CACHE.with(|slot| {
        slot.borrow_mut()
            .get_or_insert_with(|| Arc::new(Mutex::new(MapCache::new())))
            .clone()
    });
    #[cfg(not(test))]
    let cache = Arc::new(Mutex::new(MapCache::new()));
    cache
}

struct MapCacheLadderProvider;

impl LadderMapProvider for MapCacheLadderProvider {
    fn map_dir(&self) -> String {
        let cache = get_map_cache_manager();
        let cache_guard = cache.lock().unwrap_or_else(|e| e.into_inner());
        cache_guard.get_map_dir().to_owned()
    }

    fn find_map(&self, map_path: &str) -> Option<LadderMapMeta> {
        let cache = get_map_cache_manager();
        let mut cache_guard = cache.lock().unwrap_or_else(|e| e.into_inner());
        cache_guard.update_cache();
        cache_guard.find_map(map_path).map(|meta| LadderMapMeta {
            display_name: meta.display_name.as_str().to_string(),
            num_players: meta.num_players,
        })
    }
}

/// The map catalogue a ladder list filters its maps through; the caller that
/// builds the list owns it (no process-wide registration).
pub fn ladder_map_provider() -> impl LadderMapProvider {
    MapCacheLadderProvider
}

fn map_list_display_name(path: &str, meta: &MapMetaData) -> String {
    let cached = meta.display_name.as_str();
    if !cached.is_empty() && !cached.starts_with("MISSING:") {
        return cached.to_owned();
    }
    let (localized, has_localized_name) = GameText::fetch_with_exists(&meta.name_lookup_tag);
    let display = if has_localized_name && !localized.trim().is_empty() {
        localized
    } else {
        let filename = path.rsplit(['/', '\\']).next().unwrap_or(path);
        let stem = filename.rsplit_once('.').map_or(filename, |(stem, _)| stem);
        stem.split_whitespace()
            .map(|word| {
                let mut chars = word.chars();
                chars.next().into_iter().flat_map(char::to_uppercase)
                    .chain(chars).collect::<String>()
            })
            .collect::<Vec<_>>()
            .join(" ")
    };
    if meta.num_players >= 2 {
        format!("{display} ({})", meta.num_players)
    } else {
        display
    }
}

pub fn populate_map_listbox(
    listbox: &mut ListBox,
    use_system_maps: bool,
    is_multiplayer: bool,
    map_to_select: Option<&str>,
) -> i32 {
    listbox.clear();
    populate_map_listbox_no_reset(listbox, use_system_maps, is_multiplayer, map_to_select)
}

pub fn populate_map_listbox_no_reset(
    listbox: &mut ListBox,
    use_system_maps: bool,
    is_multiplayer: bool,
    map_to_select: Option<&str>,
) -> i32 {
    let cache = get_map_cache_manager();
    let mut cache_guard = cache.lock().unwrap_or_else(|e| e.into_inner());
    cache_guard.update_cache();
    append_cached_maps(&cache_guard, listbox, use_system_maps, is_multiplayer, map_to_select)
}

/// Append one category from the receiving menu's already updated map catalog.
pub(crate) fn append_cached_maps(
    cache_guard: &MapCache,
    listbox: &mut ListBox,
    use_system_maps: bool,
    is_multiplayer: bool,
    map_to_select: Option<&str>,
) -> i32 {
    const EASY_AI: i32 = 2;
    const MED_AI: i32 = 3;
    const BRUTAL_AI: i32 = 4;

    let map_dir = if use_system_maps {
        cache_guard.get_map_dir().to_owned()
    } else {
        cache_guard.get_user_map_dir().to_owned()
    };
    let map_dir_norm = normalize_path(&map_dir);

    let mut entries = Vec::new();
    for (name, meta) in cache_guard.iter_maps() {
        let name_norm = normalize_path(&name);
        if !name_norm.starts_with(&map_dir_norm) {
            continue;
        }
        if meta.is_multiplayer != is_multiplayer {
            continue;
        }
        if is_banned_map(&name_norm) {
            continue;
        }
        entries.push((
            meta.num_players,
            map_list_display_name(&name, &meta),
            name,
        ));
    }

    entries.sort_by(|a, b| {
        let players = a.0.cmp(&b.0);
        if players != std::cmp::Ordering::Equal {
            return players;
        }
        a.1.to_lowercase().cmp(&b.1.to_lowercase())
    });

    let num_columns = listbox.columns().max(1) as usize;
    let mut honors = if num_columns > 1 && is_multiplayer {
        Some(SkirmishBattleHonors::new())
    } else {
        None
    };
    let mut easy_image: Option<String> = None;
    let mut medium_image: Option<String> = None;
    let mut brutal_image: Option<String> = None;
    let mut max_brutal_image: Option<String> = None;
    let mut image_width: u32 = 10;
    let mut image_height: u32 = 10;
    if honors.is_some() {
        if let Some(collection) = get_mapped_image_collection().try_read() {
            if let Some(image) = collection.find_image_by_name("Star-Bronze") {
                easy_image = Some(image.get_name().to_string());
            }
            if let Some(image) = collection.find_image_by_name("Star-Silver") {
                medium_image = Some(image.get_name().to_string());
            }
            if let Some(image) = collection.find_image_by_name("Star-Gold") {
                brutal_image = Some(image.get_name().to_string());
                image_width = image.get_image_width().max(1) as u32;
                image_height = image_width;
            }
            if let Some(image) = collection.find_image_by_name("RedYell_Star") {
                max_brutal_image = Some(image.get_name().to_string());
            }
        }
        let column_widths = listbox.column_widths();
        if let Some(first_width) = column_widths.first() {
            image_width = image_width.min(*first_width);
            image_height = image_width;
        }
    }

    let mut selection_index: i32 = 0;
    let map_to_select = map_to_select.map(normalize_path);
    for (index, entry) in entries.iter().enumerate() {
        let id = index as i32;
        let row = listbox.add_item_with_data_and_color(
            id,
            &entry.1,
            Some(ListBoxItemData::Text(entry.2.clone())),
            Some(WindowColor::new(255, 255, 255, 255)),
        );
        if num_columns > 1 {
            let (image_name, item_data) = if let Some(honors) = honors.as_ref() {
                let num_easy = honors.get_endurance_medal(&entry.2, EASY_AI);
                let num_med = honors.get_endurance_medal(&entry.2, MED_AI);
                let num_brutal = honors.get_endurance_medal(&entry.2, BRUTAL_AI);
                let max_brutal_slots = entries[index].0.saturating_sub(1);
                if num_brutal > 0 {
                    if num_brutal == max_brutal_slots {
                        (max_brutal_image.clone(), 4)
                    } else {
                        (brutal_image.clone(), 3)
                    }
                } else if num_med > 0 {
                    (medium_image.clone(), 2)
                } else if num_easy > 0 {
                    (easy_image.clone(), 1)
                } else {
                    (None, 0)
                }
            } else {
                (None, 0)
            };

            let image_name = image_name.unwrap_or_default();
            let _ = listbox.set_item_column_data(
                row,
                0,
                ListBoxItemData::Image {
                    name: image_name,
                    width: image_width,
                    height: image_height,
                    text: None,
                },
            );
            let text_column = num_columns.saturating_sub(1);
            if text_column != 0 {
                let _ = listbox.set_item_column_data(
                    row,
                    text_column,
                    ListBoxItemData::Text(entry.1.clone()),
                );
                let _ = listbox.set_item_column_color(
                    row,
                    text_column,
                    Some(WindowColor::new(255, 255, 255, 255)),
                );
            }
            let _ = listbox.set_item_column_user_data(
                row,
                1,
                Some(ListBoxItemData::Integer(item_data)),
            );
        }
        if map_to_select
            .as_ref()
            .map(|s| s == &normalize_path(&entry.2))
            == Some(true)
        {
            selection_index = index as i32;
        }
    }

    if !entries.is_empty() {
        listbox.set_selected_indices(&[selection_index as usize]);
        let top = listbox.get_top_visible_entry();
        let bottom = listbox.get_bottom_visible_entry();
        if selection_index >= bottom {
            let rows = bottom.saturating_sub(top).max(1);
            let new_top = selection_index.saturating_sub(rows / 2).max(0);
            listbox.set_top_visible_entry(new_top);
        }
    }

    selection_index
}

pub fn is_valid_map(map_name: &str, is_multiplayer: bool) -> bool {
    let cache = get_map_cache_manager();
    let mut cache_guard = cache.lock().unwrap_or_else(|e| e.into_inner());
    cache_guard.update_cache();
    let map_name = normalize_path(map_name);
    cache_guard
        .find_map(&map_name)
        .map(|meta| meta.is_multiplayer == is_multiplayer)
        .unwrap_or(false)
}

pub fn get_default_map(is_multiplayer: bool) -> String {
    let cache = get_map_cache_manager();
    let mut cache_guard = cache.lock().unwrap_or_else(|e| e.into_inner());
    cache_guard.update_cache();
    cache_guard.default_map(is_multiplayer)
}

pub fn get_default_official_map() -> String {
    let cache = get_map_cache_manager();
    let mut cache_guard = cache.lock().unwrap_or_else(|e| e.into_inner());
    cache_guard.update_cache();
    let mut names: Vec<_> = cache_guard
        .iter_maps()
        .into_iter()
        .filter(|(_, meta)| meta.is_multiplayer && meta.is_official)
        .map(|(name, _)| name)
        .collect();
    names.sort();
    names.first().cloned().unwrap_or_default()
}

pub fn is_official_map(map_name: &str) -> bool {
    let cache = get_map_cache_manager();
    let mut cache_guard = cache.lock().unwrap_or_else(|e| e.into_inner());
    cache_guard.update_cache();
    let map_name = normalize_path(map_name);
    cache_guard
        .find_map(&map_name)
        .map(|meta| meta.is_official)
        .unwrap_or(false)
}

pub fn get_map_preview_image(map_name: &str) -> Option<String> {
    let map_name = map_name.trim().replace('\\', "/");
    if map_name.is_empty() {
        return None;
    }

    // C++ getMapPreviewImage (MapUtil.cpp:1121-1163) queries
    // `TheFileSystem->doesFileExist(tgaName)` on the map name with the .map
    // extension swapped for .tga; Win32 accepts '\' and '/' interchangeably.
    // The POSIX LocalFileSystem treats '\' as a plain filename byte, so the
    // canonical forward-slash form is required for the search-path walk
    // (extracted roots register `.../MapsZH`, i.e. `Maps/<Map>/<Map>.tga`).
    let tga_path = replace_extension(&map_name, "tga");
    if !file_exists(&tga_path) {
        return None;
    }

    let portable_name = sanitize_preview_name(&map_name);
    let preview_filename = format!("{}.tga", portable_name);
    let preview_dir = build_map_preview_dir();
    let preview_path = PathBuf::from(&preview_dir).join(&preview_filename);

    let preview_file_path = preview_path.to_string_lossy();
    if !file_exists(&preview_file_path) {
        copy_from_file_system(&tga_path, preview_file_path.as_ref()).ok()?;
    }

    let collection = get_mapped_image_collection();
    let mut collection_guard = collection.write();
    if collection_guard
        .find_image_by_name(&portable_name)
        .is_none()
    {
        // C++ MapUtil.cpp:1196-1205 leaves the image NULL when the copy fails;
        // returning Some here would hand the caller a named but never-hydrated
        // image (the slate missing-art fill) instead of the UnknownMap fallback.
        let image = Image::load_from_file(&preview_path, Some(portable_name.clone())).ok()?;
        collection_guard.add_image(image);
    }

    Some(portable_name)
}

pub fn parse_map_preview_chunk(
    _data: &[u8],
    _extent: Region3D,
    _target: &mut TechAndSupplyImages,
) -> bool {
    false
}

pub fn find_draw_positions(
    start_x: i32,
    start_y: i32,
    width: i32,
    height: i32,
    extent: Region3D,
) -> (ICoord2D, ICoord2D) {
    let extent_width = extent.hi.x - extent.lo.x;
    let extent_height = extent.hi.y - extent.lo.y;
    let ratio_width = extent_width / width as f32;
    let ratio_height = extent_height / height as f32;

    let mut ul = ICoord2D { x: 0, y: 0 };
    let mut lr = ICoord2D { x: 0, y: 0 };

    if ratio_width >= ratio_height {
        let radar_x = extent_width / ratio_width;
        let radar_y = extent_height / ratio_width;
        ul.x = 0;
        ul.y = ((height as f32 - radar_y) / 2.0_f32) as i32;
        lr.x = radar_x as i32;
        lr.y = height - ul.y;
    } else {
        let radar_x = extent_width / ratio_height;
        let radar_y = extent_height / ratio_height;
        ul.x = ((width as f32 - radar_x) / 2.0_f32) as i32;
        ul.y = 0;
        lr.x = width - ul.x;
        lr.y = radar_y as i32;
    }

    ul.x += start_x;
    ul.y += start_y;
    lr.x += start_x;
    lr.y += start_y;

    (ul, lr)
}

pub fn would_map_transfer(map_name: &str) -> bool {
    let map_name = normalize_path(map_name);
    let cache = get_map_cache_manager();
    let cache_guard = cache.lock().unwrap_or_else(|e| e.into_inner());
    map_name.starts_with(&normalize_path(cache_guard.get_user_map_dir()))
}

fn build_user_map_dir() -> String {
    let user_dir = global_data_arc().read().get_user_data_dir().to_string();
    let mut base = if user_dir.is_empty() {
        "UserData/".to_string()
    } else {
        user_dir
    };
    if !base.ends_with('/') && !base.ends_with('\\') {
        base.push('/');
    }
    base.push_str("Maps");
    base
}

fn build_map_preview_dir() -> String {
    let user_dir = global_data_arc().read().get_user_data_dir().to_string();
    let mut base = if user_dir.is_empty() {
        "UserData/".to_string()
    } else {
        user_dir
    };
    if !base.ends_with('/') && !base.ends_with('\\') {
        base.push('/');
    }
    base.push_str(MAP_PREVIEW_DIR_SUFFIX);
    base
}

fn normalize_path(path: &str) -> String {
    path.replace('\\', "/").to_lowercase()
}

fn replace_extension(path: &str, new_ext: &str) -> String {
    let mut path = path.to_string();
    if let Some(pos) = path.rfind('.') {
        path.truncate(pos + 1);
        path.push_str(new_ext);
        return path;
    }
    format!("{}.{}", path, new_ext)
}

fn is_map_in_expected_folder(path: &str) -> bool {
    let path = normalize_path(path);
    let filename = match path.rsplit('/').next() {
        Some(name) => name,
        None => return false,
    };
    let stem = filename.trim_end_matches(&format!(".{}", MAP_EXTENSION));
    let expected = format!("{}/{}", stem, filename);
    path.ends_with(&expected)
}

fn map_base_name(path: &str) -> String {
    let filename = path
        .rsplit('/')
        .next()
        .unwrap_or(path)
        .trim_end_matches(&format!(".{}", MAP_EXTENSION));
    filename.to_lowercase()
}

fn compute_display_name(
    metadata: &MapMetaData,
    map_path: &str,
    text_lookup: &MapCacheTextLookup,
    io: &mut dyn MapCacheIo,
) -> UnicodeString {
    let map_name_tag = metadata.name_lookup_tag.clone();

    if map_name_tag.is_empty() {
        let base = path_basename(map_path);
        let mut display = UnicodeString::new();
        display.translate(&base);
        if metadata.num_players >= 2 {
            let mut ext = UnicodeString::new();
            ext.format(" (%d)", metadata.num_players);
            display.concat(&ext);
        }
        return display;
    }

    // C++ MapUtil.cpp:717 initMapStringFile + fetch. The map's
    // strings live in a catalog owned by this lookup only, behind the
    // published CSF table (GameText.cpp CSF-first search order).
    let (csf, in_csf) = text_lookup(&map_name_tag);
    let localized = if in_csf {
        csf
    } else {
        let mut map_text = GameText::default();
        for path in map_string_file_candidates_for_map(map_path) {
            if let Some(bytes) = io.read_file(&path) {
                if let Ok(contents) = String::from_utf8(bytes) {
                    map_text.replace_map_strings(&contents);
                    break;
                }
            }
        }
        map_text.fetch_owned(&map_name_tag)
    };

    let mut display = UnicodeString::new();
    display.translate(&localized);
    if metadata.num_players >= 2 {
        let mut ext = UnicodeString::new();
        ext.format(" (%d)", metadata.num_players);
        display.concat(&ext);
    }
    display
}

fn path_basename(path: &str) -> String {
    path.rsplit(['/', '\\']).next().unwrap_or(path).to_string()
}

fn map_string_file_candidates_for_map(map_path: &str) -> [String; 2] {
    let mut dir = map_path.to_string();
    if let Some(pos) = dir.rfind('.') {
        dir.truncate(pos);
    }
    dir.push_str("/map.str");
    let mut alt = dir.clone();
    if let Some(pos) = alt.rfind('/') {
        alt.replace_range(pos + 1.., "Map.str");
    }
    [dir, alt]
}

pub(crate) fn read_map_preview(bytes: &[u8]) -> std::io::Result<MapPreview> {
    use game_engine::common::system::kind_of::KindOfMask;
    use game_engine::common::thing::template_lookup::find_template_or_initialize;

    MapPreview::read(bytes, |name| {
        let template = find_template_or_initialize(name)?;
        if template.is_kind_of_mask(KindOfMask::TECH_BUILDING.bits()) {
            Some(PreviewMarker::Tech)
        } else if template.is_kind_of_mask(KindOfMask::SUPPLY_SOURCE_ON_PREVIEW.bits()) {
            Some(PreviewMarker::Supply)
        } else {
            None
        }
    })
}

pub fn is_map_cached(map_name: &str) -> bool {
    let cache = get_map_cache_manager();
    let mut cache_guard = cache.lock().unwrap_or_else(|e| e.into_inner());
    cache_guard.update_cache();
    cache_guard.has_map(map_name)
}

pub fn refresh_map_cache() {
    let cache = get_map_cache_manager();
    let mut cache_guard = cache.lock().unwrap_or_else(|e| e.into_inner());
    cache_guard.update_cache();
}

pub fn is_map_cached_without_refresh(map_name: &str) -> bool {
    if map_name.is_empty() {
        return false;
    }

    let cache = get_map_cache_manager();
    let cache_guard = cache.lock().unwrap_or_else(|e| e.into_inner());
    cache_guard.has_map_cpp_key(map_name)
}

fn to_ini_coord3d(coord: generals_game_domain::primitives::Coord3D) -> Coord3D {
    Coord3D::new(coord.x, coord.y, coord.z)
}

fn read_file_bytes(filename: &str) -> Result<Vec<u8>, std::io::Error> {
    let file_system_ref = get_file_system();
    let mut file_system = file_system_ref.lock().unwrap_or_else(|e| e.into_inner());
    let mut file = file_system
        .open_file(filename, FileAccess::READ.combine(FileAccess::BINARY))
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "file not found"))?;
    file.read_entire_and_close()
}

fn copy_from_file_system(source: &str, dest: &str) -> Result<(), std::io::Error> {
    let data = read_file_bytes(source)?;
    // C++ copyFromBigToDir (MapUtil.cpp:1107-1113) opens the destination with
    // WRITE|CREATE on the real local disk, after createDirectory made the
    // preview dir (MapUtil.cpp:1166). The FileSystem open path here resolves
    // EXISTING files only, so a not-yet-existing preview could never be
    // created through it — create the parent dir and write locally.
    if let Some(parent) = std::path::Path::new(dest).parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    std::fs::write(dest, data)
}

fn file_exists(path: &str) -> bool {
    let file_system_ref = get_file_system();
    let file_system = file_system_ref.lock().unwrap_or_else(|e| e.into_inner());
    file_system.does_file_exist(path)
}

fn sanitize_preview_name(map_name: &str) -> String {
    let mut name = map_name.to_string();
    if let Some(pos) = name.rfind('.') {
        name.truncate(pos);
    }
    name.chars()
        .map(|c| {
            if c == '\\' || c == '/' || c == ':' {
                '_'
            } else {
                c
            }
        })
        .collect::<String>()
}

fn is_banned_map(map_name: &str) -> bool {
    let map_name = normalize_path(map_name);
    map_name.ends_with("maps/armored fury/armored fury.map")
        || map_name.ends_with("maps/scorched earth/scorched earth.map")
}

fn collect_map_files(map_dir: &str) -> Vec<String> {
    let mut filename_list = FilenameList::new();
    {
        let file_system_ref = get_file_system();
        let file_system = file_system_ref.lock().unwrap_or_else(|e| e.into_inner());
        file_system.get_file_list_in_directory(
            &AsciiString::from(map_dir),
            &AsciiString::from(&format!("*.{}", MAP_EXTENSION)),
            &mut filename_list,
            true,
        );
    }
    filename_list
        .into_iter()
        .map(|f| f.to_string())
        .collect::<Vec<_>>()
}

#[cfg(test)]
mod owned_cache_tests {
    use super::*;
    use game_engine::common::dict::Dict;
    use game_engine::common::name_key_generator::NameKeyGenerator;
    use game_engine::common::system::DataChunkOutput;
    use std::collections::BTreeMap;

    #[derive(Debug, Default)]
    pub(super) struct MemoryMapCacheIo {
        pub(super) files: BTreeMap<String, Vec<u8>>,
        pub(super) events: Vec<String>,
    }

    impl MemoryMapCacheIo {
        fn key(path: &str) -> String {
            normalize_path(path)
        }

        fn insert(&mut self, path: &str, bytes: Vec<u8>) {
            self.files.insert(Self::key(path), bytes);
        }
    }

    impl MapCacheIo for MemoryMapCacheIo {
        fn as_any(&self) -> &dyn std::any::Any { self }

        fn create_directory(&mut self, path: &str) -> bool {
            self.events.push(format!("create:{}", Self::key(path)));
            true
        }

        fn does_file_exist(&mut self, path: &str) -> bool {
            let key = Self::key(path);
            self.events.push(format!("exists:{key}"));
            self.files.contains_key(&key)
        }

        fn file_info(&mut self, path: &str) -> Option<FileInfo> {
            let key = Self::key(path);
            self.events.push(format!("info:{key}"));
            let size = self.files.get(&key)?.len() as u64;
            Some(FileInfo {
                size_high: ((size >> 32) & 0xffff_ffff) as i32,
                size_low: (size & 0xffff_ffff) as i32,
                timestamp_high: 0,
                timestamp_low: 123,
            })
        }

        fn list_map_files(&mut self, directory: &str) -> Vec<String> {
            let directory = Self::key(directory);
            self.events.push(format!("list:{directory}"));
            let prefix = format!("{directory}/");
            self.files
                .keys()
                .filter(|path| path.starts_with(&prefix) && path.ends_with(".map"))
                .cloned()
                .collect()
        }

        fn read_file(&mut self, path: &str) -> Option<Vec<u8>> {
            let key = Self::key(path);
            self.events.push(format!("read:{key}"));
            self.files.get(&key).cloned()
        }

        fn write_text_file(&mut self, path: &str, contents: &str) -> bool {
            let key = Self::key(path);
            self.events.push(format!("write:{key}"));
            self.insert(&key, contents.as_bytes().to_vec());
            true
        }
    }

    fn fixture_map(name_lookup_tag: Option<&str>) -> Vec<u8> {
        crate::test_support::ensure_ambient_host();
        let mut out = DataChunkOutput::new();
        out.open_data_chunk("HeightMapData", 1);
        out.write_int(5);
        out.write_int(3);
        out.close_data_chunk();

        let mut world = Dict::new();
        if let Some(tag) = name_lookup_tag {
            world.set_ascii_string(NameKeyGenerator::name_to_key("mapName"), tag);
        }
        out.open_data_chunk("WorldInfo", 1);
        out.write_dict(&world);
        out.close_data_chunk();
        out.into_ckmp_bytes()
    }

    fn missing_text_lookup() -> MapCacheTextLookup {
        Arc::new(|tag| (format!("MISSING: '{tag}'"), false))
    }

    #[test]
    fn owned_update_uses_explicit_order_text_and_peer_io() {
        fn owner_io(tag: &str, localized: &str) -> MemoryMapCacheIo {
            let mut io = MemoryMapCacheIo::default();
            io.insert(
                "user maps/shared/shared.map",
                fixture_map(Some(&format!("MAP:{tag}"))),
            );
            io.insert(
                "user maps/shared/shared/map.str",
                format!("MAP:{tag}\n\"{localized}\"\nEND\n").into_bytes(),
            );
            io.insert("user maps/fallback/fallback.map", fixture_map(None));
            io.insert("maps/official/official.map", fixture_map(Some("MAP:Official")));
            io.insert(
                "maps/mapcache.ini",
                br#"MapCache maps\official\official.map
  fileSize = 1
  fileCRC = 1
  timestampLo = 1
  timestampHi = 0
  isOfficial = yes
  isMultiplayer = no
  numPlayers = 1
  extentMin = X:0.00 Y:0.00 Z:0.00
  extentMax = X:10.00 Y:10.00 Z:0.00
  nameLookupTag = MAP:Official
END
"#
                .to_vec(),
            );
            io
        }

        fn owner(io: MemoryMapCacheIo) -> MapCache {
            MapCache::new_owned_with_policy(
                MapCachePolicy {
                    map_dir: "maps".into(),
                    user_map_dir: "user maps".into(),
                    build_map_cache: false,
                    text_lookup: missing_text_lookup(),
                },
                Box::new(io),
            )
        }

        let mut first = owner(owner_io("Owner", "Owner Title"));
        let mut second = owner(owner_io("Peer", "Peer Title"));
        first.update_cache();
        second.update_cache();

        let key = "user maps/shared/shared.map";
        assert_eq!(
            first.find_map(key).unwrap().display_name.as_str(),
            "Owner Title"
        );
        assert_eq!(
            second.find_map(key).unwrap().display_name.as_str(),
            "Peer Title"
        );
        assert_eq!(
            first.find_map("user maps/fallback/fallback.map").unwrap().display_name.as_str(),
            "fallback.map"
        );
        assert_eq!(
            first.find_map("maps/official/official.map").unwrap().display_name.as_str(),
            "MISSING: 'MAP:Official'"
        );
        let missing = first.find_map("maps/official/official.map").unwrap();
        assert_eq!(map_list_display_name("maps/official/official.map", &missing), "Official");

        let first_events = &first.io_debug_events_for_tests();
        let list_user = first_events.iter().position(|e| e == "list:user maps").unwrap();
        let write_user = first_events
            .iter()
            .position(|e| e == "write:user maps/mapcache.ini")
            .unwrap();
        let exists_shipping = first_events
            .iter()
            .position(|e| e == "exists:maps/mapcache.ini")
            .unwrap();
        assert!(list_user < write_user);
        assert!(write_user < exists_shipping);
        assert!(!first_events.iter().any(|e| e == "list:maps"));
        assert_eq!(
            first_events.iter().filter(|e| *e == "list:user maps").count(),
            1,
            "ordinary update scans user maps once before the replay directory scan"
        );

        let user_cache = first.io_debug_file_for_tests("user maps/mapcache.ini");
        assert!(user_cache.contains(&format!(
                "MapCache {}",
                ascii_string_to_quoted_printable(key)
            )));
        assert!(user_cache.contains("nameLookupTag = MAP:Owner"));
    }

    #[test]
    fn owned_constructor_is_inert_until_update() {
        let io = MemoryMapCacheIo::default();
        let cache = MapCache::new_owned_with_policy(
            MapCachePolicy {
                map_dir: "maps".into(),
                user_map_dir: "user maps".into(),
                build_map_cache: false,
                text_lookup: missing_text_lookup(),
            },
            Box::new(io),
        );
        assert!(cache.io_debug_events_for_tests().is_empty());
    }
    #[test]
    fn owned_build_cache_preserves_cpp_shipping_scan_order() {
        let mut io = MemoryMapCacheIo::default();
        io.insert("maps/official/official.map", fixture_map(Some("MAP:Official")));
        let mut cache = MapCache::new_owned_with_policy(
            MapCachePolicy {
                map_dir: "maps".into(),
                user_map_dir: "user maps".into(),
                build_map_cache: true,
                text_lookup: missing_text_lookup(),
            },
            Box::new(io),
        );
        cache.update_cache();
        let events = cache.io_debug_events_for_tests();
        let shipping_lists = events
            .iter()
            .enumerate()
            .filter(|(_, event)| **event == "list:maps")
            .map(|(index, _)| index)
            .collect::<Vec<_>>();
        assert_eq!(shipping_lists.len(), 2);
        let write_user = events
            .iter()
            .position(|event| event == "write:user maps/mapcache.ini")
            .unwrap();
        let write_shipping = events
            .iter()
            .position(|event| event == "write:maps/mapcache.ini")
            .unwrap();
        assert!(shipping_lists[0] < write_user);
        assert!(write_user < shipping_lists[1]);
        assert!(shipping_lists[1] < write_shipping);
    }

}
