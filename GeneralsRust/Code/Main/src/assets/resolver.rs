//! Owned filesystem lookup state for live game assets.
//!
//! Each live `ArchiveFileSystem` owns one resolver alongside its BIG mounts.
//! Search roots and negative lookups therefore share the lifetime of the live
//! asset set instead of being process-global mutable state.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use game_engine::common::system::local_file_system::LocalFileSystem;

#[derive(Debug, Clone, Default)]
pub struct LiveAssetResolver {
    roots: Vec<PathBuf>,
    missing_keys: HashSet<String>,
    #[cfg(test)]
    miss_probes: HashMap<String, usize>,
    /// Instance-owned mesh-resolve honesty + missing-W3D diagnostics.
    pub mesh_resolve: crate::assets::mesh_asset_resolve::MeshResolveState,
}

impl LiveAssetResolver {
    pub fn new(roots: impl IntoIterator<Item = PathBuf>) -> Self {
        let mut resolver = Self::default();
        resolver.set_roots(roots);
        resolver
    }

    /// Replace ordered local roots after language and mod configuration is read.
    pub fn set_roots(&mut self, roots: impl IntoIterator<Item = PathBuf>) {
        let mut seen = HashSet::new();
        self.roots = roots
            .into_iter()
            .filter(|path| seen.insert(path.to_string_lossy().to_ascii_lowercase()))
            .collect();
        // A changed search topology invalidates the instance's old misses.
        self.missing_keys.clear();
        #[cfg(test)]
        self.miss_probes.clear();
    }

    pub fn roots(&self) -> &[PathBuf] {
        &self.roots
    }

    /// Return the first existing candidate. Positive lookups are deliberately
    /// uncached; negative lookups retain the legacy per-key/session behavior.
    pub fn resolve_file(&mut self, key: &str, candidates: &[PathBuf]) -> Option<PathBuf> {
        self.lookup(key, |_| candidates.iter().find_map(|path| resolve_regular_file(path)))
    }

    fn lookup(
        &mut self,
        key: &str,
        probe: impl FnOnce(&Self) -> Option<PathBuf>,
    ) -> Option<PathBuf> {
        let cache_key = key.to_ascii_lowercase();
        if self.missing_keys.contains(&cache_key) {
            return None;
        }
        let found = probe(self);
        if found.is_none() {
            #[cfg(test)]
            {
                *self.miss_probes.entry(cache_key.clone()).or_insert(0) += 1;
            }
            self.missing_keys.insert(cache_key);
        }
        found
    }

    #[cfg(test)]
    pub fn miss_cached(&self, key: &str) -> bool {
        self.missing_keys.contains(&key.to_ascii_lowercase())
    }

    #[cfg(test)]
    pub fn miss_probe_count(&self, key: &str) -> usize {
        self.miss_probes
            .get(&key.to_ascii_lowercase())
            .copied()
            .unwrap_or(0)
    }

    /// Direct files precede Art/W3D under each root. Match Windows casing
    /// while retaining the first spelling when configured roots overlap.
    fn candidate_paths<'a>(&'a self, names: &'a [String]) -> impl Iterator<Item = PathBuf> + 'a {
        let mut seen = HashSet::new();
        self.roots
            .iter()
            .flat_map(move |root| {
                names
                    .iter()
                    .map(move |name| root.join(name))
                    .chain(names.iter().map(move |name| root.join("Art/W3D").join(name)))
            })
            .filter(move |path| seen.insert(path.to_string_lossy().to_ascii_lowercase()))
    }

    pub fn candidates(&self, names: &[String]) -> Vec<PathBuf> {
        self.candidate_paths(names).collect()
    }

    pub fn resolve_under_roots(&mut self, key: &str, names: &[String]) -> Option<PathBuf> {
        self.resolve_under_roots_with(key, || names)
    }

    /// Build names only on a fresh lookup, and stop joining paths at the first hit.
    pub(super) fn resolve_under_roots_with<N: AsRef<[String]>>(
        &mut self,
        key: &str,
        names: impl FnOnce() -> N,
    ) -> Option<PathBuf> {
        self.lookup(key, |resolver| {
            let names = names();
            resolver
                .candidate_paths(names.as_ref())
                .find_map(|path| resolve_regular_file(&path))
        })
    }

    /// Compatibility selection for readers that retain their own I/O error
    /// behavior and historically retried a path after a miss.
    pub fn first_existing_candidate(&self, candidates: &[PathBuf]) -> Option<PathBuf> {
        candidates
            .iter()
            .find_map(|path| resolve_existing_path_case_insensitive(path))
    }
}

#[cfg(any(test, not(target_os = "macos")))]
type DirectoryIndex = std::sync::Mutex<HashMap<String, HashMap<String, PathBuf>>>;

#[cfg(any(test, not(target_os = "macos")))]
use crate::lock_or_recover;

/// Preserve each reader's cache lifetime. Clone only the requested entry,
/// since a texture directory can contain thousands of unrelated names.
#[cfg(any(test, not(target_os = "macos")))]
pub(super) fn indexed_component(
    cache: &DirectoryIndex,
    dir: &Path,
    part: &str,
) -> Option<PathBuf> {
    let key = dir.to_string_lossy().into_owned();
    let name = part.to_ascii_lowercase();
    {
        let guard = lock_or_recover(cache);
        if let Some(index) = guard.get(&key) {
            return index.get(&name).cloned();
        }
    }
    let mut index = HashMap::new();
    for entry in std::fs::read_dir(dir).ok()? {
        let entry = entry.ok()?;
        let folded = entry.file_name().to_string_lossy().to_ascii_lowercase();
        index.entry(folded).or_insert_with(|| entry.path());
    }
    let found = index.get(&name).cloned();
    let mut guard = lock_or_recover(cache);
    if guard.len() > 4096 {
        guard.clear();
    }
    guard.insert(key, index);
    found
}

fn resolve_regular_file(path: &Path) -> Option<PathBuf> {
    let (resolved, metadata) = resolve_with_metadata(path)?;
    metadata.is_file().then_some(resolved)
}

fn resolve_existing_path_case_insensitive(path: &Path) -> Option<PathBuf> {
    resolve_with_metadata(path).map(|(path, _)| path)
}

pub(super) fn resolve_with_metadata(path: &Path) -> Option<(PathBuf, std::fs::Metadata)> {
    #[cfg(target_os = "macos")]
    {
        LocalFileSystem::resolve_existing_path_with_metadata(path)
    }
    #[cfg(not(target_os = "macos"))]
    {
        LocalFileSystem::resolve_with_metadata(path, |dir, part| {
            indexed_component(&crate::main_services::main_services().resolver_dir_index, dir, part)
        })
    }
}

pub(crate) fn default_asset_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        roots.push(cwd.clone());
        for rel in super::mesh_asset_resolve::W3D_SEARCH_ROOT_RESIDUALS {
            roots.push(cwd.join(rel));
        }
        roots.push(cwd.join("../../../windows_game/extracted_big_files/W3DZH/Art/W3D"));
        roots.push(cwd.join("../../../windows_game/extracted_big_files/W3DEnglishZH/Art/W3D"));
        roots.push(cwd.join("../../Tools/w3d_to_gltf/W3D"));
        roots.push(cwd.join("../Tools/w3d_to_gltf/W3D"));
    }
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    roots.push(manifest.join("assets"));
    roots.push(manifest.join("../Tools/w3d_to_gltf/W3D"));
    roots.push(manifest.join("../../windows_game/extracted_big_files/W3DZH/Art/W3D"));
    roots.push(manifest.join("../../../windows_game/extracted_big_files/W3DZH/Art/W3D"));
    roots.push(manifest.join("../../../windows_game/extracted_big_files/W3DEnglishZH/Art/W3D"));
    for rel in super::mesh_asset_resolve::W3D_SEARCH_ROOT_RESIDUALS {
        roots.push(manifest.join("../../../").join(rel));
    }
    roots
}

pub(crate) fn prepend_roots(base: &[PathBuf], overrides: &[PathBuf]) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    let mut seen = HashSet::new();
    for path in overrides.iter().chain(base) {
        if seen.insert(path.to_string_lossy().to_ascii_lowercase()) {
            roots.push(path.clone());
        }
    }
    roots
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn indexed_component_preserves_directory_identity_and_reader_scope() {
        let root = tempdir().unwrap();
        let dir = root.path().join("Art");
        fs::create_dir(&dir).unwrap();
        let file = dir.join("Smoke.TGA");
        fs::write(&file, b"smoke").unwrap();
        let first = DirectoryIndex::default();
        assert_eq!(indexed_component(&first, &dir, "smoke.tga"), Some(file.clone()));
        assert_eq!(indexed_component(&first, &dir, "SMOKE.TGA"), Some(file));
        let other = root.path().join("art");
        if !other.exists() {
            fs::create_dir(&other).unwrap();
            assert_eq!(indexed_component(&first, &other, "Smoke.TGA"), None);
        }
        let added = dir.join("Cloud.TGA");
        fs::write(&added, b"cloud").unwrap();
        assert_eq!(indexed_component(&DirectoryIndex::default(), &dir, "cloud.tga"), Some(added));
    }

    #[test]
    fn interleaved_owned_resolvers_keep_root_and_negative_cache_state_separate() {
        let first = tempdir().unwrap();
        let second = tempdir().unwrap();
        fs::write(first.path().join("Shared.W3D"), b"first").unwrap();
        fs::write(second.path().join("Shared.W3D"), b"second").unwrap();
        let names = vec!["Shared.W3D".to_string()];
        let absent = vec!["Missing.W3D".to_string()];
        let mut resolver_a = LiveAssetResolver::new(vec![first.path().to_path_buf()]);
        let mut resolver_b = LiveAssetResolver::new(vec![second.path().to_path_buf()]);

        assert_eq!(
            resolver_a.resolve_under_roots("Shared", &names).unwrap(),
            first.path().join("Shared.W3D")
        );
        assert_eq!(
            resolver_b.resolve_under_roots("Shared", &names).unwrap(),
            second.path().join("Shared.W3D")
        );
        assert_eq!(resolver_a.resolve_under_roots("Missing", &absent), None);
        fs::write(second.path().join("Missing.W3D"), b"now present").unwrap();
        assert!(resolver_a.miss_cached("Missing"));
        assert_eq!(resolver_a.resolve_under_roots("Missing", &absent), None);
        assert_eq!(
            resolver_b.resolve_under_roots("Missing", &absent),
            Some(second.path().join("Missing.W3D"))
        );
        assert_eq!(resolver_a.miss_probe_count("missing"), 1);
        assert_eq!(resolver_b.miss_probe_count("missing"), 0);
    }

    #[test]
    fn cached_miss_skips_name_generation_until_roots_change() {
        let root = tempdir().unwrap();
        let mut resolver = LiveAssetResolver::new([root.path().to_owned()]);
        let names = ["Unit.w3d".to_owned()];
        assert_eq!(resolver.resolve_under_roots("UNIT", &names), None);
        let file = root.path().join("Unit.w3d");
        fs::write(&file, b"new asset").unwrap();
        assert_eq!(
            resolver.resolve_under_roots_with("unit", || -> Vec<String> {
                panic!("cached misses must skip candidate generation")
            }),
            None
        );
        resolver.set_roots([root.path().to_owned()]);
        assert_eq!(resolver.resolve_under_roots("unit", &names), Some(file));
    }

    #[test]
    fn first_spelling_wins_across_direct_and_nested_paths() {
        let root = PathBuf::from("assets");
        let nested = root.join("Art/W3D");
        let resolver = LiveAssetResolver::new([root.clone(), nested.clone()]);
        assert_eq!(
            resolver.candidates(&["Unit.w3d".into(), "UNIT.W3D".into(), "Other.W3D".into()]),
            [root, nested.clone(), nested.join("Art/W3D")]
                .into_iter()
                .flat_map(|dir| [dir.join("Unit.w3d"), dir.join("Other.W3D")])
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn ordered_roots_and_case_insensitive_components_match_live_lookup() {
        let mod_root = tempdir().unwrap();
        let base_root = tempdir().unwrap();
        fs::create_dir_all(mod_root.path().join("art/w3d")).unwrap();
        fs::create_dir_all(base_root.path().join("ART/W3D")).unwrap();
        fs::write(mod_root.path().join("art/w3d/Unit.W3D"), b"mod").unwrap();
        fs::write(base_root.path().join("ART/W3D/Unit.W3D"), b"base").unwrap();
        let mut resolver = LiveAssetResolver::new(vec![
            mod_root.path().to_path_buf(),
            base_root.path().to_path_buf(),
        ]);
        let names = vec!["UNIT.w3d".to_string()];

        let resolved = resolver
            .resolve_under_roots("Unit", &names)
            .expect("case-insensitive lookup should find the asset");
        let resolved_identity = fs::canonicalize(resolved).unwrap();
        let mod_root_identity = fs::canonicalize(mod_root.path()).unwrap();
        assert!(
            resolved_identity.starts_with(&mod_root_identity),
            "the first override root wins even if the filesystem preserves another spelling"
        );
        assert_eq!(fs::read(resolved_identity).unwrap(), b"mod");
    }
}
