impl W3DModelDraw {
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

    fn release_template_shadow(&mut self) {
        if let Some(owner_id) = self.owner_id
            && let Some(visual_hooks) = self.visual_hook_port() {
                visual_hooks.release_unit_shadow(owner_id);
            }
        self.shadow_allocated = false;
    }
}
