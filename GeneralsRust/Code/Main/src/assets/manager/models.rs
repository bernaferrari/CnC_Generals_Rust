////////////////////////////////////////////////////////////////////////////////
//                                                                            //
//  (c) 2001-2003 Electronic Arts Inc.                                       //
//                                                                            //
////////////////////////////////////////////////////////////////////////////////

//! W3D model loading, caching, negative-cache tracking, and companion animations.

use super::prototypes::{W3dRenderObjectPrototype, W3dRenderObjectPrototypeRegistry};
use super::{AssetManager, ModelPrewarmStats};
use crate::assets::{
    archive::ArchiveFileSystem,
    models::{
        W3DLoader, W3DModel, W3dAnimation, W3dAnimationBinding, get_common_cnc_units,
        split_w3d_draw_animation_identity,
    },
};
use anyhow::{Result, anyhow};
use log::{info, warn};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

/// C++ HAnim assets are shared by their fully-qualified `Hierarchy.Animation`
/// identity, but a geometry HTree is only allowed to bind a motion authored
/// for that exact hierarchy. A model basename is deliberately not part of the
/// cache contract: two source models may share a hierarchy, while one basename
/// can appear under several draw modules.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) struct CompanionAnimationCacheKey {
    hierarchy_name: String,
    draw_identity: String,
}

impl CompanionAnimationCacheKey {
    fn for_geometry_model(model: &W3DModel, identity: &str) -> Option<Self> {
        let hierarchy_name = model.hierarchy.as_ref()?.name.trim();
        let (requested_hierarchy, _) = split_w3d_draw_animation_identity(identity)?;
        if hierarchy_name.is_empty() || !hierarchy_name.eq_ignore_ascii_case(requested_hierarchy) {
            return None;
        }
        Some(Self {
            hierarchy_name: hierarchy_name.to_ascii_lowercase(),
            draw_identity: identity.trim().to_ascii_lowercase(),
        })
    }
}

fn prewarm_animation_for_geometry(
    geometry_model: &W3DModel,
    model_name: &str,
    identity: &str,
    model_loader: &W3DLoader,
    archive_system: &mut ArchiveFileSystem,
    cache: &mut HashMap<CompanionAnimationCacheKey, Option<Arc<W3dAnimation>>>,
) -> bool {
    if geometry_model.local_animation_binding_for_draw_identity(identity).is_some() {
        return true;
    }
    let Some(cache_key) = CompanionAnimationCacheKey::for_geometry_model(geometry_model, identity)
    else {
        return false;
    };
    if let Some(cached) = cache.get(&cache_key) {
        return cached.is_some();
    }
    let animation = match model_loader.load_companion_animation_sync(archive_system, identity) {
        Ok(animation) => {
            let animation = Arc::new(animation);
            let binding = W3dAnimationBinding::companion(identity.trim(), Arc::clone(&animation));
            if geometry_model.animation_binding_is_compatible(&binding) {
                Some(animation)
            } else {
                warn!(
                    "W3D Draw companion '{}' is incompatible with geometry hierarchy for '{}'",
                    identity, model_name
                );
                None
            }
        }
        Err(error) => {
            warn!("W3D Draw companion prewarm failed for '{}': {}", identity, error);
            None
        }
    };
    let resolved = animation.is_some();
    cache.insert(cache_key, animation);
    resolved
}

impl AssetManager {
    fn canonical_model_name(model_name: &str) -> String {
        model_name
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(model_name)
            .trim()
            .trim_end_matches(".w3d")
            .trim_end_matches(".W3D")
            .to_string()
    }

    fn resolve_available_model_name(&self, model_name: &str) -> String {
        // C++ parity: request the model name as-authored instead of fuzzy suffix/alias remaps.
        Self::canonical_model_name(model_name)
    }

    /// Load C&C model (with caching)
    pub async fn load_cnc_model(&mut self, unit_name: &str) -> Result<&W3DModel> {
        self.load_cnc_model_sync(unit_name)
    }

    pub(super) fn load_cnc_model_sync(&mut self, unit_name: &str) -> Result<&W3DModel> {
        if let Some(model) = self.w3d_render_object_prototypes.builtin_null_model(unit_name) {
            return Ok(model);
        }
        let unit_key = unit_name.to_lowercase();

        // Return cached model if available
        if self.model_cache.contains_key(&unit_key) {
            return Ok(self
                .model_cache
                .get(&unit_key)
                .expect("model_cache key existed but value disappeared"));
        }

        info!("Loading C&C model: {}", unit_name);

        // Load model using W3D loader
        let model = self
            .model_loader
            .load_model_sync(&mut self.archive_system, unit_name)
            .map_err(|e| anyhow!("Failed to load model {}: {}", unit_name, e))?;

        self.model_cache.insert(unit_key.clone(), model);
        self.model_cache
            .get(&unit_key)
            .ok_or_else(|| anyhow!("Model cache insert failed for '{}'", unit_name))
    }

    /// Warm exact W3D models named by selected Draw states, without routing a
    /// source model key through the Object-template lookup.  This is the safe
    /// map/startup boundary counterpart to the cache-only combat lookup: it
    /// may open archives here, but never from a fixed simulation tick.
    pub fn prewarm_exact_w3d_models_blocking<I, S>(&mut self, model_keys: I) -> ModelPrewarmStats
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut stats = ModelPrewarmStats::default();
        let mut requested = Vec::new();
        let mut seen = HashSet::new();

        for model_key in model_keys {
            let model_key = model_key.as_ref().trim();
            if model_key.is_empty() {
                continue;
            }
            let normalized = model_key.to_ascii_lowercase();
            if !seen.insert(normalized.clone()) {
                continue;
            }
            stats.requested += 1;
            if self.model_cache.contains_key(&normalized) {
                stats.cache_hits += 1;
            } else {
                requested.push(model_key.to_string());
            }
        }

        for model_key in requested {
            match self.load_w3d_model(&model_key) {
                Ok(_) => stats.resolved += 1,
                Err(error) => {
                    let resolved_name = self.resolve_available_model_name(&model_key);
                    self.remember_missing_w3d_request(model_key.to_ascii_lowercase(), &resolved_name);
                    warn!(
                        "Failed to prewarm exact W3D model '{}' for cached barrel topology: {}",
                        model_key, error
                    );
                    stats.missing += 1;
                }
            }
        }

        stats
    }

    /// List available models
    pub fn list_available_models(&self) -> Vec<String> {
        if !self.initialized {
            return Vec::new();
        }
        self.model_loader
            .list_available_models(&self.archive_system)
    }

    /// Get common C&C unit names
    pub fn get_common_cnc_units(&self) -> Vec<&'static str> {
        get_common_cnc_units()
    }

    /// Prewarm a set of object/template names into the internal model cache.
    ///
    /// Each name is resolved through the object-definition map when possible,
    /// then loaded through the normal W3D path and aliased back to the original
    /// request name so later lookups stay cheap.
    pub fn prewarm_object_models_blocking<I, S>(&mut self, object_names: I) -> ModelPrewarmStats
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut stats = ModelPrewarmStats::default();
        let mut seen = HashSet::new();
        let mut requests: Vec<(String, String)> = Vec::new();

        for object_name in object_names {
            let object_name = object_name.as_ref().trim();
            if object_name.is_empty() {
                continue;
            }

            let object_key = object_name.to_ascii_lowercase();
            if !seen.insert(object_key.clone()) {
                continue;
            }

            let resolved_name = self
                .get_model_for_object(object_name)
                .unwrap_or_else(|| object_name.to_string());
            let resolved_key = resolved_name.to_ascii_lowercase();

            stats.requested += 1;
            if self.model_cache.contains_key(&object_key)
                || self.model_cache.contains_key(&resolved_key)
            {
                stats.cache_hits += 1;
                if object_key != resolved_key {
                    if let Some(model) = self.model_cache.get(&resolved_key).cloned() {
                        self.model_cache.insert(object_key, model);
                    }
                }
                continue;
            }

            requests.push((object_name.to_string(), resolved_name));
        }

        for (object_name, resolved_name) in requests {
            match self.load_w3d_model(&resolved_name) {
                Ok(model) => {
                    let object_key = object_name.to_ascii_lowercase();
                    let resolved_key = resolved_name.to_ascii_lowercase();
                    if object_key != resolved_key {
                        self.model_cache.insert(object_key, model.clone());
                    }
                    stats.resolved += 1;
                }
                Err(err) => {
                    let attempted_name = self.resolve_available_model_name(&resolved_name);
                    self.remember_missing_w3d_request(
                        resolved_name.to_ascii_lowercase(),
                        &attempted_name,
                    );
                    self.remember_missing_w3d_request(
                        object_name.to_ascii_lowercase(),
                        &attempted_name,
                    );
                    warn!(
                        "Failed to prewarm W3D model '{}' (resolved '{}'): {}",
                        object_name, resolved_name, err
                    );
                    stats.missing += 1;
                }
            }
        }

        stats
    }

    /// Prewarm the common C&C unit set used by shell/menu/world startup paths.
    pub fn prewarm_common_cnc_models_blocking(&mut self) -> ModelPrewarmStats {
        let units = self.get_common_cnc_units();
        self.prewarm_object_models_blocking(units)
    }

    /// Load a specific C&C unit model by name
    pub async fn load_unit_model(&mut self, unit_name: &str) -> Result<&W3DModel> {
        self.load_cnc_model(unit_name).await
    }

    /// Get a cached model by name (synchronous)
    pub fn get_cached_model(&self, unit_name: &str) -> Option<W3DModel> {
        self.get_cached_model_ref(unit_name).cloned()
    }

    pub(crate) fn w3d_model_known_missing(&self, model_name: &str) -> bool {
        self.missing_model_keys
            .contains_key(&model_name.to_ascii_lowercase())
    }

    pub(crate) fn remember_missing_w3d_model(&mut self, model_name: &str) {
        self.remember_missing_w3d_request(model_name.to_ascii_lowercase(), model_name);
    }

    fn remember_missing_w3d_request(&mut self, key: String, attempted_name: &str) {
        let name = self
            .missing_model_keys
            .get(&attempted_name.to_ascii_lowercase())
            .cloned()
            .unwrap_or_else(|| Arc::from(attempted_name));
        self.missing_model_keys.entry(key).or_insert(name);
    }

    /// Current negative-cache contents at startup, without resolving more assets.
    /// Whole-file W3D and raw texture requests enter these caches on load failure.
    pub(crate) fn startup_asset_miss_summary(&self) -> String {
        const DISPLAY_LIMIT: usize = 8;

        fn summary<'a>(names: impl Iterator<Item = &'a str>) -> (usize, Vec<&'a str>) {
            let mut sorted = BTreeMap::new();
            for name in names {
                sorted.entry(name.to_ascii_lowercase()).or_insert(name);
            }
            (
                sorted.len(),
                sorted.into_values().take(DISPLAY_LIMIT).collect(),
            )
        }

        let (model_count, models) = summary(self.missing_model_keys.values().map(AsRef::as_ref));
        let (texture_count, textures) = summary(self.texture_manager.known_missing_texture_names());
        format!(
            "W3D requests: {model_count} {models:?}, texture requests: {texture_count} {textures:?} \
            (up to {DISPLAY_LIMIT} per kind; only requests that reached these loaders)"
        )
    }

    pub fn get_cached_model_ref(&self, unit_name: &str) -> Option<&W3DModel> {
        Self::exact_cached_w3d_model(
            &self.w3d_render_object_prototypes,
            &self.model_cache,
            unit_name,
        )
    }

    fn exact_cached_w3d_model<'a>(
        prototypes: &'a W3dRenderObjectPrototypeRegistry,
        models: &'a HashMap<String, W3DModel>,
        name: &str,
    ) -> Option<&'a W3DModel> {
        prototypes
            .builtin_null_model(name)
            .or_else(|| models.get(&name.to_lowercase()))
    }

    pub fn model_animation_names(&self, model_name: &str) -> Vec<String> {
        let model_key = model_name.to_lowercase();
        self.model_cache
            .get(&model_key)
            .map(|m| {
                m.animation_names()
                    .into_iter()
                    .map(|s| s.to_string())
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn model_find_animation_index(&self, model_name: &str, anim_name: &str) -> Option<usize> {
        let model_key = model_name.to_lowercase();
        self.model_cache
            .get(&model_key)
            .and_then(|m| m.find_animation_index(anim_name))
    }

    pub fn model_sample_animation(
        &self,
        model_name: &str,
        anim_index: usize,
        frame: f32,
    ) -> Option<Vec<[f32; 16]>> {
        let model_key = model_name.to_lowercase();
        self.model_cache
            .get(&model_key)
            .and_then(|m| m.sample_animation(anim_index, frame))
    }

    /// Return an already-prewarmed exact Draw animation binding for this
    /// geometry model. This is intentionally cache-only: it is called during
    /// frozen-frame collection and must never open an archive, wait on Tokio,
    /// or try a model-name alias.
    pub fn cached_w3d_draw_animation_binding(
        &self,
        geometry_model: &W3DModel,
        identity: &str,
    ) -> Option<W3dAnimationBinding> {
        if let Some(local) = geometry_model.local_animation_binding_for_draw_identity(identity) {
            return Some(local);
        }

        let key = CompanionAnimationCacheKey::for_geometry_model(geometry_model, identity)?;
        let animation = self.companion_animation_cache.get(&key)?.as_ref()?.clone();
        let binding = W3dAnimationBinding::companion(identity.trim(), animation);
        geometry_model
            .animation_binding_is_compatible(&binding)
            .then_some(binding)
    }

    /// Prewarm exactly one frozen `Hierarchy.Animation` request before render
    /// collection. The geometry model is loaded through its existing exact
    /// model path; a companion clip is loaded only through C++'s deterministic
    /// `Animation.w3d` rule and memoized (including misses) by full identity
    /// plus the compatible hierarchy, never by a model basename.
    pub fn prewarm_w3d_draw_animation_binding(&mut self, model_name: &str, identity: &str) -> bool {
        let loaded_model;
        let geometry_model = if let Some(model) = Self::exact_cached_w3d_model(
            &self.w3d_render_object_prototypes,
            &self.model_cache,
            model_name,
        ) {
            model
        } else {
            // The loader also installs new aliases. Only an exact cache hit
            // bypasses it, so the first request still owns that admission.
            loaded_model = match self.load_w3d_model(model_name) {
                Ok(model) => model,
                Err(error) => {
                    warn!(
                        "W3D Draw animation prewarm skipped: geometry '{}' for '{}' failed: {}",
                        model_name, identity, error
                    );
                    return false;
                }
            };
            &loaded_model
        };

        prewarm_animation_for_geometry(
            geometry_model,
            model_name,
            identity,
            &self.model_loader,
            &mut self.archive_system,
            &mut self.companion_animation_cache,
        )
    }

    /// Returns whether the receiving archive was consulted. The deferred
    /// renderer uses this to share its load budget with companion clips.
    pub(crate) fn try_load_w3d_companion_for_cached_geometry(
        &mut self,
        model_name: &str,
        identity: &str,
    ) -> bool {
        let Some(model) = Self::exact_cached_w3d_model(
            &self.w3d_render_object_prototypes,
            &self.model_cache,
            model_name,
        ) else {
            return false;
        };
        let Some(key) = CompanionAnimationCacheKey::for_geometry_model(model, identity) else {
            return false;
        };
        if self.companion_animation_cache.contains_key(&key)
            || model.local_animation_binding_for_draw_identity(identity).is_some()
        {
            return false;
        }
        prewarm_animation_for_geometry(
            model,
            model_name,
            identity,
            &self.model_loader,
            &mut self.archive_system,
            &mut self.companion_animation_cache,
        );
        true
    }

    /// Bind an animation against the exact prototype's source, independently
    /// of the presentation model cache and its possible filename aliases.
    pub(crate) fn prewarm_w3d_prototype_animation_binding(
        &mut self,
        prototype: &W3dRenderObjectPrototype,
        identity: &str,
    ) -> bool {
        let Some(model) = self.w3d_render_object_prototypes.source_model(prototype) else {
            return false;
        };
        prewarm_animation_for_geometry(
            model,
            prototype.full_name(),
            identity,
            &self.model_loader,
            &mut self.archive_system,
            &mut self.companion_animation_cache,
        )
    }

    #[cfg(test)]
    pub(super) fn load_companion_animation_blocking(&mut self, identity: &str) -> Result<W3dAnimation> {
        self.model_loader
            .load_companion_animation_sync(&mut self.archive_system, identity)
    }

    /// Load a model asynchronously by cloning from cache or loading fresh
    pub async fn load_w3d_model_async(&mut self, model_name: &str) -> Result<W3DModel> {
        if let Some(model) = self.w3d_render_object_prototypes.builtin_null_model(model_name) {
            return Ok(model.clone());
        }
        let resolved_name = self.resolve_available_model_name(model_name);
        let model_key = model_name.to_lowercase();
        let resolved_key = resolved_name.to_lowercase();

        // Check cache first
        if let Some(model) = self.model_cache.get(&model_key) {
            return Ok(model.clone());
        }
        if resolved_key != model_key {
            if let Some(model) = self.model_cache.get(&resolved_key).cloned() {
                self.model_cache.insert(model_key.clone(), model.clone());
                return Ok(model);
            }
        }

        if self.missing_model_keys.contains_key(&model_key)
            || self.missing_model_keys.contains_key(&resolved_key)
        {
            return Err(anyhow!(
                "W3D load skipped for known-missing model '{}'",
                resolved_name
            ));
        }

        info!("Loading W3D model: {}", resolved_name);

        // Use the actual W3D loader to parse the model.
        let model = match self.model_loader
            .load_model(&mut self.archive_system, &resolved_name)
            .await
        {
            Ok(model) => model,
            Err(e) => {
                self.remember_missing_w3d_request(resolved_key, &resolved_name);
                self.remember_missing_w3d_request(model_key, &resolved_name);
                self.mesh_resolve.missing_assets.note_missing_w3d(model_name);
                warn!("W3D loader failed for '{}': {}", model_name, e);
                return Err(anyhow!("W3D load failed for '{}': {e}", model_name));
            }
        };

        info!(
            "✅ Successfully loaded W3D model '{}' with {} meshes, {} total vertices",
            resolved_name,
            model.meshes.len(),
            model.meshes.iter().map(|m| m.vertices.len()).sum::<usize>()
        );

        // Cache the model
        self.model_cache.insert(resolved_key, model.clone());
        if resolved_name != model_name {
            self.model_cache.insert(model_key, model.clone());
        }
        self.missing_model_keys.remove(&model_name.to_lowercase());
        self.missing_model_keys
            .remove(&resolved_name.to_lowercase());
        Ok(model)
    }

    pub fn load_w3d_model_blocking(&mut self, model_name: &str) -> Result<W3DModel> {
        self.load_w3d_model(model_name)
    }

    /// Load a model synchronously by cloning from cache or loading through the W3D parser path.
    pub fn load_w3d_model(&mut self, model_name: &str) -> Result<W3DModel> {
        if let Some(model) = self.w3d_render_object_prototypes.builtin_null_model(model_name) {
            return Ok(model.clone());
        }
        let resolved_name = self.resolve_available_model_name(model_name);
        let model_key = model_name.to_lowercase();
        let resolved_key = resolved_name.to_lowercase();

        // Check cache first
        if let Some(model) = self.model_cache.get(&model_key) {
            return Ok(model.clone());
        }
        if resolved_key != model_key {
            if let Some(model) = self.model_cache.get(&resolved_key).cloned() {
                self.model_cache.insert(model_key.clone(), model.clone());
                return Ok(model);
            }
        }

        if self.missing_model_keys.contains_key(&model_key)
            || self.missing_model_keys.contains_key(&resolved_key)
        {
            return Err(anyhow!(
                "Synchronous W3D load skipped for known-missing model '{}'",
                resolved_name
            ));
        }

        let model = self
            .model_loader
            .load_model_sync(&mut self.archive_system, &resolved_name);

        let model = match model {
            Ok(model) => model,
            Err(err) => {
                self.remember_missing_w3d_request(resolved_key, &resolved_name);
                self.remember_missing_w3d_request(model_key, &resolved_name);
                self.mesh_resolve.missing_assets.note_missing_w3d(&resolved_name);
                warn!(
                    "Synchronous W3D load failed for '{}': {}",
                    resolved_name, err
                );
                return Err(anyhow!(
                    "Synchronous W3D load failed for '{}': {}",
                    resolved_name,
                    err
                ));
            }
        };

        // Cache the model
        self.model_cache.insert(resolved_key, model.clone());
        if resolved_name != model_name {
            self.model_cache.insert(model_key, model.clone());
        }
        self.missing_model_keys.remove(&model_name.to_lowercase());
        self.missing_model_keys
            .remove(&resolved_name.to_lowercase());
        Ok(model)
    }
}
