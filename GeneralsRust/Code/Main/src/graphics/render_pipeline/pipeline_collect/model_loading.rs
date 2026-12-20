use super::super::*;

/// Negative resolutions owned by one pipeline. Collection borrows this state
/// synchronously; independent pipelines must not suppress one another's loads.
/// Successful model-cache lookups still precede this retry policy.
#[derive(Default)]
pub(in crate::graphics::render_pipeline) struct FailedModelResolutions {
    keys: game_engine::common::fast_hash::FxHashSet<String>,
}

impl FailedModelResolutions {
    pub(super) fn contains(&self, model_name: &str) -> bool {
        if self.keys.is_empty() {
            return false;
        }
        let canonical = crate::assets::mesh_asset_resolve::canonical_model_key_str(model_name);
        if canonical.is_empty() {
            return false;
        }
        let mut folded = [0u8; 64];
        if let Some(buf) = folded.get_mut(..canonical.len()) {
            buf.copy_from_slice(canonical.as_bytes());
            buf.make_ascii_lowercase();
            if let Ok(lower) = std::str::from_utf8(buf) {
                return self.keys.contains(lower);
            }
        }
        let lower = canonical.to_ascii_lowercase();
        self.keys.contains(&lower)
    }

    pub(super) fn record(&mut self, model_name: &str) {
        let canonical = crate::assets::mesh_asset_resolve::canonical_model_key_str(model_name);
        if !canonical.is_empty() {
            self.keys.insert(canonical.to_ascii_lowercase());
        }
    }

    /// Invalidate only this pipeline after an asset-provider change.
    pub(super) fn clear(&mut self) {
        let cleared = self.keys.len();
        self.keys.clear();
        if cleared > 0 {
            info!("Cleared {cleared} failed model resolutions for late archive provider recovery");
        }
    }
}

impl RenderPipeline {
    /// Late-provider recovery invalidates only this pipeline's retry history.
    pub(in crate::graphics::render_pipeline) fn clear_failed_model_resolutions(&mut self) {
        self.failed_model_resolutions.clear();
    }

    pub(in crate::graphics::render_pipeline) fn resolve_object_world_cull_sphere(
        &mut self,
        graphics_system: &GraphicsSystem,
        model_name: &str,
        template_name: &str,
        selection_radius: f32,
        world_matrix: Mat4,
    ) -> (Vec3, f32) {
        let mut model_bounds = self.model_cull_bounds_cache.get(model_name).copied();
        if model_bounds.is_none() {
            // Bounds are cached under the resolved presentation model.  Using
            // a pristine template cache entry here would make a damaged or
            // construction state inherit the wrong cull sphere before its
            // exact mesh is loaded.
            let source = graphics_system.get_model(model_name);
            if let Some(model) = source {
                model_bounds = Self::model_local_cull_bounds(model.as_ref());
                if let Some(bounds) = model_bounds {
                    self.model_cull_bounds_cache
                        .insert(model_name.to_string(), bounds);
                }
            }
        }

        let world_scale = Self::world_cull_scale(world_matrix);
        let fallback_center = world_matrix.w_axis.truncate();
        match model_bounds {
            Some((local_center, local_radius)) => {
                // Prefer the W3D AABB. selection_radius 0→10 is only a lower
                // bound once real mesh extents exist — never the sole sphere.
                // `structure_cull_fallback_radius` only returns 10.0 or 64.0, so
                // skip scanning names when the AABB or selection radius already dominates.
                let fallback_radius = if local_radius >= 64.0 || selection_radius >= 64.0 {
                    selection_radius
                } else {
                    selection_radius.max(Self::structure_cull_fallback_radius(
                        template_name,
                        model_name,
                    ))
                };
                let world_center = world_matrix.transform_point3(local_center);
                let world_radius = Self::scaled_world_cull_radius(
                    Some(local_radius),
                    fallback_radius,
                    world_scale,
                );
                (world_center, world_radius)
            }
            None => {
                // No cached AABB: a 10-unit guess at the object origin culls
                // AmericaCommandCenter (1362) before the mesh can load, so the
                // bounds never populate. Pass through until the W3D AABB exists.
                (fallback_center, f32::INFINITY)
            }
        }
    }

    /// Largest affine-axis scale used to convert local W3D bounds into the
    /// presentation world's cull sphere. A valid authored visual replacement
    /// may be smaller than one (for example, a disguise template at 0.7), so
    /// do not inflate it to unit scale. Degenerate/non-finite matrices fail
    /// safely to unit scale instead of producing a NaN/zero cull radius.
    pub(in crate::graphics::render_pipeline) fn world_cull_scale(world_matrix: Mat4) -> f32 {
        let axis_scales = [
            world_matrix.x_axis.truncate().length(),
            world_matrix.y_axis.truncate().length(),
            world_matrix.z_axis.truncate().length(),
        ];
        if axis_scales
            .iter()
            .all(|scale| scale.is_finite() && *scale > 0.0)
        {
            axis_scales.into_iter().fold(0.0, f32::max)
        } else {
            1.0
        }
    }

    /// Scale both the exact local W3D bounds and their cull fallback by the
    /// same current Drawable transform. The fallback remains a lower bound;
    /// it just lives in world space rather than unscaled model space.
    pub(in crate::graphics::render_pipeline) fn scaled_world_cull_radius(
        local_radius: Option<f32>,
        fallback_radius: f32,
        world_scale: f32,
    ) -> f32 {
        let scaled_fallback_radius = fallback_radius * world_scale;
        local_radius
            .map(|local_radius| (local_radius * world_scale).max(scaled_fallback_radius))
            .unwrap_or(scaled_fallback_radius)
    }

    /// Minimum cull sphere radius when model bounds are not yet cached.
    /// Infantry/vehicles stay at 10; faction structures need a much larger pad
    /// so first-frame frustum tests do not drop CCs before W3D load.
    pub(in crate::graphics::render_pipeline) fn structure_cull_fallback_radius(
        template_name: &str,
        model_name: &str,
    ) -> f32 {
        if bytes_contain_structure_cull_token(template_name.as_bytes())
            || bytes_contain_structure_cull_token(model_name.as_bytes())
        {
            64.0
        } else {
            10.0
        }
    }

    pub(in crate::graphics::render_pipeline) fn model_local_cull_bounds(
        model: &crate::assets::W3DModel,
    ) -> Option<(Vec3, f32)> {
        if let Some(bounds) =
            Self::aabb_to_cull_sphere(model.bounding_box_min, model.bounding_box_max)
        {
            return Some(bounds);
        }
        // Bind-pose can fail for every HLOD child (container/identity mismatch),
        // leaving the stored AABB at the zero sentinel. Union mesh vertices in
        // their baked/local transform so a CC is not a radius-10 guess.
        let mut min = Vec3::splat(f32::MAX);
        let mut max = Vec3::splat(f32::MIN);
        let mut any = false;
        for mesh in &model.meshes {
            let xform = if mesh.transform.is_finite() {
                mesh.transform
            } else {
                Mat4::IDENTITY
            };
            for vertex in &mesh.vertices {
                let pos = xform.transform_point3(Vec3::from_array(vertex.position));
                if !pos.is_finite() {
                    continue;
                }
                min = min.min(pos);
                max = max.max(pos);
                any = true;
            }
        }
        if any {
            Self::aabb_to_cull_sphere(min, max)
        } else {
            None
        }
    }

    fn aabb_to_cull_sphere(min: Vec3, max: Vec3) -> Option<(Vec3, f32)> {
        if !min.is_finite() || !max.is_finite() {
            return None;
        }
        if min.x > max.x || min.y > max.y || min.z > max.z {
            return None;
        }
        let center = (min + max) * 0.5;
        let extents = (max - min) * 0.5;
        let radius = extents.length();
        if radius.is_finite() && radius > 0.0 {
            Some((center, radius))
        } else {
            None
        }
    }

    /// True when the authored Object INI template is a sound-only host
    /// template: no drawable/model, but an ambient loop. Those `Amb_*` map
    /// objects are seeded deliberately (host ambient audio); mesh resolution
    /// can never succeed and must be skipped, not retried every frame.
    fn template_definition_is_audio_only(
        asset_manager: &crate::assets::AssetManager,
        template_name: &str,
    ) -> bool {
        let Some(definition) = asset_manager.resolve_object_definition(template_name, None) else {
            return false;
        };
        object_definition_is_audio_only(definition)
    }

    pub(in crate::graphics::render_pipeline) fn ensure_render_model_loaded(
        application_assets: Option<&Mutex<crate::assets::AssetManager>>,
        failed_model_resolutions: &mut FailedModelResolutions,
        graphics_system: &mut GraphicsSystem,
        template_name: &str,
        model_name: &str,
        allow_sync_model_loads: bool,
        deferred_model_load_budget: &mut usize,
    ) -> RenderModelLoadResult {
        use crate::assets::mesh_asset_resolve::{
            MeshResolveResult, PLACEHOLDER_MODEL_KEY, canonical_model_key_str,
            resolve_mesh_for_model_key,
        };

        let trace_this_attempt = !allow_sync_model_loads && {
            let startup_model_trace_count =
                &crate::main_services::main_services().startup_model_trace_count;
            startup_model_trace_count.load(Ordering::Relaxed) < 64
                && startup_model_trace_count
                    .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |count| {
                        (count < 64).then_some(count + 1)
                    })
                    .is_ok()
        };

        // `model_name` is an opaque, already-selected presentation key.  Only
        // normalize its filename spelling; never remap it through a template
        // alias or condition suffix table at render time.
        let resolved_key = canonical_model_key_str(model_name);
        if resolved_key.is_empty() {
            return RenderModelLoadResult::Failed;
        }

        if let Some(model) = graphics_system.get_model(resolved_key).cloned() {
            if trace_this_attempt {
                info!(
                    "Startup model load: cache hit template='{}' model='{}'",
                    template_name, resolved_key
                );
            }
            return RenderModelLoadResult::Ready(model);
        }
        if resolved_key != model_name {
            if let Some(model) = graphics_system.get_model(model_name).cloned() {
                graphics_system.cache_model(resolved_key.to_string(), model.as_ref().clone());
                return RenderModelLoadResult::Ready(model);
            }
        }
        // Known-failed negative cache: the full chain (asset manager +
        // filesystem residual) already failed for this key in this pipeline.
        // Short-circuit before the budget gate so deferred startup loads do
        // not burn their budget on unresolvable keys, and before the asset
        // manager lock so repeats are O(1) with no warns or probes.
        if failed_model_resolutions.contains(model_name) {
            if trace_this_attempt {
                info!(
                    "Startup model load: known-failed negative cache hit template='{}' model='{}'",
                    template_name, resolved_key
                );
            }
            return RenderModelLoadResult::Failed;
        }

        if !allow_sync_model_loads && *deferred_model_load_budget == 0 {
            if trace_this_attempt {
                info!(
                    "Startup model load: skipped by budget template='{}' model='{}'",
                    template_name, resolved_key
                );
            }
            return RenderModelLoadResult::SkippedByBudget;
        }

        // Hold the live owner's guard once across the normal loader and the
        // explicit mesh resolver. Before initialization, leave the model
        // retryable rather than caching a process-wide-looking filesystem
        // miss from a temporary resolver. Check the budget first so an
        // uncached object with no remaining budget does not contend on this
        // lock every frame.
        let Some(asset_manager_arc) = application_assets else {
            return RenderModelLoadResult::Deferred;
        };
        let mut asset_manager = match asset_manager_arc.lock() {
            Ok(manager) => manager,
            Err(err) => {
                if trace_this_attempt {
                    warn!(
                        "Startup model load: asset manager lock poisoned for template='{}' model='{}': {}",
                        template_name, model_name, err
                    );
                }
                return RenderModelLoadResult::Deferred;
            }
        };
        if !asset_manager.is_initialized() {
            return RenderModelLoadResult::Deferred;
        }

        if !allow_sync_model_loads {
            *deferred_model_load_budget -= 1;
        }

        let requested_model_name = resolved_key.to_string();
        if trace_this_attempt {
            info!(
                "Startup model load: template='{}' exact_model='{}' requested='{}'",
                template_name, model_name, requested_model_name
            );
        }

        // Audio-only host templates (Amb_* ambient loops) are seeded
        // deliberately with no drawable/model. Resolution cannot succeed.
        if Self::template_definition_is_audio_only(&asset_manager, template_name) {
            failed_model_resolutions.record(model_name);
            return RenderModelLoadResult::Failed;
        }

        match asset_manager.load_w3d_model(&requested_model_name) {
            Ok(model) => {
                drop(asset_manager);
                graphics_system.cache_model(requested_model_name.clone(), model.clone());
                if requested_model_name != resolved_key {
                    graphics_system.cache_model(resolved_key.to_string(), model.clone());
                }
                if requested_model_name != model_name {
                    graphics_system.cache_model(model_name.to_string(), model.clone());
                }
                if trace_this_attempt {
                    info!(
                        "Startup model load: success template='{}' requested='{}'",
                        template_name, requested_model_name
                    );
                }
                let ready_model = graphics_system
                    .get_model(resolved_key)
                    .cloned()
                    .unwrap_or_else(|| std::sync::Arc::new(model));
                return RenderModelLoadResult::Ready(ready_model);
            }
            Err(err) => {
                // Do not turn a pristine model miss into a damaged,
                // construction, snow, or faction variant.
                warn!(
                    "Failed to load W3D model '{}' for object '{}': {}",
                    requested_model_name, template_name, err
                );
            }
        }

        let resolved = if let Some(model) = graphics_system.get_model(resolved_key).cloned() {
            Some(model)
        } else if let Some(model) = graphics_system.get_model(model_name).cloned() {
            if model_name != resolved_key {
                graphics_system.cache_model(resolved_key.to_string(), model.as_ref().clone());
            }
            Some(model)
        } else if let Some(model) = graphics_system.get_model(&requested_model_name).cloned() {
            if requested_model_name != resolved_key {
                graphics_system.cache_model(resolved_key.to_string(), model.as_ref().clone());
            }
            Some(model)
        } else {
            // Mesh residual path: filesystem W3D (extracted/sample) or honesty placeholder.
            // use_placeholder only when debug cubes are enabled (production remains fail-closed
            // for missing retail meshes unless opt-in).
            let use_placeholder = Self::missing_model_debug_cubes_enabled();
            let mesh_resolution =
                resolve_mesh_for_model_key(&mut asset_manager, resolved_key, use_placeholder);
            drop(asset_manager);
            match mesh_resolution {
                MeshResolveResult::Loaded {
                    model_key,
                    model,
                    source_path,
                } => {
                    if trace_this_attempt {
                        info!(
                            "Startup model load: residual resolve template='{}' key='{}' path={:?}",
                            template_name, model_key, source_path
                        );
                    }
                    graphics_system.cache_model(model_key.clone(), model.clone());
                    if model_key != model_name {
                        graphics_system.cache_model(model_name.to_string(), model.clone());
                    }
                    if model_key != resolved_key {
                        graphics_system.cache_model(resolved_key.to_string(), model.clone());
                    }
                    Some(std::sync::Arc::new(model))
                }
                MeshResolveResult::Placeholder { model, .. } => {
                    // Cache under both placeholder sentinel and requested key for draw.
                    graphics_system.cache_model(PLACEHOLDER_MODEL_KEY.to_string(), model.clone());
                    if use_placeholder {
                        // Return Ready so the unit pass can draw the honest placeholder mesh.
                        graphics_system.cache_model(resolved_key.to_string(), model.clone());
                        Some(std::sync::Arc::new(model))
                    } else {
                        None
                    }
                }
                MeshResolveResult::Missing { .. } => None,
            }
        };
        if trace_this_attempt && resolved.is_none() {
            warn!(
                "Startup model load: unresolved template='{}' model='{}' requested='{}'",
                template_name, model_name, requested_model_name
            );
        }
        if resolved.is_none() {
            // Pipeline negative cache: this key must not re-attempt the asset
            // manager load + filesystem residual chain on the next frame.
            failed_model_resolutions.record(model_name);
        }
        resolved
            .map(RenderModelLoadResult::Ready)
            .unwrap_or(RenderModelLoadResult::Failed)
    }
}

#[inline]
fn starts_with_ignore_ascii_case(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .get(..needle.len())
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(needle))
}

fn bytes_contain_structure_cull_token(bytes: &[u8]) -> bool {
    for i in 0..bytes.len() {
        let rest = &bytes[i..];
        let matched = match bytes[i].to_ascii_lowercase() {
            b'a' => starts_with_ignore_ascii_case(rest, b"armsdealer"),
            b'b' => starts_with_ignore_ascii_case(rest, b"barracks"),
            b'c' => {
                starts_with_ignore_ascii_case(rest, b"commandcenter")
                    || starts_with_ignore_ascii_case(rest, b"command_center")
                    || starts_with_ignore_ascii_case(rest, b"cmdhq")
                    || starts_with_ignore_ascii_case(rest, b"conyard")
            }
            b'p' => {
                starts_with_ignore_ascii_case(rest, b"powerplant")
                    || starts_with_ignore_ascii_case(rest, b"power_plant")
                    || starts_with_ignore_ascii_case(rest, b"pwrplant")
                    || starts_with_ignore_ascii_case(rest, b"patriot")
            }
            b's' => {
                starts_with_ignore_ascii_case(rest, b"supplycenter")
                    || starts_with_ignore_ascii_case(rest, b"supply_center")
                    || starts_with_ignore_ascii_case(rest, b"supplyct")
                    || starts_with_ignore_ascii_case(rest, b"supplystash")
                    || starts_with_ignore_ascii_case(rest, b"supcent")
                    || starts_with_ignore_ascii_case(rest, b"stinger")
            }
            b't' => starts_with_ignore_ascii_case(rest, b"tunnel"),
            b'w' => {
                starts_with_ignore_ascii_case(rest, b"warfactory")
                    || starts_with_ignore_ascii_case(rest, b"war_factory")
                    || starts_with_ignore_ascii_case(rest, b"warfact")
            }
            _ => false,
        };
        if matched {
            return true;
        }
    }
    false
}

/// True when the authored Object INI definition carries no drawable/model but
/// a real ambient loop — the deliberately spawned `Amb_*` audio-only case.
/// Same predicate as template seeding (`is_audio_only` in spawn_templates).
pub(super) fn object_definition_is_audio_only(definition: &crate::assets::ObjectDefinition) -> bool {
    use crate::game_logic::host_move_ambient_audio::definition_has_sound_ambient;
    let model_name = definition
        .model_name
        .as_deref()
        .map(str::trim)
        .filter(|model| !model.is_empty() && !model.eq_ignore_ascii_case("none"));
    model_name.is_none() && definition_has_sound_ambient(definition)
}

/// True when the requested model is a real W3D key (not the diagnostic cube).
pub(super) fn real_w3d_name_resolved(model_name: &str) -> bool {
    let t = model_name.trim();
    !t.is_empty() && t != crate::assets::mesh_asset_resolve::PLACEHOLDER_MODEL_KEY
}

/// C++ `MeshGeometryClass` sets `SKIN` only after a complete influence chunk.
/// Either the header geometry type or a retained influence array is enough to
/// require a real HTree palette instead of the renderer's identity pad.
fn mesh_declares_skin(mesh: &crate::assets::W3DMesh) -> bool {
    crate::assets::W3DModel::mesh_declares_skin(mesh)
}

pub(in crate::graphics::render_pipeline) fn stamp_skinned_hierarchy_bind_pose(
    item: &mut RenderItem,
    mesh: &crate::assets::W3DMesh,
) {
    if mesh_declares_skin(mesh) {
        item.bone_palette_source = RenderItemBonePaletteSource::HierarchyBindPose;
    }
}
