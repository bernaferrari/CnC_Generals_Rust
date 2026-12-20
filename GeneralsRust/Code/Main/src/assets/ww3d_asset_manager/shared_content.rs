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
    /// Decoded archive textures (and their upload on the shared device),
    /// keyed by the exact BIG file + entry + requested name. Archive entries
    /// are immutable, so every engine reading the same entry adopts one copy
    /// (C++ WW3DAssetManager keeps one TextureClass per name per process).
    retail_textures: Arc<Mutex<HashMap<String, SharedRetailTexture>>>,
    /// Uncompressed W3D TextureClasses built from a shared raw payload, keyed
    /// by lowercase name; valid only for that exact payload (pointer-equal).
    #[cfg(not(target_arch = "wasm32"))]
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

/// One shared archive texture: CPU payload plus, once uploaded, the GPU
/// texture on the device that created it.
#[derive(Clone)]
pub(crate) struct SharedRetailTexture {
    pub(crate) raw: Arc<crate::assets::textures::RawTexture>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) gpu: Option<(wgpu::Device, crate::assets::textures::GPUTexture)>,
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
        if let Some((key, projections)) = slot.as_ref() {
            if *key == fingerprint {
                info!("✅ Receiving Object projections adopted from the host's shared content");
                return Ok(projections.clone());
            }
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
        let textures = self.retail_textures.lock();
        textures.get(key).map(|texture| Arc::clone(&texture.raw))
    }

    /// Publish a decoded archive texture; an engine that raced another keeps
    /// the first published copy.
    pub(crate) fn publish_retail_texture_raw(
        &self,
        key: &str,
        raw: Arc<crate::assets::textures::RawTexture>,
    ) -> Arc<crate::assets::textures::RawTexture> {
        let mut textures = self.retail_textures.lock();
        Arc::clone(
            &textures
                .entry(key.to_string())
                .or_insert(SharedRetailTexture {
                    raw,
                    #[cfg(not(target_arch = "wasm32"))]
                    gpu: None,
                })
                .raw,
        )
    }

    /// The upload of a shared archive texture on exactly `device`, if any.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn retail_texture_gpu(
        &self,
        key: &str,
        device: &wgpu::Device,
    ) -> Option<crate::assets::textures::GPUTexture> {
        let textures = self.retail_textures.lock();
        textures
            .get(key)
            .and_then(|texture| texture.gpu.as_ref())
            .filter(|(owner, _)| owner == device)
            .map(|(_, gpu)| gpu.clone())
    }

    /// Publish the upload of a shared archive texture (first upload wins).
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn publish_retail_texture_gpu(
        &self,
        key: &str,
        device: &wgpu::Device,
        gpu: &crate::assets::textures::GPUTexture,
    ) {
        let mut textures = self.retail_textures.lock();
        if let Some(texture) = textures.get_mut(key) {
            if texture.gpu.is_none() {
                texture.gpu = Some((device.clone(), gpu.clone()));
            }
        }
    }

    /// The TextureClass built from exactly `raw`, or build and publish one.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn retail_texture_class_or_build<E>(
        &self,
        key: &str,
        raw: &Arc<crate::assets::textures::RawTexture>,
        build: impl FnOnce() -> std::result::Result<Arc<ww3d_renderer_3d::texture_system::TextureClass>, E>,
    ) -> std::result::Result<Arc<ww3d_renderer_3d::texture_system::TextureClass>, E> {
        {
            let classes = self.retail_texture_classes.lock();
            if let Some((owner, class)) = classes.get(key) {
                if Arc::ptr_eq(owner, raw) {
                    return Ok(Arc::clone(class));
                }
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

    // WebGPU handles stay in the browser's existing asset and renderer caches.
    // The application channel still shares the decoded raw content on wasm.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn retail_texture_gpu(
        &self,
        _key: &str,
        _device: &wgpu::Device,
    ) -> Option<crate::assets::textures::GPUTexture> {
        None
    }

    #[cfg(target_arch = "wasm32")]
    pub(crate) fn publish_retail_texture_gpu(
        &self,
        _key: &str,
        _device: &wgpu::Device,
        _gpu: &crate::assets::textures::GPUTexture,
    ) {
    }

    #[cfg(target_arch = "wasm32")]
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
