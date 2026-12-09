/// C++ `enableShadowRender(!hidden)` combined with Options `m_shadowEnabled`.
fn shadow_should_render(hidden: bool, shadow_enabled: bool) -> bool {
    !hidden && shadow_enabled
}

impl W3DModelDraw {
    fn sync_shadow_render_flags(&self) {
        let Some(owner_id) = self.owner_id else {
            return;
        };
        let Some(visual_hooks) = self.visual_hook_port() else {
            return;
        };
        visual_hooks.set_terrain_shadow_enabled(
            owner_id,
            shadow_should_render(self.hidden, self.shadow_enabled),
        );
    }

    fn apply_hidden_shadow_and_decal(&mut self, hidden: bool) {
        // C++ setHidden: enableShadowRender(!hidden) on m_shadow and m_terrainDecal,
        // cap tracks, stop particles. Keep Options `shadow_enabled` independent of hide.
        if self.hidden != hidden {
            self.hidden = hidden;
            self.do_start_or_stop_particle_sys();
            if hidden {
                self.cap_terrain_track();
            }
        }
        if self.terrain_decal != TerrainDecalType::None {
            self.apply_terrain_decal(self.terrain_decal);
        }
        // Decal render is !hidden. Blob render is !hidden && options, and shroud stays.
        let Some(owner_id) = self.owner_id else {
            return;
        };
        let Some(visual_hooks) = self.visual_hook_port() else {
            return;
        };
        visual_hooks.set_terrain_shadow_enabled(owner_id, !self.hidden);
        visual_hooks.set_terrain_blob_render(owner_id, !self.hidden && self.shadow_enabled);
    }

    fn apply_shadows_enabled(&mut self, enable: bool) {
        // C++ setShadowsEnabled only toggles m_shadow, including while a ring exists.
        self.shadow_enabled = enable;
        let Some(owner_id) = self.owner_id else {
            return;
        };
        let Some(visual_hooks) = self.visual_hook_port() else {
            return;
        };
        visual_hooks.set_terrain_blob_render(owner_id, enable && !self.hidden);
    }

    /// C++ `W3DProjectedShadowManager::addDecal` / `addShadow`
    /// (`W3DProjectedShadow.cpp:1638-1649`, `:1763-1841`):
    /// when `m_sizeX`/`m_sizeY` is zero (or for `SHADOW_PROJECTION`, which
    /// derives its footprint from the render object), fall back to
    /// `robj->Get_Obj_Space_Bounding_Box(box).Extent * 2.0`, then to the
    /// object's `GeometryInfo` half-extents (`width * 2`, `depth * 2`).
    fn resolve_projected_decal_size(
        &self,
        shadow_type: u32,
        template_size_x: Real,
        template_size_y: Real,
        geometry: &crate::common::types::GeometryInfo,
    ) -> (Real, Real) {
        const SHADOW_PROJECTION: u32 = 0x0000_0004;
        let is_projection = shadow_type == SHADOW_PROJECTION;
        let mut size_x = if is_projection { 0.0 } else { template_size_x };
        let mut size_y = if is_projection { 0.0 } else { template_size_y };
        if size_x > 0.0 && size_y > 0.0 {
            return (size_x, size_y);
        }

        let scale = self
            .with_owner_drawable(|drawable| drawable.get_instance_scale())
            .filter(|s| s.is_finite() && *s > 0.0)
            .unwrap_or(1.0);
        let robj_extent = self
            .current_state()
            .map(|state| state.model_name.as_str().to_owned())
            .filter(|name| !name.is_empty())
            .and_then(|model| {
                self.visual_hook_port()
                    .and_then(|hooks| hooks.lookup_model_obj_bounds(&model))
            })
            .map(|(_, extent)| (extent[0].abs() * scale, extent[1].abs() * scale));

        let (fallback_x, fallback_y) = match robj_extent {
            Some((ex, ey)) if ex > 0.0 || ey > 0.0 => (
                if ex > 0.0 {
                    ex * 2.0
                } else {
                    geometry.shape.width.abs() * 2.0
                },
                if ey > 0.0 {
                    ey * 2.0
                } else {
                    geometry.shape.depth.abs() * 2.0
                },
            ),
            _ => (
                geometry.shape.width.abs() * 2.0,
                geometry.shape.depth.abs() * 2.0,
            ),
        };

        if size_x <= 0.0 {
            size_x = if fallback_x > 0.0 {
                fallback_x
            } else {
                template_size_x
            };
        }
        if size_y <= 0.0 {
            size_y = if fallback_y > 0.0 {
                fallback_y
            } else {
                template_size_y
            };
        }
        (size_x, size_y)
    }

    fn allocate_template_shadow(&mut self) {
        // C++ allocateShadows addShadow even when m_terrainDecal is a ring.
        if self.shadow_allocated {
            return;
        }
        let Some(owner_id) = self.owner_id else {
            return;
        };
        // C++ allocateShadows requires m_renderObject. Empty model name is null.
        if self
            .current_state()
            .is_none_or(|state| state.model_name.as_str().is_empty())
        {
            return;
        }

        let Some(visual_hooks) = self.visual_hook_port() else {
            return;
        };
        let Some(object) = TheGameLogic::find_object_by_id(owner_id) else {
            return;
        };
        let Ok(obj) = object.read() else {
            return;
        };
        let tmpl = obj.get_template();
        let shadow_type = tmpl.as_ref().get_shadow_type_bits();
        if shadow_type == 0 {
            return;
        }
        let position = *obj.get_position();
        let mut texture_name = tmpl.as_ref().get_shadow_texture_name().to_string();
        // C++ `addShadow`: an empty `m_ShadowName` on `SHADOW_PROJECTION` uses
        // `robj->Get_Name()`. Decal shadows stay empty so the client can
        // substitute `shadow.tga`.
        const SHADOW_PROJECTION: u32 = 0x0000_0004;
        if shadow_type == SHADOW_PROJECTION && texture_name.is_empty() {
            if let Some(state) = self.current_state() {
                texture_name = state.model_name.as_str().to_string();
            }
        }
        let (size_x, size_y) = self.resolve_projected_decal_size(
            shadow_type,
            tmpl.as_ref().get_shadow_size_x(),
            tmpl.as_ref().get_shadow_size_y(),
            obj.get_geometry_info(),
        );
        let layer_height =
            visual_hooks.projected_decal_layer_height(position.x, position.y, obj.get_layer());
        visual_hooks.add_unit_shadow(&TerrainDecalDesc {
            object_id: owner_id,
            texture_name,
            size_x,
            size_y,
            opacity: 1.0,
            offset_x: tmpl.as_ref().get_shadow_offset_x(),
            offset_y: tmpl.as_ref().get_shadow_offset_y(),
            position,
            angle: obj.get_orientation(),
            hidden: self.hidden,
            shrouded: self.fully_obscured_by_shroud,
            shadow_enabled: self.shadow_enabled,
            is_unit_blob: true,
            shadow_type,
            layer_height,
        });
        self.shadow_allocated = true;
    }

    fn release_template_shadow(&mut self) {
        if let Some(owner_id) = self.owner_id {
            if let Some(visual_hooks) = self.visual_hook_port() {
                visual_hooks.release_unit_shadow(owner_id);
            }
        }
        self.shadow_allocated = false;
    }
}
