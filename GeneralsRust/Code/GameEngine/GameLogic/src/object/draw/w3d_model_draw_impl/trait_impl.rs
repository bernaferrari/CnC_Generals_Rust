impl Module for W3DModelDraw {
    fn validate_initialization(&self) -> Result<(), String> {
        self.model_data()
            .map(|_| ())
            .ok_or_else(|| "incompatible W3DModelDraw definition".into())
    }

    fn draw_module_cast_token(&self) -> Option<&'static dyn Any> {
        crate::object::draw::draw_module_cast_token::<Self>()
    }

    fn on_drawable_bound_to_object(&mut self) {
        self.seed_hex_color_from_owner();
        let Some(default_state) = self.model_data().map(|data| data.default_state) else {return};
        if default_state >= 0 {
            self.set_model_state(default_state as usize);
        } else if let Some(state_index) = self.find_best_state_index(&ModelConditionFlags::empty())
        {
            self.set_model_state(state_index);
        }
    }

    fn on_delete(&mut self) {
        self.stop_client_particle_systems();
        self.unbind_terrain_track();
        self.release_template_shadow();
        if let Some(owner_id) = self.owner_id
            && let Some(visual_hooks) = self.visual_hook_port() {
                visual_hooks.release_terrain_decal(owner_id);
            }
    }

    fn preload_assets(&mut self, _time_of_day: TimeOfDay) {
        // C++ `ModelConditionInfo::preloadAssets` only calls
        // `preloadModelAssets(m_modelName)` for `m_conditionStates`.
        // `timeOfDay` and the drawable scale are unused. Transition states
        // and animation names are not preloaded.
        let Some(data) = self.model_data() else {return};
        let models: Vec<_> = data.condition_states.iter()
            .map(|state| state.model_name.clone())
            .collect();
        drop(data);
        for model in models {
            if let Some(visual_hooks) = self.visual_hook_port() {
                visual_hooks.preload_draw_asset(model.as_str());
            }
        }
    }

    fn get_module_name_key(&self) -> NameKeyType {
        NameKeyGenerator::name_to_key("W3DModelDraw")
    }

    fn get_module_name_key_with_namespace(
        &self,
        keys: &mut game_engine::common::name_key_generator::NameKeyNamespace,
    ) -> NameKeyType {
        keys.name_to_key("W3DModelDraw")
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.data.read().get_module_tag_name_key()
    }

    fn get_module_data(&self) -> ModuleDataRead<'_> {
        ModuleDataRead::shared(&self.data)
    }
}

impl DrawModule for W3DModelDraw {
    fn bind_owner_id(&mut self, owner_id: ObjectID) {
        W3DModelDraw::bind_owner_id(self, owner_id);
    }

    fn set_animation_loop_duration(&mut self, num_frames: u32) {
        W3DModelDraw::set_animation_loop_duration(self, num_frames);
    }

    fn set_animation_completion_time(&mut self, num_frames: u32) {
        W3DModelDraw::set_animation_completion_time(self, num_frames);
    }

    fn set_animation_frame(&mut self, frame: i32) {
        W3DModelDraw::set_animation_frame(self, frame);
    }

    fn show_sub_object(&mut self, name: &str, show: bool) {
        W3DModelDraw::show_sub_object(self, name, show);
    }

    fn update_sub_objects(&mut self) {
        W3DModelDraw::update_sub_objects(self);
    }

    fn fx_bone_name_for_shot(&self, weapon_slot: usize, barrel_index: i32) -> Option<String> {
        W3DModelDraw::fx_bone_name_for_shot(self, weapon_slot, barrel_index)
    }



    fn terrain_decal_attachment_query(&self) -> Option<AsciiString> {
        W3DModelDraw::terrain_decal_attachment_query(self)
    }



    fn on_drawable_bound_to_object_with_context(
        &mut self,
        binding: &DrawModuleBindingContext,
        drawable: &ModelDrawContext,
    ) -> bool {
        self.on_bound_with_context(binding, drawable);
        true
    }



    fn set_shadows_enabled(&mut self, enable: bool) {
        self.apply_shadows_enabled(enable);
    }

    fn release_shadows(&mut self) {
        self.release_template_shadow();
    }

    fn allocate_shadows(&mut self) {
        self.allocate_template_shadow();
    }

    fn set_terrain_decal(&mut self, decal_type: TerrainDecalType) {
        self.apply_terrain_decal(decal_type);
    }

    fn set_terrain_decal_size(&mut self, x: Real, y: Real) {
        // C++ `setTerrainDecalSize` / `setTerrainDecalOpacity` no-op when
        // `m_terrainDecal` is null. A released or never-created decal must not
        // receive a size or opacity that a later `setTerrainDecal` would replay.
        if self.terrain_decal == TerrainDecalType::None {
            return;
        }
        if let Some(owner_id) = self.owner_id
            && let Some(visual_hooks) = self.visual_hook_port() {
                visual_hooks.set_terrain_decal_size(owner_id, x, y);
            }
    }

    fn set_terrain_decal_opacity(&mut self, opacity: Real) {
        if self.terrain_decal == TerrainDecalType::None {
            return;
        }
        if let Some(owner_id) = self.owner_id
            && let Some(visual_hooks) = self.visual_hook_port() {
                visual_hooks.set_terrain_decal_opacity(owner_id, opacity);
            }
    }

    fn set_hidden(&mut self, hidden: bool) {
        self.apply_hidden_shadow_and_decal(hidden);
    }

    fn update_bones_for_client_particle_systems(&mut self) -> bool {
        W3DModelDraw::update_bones_for_client_particle_systems(self)
    }



    fn set_fully_obscured_by_shroud(&mut self, fully_obscured: bool) {
        if self.fully_obscured_by_shroud != fully_obscured {
            self.fully_obscured_by_shroud = fully_obscured;
            self.do_start_or_stop_particle_sys();
            if let Some(owner_id) = self.owner_id
                && let Some(visual_hooks) = self.visual_hook_port() {
                    visual_hooks.set_terrain_decal_shrouded(owner_id, fully_obscured);
                }
        }
    }

    fn is_visible(&self) -> bool {
        // C++ `m_renderObject && Is_Really_Visible()`. Shroud does not hide
        // the render object. No current model stands in for a null render object.
        if self.hidden {
            return false;
        }
        self.current_state()
            .is_some_and(|state| !state.model_name.as_str().is_empty())
    }

    fn react_to_transform_change(
        &mut self,
        _old_mtx: &Matrix3D,
        _old_pos: &Coord3D,
        _old_angle: Real,
    ) {
        self.update_terrain_track();
        self.sync_terrain_decal_pose();
    }

    fn react_to_geometry_change(&mut self) {
        // C++ W3DModelDraw declares reactToGeometryChange() as a no-op.
    }

    fn get_object_draw_interface(&self) -> Option<&dyn ObjectDrawInterface> {
        Some(self)
    }

    fn get_object_draw_interface_mut(&mut self) -> Option<&mut dyn ObjectDrawInterface> {
        Some(self)
    }
}

impl ObjectDrawInterface for W3DModelDraw {
    fn bind_receiving_terrain_track(
        &mut self,
        bind: &mut dyn FnMut(&str) -> Option<generals_presentation::draw::NativeTerrainTrackBinding>,
    ) -> bool {
        W3DModelDraw::bind_receiving_terrain_track(self, |texture| bind(texture))
    }

    fn receiving_terrain_track(
        &self,
    ) -> Option<&generals_presentation::draw::NativeTerrainTrackBinding> {
        W3DModelDraw::receiving_terrain_track(self)
    }

    fn receiving_track_obscured_by_shroud(&self) -> bool {
        W3DModelDraw::track_obscured_by_shroud(self)
    }

    fn bind_native_owner(&mut self, owner_id: ObjectID, indicator_rgb: [u8; 3]) {
        self.owner_id = Some(owner_id);
        self.hex_color = packed_indicator_hex(crate::common::Color::rgb(
            indicator_rgb[0],
            indicator_rgb[1],
            indicator_rgb[2],
        ));
    }
    fn native_state_particle_count(&self) -> usize {
        W3DModelDraw::native_state_particle_count(self)
    }
    fn set_native_particle_visibility(
        &mut self,
        hidden: bool,
        fully_obscured: bool,
        receiver: &mut dyn ClientParticleStateRuntime,
    ) {
        W3DModelDraw::set_native_particle_visibility(self, hidden, fully_obscured, receiver);
    }
    fn retire_native_state_particles(&mut self, receiver: &mut dyn ClientParticleStateRuntime) {
        W3DModelDraw::retire_native_state_particles(self, receiver);
    }

    fn prepare_state_particles_with_receiver(
        &mut self,
        context: &NativeStateParticleContext,
        receiver: &mut dyn ClientParticleStateRuntime,
    ) -> Result<NativeStateParticlePreparation, String> {
        W3DModelDraw::prepare_state_particles_with_receiver(self, context, receiver)
    }

    fn update_particle_bones_with_receiver(
        &mut self,
        receiver: &mut dyn ClientParticleBoneRuntime,
    ) -> bool {
        W3DModelDraw::update_particle_bones_with_receiver(self, receiver)
    }



















}
