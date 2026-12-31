use super::*;

#[inline]
fn push_usize_ascii(dst: &mut String, mut value: usize) {
    let mut digits = [0u8; 20];
    let mut len = 0usize;
    loop {
        digits[len] = b'0' + (value % 10) as u8;
        value /= 10;
        len += 1;
        if value == 0 {
            break;
        }
    }
    while len > 0 {
        len -= 1;
        dst.push(digits[len] as char);
    }
}

// Fog snapshots outlive their original scene object. Test the geometry
// actually being submitted, including the frozen child pose. Never use the
// current (possibly destroyed or moved) building to place a remembered one.
fn local_bounds(model: &MeshModelClass) -> (Vec3, Vec3) {
    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = Vec3::splat(f32::NEG_INFINITY);
    for v in &model.vertices {
        let point = Vec3::new(v.x, v.y, v.z);
        min = min.min(point);
        max = max.max(point);
    }
    ((min + max) * 0.5, (max - min) * 0.5)
}

pub(super) fn world_sphere(transform: Mat4, (center, half): (Vec3, Vec3)) -> (Vec3, f32) {
    let extent = transform.x_axis.truncate().abs() * half.x
        + transform.y_axis.truncate().abs() * half.y
        + transform.z_axis.truncate().abs() * half.z;
    (transform.transform_point3(center), extent.length())
}

/// Immutable facts about one resolved model. Replacing the cache entry also
/// replaces its bounds, while existing draws retain the previous geometry.
pub(in super::super) struct CachedMesh {
    pub(super) model: Arc<MeshModelClass>,
    pub(super) is_skinned: bool,
    pub(super) is_empty: bool,
    has_skin_flag: bool,
    bounds: std::sync::OnceLock<(Vec3, Vec3)>,
}

impl CachedMesh {
    pub(in super::super) fn new(model: Arc<MeshModelClass>) -> Self {
        use ww3d_renderer_3d::rendering::mesh_system::MeshGeometryClass;
        Self {
            is_skinned: model.is_skinned(),
            is_empty: model.vertices.is_empty(),
            has_skin_flag: model.get_flag(MeshGeometryClass::SKIN),
            model,
            bounds: Default::default(),
        }
    }

    pub(super) fn bounds(&self) -> (Vec3, Vec3) {
        debug_assert!(!self.is_empty);
        *self.bounds.get_or_init(|| local_bounds(&self.model))
    }
}

type LightKey = ([u32; 3], Option<[u32; 3]>);

pub(super) struct MeshCache<'a> {
    palettes: FramePaletteCache<'a>,
    lights: game_engine::common::fast_hash::FxHashMap<LightKey, Arc<LightEnvironmentClass>>,
    dynamic_lights: bool,
    force_two_sided: bool,
}

impl MeshCache<'_> {
    pub(super) fn new(lighting: Option<&CachedLighting>) -> Self {
        Self {
            palettes: FramePaletteCache::default(),
            lights: Default::default(),
            #[cfg(feature = "game_client")]
            dynamic_lights: lighting
                .is_some_and(|l| l.dynamic_lights.iter().any(|pulse| pulse.enabled)),
            #[cfg(not(feature = "game_client"))]
            dynamic_lights: false,
            force_two_sided: force_two_sided(),
        }
    }
}

fn force_two_sided() -> bool {
    static FORCE_TWO_SIDED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *FORCE_TWO_SIDED.get_or_init(|| {
        let enabled = std::env::var_os("GENERALS_FORCE_TWO_SIDED").is_some();
        if enabled {
            warn!(
                "GENERALS_FORCE_TWO_SIDED enabled: forcing two-sided pipelines for mesh diagnostics"
            );
        }
        enabled
    })
}

pub(super) fn mesh_cache_key(key: &mut String, item: &RenderItem) {
    key.clear();
    key.push_str(&item.model_name);
    key.push_str("::");
    push_usize_ascii(key, item.mesh_index);
    key.push_str("::");
    key.push_str(&item.material_key);
    if let Some(livery) = own_colours(item) {
        let (tag, color) = match livery {
            Livery::Field(color) => ("::field", color),
            Livery::Dyed(color) => ("::dyed", color),
        };
        key.push_str(tag);
        push_usize_ascii(key, color as usize);
    }
}

/// The authored materials of a trim part all carry the artist's stand-in
/// colour. Give them the owner's.
fn in_colours<'a>(
    mesh: &'a crate::assets::models::W3DMesh,
    item: &RenderItem,
) -> std::borrow::Cow<'a, crate::assets::models::W3DMesh> {
    let Some(dye) = item.dye.filter(|_| !mesh.vertex_materials.is_empty()) else { return std::borrow::Cow::Borrowed(mesh) };
    let mut mesh = mesh.clone();
    for material in &mut mesh.vertex_materials {
        for part in [&mut material.ambient, &mut material.diffuse] {
            [part.r, part.g, part.b] = dye.to_array().map(|v| (v.clamp(0., 1.) * 255.).round() as u8);
        }
    }
    std::borrow::Cow::Owned(mesh)
}

/// Field replacements and dyed trim can share a color but require different
/// geometry. Both frame and persistent caches must distinguish them.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(super) enum Livery {
    Field(u32),
    Dyed(u32),
}

pub(super) fn own_colours(item: &RenderItem) -> Option<Livery> {
    if item.field_skin {
        Some(Livery::Field(field_model::livery(item.house_color)))
    } else {
        item.dye
            .map(|_| Livery::Dyed(field_model::livery(item.house_color)))
    }
}

impl ForwardPass {
    #[allow(unused_assignments)]
    pub(in super::super) fn prewarm_textures_blocking<I, S>(
        &mut self,
        texture_names: I,
    ) -> Result<TexturePrewarmStats>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut stats = TexturePrewarmStats::default();
        let mut unique = HashSet::new();
        let mut requested: Vec<(String, String)> = Vec::new();

        for texture_name in texture_names {
            let texture_name = texture_name.as_ref().trim();
            if !Self::is_valid_texture_name(texture_name) {
                continue;
            }
            let cache_key = texture_name.to_ascii_lowercase();
            if !unique.insert(cache_key.clone()) {
                continue;
            }
            stats.requested += 1;
            if self.texture_cache.contains_key(&cache_key) {
                stats.cache_hits += 1;
                continue;
            }
            requested.push((texture_name.to_string(), cache_key));
        }

        // Prime all raw payloads while holding the asset manager lock once, matching C++ upfront loads.
        if let Some(asset_manager_arc) = self.application_assets.as_ref() {
            let mut asset_manager = asset_manager_arc
                .lock()
                .map_err(|_| anyhow::anyhow!("Asset manager mutex poisoned"))?;
            asset_manager.prime_textures_raw_blocking(requested.iter().map(|(name, _)| name));
        }

        for (texture_name, cache_key) in requested {
            if self.texture_cache.contains_key(&cache_key) {
                stats.cache_hits += 1;
                continue;
            }

            match self.resolve_blocking_texture(&texture_name) {
                Ok(Some(texture)) => {
                    self.texture_cache.insert(cache_key, texture);
                    stats.resolved += 1;
                }
                Ok(None) => {
                    stats.missing += 1;
                    if let Ok(fallback) = self.ensure_fallback_texture() {
                        self.texture_cache.insert(cache_key, fallback);
                    }
                }
                Err(_) => self.queue_texture_stream(&texture_name),
            }
        }

        // Drain queued texture stream before first visible menu frame.
        for _ in 0..32 {
            if self.pending_texture_stream.is_empty() {
                break;
            }

            let pending_before = self.pending_texture_stream.len();
            let budget = pending_before.clamp(64, 2048);
            self.drain_textures_blocking(budget);
            if self.pending_texture_stream.len() >= pending_before {
                break;
            }
        }
        stats.queued_remaining = self.pending_texture_stream.len();
        Ok(stats)
    }

    pub(in super::super) fn prepare_mesh_instance(
        &mut self,
        graphics_system: &GraphicsSystem,
        item: &RenderItem,
        lighting: Option<&CachedLighting>,
    ) -> Result<Option<Arc<MeshClass>>> {
        let Some(model) = self.ensure_mesh_model(graphics_system, item)? else {
            return Ok(None);
        };
        self.prepare_resolved_mesh(
            graphics_system,
            item,
            lighting,
            &model,
            None,
            None,
        )
    }

    pub(super) fn prepare_resolved_mesh<'a>(
        &self,
        graphics_system: &GraphicsSystem,
        item: &'a RenderItem,
        lighting: Option<&CachedLighting>,
        entry: &CachedMesh,
        precomputed_world: Option<Mat4>,
        mut cache: Option<&mut MeshCache<'a>>,
    ) -> Result<Option<Arc<MeshClass>>> {
        let requires_exact_palette = matches!(
            &item.bone_palette_source,
            RenderItemBonePaletteSource::HmodelBindPose { .. }
                | RenderItemBonePaletteSource::HierarchyBindPose
        );
        // MeshClass::Render processes skin geometry only for SKIN meshes.
        // A rigid HLOD child already carries its animated pivot in mesh_local_transform.
        let resolved = if item.admitted_skin.is_none() && (requires_exact_palette || entry.has_skin_flag) {
            match cache.as_deref_mut() {
                Some(cache) => cache.palettes.resolve(item, |model_key| {
                    graphics_system
                        .get_model(model_key)
                        .map(|model| model.as_ref())
                }),
                None => Self::sample_bone_palette_for_item_with_model_resolver(item, |model_key| {
                    graphics_system
                        .get_model(model_key)
                        .map(|model| model.as_ref())
                }).map(Arc::new),
            }
        } else {
            None
        };
        if requires_exact_palette {
            let Some(palette) = item.admitted_skin.as_ref().map(|skin| skin.palette())
                .or(resolved.as_ref()) else {
                // An explicit skin owner is not optional. Rendering it
                // without the exact source HTree would silently substitute a
                // parent, whole-file, or renderer identity-pad palette.
                return Ok(None);
            };
            if matches!(
                &item.bone_palette_source,
                RenderItemBonePaletteSource::HmodelBindPose { .. }
            ) && !Self::hmodel_skin_mesh_matches_palette(entry.model.as_ref(), palette)
            {
                return Ok(None);
            }
        }

        let mut mesh = MeshClass::new();
        mesh.set_transform(
            precomputed_world.unwrap_or_else(|| item.world_matrix * item.mesh_local_transform),
        );
        // Root translation is rigid even when the child deforms. Direct
        // and shadow draws still use the fully interpolated CPU transform.
        mesh.rigid_motion = item.rigid_motion;
        mesh.shadow_length_scale = item.shadow_length_scale;
        mesh.model = Some(Arc::clone(&entry.model));
        // FOW was captured on the RenderItem during collection. The draw path
        // must carry that snapshot, not consult GameLogic/FOW again.
        let is_ghost = item.render_pass == RenderPass::Ghost
            || item
                .ghost_render_state
                .as_ref()
                .is_some_and(|state| state.lighting_route == GhostLightingRoute::AlwaysFogged);
        if is_ghost {
            mesh.set_lighting_environment(self.ghost_lighting_environment.clone());
            mesh.set_projected_shroud_eligible(false);
        } else {
            let frozen_fow = frozen_fow_model_fields(item.fow_visibility);
            mesh.set_frozen_fow_visibility(FrozenFowVisibility::new(
                frozen_fow.visibility_alpha,
                frozen_fow.visibility_falloff,
                frozen_fow.is_explored,
            ));
            mesh.set_projected_shroud_eligible(item.pushes_projected_shroud_pass());
            mesh.alpha_override = item.fow_visibility.visibility_alpha;
            mesh.is_hidden = item.fow_visibility.visibility_alpha <= 0.01;
            if let Some(tint) = item.scene_light_tint {
                let center = mesh.transform.w_axis.truncate();
                let env = match cache.as_deref_mut().filter(|_| self.object_scene_lights[0].is_some()) {
                    Some(cache) => {
                        let key = (
                            tint.0.map(f32::to_bits),
                            cache.dynamic_lights.then(|| center.to_array().map(f32::to_bits)),
                        );
                        match cache.lights.entry(key) {
                            std::collections::hash_map::Entry::Occupied(hit) => {
                                Some(Arc::clone(hit.get()))
                            }
                            std::collections::hash_map::Entry::Vacant(slot) => {
                                let built =
                                    self.build_drawable_light_environment(tint, center, lighting);
                                if let Some(env) = &built {
                                    slot.insert(Arc::clone(env));
                                }
                                built
                            }
                        }
                    }
                    None => self.build_drawable_light_environment(tint, center, lighting),
                };
                mesh.set_lighting_environment(env);
            }
        }
        mesh.construction_front = if is_ghost { None } else { item.construction_front };
        mesh.set_presentation_opacity(item.presentation_opacity);
        // C++ `dx8renderer.cpp:1854-1886` Material_Override: HLOD ghosts force
        // LinearOffset to customUVOffset(0,0) for this draw only. The shared
        // Arc<W3DModel> mapper config is left untouched for live items.
        let uv_override = if is_ghost
            && item
                .ghost_render_state
                .as_ref()
                .is_some_and(|state| state.uv_animations_disabled)
        {
            Some([0.0, 0.0])
        } else {
            item.uv_offset_override.map(|offset| [offset.x, offset.y])
        };
        mesh.set_uv_offset_override(uv_override);
        if cache.map_or_else(force_two_sided, |cache| cache.force_two_sided) {
            mesh.is_decal_instance = true;
        }

        use crate::graphics::render_item::AdmittedSkin;
        match &item.admitted_skin {
            Some(AdmittedSkin::Raw(frame)) => mesh.set_raw_skin(frame.clone()),
            Some(AdmittedSkin::Pose(matrices)) => mesh.set_shared_bone_palette(matrices.clone()),
            None => if let Some(matrices) = resolved {
                mesh.set_shared_bone_palette(matrices);
            },
        }

        Ok(Some(Arc::new(mesh)))
    }

    pub(in super::super) fn cache_mesh(
        &mut self,
        key: String,
        model: Arc<MeshModelClass>,
    ) -> Arc<CachedMesh> {
        let entry = Arc::new(CachedMesh::new(model));
        self.mesh_cache.insert(key, entry.clone());
        entry
    }

    /// A mesh of our own that takes its colours from a small palette.
    fn painted_model(
        &mut self, cache_key: String, skin: &crate::assets::models::W3DMesh,
        distant: Option<&crate::assets::models::W3DMesh>, pixels: Vec<u8>, rows: u32, base: &W3DMaterial,
    ) -> Option<Arc<CachedMesh>> {
        let label = format!("field-{:08x}.rgba", crc32fast::hash(&pixels));
        let mut texture = TextureClass::with_format(
            &label, (pixels.len() / 4) as u32 / rows, rows, TextureFormat::Rgba8Unorm,
        );
        texture.replace_pixels(pixels).ok()?;
        self.texture_cache.insert(label.to_ascii_lowercase(), Arc::new(texture));
        let mut mat = base.clone();
        // Only the band is dyed. The source ZHC approximation tints every texel.
        mat.diffuse_color = Vec3::ONE;
        mat.specular_color = Vec3::splat(0.08);
        mat.emissive_color = Vec3::splat(0.07);
        mat.texture_name = Some(label.clone());
        mat.stage0_mapping.texture_name = Some(label);
        let mut model = self.build_mesh_model(&cache_key, skin, &mat).ok()?;
        model.distant = distant
            .and_then(|lod| self.build_mesh_model(&cache_key, lod, &mat).ok())
            .map(Arc::new);
        Some(self.cache_mesh(cache_key, Arc::new(model)))
    }

    pub(in super::super) fn ensure_mesh_model(
        &mut self,
        graphics_system: &GraphicsSystem,
        item: &RenderItem,
    ) -> Result<Option<Arc<CachedMesh>>> {
        mesh_cache_key(&mut self.mesh_cache_key, item);
        if let Some(model) = self.mesh_cache.get(self.mesh_cache_key.as_str()) {
            return Ok(Some(Arc::clone(model)));
        }
        let material = &item.shared_material();

        if item.model_name == field_model::crane::MODEL {
            let (skin, pixels) = field_model::crane::build(item.mesh_index);
            let key = self.mesh_cache_key.clone();
            return Ok(self.painted_model(key, &skin, None, pixels, 1, material));
        }

        if item.model_name == field_model::worksite::MODEL {
            let (skin, pixels) = field_model::worksite::build(item.mesh_index);
            let key = self.mesh_cache_key.clone();
            return Ok(self.painted_model(key, &skin, None, pixels, 1, material));
        }

        if item.model_name == field_model::missile::MODEL {
            let Some((skin, pixels)) = field_model::missile::rocket(item.mesh_index) else { return Ok(None) };
            let key = self.mesh_cache_key.clone();
            return Ok(self.painted_model(key, &skin, None, pixels, 1, material));
        }

        if let Some(shape) = &item.ruin {
            let key = self.mesh_cache_key.clone();
            if item.mesh_index == usize::MAX {
                return Ok(self.painted_model(key, &shape.core, None, super::super::ruins::shatter::colors(), 1, material));
            }
            let Some((_, skin)) = shape.skins.iter().find(|(index, _)| *index == item.mesh_index) else { return Ok(None) };
            let model = Arc::new(self.build_mesh_model(&key, &in_colours(skin, item), material)?);
            return Ok(Some(self.cache_mesh(key, model)));
        }

        let w3d_model = match graphics_system.get_model(&item.model_name) {
            Some(model) => Arc::clone(model),
            None => {
                warn!("No cached W3D model for '{}'", item.model_name);
                return Ok(None);
            }
        };

        let mesh = match w3d_model.meshes.get(item.mesh_index) {
            Some(mesh) => mesh,
            None => {
                warn!(
                    "Model '{}' missing mesh index {}",
                    item.model_name, item.mesh_index
                );
                return Ok(None);
            }
        };

        let cache_key = self.mesh_cache_key.clone();
        if item.field_skin && let Some(Replacement { mesh: skin, distant, palette, rows }) =
            self.field_models.replacement(mesh, item.house_color, w3d_model.hierarchy_for_sampled_hlod_or_legacy())
        {
            let Some(pixels) = palette else {
                let model = Arc::new(self.build_mesh_model(&cache_key, &in_colours(&skin, item), material)?);
                return Ok(Some(self.cache_mesh(cache_key, model)));
            };
            if let Some(model) = self.painted_model(cache_key.clone(), &skin, distant.as_deref(), pixels, rows, material) {
                log::info!("Loaded field skin for {}", mesh.name);
                return Ok(Some(model));
            }
        }
        if item.dye.is_none() && let Some(mesh_model) = w3d_model.ww3d_mesh_models.get(&mesh.name) {
            let mesh_model = Arc::clone(mesh_model);
            return Ok(Some(self.cache_mesh(cache_key, mesh_model)));
        }

        let mesh_model = Arc::new(self.build_mesh_model(&cache_key, &in_colours(mesh, item), material)?);
        Ok(Some(self.cache_mesh(cache_key, mesh_model)))
    }
}

#[cfg(test)]
mod retained_mesh_tests {
    use super::*;

    #[test]
    fn replacing_geometry_under_the_same_key_preserves_only_existing_draws() {
        let make = |extent: f32| {
            let mut model = MeshModelClass::new("tower");
            model.vertices = [-extent, extent].map(|x| W3dVectorStruct { x, y: 2., z: 0. }).to_vec();
            Arc::new(CachedMesh::new(Arc::new(model)))
        };
        let mut cache = HashMap::from([("tower", make(3.))]);
        let first = cache["tower"].clone();
        assert!(first.bounds.get().is_none());
        assert_eq!(first.bounds(), (Vec3::Y * 2., Vec3::X * 3.));
        assert_eq!(cache["tower"].bounds.get(), Some(&first.bounds()));
        cache.insert("tower", make(7.));
        assert!(cache["tower"].bounds.get().is_none());
        assert_eq!(cache["tower"].bounds(), (Vec3::Y * 2., Vec3::X * 7.));
        assert_eq!(first.bounds().1, Vec3::X * 3.);
    }
}
