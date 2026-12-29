////////////////////////////////////////////////////////////////////////////////
//                                                                            //
//  (c) 2001-2003 Electronic Arts Inc.                                       //
//                                                                            //
////////////////////////////////////////////////////////////////////////////////

//! Strict, source-backed subset of C++ `WW3DAssetManager`'s prototype table.

use super::AssetManager;
use crate::assets::{
    archive::ArchiveFileSystem,
    models::{W3DLoader, W3DMesh, W3DModel},
};
use anyhow::{Result, anyhow};
use log::debug;
use std::collections::HashMap;
use std::io::Read;

/// One source-renderable C++ `PrototypeClass` kind retained by `W3DModel`.
///
/// The indices are immutable source indices into the model returned by
/// [`AssetManager::cached_w3d_render_object_source_model`]. They are source
/// definitions, not renderer submission commands: HMODEL owns an independent
/// HTree and expands only through the aggregate renderer's rigid-node path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum W3dRenderObjectPrototypeKind {
    /// C++ `MeshLoaderClass` / `PrimitivePrototypeClass` source mesh.
    Mesh { mesh_index: usize },
    /// C++ `HLodLoaderClass` source HLOD definition.
    Hlod { hlod_index: usize },
    /// C++ `HModelLoaderClass` hierarchical model definition.
    Hmodel { hmodel_index: usize },
    /// C++ `ParticleEmitterLoaderClass`.
    Emitter { emitter_index: usize },
    /// C++ `DazzleLoaderClass`.
    Dazzle { dazzle_index: usize },
    /// C++ `BoxLoaderClass` / `CLASSID_OBBOX` or `CLASSID_AABOX`.
    Box { box_index: usize },
    /// C++ `RingLoaderClass`.
    Ring { ring_index: usize },
    /// C++ `SphereLoaderClass`.
    Sphere { sphere_index: usize },
    /// C++ `NullLoaderClass`.
    Null { null_index: usize },
    /// C++ `CollectionLoaderClass`.
    Collection { collection_index: usize },
    /// C++ `AggregateLoaderClass`.
    Aggregate { aggregate_index: usize },
    /// C++ `DistLODLoaderClass`.
    DistLod { dist_lod_index: usize },
}

/// Immutable source metadata for one exact C++ `PrototypeClass` name.
///
/// `WW3DAssetManager::Find_Prototype` compares the complete name
/// case-insensitively. This token preserves that full source spelling and
/// points only at the strict source model that registered it; it cannot select
/// a presentation alias, an aggregate parent, or a placeholder mesh.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct W3dRenderObjectPrototype {
    full_name: String,
    source_file_stem: String,
    source_model_key: String,
    kind: W3dRenderObjectPrototypeKind,
}

impl W3dRenderObjectPrototype {
    /// Original source spelling of the complete prototype identity.
    pub fn full_name(&self) -> &str {
        &self.full_name
    }

    /// Exact W3D file stem, or empty for the built-in NULL prototype.
    pub fn source_file_stem(&self) -> &str {
        &self.source_file_stem
    }

    /// Renderable source representation retained by Main.
    pub fn kind(&self) -> W3dRenderObjectPrototypeKind {
        self.kind
    }
}

/// Strict, source-backed subset of C++ `WW3DAssetManager`'s prototype table.
///
/// The normal `AssetManager::model_cache` intentionally does not feed this
/// table: it can contain presentation-model aliases. Each entry here is loaded
/// through the exact C++ first-dot filename rule and is immutable after its
/// source file has registered, matching C++'s first-name-wins collision rule.
pub(super) struct W3dRenderObjectPrototypeRegistry {
    builtin_null: (W3dRenderObjectPrototype, std::sync::Arc<W3DModel>),
    prototypes: HashMap<String, W3dRenderObjectPrototype>,
    source_models: HashMap<String, W3DModel>,
}

impl Default for W3dRenderObjectPrototypeRegistry {
    fn default() -> Self {
        // Find_Prototype in assetmgr.cpp always resolves NULL, including before
        // loading any archive. Null3DObjClass has bounds but submits no mesh.
        let name = "NULL".to_owned();
        let mut model = W3DModel::new(name.clone());
        model.bounding_box_min = glam::Vec3::splat(-0.1);
        model.bounding_box_max = glam::Vec3::splat(0.1);
        model.nulls.push(crate::assets::models::W3dNullProto { name: name.clone() });
        let prototype = W3dRenderObjectPrototype {
            full_name: name,
            source_file_stem: String::new(),
            source_model_key: String::new(),
            kind: W3dRenderObjectPrototypeKind::Null { null_index: 0 },
        };
        Self {
            builtin_null: (prototype, model.into()),
            prototypes: HashMap::new(),
            source_models: HashMap::new(),
        }
    }
}

impl W3dRenderObjectPrototypeRegistry {
    pub(super) fn lookup(&self, full_name: &str) -> Option<W3dRenderObjectPrototype> {
        if full_name.eq_ignore_ascii_case(&self.builtin_null.0.full_name) {
            return Some(self.builtin_null.0.clone());
        }
        let key = w3d_render_object_identity_key(full_name)?;
        self.prototypes.get(&key).cloned()
    }

    pub(super) fn source_model(&self, prototype: &W3dRenderObjectPrototype) -> Option<&W3DModel> {
        if prototype == &self.builtin_null.0 {
            return Some(&self.builtin_null.1);
        }
        let key = w3d_render_object_identity_key(&prototype.full_name)?;
        let registered = self.prototypes.get(&key)?;
        (registered == prototype)
            .then(|| self.source_models.get(&prototype.source_model_key))
            .flatten()
    }

    pub(super) fn builtin_null_model(&self, name: &str) -> Option<&std::sync::Arc<W3DModel>> {
        name.eq_ignore_ascii_case(&self.builtin_null.0.full_name)
            .then_some(&self.builtin_null.1)
    }

    fn source_stem_is_loaded(&self, source_stem: &str) -> bool {
        w3d_render_object_identity_key(source_stem)
            .is_some_and(|source_key| self.source_models.contains_key(&source_key))
    }

    pub(super) fn register_source_model(&mut self, source_stem: &str, model: W3DModel) {
        let Some(source_model_key) = w3d_render_object_identity_key(source_stem) else {
            return;
        };

        // C++ holds the first loaded source and refuses later duplicate
        // prototype names. Do not mutate either source records or their model
        // topology on a repeated request.
        if self.source_models.contains_key(&source_model_key) {
            return;
        }

        for (mesh_index, mesh) in model.meshes.iter().enumerate() {
            let Some(full_name) = w3d_mesh_prototype_name(mesh) else {
                continue;
            };
            self.register_prototype(
                full_name,
                source_stem,
                &source_model_key,
                W3dRenderObjectPrototypeKind::Mesh { mesh_index },
            );
        }

        for (hlod_index, hlod) in model.hlods.iter().enumerate() {
            if hlod.name.is_empty() {
                continue;
            }
            self.register_prototype(
                hlod.name.clone(),
                source_stem,
                &source_model_key,
                W3dRenderObjectPrototypeKind::Hlod { hlod_index },
            );
        }

        for (hmodel_index, hmodel) in model.hmodels.iter().enumerate() {
            if hmodel.name.is_empty() {
                continue;
            }
            self.register_prototype(
                hmodel.name.clone(),
                source_stem,
                &source_model_key,
                W3dRenderObjectPrototypeKind::Hmodel { hmodel_index },
            );
        }

        for (full_name, extra) in crate::assets::models::extra_prototypes(&model) {
            let kind = match extra {
                crate::assets::models::W3dExtraPrototypeKind::Emitter { emitter_index } => {
                    W3dRenderObjectPrototypeKind::Emitter { emitter_index }
                }
                crate::assets::models::W3dExtraPrototypeKind::Dazzle { dazzle_index } => {
                    W3dRenderObjectPrototypeKind::Dazzle { dazzle_index }
                }
                crate::assets::models::W3dExtraPrototypeKind::Box { box_index } => {
                    W3dRenderObjectPrototypeKind::Box { box_index }
                }
                crate::assets::models::W3dExtraPrototypeKind::Ring { ring_index } => {
                    W3dRenderObjectPrototypeKind::Ring { ring_index }
                }
                crate::assets::models::W3dExtraPrototypeKind::Sphere { sphere_index } => {
                    W3dRenderObjectPrototypeKind::Sphere { sphere_index }
                }
                crate::assets::models::W3dExtraPrototypeKind::Null { null_index } => {
                    W3dRenderObjectPrototypeKind::Null { null_index }
                }
                crate::assets::models::W3dExtraPrototypeKind::Collection { collection_index } => {
                    W3dRenderObjectPrototypeKind::Collection { collection_index }
                }
                crate::assets::models::W3dExtraPrototypeKind::Aggregate { aggregate_index } => {
                    W3dRenderObjectPrototypeKind::Aggregate { aggregate_index }
                }
                crate::assets::models::W3dExtraPrototypeKind::DistLod { dist_lod_index } => {
                    W3dRenderObjectPrototypeKind::DistLod { dist_lod_index }
                }
            };
            self.register_prototype(full_name, source_stem, &source_model_key, kind);
        }

        self.source_models.insert(source_model_key, model);
    }

    fn register_prototype(
        &mut self,
        full_name: String,
        source_file_stem: &str,
        source_model_key: &str,
        kind: W3dRenderObjectPrototypeKind,
    ) {
        if full_name.eq_ignore_ascii_case(&self.builtin_null.0.full_name) {
            return;
        }
        let Some(key) = w3d_render_object_identity_key(&full_name) else {
            return;
        };

        // `Load_Prototype` calls `Render_Obj_Exists` before `Add_Prototype`.
        // Preserve the first exact source record rather than silently replacing
        // it with a later W3D file's conflicting definition.
        self.prototypes
            .entry(key)
            .or_insert(W3dRenderObjectPrototype {
                full_name,
                source_file_stem: source_file_stem.to_string(),
                source_model_key: source_model_key.to_string(),
                kind,
            });
    }
}

/// C++ `stricmp` key for a full source prototype identity.
///
/// W3D names are ASCII records. Deliberately do not trim or strip a suffix:
/// whitespace and every character after a dot participate in `Find_Prototype`.
fn w3d_render_object_identity_key(full_name: &str) -> Option<String> {
    (!full_name.is_empty() && !full_name.as_bytes().contains(&0))
        .then(|| full_name.to_ascii_lowercase())
}

/// C++ `Create_Render_Obj`'s load-on-demand filename rule.
///
/// `strchr(name, '.')` selects the first dot, not the last one. Source render
/// object names are not filesystem paths, so reject path separators before an
/// archive request rather than broadening a missing prototype into arbitrary
/// file access.
pub(super) fn w3d_render_object_source_stem(full_name: &str) -> Option<&str> {
    w3d_render_object_identity_key(full_name)?;
    let source_stem = full_name
        .split_once('.')
        .map_or(full_name, |(stem, _)| stem);
    (!source_stem.is_empty()
        && !source_stem.contains('/')
        && !source_stem.contains('\\')
        && !source_stem.as_bytes().contains(&0))
    .then_some(source_stem)
}

/// `MeshClass::Load_W3D` builds a prototype name from the exact source
/// `ContainerName`, a dot only when that container is nonempty, and `MeshName`.
fn w3d_mesh_prototype_name(mesh: &W3DMesh) -> Option<String> {
    if mesh.name.is_empty() || mesh.name.as_bytes().contains(&0) {
        return None;
    }

    if mesh.container_name.is_empty() {
        Some(mesh.name.clone())
    } else if mesh.container_name.as_bytes().contains(&0) {
        None
    } else {
        Some(format!("{}.{}", mesh.container_name, mesh.name))
    }
}

/// Archive storage spellings for one exact C++ source filename.
///
/// The stem is never remapped to a presentation alias or a retail filename
/// table. Case-only variants preserve C++'s case-insensitive file lookup on
/// case-sensitive extracted trees; `art/w3d` spellings are storage locations,
/// not alternative asset identities.
fn exact_w3d_render_object_archive_paths(source_stem: &str) -> Vec<String> {
    let mut stems = Vec::new();
    for stem in [
        source_stem.to_string(),
        source_stem.to_ascii_lowercase(),
        source_stem.to_ascii_uppercase(),
    ] {
        if !stems.iter().any(|existing: &String| existing == &stem) {
            stems.push(stem);
        }
    }

    let mut paths = Vec::new();
    let mut push_unique = |path: String| {
        if !paths.iter().any(|existing| existing == &path) {
            paths.push(path);
        }
    };
    for stem in stems {
        // Preserve the two C++ Create_Render_Obj lookup locations before
        // Main's archive/extract storage-path spellings.
        push_unique(format!("{stem}.w3d"));
        push_unique(format!("../{stem}.w3d"));
        push_unique(format!("art/w3d/{stem}.w3d"));
        push_unique(format!("Art/W3D/{stem}.w3d"));
        push_unique(format!("Art/W3D/{stem}.W3D"));
        push_unique(format!("art/w3d/{stem}.W3D"));
    }
    paths
}

/// Load one W3D source without the presentation aliases accepted by the
/// ordinary whole-file model loader.
fn load_exact_w3d_render_object_source(
    model_loader: &W3DLoader,
    archive_system: &mut ArchiveFileSystem,
    source_stem: &str,
) -> Result<W3DModel> {
    let paths = exact_w3d_render_object_archive_paths(source_stem);
    let entry = model_loader.packages.entry("prototype", source_stem, || {
        crate::assets::models::packages::origin(archive_system, &paths)
    });
    model_loader.packages.load(entry, || {
        let mut last_open_error = None;
        for archive_path in paths {
            let mut reader = match archive_system.open_reader(&archive_path) {
                Ok(reader) => reader,
                Err(error) => {
                    last_open_error = Some(error.to_string());
                    continue;
                }
            };

            // Once C++ finds a source file it loads that file, rather than using a
            // later alias/path as a fallback for malformed prototype contents.
            let mut bytes = Vec::new();
            reader.read_to_end(&mut bytes).map_err(|error| {
                anyhow!("failed reading strict W3D source '{archive_path}': {error}")
            })?;
            let mut model = model_loader
                .load_model_from_bytes(&bytes, source_stem)
                .map_err(|error| {
                    anyhow!("failed parsing strict W3D source '{archive_path}': {error}")
                })?;
            // Exact prototypes also resolve their HLOD's named HTree on demand.
            // A separate skeleton file does not change the prototype identity.
            model_loader.attach_missing_named_hlod_hierarchies(archive_system, &mut model);
            return Ok(model);
        }

        Err(anyhow!(
            "strict W3D source '{}.w3d' was not found: {}",
            source_stem,
            last_open_error.unwrap_or_else(|| "no archive candidates".to_string())
        ))
    })
}

/// Resolve a full prototype identity, loading only its first-dot source stem
/// and then re-looking up the same full identity exactly as C++ does.
pub(super) fn resolve_w3d_render_object_prototype_with_loader<F>(
    registry: &mut W3dRenderObjectPrototypeRegistry,
    full_name: &str,
    mut load_source: F,
) -> Option<W3dRenderObjectPrototype>
where
    F: FnMut(&str) -> Option<W3DModel>,
{
    if let Some(prototype) = registry.lookup(full_name) {
        return Some(prototype);
    }

    let source_stem = w3d_render_object_source_stem(full_name)?;
    if !registry.source_stem_is_loaded(source_stem) {
        let source_model = load_source(source_stem)?;
        registry.register_source_model(source_stem, source_model);
    }

    // A loaded file is not itself a render object. The request succeeds only
    // if it registered this original full name.
    registry.lookup(full_name)
}

impl AssetManager {
    /// Return a resident exact C++ render-object prototype by full source name.
    ///
    /// This is cache-only and compares the complete identity
    /// case-insensitively. It never treats a W3D filename, a mesh suffix, or a
    /// presentation alias as an equivalent prototype name.
    pub fn cached_w3d_render_object_prototype(
        &self,
        full_name: &str,
    ) -> Option<W3dRenderObjectPrototype> {
        self.w3d_render_object_prototypes.lookup(full_name)
    }

    #[cfg(test)]
    pub(crate) fn admit_test_w3d_source(&mut self, stem: &str, model: W3DModel) {
        self.w3d_render_object_prototypes.register_source_model(stem, model);
    }

    /// Resolve one exact C++ render-object prototype, loading the source W3D
    /// named by the portion before its first dot on a cache miss.
    ///
    /// This method performs synchronous archive I/O and parsing. Gameplay
    /// pristine-pose queries may use it, but frozen render collection must use
    /// [`Self::cached_w3d_render_object_prototype`] and
    /// [`Self::cached_w3d_render_object_source_model`] exclusively. A file that
    /// lacks the requested complete source identity returns `None` rather than
    /// a whole-file model, alias, or placeholder.
    pub fn resolve_w3d_render_object_prototype_blocking(
        &mut self,
        full_name: &str,
    ) -> Option<W3dRenderObjectPrototype> {
        match self.resolve_w3d_render_object_prototype_blocking_result(full_name) {
            Ok(prototype) => Some(prototype),
            Err(error) => {
                debug!("Strict W3D render-object lookup: {error}");
                None
            }
        }
    }

    /// Resolve one exact prototype and retain the actual source-stem failure
    /// for gameplay asset diagnostics instead of collapsing it to an Option.
    pub(crate) fn resolve_w3d_render_object_prototype_blocking_result(
        &mut self,
        full_name: &str,
    ) -> std::result::Result<W3dRenderObjectPrototype, String> {
        let mut load_error = None;
        let (registry, archive_system, model_loader) = (
            &mut self.w3d_render_object_prototypes,
            &mut self.archive_system,
            &self.model_loader,
        );
        let prototype = resolve_w3d_render_object_prototype_with_loader(
            registry,
            full_name,
            |source_stem| match load_exact_w3d_render_object_source(
                model_loader,
                archive_system,
                source_stem,
            ) {
                Ok(model) => Some(model),
                Err(error) => {
                    load_error = Some(format!(
                        "prototype '{full_name}', source '{source_stem}.w3d': {error}"
                    ));
                    None
                }
            },
        );
        prototype.ok_or_else(|| load_error.unwrap_or_else(|| {
            match w3d_render_object_source_stem(full_name) {
                Some(stem) => format!("source '{stem}.w3d' did not register exact prototype '{full_name}'"),
                None => format!("invalid exact W3D render-object identity '{full_name}'"),
            }
        }))
    }

    /// Borrow the exact immutable source model associated with a strict
    /// prototype token.
    ///
    /// The token must still be resident in this manager's strict registry; a
    /// manually fabricated or stale token cannot expose an unrelated model.
    pub fn cached_w3d_render_object_source_model(
        &self,
        prototype: &W3dRenderObjectPrototype,
    ) -> Option<&W3DModel> {
        self.w3d_render_object_prototypes.source_model(prototype)
    }
}
