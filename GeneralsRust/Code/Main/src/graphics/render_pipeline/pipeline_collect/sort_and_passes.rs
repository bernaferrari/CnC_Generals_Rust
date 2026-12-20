use super::super::*;

impl RenderPipeline {
    /// Sort render items for optimal rendering - equivalent to C++ RenderPipeline::SortRenderItems()
    pub(in crate::graphics::render_pipeline) fn sort_render_items(
        &mut self,
        volume_shadow_casters: &std::collections::HashMap<ObjectID, f32>,
    ) {
        // Sort compact 24-byte numeric keys (with dense lexicographic material
        // ranks) and apply an O(N) in-place cycle permutation so sorting avoids
        // dereferencing large RenderItem structs and comparing material Strings
        // on every comparison.
        let len = self.render_items.len();
        if len > 1 {
            let mut compact_order: Option<Vec<RenderSortKey>> = None;
            let mut fallback_order: Option<Vec<usize>> = None;
            {
                let items = &self.render_items;
                let mut unique_materials: Vec<&str> = Vec::new();
                let mut material_ids: game_engine::common::fast_hash::FxHashMap<&str, u32> =
                    game_engine::common::fast_hash::FxHashMap::with_capacity_and_hasher(
                        len.min(256),
                        Default::default(),
                    );
                let mut any_nan = false;
                let mut max_mesh_index = 0usize;
                for item in items {
                    if item.distance.is_nan() {
                        any_nan = true;
                        break;
                    }
                    max_mesh_index = max_mesh_index.max(item.mesh_index);
                    let key = item.material_key.as_str();
                    material_ids.entry(key).or_insert_with(|| {
                        unique_materials.push(key);
                        0
                    });
                }
                if !any_nan && len <= u32::MAX as usize && max_mesh_index <= u32::MAX as usize {
                    let single_material = unique_materials.len() <= 1;
                    if !single_material {
                        unique_materials.sort_unstable();
                        for (rank, &key) in unique_materials.iter().enumerate() {
                            if let Some(slot) = material_ids.get_mut(key) {
                                *slot = rank as u32;
                            }
                        }
                    }
                    let mut built = Vec::with_capacity(len);
                    for (index, item) in items.iter().enumerate() {
                        let material_rank = if single_material {
                            0
                        } else {
                            material_ids[item.material_key.as_str()]
                        };
                        let dist_key = distance_sort_key(item.distance);
                        let pass = u64::from(item.render_pass as u32) << 32;
                        let (pass_and_primary, secondary) =
                            if item.render_pass == RenderPass::ForwardTransparent {
                                (pass | u64::from(!dist_key), material_rank)
                            } else {
                                (pass | u64::from(material_rank), dist_key)
                            };
                        built.push(RenderSortKey {
                            pass_and_primary,
                            secondary,
                            object_id: item.object_id.0,
                            mesh_index: item.mesh_index as u32,
                            index: index as u32,
                        });
                    }
                    drop(material_ids);
                    drop(unique_materials);
                    let cmp_key = |a: &RenderSortKey, b: &RenderSortKey| {
                        a.pass_and_primary
                            .cmp(&b.pass_and_primary)
                            .then_with(|| a.secondary.cmp(&b.secondary))
                            .then_with(|| a.object_id.cmp(&b.object_id))
                            .then_with(|| {
                                items[a.index as usize]
                                    .model_name
                                    .cmp(&items[b.index as usize].model_name)
                            })
                            .then_with(|| a.mesh_index.cmp(&b.mesh_index))
                    };
                    let mut is_sorted = true;
                    for i in 1..built.len() {
                        if cmp_key(&built[i - 1], &built[i]) == std::cmp::Ordering::Greater {
                            is_sorted = false;
                            break;
                        }
                    }
                    if !is_sorted {
                        built.sort_by(cmp_key);
                        compact_order = Some(built);
                    }
                } else {
                    let is_sorted = (1..len).all(|i| {
                        Self::compare_render_items(&items[i - 1], &items[i])
                            != std::cmp::Ordering::Greater
                    });
                    if !is_sorted {
                        let mut order: Vec<usize> = (0..len).collect();
                        order.sort_by(|&a, &b| Self::compare_render_items(&items[a], &items[b]));
                        fallback_order = Some(order);
                    }
                }
            }
            if let Some(mut order) = compact_order {
                for i in 0..len {
                    if order[i].index as usize == i {
                        continue;
                    }
                    let mut current = i;
                    loop {
                        let target = order[current].index as usize;
                        order[current].index = current as u32;
                        if target == i {
                            break;
                        }
                        self.render_items.swap(current, target);
                        current = target;
                    }
                }
            } else if let Some(mut order) = fallback_order {
                for i in 0..len {
                    if order[i] == i {
                        continue;
                    }
                    let mut current = i;
                    loop {
                        let target = order[current];
                        order[current] = current;
                        if target == i {
                            break;
                        }
                        self.render_items.swap(current, target);
                        current = target;
                    }
                }
            }
        }
        // C++ W3DModelDraw submits authored volumes only while 3D shadows are enabled.
        // Mixed opaque+glass hulls (e.g. AVComancheAG.CHASSIS) can classify into
        // ForwardTransparent; `queue_mesh_with_shadow` filters pure-alpha sub-meshes
        // via `MeshClass::has_opaque_shadow_geometry`.
        let use_shadow_volumes = game_engine::common::game_lod::use_shadow_volumes();
        let has_volume_casters = !volume_shadow_casters.is_empty();
        #[cfg(feature = "game_client")]
        let remembered = self
            .native_terrain()
            .is_some_and(|terrain| terrain.surface_detail_enabled());
        #[cfg(not(feature = "game_client"))]
        let remembered = false;
        for item in &mut self.render_items {
            let scale = if !use_shadow_volumes || item.sea_mirror_only {
                None
            } else {
                match (item.owner, item.render_pass) {
                    (
                        RenderItemOwner::Object(id),
                        RenderPass::ForwardOpaque | RenderPass::ForwardTransparent,
                    ) if has_volume_casters => volume_shadow_casters.get(&id).copied(),
                    (RenderItemOwner::W3dGhost(_), RenderPass::Ghost) if remembered => item
                        .ghost_render_state
                        .as_ref()
                        .filter(|state| state.frozen_structure_shadow)
                        .map(|_| 0.0),
                    _ => None,
                }
            };
            item.casts_volume_shadow = scale.is_some();
            item.shadow_length_scale = scale.unwrap_or(0.0);
        }
    }

    /// Execute water rendering pass - equivalent to C++ RenderPipeline::ExecuteWaterPass()
    ///
    /// C++ renders water at static sort level 2, after opaque objects AND
    /// shadows (W3DWater.cpp:1019 `Set_Sort_Level(2)`, W3DScene.cpp:833
    /// Render_And_Clear_Static_Sort_Lists). The whole water scene — GlobalData
    /// sea plane (drawSea), water tracks, polygon rivers/trapezoids
    /// (renderWater), water grid mesh (renderWaterMesh) and its shroud pass —
    /// therefore records into a post-frame callback that depth-tests against
    /// the full scene depth buffer.
    pub(in crate::graphics::render_pipeline) fn execute_water_pass(
        &mut self,
        graphics_system: &GraphicsSystem,
    ) -> Result<()> {
        self.current_pass = Some(RenderPass::WaterPass);
        #[cfg(feature = "game_client")]
        {
            if let Some(terrain_visual) = self.native_terrain.as_mut() {
                terrain_visual
                    .ensure_water_plane(graphics_system.device())
                    .map_err(|e| anyhow::anyhow!("water plane sync failed: {e}"))?;
            }
            let (vp_x, vp_y, vp_w, vp_h) = self.tactical_viewport.pixel_rect();
            if self.native_terrain.is_some() {
                self.forward_pass.renderer.enqueue_scoped_native_pass(
                    ww3d_renderer_3d::rendering::wgpu_main_renderer::FramePhase::StaticSort,
                    ww3d_renderer_3d::rendering::wgpu_main_renderer::ScopedNativePass::TerrainWater,
                );
            }
        }
        let _ = graphics_system;
        Ok(())
    }

    /// Execute UI rendering pass - equivalent to C++ RenderPipeline::ExecuteUIPass()
    pub(in crate::graphics::render_pipeline) fn execute_ui_pass(
        &mut self,
        _encoder: &mut wgpu::CommandEncoder,
        _graphics_system: &GraphicsSystem,
    ) -> Result<()> {
        self.current_pass = Some(RenderPass::UIPass);
        // UI pass implementation would go here
        Ok(())
    }

    /// Get current render pass
    pub fn current_pass(&self) -> Option<RenderPass> {
        self.current_pass
    }

    /// Get frame number
    pub fn frame_number(&self) -> u64 {
        self.frame_number
    }

    /// Set the current viewing player for FOW calculations
    pub fn set_current_player(&mut self, player_id: u32) {
        self.current_player_id = player_id;
        trace!("RenderPipeline: Set current player to {}", player_id);
    }

    /// Get the current viewing player
    pub fn get_current_player(&self) -> u32 {
        self.current_player_id
    }
}

#[derive(Clone, Copy)]
struct RenderSortKey {
    pass_and_primary: u64,
    secondary: u32,
    object_id: u32,
    mesh_index: u32,
    index: u32,
}

#[inline]
fn distance_sort_key(distance: f32) -> u32 {
    let normalized = if distance == 0.0 { 0.0 } else { distance };
    let bits = normalized.to_bits();
    if bits & 0x8000_0000 != 0 {
        !bits
    } else {
        bits ^ 0x8000_0000
    }
}
