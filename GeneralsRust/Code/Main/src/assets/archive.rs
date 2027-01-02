////////////////////////////////////////////////////////////////////////////////
//                                                                            //
//  (c) 2001-2003 Electronic Arts Inc.                                       //
//                                                                            //
////////////////////////////////////////////////////////////////////////////////

//! High-level archive facade built on top of the modernized core BIG loader.

use super::resolver::LiveAssetResolver;
use anyhow::{Context as _, Result, anyhow};
use game_engine::common::ascii_string::AsciiString;
use game_engine::common::system::archive_file_system as core;
use game_engine::common::system::big_file_system::BigArchiveReadSnapshot;
use log::{info, warn};
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
#[cfg(feature = "game_client")]
use ww3d_renderer_3d::rendering::texture_system::ArchiveFileReader;

/// Paths used by the loose-INI bootstrap when no receiving catalog is installed.
pub(crate) fn loose_bootstrap_ini_paths(file: &str, loose_dirs: &[&str]) -> Vec<PathBuf> {
    let extracted = [
        "extracted_big_files/INIZH/Data/INI",
        "extracted_big_files_v2/INIZH/Data/INI",
    ]
    .map(|dir| Path::new(dir).join(file));
    let mut paths = Vec::new();
    if let Some(root) = std::env::var_os("GENERALS_RETAIL_CONTENT_ROOT").map(PathBuf::from) {
        paths.extend(extracted.iter().map(|file| root.join(file)));
    }

    let relative: Vec<_> = extracted
        .iter()
        .map(|file| Path::new("windows_game").join(file))
        .chain(loose_dirs.iter().map(|dir| Path::new(dir).join(file)))
        .collect();
    paths.extend(relative.iter().cloned());
    if let Some(manifest) = std::env::var_os("CARGO_MANIFEST_DIR") {
        for dir in Path::new(&manifest).ancestors().take(6) {
            paths.extend(relative.iter().map(|file| dir.join(file)));
        }
    }

    let mut seen = std::collections::HashSet::new();
    paths.retain(|path| seen.insert(path.clone()));
    paths
}

/// An archive supplied by the application instead of a native install path.
#[derive(Clone, PartialEq, Eq)]
pub struct ArchiveImage {
    pub name: String,
    pub bytes: Arc<[u8]>,
}

/// Unity wrapper around the core archive system.
pub struct ArchiveFileSystem {
    core: core::ArchiveFileSystem,
    live_asset_resolver: LiveAssetResolver,
    /// Ordered search paths the last `init` probe registered, exactly as
    /// pushed into the core. Recorded so a second archive owner in the same
    /// application boot can reproduce the probe byte-for-byte instead of
    /// re-walking the install layout (sibling scans, Downloads probing).
    scan_probe_list: Vec<PathBuf>,
    /// Disk archives the startup scan mounted during the last
    /// `init_with_images`, captured before application image mounts.
    /// Per-application adoption uses these to prove the construction still
    /// reflects on-disk reality (boot's legacy-duplicate cleanup is the one
    /// mutation that can invalidate a scan captured moments earlier).
    scan_mounted_paths: Vec<PathBuf>,
    /// Retain the same immutable byte handles as the mounts. Matching only
    /// names and lengths would reuse stale data after a same-size edit.
    init_images: Vec<ArchiveImage>,
    // The explicit user choice belongs to this archive owner. Reusing the
    // startup scan must not mount an already selected BIG a second time.
    selected_mod: Option<PathBuf>,
}

/// A burst of material loads shares the same few directory prefixes. Probe
/// each directory once per forward frame, retaining root priority. Individual
/// files still go through the normal case-aware resolver and loose-first read.
#[derive(Default)]
pub(crate) struct TextureDirectories {
    prefixes: HashMap<PathBuf, Vec<TextureDirectory>>,
}

struct TextureDirectory {
    path: PathBuf,
    #[cfg(target_os = "macos")]
    folds_case: bool,
}

impl TextureDirectories {
    pub(crate) fn clear(&mut self) {
        self.prefixes.clear();
    }

    fn resolve(&mut self, resolver: &LiveAssetResolver, name: &str) -> Option<PathBuf> {
        let relative = PathBuf::from(name.replace('\\', "/"));
        let Some((prefix, leaf)) = relative.parent().zip(relative.file_name()) else {
            return resolve_local_file_with_resolver(resolver, name).map(|(path, _)| path);
        };
        if relative.is_absolute() || relative.components().any(|c| c == std::path::Component::ParentDir) {
            return resolve_local_file_with_resolver(resolver, name).map(|(path, _)| path);
        }
        let dirs = self.prefixes.entry(prefix.to_owned()).or_insert_with(|| {
            resolver.roots().iter().filter_map(|root| {
                let dir = root.join(prefix);
                let dir = if dir.as_os_str().is_empty() { PathBuf::from(".") } else { dir };
                let path = resolver.first_existing_candidate(&[dir]).filter(|path| path.is_dir())?;
                Some(TextureDirectory {
                    #[cfg(target_os = "macos")]
                    folds_case: game_engine::common::system::local_file_system::folds_case(&path),
                    path,
                })
            }).collect()
        });
        dirs.iter().find_map(|dir| {
            let path = dir.path.join(leaf);
            #[cfg(target_os = "macos")]
            if dir.folds_case {
                return path.is_file().then_some(path);
            }
            let (file, metadata) = super::resolver::resolve_with_metadata(&path)?;
            metadata.is_file().then_some(file)
        })
    }
}

#[test]
fn texture_directories_keep_priority_and_refresh_between_frames() {
    let root = tempfile::tempdir().unwrap();
    let first = root.path().join("mod");
    let second = root.path().join("base");
    std::fs::create_dir_all(second.join("art")).unwrap();
    std::fs::write(second.join("art/a.dds"), b"base").unwrap();
    let resolver = LiveAssetResolver::new([first.clone(), second]);
    let mut dirs = TextureDirectories::default();
    assert!(dirs.resolve(&resolver, "Art/missing.dds").is_none());
    assert_eq!(std::fs::read(dirs.resolve(&resolver, "Art/A.dds").unwrap()).unwrap(), b"base");
    std::fs::create_dir_all(first.join("Art")).unwrap();
    std::fs::write(first.join("Art/a.dds"), b"mod").unwrap();
    dirs.clear();
    assert_eq!(std::fs::read(dirs.resolve(&resolver, "Art/a.dds").unwrap()).unwrap(), b"mod");
}

/// Check roots lazily in mount order. A generated or truncated INI must not
/// shadow a valid later loose file or BIG member.
fn select_local_file(
    roots: &[PathBuf],
    filename: &str,
    resolve: impl Fn(&Path) -> Option<(PathBuf, std::fs::Metadata)>,
) -> Option<(PathBuf, std::fs::Metadata)> {
    let relative = PathBuf::from(filename.replace('\\', "/"));
    let candidate = |path: &Path| {
        let (file, metadata) = resolve(path)?;
        (metadata.is_file()
            && game_engine::common::system::install_layout::ini_loose_override_is_authoritative(&file))
            .then_some((file, metadata))
    };
    if relative.is_absolute() {
        candidate(&relative)
    } else {
        roots.iter().find_map(|root| candidate(&root.join(&relative)))
    }
}

fn resolve_local_file_with_resolver(
    resolver: &LiveAssetResolver,
    filename: &str,
) -> Option<(PathBuf, std::fs::Metadata)> {
    select_local_file(resolver.roots(), filename, super::resolver::resolve_with_metadata)
}

fn resolve_local_file_uncached(roots: &[PathBuf], filename: &str) -> Option<PathBuf> {
    // Worker snapshots cannot borrow the main thread's directory cache.
    use game_engine::common::system::local_file_system::LocalFileSystem;
    select_local_file(roots, filename, LocalFileSystem::resolve_existing_path_with_metadata)
        .map(|(path, _)| path)
}

/// FileSystem.cpp:142-157. Only failure to open the selected loose file
/// permits a BIG fallback. A read failure after opening it is authoritative.
fn read_selected_local(local: Option<&Path>) -> Result<Option<Vec<u8>>> {
    let Some(path) = local else { return Ok(None) };
    let Ok(mut file) = std::fs::File::open(path) else {
        return Ok(None);
    };
    let mut data = Vec::new();
    file.read_to_end(&mut data)
        .map_err(|e| anyhow!("Failed to read local asset file '{}': {e}", path.display()))?;
    Ok(Some(data))
}

/// Concurrent read view of one high-level archive owner. It carries an
/// immutable copy of the owner's ordered local/extracted roots plus a
/// generation-validated BIG snapshot, so worker threads can reproduce
/// `open_file_sync` byte selection without holding the owner's mutex. Loose
/// bytes are still read at access time exactly as in the serial path.
/// Recapture after mount/root mutation.
#[derive(Clone)]
pub struct ArchiveReadSnapshot {
    archive: Arc<BigArchiveReadSnapshot>,
    local_roots: Vec<PathBuf>,
}

impl ArchiveReadSnapshot {
    /// BIG mount generation captured by this owner-level read view.
    pub(crate) fn archive_generation(&self) -> u64 {
        self.archive.generation()
    }

    /// Ordered local/extracted roots captured by this owner-level read view.
    pub(crate) fn local_search_roots(&self) -> &[PathBuf] {
        &self.local_roots
    }

    /// Read one virtual file with the same loose-file-first selection as
    /// [`ArchiveFileSystem::open_file_sync`]. A loose open failure falls through
    /// to the archive exactly as the serial path does; a read failure after a
    /// successful loose open remains an error.
    pub fn read_file(&self, filename: &str) -> Result<Option<Vec<u8>>> {
        let local = self.resolve_texture(filename);
        self.read_texture(filename, local.as_deref())
    }

    /// A mount generation can repeat on another owner, and search roots can
    /// change independently of BIG mounts. Check both before admitting a read.
    pub(super) fn still_current(&self, archive: &mut ArchiveFileSystem) -> bool {
        self.archive_generation() == archive.archive_mount_generation()
            && self.local_search_roots() == archive.local_search_roots()
            && Arc::ptr_eq(&self.archive, &archive.archive_read_snapshot())
    }

    /// Speculative reads resolve only candidates actually visited, without
    /// borrowing the render thread's directory cache.
    pub(super) fn resolve_texture(&self, name: &str) -> Option<PathBuf> {
        resolve_local_file_uncached(&self.local_roots, name)
    }

    /// Use the selected path for both the read and cache eligibility.
    pub(super) fn read_texture(
        &self,
        filename: &str,
        local: Option<&Path>,
    ) -> Result<Option<Vec<u8>>> {
        if let Some(data) = read_selected_local(local)? {
            return Ok(Some(data));
        }
        self.archive.read_file(filename).map_err(anyhow::Error::from)
    }

    /// Read one virtual definition source with the same selection contract as
    /// [`ArchiveFileSystem::read_optional_definition_source`]: a selected loose
    /// file is authoritative even when its read fails, while archive absence is
    /// a miss rather than an error.
    pub(crate) fn read_optional_definition_source(
        &self,
        filename: &str,
    ) -> Result<Option<Vec<u8>>> {
        if let Some(path) = resolve_local_file_uncached(&self.local_roots, filename) {
            return std::fs::read(&path).map(Some).map_err(|error| {
                anyhow!(
                    "Failed to read selected definition source '{}': {error}",
                    path.display()
                )
            });
        }
        self.archive.read_file(filename).map_err(anyhow::Error::from)
    }
}

fn is_non_install_workspace_dir(dir: &Path) -> bool {
    dir.file_name()
        .is_some_and(|name| name.to_string_lossy().starts_with('.'))
        || dir.join(".git").exists()
        || dir.join("Cargo.toml").exists()
        || dir.join("GeneralsRust").is_dir()
        || dir.join("GeneralsMD").is_dir()
}

fn dir_has_direct_big_file(dir: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return false;
    };
    entries.flatten().any(|entry| {
        let path = entry.path();
        path.is_file()
            && path
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("big"))
    })
}

fn looks_like_sibling_base_generals_install(dir: &Path) -> bool {
    if is_non_install_workspace_dir(dir) {
        return false;
    }
    dir_has_direct_big_file(dir)
        || dir_has_direct_big_file(&dir.join("Data"))
        || dir_has_direct_big_file(&dir.join("data"))
}

impl Default for ArchiveFileSystem {
    fn default() -> Self {
        Self::new()
    }
}

impl ArchiveFileSystem {
    /// Construct a new archive facade.
    pub fn new() -> Self {
        Self {
            core: core::ArchiveFileSystem::new(),
            live_asset_resolver: LiveAssetResolver::new(super::resolver::default_asset_roots()),
            scan_probe_list: Vec::new(),
            scan_mounted_paths: Vec::new(),
            init_images: Vec::new(),
            selected_mod: None,
        }
    }

    /// Ordered install-layout probe: every search path the default scan
    /// would register, in registration order, after existence filtering and
    /// case-insensitive dedup. Pure function of process env and filesystem
    /// state, factored out so a second archive owner in the same application
    /// boot can replay the exact probe result instead of re-walking the
    /// sibling/install directory trees.
    fn compute_default_search_paths() -> Vec<PathBuf> {
        fn push_install_layout_paths(push_unique: &mut impl FnMut(PathBuf), root: &Path) {
            push_unique(root.join("assets"));

            // Official retail directory names (not a repo-specific wrapper folder).
            push_unique(root.join("Command & Conquer Generals Zero Hour"));
            push_unique(root.join("Command & Conquer Generals Zero Hour/Data"));
            push_unique(root.join("Command and Conquer Generals Zero Hour"));
            push_unique(root.join("Command and Conquer Generals Zero Hour/Data"));

            // Combined installer layout observed in legacy installs.
            push_unique(root.join(
                "Command and Conquer Generals + Zero Hour/Command & Conquer Generals Zero Hour",
            ));
            push_unique(root.join(
                "Command and Conquer Generals + Zero Hour/Command & Conquer Generals Zero Hour/Data",
            ));
            push_unique(root.join(
                "Command and Conquer Generals + Zero Hour/Command and Conquer Generals Zero Hour",
            ));
            push_unique(root.join(
                "Command and Conquer Generals + Zero Hour/Command and Conquer Generals Zero Hour/Data",
            ));

            // Base Generals directories (needed by ZH in C++).
            push_unique(root.join("Command & Conquer Generals"));
            push_unique(root.join("Command & Conquer Generals/Data"));
            push_unique(root.join("Command and Conquer Generals"));
            push_unique(root.join("Command and Conquer Generals/Data"));
            push_unique(
                root.join("Command and Conquer Generals + Zero Hour/Command & Conquer Generals"),
            );
            push_unique(
                root.join(
                    "Command and Conquer Generals + Zero Hour/Command & Conquer Generals/Data",
                ),
            );
            push_unique(
                root.join("Command and Conquer Generals + Zero Hour/Command and Conquer Generals"),
            );
            push_unique(root.join(
                "Command and Conquer Generals + Zero Hour/Command and Conquer Generals/Data",
            ));
        }

        let mut root_candidates: Vec<PathBuf> = Vec::new();
        let mut direct_install_candidates: Vec<PathBuf> = Vec::new();
        if let Ok(cwd) = std::env::current_dir() {
            root_candidates.push(cwd);
        }
        if let Ok(exe) = std::env::current_exe()
            && let Some(parent) = exe.parent()
        {
            root_candidates.push(parent.to_path_buf());
        }
        root_candidates.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")));

        if let Ok(from_env) = std::env::var("GENERALS_ASSETS_DIR") {
            let path = PathBuf::from(from_env);
            direct_install_candidates.push(path.clone());
            root_candidates.push(path);
        }
        if let Ok(from_env) = std::env::var("GENERALS_INSTALL_PATH") {
            let path = PathBuf::from(from_env);
            direct_install_candidates.push(path.clone());
            root_candidates.push(path);
        }
        if let Ok(from_env) = std::env::var("GENERALS_BASE_INSTALL_PATH") {
            let path = PathBuf::from(from_env);
            root_candidates.push(path);
        }
        // C++ Win32BIGFileSystem.cpp:39-49 — original Generals InstallPath
        // mounts AFTER Zero Hour archives via `base_generals_mount_dirs()` below,
        // so it never shadows Zero Hour `*ZH.big` entries.
        if let Ok(from_env) = std::env::var("GENERALS_BASE_DIR") {
            let path = PathBuf::from(from_env);
            root_candidates.push(path);
        }

        let mut ordered = Vec::new();
        let mut seen = std::collections::HashSet::new();
        let mut push_unique = |path: PathBuf| {
            if !path.exists() {
                return;
            }
            let key = path.to_string_lossy().to_ascii_lowercase();
            if seen.insert(key) {
                ordered.push(path);
            }
        };

        let home_dir = std::env::var("HOME").ok().map(PathBuf::from);

        for path in direct_install_candidates {
            push_unique(path);
        }
        for path in game_engine::common::system::install_layout::zh_install_roots() {
            push_unique(path);
        }
        for path in game_engine::common::system::install_layout::extracted_asset_roots() {
            push_unique(path);
        }

        for root in root_candidates {
            for ancestor in root.ancestors().take(8) {
                let ancestor = ancestor.to_path_buf();
                push_install_layout_paths(&mut push_unique, &ancestor);

                // Non-Windows parity substitute for registry install path lookup:
                // probe one directory level for sibling install bundles.
                let should_scan_siblings = home_dir
                    .as_ref()
                    .is_some_and(|home| ancestor.starts_with(home))
                    || ancestor.starts_with("/Users/Shared");
                if !should_scan_siblings {
                    continue;
                }

                let Ok(entries) = std::fs::read_dir(&ancestor) else {
                    continue;
                };
                for entry in entries.flatten().take(256) {
                    let child = entry.path();
                    if !child.is_dir() || is_non_install_workspace_dir(&child) {
                        continue;
                    }
                    let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
                    if !name.contains("generals") {
                        continue;
                    }
                    if name.contains("zero hour")
                        || name.contains("zero_hour")
                        || name.contains("zero-hour")
                        || name.contains("zh")
                    {
                        push_install_layout_paths(&mut push_unique, &child);
                    } else if looks_like_sibling_base_generals_install(&child) {
                        // Sibling original-Generals install next to ZH.
                        push_unique(child.clone());
                        push_unique(child.join("Data"));
                    }
                }
            }
        }

        // C++ loads `*.big` from the original Generals install as well as ZH.
        // Probe sibling installs, Steam/EA common paths, windows_game extracts,
        // and GENERALS_BASE_DIR even when this machine has no W3D.big yet.
        for path in base_generals_mount_dirs() {
            push_unique(path);
        }
        ordered
    }

    /// Register an additional search path to be processed on the next init.
    pub fn add_search_path<P: AsRef<Path>>(&mut self, path: P) {
        self.core.add_search_path(path);
    }

    /// Initialize the archive system from the configured search paths.
    pub fn init(&mut self) -> Result<()> {
        self.init_with_images(&[])
    }

    pub(crate) fn init_with_images(&mut self, images: &[ArchiveImage]) -> Result<()> {
        self.init_with_images_probe(images, None)
    }

    /// Initialize the archive system, optionally replaying an earlier probe
    /// of the default search paths instead of re-walking the install layout.
    ///
    /// `probe` must be the exact ordered output of an earlier
    /// `compute_default_search_paths` pass from the same application
    /// boot; anything else would reorder archive mount precedence, so callers
    /// obtain it only from a proven-fresh sibling construction.
    pub(crate) fn init_with_images_probe(
        &mut self,
        images: &[ArchiveImage],
        probe: Option<&[PathBuf]>,
    ) -> Result<()> {
        let default_paths = match probe {
            Some(paths) => paths.to_vec(),
            None => Self::compute_default_search_paths(),
        };
        for path in &default_paths {
            self.core.add_search_path(path);
        }
        self.core.init().map_err(anyhow::Error::from)?;
        self.scan_probe_list = default_paths;
        self.scan_mounted_paths = self
            .core
            .get_loaded_big_files()
            .iter()
            .map(|name| PathBuf::from(name.as_str()))
            .collect();
        let local_roots = self.core.search_paths().to_vec();
        self.add_local_search_roots(local_roots);
        self.mount_images(images)?;
        images.clone_into(&mut self.init_images);
        self.warn_if_base_archives_missing();
        Ok(())
    }

    /// The ordered search paths this system's last init registered.
    pub(crate) fn scan_probe_list(&self) -> &[PathBuf] {
        &self.scan_probe_list
    }

    /// Whether this system's scan still reflects on-disk reality: every disk
    /// archive the startup scan mounted must still exist. Boot performs one
    /// filesystem mutation that can invalidate a scan captured moments
    /// earlier — the legacy duplicate `Data/INI/INIZH.big` cleanup — and the
    /// mount check catches exactly that case (the deleted archive was
    /// mounted while present, so its absence on disk proves staleness).
    pub(crate) fn scan_is_fresh(&self) -> bool {
        self.scan_mounted_paths.iter().all(|path| path.exists())
    }

    /// Whether this system's scan-time construction can be adopted wholesale
    /// for the requested image set: the scan must be fresh and the
    /// application-supplied images must match exactly.
    pub(crate) fn construction_is_reusable(&self, images: &[ArchiveImage]) -> bool {
        self.init_images == images && self.scan_is_fresh()
    }

    pub(crate) fn mount_images(&mut self, images: &[ArchiveImage]) -> Result<()> {
        for image in images {
            self.core
                .mount_archive_bytes(&image.name, Arc::clone(&image.bytes))
                .with_context(|| format!("Could not mount {}", image.name))?;
        }
        Ok(())
    }

    /// Set the owner's ordered extracted/language/mod roots. Roots supplied by
    /// archive initialization are appended after these explicit overrides.
    pub fn set_local_search_roots(&mut self, roots: impl IntoIterator<Item = PathBuf>) {
        self.live_asset_resolver.set_roots(roots);
    }

    pub fn add_local_search_roots(&mut self, roots: impl IntoIterator<Item = PathBuf>) {
        let mut ordered = self.live_asset_resolver.roots().to_vec();
        ordered.extend(roots);
        self.live_asset_resolver.set_roots(ordered);
    }

    /// Ordered local/extracted roots owned by this archive service.
    pub(crate) fn local_search_roots(&self) -> &[PathBuf] {
        self.live_asset_resolver.roots()
    }

    /// Current BIG mount generation for owner-level snapshot validation.
    pub(crate) fn archive_mount_generation(&self) -> u64 {
        self.core.mount_generation()
    }

    /// Resolve a local/extracted file with Windows-style case-insensitive path
    /// matching. This is the local side of C++ FileSystem::openFile dispatch.
    pub fn resolve_local_file(&self, filename: &str) -> Option<PathBuf> {
        resolve_local_file_with_resolver(&self.live_asset_resolver, filename).map(|(path, _)| path)
    }

    pub fn find_filesystem_w3d(&mut self, model_key: &str) -> Option<PathBuf> {
        super::mesh_asset_resolve::find_filesystem_w3d_with_resolver(
            model_key,
            &mut self.live_asset_resolver,
        )
    }

    fn warn_if_base_archives_missing(&self) {
        let loaded = self.core.get_loaded_big_files();
        let lower: Vec<String> = loaded
            .iter()
            .map(|name| name.as_str().to_ascii_lowercase())
            .collect();
        let has_textures_big = lower.iter().any(|name| name.ends_with("textures.big"));
        let has_w3d_big = lower.iter().any(|name| name.ends_with("w3d.big"));
        let has_terrain_big = lower.iter().any(|name| name.ends_with("terrain.big"));

        if has_textures_big && has_w3d_big && has_terrain_big {
            return;
        }

        let mut missing = Vec::new();
        if !has_textures_big {
            missing.push("Textures.big");
        }
        if !has_w3d_big {
            missing.push("W3D.big");
        }
        if !has_terrain_big {
            missing.push("Terrain.big");
        }

        warn!(
            "Base Generals archives not loaded (missing: {}). Ground tile TGAs (TMSnow/TLCliff/TXRock) and ZH model textures need the original Generals install, not TerrainZH.big alone.",
            missing.join(", ")
        );
    }

    /// Load a single BIG archive from disk.
    pub fn load_big_file<P: AsRef<Path>>(&mut self, path: P) -> Result<()> {
        let path_string = path.as_ref().to_string_lossy().into_owned();
        self.core
            .open_archive_file(path_string.as_str())
            .map_err(anyhow::Error::from)?;
        Ok(())
    }

    /// Load all BIG archives in the provided directory.
    pub fn load_big_files_from_directory<P: AsRef<Path>>(
        &mut self,
        dir: P,
        file_mask: &str,
    ) -> Result<bool> {
        let dir_ascii = AsciiString::from(dir.as_ref().to_string_lossy().as_ref());
        let mask_ascii = AsciiString::from(file_mask);
        let loaded = self
            .core
            .load_big_files_from_directory(&dir_ascii, &mask_ascii, true)
            .map_err(anyhow::Error::from)?;
        Ok(loaded)
    }

    pub(crate) fn selected_mod(&self) -> Option<&Path> {
        self.selected_mod.as_deref()
    }

    pub(crate) fn mount_selected_mod(&mut self, path: &Path) -> Result<()> {
        if self.selected_mod() == Some(path) {
            return Ok(());
        }
        for path in crate::config::mod_selection::layers(path) {
            self.core.mount_user_mod(&path)?;
            if path.is_dir() {
                let data = path.join("Data");
                let roots = super::resolver::prepend_roots(self.local_search_roots(), &[path, data]);
                self.set_local_search_roots(roots);
            }
        }
        self.selected_mod = Some(path.to_owned());
        Ok(())
    }

    // Only an explicitly selected mod can supersede the startup INI callback.
    // Ordinary loose files and archives keep their established fallback order.
    pub(crate) fn read_mod_definition(&mut self, path: &str) -> Result<Option<Vec<u8>>> {
        let Some(selected) = self.selected_mod() else { return Ok(None) };
        if let Some(file) = self.resolve_local_file(path).filter(|file| file.starts_with(selected)) {
            return std::fs::read(&file)
                .with_context(|| format!("Reading mod definition {}", file.display()))
                .map(Some);
        }
        if self.get_archive_filename_for_file(path).is_some_and(|owner| Path::new(&owner).starts_with(selected)) {
            return self.read_big_member(path).map(Some);
        }
        Ok(None)
    }

    /// C++ ArchiveFileSystem::loadMods — overwrite only the user -mod BIG/dir.
    pub fn load_user_mods(&mut self, mod_dir: &str, mod_big: &str) -> Result<()> {
        for path in [mod_big, mod_dir] {
            if !path.trim().is_empty() && Path::new(path).exists() {
                self.mount_selected_mod(Path::new(path))?;
            }
        }
        Ok(())
    }

    /// Load an entire file into memory.
    pub async fn open_file(&mut self, filename: &str) -> Result<Vec<u8>> {
        self.open_file_sync(filename)
    }

    /// BIG-backed file reads are synchronous; keep that fact visible to render
    /// paths which need a model during the current frame.
    pub fn open_file_sync(&mut self, filename: &str) -> Result<Vec<u8>> {
        self.open_with_local(filename, self.resolve_local_file(filename))
    }

    pub(super) fn resolve_texture(&self, name: &str, dirs: &mut TextureDirectories) -> Option<PathBuf> {
        dirs.resolve(&self.live_asset_resolver, name)
    }

    pub(super) fn open_with_local(
        &mut self,
        filename: &str,
        local: Option<PathBuf>,
    ) -> Result<Vec<u8>> {
        if let Some(data) = read_selected_local(local.as_deref())? {
            return Ok(data);
        }
        self.read_big_member(filename)
    }

    fn read_big_member(&mut self, filename: &str) -> Result<Vec<u8>> {
        let mut reader = self
            .core
            .open_file(filename, 0)
            .map_err(anyhow::Error::from)?;

        // C++ parity: perform direct synchronous stream reads from BIG-backed handles.
        // Per-request task dispatch here adds measurable overhead during texture bursts.
        let mut data = Vec::new();
        reader
            .read_to_end(&mut data)
            .map_err(|e| anyhow!("Failed to read archive file: {}", e))?;
        Ok(data)
    }

    /// Read ordered INI sources from this archive owner. The application may
    /// supply an earlier loose-file override; an absent archive entry is
    /// skipped, while a present entry containing invalid UTF-8 is an error.
    pub fn read_ordered_ini_sources<'a>(
        &mut self,
        paths: &[&'a str],
        mut read_loose: impl FnMut(&str) -> Option<String>,
    ) -> std::result::Result<Vec<(&'a str, String)>, String> {
        ordered_ini_texts(paths, |path| {
            if let Some(bytes) = self.read_mod_definition(path).map_err(|e| e.to_string())? {
                return decode_ini(path, bytes).map(Some);
            }
            if let Some(text) = read_loose(path) {
                return Ok(Some(text));
            }
            self.read_base_ini(path)
        })
    }

    fn read_base_ini(&mut self, path: &str) -> std::result::Result<Option<String>, String> {
        self.open_file_sync(path).ok().map(|bytes| decode_ini(path, bytes)).transpose()
    }

    fn from_images(images: &[ArchiveImage]) -> Result<Self> {
        let mut system = Self::new();
        system.init_with_images(images)?;
        Ok(system)
    }

    /// Definition admission distinguishes true absence from a selected source
    /// that cannot be read. Never substitute BIG bytes after a local read error.
    pub(crate) fn read_optional_definition_source(
        &mut self,
        filename: &str,
    ) -> Result<Option<Vec<u8>>> {
        if let Some(path) = self.resolve_local_file(filename) {
            return std::fs::read(&path).map(Some).map_err(|error| {
                anyhow!(
                    "Failed to read selected definition source '{}': {error}",
                    path.display()
                )
            });
        }
        if !self.core.does_file_exist(filename) {
            return Ok(None);
        }
        self.open_file_sync(filename).map(Some)
    }

    /// Borrow a streaming reader for the specified archive entry.
    pub fn open_reader(&mut self, filename: &str) -> Result<Box<dyn Read + Send>> {
        if let Some(path) = self.resolve_local_file(filename)
            && let Ok(file) = std::fs::File::open(&path)
        {
            return Ok(Box::new(file));
        }
        self.core
            .open_file(filename, 0)
            .map_err(anyhow::Error::from)
    }

    /// Clone the archive-only concurrent read snapshot for this owner. Local
    /// and extracted override resolution intentionally stays outside the
    /// snapshot: callers must apply `resolve_local_file` first, exactly as the
    /// serial open path does, then use this immutable BIG view for parallel
    /// reads. Late archive mounts invalidate the cached view by generation.
    pub fn archive_read_snapshot(&mut self) -> Arc<BigArchiveReadSnapshot> {
        self.core.archive_read_snapshot()
    }

    /// Capture a full concurrent read view of this owner: ordered loose roots
    /// plus the generation-validated BIG snapshot. The root/archive membership
    /// capture is immutable; callers that mutate mounts or roots must recapture.
    pub fn concurrent_read_snapshot(&mut self) -> ArchiveReadSnapshot {
        ArchiveReadSnapshot {
            archive: self.archive_read_snapshot(),
            local_roots: self.live_asset_resolver.roots().to_vec(),
        }
    }

    /// Preserve loose-file precedence and use the BIG index on an archive hit.
    /// The cache only needs size and time until it decides to parse a map.
    pub(crate) fn file_info(
        &self,
        filename: &str,
    ) -> Option<game_engine::common::system::file_system::FileInfo> {
        if let Some((_, metadata)) = resolve_local_file_with_resolver(&self.live_asset_resolver, filename) {
            return Some(metadata.into());
        }
        self.core.file_info(&AsciiString::from(filename))
    }

    /// Check whether a virtual file exists.
    pub fn does_file_exist(&self, filename: &str) -> bool {
        self.resolve_local_file(filename).is_some() || self.core.does_file_exist(filename)
    }

    /// Identity of a successfully read BIG texture. A path and a mount
    /// generation can both repeat for different in-memory images or a replaced
    /// disk archive. Hash the actual member consumed by the decoder. Keep the
    /// candidate (format) and authored request (RawTexture name) distinct.
    pub(super) fn texture_archive_key(candidate: &str, requested: &str, bytes: &[u8]) -> String {
        let digest = super::cache_key(bytes);
        format!("{digest}:{}:{candidate}{requested}", candidate.len())
    }

    /// Resolve the archive that currently owns the provided file.
    pub fn get_archive_filename_for_file(&self, filename: &str) -> Option<String> {
        let archive = self
            .core
            .get_archive_filename_for_file(&AsciiString::from(filename));
        if archive.is_empty() {
            None
        } else {
            Some(archive.as_str().to_string())
        }
    }

    /// Find an archive by name across registered search paths.
    pub fn find_archive(&self, name: &str) -> Option<PathBuf> {
        let requested = PathBuf::from(name);
        if let Some(path) = resolve_existing_path_case_insensitive(&requested)
            && path.is_file()
        {
            return Some(path);
        }
        if requested.is_file() {
            return Some(requested);
        }

        let search_paths = self.core.search_paths();
        for base in &search_paths {
            // Fast path: exact join with caller-provided casing.
            let direct = base.join(name);
            if let Some(path) = resolve_existing_path_case_insensitive(&direct)
                && path.is_file()
            {
                return Some(path);
            }
            if direct.is_file() {
                return Some(direct);
            }

            // Portable path lookup: BIG archive names are case-insensitive in C++.
            let Ok(entries) = std::fs::read_dir(base) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_file() {
                    continue;
                }
                let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                if file_name.eq_ignore_ascii_case(name) {
                    return Some(path);
                }
            }
        }

        // Last fallback: we may only have loaded archive names, not absolute paths.
        // Try to resolve those names against known search paths.
        let target = name.to_ascii_lowercase();
        for loaded in self.core.get_loaded_big_files() {
            let loaded_name = loaded.as_str();
            if !loaded_name.eq_ignore_ascii_case(name) {
                continue;
            }

            let loaded_path = PathBuf::from(loaded_name);
            if loaded_path.is_file() {
                return Some(loaded_path);
            }

            for base in &search_paths {
                let candidate = base.join(loaded_name);
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }

        // Best-effort containment check for callers that pass suffixes.
        for base in &search_paths {
            let Ok(entries) = std::fs::read_dir(base) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_file() {
                    continue;
                }
                let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                if file_name.to_ascii_lowercase().ends_with(&target) {
                    return Some(path);
                }
            }
        }

        None
    }

    /// Enumerate every known virtual path across loaded archives.
    pub fn list_all_files(&self) -> Vec<String> {
        let mut files = self.core.virtual_paths();
        files.sort();
        files.dedup();
        files
    }

    /// Enumerate loaded archives (sorted).
    pub fn get_loaded_archives(&self) -> Vec<String> {
        self.core
            .get_loaded_big_files()
            .into_iter()
            .map(|s| s.as_str().to_string())
            .collect()
    }

    /// Close all archived BIG files.
    pub fn close_all_archive_files(&mut self) {
        self.core.close_all_archive_files();
    }

    /// Reset the archive system to an empty state.
    pub fn reset(&mut self) {
        self.core.close_all_archive_files();
    }

    /// Collect aggregate statistics about the currently loaded archive set.
    pub fn get_statistics(&self) -> ArchiveStatistics {
        ArchiveStatistics {
            total_archives: self.core.loaded_archive_count(),
            total_files: self.core.total_physical_files(),
            unique_files: self.core.total_virtual_files(),
        }
    }
}

fn resolve_existing_path_case_insensitive(path: &Path) -> Option<PathBuf> {
    use game_engine::common::system::local_file_system::LocalFileSystem;
    #[cfg(target_os = "macos")]
    {
        LocalFileSystem::resolve_existing_path_case_insensitive(path)
    }
    #[cfg(not(target_os = "macos"))]
    {
        LocalFileSystem::resolve_with_fallback(path, |dir, part| {
            super::resolver::indexed_component(&crate::main_services::main_services().archive_dir_index, dir, part)
        })
    }
}

/// Base (non-ZH) W3D archives C++ mounts from the original Generals install.
/// `Win32BIGFileSystem.cpp:37-49` loads ZH `*.big` then registry `InstallPath`.
const BASE_GENERALS_W3D_ARCHIVES: &[&str] = &["W3D.big", "W3DEnglish.big"];

const BASE_GENERALS_INSTALL_DIR_NAMES: &[&str] =
    &["Command & Conquer Generals", "Command and Conquer Generals"];

const WINDOWS_GAME_EXTRACT_DIRS: &[&str] = &["extracted_big_files", "extracted_big_files_v2"];

fn discovery_seed_dirs() -> Vec<PathBuf> {
    let mut seeds = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        seeds.push(cwd);
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(parent) = exe.parent()
    {
        seeds.push(parent.to_path_buf());
    }
    seeds.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")));
    // Linked worktrees never contain the primary checkout's windows_game
    // assets; include the primary checkout root as a seed so its
    // windows_game/ subtree is probed exactly as in the main checkout.
    let main_checkouts: Vec<PathBuf> = seeds
        .iter()
        .filter_map(|seed| {
            game_engine::common::system::install_layout::worktree_main_checkout_root(seed)
        })
        .collect();
    seeds.extend(main_checkouts);
    seeds
}

fn steam_library_common_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let mut push = |path: PathBuf| {
        if !dirs.iter().any(|existing| existing == &path) {
            dirs.push(path);
        }
    };

    for key in ["STEAM_DIR", "STEAM_PATH", "STEAMROOT"] {
        if let Ok(value) = std::env::var(key)
            && !value.is_empty()
        {
            let root = PathBuf::from(value);
            push(root.join("steamapps").join("common"));
            push(root.join("Steam").join("steamapps").join("common"));
        }
    }

    if let Some(home) = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
    {
        push(home.join("Library/Application Support/Steam/steamapps/common"));
        push(home.join(".steam/steam/steamapps/common"));
        push(home.join(".steam/root/steamapps/common"));
        push(home.join(".local/share/Steam/steamapps/common"));
        push(home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam/steamapps/common"));
        push(home.join("Steam/steamapps/common"));
    }

    for prefix in [
        r"C:\Program Files (x86)\Steam\steamapps\common",
        r"C:\Program Files\Steam\steamapps\common",
        r"C:\Steam\steamapps\common",
        "/mnt/c/Program Files (x86)/Steam/steamapps/common",
        "/mnt/c/Program Files/Steam/steamapps/common",
        "/mnt/c/Steam/steamapps/common",
    ] {
        push(PathBuf::from(prefix));
    }

    dirs
}

fn classic_ea_games_roots() -> Vec<PathBuf> {
    [
        r"C:\Program Files (x86)\EA Games",
        r"C:\Program Files\EA Games",
        r"C:\Program Files (x86)\Electronic Arts",
        r"C:\Program Files (x86)\Origin Games",
        "/mnt/c/Program Files (x86)/EA Games",
        "/mnt/c/Program Files/EA Games",
        "/mnt/c/Program Files (x86)/Origin Games",
    ]
    .into_iter()
    .map(PathBuf::from)
    .collect()
}

fn path_search_key(path: &Path) -> String {
    path.to_string_lossy()
        .replace('\\', "/")
        .to_ascii_lowercase()
}

/// Combined installers are often unpacked beneath a named Downloads wrapper.
/// Probe only Generals-named directories, at a bounded depth, for the exact
/// base-game install name. C++ obtains this directory from the registry;
/// macOS and Linux have no equivalent registry entry.
fn base_generals_dirs_in_downloads(downloads: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut frontier = vec![(downloads.to_path_buf(), 0usize)];
    while let Some((parent, depth)) = frontier.pop() {
        if depth >= 3 {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&parent) else {
            continue;
        };
        let mut children: Vec<PathBuf> = entries
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| {
                path.is_dir()
                    && !is_non_install_workspace_dir(path)
                    && path
                        .file_name()
                        .and_then(|name| name.to_str())
                        .is_some_and(|name| name.to_ascii_lowercase().contains("generals"))
            })
            .collect();
        children.sort_by_key(|path| path_search_key(path));
        for child in children.into_iter().take(64) {
            let name = child
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or_default();
            if BASE_GENERALS_INSTALL_DIR_NAMES
                .iter()
                .any(|base| name.eq_ignore_ascii_case(base))
            {
                found.push(child);
            } else {
                frontier.push((child, depth + 1));
            }
        }
    }
    found
}

/// Probe locations for original-Generals `W3D.big` / `W3DEnglish.big`.
/// Missing files stay in the list so a present install is still searched.
fn base_generals_search_candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut push = |path: PathBuf| {
        if seen.insert(path_search_key(&path)) {
            out.push(path);
        }
    };

    for key in ["GENERALS_BASE_DIR", "GENERALS_BASE_INSTALL_PATH"] {
        if let Ok(value) = std::env::var(key)
            && !value.is_empty()
        {
            let path = PathBuf::from(value);
            push(path.clone());
            push(path.join("Data"));
        }
    }

    if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
        for base in base_generals_dirs_in_downloads(&PathBuf::from(home).join("Downloads")) {
            push(base.clone());
            push(base.join("Data"));
        }
    }

    for zh in game_engine::common::system::install_layout::zh_install_roots() {
        if let Some(parent) = zh.parent() {
            for name in BASE_GENERALS_INSTALL_DIR_NAMES {
                push(parent.join(name));
                push(parent.join(name).join("Data"));
            }
        }
    }

    for common in steam_library_common_dirs() {
        for name in BASE_GENERALS_INSTALL_DIR_NAMES {
            push(common.join(name));
            push(common.join(name).join("Data"));
        }
    }

    for ea in classic_ea_games_roots() {
        for name in BASE_GENERALS_INSTALL_DIR_NAMES {
            push(ea.join(name));
            push(ea.join(name).join("Data"));
        }
    }

    for seed in discovery_seed_dirs() {
        for ancestor in seed.ancestors().take(8) {
            let wg = ancestor.join("windows_game");
            for name in BASE_GENERALS_INSTALL_DIR_NAMES {
                push(wg.join(name));
                push(wg.join(name).join("Data"));
            }
            for archive in BASE_GENERALS_W3D_ARCHIVES {
                push(wg.join(archive));
            }
            for extract in WINDOWS_GAME_EXTRACT_DIRS {
                let extract_root = wg.join(extract);
                for archive in BASE_GENERALS_W3D_ARCHIVES {
                    push(extract_root.join(archive));
                }
            }
        }
    }

    out
}

fn is_base_generals_w3d_archive_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    BASE_GENERALS_W3D_ARCHIVES
        .iter()
        .any(|want| lower == want.to_ascii_lowercase())
}

/// Existing directories (and parents of present extract archives) safe to mount.
/// Does not add loose `extracted_big_files/W3D` trees — those are not `.big`s.
pub(crate) fn base_generals_mount_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut push_dir = |path: PathBuf| {
        if seen.insert(path_search_key(&path)) {
            dirs.push(path);
        }
    };

    for candidate in base_generals_search_candidates() {
        if candidate.is_dir() {
            push_dir(candidate);
            continue;
        }

        let resolved = resolve_existing_path_case_insensitive(&candidate)
            .or_else(|| candidate.is_file().then(|| candidate.clone()));
        let Some(file) = resolved else {
            continue;
        };
        if !file.is_file() {
            continue;
        }
        let Some(name) = file.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !is_base_generals_w3d_archive_name(name) {
            continue;
        }
        if let Some(parent) = file.parent() {
            push_dir(parent.to_path_buf());
        }
    }

    dirs
}

/// Archive system statistics (mirrors legacy reporting).
#[derive(Debug, Default, Clone)]
pub struct ArchiveStatistics {
    pub total_archives: usize,
    pub total_files: usize,
    pub unique_files: usize,
}

use crate::lock_or_recover;

fn decode_ini(path: &str, bytes: Vec<u8>) -> std::result::Result<String, String> {
    String::from_utf8(bytes).map_err(|error| format!("{path}: {error}"))
}

fn ordered_ini_texts<'a>(
    paths: &[&'a str],
    mut read: impl FnMut(&str) -> std::result::Result<Option<String>, String>,
) -> std::result::Result<Vec<(&'a str, String)>, String> {
    let mut sources = Vec::with_capacity(paths.len());
    for &path in paths {
        if let Some(text) = read(path)? {
            sources.push((path, text));
        }
    }
    Ok(sources)
}

/// GameData and Eva may be needed before the application has an asset manager.
/// A selected mod takes precedence even over loose files. Otherwise defer BIG
/// discovery until the first loose miss, and share the scan with later boot.
pub(crate) fn read_startup_ini_sources<'a>(
    services: Option<&crate::main_services::MainServices>,
    paths: &[&'a str],
    images: &[ArchiveImage],
    mut read_loose: impl FnMut(&str) -> Option<String>,
) -> std::result::Result<Vec<(&'a str, String)>, String> {
    let existing = services.and_then(|s| lock_or_recover(&s.archive_system).clone());
    if let Some(existing) = existing {
        let mut archive = lock_or_recover(&existing);
        if archive.selected_mod().is_some() && archive.construction_is_reusable(images) {
            return archive.read_ordered_ini_sources(paths, read_loose);
        }
    }

    let mut reader = None;
    ordered_ini_texts(paths, |path| {
        if let Some(text) = read_loose(path) {
            return Ok(Some(text));
        }
        let handle = match &reader {
            Some(handle) => handle,
            None => reader.insert(startup_archive(images, services)?),
        };
        lock_or_recover(handle).read_base_ini(path)
    })
}

fn startup_archive(
    images: &[ArchiveImage],
    services: Option<&crate::main_services::MainServices>,
) -> std::result::Result<Arc<Mutex<ArchiveFileSystem>>, String> {
    let mount = || ArchiveFileSystem::from_images(images)
        .map(|system| Arc::new(Mutex::new(system)))
        .map_err(|error| format!("startup archive admission: {error}"));
    let Some(services) = services else { return mount() };
    let mut slot = lock_or_recover(&services.archive_system);
    if let Some(existing) = slot.as_ref() {
        if lock_or_recover(existing).construction_is_reusable(images) {
            return Ok(Arc::clone(existing));
        }
        // Cleanup may have removed a duplicate INIZH archive. Leave replacement
        // of stale mounts and reapplication of the selected mod to boot.
        drop(slot);
        return mount();
    }
    Ok(Arc::clone(slot.insert(mount()?)))
}

/// Ordered default-probe replay for a second archive owner in this
/// application's boot.
///
/// The asset manager keeps its own archive system — its resolver roots,
/// mod/manual mounts and scan extras differ from the shared reader, so the
/// scan itself cannot be shared without changing precedence. What can be
/// shared exactly is the *input* to the default scan: the install-layout
/// probe is a deterministic function of filesystem state that does not
/// change during a boot, so replaying the ordered search-path list the
/// shared system already computed is byte-identical to recomputing it,
/// while skipping the repeated sibling-scan/Downloads probing passes.
///
/// Returns `None` — caller recomputes exactly as before — when no shared
/// system exists or its scan is stale (see `scan_is_fresh`), and whenever no
/// per-application service bag is published on this thread.
pub(crate) fn shared_fresh_scan_probe() -> Option<Vec<PathBuf>> {
    let services = crate::main_services::try_main_services()?;
    let slot = lock_or_recover(&services.archive_system);
    let existing = slot.as_ref()?;
    let system = lock_or_recover(existing);
    if !system.scan_is_fresh() {
        return None;
    }
    let probe = system.scan_probe_list();
    if probe.is_empty() {
        return None;
    }
    Some(probe.to_vec())
}

/// Initialize the global archive file system
pub fn init_archive_file_system() -> Result<()> {
    init_archive_file_system_with_images(&[])
}

pub(crate) fn init_archive_file_system_with_images(images: &[ArchiveImage]) -> Result<()> {
    let services = crate::main_services::main_services();
    let mut slot = lock_or_recover(&services.archive_system);

    if let Some(existing) = slot.as_ref() {
        // The slot is normally pre-populated by the startup INI reads above,
        // built through the identical construction with the same images.
        // Adopting it skips a second full BIG scan/mount pass. Adoption is
        // exact only while the scan still reflects on-disk reality: boot's
        // legacy-duplicate INIZH cleanup runs between the startup reads and
        // here, so a scan that mounted the since-deleted archive is stale
        // and must be rebuilt exactly as before.
        let reusable = {
            let system = lock_or_recover(existing);
            system.construction_is_reusable(images)
        };
        if reusable {
            info!(
                "📦 BIG archive file system: adopting the startup scan ({} archives already mounted)",
                lock_or_recover(existing).get_statistics().total_archives
            );
            return Ok(());
        }
        info!(
            "📦 BIG archive file system: startup scan is stale or image-mismatched; rescanning"
        );
    }

    let mut system = ArchiveFileSystem::from_images(images)?;
    if let Some(previous) = slot.as_ref()
        && let Some(path) = lock_or_recover(previous).selected_mod()
    {
        system.mount_selected_mod(path)?;
    }
    *slot = Some(Arc::new(Mutex::new(system)));
    Ok(())
}

/// Get reference to global archive file system
pub fn get_archive_file_system() -> Option<Arc<Mutex<ArchiveFileSystem>>> {
    lock_or_recover(&crate::main_services::main_services().archive_system).clone()
}

#[cfg(feature = "game_client")]
pub struct BigArchiveFileReader {
    archive_system: Arc<Mutex<ArchiveFileSystem>>,
}

#[cfg(feature = "game_client")]
impl BigArchiveFileReader {
    pub fn new(archive_system: Arc<Mutex<ArchiveFileSystem>>) -> Self {
        Self { archive_system }
    }
}

#[cfg(feature = "game_client")]
impl ArchiveFileReader for BigArchiveFileReader {
    fn read_from_archive(&self, path: &str) -> Option<Vec<u8>> {
        let mut guard = self.archive_system.lock().ok()?;
        let mut reader = guard.open_reader(path).ok()?;
        let mut data = Vec::new();
        reader.read_to_end(&mut data).ok()?;
        if data.is_empty() {
            return None;
        }
        Some(data)
    }
}

#[cfg(feature = "game_client")]
pub fn init_big_archive_file_reader() -> Result<()> {
    let archive_system =
        get_archive_file_system().ok_or_else(|| anyhow!("Archive file system not initialized"))?;
    let reader = Arc::new(BigArchiveFileReader::new(archive_system));
    let services = crate::main_services::main_services();
    let mut slot = lock_or_recover(&services.big_archive_reader);
    if slot.is_some() {
        return Err(anyhow!("Big archive reader already initialized"));
    }
    *slot = Some(reader);
    Ok(())
}

#[cfg(test)]
mod tests;
