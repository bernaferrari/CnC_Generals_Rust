////////////////////////////////////////////////////////////////////////////////
//                                                                            //
//  (c) 2001-2003 Electronic Arts Inc.                                       //
//                                                                            //
////////////////////////////////////////////////////////////////////////////////

// WW3D Asset Manager - Port of C++ WW3DAssetManager
// Handles texture and model loading from INI-defined object templates
// Reference: /GeneralsMD/Code/Libraries/Source/WWVegas/WW3D2/assetmgr.cpp

use crate::assets::archive::ArchiveFileSystem;
use crate::assets::ini_parser::{
    AuthoredConditionModelSelection, AuthoredDrawModel, IniParser, ObjectDefinition,
};
use anyhow::Result;
use log::{debug, info, warn};
use std::collections::HashMap;
use std::sync::Arc;
#[cfg(not(target_arch = "wasm32"))]
use std::time::Instant;
#[cfg(target_arch = "wasm32")]
use web_time::Instant;

mod inheritance;
mod ini_parallel;
mod shared_content;

pub use shared_content::{ObjectCatalog, SharedRetailContent};
pub(crate) use shared_content::{SharedRetailTexture, retail_sources_fingerprint};

/// WW3D Asset Manager - Manages object definitions and their associated assets
/// Equivalent to C++ WW3DAssetManager::Get_Texture() and object template system
pub struct WW3DAssetManager {
    /// Resolved object definitions and their lookups (shared read-only).
    catalog: Arc<ObjectCatalog>,

    /// INI parser instance (its raw definitions are dropped after loading)
    ini_parser: IniParser,

    /// Whether INI files have been loaded
    initialized: bool,
}

impl WW3DAssetManager {
    /// Create a new WW3D Asset Manager
    pub fn new() -> Self {
        Self {
            catalog: Arc::new(ObjectCatalog::default()),
            ini_parser: IniParser::new(),
            initialized: false,
        }
    }

    /// Initialize by loading all object INI files from INIZH.big
    /// Matches C++ behavior of loading object templates at startup
    pub async fn initialize(&mut self, archive_system: &mut ArchiveFileSystem) -> Result<()> {
        if self.initialized {
            warn!("WW3DAssetManager already initialized");
            return Ok(());
        }

        info!("Initializing WW3DAssetManager - Loading INI object definitions from INIZH.big");

        // Discover available object INIs directly from mounted archives.
        // This avoids stale hardcoded names and keeps parity with mods/expansions.
        let object_ini_files = Self::discover_object_ini_files(archive_system);

        // Read every source first: the fingerprint over the exact bytes
        // decides whether a catalogue this host already built applies.
        let total_files = object_ini_files.len();
        let read_start = Instant::now();
        let mut sources: Vec<(&String, String)> = Vec::with_capacity(total_files);
        for (idx, ini_file) in object_ini_files.iter().enumerate() {
            debug!(
                "📄 Loading INI file {}/{}: {}",
                idx + 1,
                total_files,
                ini_file
            );
            match archive_system.open_file(ini_file).await {
                Ok(data) => match String::from_utf8(data) {
                    Ok(content) => sources.push((ini_file, content)),
                    Err(_) => warn!("⚠️ Failed to decode {} as UTF-8", ini_file),
                },
                Err(e) => {
                    // File not found or other error - continue with next
                    debug!("File not found or not accessible: {}: {}", ini_file, e);
                }
            }
        }
        info!(
            "⏱️ bootstage ww3d.source_read completed in {:.2}ms",
            read_start.elapsed().as_secs_f64() * 1000.0
        );
        let fingerprint = retail_sources_fingerprint(
            sources
                .iter()
                .map(|(name, content)| (name.as_str(), content.as_str())),
        );
        let shared = SharedRetailContent::for_current_application();
        let _building = shared.as_ref().map(SharedRetailContent::begin_catalog_build);
        if let Some(catalog) = shared.as_ref().and_then(|s| s.catalog_for(fingerprint)) {
            info!(
                "✅ WW3DAssetManager adopted the host's shared catalogue ({} objects)",
                catalog.object_definitions.len()
            );
            self.catalog = catalog;
            self.initialized = true;
            return Ok(());
        }

        let parse_start = Instant::now();
        let chunk_results = Self::parse_object_ini_sources(&sources);
        let parse_elapsed = parse_start.elapsed().as_secs_f64() * 1000.0;
        info!("⏱️ bootstage ww3d.object_parse completed in {parse_elapsed:.2}ms");
        let merge_start = Instant::now();
        let mut total_objects_loaded = 0;
        let mut failed_files = 0usize;
        for (local_parser, chunk_loaded, errors) in chunk_results {
            failed_files += errors.len();
            for error in errors {
                warn!("⚠️ Failed to parse {}", error);
            }
            total_objects_loaded += chunk_loaded;
            self.ini_parser
                .merge_definitions(local_parser.into_definitions());
        }
        let files_processed = sources.len().saturating_sub(failed_files);
        drop(sources);
        info!(
            "⏱️ bootstage ww3d.definition_merge completed in {:.2}ms",
            merge_start.elapsed().as_secs_f64() * 1000.0
        );
        let inheritance_start = Instant::now();

        // Resolve inheritance from the parser's raw definitions, then drop
        // the parser's copy: only the resolved catalogue is ever read.
        let raw_definitions: HashMap<String, ObjectDefinition> = std::mem::replace(
            &mut self.ini_parser,
            IniParser::new(),
        )
        .get_all_definitions()
        .iter()
        .map(|(name, def)| (name.clone(), def.clone()))
        .collect();
        // Inheritance resolution is a pure deterministic function of each
        // object's name given the fixed raw table: memoization is only a
        // recompute cache, never an input.  That makes resolution safe to
        // parallelize with per-worker memos, exactly preserving the serial
        // recursion's output.  The default-template lookup is hoisted out of
        // the per-object path (it was a linear scan per object before).
        let default_template_name = raw_definitions
            .keys()
            .find(|key| Self::is_default_thing_template_name(key))
            .cloned();
        let mut resolved_definitions =
            Self::resolve_inherited_definitions_parallel(&raw_definitions, &default_template_name);
        drop(raw_definitions);
        info!(
            "⏱️ bootstage ww3d.inheritance_resolve completed in {:.2}ms",
            inheritance_start.elapsed().as_secs_f64() * 1000.0
        );
        let catalog_start = Instant::now();

        let mut definitions: Vec<(String, ObjectDefinition)> =
            resolved_definitions.into_iter().collect();
        definitions.sort_by(|a, b| a.0.cmp(&b.0));

        let mut catalog = ObjectCatalog::default();
        for (name, def) in definitions {
            catalog.register_definition_indices(&name);
            // Build texture and model caches for quick lookup
            if let Some(model) = &def.model_name {
                catalog.model_cache.insert(name.clone(), model.clone());
            }
            if let Some(texture) = def.get_primary_texture() {
                catalog.texture_cache.insert(name.clone(), texture.to_string());
            }
            catalog.object_definitions.insert(name, def);
        }
        self.catalog = Arc::new(catalog);
        info!(
            "⏱️ bootstage ww3d.catalog_build completed in {:.2}ms",
            catalog_start.elapsed().as_secs_f64() * 1000.0
        );
        if let Some(shared) = &shared {
            shared.publish_catalog(fingerprint, &self.catalog);
        }

        info!(
            "✅ WW3DAssetManager initialized: Loaded {} objects from {} INI files",
            total_objects_loaded, files_processed
        );

        self.initialized = true;
        Ok(())
    }

    fn is_default_object_ini(path: &str) -> bool {
        path.replace('\\', "/")
            .eq_ignore_ascii_case("Data/INI/Default/Object.ini")
    }

    fn discover_object_ini_files(archive_system: &ArchiveFileSystem) -> Vec<String> {
        Self::select_catalogue_object_ini_files(archive_system.list_all_files())
    }

    /// C++ `GameEngine.cpp:458` loads `Data\\INI\\Default\\Object.ini` first,
    /// then `Data\\INI\\Object`. Live catalogue also keeps `crate.ini`.
    fn select_catalogue_object_ini_files<I, S>(paths: I) -> Vec<String>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut default_object_ini = None;
        let mut discovered: Vec<String> = paths
            .into_iter()
            .map(|path| path.as_ref().replace('\\', "/"))
            .filter(|path| {
                if Self::is_default_object_ini(path) {
                    if default_object_ini.is_none() {
                        default_object_ini = Some(path.clone());
                    }
                    return false;
                }
                let normalized = path.to_ascii_lowercase();
                (normalized.starts_with("data/ini/object/") && normalized.ends_with(".ini"))
                    || normalized == "data/ini/crate.ini"
            })
            .collect();

        discovered.sort_by_key(|path| path.to_ascii_lowercase());
        discovered.dedup_by(|a, b| a.eq_ignore_ascii_case(b));

        discovered.insert(
            0,
            default_object_ini.unwrap_or_else(|| "Data/INI/Default/Object.ini".to_string()),
        );
        discovered
    }

    /// Get the texture filename for an object
    /// Matches C++ WW3DAssetManager::Get_Texture() behavior
    pub fn get_texture_for_object(&self, object_name: &str) -> Option<String> {
        self.get_texture_for_object_with_model(object_name, None)
    }

    /// Get the model filename for an object
    pub fn get_model_for_object(&self, object_name: &str) -> Option<String> {
        self.catalog.model_name_for_object(object_name).map(str::to_owned)
    }

    /// Select an exact source-authored model for the supplied C++
    /// ModelConditionFlags bit bank.  `None` means this Object identity is not
    /// present in the loaded catalogue; callers may then keep their separately
    /// authored template model, but must never synthesize a suffix variant.
    pub fn select_model_for_object_conditions(
        &self,
        object_name: &str,
        condition_bits: u128,
    ) -> Option<AuthoredConditionModelSelection> {
        self.resolve_object_definition(object_name, None)
            .map(|definition| definition.select_primary_model_for_conditions(condition_bits))
    }

    /// Select all exact W3D models contributed by source-authored Draw modules.
    ///
    /// `None` means the Object has no retained selectable Draw state (or is
    /// absent from the catalogue), so callers may keep an independent template
    /// model. `Some(vec![])` instead means source state exists but no module is
    /// safely drawable for this condition bank; callers must fail closed.
    pub fn select_draw_models_for_object_conditions(
        &self,
        object_name: &str,
        condition_bits: u128,
    ) -> Option<Vec<AuthoredDrawModel>> {
        self.catalog
            .select_draw_models_for_object_conditions(object_name, condition_bits)
    }

    /// Get the full object definition
    pub fn get_object_definition(&self, object_name: &str) -> Option<&ObjectDefinition> {
        self.catalog.object_definitions.get(object_name)
    }

    /// Resolve an object definition by its authored Object INI identity.
    ///
    /// `model_hint` is retained at this boundary for callers that carry W3D
    /// context, but it is deliberately not an identity fallback.  A single
    /// W3D basename can be used by distinct faction, condition-state, or
    /// reskin definitions; choosing the first matching definition would
    /// borrow the wrong texture/state rather than reproduce C++ rendering.
    pub fn resolve_object_definition(
        &self,
        object_name: &str,
        _model_hint: Option<&str>,
    ) -> Option<&ObjectDefinition> {
        self.catalog.resolve(object_name)
    }

    pub(super) fn object_catalog(&self) -> Arc<ObjectCatalog> {
        Arc::clone(&self.catalog)
    }

    /// Get all loaded object definitions
    pub fn get_all_objects(&self) -> &HashMap<String, ObjectDefinition> {
        &self.catalog.object_definitions
    }

    /// Take a stable, owned view of the resolved retail Object INI catalogue.
    ///
    /// Callers which seed gameplay templates must not retain a borrow through
    /// the asset-manager mutex.  Sorting also makes a complete seed
    /// deterministic, which matters for reproducible offline saves and
    /// diagnostics.
    pub fn object_definitions_snapshot(&self) -> Vec<(String, ObjectDefinition)> {
        let mut definitions: Vec<_> = self
            .catalog
            .object_definitions
            .iter()
            .map(|(name, definition)| (name.clone(), definition.clone()))
            .collect();
        definitions.sort_unstable_by(|(left, _), (right, _)| left.cmp(right));
        definitions
    }

    /// Overlay leftover map.ini Object CREATE_OVERRIDES onto the live catalog.
    pub fn overlay_object_create_overrides(
        &mut self,
        name: &str,
        reskin_from: &str,
        properties: &HashMap<String, String>,
    ) {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        let lookup_key = Self::normalize_object_key(name);
        let canonical = self
            .catalog
            .normalized_name_lookup
            .get(&lookup_key)
            .cloned()
            .unwrap_or_else(|| name.to_string());
        let mut definition =
            if let Some(existing) = self.catalog.object_definitions.get(&canonical).cloned() {
                existing
            } else if !reskin_from.is_empty() {
                if let Some(parent) = self.resolve_object_definition(reskin_from, None).cloned() {
                    let mut child = parent;
                    child.name = name.to_string();
                    child.parent_name = Some(reskin_from.to_string());
                    child
                } else {
                    let mut child = ObjectDefinition::new(name.to_string());
                    child.parent_name = Some(reskin_from.to_string());
                    child
                }
            } else {
                ObjectDefinition::new(name.to_string())
            };
        definition.apply_create_override_properties(properties);
        // A map overlay is this game's: copy the shared catalogue on write.
        let catalog = self.catalog_mut();
        catalog.register_definition_indices(&definition.name);
        if let Some(model) = definition.model_name.as_deref() {
            catalog
                .model_cache
                .insert(definition.name.clone(), model.to_string());
        }
        if let Some(texture) = definition.get_primary_texture() {
            catalog
                .texture_cache
                .insert(definition.name.clone(), texture.to_string());
        }
        catalog
            .object_definitions
            .insert(definition.name.clone(), definition);
    }

    /// Admit one already-resolved Object definition to this manager's own
    /// catalogue for focused host tests. Production content still enters only
    /// through archive initialization or a map CREATE override.
    #[cfg(test)]
    pub(crate) fn admit_test_object_definition(&mut self, definition: ObjectDefinition) {
        let catalog = self.catalog_mut();
        catalog.register_definition_indices(&definition.name);
        if let Some(model) = definition.model_name.as_deref() {
            catalog
                .model_cache
                .insert(definition.name.clone(), model.to_string());
        }
        if let Some(texture) = definition.get_primary_texture() {
            catalog
                .texture_cache
                .insert(definition.name.clone(), texture.to_string());
        }
        catalog
            .object_definitions
            .insert(definition.name.clone(), definition);
    }

    /// Check if an object is defined
    pub fn has_object(&self, object_name: &str) -> bool {
        self.resolve_object_definition(object_name, None).is_some()
    }

    /// Get total number of objects loaded
    pub fn object_count(&self) -> usize {
        self.catalog.object_definitions.len()
    }

    /// Check if manager is initialized
    pub fn is_initialized(&self) -> bool {
        self.initialized
    }

    /// Get all texture filenames that should be preloaded
    /// Returns a Vec of unique texture filenames defined in INI object definitions
    pub fn get_all_texture_filenames(&self) -> Vec<String> {
        let mut textures = std::collections::HashSet::new();

        // Collect all texture filenames from all object definitions
        for (_, def) in self.catalog.object_definitions.iter() {
            if let Some(texture) = def.get_primary_texture() {
                textures.insert(texture.to_string());
            }
        }

        // Convert to Vec and sort for consistent ordering
        let mut texture_vec: Vec<String> = textures.into_iter().collect();
        texture_vec.sort();
        texture_vec
    }
}

impl Default for WW3DAssetManager {
    fn default() -> Self {
        Self::new()
    }
}

impl WW3DAssetManager {
    /// This manager's own catalogue, copied out of the shared one first.
    fn catalog_mut(&mut self) -> &mut ObjectCatalog {
        Arc::make_mut(&mut self.catalog)
    }

    #[cfg(test)]
    fn register_definition_indices(&mut self, name: &str, _def: &ObjectDefinition) {
        self.catalog_mut().register_definition_indices(name);
    }

    fn get_texture_for_object_with_model(
        &self,
        object_name: &str,
        model_hint: Option<&str>,
    ) -> Option<String> {
        if let Some(texture) = self.catalog.texture_cache.get(object_name) {
            return Some(texture.clone());
        }

        if let Some(def) = self.resolve_object_definition(object_name, model_hint) {
            if let Some(texture) = def.get_primary_texture() {
                return Some(texture.to_string());
            }
        }

        None
    }

    #[inline]
    fn normalize_object_key(name: &str) -> String {
        name.trim().to_ascii_lowercase()
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod inheritance_tests;

#[cfg(all(test, feature = "game_client"))]
#[path = "ww3d_asset_manager/native_template_data_tests.rs"]
mod native_template_data_tests;

#[cfg(test)]
#[path = "ww3d_asset_manager/draw_survivor_projection_tests.rs"]
mod draw_survivor_projection_tests;
