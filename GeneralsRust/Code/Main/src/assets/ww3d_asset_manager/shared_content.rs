use super::WW3DAssetManager;
use crate::assets::ini_parser::{AuthoredDrawModel, ObjectDefinition};
use log::info;
use parking_lot::Mutex;
use std::collections::HashMap;
use std::sync::Arc;

/// The resolved retail Object INI catalogue: immutable once loaded, so one
/// copy serves every engine loading the same archive content (C++ builds it
/// once per process in `ThingFactory`/`WW3DAssetManager` and never mutates the
/// master templates during a game). Per-game overlays copy on write.
#[derive(Debug, Clone, Default)]
pub struct ObjectCatalog {
    pub(super) object_definitions: HashMap<String, ObjectDefinition>,
    /// Lowercase -> canonical name lookup for case-insensitive matches
    pub(super) normalized_name_lookup: HashMap<String, String>,
    /// Texture cache: object_name -> texture_filename
    pub(super) texture_cache: HashMap<String, String>,
    /// Model cache: object_name -> model_filename
    pub(super) model_cache: HashMap<String, String>,
}

impl ObjectCatalog {
    pub(super) fn register_definition_indices(&mut self, name: &str) {
        self.normalized_name_lookup
            .entry(name.trim().to_ascii_lowercase())
            .or_insert_with(|| name.to_string());
    }

    pub(super) fn resolve(&self, name: &str) -> Option<&ObjectDefinition> {
        self.object_definitions.get(name).or_else(|| {
            let normalized = WW3DAssetManager::normalize_object_key(name);
            let canonical = self.normalized_name_lookup.get(&normalized)?;
            self.object_definitions.get(canonical)
        })
    }

    pub(crate) fn model_name_for_object(&self, name: &str) -> Option<&str> {
        self.model_cache
            .get(name)
            .map(String::as_str)
            .or_else(|| self.resolve(name)?.model_name.as_deref())
    }

    pub(crate) fn select_draw_models_for_object_conditions(
        &self,
        name: &str,
        bits: u128,
    ) -> Option<Vec<AuthoredDrawModel>> {
        self.resolve(name)?.select_draw_models_for_conditions(bits)
    }
}

/// Read-only retail content shared by the engines one host runs (the
/// multi-instance grid hands every instance the same handle through its
/// application channels; a lone `generals` gets a private one). Content is
/// keyed by a fingerprint of the exact source files, so an engine whose
/// archives differ never adopts another engine's catalogue.
#[derive(Clone, Default)]
pub struct SharedRetailContent {
    object_catalog: Arc<Mutex<Option<(u64, Arc<ObjectCatalog>)>>>,
    /// Boot Object projections (rows are `Arc<ObjectDefinition>`; per-game
    /// map overrides replace rows in the engine's own copy).
    object_projections:
        Arc<Mutex<Option<(u64, crate::assets::ReceivingObjectDefinitions)>>>,
    /// Held while one engine builds the catalogue, so engines booting in
    /// parallel wait and adopt it instead of each parsing a private copy.
    catalog_build: Arc<Mutex<()>>,
    /// Immutable CPU payloads keyed by exact BIG file, entry and requested name.
    retail_textures: Arc<Mutex<HashMap<String, Arc<crate::assets::textures::RawTexture>>>>,
    /// Only live renderer caches own device resources. Browser uploads remain local.
    #[cfg(all(feature = "game_client", not(target_arch = "wasm32")))]
    pub(in crate::assets) texture_uploads: crate::assets::textures::SharedUploads,
    /// Uncompressed W3D TextureClasses built from a shared raw payload, keyed
    /// by lowercase name; valid only for that exact payload (pointer-equal).
    #[cfg(all(feature = "game_client", not(target_arch = "wasm32")))]
    retail_texture_classes: Arc<
        Mutex<
            HashMap<
                String,
                (
                    Arc<crate::assets::textures::RawTexture>,
                    Arc<ww3d_renderer_3d::texture_system::TextureClass>,
                ),
            >,
        >,
    >,
}

impl std::fmt::Debug for SharedRetailContent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SharedRetailContent").finish_non_exhaustive()
    }
}

/// Fingerprint of an ordered source stream (names and exact bytes).
pub(crate) fn retail_sources_fingerprint<'a>(
    sources: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    for (name, content) in sources {
        name.hash(&mut hasher);
        content.hash(&mut hasher);
    }
    hasher.finish()
}

impl SharedRetailContent {
    /// The boot Object projections for this exact source stream, built once
    /// per host while engines booting in parallel wait for it.
    pub(crate) fn object_projections_or_build(
        &self,
        fingerprint: u64,
        build: impl FnOnce() -> Result<crate::assets::ReceivingObjectDefinitions, String>,
    ) -> Result<crate::assets::ReceivingObjectDefinitions, String> {
        let mut slot = self.object_projections.lock();
        if let Some((key, projections)) = slot.as_ref()
            && *key == fingerprint
        {
            info!("✅ Receiving Object projections adopted from the host's shared content");
            return Ok(projections.clone());
        }
        let projections = build()?;
        if slot.is_none() {
            *slot = Some((fingerprint, projections.clone()));
        }
        Ok(projections)
    }

    /// This application's handle (installed by the host, else private).
    pub fn for_current_application() -> Option<Self> {
        game_engine::common::common_services::try_common_services()
            .map(|services| (*services.application.extension(Self::default)).clone())
    }

    /// The shared decoded payload for an archive texture entry.
    pub(crate) fn retail_texture_raw(
        &self,
        key: &str,
    ) -> Option<Arc<crate::assets::textures::RawTexture>> {
        self.retail_textures.lock().get(key).cloned()
    }

    /// Publish a decoded archive texture; an engine that raced another keeps
    /// the first published copy.
    pub(crate) fn publish_retail_texture_raw(
        &self,
        key: &str,
        raw: Arc<crate::assets::textures::RawTexture>,
    ) -> Arc<crate::assets::textures::RawTexture> {
        let mut textures = self.retail_textures.lock();
        Arc::clone(textures.entry(key.to_string()).or_insert(raw))
    }

    /// The TextureClass built from exactly `raw`, or build and publish one.
    #[cfg(all(feature = "game_client", not(target_arch = "wasm32")))]
    pub(crate) fn retail_texture_class_or_build<E>(
        &self,
        key: &str,
        raw: &Arc<crate::assets::textures::RawTexture>,
        build: impl FnOnce() -> std::result::Result<Arc<ww3d_renderer_3d::texture_system::TextureClass>, E>,
    ) -> std::result::Result<Arc<ww3d_renderer_3d::texture_system::TextureClass>, E> {
        {
            let classes = self.retail_texture_classes.lock();
            if let Some((owner, class)) = classes.get(key)
                && Arc::ptr_eq(owner, raw)
            {
                return Ok(Arc::clone(class));
            }
        }
        let class = build()?;
        let mut classes = self.retail_texture_classes.lock();
        match classes.get(key) {
            Some((owner, existing)) if Arc::ptr_eq(owner, raw) => Ok(Arc::clone(existing)),
            Some(_) => Ok(class),
            None => {
                classes.insert(key.to_string(), (Arc::clone(raw), Arc::clone(&class)));
                Ok(class)
            }
        }
    }

    #[cfg(all(feature = "game_client", target_arch = "wasm32"))]
    pub(crate) fn retail_texture_class_or_build<E>(
        &self,
        _key: &str,
        _raw: &Arc<crate::assets::textures::RawTexture>,
        build: impl FnOnce() -> std::result::Result<
            Arc<ww3d_renderer_3d::texture_system::TextureClass>,
            E,
        >,
    ) -> std::result::Result<Arc<ww3d_renderer_3d::texture_system::TextureClass>, E> {
        build()
    }

    pub(super) fn begin_catalog_build(&self) -> parking_lot::MutexGuard<'_, ()> {
        self.catalog_build.lock()
    }

    pub(super) fn catalog_for(&self, fingerprint: u64) -> Option<Arc<ObjectCatalog>> {
        let slot = self.object_catalog.lock();
        slot.as_ref()
            .filter(|(key, _)| *key == fingerprint)
            .map(|(_, catalog)| Arc::clone(catalog))
    }

    pub(super) fn publish_catalog(&self, fingerprint: u64, catalog: &Arc<ObjectCatalog>) {
        let mut slot = self.object_catalog.lock();
        if slot.is_none() {
            *slot = Some((fingerprint, Arc::clone(catalog)));
        }
    }
}
