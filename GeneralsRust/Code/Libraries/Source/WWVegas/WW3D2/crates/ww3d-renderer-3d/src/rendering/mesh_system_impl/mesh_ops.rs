#![allow(
    unused_imports,
    unused_variables,
    dead_code,
    non_snake_case,
    unused_mut,
    unused_assignments,
    clippy::all
)]
use super::*;

impl MeshClass {
    /// Free resources - equivalent to C++ MeshClass::Free
    pub fn free(&mut self) {
        self.model = None;
        let _ = self.material_info_cache.take();
        self.decal_meshes.clear();
        self.decal_records.clear();
        self.deformed_world_vertices = None;
    }

    /// Load mesh from W3D file - equivalent to C++ MeshClass::Load_W3D
    pub fn load_w3d(&mut self, _data: &[u8]) -> W3dResult<()> {
        // Parse W3D file data
        // This is a simplified implementation - would need full W3D parsing

        // Fallback path: attach minimal metadata for already-loaded mesh models.
        if let Some(model_arc) = &mut self.model {
            // Placeholder: set a name, ensuring unique ownership
            if let Some(model_mut) = Arc::get_mut(model_arc) {
                model_mut.set_name("Loaded_W3D_Mesh");
            } else {
                let mut cloned = (**model_arc).clone();
                cloned.set_name("Loaded_W3D_Mesh");
                *model_arc = Arc::new(cloned);
            }

            // Update cached bounding volumes
            self.update_cached_bounding_volumes();

            Ok(())
        } else {
            Err(W3dError::InvalidParameter(
                "No mesh model available".to_string(),
            ))
        }
    }

    /// Scale the mesh - equivalent to C++ MeshClass::Scale
    pub fn scale(&mut self, scale: f32) {
        if scale == 1.0 {
            return;
        }

        let sc = Vec3::new(scale, scale, scale);
        // Ensure unique model before mutating
        if let Some(model_arc) = &mut self.model {
            if let Some(model_mut) = Arc::get_mut(model_arc) {
                model_mut.make_geometry_unique();
                model_mut.scale_geometry(sc);
            } else {
                // Clone to get unique ownership
                let mut cloned = (**model_arc).clone();
                cloned.make_geometry_unique();
                cloned.scale_geometry(sc);
                *model_arc = Arc::new(cloned);
            }
        }

        // Invalidate cached bounding volumes
        self.update_cached_bounding_volumes();

        // Update container's bounding volumes
        // Note: Container system would update parent bounding volumes here
    }

    /// Scale the mesh with separate axes - equivalent to C++ MeshClass::Scale
    pub fn scale_xyz(&mut self, scalex: f32, scaley: f32, scalez: f32) {
        let sc = Vec3::new(scalex, scaley, scalez);
        if let Some(model_arc) = &mut self.model {
            if let Some(model_mut) = Arc::get_mut(model_arc) {
                model_mut.make_geometry_unique();
                model_mut.scale_geometry(sc);
            } else {
                let mut cloned = (**model_arc).clone();
                cloned.make_geometry_unique();
                cloned.scale_geometry(sc);
                *model_arc = Arc::new(cloned);
            }
        }

        // Invalidate cached bounding volumes
        self.update_cached_bounding_volumes();

        // Update container's bounding volumes
        // Note: Container system would update parent bounding volumes here
    }

    /// Transform an AABox from object space to world space
    /// C++ Reference: Matrix3D::Transform_Center_Extent_AABox (matrix3d.cpp:1052-1078)
    pub(super) fn transform_aabox(&self, obj_box: &AABoxClass) -> AABoxClass {
        let mat = self.transform;
        let mut new_center = Vec3::ZERO;
        let mut new_extent = Vec3::ZERO;

        // For each axis of the output box
        for i in 0..3 {
            // Start with the translation component
            new_center[i] = mat.col(3)[i];
            new_extent[i] = 0.0;

            // Add contributions from rotation/scale
            for j in 0..3 {
                new_center[i] += mat.col(j)[i] * obj_box.center[j];
                // Take absolute value of transformed extent
                new_extent[i] += (mat.col(j)[i] * obj_box.extent[j]).abs();
            }
        }

        AABoxClass::from_center_and_extent(new_center, new_extent)
    }

    /// Update cached bounding volumes - equivalent to C++ MeshClass::Update_Cached_Bounding_Volumes
    pub fn update_cached_bounding_volumes(&mut self) {
        // Get object space bounding sphere
        let sphere = self.get_obj_space_bounding_sphere();

        // Transform to world space
        let world_center = self.transform.transform_point3(sphere.center);
        self.bounding_sphere = SphereClass::new(world_center, sphere.radius);
        let billboard = self
            .model
            .as_ref()
            .is_some_and(|model| super::mesh_camera_align::mesh_is_billboard(model));
        if billboard {
            let r = self.bounding_sphere.radius;
            self.bounding_box =
                AABoxClass::from_center_and_extent(self.bounding_sphere.center, Vec3::new(r, r, r));
        } else {
            let obj_box = self.get_obj_space_bounding_box();
            self.bounding_box = self.transform_aabox(obj_box);
        }
    }

    /// Replace texture - equivalent to C++ MeshClass::Replace_Texture
    /// C++ Reference: MeshModelClass::Replace_Texture (meshmdl.cpp:207-222)
    pub fn replace_texture(&mut self, old_texture: &TextureClass, new_texture: &Arc<TextureClass>) {
        if let Some(model_arc) = self.model.as_mut() {
            let model = Arc::make_mut(model_arc);

            let mut changed = false;
            // Each WGPU batch already has a uniform texture for its faces.
            // Replace by object identity, preserving batch and face ordering.
            for pass in model.material_passes.iter_mut().chain(
                model
                    .material_batches
                    .iter_mut()
                    .map(|batch| &mut batch.material_pass),
            ) {
                for stage in 0..2 {
                    // MeshMatDescClass::MAX_TEX_STAGES
                    if pass.textures[stage]
                        .as_deref()
                        .is_some_and(|texture| std::ptr::eq(texture, old_texture))
                    {
                        pass.set_texture(stage, Arc::clone(new_texture));
                        changed = true;
                    }
                }
            }
            if changed {
                model.mark_dirty();
            }
        }
    }

    // load_w3d method already defined in first impl block

    /// Special render for vis and shadow - equivalent to C++ MeshClass::Special_Render
    pub fn special_render(&self, rinfo: &mut RenderInfoClass) -> W3dResult<()> {
        // Special rendering for visibility and shadow passes
        // This handles special rendering modes like shadow mapping and visibility testing
        // Note: RenderInfoClass doesn't currently have render_type field.
        // When added, this will switch between different rendering modes:
        // - Shadow: depth-only rendering for shadow maps
        // - Visibility: simplified rendering for occlusion queries
        // - Normal: full material rendering
        // C++ equivalent: MeshClass::Special_Render checks RenderInfoClass::m_Type

        if let Some(_model) = &self.model {
            // Render mode switching would go here based on rinfo.render_type
            // Current fallback path is equivalent to the normal render pass.
            let _ = rinfo; // Suppress unused warning
        }

        Ok(())
    }

    /// Check if mesh is translucent - equivalent to C++ Is_Translucent
    pub fn is_translucent(&self) -> bool {
        // Check if the mesh has translucent materials
        if let Some(model) = &self.model {
            for pass in &model.material_passes {
                if pass
                    .vertex_material
                    .as_ref()
                    .map(|material| material.opacity < 1.0 || material.translucency > 0.0)
                    .unwrap_or(false)
                {
                    return true;
                }
                let blend = pass.shader.blend_mode();
                if matches!(
                    blend,
                    MaterialBlendMode::Alpha | MaterialBlendMode::Additive
                ) {
                    return true;
                }
            }
        }
        false
    }

    /// Check if mesh is alpha - equivalent to C++ Is_Alpha
    pub fn is_alpha(&self) -> bool {
        if self.presentation_opacity < 0.999 {
            return true;
        }
        // Check if the mesh has alpha-blended materials
        if let Some(model) = &self.model {
            for pass in &model.material_passes {
                let blend = pass.shader.blend_mode();
                if matches!(
                    blend,
                    MaterialBlendMode::Alpha
                        | MaterialBlendMode::Additive
                        | MaterialBlendMode::Decal
                ) {
                    return true;
                }
                if pass
                    .vertex_material
                    .as_ref()
                    .map(|material| material.opacity < 1.0 || material.translucency > 0.0)
                    .unwrap_or(false)
                {
                    return true;
                }
            }
        }
        false
    }

    /// True when this mesh has at least one opaque material batch/pass eligible
    /// to cast a stencil shadow volume. Mixed opaque-hull + alpha-glass meshes
    /// (e.g. `AVComancheAG.CHASSIS`) still cast shadows, while pure alpha rotor
    /// blur planes (`PROPS01`, `AVCOMANCHE_PROP`) are excluded.
    pub fn has_opaque_shadow_geometry(&self) -> bool {
        if self.is_decal_instance || self.presentation_opacity < 0.999 {
            return false;
        }
        let Some(model) = &self.model else {
            return false;
        };
        if model.triangles.is_empty() {
            return false;
        }
        let pass_is_opaque = |pass: &MaterialPassClass| {
            // Stencil volumes extrude whole triangles. A leaf card with a
            // binary coverage mask would shadow the sky through its holes.
            if pass.shader.get_alpha_test()
                == crate::rendering::shader_system::AlphaTestType::Enable
            {
                return false;
            }
            let blend = pass.shader.blend_mode();
            let blend_opaque = !matches!(
                blend,
                MaterialBlendMode::Alpha | MaterialBlendMode::Additive | MaterialBlendMode::Decal
            );
            let mat_opaque = pass
                .vertex_material
                .as_ref()
                .map(|material| material.opacity >= 1.0 && material.translucency <= 0.0)
                .unwrap_or(true);
            blend_opaque && mat_opaque
        };
        if !model.material_batches.is_empty() {
            return model
                .material_batches
                .iter()
                .any(|batch| pass_is_opaque(&batch.material_pass));
        }
        if !model.material_passes.is_empty() {
            return model.material_passes.iter().any(pass_is_opaque);
        }
        true
    }

    /// Check if mesh is hidden - equivalent to C++ Is_Hidden
    pub fn is_hidden(&self) -> bool {
        self.is_hidden
    }

    /// Check if mesh is animation hidden - equivalent to C++ Is_Animation_Hidden
    /// C++ Reference: rendobj.h lines 471-476
    pub fn is_animation_hidden(&self) -> bool {
        self.is_animation_hidden
    }

    /// Get bounding sphere - equivalent to C++ Get_Bounding_Sphere
    pub fn get_bounding_sphere(&self) -> SphereClass {
        // Transform object space bounding sphere to world space
        let center = self.transform.transform_point3(self.bounding_sphere.center);
        let radius = self.bounding_sphere.radius;
        SphereClass::new(center, radius)
    }

    /// Perform frustum culling check — C++ Overlap_Test(frustum, bbox), skins exempt.
    pub fn should_render_with_frustum_culling(&self, render_info: &RenderInfoClass) -> bool {
        if let Some(model) = &self.model {
            if model.get_flag(MeshGeometryClass::SKIN) {
                return true;
            }
        }

        let frustum = render_info.camera.get_frustum();
        let local = self.get_bounding_box();
        let min = local.get_min();
        let max = local.get_max();
        let mut world_min = Vec3::splat(f32::INFINITY);
        let mut world_max = Vec3::splat(f32::NEG_INFINITY);
        for x in 0..2 {
            for y in 0..2 {
                for z in 0..2 {
                    let corner = Vec3::new(
                        if x == 0 { min.x } else { max.x },
                        if y == 0 { min.y } else { max.y },
                        if z == 0 { min.z } else { max.z },
                    );
                    let world = self.transform.transform_point3(corner);
                    world_min = world_min.min(world);
                    world_max = world_max.max(world);
                }
            }
        }
        frustum.intersects_aabb(&world_min, &world_max)
    }

    // render_material_pass method already defined in first impl block

    // get_num_polys method already defined in first impl block
}

impl Clone for MeshClass {
    fn clone(&self) -> Self {
        self.clone_mesh()
    }
}
