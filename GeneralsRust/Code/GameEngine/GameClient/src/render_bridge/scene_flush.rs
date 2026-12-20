use super::*;

// ---------------------------------------------------------------------------
// W3D render object wrapper
// ---------------------------------------------------------------------------

#[derive(Debug)]
struct BridgeRenderObject {
    submission: DrawSubmission,
    model: Option<Arc<dyn RenderObject>>,
}

impl BridgeRenderObject {
    fn apply_render_state(&self, render_obj: &mut dyn RenderObject) {
        let state = &self.submission.render_state;

        if state.opacity < 1.0 {
            if let Some(mesh) = render_obj.as_any_mut().downcast_mut::<Mesh>() {
                mesh.set_alpha_override(state.opacity);
            }
        }

        let emissive_strength = state.emissive_tint.iter().cloned().fold(0.0_f32, f32::max);
        if emissive_strength > 0.0 {
            if let Some(mesh) = render_obj.as_any_mut().downcast_mut::<Mesh>() {
                mesh.set_material_pass_emissive_override(emissive_strength.clamp(0.0, 1.0));
            }
        }

        if state.damage_overlay > 0.0 {
            if let Some(mesh) = render_obj.as_any_mut().downcast_mut::<Mesh>() {
                let current = mesh.get_alpha_override();
                mesh.set_alpha_override(current * (1.0 - state.damage_overlay * 0.3));
            }
        }
    }
}

impl RenderObject for BridgeRenderObject {
    fn class_id(&self) -> ww3d_core::RenderObjClassId {
        self.model
            .as_ref()
            .map(|m| m.class_id())
            .unwrap_or(ww3d_core::RenderObjClassId::Mesh)
    }

    fn name(&self) -> &str {
        &self.submission.model_name
    }

    fn set_name(&mut self, name: String) {
        self.submission.model_name = name;
    }

    fn clone_object(&self) -> Box<dyn RenderObject> {
        Box::new(BridgeRenderObject {
            submission: self.submission.clone(),
            model: self.model.clone(),
        })
    }

    fn render(&mut self, info: &RenderInfo) -> ww3d_core::errors::W3DResult<()> {
        if self.submission.render_state.hidden {
            return Ok(());
        }

        let world = glam_to_ww_mat4(self.submission.world_transform);

        if let Some(ref model) = self.model {
            let mut instance = model.clone_object();
            instance.set_transform(world);
            self.apply_render_state(instance.as_mut());
            instance.render(info)?;
        }

        Ok(())
    }

    fn get_obj_space_bounding_sphere(&self) -> BoundingSphere {
        self.submission.bounding_sphere
    }

    fn get_obj_space_bounding_box(&self) -> AABox {
        self.submission.bounding_box
    }

    fn get_transform(&self) -> ww3d_core::glam::Mat4 {
        glam_to_ww_mat4(self.submission.world_transform)
    }

    fn set_transform(&mut self, transform: ww3d_core::glam::Mat4) {
        self.submission.world_transform = ww_to_glam_mat4(transform);
    }

    fn get_sort_level(&self) -> i32 {
        self.submission.sort_level
    }

    fn set_sort_level(&mut self, level: i32) {
        self.submission.sort_level = level;
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

impl RenderBridge {
    pub fn flush(&mut self) {
        let pipeline = self.drawable_pipeline.as_ref().and_then(Weak::upgrade);
        if let Some(pipeline) = pipeline {
            let mut pipeline = pipeline.lock().unwrap_or_else(|error| error.into_inner());
            self.flush_with_drawable_pipeline(Some(&mut pipeline));
        } else {
            self.flush_with_drawable_pipeline(None);
        }
    }

    /// Flush while binding any newly loaded meshes to the pipeline that is
    /// consuming this bridge. This preserves the lazy model resolution point
    /// while avoiding a TLS lookup (and re-lock of the already-held pipeline).
    pub fn flush_for_drawable_pipeline(&mut self, pipeline: &mut DrawableDrawPipeline) {
        self.flush_with_drawable_pipeline(Some(pipeline));
    }

    /// Flush submissions for Main's hosted render pipeline. Main consumes the
    /// captured model submissions itself, so this must not register into a
    /// process-global DrawableDrawPipeline.
    pub fn flush_for_host_scene(&mut self) {
        self.flush_with_drawable_pipeline(None);
    }

    fn flush_with_drawable_pipeline(&mut self, mut pipeline: Option<&mut DrawableDrawPipeline>) {
        let start = crate::ClientInstant::now();

        self.last_flushed_capture_submissions.clear();

        let mut stats = RenderBridgeStats {
            submissions_received: self.pending.len(),
            ..Default::default()
        };

        // Collect model names needed first (no borrow conflict)
        let model_names: Vec<String> = self
            .pending
            .iter()
            .filter(|s| !s.render_state.hidden)
            .map(|s| s.model_name.to_lowercase())
            .collect();

        // Phase 2.5: Ensure models are loaded in the cache.
        for name in &model_names {
            if !self.model_cache.contains_key(name) {
                if let Some((render_obj, resolution)) =
                    self.resolve_model(name, pipeline.as_deref_mut())
                {
                    self.model_cache.insert(name.clone(), render_obj);
                    self.model_resolution.insert(name.clone(), resolution);
                }
            }
        }

        // Phase 1: Filter hidden objects.
        let visible: Vec<DrawSubmission> = self
            .pending
            .drain(..)
            .filter(|s| {
                if s.render_state.hidden {
                    stats.hidden += 1;
                    false
                } else {
                    true
                }
            })
            .collect();

        // Phase 2: Frustum cull.
        let mut camera = match &self.camera {
            Some(c) => c.clone(),
            None => return,
        };

        let after_cull: Vec<DrawSubmission> = visible
            .into_iter()
            .filter(|s| {
                let local_center = ww_to_game_vec3(s.bounding_sphere.center);
                let world_center = s.world_transform.transform_point3(local_center);
                let world_sphere =
                    BoundingSphere::new(game_to_ww_vec3(world_center), s.bounding_sphere.radius);

                if camera.is_sphere_visible(&world_sphere) {
                    true
                } else {
                    stats.culled += 1;
                    false
                }
            })
            .collect();

        let mut resolved: Vec<DrawSubmission> = after_cull
            .into_iter()
            .filter(|s| {
                if self.model_cache.contains_key(&s.model_name.to_lowercase()) {
                    true
                } else {
                    stats.culled += 1;
                    false
                }
            })
            .collect();

        let capture_window_generation = self.next_capture_window_generation;
        self.next_capture_window_generation =
            self.next_capture_window_generation.wrapping_add(1).max(1);
        for submission in &mut resolved {
            submission.capture_window_generation = Some(capture_window_generation);
        }
        self.last_flushed_capture_submissions = resolved.clone();

        // Phase 3: Partition into opaque / transparent.
        let mut opaque: Vec<DrawSubmission> = Vec::new();
        let mut transparent: Vec<DrawSubmission> = Vec::new();

        for s in resolved {
            if s.transparent {
                transparent.push(s);
            } else {
                opaque.push(s);
            }
        }

        // Phase 4: Sort opaque front-to-back, transparent back-to-front.
        opaque.sort_by(|a, b| {
            let dist_a = distance_sq_to_camera(a, &camera);
            let dist_b = distance_sq_to_camera(b, &camera);
            dist_a
                .partial_cmp(&dist_b)
                .unwrap_or(std::cmp::Ordering::Equal)
        });

        transparent.sort_by(|a, b| {
            let dist_a = distance_sq_to_camera(a, &camera);
            let dist_b = distance_sq_to_camera(b, &camera);
            dist_b
                .partial_cmp(&dist_a)
                .unwrap_or(std::cmp::Ordering::Equal)
        });

        stats.opaque_draws = opaque.len();
        stats.transparent_draws = transparent.len();
        stats.rendered = opaque.len() + transparent.len();

        let mut last_frame_objects = Vec::with_capacity(stats.rendered);
        last_frame_objects.extend(
            opaque
                .iter()
                .map(|s| RenderObjectStateSummary::from_submission(s, "opaque", false)),
        );
        last_frame_objects.extend(
            transparent
                .iter()
                .map(|s| RenderObjectStateSummary::from_submission(s, "transparent", true)),
        );

        // Phase 5: Rebuild the scene layers.
        self.scene.clear();

        {
            let mut opaque_layer = Layer::new("opaque".to_string());
            opaque_layer.set_sort_level(0);
            for s in opaque {
                let key = s.model_name.to_lowercase();
                let model = self.model_cache.get(&key).cloned();
                let obj = BridgeRenderObject {
                    submission: s,
                    model,
                };
                opaque_layer.add_object(Box::new(obj));
            }
            self.scene.add_layer(opaque_layer);
        }

        if !transparent.is_empty() {
            let mut trans_layer = Layer::new("transparent".to_string());
            trans_layer.set_sort_level(100);
            for s in transparent {
                let key = s.model_name.to_lowercase();
                let model = self.model_cache.get(&key).cloned();
                let obj = BridgeRenderObject {
                    submission: s,
                    model,
                };
                trans_layer.add_object(Box::new(obj));
            }
            self.scene.add_layer(trans_layer);
        }

        stats.bridge_time_s = start.elapsed().as_secs_f32();
        self.stats = stats;
        self.last_frame_objects = last_frame_objects;
    }

    fn resolve_model(
        &mut self,
        name: &str,
        pipeline: Option<&mut DrawableDrawPipeline>,
    ) -> Option<(Arc<dyn RenderObject>, ModelResolution)> {
        let mut pipeline = pipeline;
        let class_id = self.asset_manager.class_id_for_asset(name);
        if let Some(obj) = self.asset_manager.create_render_obj(name) {
            return Some((
                Arc::from(Box::new(WrapRenderObj {
                    inner: obj,
                    class_id,
                }) as Box<dyn RenderObject>),
                ModelResolution::Asset,
            ));
        }

        for search_path in &self.asset_search_paths {
            let candidate = search_path.join(format!("{name}.w3d"));
            if candidate.exists() {
                let known_meshes = mesh_prototype_names(&self.asset_manager);
                if self.asset_manager.load_3d_assets(&candidate).is_ok() {
                    let registrations = register_newly_loaded_meshes_for_drawable_pipeline(
                        &self.asset_manager,
                        name,
                        &candidate,
                        &known_meshes,
                        pipeline.as_deref_mut(),
                    );
                    self.drawable_mesh_registrations.extend(registrations);
                    if let Some(obj) = self.asset_manager.create_render_obj(name) {
                        let class_id = self.asset_manager.class_id_for_asset(name);
                        return Some((
                            Arc::from(Box::new(WrapRenderObj {
                                inner: obj,
                                class_id,
                            }) as Box<dyn RenderObject>),
                            ModelResolution::Asset,
                        ));
                    }
                }
            }
        }

        None
    }

    /// Drain all processed submissions from the scene layers after `flush()`.
    ///
    /// Returns drained draw submissions. The scene is cleared after draining
    /// so the submissions are not rendered a second time.
    ///
    /// This is the bridge point where the GameClient drawable pipeline hands
    /// off its culled/sorted submissions to the main `RenderPipeline`.
    pub fn drain_scene_submissions(&mut self) -> Vec<DrainedDrawSubmission> {
        let mut result = Vec::new();

        for i in 0..self.scene.layer_count() {
            let is_transparent = self
                .scene
                .get_layer(i)
                .map(|l| l.name() == "transparent")
                .unwrap_or(false);

            if let Some(layer) = self.scene.get_layer(i) {
                for obj in layer.objects_slice() {
                    if let Some(bridge_obj) = obj.as_any().downcast_ref::<BridgeRenderObject>() {
                        let key = bridge_obj.submission.model_name.to_lowercase();
                        result.push(DrainedDrawSubmission {
                            submission: bridge_obj.submission.clone(),
                            is_transparent,
                            model_resolution: self.model_resolution.get(&key).copied(),
                        });
                    }
                }
            }
        }

        self.scene.clear();
        result
    }

    /// Bind lazy model materialization to the pipeline owned by this client's Display.
    pub fn bind_drawable_pipeline(&mut self, pipeline: Arc<Mutex<DrawableDrawPipeline>>) {
        let mut known = self
            .drawable_mesh_registrations
            .iter()
            .map(|registration| registration.key.to_ascii_lowercase())
            .collect::<HashSet<_>>();
        for registration in cached_prototype_mesh_registrations(&self.asset_manager) {
            if known.insert(registration.key.to_ascii_lowercase()) {
                self.drawable_mesh_registrations.push(registration);
            }
        }
        let mut guard = pipeline.lock().unwrap_or_else(|error| error.into_inner());
        for registration in &self.drawable_mesh_registrations {
            guard.insert_mesh_with_texture(
                &registration.key,
                registration.vertices.clone(),
                registration.indices.clone(),
                registration.texture.clone(),
            );
        }
        drop(guard);
        self.drawable_pipeline = Some(Arc::downgrade(&pipeline));
    }

    fn resolve_model_for_owner(
        &mut self,
        name: &str,
    ) -> Option<(Arc<dyn RenderObject>, ModelResolution)> {
        let pipeline = self.drawable_pipeline.as_ref().and_then(Weak::upgrade);
        if let Some(pipeline) = pipeline {
            let mut pipeline = pipeline.lock().unwrap_or_else(|error| error.into_inner());
            self.resolve_model(name, Some(&mut pipeline))
        } else {
            self.resolve_model(name, None)
        }
    }

    pub fn mark_model_loaded(&mut self, model_name: &str) {
        let key = model_name.to_lowercase();
        if self.model_cache.contains_key(&key) {
            return;
        }
        if let Some((render_obj, resolution)) = self.resolve_model_for_owner(&key) {
            self.model_cache.insert(key.clone(), render_obj);
            self.model_resolution.insert(key, resolution);
        }
    }

    pub fn mark_models_loaded<I, S>(&mut self, model_names: I)
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut seen = HashSet::new();
        for model_name in model_names {
            let model_name = model_name.as_ref().trim();
            if model_name.is_empty() {
                continue;
            }
            let key = model_name.to_lowercase();
            if seen.insert(key.clone()) && !self.model_cache.contains_key(&key) {
                if let Some((render_obj, resolution)) = self.resolve_model_for_owner(&key) {
                    self.model_cache.insert(key.clone(), render_obj);
                    self.model_resolution.insert(key, resolution);
                }
            }
        }
    }
}

fn cached_prototype_mesh_registrations(
    asset_manager: &AssetManager,
) -> Vec<DrawableMeshRegistration> {
    let mesh_entries = asset_manager
        .prototypes()
        .filter_map(|(key, prototype)| {
            prototype
                .as_any()
                .downcast_ref::<MeshPrototype>()
                .map(|mesh| (key.as_str(), mesh))
        })
        .collect::<Vec<_>>();
    let mut registrations = Vec::new();
    for (key, mesh) in &mesh_entries {
        let Some((vertices, indices, texture)) =
            drawable_mesh_data_from_prototypes(&[(*key, *mesh)])
        else {
            continue;
        };
        for alias in [*key, mesh.name.as_str()] {
            if alias.trim().is_empty() {
                continue;
            }
            registrations.push(DrawableMeshRegistration {
                key: alias.to_string(),
                vertices: vertices.clone(),
                indices: indices.clone(),
                texture: texture.clone(),
            });
        }
    }
    registrations
}

fn mesh_prototype_names(asset_manager: &AssetManager) -> HashSet<String> {
    asset_manager
        .prototypes()
        .filter_map(|(name, prototype)| {
            prototype
                .as_any()
                .downcast_ref::<MeshPrototype>()
                .map(|_| name.to_ascii_lowercase())
        })
        .collect()
}

fn register_newly_loaded_meshes_for_drawable_pipeline(
    asset_manager: &AssetManager,
    requested_name: &str,
    path: &Path,
    known_meshes: &HashSet<String>,
    pipeline: Option<&mut DrawableDrawPipeline>,
) -> Vec<DrawableMeshRegistration> {
    let mesh_entries = asset_manager
        .prototypes()
        .filter_map(|(key, prototype)| {
            let key_lower = key.to_ascii_lowercase();
            if known_meshes.contains(&key_lower) {
                return None;
            }
            prototype
                .as_any()
                .downcast_ref::<MeshPrototype>()
                .map(|mesh| (key.as_str(), mesh))
        })
        .collect::<Vec<_>>();
    if mesh_entries.is_empty() {
        return Vec::new();
    }

    let Some((vertices, indices, texture_name)) = drawable_mesh_data_from_prototypes(&mesh_entries)
    else {
        return Vec::new();
    };
    let keys = drawable_mesh_keys(requested_name, path, &mesh_entries);

    let registrations = keys
        .into_iter()
        .map(|key| DrawableMeshRegistration {
            key,
            vertices: vertices.clone(),
            indices: indices.clone(),
            texture: texture_name.clone(),
        })
        .collect::<Vec<_>>();

    if let Some(pipeline) = pipeline {
        for registration in &registrations {
            pipeline.insert_mesh_with_texture(
                &registration.key,
                registration.vertices.clone(),
                registration.indices.clone(),
                registration.texture.clone(),
            );
        }
    }
    registrations
}

pub(super) fn drawable_mesh_keys(
    requested_name: &str,
    path: &Path,
    mesh_entries: &[(&str, &MeshPrototype)],
) -> Vec<String> {
    let mut keys = Vec::new();
    push_drawable_mesh_key(&mut keys, requested_name);
    if let Some(file_name) = path.file_name().and_then(|name| name.to_str()) {
        push_drawable_mesh_key(&mut keys, file_name);
    }
    if let Some(file_stem) = path.file_stem().and_then(|name| name.to_str()) {
        push_drawable_mesh_key(&mut keys, file_stem);
    }
    for (prototype_key, mesh) in mesh_entries {
        push_drawable_mesh_key(&mut keys, prototype_key);
        push_drawable_mesh_key(&mut keys, &mesh.name);
    }
    keys
}

fn push_drawable_mesh_key(keys: &mut Vec<String>, key: &str) {
    let key = key.trim();
    if key.is_empty() {
        return;
    }
    let key = key.to_ascii_lowercase();
    if !keys.iter().any(|existing| existing == &key) {
        keys.push(key);
    }
}

pub(super) fn drawable_mesh_data_from_prototypes(
    mesh_entries: &[(&str, &MeshPrototype)],
) -> Option<(Vec<MeshVertex>, Vec<u32>, Option<String>)> {
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    let mut texture_name = None;

    for (_, mesh) in mesh_entries {
        let base_vertex = u32::try_from(vertices.len()).ok()?;
        vertices.extend(mesh.vertices.iter().enumerate().map(|(index, position)| {
            let normal = mesh.normals.get(index).copied().unwrap_or_default();
            let uv = mesh
                .stage_texcoords
                .first()
                .and_then(|coords| coords.get(index))
                .copied()
                .unwrap_or_default();
            MeshVertex {
                position: [position.x, position.y, position.z],
                normal: [normal.x, normal.y, normal.z],
                uv: [uv.u, uv.v],
                color: [1.0, 1.0, 1.0, 1.0],
            }
        }));

        for triangle in &mesh.triangles {
            for index in triangle.vindex {
                indices.push(base_vertex.checked_add(index)?);
            }
        }

        if texture_name.is_none() {
            texture_name = first_mesh_texture_name(mesh);
        }
    }

    if vertices.is_empty() || indices.is_empty() {
        return None;
    }
    Some((vertices, indices, texture_name))
}

fn first_mesh_texture_name(mesh: &MeshPrototype) -> Option<String> {
    mesh.textures.iter().find_map(|texture| {
        let end = texture
            .name
            .iter()
            .position(|byte| *byte == 0)
            .unwrap_or(texture.name.len());
        std::str::from_utf8(&texture.name[..end])
            .ok()
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_string)
    })
}
