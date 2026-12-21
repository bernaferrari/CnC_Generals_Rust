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
#[derive(Clone)]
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
    /// `(name, byte len)` keys of the application-supplied images mounted by
    /// the last `init_with_images`, in mount order.
    init_image_keys: Vec<(String, usize)>,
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
            return resolve_local_file_with_resolver(resolver, name);
        };
        if relative.is_absolute() || relative.components().any(|c| c == std::path::Component::ParentDir) {
            return resolve_local_file_with_resolver(resolver, name);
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
            resolver.first_existing_file_candidate(&[path])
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

fn local_file_candidates(roots: &[PathBuf], filename: &str) -> Vec<PathBuf> {
    let relative = PathBuf::from(filename.replace('\\', "/"));
    if relative.is_absolute() {
        vec![relative]
    } else {
        roots.iter().map(|root| root.join(&relative)).collect()
    }
}

fn resolve_local_file_with_resolver(
    resolver: &LiveAssetResolver,
    filename: &str,
) -> Option<PathBuf> {
    let candidates = local_file_candidates(resolver.roots(), filename);
    // Match Common's existing loose-INI authority policy: automatically
    // discovered truncated extracts/BIG directory slices cannot shadow an
    // intact archive member. Continue through later roots, not just archive.
    candidates.iter().find_map(|candidate| {
        resolver
            .first_existing_file_candidate(std::slice::from_ref(candidate))
            .filter(|path| game_engine::common::system::install_layout::ini_loose_override_is_authoritative(path))
    })
}

fn resolve_local_file_uncached(roots: &[PathBuf], filename: &str) -> Option<PathBuf> {
    let candidates = local_file_candidates(roots, filename);
    candidates.iter().find_map(|candidate| {
        super::resolver::resolve_existing_file_case_insensitive_uncached(candidate)
            .filter(|path| game_engine::common::system::install_layout::ini_loose_override_is_authoritative(path))
    })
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
        if let Some(path) = resolve_local_file_uncached(&self.local_roots, filename) {
            if let Ok(mut file) = std::fs::File::open(&path) {
                let mut data = Vec::new();
                file.read_to_end(&mut data).map_err(|e| {
                    anyhow!("Failed to read local asset file '{}': {e}", path.display())
                })?;
                return Ok(Some(data));
            }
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
            init_image_keys: Vec::new(),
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
        if let Ok(exe) = std::env::current_exe() {
            if let Some(parent) = exe.parent() {
                root_candidates.push(parent.to_path_buf());
            }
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
        self.init_image_keys = images
            .iter()
            .map(|image| (image.name.clone(), image.bytes.len()))
            .collect();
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
        let requested: Vec<(String, usize)> = images
            .iter()
            .map(|image| (image.name.clone(), image.bytes.len()))
            .collect();
        if self.init_image_keys != requested {
            return false;
        }
        self.scan_is_fresh()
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
        resolve_local_file_with_resolver(&self.live_asset_resolver, filename)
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
        self.core.mount_user_mod(path)?;
        if path.is_dir() {
            let roots = super::resolver::prepend_roots(
                self.local_search_roots(), &[path.to_owned(), path.join("Data")],
            );
            self.set_local_search_roots(roots);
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

    pub(super) fn open_texture(&mut self, name: &str, dirs: &mut TextureDirectories) -> Result<Vec<u8>> {
        let local = self.resolve_texture(name, dirs);
        self.open_with_local(name, local)
    }

    fn open_with_local(&mut self, filename: &str, local: Option<PathBuf>) -> Result<Vec<u8>> {
        if let Some(path) = local {
            if let Ok(mut file) = std::fs::File::open(&path) {
                let mut data = Vec::new();
                file.read_to_end(&mut data).map_err(|e| {
                    anyhow!("Failed to read local asset file '{}': {e}", path.display())
                })?;
                return Ok(data);
            }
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
        let mut sources = Vec::new();
        for &path in paths {
            let text = if let Some(bytes) = self.read_mod_definition(path).map_err(|e| e.to_string())? {
                Some(String::from_utf8(bytes).map_err(|error| format!("{path}: {error}"))?)
            } else if let Some(text) = read_loose(path) {
                Some(text)
            } else {
                match self.open_file_sync(path) {
                    Ok(bytes) => {
                        Some(String::from_utf8(bytes).map_err(|error| format!("{path}: {error}"))?)
                    }
                    Err(_) => None,
                }
            };
            if let Some(text) = text {
                sources.push((path, text));
            }
        }
        Ok(sources)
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
        if let Some(path) = self.resolve_local_file(filename) {
            if let Ok(file) = std::fs::File::open(&path) {
                return Ok(Box::new(file));
            }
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

    /// Check whether a virtual file exists.
    pub fn does_file_exist(&self, filename: &str) -> bool {
        self.resolve_local_file(filename).is_some() || self.core.does_file_exist(filename)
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
        if let Some(path) = resolve_existing_path_case_insensitive(&requested) {
            if path.is_file() {
                return Some(path);
            }
        }
        if requested.is_file() {
            return Some(requested);
        }

        let search_paths = self.core.search_paths();
        for base in &search_paths {
            // Fast path: exact join with caller-provided casing.
            let direct = base.join(name);
            if let Some(path) = resolve_existing_path_case_insensitive(&direct) {
                if path.is_file() {
                    return Some(path);
                }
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

    /// Close a single archive and remove its contributions.
    pub fn close_archive_file(&mut self, filename: &str) {
        self.core.close_archive_file(filename);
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
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            seeds.push(parent.to_path_buf());
        }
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
        if let Ok(value) = std::env::var(key) {
            if !value.is_empty() {
                let root = PathBuf::from(value);
                push(root.join("steamapps").join("common"));
                push(root.join("Steam").join("steamapps").join("common"));
            }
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
        if let Ok(value) = std::env::var(key) {
            if !value.is_empty() {
                let path = PathBuf::from(value);
                push(path.clone());
                push(path.join("Data"));
            }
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

/// Get or initialize this application's shared archive handle for ordered
/// startup INI reads.
///
/// Startup GameData/Eva reads run before the asset manager exists. They need
/// exactly the construction boot later installs into the shared slot — a
/// pristine `ArchiveFileSystem::new()` plus `init_with_images` with the same
/// application images — so building it here and keeping it in the per-
/// application slot is byte-identical to the throwaway reader startup used
/// to construct per call, while collapsing the repeated full BIG scan/mount
/// passes (GameData, Eva, then the boot shared init) into one.
///
/// Returns `Ok(None)` when no per-application MainServices bag is published
/// on this thread; standalone probes and tests must fall back to a locally
/// constructed reader so they never adopt another application's mounts.
/// `Err` is the init failure the caller propagates, preserving the previous
/// boot-aborting behavior for an unreadable archive set.
pub(crate) fn application_archive_or_init_for_startup(
    images: &[ArchiveImage],
) -> std::result::Result<Option<Arc<Mutex<ArchiveFileSystem>>>, String> {
    let Some(services) = crate::main_services::try_main_services() else {
        return Ok(None);
    };
    let mut slot = lock_or_recover(&services.archive_system);
    if let Some(existing) = slot.as_ref() {
        // Reuse is exact only when the existing construction is byte-
        // identical to what a fresh local reader would produce right now:
        // same application images, and a scan that still reflects on-disk
        // reality. Boot's legacy-duplicate INIZH cleanup (and, theoretically,
        // differing image sets between startup callers) otherwise make the
        // shared reader answer differently than the throwaway construction
        // startup used before — in that case the caller must fall back to a
        // local reader exactly as it always has.
        let reusable = {
            let system = lock_or_recover(existing);
            system.construction_is_reusable(images)
        };
        if reusable {
            return Ok(slot.clone());
        }
        return Ok(None);
    }
    let mut system = ArchiveFileSystem::new();
    system
        .init_with_images(images)
        .map_err(|error| format!("startup archive admission: {error}"))?;
    *slot = Some(Arc::new(Mutex::new(system)));
    Ok(slot.clone())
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

    let archive_system = Arc::new(Mutex::new(ArchiveFileSystem::new()));

    {
        let mut system = lock_or_recover(&archive_system);
        system.init_with_images(images)?;
        if let Some(previous) = slot.as_ref()
            && let Some(path) = lock_or_recover(previous).selected_mod()
        {
            system.mount_selected_mod(path)?;
        }
    }

    *slot = Some(archive_system);
    Ok(())
}

/// Get reference to global archive file system
pub fn get_archive_file_system() -> Option<Arc<Mutex<ArchiveFileSystem>>> {
    lock_or_recover(&crate::main_services::main_services().archive_system).clone()
}

pub struct BigArchiveFileReader {
    archive_system: Arc<Mutex<ArchiveFileSystem>>,
}

impl BigArchiveFileReader {
    pub fn new(archive_system: Arc<Mutex<ArchiveFileSystem>>) -> Self {
        Self { archive_system }
    }
}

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

pub fn get_big_archive_file_reader() -> Option<Arc<BigArchiveFileReader>> {
    lock_or_recover(&crate::main_services::main_services().big_archive_reader).clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    #[cfg(not(target_arch = "wasm32"))]
    fn install_env_child(test: &str, key: &str) -> Option<PathBuf> {
        const CHILD: &str = "GENERALS_ARCHIVE_ENV_CHILD";
        let module = module_path!()
            .strip_prefix("generals_main::")
            .unwrap_or(module_path!());
        let exact = format!("{module}::{test}");
        if std::env::var(CHILD).ok().as_deref() == Some(exact.as_str()) {
            return Some(PathBuf::from(std::env::var_os(key).expect("child install path")));
        }
        let directory = tempfile::tempdir().unwrap();
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", &exact, "--nocapture"])
            .env(CHILD, &exact)
            .env_remove("GENERALS_ASSETS_DIR")
            .env_remove("GENERALS_INSTALL_PATH")
            .env_remove("GENERALS_BASE_DIR")
            .env_remove("GENERALS_BASE_INSTALL_PATH")
            .env(key, directory.path())
            .output()
            .expect("start archive test child");
        assert!(
            output.status.success(),
            "archive test child failed: stdout={}\nstderr={}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            String::from_utf8_lossy(&output.stdout).contains("1 passed; 0 failed"),
            "archive test child did not run exactly one test: {}",
            String::from_utf8_lossy(&output.stdout)
        );
        None
    }

    fn create_single_file_big(path: &Path, virtual_path: &str, data: &[u8]) -> std::io::Result<()> {
        let mut file = std::fs::File::create(path)?;
        let data_offset = 0x10 + 8 + virtual_path.len() + 1;
        let archive_size = data_offset + data.len();

        file.write_all(b"BIGF")?;
        file.write_all(&(archive_size as u32).to_le_bytes())?;
        file.write_all(&1u32.to_be_bytes())?;
        file.write_all(&(data_offset as u32).to_be_bytes())?;
        file.write_all(&(data_offset as u32).to_be_bytes())?;
        file.write_all(&(data.len() as u32).to_be_bytes())?;
        file.write_all(virtual_path.as_bytes())?;
        file.write_all(&[0])?;
        file.write_all(data)?;

        Ok(())
    }

    #[test]
    fn selected_profile_mod_overrides_retail_ini_and_mounts_once_per_owner() {
        use crate::command_line::CommandLineArgs;
        use crate::config::mod_selection::ModSelection;

        const GAME: &str = "Data/INI/GameData.ini";
        const EVA: &str = "Data/INI/Eva.ini";
        const LOOSE: &str = "GameData\n  MaxCameraHeight = 456\nEnd\n";
        const PACK: &str = "GameData\n  MaxCameraHeight = 123\nEnd\n";
        const STANDALONE: &str = "GameData\n  MaxCameraHeight = 789\nEnd\n";
        let profile = tempfile::tempdir().unwrap();
        let mods = profile.path().join("Mods");
        let folder = mods.join("A pack");
        std::fs::create_dir_all(folder.join("Data/INI")).unwrap();
        std::fs::write(folder.join(GAME), LOOSE.as_bytes()).unwrap();
        create_single_file_big(&folder.join("nested.big"), GAME, PACK.as_bytes()).unwrap();
        create_single_file_big(&folder.join("audio.big"), EVA, b"pack voice").unwrap();
        create_single_file_big(&mods.join("B.BIG"), GAME, STANDALONE.as_bytes()).unwrap();
        let base = profile.path().join("retail.big");
        create_single_file_big(&base, GAME, b"retail").unwrap();

        let mut owners = Vec::new();
        for (index, expected) in [(1, LOOSE), (2, STANDALONE)] {
            let mut menu = ModSelection::open(profile.path());
            menu.choose(index);
            menu.save().unwrap();
            let mut args = CommandLineArgs::default();
            ModSelection::apply(profile.path(), &mut args);
            let selected = Path::new(args.mod_dir.as_deref().or(args.mod_big.as_deref()).unwrap());
            let mut files = ArchiveFileSystem::new();
            files.set_local_search_roots([]);
            files.load_big_file(&base).unwrap();
            files.mount_selected_mod(selected).unwrap();
            let generation = files.archive_mount_generation();
            files.mount_selected_mod(selected).unwrap();
            assert_eq!(files.archive_mount_generation(), generation);
            assert_eq!(files.open_file_sync(GAME).unwrap(), expected.as_bytes());
            let texts = files.read_ordered_ini_sources(&[GAME, EVA], |_| Some("base extract".into())).unwrap();
            assert_eq!(texts[0].1, expected);
            assert_eq!(texts[1].1, if index == 1 { "pack voice" } else { "base extract" });
            owners.push(files);
        }
        assert_eq!(owners[0].open_file_sync(GAME).unwrap(), LOOSE.as_bytes());
        assert_eq!(owners[1].open_file_sync(GAME).unwrap(), STANDALONE.as_bytes());
        let mut base_only = ArchiveFileSystem::new();
        base_only.set_local_search_roots([]);
        base_only.load_big_file(&base).unwrap();
        assert_eq!(base_only.open_file_sync(GAME).unwrap(), b"retail");
    }

    #[cfg(feature = "game_client")]
    #[test]
    fn map_text_from_identical_virtual_paths_reaches_only_the_receiving_world() {
        use game_client::{core::GameClient, game_text::GameText};
        use std::sync::{Arc, Mutex, RwLock};

        const MAP: &str = r"Maps\MapTextOwnerFixture\Owner.map";
        const LABEL: &str = "SCRIPT:MountedMapTextOwnerFixture";
        let mount = |value: &str| {
            let root = tempfile::tempdir().unwrap();
            let big = root.path().join("map-text.big");
            let contents = format!("{LABEL}\n\"{value}\"\nEND\n");
            create_single_file_big(&big, r"Maps\MapTextOwnerFixture\Map.str", contents.as_bytes()).unwrap();
            let mut assets = crate::assets::AssetManager::new().unwrap();
            let files = assets.archive_file_system_mut();
            files.set_local_search_roots([root.path().to_path_buf()]);
            files.load_big_file(big).unwrap();
            assert_eq!(files.get_statistics().total_archives, 1);
            let mut world = crate::game_logic::GameLogic::new();
            world.bind_application_assets(Arc::new(Mutex::new(assets)));
            (root, world)
        };
        let (_first_root, first) = mount("First archive label");
        let (_second_root, second) = mount("Second archive label");
        let first_text = RwLock::new(GameText::default());
        let second_text = RwLock::new(GameText::default());
        let lookup = |text: &RwLock<GameText>| text.write().unwrap().fetch_owned(LABEL);

        // The old disk-only path cannot see an archived companion.
        GameClient::admit_map_text_to_store(&first_text, Path::new(MAP));
        assert!(lookup(&first_text).starts_with("MISSING:"));
        second.with_own_services(|| {
            let contents = first.read_receiving_map_text(MAP);
            GameClient::admit_map_text_to_store_from_contents(&first_text, contents.as_deref());
        });
        first.with_own_services(|| {
            let contents = second.read_receiving_map_text(MAP);
            GameClient::admit_map_text_to_store_from_contents(&second_text, contents.as_deref());
        });
        assert_eq!(lookup(&first_text), "First archive label");
        assert_eq!(lookup(&second_text), "Second archive label");
        let contents = first.read_receiving_map_text("Maps/Absent/Absent.map");
        assert!(contents.is_none());
        GameClient::admit_map_text_to_store_from_contents(&first_text, contents.as_deref());
        assert!(lookup(&first_text).starts_with("MISSING:"));
        assert_eq!(lookup(&second_text), "Second archive label");
    }

    #[test]
    fn strict_definition_read_keeps_selected_local_before_same_named_big_and_true_missing() {
        let archive_root = tempfile::tempdir().unwrap();
        let local_root = tempfile::tempdir().unwrap();
        let name = "Data/INI/Object/OwnedStrictSource.ini";
        let archive = b"Object ArchiveVersion\nScale = 3\nEnd\n";
        let local = b"Object LocalVersion\nScale = 2\nEnd\n";
        create_single_file_big(
            &archive_root.path().join("OwnedStrictSource.big"),
            name,
            archive,
        )
        .unwrap();
        let path = local_root.path().join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, local).unwrap();
        let mut files = ArchiveFileSystem::new();
        files.add_search_path(archive_root.path());
        files.init().unwrap();
        files.set_local_search_roots([local_root.path().to_owned()]);
        assert_eq!(
            files
                .read_optional_definition_source(name)
                .unwrap()
                .unwrap(),
            local
        );
        std::fs::remove_file(&path).unwrap();
        assert_eq!(
            files
                .read_optional_definition_source(name)
                .unwrap()
                .unwrap(),
            archive
        );
        assert!(
            files
                .read_optional_definition_source("Data/INI/Object/OwnedDefinitelyAbsent.ini")
                .unwrap()
                .is_none()
        );
    }
    #[test]
    fn invalid_generated_ini_skips_to_genuine_loose_then_actual_big_member() {
        let archive_root = tempfile::tempdir().unwrap();
        let generated_root = tempfile::tempdir().unwrap();
        let genuine_root = tempfile::tempdir().unwrap();
        let virtual_path = "Data/INI/Default/OwnedGeneratedShadowProbe.ini";
        let archive_text = b"ObjectCreationList OwnedArchiveProbe\nEnd\n";
        let loose_text = b"ObjectCreationList OwnedLooseProbe\nEnd\n";
        create_single_file_big(
            &archive_root.path().join("OwnedIniAuthority.big"),
            virtual_path,
            archive_text,
        )
        .unwrap();
        let generated = generated_root.path().join(virtual_path);
        let genuine = genuine_root.path().join(virtual_path);
        std::fs::create_dir_all(generated.parent().unwrap()).unwrap();
        std::fs::create_dir_all(genuine.parent().unwrap()).unwrap();
        std::fs::write(&generated, b".ini\0\0\0\x94Data\\INI\\DirectoryTable.ini").unwrap();
        std::fs::write(&genuine, loose_text).unwrap();
        let mut files = ArchiveFileSystem::new();
        files.add_search_path(archive_root.path());
        files.init().unwrap();
        files.set_local_search_roots([
            generated_root.path().to_owned(),
            genuine_root.path().to_owned(),
        ]);
        assert_eq!(
            files.resolve_local_file(virtual_path),
            Some(genuine.clone())
        );
        assert_eq!(files.open_file_sync(virtual_path).unwrap(), loose_text);
        std::fs::remove_file(genuine).unwrap();
        assert!(files.resolve_local_file(virtual_path).is_none());
        assert!(files.get_archive_filename_for_file(virtual_path).is_some());
        assert_eq!(files.open_file_sync(virtual_path).unwrap(), archive_text);
        assert_eq!(
            std::fs::read(generated).unwrap(),
            b".ini\0\0\0\x94Data\\INI\\DirectoryTable.ini"
        );
    }

    #[test]
    fn non_ini_binary_loose_override_keeps_existing_priority() {
        let root = tempfile::tempdir().unwrap();
        let virtual_path = "Art/Textures/OwnedBinaryAuthorityProbe.dds";
        let path = root.path().join(virtual_path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let bytes = b"DDS \0\xff\x94";
        std::fs::write(&path, bytes).unwrap();
        let mut files = ArchiveFileSystem::new();
        files.set_local_search_roots([root.path().to_owned()]);
        assert_eq!(files.resolve_local_file(virtual_path), Some(path));
        assert_eq!(files.open_file_sync(virtual_path).unwrap(), bytes);
    }

    #[test]
    fn archive_system_initializes() {
        let mut archive_system = ArchiveFileSystem::new();
        assert!(archive_system.init().is_ok());
    }

    #[test]
    fn streaming_reader_reports_missing_files() {
        let mut archive_system = ArchiveFileSystem::new();
        archive_system.init().unwrap();
        let result = archive_system.open_reader("does/not/exist.txt");
        assert!(result.is_err());
    }

    #[test]
    fn archive_read_snapshot_matches_serial_bytes_and_invalidates_after_late_mount() {
        let root = tempfile::tempdir().unwrap();
        let virtual_path = "Art/W3D/OwnedSnapshotProbe.w3d";
        let first_big = root.path().join("first.big");
        let second_big = root.path().join("second.big");
        create_single_file_big(&first_big, virtual_path, b"first archive").unwrap();
        create_single_file_big(&second_big, virtual_path, b"second archive").unwrap();

        let mut files = ArchiveFileSystem::new();
        files.set_local_search_roots(Vec::new());
        files.load_big_file(&first_big).unwrap();
        assert_eq!(files.open_file_sync(virtual_path).unwrap(), b"first archive");

        let snapshot = files.archive_read_snapshot();
        assert!(std::sync::Arc::ptr_eq(&snapshot, &files.archive_read_snapshot()));
        assert_eq!(
            snapshot.read_file(virtual_path).unwrap().as_deref(),
            Some(&b"first archive"[..])
        );

        files.load_big_file(&second_big).unwrap();
        assert_eq!(files.open_file_sync(virtual_path).unwrap(), b"second archive");
        let recaptured = files.archive_read_snapshot();
        assert!(!std::sync::Arc::ptr_eq(&snapshot, &recaptured));
        assert_eq!(
            recaptured.read_file(virtual_path).unwrap().as_deref(),
            Some(&b"second archive"[..])
        );
    }

    #[test]
    fn concurrent_read_snapshot_preserves_loose_override_before_archive() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<ArchiveReadSnapshot>();

        let root = tempfile::tempdir().unwrap();
        let virtual_path = "OwnedConcurrentSnapshotProbe.bin";
        create_single_file_big(
            &root.path().join("owner.big"),
            virtual_path,
            b"archive bytes",
        )
        .unwrap();

        let mut files = ArchiveFileSystem::new();
        files.set_local_search_roots([root.path().to_path_buf()]);
        files.load_big_file(root.path().join("owner.big")).unwrap();
        let snapshot = files.concurrent_read_snapshot();
        assert_eq!(
            snapshot.read_file(virtual_path).unwrap().as_deref(),
            Some(&b"archive bytes"[..])
        );

        let worker_snapshot = snapshot.clone();
        let worker_bytes = std::thread::spawn(move || {
            worker_snapshot.read_file(virtual_path).unwrap()
        })
        .join()
        .unwrap();
        assert_eq!(worker_bytes.as_deref(), Some(&b"archive bytes"[..]));

        std::fs::write(root.path().join(virtual_path), b"loose bytes").unwrap();
        assert_eq!(
            snapshot.read_file(virtual_path).unwrap().as_deref(),
            Some(&b"loose bytes"[..])
        );
    }

    #[test]
    fn interleaved_archive_owners_read_same_name_from_their_own_local_roots() {
        let first_root = tempfile::tempdir().unwrap();
        let second_root = tempfile::tempdir().unwrap();
        let unique = first_root.path().file_name().unwrap().to_string_lossy();
        let virtual_path = format!("codex_asset_resolver_{unique}_shared.bin");
        assert!(
            !Path::new(&virtual_path).exists(),
            "the fixture name must not be shadowed by the current directory"
        );

        let first_local = first_root.path().join(&virtual_path);
        let second_local = second_root.path().join(&virtual_path);
        std::fs::write(&first_local, b"first local owner").unwrap();
        std::fs::write(&second_local, b"second local owner").unwrap();

        let first_big = first_root.path().join("owner.big");
        let second_big = second_root.path().join("owner.big");
        create_single_file_big(&first_big, &virtual_path, b"first BIG").unwrap();
        create_single_file_big(&second_big, &virtual_path, b"second BIG").unwrap();

        let mut first = ArchiveFileSystem::new();
        let mut second = ArchiveFileSystem::new();
        first.set_local_search_roots(Vec::new());
        second.set_local_search_roots(Vec::new());
        first.load_big_file(&first_big).unwrap();
        second.load_big_file(&second_big).unwrap();
        assert_eq!(first.open_file_sync(&virtual_path).unwrap(), b"first BIG");
        assert_eq!(second.open_file_sync(&virtual_path).unwrap(), b"second BIG");

        first.set_local_search_roots([first_root.path().to_path_buf()]);
        second.set_local_search_roots([second_root.path().to_path_buf()]);
        assert!(first.does_file_exist(&virtual_path));
        assert!(second.does_file_exist(&virtual_path));

        assert_eq!(
            first.open_file_sync(&virtual_path).unwrap(),
            b"first local owner"
        );
        assert_eq!(
            second.open_file_sync(&virtual_path).unwrap(),
            b"second local owner"
        );

        let mut first_reader = first.open_reader(&virtual_path).unwrap();
        let mut second_reader = second.open_reader(&virtual_path).unwrap();
        let mut first_stream = Vec::new();
        first_reader.read_to_end(&mut first_stream).unwrap();
        let mut second_stream = Vec::new();
        second_reader.read_to_end(&mut second_stream).unwrap();
        assert_eq!(first_stream, b"first local owner");
        assert_eq!(second_stream, b"second local owner");
    }

    #[test]
    fn configured_local_roots_precede_a_working_directory_collision() {
        // The default owner includes CWD in its roots. Reconfigured owners must
        // not discover an extra implicit root ahead of their mod/language roots.
        let cwd = std::env::current_dir().unwrap();
        let cwd_fixture = tempfile::tempdir_in(&cwd).unwrap();
        let relative = cwd_fixture
            .path()
            .strip_prefix(&cwd)
            .unwrap()
            .join("Owner.asset");
        std::fs::write(cwd.join(&relative), b"working directory").unwrap();
        let owner_root = tempfile::tempdir().unwrap();
        let owner_file = owner_root.path().join(&relative);
        std::fs::create_dir_all(owner_file.parent().unwrap()).unwrap();
        std::fs::write(&owner_file, b"owning instance").unwrap();

        let mut files = ArchiveFileSystem::new();
        let virtual_path = relative.to_str().unwrap();
        assert_eq!(
            files.open_file_sync(virtual_path).unwrap(),
            b"working directory"
        );
        files.set_local_search_roots([owner_root.path().to_path_buf()]);
        assert_eq!(
            files.open_file_sync(virtual_path).unwrap(),
            b"owning instance"
        );
        files.set_local_search_roots(Vec::new());
        assert!(!files.does_file_exist(virtual_path));
        assert!(files.open_file_sync(virtual_path).is_err());
        // An explicitly supplied absolute file remains a caller-owned input.
        assert_eq!(
            files.open_file_sync(owner_file.to_str().unwrap()).unwrap(),
            b"owning instance"
        );
    }

    #[test]
    fn archive_statistics_default() {
        let archive_system = ArchiveFileSystem::new();
        let stats = archive_system.get_statistics();
        assert_eq!(stats.total_archives, 0);
        assert_eq!(stats.total_files, 0);
        assert_eq!(stats.unique_files, 0);
    }

    #[test]
    fn init_discovers_retail_archives_from_install_layout() {
        if game_engine::common::system::install_layout::zh_install_roots().is_empty() {
            eprintln!("Skipping retail archive discovery test: no INIZH.big install found");
            return;
        }

        let mut archive_system = ArchiveFileSystem::new();
        archive_system.init().unwrap();

        let loaded: Vec<String> = archive_system
            .get_loaded_archives()
            .into_iter()
            .map(|archive| archive.replace('\\', "/").to_ascii_lowercase())
            .collect();
        assert_eq!(archive_system.get_statistics().total_archives, loaded.len());

        assert!(
            loaded.iter().any(|archive| archive.ends_with("/inizh.big")),
            "INIZH.big should be loaded from the discovered install layout"
        );
        assert!(
            loaded
                .iter()
                .any(|archive| archive.ends_with("/audioenglishzh.big")),
            "localized English audio archive should be loaded"
        );
        assert!(
            archive_system.does_file_exist("data/ini/gamedata.ini"),
            "virtual lookups should be case-insensitive"
        );
        assert!(
            archive_system.does_file_exist("Data\\Audio\\Sounds\\English\\aangr01a.wav"),
            "localized archive entries should accept C++ backslash paths"
        );

        let owner = archive_system
            .get_archive_filename_for_file("DATA/INI/GAMEDATA.INI")
            .expect("GameData.ini should resolve to its owning archive")
            .replace('\\', "/")
            .to_ascii_lowercase();
        assert!(
            owner.ends_with("/inizh.big"),
            "GameData.ini should be owned by INIZH.big, got {owner}"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn parallel_child_installs_keep_archive_precedence_isolated() {
        const CHILD: &str = "GENERALS_ARCHIVE_PARALLEL_CHILD";
        const ENTRY: &str = "Data/INI/ParallelEnvIsolation.ini";
        if let Ok(case) = std::env::var(CHILD) {
            let expected: &[u8] = match case.as_str() {
                "first" => b"first asset",
                "second" => b"second asset",
                other => panic!("unexpected archive case {other}"),
            };
            let mut files = ArchiveFileSystem::new();
            files.init().unwrap();
            let data = futures::executor::block_on(files.open_file(ENTRY)).unwrap();
            assert_eq!(data, expected);
            return;
        }

        let temp = tempfile::tempdir().unwrap();
        let module = module_path!()
            .strip_prefix("generals_main::")
            .unwrap_or(module_path!());
        let exact = format!("{module}::parallel_child_installs_keep_archive_precedence_isolated");
        let mut children = Vec::new();
        for (case, content) in [("first", &b"first asset"[..]), ("second", &b"second asset"[..])] {
            let assets = temp.path().join(case).join("assets");
            let install = temp.path().join(case).join("install");
            std::fs::create_dir_all(&assets).unwrap();
            std::fs::create_dir_all(&install).unwrap();
            create_single_file_big(&assets.join("INIZH.big"), ENTRY, content).unwrap();
            create_single_file_big(&install.join("INIZH.big"), ENTRY, b"lower priority").unwrap();
            let child = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", &exact, "--nocapture"])
                .env(CHILD, case)
                .env("GENERALS_ASSETS_DIR", assets)
                .env("GENERALS_INSTALL_PATH", install)
                .env_remove("GENERALS_BASE_DIR")
                .env_remove("GENERALS_BASE_INSTALL_PATH")
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .spawn()
                .unwrap();
            children.push(child);
        }
        for child in children {
            let output = child.wait_with_output().unwrap();
            assert!(
                output.status.success(),
                "parallel archive child failed: stdout={}\nstderr={}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            assert!(
                String::from_utf8_lossy(&output.stdout).contains("1 passed; 0 failed"),
                "parallel archive child did not run the requested test"
            );
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn init_discovers_direct_install_path_from_env() {
        let Some(temp_dir) = install_env_child("init_discovers_direct_install_path_from_env", "GENERALS_INSTALL_PATH") else {
            return;
        };
        let archive_path = temp_dir.join("INIZH.big");
        create_single_file_big(
            &archive_path,
            "Data/INI/EnvInstall.ini",
            b"env install data",
        )
        .unwrap();

        let mut archive_system = ArchiveFileSystem::new();
        archive_system.init().unwrap();

        assert!(
            archive_system.does_file_exist("data/ini/envinstall.ini"),
            "GENERALS_INSTALL_PATH should load BIG files directly in the install directory"
        );
        let data = futures::executor::block_on(archive_system.open_file("Data/INI/EnvInstall.ini"))
            .unwrap();
        assert_eq!(data, b"env install data");
    }

    #[test]
    fn nested_and_absolute_case_insensitive_archive_paths_load_entries() {
        let temp_dir = tempfile::tempdir().unwrap();
        let actual_dir = temp_dir.path().join("Data").join("English");
        std::fs::create_dir_all(&actual_dir).unwrap();
        let actual_archive = actual_dir.join("AudioEnglishZH.big");
        create_single_file_big(
            &actual_archive,
            "Data/INI/CaseInsensitiveArchiveProbe.ini",
            b"archive content",
        )
        .unwrap();

        let absolute = temp_dir.path().join("data/english/audioenglishzh.big");
        for requested in [
            "data/english/audioenglishzh.big".to_owned(),
            absolute.to_string_lossy().into_owned(),
        ] {
            let mut files = ArchiveFileSystem::new();
            files.add_search_path(temp_dir.path());
            files.set_local_search_roots(Vec::new());
            let archive = files
                .find_archive(&requested)
                .expect("archive path should resolve case-insensitively");
            files.load_big_file(&archive).unwrap();
            assert_eq!(
                files.open_file_sync("data/ini/caseinsensitivearchiveprobe.ini").unwrap(),
                b"archive content"
            );
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn base_generals_search_includes_steam_windows_game_and_env() {
        let Some(temp_dir) = install_env_child("base_generals_search_includes_steam_windows_game_and_env", "GENERALS_BASE_DIR") else {
            return;
        };

        let candidates = base_generals_search_candidates();
        let rendered: Vec<String> = candidates
            .iter()
            .map(|p| p.to_string_lossy().replace('\\', "/").to_ascii_lowercase())
            .collect();

        assert!(
            rendered.iter().any(|p| p.contains("steamapps/common")
                && p.contains("command")
                && p.contains("generals")
                && !p.contains("zero hour")),
            "Steam common Generals install must be probed"
        );
        assert!(
            rendered
                .iter()
                .any(|p| p.contains("windows_game") && p.ends_with("extracted_big_files/w3d.big")),
            "repo windows_game extract W3D.big must be probed even if absent"
        );
        assert!(
            rendered
                .iter()
                .any(|p| p.contains("windows_game")
                    && p.ends_with("extracted_big_files/w3denglish.big")),
            "repo windows_game extract W3DEnglish.big must be probed even if absent"
        );
        assert!(
            rendered.iter().any(|p| p.contains("windows_game")
                && p.contains("command")
                && p.contains("generals")
                && !p.contains("zero hour")
                && !p.contains("extracted_big")),
            "windows_game sibling Generals install must be probed"
        );
        let base = temp_dir
            .to_string_lossy()
            .replace('\\', "/")
            .to_ascii_lowercase();
        assert!(
            rendered.iter().any(|p| p == &base || p.starts_with(&base)),
            "GENERALS_BASE_DIR must be in the search"
        );
    }

    #[test]
    fn discovers_base_archives_beneath_combined_download_wrapper() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp
            .path()
            .join("Command and Conquer Generals + Zero Hour (installer)")
            .join("Command and Conquer Generals + Zero Hour")
            .join("Command and Conquer Generals");
        std::fs::create_dir_all(&base).unwrap();
        assert!(base_generals_dirs_in_downloads(temp.path()).contains(&base));
    }

    #[test]
    fn sibling_base_generals_filter_rejects_workspaces_and_accepts_real_installs() {
        let temp = tempfile::tempdir().unwrap();

        let hidden = temp.path().join(".generals-build");
        std::fs::create_dir_all(&hidden).unwrap();
        std::fs::write(hidden.join("W3D.big"), b"big").unwrap();
        assert!(!looks_like_sibling_base_generals_install(&hidden));

        let cargo_workspace = temp.path().join("generals-cargo-workspace");
        std::fs::create_dir_all(cargo_workspace.join("Data")).unwrap();
        std::fs::write(cargo_workspace.join("Cargo.toml"), b"[package]").unwrap();
        std::fs::write(cargo_workspace.join("Data/W3D.big"), b"big").unwrap();
        assert!(!looks_like_sibling_base_generals_install(&cargo_workspace));

        let git_workspace = temp.path().join("generals-git-workspace");
        std::fs::create_dir_all(git_workspace.join(".git")).unwrap();
        assert!(!looks_like_sibling_base_generals_install(&git_workspace));

        let empty = temp.path().join("empty-case/Generals");
        std::fs::create_dir_all(&empty).unwrap();
        assert!(!looks_like_sibling_base_generals_install(&empty));

        let direct_install = temp.path().join("Command & Conquer Generals");
        std::fs::create_dir_all(&direct_install).unwrap();
        std::fs::write(direct_install.join("W3D.big"), b"big").unwrap();
        assert!(looks_like_sibling_base_generals_install(&direct_install));

        let data_install = temp.path().join("data-case/Generals");
        std::fs::create_dir_all(data_install.join("Data")).unwrap();
        std::fs::write(data_install.join("Data/W3D.big"), b"big").unwrap();
        assert!(looks_like_sibling_base_generals_install(&data_install));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn init_mounts_base_generals_w3d_from_generals_base_dir() {
        let Some(temp_dir) = install_env_child("init_mounts_base_generals_w3d_from_generals_base_dir", "GENERALS_BASE_DIR") else {
            return;
        };
        create_single_file_big(
            &temp_dir.join("W3D.big"),
            "Art/W3D/BaseUnit.w3d",
            b"w3d",
        )
        .unwrap();
        create_single_file_big(
            &temp_dir.join("W3DEnglish.big"),
            "Art/W3D/BaseUnitEN.w3d",
            b"w3den",
        )
        .unwrap();

        let mut archive_system = ArchiveFileSystem::new();
        archive_system.init().unwrap();

        let loaded: Vec<String> = archive_system
            .get_loaded_archives()
            .into_iter()
            .map(|a| a.replace('\\', "/").to_ascii_lowercase())
            .collect();
        assert!(
            loaded.iter().any(|a| a.ends_with("/w3d.big")),
            "GENERALS_BASE_DIR W3D.big should mount, got {loaded:?}"
        );
        assert!(
            loaded.iter().any(|a| a.ends_with("/w3denglish.big")),
            "GENERALS_BASE_DIR W3DEnglish.big should mount, got {loaded:?}"
        );
        assert!(archive_system.does_file_exist("art/w3d/baseunit.w3d"));
        assert!(archive_system.does_file_exist("art/w3d/baseuniten.w3d"));
    }

    #[test]
    fn warn_base_archives_does_not_treat_zh_w3d_as_base() {
        // warn_if_base_archives_missing matches `ends_with("w3d.big")`.
        // W3DZH.big / W3DEnglish.big must not silence a missing W3D.big.
        assert!(!"w3dzh.big".ends_with("w3d.big"));
        assert!("w3d.big".ends_with("w3d.big"));
        assert!(!"w3denglish.big".ends_with("w3d.big"));
        assert!(!"textureszh.big".ends_with("textures.big"));
    }
}
