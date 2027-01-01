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

impl RenderPipeline {
    pub(super) fn missing_model_debug_cubes_enabled_from(value: Option<&std::ffi::OsStr>) -> bool {
        // Production must never invent geometry for a missing retail W3D.
        // An explicit developer opt-in keeps the diagnostic cube available
        // without allowing a default game run to look playable for the wrong
        // reason.  This is intentionally distinct from a failed W3D load:
        // the collector records that miss and skips the object.
        value
            .and_then(|value| value.to_str())
            .map(|value| {
                matches!(
                    value.to_ascii_lowercase().as_str(),
                    "1" | "true" | "yes" | "on"
                )
            })
            .unwrap_or(false)
    }

    pub(super) fn missing_model_debug_cubes_enabled() -> bool {
        Self::missing_model_debug_cubes_enabled_from(
            std::env::var_os("GENERALS_RENDER_MISSING_MODEL_CUBES").as_deref(),
        )
    }

    #[cfg(all(test, feature = "game_client"))]
    pub(crate) fn submitted_actor(&self, id: crate::game_logic::ObjectId) -> bool {
        self.render_items.iter().any(|item| {
            matches!(item.owner, RenderItemOwner::Object(owner) if owner == id)
                && !item.shadow_only
                && item.presentation_opacity > 0.
                && matches!(item.render_pass, RenderPass::ForwardOpaque | RenderPass::ForwardTransparent)
        })
    }

    pub fn debug_render_item_count(&self) -> usize {
        self.render_items.len()
    }

    /// Trace the mesh owners submitted by the renderer independently of
    /// eligibility. Keep large army samples bounded and skip all work unless
    /// the presentation trace is enabled by the caller.
    pub(crate) fn trace_unit_draws(
        &self,
        frame: Option<&crate::presentation_frame::PresentationFrame>,
        tracking_selection: bool,
    ) -> String {
        use crate::game_logic::KindOf;
        use std::fmt::Write;
        let Some(frame) = frame else { return String::new() };
        let tracked = if tracking_selection {
            frame.selected.first().copied()
        } else {
            frame.camera_follow_object_id
        };
        let mut eligible = std::collections::BTreeSet::new();
        // Reserve a place for the followed unit even in a large selection.
        let focus = tracked.and_then(|id| frame.objects.by_id(id));
        for o in focus.into_iter().chain(frame.objects.iter().filter(|o| Some(o.id) != tracked)).filter(|o| {
            !o.destroyed && !o.stealth.masked && !o.drawable_hidden && !o.stealth.effectively_stealthed
                && !o.construction.sold && o.health_current > 0. && o.occupants.contained_by.is_none()
                && frame.is_owned_by_local(o) && !o.vision.fow_visibility.fully_obscures_drawable()
                && (o.kind_of.contains(&KindOf::Infantry) || o.kind_of.contains(&KindOf::Vehicle))
        }).take(128) {
            eligible.insert(o.id.0);
        }
        // One submitted part per eligible actor. The probe undoes its local
        // offset so changing draw order does not look like a unit jumping.
        let mut projected = std::collections::BTreeMap::new();
        let view = self.forward_pass.camera.get_cached_view_projection_matrix();
        let viewport = self.forward_pass.tactical_viewport.normalized_bounds();
        let mut owners = std::collections::BTreeSet::new();
        for item in &self.render_items {
            if let RenderItemOwner::Object(id) = item.owner
                && item.presentation_opacity > 0.
                && matches!(item.render_pass, RenderPass::ForwardOpaque | RenderPass::ForwardTransparent)
                && eligible.contains(&id.0)
                && !item.shadow_only && !item.is_relic() && item.ruin.is_none()
            {
                owners.insert(id.0);
                if let std::collections::btree_map::Entry::Vacant(entry) = projected.entry(id.0)
                    && let Some(row) = frame.objects.by_id(id)
                    && let Some(point) = self.interpolation.trace_mesh_ndc(
                        item, row.position, view, viewport,
                    )
                {
                    entry.insert(point);
                }
            }
        }
        let mut trace = String::from("eligible=");
        for id in eligible { let _ = write!(trace, "{id},"); }
        trace.push_str(" owners=");
        for id in owners { let _ = write!(trace, "{id},"); }
        if let Some(id) = tracked {
            let _ = write!(trace, " tracked_id={}", id.0);
        } else {
            trace.push_str(" tracked_id=none");
        }
        if let Some(point) = tracked.and_then(|id| projected.get(&id.0)) {
            let _ = write!(trace, " tracked_ndc={:.7},{:.7}", point.x, point.y);
        } else {
            trace.push_str(" tracked_ndc=none");
        }
        // Eye position alone misses zoom, rotation and viewport changes.
        trace.push_str(" mesh_view=");
        for component in view.to_cols_array().into_iter()
            .chain(viewport.0.to_array()).chain(viewport.1.to_array())
        {
            let _ = write!(trace, "{:08x}", component.to_bits());
        }
        trace.push_str(" mesh_ndc=");
        for (id, point) in projected {
            if point.abs().max_element() <= 1. {
                let _ = write!(trace, "{id},{:.7},{:.7};", point.x, point.y);
            }
        }
        trace
    }

    pub fn debug_last_alive_objects(&self) -> usize {
        self.debug_last_alive_objects
    }

    pub fn debug_last_terrain_chunks(&self) -> usize {
        self.debug_last_terrain_chunks
    }

    pub fn debug_last_terrain_visible_chunks(&self) -> usize {
        self.debug_last_terrain_visible_chunks
    }

    pub fn debug_last_terrain_total_chunks(&self) -> usize {
        self.debug_last_terrain_total_chunks
    }

    pub fn debug_last_selection_indicators(&self) -> usize {
        self.debug_last_selection_indicators
    }

    pub fn debug_last_ui_draw_items(&self) -> usize {
        self.debug_last_ui_draw_items
    }

    /// Forward opaque+transparent model items (unit/prop meshes), excluding UI/water/shadow.
    pub fn debug_model_item_count(&self) -> usize {
        self.render_items
            .iter()
            .filter(|item| {
                matches!(
                    item.render_pass,
                    RenderPass::ForwardOpaque | RenderPass::ForwardTransparent | RenderPass::Ghost
                )
            })
            .count()
    }

    pub fn debug_ui_pass_item_count(&self) -> usize {
        self.render_items
            .iter()
            .filter(|item| matches!(item.render_pass, RenderPass::UIPass))
            .count()
            .max(self.debug_last_ui_draw_items)
    }

    pub fn debug_last_fow_filtered(&self) -> usize {
        self.debug_last_fow_filtered
    }

    pub fn debug_last_frustum_culled(&self) -> usize {
        self.debug_last_frustum_culled
    }

    pub fn debug_last_present_ms(&self) -> f32 {
        self.debug_last_present_ms
    }

    pub fn debug_last_collect_ms(&self) -> f32 {
        self.debug_last_collect_ms
    }

    pub fn debug_last_terrain_ms(&self) -> f32 {
        self.debug_last_terrain_ms
    }

    pub fn debug_last_forward_ms(&self) -> f32 {
        self.debug_last_forward_ms
    }

    /// Acquisition may precede pose selection on the retained Metal path.
    #[cfg(all(target_os = "macos", feature = "game_client"))]
    pub(crate) fn include_drawable_wait(&mut self, wait: std::time::Duration) {
        let ms = wait.as_secs_f32() * 1000.;
        self.forward_pass.begin_frame_ms += ms;
        self.debug_last_forward_ms += ms;
        self.debug_last_present_ms += ms;
    }

    /// Wall times including surface backpressure. Finish includes encoding,
    /// overlays, queue submission and presentation, not GPU timestamp queries.
    pub fn debug_frame_phases_ms(&self) -> (f32, f32) {
        (self.forward_pass.begin_frame_ms, self.forward_pass.finish_frame_ms)
    }

    pub fn debug_last_model_missing(&self) -> usize {
        self.debug_last_model_missing
    }

    pub fn debug_last_deferred_model_loads(&self) -> usize {
        self.debug_last_deferred_model_loads
    }

    pub fn debug_last_deferred_model_load_budget(&self) -> usize {
        self.debug_last_deferred_model_load_budget
    }

    pub fn debug_last_model_budget_skips(&self) -> usize {
        self.debug_last_model_budget_skips
    }

    pub fn debug_last_zero_mesh_models(&self) -> usize {
        self.debug_last_zero_mesh_models
    }

    pub fn debug_last_missing_model_samples(&self) -> &[String] {
        &self.debug_last_missing_model_samples
    }

    pub fn prewarm_textures_blocking<I, S>(
        &mut self,
        texture_names: I,
    ) -> Result<TexturePrewarmStats>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        self.forward_pass.prewarm_textures_blocking(texture_names)
    }

    pub fn debug_forward_renderer_stats(&self) -> (u32, u32, u32) {
        let stats = self.forward_pass.renderer.stats();
        (
            stats.draw_calls,
            stats.meshes_rendered,
            stats.triangles_rendered,
        )
    }

    pub(super) fn render_pass_for_material(material: &W3DMaterial) -> RenderPass {
        match material.blend_mode {
            crate::assets::models::BlendMode::Opaque => {
                if material.opacity < 0.999 {
                    RenderPass::ForwardTransparent
                } else {
                    RenderPass::ForwardOpaque
                }
            }
            crate::assets::models::BlendMode::Alpha
            | crate::assets::models::BlendMode::Additive
            | crate::assets::models::BlendMode::Modulate => RenderPass::ForwardTransparent,
        }
    }

    pub(super) fn compare_render_items(a: &RenderItem, b: &RenderItem) -> std::cmp::Ordering {
        let pass_cmp = (a.render_pass as u32).cmp(&(b.render_pass as u32));
        if pass_cmp != std::cmp::Ordering::Equal {
            return pass_cmp;
        }

        if a.render_pass == RenderPass::ForwardTransparent {
            let distance_cmp = b
                .distance
                .partial_cmp(&a.distance)
                .unwrap_or(std::cmp::Ordering::Equal);
            if distance_cmp != std::cmp::Ordering::Equal {
                return distance_cmp;
            }
            let material_cmp = a.material_key.cmp(&b.material_key);
            if material_cmp != std::cmp::Ordering::Equal {
                return material_cmp;
            }
            return a
                .object_id
                .cmp(&b.object_id)
                .then_with(|| a.model_name.cmp(&b.model_name))
                .then_with(|| a.mesh_index.cmp(&b.mesh_index));
        }

        let material_cmp = a.material_key.cmp(&b.material_key);
        if material_cmp != std::cmp::Ordering::Equal {
            return material_cmp;
        }

        a.distance
            .partial_cmp(&b.distance)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.object_id.cmp(&b.object_id))
            .then_with(|| a.model_name.cmp(&b.model_name))
            .then_with(|| a.mesh_index.cmp(&b.mesh_index))
    }

    pub(super) fn paint_minimap_circle(
        texture: &mut [u8],
        width: u32,
        height: u32,
        center_x: i32,
        center_y: i32,
        radius: i32,
        tint_rgb: [u8; 3],
        blend: f32,
    ) {
        if radius <= 0 {
            return;
        }

        let blend = blend.clamp(0.0, 1.0);
        let px_width = width as i32;
        let px_height = height as i32;
        let radius_sq = radius * radius;

        for oy in -radius..=radius {
            for ox in -radius..=radius {
                if ox * ox + oy * oy > radius_sq {
                    continue;
                }

                let x = center_x + ox;
                let y = center_y + oy;
                if x < 0 || y < 0 || x >= px_width || y >= px_height {
                    continue;
                }

                let base = ((y as u32 * width + x as u32) * 4) as usize;
                texture[base] = (texture[base] as f32 * (1.0 - blend) + tint_rgb[0] as f32 * blend)
                    .clamp(0.0, 255.0) as u8;
                texture[base + 1] = (texture[base + 1] as f32 * (1.0 - blend)
                    + tint_rgb[1] as f32 * blend)
                    .clamp(0.0, 255.0) as u8;
                texture[base + 2] = (texture[base + 2] as f32 * (1.0 - blend)
                    + tint_rgb[2] as f32 * blend)
                    .clamp(0.0, 255.0) as u8;
                texture[base + 3] = 255;
            }
        }
    }
}
