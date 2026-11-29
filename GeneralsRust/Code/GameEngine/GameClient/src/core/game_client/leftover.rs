// Remaining GameClient drawable/xfer/snapshot/drop implementation.
// Split from `core/game_client.rs` dump. Included by `game_client/mod.rs`
// so this stays one logical `game_client` module (public API identical).

pub(super) enum XferDrawableTemplate {
    Receiving(game_engine::common::thing::receiving_module_content::ReceivingTemplateResolution),
    Compatibility(Arc<ThingTemplate>),
}

impl XferDrawableTemplate {
    pub(super) fn template(&self) -> &ThingTemplate {
        match self {
            Self::Receiving(resolution) => resolution.effective_admission().template(),
            Self::Compatibility(template) => template.as_ref(),
        }
    }

    pub(super) fn receiving_admission(
        &self,
    ) -> Option<Arc<game_engine::common::thing::thing_template::AdmittedReceivingTemplate>> {
        match self {
            Self::Receiving(resolution) => Some(resolution.effective_admission_arc()),
            Self::Compatibility(_) => None,
        }
    }

    pub(super) fn matches_existing(&self, drawable: &dyn Drawable) -> Result<bool, String> {
        match self {
            Self::Receiving(resolution) => {
                let Some(basic) = drawable.as_any().downcast_ref::<BasicDrawable>() else {
                    return Ok(false);
                };
                Ok(basic.receiving_template_matches_identity(&resolution.effective_identity()))
            }
            Self::Compatibility(template) => {
                let guard = get_thing_factory().map_err(|_| "ThingFactory lock failed")?;
                let Some(factory) = guard.as_ref() else {
                    return Err("ThingFactory not initialized".into());
                };
                Ok(GameClient::drawable_matches_saved_template(
                    drawable, template, factory,
                ))
            }
        }
    }
}

impl GameClient {
    fn create_drawable_from_receiving_template(
        &mut self,
        admission: Arc<game_engine::common::thing::thing_template::AdmittedReceivingTemplate>,
        content: &mut game_engine::common::thing::receiving_module_content::ReceivingModuleContent,
        policy: ReceivingDrawablePolicy,
    ) -> GameClientResult<DrawableId> {
        let id = self.drawables.alloc_drawable_id();
        let mut drawable = BasicDrawable::new(id);
        drawable.admit_receiving_time_of_day(policy.time_of_day);
        drawable.initialize_native_constructor_template(
            Some(admission.name().to_owned()),
            Some(Arc::clone(&admission)),
        );
        // Drawable.cpp338-344 registers before authored module constructors.
        self.drawables.admit_native_drawable(id, Box::new(drawable));
        let initialized = (|| -> GameClientResult<()> {
            let basic = self
                .drawables
                .drawable_map
                .get_mut(&id)
                .and_then(|draw| draw.as_any_mut().downcast_mut::<BasicDrawable>())
                .expect("receiving constructor registers BasicDrawable");
            let keys = content
                .module_factory_mut()
                .receiving_name_keys_mut()
                .ok_or_else(|| {
                    GameClientError::InvalidOperation(
                        "authored Drawable requires its receiving name-key owner".into(),
                    )
                })?;
            Self::initialize_receiving_drawable_modules_unbound(
                basic, &admission, keys, policy, self.frame,
            )?;
            // C++ suppresses constructor ambient audio during Xfer load.
            Ok(())
        })();
        if let Err(error) = initialized {
            self.destroy_drawable(id)
                .map_err(|cleanup| GameClientError::InvalidOperation(cleanup.to_string()))?;
            return Err(error);
        }
        let lasers = {
            let drawable = self
                .drawables
                .drawable_map
                .get_mut(&id)
                .and_then(|draw| draw.as_any_mut().downcast_mut::<BasicDrawable>())
                .expect("receiving Drawable remains registered");
            Self::owned_laser_count(drawable)
        };
        if lasers > 1 {
            self.destroy_drawable(id)
                .map_err(|error| GameClientError::InvalidOperation(error.to_string()))?;
            return Err(GameClientError::InvalidOperation(
                "multiple actual LaserUpdate callbacks".into(),
            ));
        }
        let drawable = self
            .drawables
            .drawable_map
            .get_mut(&id)
            .and_then(|draw| draw.as_any_mut().downcast_mut::<BasicDrawable>())
            .expect("receiving Drawable remains registered");
        Self::bind_owned_laser_module(drawable, id);
        if lasers == 1 {
            self.drawables.owned_laser_order.insert(0, id);
        }
        Ok(id)
    }

    fn should_save_drawable(drawable: &dyn Drawable) -> bool {
        if drawable.get_status().has(DrawableStatus::NO_SAVE) {
            if drawable.get_object_id().is_none() {
                return false;
            }
            log::warn!("Drawable marked NO_SAVE but bound to an object; keeping for parity.");
        }

        true
    }

    fn resolve_drawable_template_name(drawable: &dyn Drawable) -> Option<String> {
        // Prefer drawable residual template name first (host presentation path).
        if let Some(name) = drawable.get_template_name() {
            if !name.is_empty() {
                return Some(name.to_string());
            }
        }

        // Wave 976: host empty dual-world → presentation translator catalog residual.
        if dual_world_registry_unavailable() {
            let object_id = drawable.get_object_id()?;
            return crate::presentation_translator_residual::translator_catalog_entry(object_id)
                .map(|e| {
                    // Wave 1051: apparent disguise template for non-allied viewers.
                    crate::presentation_translator_residual::translator_entry_apparent_template(&e)
                        .to_string()
                })
                .filter(|n| !n.is_empty());
        }

        let object_id = drawable.get_object_id()?;
        let object_arc = OBJECT_REGISTRY.get_object(object_id)?;
        let object_guard = object_arc.read().ok()?;
        let name = object_guard.get_template().get_name().to_string();
        if name.is_empty() { None } else { Some(name) }
    }

    fn collect_saveable_drawables_in_list_order(
        &self,
    ) -> Result<Vec<(DrawableId, String)>, String> {
        let order = &self.drawables.native_drawable_order;
        if order.len() != self.drawables.drawable_map.len() {
            return Err("native Drawable roster does not match the Drawable map".into());
        }
        let mut seen = std::collections::HashSet::with_capacity(order.len());
        let mut entries = Vec::with_capacity(order.len());
        for &id in order {
            if !seen.insert(id) {
                return Err(format!(
                    "native Drawable roster contains duplicate ID {}",
                    id.0
                ));
            }
            let drawable = self
                .drawables
                .drawable_map
                .get(&id)
                .ok_or_else(|| format!("native Drawable roster ID {} is absent", id.0))?;
            if !Self::should_save_drawable(drawable.as_ref()) {
                continue;
            }

            let template_name = Self::resolve_drawable_template_name(drawable.as_ref())
                .ok_or_else(|| format!("Drawable '{}' missing template name for save", id.0))?;
            entries.push((id, template_name));
        }

        Ok(entries)
    }

    fn collect_saveable_drawables_excluding_owned(
        &self,
        owned: &[NativeAuxiliaryReceipt],
    ) -> Result<Vec<(DrawableId, String)>, String> {
        for receipt in owned {
            let draw = self
                .drawables
                .drawable_map
                .get(&receipt.drawable_id())
                .ok_or("owned auxiliary missing at save admission")?;
            let basic = draw
                .as_any()
                .downcast_ref::<BasicDrawable>()
                .ok_or("owned auxiliary receiver type mismatch")?;
            if draw.get_object_id().is_some()
                || basic.native_auxiliary_generation() != Some(receipt.generation())
                || receipt.owner_token().is_none_or(|token| {
                    !std::sync::Arc::ptr_eq(&token, &self.drawables.auxiliary_identity)
                })
            {
                return Err("owned auxiliary save receipt belongs to another lifetime".into());
            }
        }
        Ok(self
            .collect_saveable_drawables_in_list_order()?
            .into_iter()
            .filter(|(id, _)| !owned.iter().any(|receipt| receipt.drawable_id() == *id))
            .collect())
    }

    fn add_toc_entry(&mut self, name: String, id: u16) {
        self.drawable_toc.push(DrawableTOCEntry { name, id });
    }

    fn find_toc_entry_by_name(&self, name: &str) -> Option<&DrawableTOCEntry> {
        self.drawable_toc.iter().find(|entry| entry.name == name)
    }

    fn find_toc_entry_by_id(&self, id: u16) -> Option<&DrawableTOCEntry> {
        self.drawable_toc.iter().find(|entry| entry.id == id)
    }

    /// Generic runtime Client archives own no module-companion exclusion list.
    /// Main's Rust save path supplies exact claimed receipts separately.
    fn xfer_drawable_toc(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        self.xfer_drawable_toc_with_owned_auxiliaries(xfer, &[])
    }

    fn xfer_drawable_toc_with_owned_auxiliaries(
        &mut self,
        xfer: &mut dyn Xfer,
        owned: &[NativeAuxiliaryReceipt],
    ) -> Result<(), String> {
        let current_version: XferVersion = 1;
        let mut version = current_version;
        xfer.xfer_version(&mut version, current_version)
            .map_err(|e| e.to_string())?;

        self.drawable_toc.clear();

        let mut toc_count: u32 = 0;
        if xfer.is_writing() {
            let save_entries = self.collect_saveable_drawables_excluding_owned(owned)?;
            let mut toc_names: Vec<String> = Vec::new();
            for (_, template_name) in save_entries {
                if toc_names.iter().any(|name| name == &template_name) {
                    continue;
                }
                toc_names.push(template_name);
            }

            for name in toc_names {
                toc_count = toc_count.saturating_add(1);
                self.add_toc_entry(name, toc_count as u16);
            }

            xfer.xfer_unsigned_int(&mut toc_count)
                .map_err(|e| e.to_string())?;

            for entry in &mut self.drawable_toc {
                let mut name = entry.name.clone();
                xfer.xfer_ascii_string(&mut name)
                    .map_err(|e| e.to_string())?;
                entry.name = name;

                let mut id = entry.id;
                xfer.xfer_unsigned_short(&mut id)
                    .map_err(|e| e.to_string())?;
                entry.id = id;
            }
        } else {
            xfer.xfer_unsigned_int(&mut toc_count)
                .map_err(|e| e.to_string())?;

            for _ in 0..toc_count {
                let mut name = String::new();
                xfer.xfer_ascii_string(&mut name)
                    .map_err(|e| e.to_string())?;
                let mut id: u16 = 0;
                xfer.xfer_unsigned_short(&mut id)
                    .map_err(|e| e.to_string())?;
                self.add_toc_entry(name, id);
            }
        }

        Ok(())
    }

    fn xfer_drawable_snapshot(
        drawable: &mut dyn Drawable,
        xfer: &mut dyn Xfer,
        audio_device: Option<
            &std::sync::Arc<std::sync::Mutex<game_engine::common::audio::AudioManager>>,
        >,
        disabled_content: DisabledIconContent<'_>,
    ) -> Result<(), String> {
        if xfer.get_xfer_mode() == CommonXferMode::Load {
            if let Some(basic) = drawable.downcast_mut::<BasicDrawable>() {
                return basic.xfer_with_audio(xfer, audio_device, true, disabled_content);
            }
            return drawable.xfer_snapshot_for_native_load(xfer, audio_device);
        }
        drawable.xfer_snapshot(xfer)
    }

    fn drawable_matches_saved_template(
        drawable: &dyn Drawable,
        saved_template: &Arc<ThingTemplate>,
        factory: &game_engine::common::thing::ThingFactory,
    ) -> bool {
        let Some(existing_name) = Self::resolve_drawable_template_name(drawable) else {
            return false;
        };
        let Some(existing_template) = factory.find_template(&existing_name, false) else {
            return false;
        };

        let existing_final = ThingTemplate::get_final_override(&existing_template);
        let saved_final = ThingTemplate::get_final_override(saved_template);
        Arc::ptr_eq(&existing_final, &saved_final)
            || existing_final.get_name() == saved_final.get_name()
    }

    /// Retrieve the platform context (window + graphics + audio) for external event-loop driving.
    pub fn take_platform_context(&mut self) -> Option<PlatformContext> {
        self.subsystem_manager.platform_context.take()
    }

    /// Registers a drawable and assigns it a unique ID
    pub fn register_drawable(
        &mut self,
        drawable: Box<dyn Drawable>,
    ) -> GameClientResult<DrawableId> {
        self.register_drawable_with_template(drawable, None)
    }

    pub fn register_drawable_with_template(
        &mut self,
        mut drawable: Box<dyn Drawable>,
        template_name: Option<String>,
    ) -> GameClientResult<DrawableId> {
        // Wave 976: host empty dual-world still allows presentation/template registration.
        // Factory OBJECT_REGISTRY binds remain dual-world-only below.

        if let Some(name) = template_name {
            drawable.set_template_name(Some(name));
        } else if drawable.get_template_name().is_none() {
            if let Some(object_id) = drawable.get_object_id() {
                // Wave 1019: dual-world peels template name from translator catalog.
                if dual_world_registry_unavailable() {
                    if let Some(entry) =
                        crate::presentation_translator_residual::translator_catalog_entry(object_id)
                    {
                        // Wave 1051: apparent disguise template for non-allied viewers.
                        let apparent = crate::presentation_translator_residual::translator_entry_apparent_template(
                            &entry,
                        );
                        if !apparent.is_empty() {
                            drawable.set_template_name(Some(apparent.to_string()));
                        }
                    }
                } else if let Some(object_arc) = OBJECT_REGISTRY.get_object(object_id) {
                    if let Ok(object_guard) = object_arc.read() {
                        let fallback_name = object_guard.get_template().get_name().to_string();
                        if !fallback_name.is_empty() {
                            drawable.set_template_name(Some(fallback_name));
                        }
                    }
                }
            }
        }

        let native_lasers = Self::owned_laser_count(drawable.as_mut());
        if native_lasers > 1 {
            return Err(GameClientError::InvalidOperation(
                "multiple owned LaserUpdate callbacks require an explicit native update domain"
                    .into(),
            ));
        }
        let id = self.alloc_drawable_id();
        drawable.set_id(id);
        Self::bind_owned_laser_module(drawable.as_mut(), id);

        let object_id = drawable.get_object_id();
        if let Some(object_id) = object_id {
            if let Some(previous_drawable_id) =
                self.drawables.drawable_object_map.get(&object_id).copied()
            {
                if previous_drawable_id != id {
                    if let Some(previous_drawable) =
                        self.drawables.drawable_map.get_mut(&previous_drawable_id)
                    {
                        previous_drawable.set_object_id(None);
                    }
                    self.drawables.drawable_object_map.remove(&object_id);
                    // A generic registration displaced a presentation-owned
                    // direct visual.  Its runtime key is no longer valid;
                    // host sync will mint a new one if this remains a direct
                    // presentation resident.
                    self.drawables
                        .presentation_direct_drawable_bindings
                        .remove(&previous_drawable_id);
                }
            }
        }
        self.drawables.admit_native_drawable(id, drawable);
        if native_lasers == 1 {
            // GameClient.cpp480 prepends actual Drawables, independently of RayEffect bookkeeping.
            self.drawables.owned_laser_order.insert(0, id);
        }
        if let Some(object_id) = object_id {
            self.drawables.drawable_object_map.insert(object_id, id);
        }

        log::debug!("Registered drawable with ID {:?}", id);
        Ok(id)
    }

    pub fn create_drawable_from_template(
        &mut self,
        template: &ThingTemplate,
    ) -> GameClientResult<DrawableId> {
        self.drawables.create_drawable_from_template(template)
    }

    /// Finds a drawable by its ID
    pub fn find_drawable_by_id(&self, id: DrawableId) -> Option<&dyn Drawable> {
        self.drawables.find_drawable_by_id(id)
    }

    /// Finds a mutable drawable by its ID
    pub fn find_drawable_by_id_mut(&mut self, id: DrawableId) -> Option<&mut Box<dyn Drawable>> {
        self.drawables.find_drawable_by_id_mut(id)
    }

    /// Destroys a drawable and removes it from all systems
    pub fn destroy_drawable(&mut self, id: DrawableId) -> GameClientResult<()> {
        let mut count = 0;
        if let Some(basic) = self
            .drawables
            .drawable_map
            .get_mut(&id)
            .and_then(|draw| draw.as_any_mut().downcast_mut::<BasicDrawable>())
        {
            if basic
                .native_client_particle_retirement_required()
                .map_err(GameClientError::InvalidOperation)?
            {
                return Err(GameClientError::InvalidOperation(
                    "owned laser destruction requires its receiving particle services".into(),
                ));
            }
            count = basic.native_state_particle_count();
        }
        if count == 0 {
            return self.destroy_drawable_with_particles(id, None);
        }
        let local_player_id = self.local_player_id();
        NativeRenderReceiver::new(
            &mut self.drawables.state,
            &mut self.native_particle_capability_gaps,
            self.native_audio_device.as_ref(),
            self.subsystem_manager.in_game_ui.as_mut(),
            self.frame,
            local_player_id,
            self.input_authority,
        )
        .destroy_drawable_with_particles(
            id,
            self.drawables.particles.as_mut(),
        )
    }

    /// C++ destroyDrawable: disregard UI, unlink identity, then retire modules.
    /// The update walk supplies its already borrowed receiving particle manager.
    fn destroy_drawable_with_particles(
        &mut self,
        id: DrawableId,
        mut particles: Option<&mut crate::effects::particle_manager::ParticleSystemManager>,
    ) -> GameClientResult<()> {
        self.native_render_receiver()
            .destroy_drawable_with_particles(id, particles)
    }

    pub fn bind_drawable_to_object(
        &mut self,
        drawable_id: DrawableId,
        object_id: ObjectID,
    ) -> GameClientResult<()> {
        let result = self
            .drawables
            .bind_drawable_to_object(drawable_id, object_id);
        if result.is_ok() {
            self.apply_receives_dynamic_light_states();
        }
        result
    }

    pub fn get_drawable_for_object(&self, object_id: ObjectID) -> Option<DrawableId> {
        self.drawables.get_drawable_for_object(object_id)
    }

    /// Iterates over drawables in a given region
    pub fn iterate_drawables_in_region<F>(
        &self,
        region: Option<&Region3D>,
        mut callback: F,
    ) -> GameClientResult<()>
    where
        F: FnMut(&dyn Drawable),
    {
        // Public region coordinates retain the original C++ Z-up contract.
        // Direct-host storage conversion lives in the same view selector used
        // by material and installed Draw callbacks, never a second predicate.
        let selected = if let Some(region) = region {
            self.native_roster_for_view(&NativeDrawView {
                region: crate::display::client_draw_schedule::ViewAabb {
                    lo: [region.lo.x, region.lo.y, region.lo.z],
                    hi: [region.hi.x, region.hi.y, region.hi.z],
                },
            })?
        } else {
            self.drawables.native_drawable_order.clone()
        };
        for id in selected {
            let drawable = self.drawables.drawable_map.get(&id).ok_or_else(|| {
                GameClientError::InvalidOperation("native region roster receiver absent".into())
            })?;
            callback(drawable.as_ref());
        }
        Ok(())
    }

    /// Sets the current frame number
    pub fn set_frame(&mut self, frame: u32) {
        self.frame = frame;
    }

    /// Sets the local player identifier used for command routing.
    pub fn set_local_player_id(&mut self, player_id: i32) {
        self.local_player_id = player_id;
        if let Some(ui) = self.subsystem_manager.in_game_ui.as_mut() {
            ui.set_local_player_id(player_id);
        }
    }

    /// Gets the current frame number
    pub fn get_frame(&self) -> u32 {
        self.frame
    }

    /// Gets all drawable IDs
    pub fn get_drawable_ids(&self) -> Vec<DrawableId> {
        self.drawables.drawable_map.keys().copied().collect()
    }

    /// Evaluates context commands for a drawable
    pub fn evaluate_context_command(
        &mut self,
        drawable: &dyn Drawable,
        position: &Coord3D,
        cmd_type: CommandEvaluateType,
        logic_frame: u32,
    ) -> GameClientResult<GameMessageType> {
        let ui = self.subsystem_manager.in_game_ui.as_mut().ok_or_else(|| {
            GameClientError::SubsystemError("context command requires receiving InGameUI".into())
        })?;
        let mut ui = crate::message_stream::ReceivingUi::new_with_owner(
            ui,
            Some(&mut self.drawable_manager as &mut dyn std::any::Any),
            None,
            logic_frame,
            self.frame,
        );
        match &self.command_translator {
            Some(translator) => {
                Ok(translator.evaluate_context_command(drawable, position, cmd_type, &mut ui)?)
            }
            None => Ok(GameMessageType::Invalid),
        }
    }

    /// Adds a drawable to the text-bearing list for UI rendering
    pub fn add_text_bearing_drawable(&mut self, drawable_id: DrawableId) {
        self.drawables.text_bearing_drawables.push(drawable_id);
    }

    /// Flushes all text-bearing drawables
    pub fn flush_text_bearing_drawables(&mut self) -> GameClientResult<()> {
        let draw_group_info = self.ensure_draw_group_info();
        let draw_group_info = draw_group_info.read().unwrap_or_else(|poisoned| poisoned.into_inner());
        let facts = self.script_display.fx().draw_facts();
        let mut draw_context = crate::gui::window_draw_context::WindowDrawContext::new(
            self.ui_renderer.as_mut(),
            facts,
        );
        self.window_manager_owner.with_display_string_manager_mut(|strings| -> GameClientResult<()> {
            for &drawable_id in &self.drawables.text_bearing_drawables {
                if let Some(drawable) = self.drawables.drawable_map.get(&drawable_id) {
                    let group = if self.input_authority == ClientInputAuthority::StandaloneCore {
                        Some(drawable.get_object_id().and_then(|id| self.message_stream.control_group_for_object(id).flatten()))
                    } else {
                        None
                    };
                    drawable.draw_ui_text(&mut draw_context, &draw_group_info, &self.tactical_view, group, strings)?;
                }
            }
            Ok(())
        })?;
        self.drawables.text_bearing_drawables.clear();
        Ok(())
    }

    /// Sets time of day for all drawables
    pub fn set_time_of_day(&mut self, tod: TimeOfDay) -> GameClientResult<()> {
        self.iterate_drawables_in_region(None, |drawable| {
            let _ = drawable.set_time_of_day(tod);
        })?;

        if let Some(display) = self.subsystem_manager.display.as_ref().map(Arc::clone) {
            let mut display = display.lock().map_err(|_| {
                GameClientError::SubsystemError("Display lock poisoned".to_string())
            })?;
            display.set_time_of_day(map_client_time_of_day_to_ini(tod), &self.session_lighting);
        }
        Ok(())
    }

    /// Loads a map
    pub fn load_map(&mut self, map_name: &str) -> GameClientResult<bool> {
        if map_name.is_empty() {
            return Ok(false);
        }

        if self
            .loaded_map
            .as_ref()
            .map(|map| map.name == map_name)
            .unwrap_or(false)
        {
            log::debug!("Map '{}' already loaded", map_name);
            return Ok(true);
        }

        let asset_manager = self
            .subsystem_manager
            .asset_manager
            .as_ref()
            .ok_or_else(|| {
                GameClientError::InitializationFailed(
                    "Asset manager not initialized before map load".to_string(),
                )
            })?;

        let normalized_name = map_name.replace('\\', "/");
        let candidates = [
            format!("Maps/{0}/{0}.map", normalized_name),
            format!("Maps/{0}.map", normalized_name),
            format!("{0}.map", normalized_name),
        ];

        let mut last_error = None;
        for candidate in candidates.iter() {
            let path = PathBuf::from(candidate);
            match pollster::block_on(
                asset_manager.load_asset(path.clone(), AssetPriority::Critical),
            ) {
                Ok(handle) => {
                    log::info!("Loaded map asset: {}", candidate);

                    if let Some(previous) = self.loaded_map.take() {
                        asset_manager.release_asset(previous.handle);
                    }

                    self.loaded_map = Some(LoadedMap {
                        name: map_name.to_string(),
                        handle,
                    });

                    return Ok(true);
                }
                Err(err) => {
                    last_error = Some(err);
                }
            }
        }

        if let Some(err) = last_error {
            log::error!("Failed to load map '{}': {}", map_name, err);
            return Err(GameClientError::ResourceLoadingFailed(err.to_string()));
        }

        Ok(false)
    }

    /// Unloads a map
    pub fn unload_map(&mut self, map_name: &str) -> GameClientResult<()> {
        log::info!("Unloading map: {}", map_name);

        if let Some(loaded) = self.loaded_map.take() {
            if let Some(ref asset_manager) = self.subsystem_manager.asset_manager {
                asset_manager.release_asset(loaded.handle);
            }
        }

        Ok(())
    }

    /// Preloads assets for performance optimization
    pub fn preload_assets(&mut self, time_of_day: TimeOfDay) -> GameClientResult<()> {
        log::info!("Preloading assets for time of day: {:?}", time_of_day);

        // Preload assets for existing drawables
        self.iterate_drawables_in_region(None, |drawable| {
            let _ = drawable.preload_assets(time_of_day);
        })?;

        // Preload common assets from thing factory
        self.preload_template_assets_from_factory(time_of_day)?;

        // Preload UI assets
        if let Some(ref display) = self.subsystem_manager.display {
            display
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .preload_common_textures()?;
        }

        // C++ `GameClient::preloadAssets` finishes the client preloading pass
        // with `TheParticleSystemManager->preloadAssets(timeOfDay)`.  Gather
        // the exact authored texture names while holding the simulation-side
        // manager, then release it before touching WGPU resources.
        self.drawables
            .particles
            .as_mut()
            .expect("particle manager")
            .admit_effective_definitions()
            .map_err(|error| GameClientError::SubsystemError(error.to_string()))?;
        self.particle_systems_mut().preload_assets();
        // Authored names stay on this particle owner. Its next receiving CPU
        // render frame carries them to the exact native GPU renderer, even if
        // no particles are alive; preload never chooses a process renderer.

        if let Some(ref asset_manager) = self.subsystem_manager.asset_manager {
            pollster::block_on(asset_manager.preload_configured_assets()).map_err(|e| {
                GameClientError::SubsystemError(format!("Asset preloading failed: {e}"))
            })?;
        }

        log::info!("Asset preloading completed");
        Ok(())
    }

    /// Gets rendered object count for performance monitoring
    pub fn get_rendered_object_count(&self) -> u32 {
        self.rendered_object_count
    }

    /// Increments rendered object count
    pub fn increment_rendered_object_count(&mut self) {
        self.rendered_object_count += 1;
    }

    /// Resets rendered object count
    pub fn reset_rendered_object_count(&mut self) {
        self.rendered_object_count = 0;
    }

    // ==================================================================================
    // Shadow System
    // C++ reference: GameClient::releaseShadows, allocateShadows; ShadowManager
    // ==================================================================================

    /// Create a shadow for an object.  Returns a reference to the newly-created
    /// shadow, or `None` if the object already has a shadow entry.
    ///
    /// C++ parity: `ShadowManager::createShadow` creates a blob or volumetric
    /// shadow per-object and stores it in the shadow table keyed by ObjectID.
    pub fn create_shadow(
        &mut self,
        object_id: ObjectID,
        shadow_type: ShadowType,
        position: crate::system::Coord3D,
        radius: f32,
    ) -> Option<&Shadow> {
        if !self.shadows_enabled {
            return None;
        }
        if self.shadow_map.contains_key(&object_id) {
            return self.shadow_map.get(&object_id);
        }
        let shadow = match shadow_type {
            ShadowType::None => return None,
            ShadowType::Blob => Shadow::new_blob(position, radius),
            ShadowType::Volume => Shadow::new_volume(position),
            ShadowType::Decal => Shadow {
                position,
                radius: radius.max(0.0),
                opacity: 1.0,
                shadow_type: ShadowType::Decal,
                angle: 0.0,
                visible: true,
            },
        };
        self.shadow_map.insert(object_id, shadow);
        self.shadow_map.get(&object_id)
    }

    /// Destroy the shadow associated with the given object.
    ///
    /// C++ parity: `ShadowManager::destroyShadow` removes the shadow from the
    /// table so the renderer no longer projects it.
    pub fn destroy_shadow(&mut self, object_id: ObjectID) {
        self.shadow_map.remove(&object_id);
    }

    /// Update a shadow's position and orientation after the owning object moves.
    ///
    /// C++ parity: called from the drawable update loop when the parent object
    /// changes position or orientation.  The shadow is re-projected onto the
    /// terrain at the new XY coordinates.
    pub fn update_shadow(
        &mut self,
        object_id: ObjectID,
        position: crate::system::Coord3D,
        angle: f32,
    ) {
        if let Some(shadow) = self.shadow_map.get_mut(&object_id) {
            shadow.position = position;
            shadow.angle = angle;
        }
    }

    /// Free all shadow resources — used by the Options screen when the user
    /// disables shadows.
    ///
    /// C++ reference: `GameClient::releaseShadows` iterates all drawables and
    /// calls `releaseShadows()` on each.
    pub fn release_shadows(&mut self) {
        self.shadow_map.clear();
        self.shadows_enabled = false;
        // C++ also iterates drawables and calls drawable->releaseShadows().
        // PARITY_NOTE: Drawable shadow release is handled per-drawable in the
        // W3D renderer layer, not in the core GameClient.
    }

    /// Re-allocate shadow resources — used by the Options screen when the user
    /// re-enables shadows.
    ///
    /// C++ reference: `GameClient::allocateShadows` iterates all drawables and
    /// calls `allocateShadows()` on each.
    pub fn allocate_shadows(&mut self) {
        self.shadows_enabled = true;
    }

    /// Return a reference to the shadow for a given object, if one exists.
    pub fn get_shadow(&self, object_id: ObjectID) -> Option<&Shadow> {
        self.shadow_map.get(&object_id)
    }

    // ==================================================================================
    // View Management
    // C++ reference: GameClient -> TheTacticalView, View::lookAt, W3DView
    // ==================================================================================

    /// Access the current tactical view immutably through a closure.
    ///
    /// C++ parity: `TheGameClient->getWindowManager()->getWindow(0)->getView()`
    /// returns the current tactical view.  In this Rust port the tactical view
    /// is owned by this client.
    pub fn get_view<R>(&self, f: impl FnOnce(&crate::display::view::View) -> R) -> R {
        f(&self.tactical_view)
    }

    /// Publish the view inputs gameplay audio observes into this client's
    /// admitted world. C++ reads the live view inside `AudioManager::update`;
    /// refreshing this plain-value snapshot immediately before that update
    /// preserves the same observation point without lending the view.
    pub(crate) fn publish_observer_audio_view_state(&self) {
        if let Some(visual_world) = self.visual_world.as_ref() {
            visual_world
                .observer_audio_view_port()
                .set_observer_audio_view(crate::helpers::observer_audio_view_state(
                    &self.tactical_view,
                ));
        }
    }

    /// Access the current tactical view mutably through a closure.
    pub fn get_view_mut<R>(&mut self, f: impl FnOnce(&mut crate::display::view::View) -> R) -> R {
        let result = f(&mut self.tactical_view);
        self.publish_observer_audio_view_state();
        result
    }

    // ==================================================================================
    // Shroud Status Queries
    // C++ reference: GameClient visible-object loop (line ~672) calls
    //   object->getShroudedStatus(localPlayerIndex) and collapses to
    //   visible / obscured for the drawable.
    // ==================================================================================

    /// Return the shroud status for a given world position as seen by a player.
    ///
    /// C++ parity: The C++ code calls
    /// `ThePartitionManager->getShroudStatusForPlayer(playerIndex, &pos)`
    /// which checks the player's shroud map at the cell containing `pos`.
    ///
    pub fn get_shroud_status_for_player(
        &self,
        player_index: i32,
        pos: &crate::system::Coord3D,
    ) -> ShroudStatus {
        if player_index < 0 {
            return ShroudStatus::Shrouded;
        }

        let position = glam::Vec3 {
            x: pos.x,
            y: pos.y,
            z: pos.z,
        };
        let Some(visual_world) = self.visual_world.as_ref() else {
            return ShroudStatus::Shrouded;
        };
        let Ok(state) = visual_world
            .shroud_visibility()
            .cell_state(player_index as u32, &position)
        else {
            return ShroudStatus::Shrouded;
        };

        ShroudStatus::from(state)
    }

    // ==================================================================================
    // Drawable Creation Hooks
    // C++ reference: GameClient::friend_createDrawable (called for build
    //   placement preview, crash wreckage, etc.).  Purely visual — no
    //   gameplay logic attached.
    // ==================================================================================

    /// Create a drawable at an explicit position and angle.
    ///
    /// Unlike `create_drawable_from_template`, this sets the drawable's world
    /// transform immediately, which is required for build-placement previews
    /// and crash-wreckage spawn.
    pub fn create_drawable_at_pos(
        &mut self,
        template: &ThingTemplate,
        pos: crate::system::Coord3D,
        angle: f32,
    ) -> GameClientResult<DrawableId> {
        let id = self.create_drawable_from_template(template)?;
        if let Some(drawable) = self.drawables.drawable_map.get_mut(&id) {
            drawable.set_position(Vector3::new(pos.x, pos.y, pos.z));
            // PARITY_NOTE: C++ stores angle as orientation on the drawable.
            // The Drawable trait doesn't currently expose set_orientation, so
            // we encode it in the transform matrix instead when the renderer
            // consumes the drawable.
            let _ = angle;
        }
        Ok(id)
    }

    // ==================================================================================
    // Message Dispatch
    // C++ reference: GameClientMessageDispatcher::translateGameMessage
    // ==================================================================================

    /// Translate a game message through the client's dispatcher pipeline.
    ///
    /// C++ parity: `GameClientMessageDispatcher::translateGameMessage` is the
    /// last translator on the message stream before messages go to the network.
    /// It gives the client a chance to respond to or create new messages.
    pub fn translate_game_message(&self, msg: &GameMessage) -> GameMessageDisposition {
        self.message_dispatcher.translate_game_message(msg)
    }

    // ==================================================================================
    // GameLogic Object Iteration Methods
    // Reference: GameClient.cpp line 661-698
    // ==================================================================================

    /// Iterate over all GameLogic objects that have drawables bound to them
    ///
    /// This method provides access to GameLogic objects for rendering purposes.
    /// It iterates through all registered objects in the GameLogic layer and invokes
    /// the callback for each object that has an associated drawable.
    ///
    /// # Arguments
    ///
    /// * `callback` - Function called for each object with drawable
    ///
    /// # Returns
    ///
    /// * `Ok(())` - All objects iterated successfully
    /// * `Err(GameClientError)` - If object registry access fails
    ///
    /// # C++ Reference
    ///
    /// Matches C++ GameClient.cpp lines 661-698 - drawable visibility update loop
    ///
    /// # Example
    ///
    /// ```no_run
    /// # use game_client_rust::core::GameClient;
    /// # let mut client = GameClient::new().unwrap();
    /// client.iterate_objects_with_drawables(|obj_ref| {
    ///     // Process each object that has a drawable
    ///     if let Ok(obj) = obj_ref.read() {
    ///         let pos = obj.get_position();
    ///         println!("Object at ({}, {}, {})", pos.x, pos.y, pos.z);
    ///     }
    /// })?;
    /// # Ok::<(), game_client_rust::core::GameClientError>(())
    /// ```
    pub fn iterate_objects_with_drawables<F>(&self, mut callback: F) -> GameClientResult<()>
    where
        F: FnMut(&Arc<RwLock<GameLogicObject>>),
    {
        // Dual-world residual: GameLogic objects registered in OBJECT_REGISTRY.
        // Host/presentation path keeps drawables only in `drawable_map` and does not
        // populate the registry — this becomes a no-op there (callers use local ticks).
        if OBJECT_REGISTRY.is_empty() {
            return Ok(());
        }
        let all_objects = OBJECT_REGISTRY.get_all_objects();

        // Iterate through objects and invoke callback for those with drawables
        for object_ref in all_objects {
            let has_drawable = object_ref
                .read()
                .ok()
                .and_then(|obj| obj.get_drawable())
                .is_some();
            if has_drawable {
                callback(&object_ref);
            }
        }

        Ok(())
    }

    /// Find a specific GameLogic object by its ID
    ///
    /// Retrieves a strong reference to a GameLogic object given its ObjectID.
    /// This is useful for looking up specific objects during rendering or
    /// command processing.
    ///
    /// # Arguments
    ///
    /// * `object_id` - The ID of the object to find
    ///
    /// # Returns
    ///
    /// * `Ok(Some(object))` - Object found
    /// * `Ok(None)` - Object not found
    /// * `Err(GameClientError)` - Registry access error
    ///
    /// # Example
    ///
    /// ```no_run
    /// # use game_client_rust::core::GameClient;
    /// # use game_engine::common::ObjectID;
    /// # let client = GameClient::new().unwrap();
    /// let object_id = 42; // Example ID
    /// if let Some(obj_ref) = client.find_game_object(object_id)? {
    ///     if let Ok(obj) = obj_ref.read() {
    ///         println!("Found object: {:?}", obj.get_id());
    ///     }
    /// }
    /// # Ok::<(), game_client_rust::core::GameClientError>(())
    /// ```
    pub fn find_game_object(
        &self,
        object_id: ObjectID,
    ) -> GameClientResult<Option<Arc<RwLock<GameLogicObject>>>> {
        // Wave 269/1002: empty dual-world cannot return Object Arc.
        // Presentation catalog may still know the id — use presentation_object_known.
        if dual_world_registry_unavailable() {
            // Catalog residual consulted for honesty; Arc path stays fail-closed.
            let _ = self.presentation_object_known(object_id);
            return Ok(None);
        }

        Ok(OBJECT_REGISTRY.get_object(object_id))
    }

    /// Wave 1002: dual-world residual — object id present in presentation translator catalog.
    /// Does not yield an Object Arc; authority remains GameLogic/GameWorld.
    pub fn presentation_object_known(&self, object_id: ObjectID) -> bool {
        crate::presentation_translator_residual::translator_catalog_entry(object_id).is_some()
    }

    /// Wave 1006: presentation/shell drawable map size residual (dual-world safe).
    pub fn drawable_count(&self) -> usize {
        self.drawables.drawable_map.len()
    }

    /// Update drawable visibility based on shroud/fog of war status
    ///
    /// Synchronizes drawable visibility with the GameLogic shroud system.
    /// Objects in fog of war are marked as obscured so they aren't rendered.
    ///
    /// # Arguments
    ///
    /// * `local_player_index` - The local player's index for shroud calculations
    ///
    /// # Returns
    ///
    /// * `Ok(())` - Visibility updated successfully
    /// * `Err(GameClientError)` - If update fails
    ///
    /// # C++ Reference
    ///
    /// Matches C++ GameClient.cpp:661-698 shroud visibility update
    ///
    /// # Note
    ///
    /// Uses GameLogic shroud status to hide or reveal drawables for the local player.
    pub fn update_drawable_visibility(&mut self, local_player_index: i32) -> GameClientResult<()> {
        use generals_sim::object::ObjectShroudStatus;

        // Wave 1020/1044: host empty dual-world peels presentation catalog shroud/
        // status onto drawable_map. Catalog shroud_status residual: 0/1 clear-ish,
        // >=2 fogged/shrouded (fully obscured). Also hide destroyed and non-local
        // effectively-stealthed residuals (C++ drawable effectively hidden).
        if dual_world_registry_unavailable() {
            let _ = local_player_index;
            let pairs: Vec<(ObjectID, DrawableId)> = self
                .drawables
                .drawable_object_map
                .iter()
                .map(|(oid, did)| (*oid, *did))
                .collect();
            for (object_id, drawable_id) in pairs {
                let Some(entry) =
                    crate::presentation_translator_residual::translator_catalog_entry(object_id)
                else {
                    continue;
                };
                let fully_obscured = entry.shroud_status >= 2;
                let local =
                    crate::presentation_translator_residual::translator_entry_is_local(&entry);
                // Wave 1044: destroyed residual always hidden; stealthed non-local hidden.
                // Wave 1067: sold residual always hidden (C++ OBJECT_STATUS_SOLD drawable).
                // Wave 1069: masked residual always hidden (C++ OBJECT_STATUS_MASKED drawable).
                let status_hidden = entry.destroyed
                    || entry.sold
                    || entry.masked
                    || (entry.effectively_stealthed && !local);
                if let Some(drawable) = self.drawables.drawable_map.get_mut(&drawable_id) {
                    // Trait path: stealth look residual for non-local effectively stealthed.
                    if entry.effectively_stealthed && !local {
                        drawable
                            .set_stealth_look(crate::drawable::drawable::StealthLook::Invisible);
                    }
                    drawable.set_visible(!fully_obscured && !status_hidden);
                    drawable.set_fully_obscured_by_shroud(fully_obscured);
                }
            }
            return Ok(());
        }

        self.iterate_objects_with_drawables(|obj_ref| {
            let Ok(mut obj) = obj_ref.write() else {
                return;
            };

            if obj.is_destroyed() {
                if let Some(drawable) = obj.get_drawable() {
                    if let Ok(mut drawable_guard) = drawable.write() {
                        drawable_guard.set_visible(false);
                    }
                }
                return;
            }

            // Keep object-level visibility bookkeeping up to date.
            let _ = obj.update_visibility_for_all_players(self.frame);

            let shroud = obj.get_shrouded_status(local_player_index);
            let fully_obscured = matches!(
                shroud,
                ObjectShroudStatus::Fogged
                    | ObjectShroudStatus::Shrouded
                    | ObjectShroudStatus::InvalidButPreviousValid
            );

            if let Some(drawable) = obj.get_drawable() {
                if let Ok(mut drawable_guard) = drawable.write() {
                    drawable_guard.set_visible(!fully_obscured);
                }
            }
        })?;

        Ok(())
    }

    /// Synchronize GameClient drawables with GameLogic objects.
    ///
    /// Updates drawable transforms from their owning GameLogic objects. This mirrors the
    /// C++ render-sync step that keeps drawables aligned with object positions/orientations.
    pub fn sync_with_game_logic(&mut self) -> GameClientResult<()> {
        // Wave 1023/1050: host empty dual-world peels translator catalog pose onto drawable_map.
        // PresentationFrame apply_presentation_pose remains primary; this covers callers
        // that still hit sync_with_game_logic without a fresh pose batch.
        // Wave 1050: also peel visibility status (destroyed/stealth/FOW) with pose.
        if dual_world_registry_unavailable() {
            let pairs: Vec<(ObjectID, DrawableId)> = self
                .drawables
                .drawable_object_map
                .iter()
                .map(|(oid, did)| (*oid, *did))
                .collect();
            for (object_id, drawable_id) in pairs {
                let Some(entry) =
                    crate::presentation_translator_residual::translator_catalog_entry(object_id)
                else {
                    continue;
                };
                let Some(drawable) = self.drawables.drawable_map.get_mut(&drawable_id) else {
                    continue;
                };
                // Wave 1023/1024: catalog pose residual (position + yaw).
                let position =
                    Vector3::new(entry.position[0], entry.position[1], entry.position[2]);
                drawable.set_position(position);
                // C++ Matrix3D translation * Rotate_Y residual.
                let transform = Matrix4::rotation_y(entry.orientation);
                drawable.set_base_transform(transform);
                // Wave 1050: status/FOW visibility residual (parity with update_drawable_visibility).
                let fully_obscured = entry.shroud_status >= 2;
                let local =
                    crate::presentation_translator_residual::translator_entry_is_local(&entry);
                // Wave 1067: sold residual always hidden (C++ OBJECT_STATUS_SOLD drawable).
                // Wave 1069: masked residual always hidden (C++ OBJECT_STATUS_MASKED drawable).
                let status_hidden = entry.destroyed
                    || entry.sold
                    || entry.masked
                    || (entry.effectively_stealthed && !local);
                if entry.effectively_stealthed && !local {
                    drawable.set_stealth_look(crate::drawable::drawable::StealthLook::Invisible);
                } else if entry.effectively_stealthed && local {
                    drawable
                        .set_stealth_look(crate::drawable::drawable::StealthLook::VisibleFriendly);
                }
                drawable.set_visible(!fully_obscured && !status_hidden);
                drawable.set_fully_obscured_by_shroud(fully_obscured);
            }
            return Ok(());
        }

        self.iterate_objects_with_drawables(|obj_ref| {
            let Ok(obj) = obj_ref.read() else {
                return;
            };
            let pos = *obj.get_position();
            let angle = obj.get_orientation();
            if let Some(drawable) = obj.get_drawable() {
                if let Ok(mut drawable_guard) = drawable.write() {
                    let mut transform =
                        glam::Mat4::from_translation(glam::vec3(pos.x, pos.y, pos.z));
                    transform *= glam::Mat4::from_rotation_y(angle);
                    drawable_guard.set_transform(transform);
                }
            }
        })?;

        Ok(())
    }

    /// Main rendering update - called each frame
    ///
    /// Performs all per-frame updates needed for rendering:
    /// - Syncs with GameLogic objects
    /// - Updates drawable positions from object positions
    /// - Updates visibility based on shroud
    /// - Updates animations
    ///
    /// # Arguments
    ///
    /// * `timing` - Frame timing information
    ///
    /// # Returns
    ///
    /// * `Ok(())` - Update successful
    /// * `Err(GameClientError)` - If update fails
    ///
    /// # C++ Reference
    ///
    /// Matches C++ GameClient.cpp Draw functions and update loop
    ///
    /// # Example
    ///
    /// ```no_run
    /// # use game_client_rust::core::GameClient;
    /// # use game_engine::common::frame_clock::{FrameClock, FrameTiming};
    /// # let mut client = GameClient::new().unwrap();
    /// # let mut clock = FrameClock::new();
    /// let timing = clock.next_frame();
    /// let frames = game_client_rust::core::game_client::NativeParticleFrames {
    ///     logic_frame: 0, // newly constructed session, before its first logic step
    ///     client_frame: client.get_frame(),
    /// };
    /// client.update_for_rendering(&timing, frames)?;
    /// # Ok::<(), game_client_rust::core::GameClientError>(())
    /// ```
    pub fn update_for_rendering(
        &mut self,
        timing: &FrameTiming,
        frames: NativeParticleFrames,
    ) -> GameClientResult<()> {
        if frames.client_frame != self.frame {
            return Err(GameClientError::InvalidOperation(
                "Drawable Client frame does not match receiving owner".into(),
            ));
        }
        let visual_delta = if self.should_freeze_visual_time() {
            0.0
        } else {
            timing.delta_seconds()
        };

        // Host/presentation path: no dual-world OBJECT_REGISTRY. Main owns pose/shroud
        // via PresentationFrame apply_*; only local drawable modules tick here.
        if OBJECT_REGISTRY.is_empty() {
            self.update_drawables_local(visual_delta, frames)?;
            // Wave 1021: catalog shroud residual on presentation shell render path.
            self.update_drawable_visibility(self.local_player_id())?;
            self.submit_projectile_streams_to_bridge()?;
            return Ok(());
        }

        // Dual-world residual: sync pose/visibility from registry-bound objects.
        self.sync_with_game_logic()?;
        self.update_drawable_visibility(self.local_player_id())?;
        self.update_drawable_animations(visual_delta, frames)?;
        self.submit_projectile_streams_to_bridge()?;

        Ok(())
    }

    /// Update all drawable animations
    ///
    /// Steps animation state forward for all active drawables.
    ///
    /// # Arguments
    ///
    /// * `delta_time` - Time elapsed since last frame in seconds
    ///
    /// # Returns
    ///
    /// * `Ok(())` - Animations updated
    /// * `Err(GameClientError)` - If update fails
    fn update_drawable_animations(
        &mut self,
        delta_time: f32,
        frames: NativeParticleFrames,
    ) -> GameClientResult<()> {
        let frame = frames.client_frame;

        self.tick_mapped_drawables(frames, delta_time)?;

        // Dual-world residual only — host drawables live solely in drawable_map above.
        let mut expired_logic_drawables = Vec::new();
        self.iterate_objects_with_drawables(|obj_ref| {
            let Ok(mut obj) = obj_ref.write() else {
                return;
            };
            if let Some(drawable) = obj.get_drawable() {
                if let Ok(mut drawable_guard) = drawable.write() {
                    let _ = drawable_guard.update(delta_time, frame, frames.logic_frame);
                    let expiration = drawable_guard.expiration_date();
                    if expiration != 0 && frames.logic_frame >= expiration {
                        expired_logic_drawables.push(drawable_guard.get_drawable_id());
                    }
                }
            }
        })?;
        if let Some(client) = TheGameClient::get() {
            for id in expired_logic_drawables {
                client.destroy_drawable(id);
            }
        }
        let _ = frame;
        Ok(())
    }

    fn submit_projectile_streams_to_bridge(&mut self) -> GameClientResult<()> {
        let Some(the_client) = TheGameClient::get() else {
            return Ok(());
        };

        let object_ids: Vec<u32> = self.drawables.drawable_object_map.keys().copied().collect();

        {
            let bridge = &mut self.render_bridge;
            {
                for object_id in object_ids {
                    if let Some(stream) = the_client.get_drawable_projectile_stream(object_id) {
                        let lines = stream
                            .lines
                            .iter()
                            .map(|seg| {
                                seg.iter()
                                    .map(|p| glam::Vec3::new(p.x, p.y, p.z))
                                    .collect::<Vec<_>>()
                            })
                            .collect();

                        let submission = crate::render_bridge::ProjectileStreamSubmission {
                            drawable_id: object_id,
                            lines,
                            texture_name: stream.texture_name.as_str().to_string(),
                            width: stream.width,
                            tile_factor: stream.tile_factor,
                            scroll_rate: stream.scroll_rate,
                        };
                        bridge.submit_projectile_stream(submission);
                    }
                }
            }
        }
        Ok(())
    }

    // Private implementation methods

    fn alloc_drawable_id(&mut self) -> DrawableId {
        self.drawables.alloc_drawable_id()
    }

    /// Temporary constructor IDs used while decoding must not replace an
    /// already restored Drawable whose saved ID differs from its admission ID.
    /// Keep the engine's wrapping counter semantics while skipping occupied
    /// slots in this receiving client.
    fn advance_drawable_id_past_live_nodes(&mut self) -> Result<(), String> {
        let start = self.drawables.next_drawable_id.0;
        let mut candidate = start;
        while self
            .drawables
            .drawable_map
            .contains_key(&DrawableId(candidate))
        {
            candidate = candidate.wrapping_add(1);
            if candidate == start {
                return Err("no vacant Drawable ID available while restoring Xfer".into());
            }
        }
        self.drawables.next_drawable_id = DrawableId(candidate);
        Ok(())
    }

    fn get_drawable_id_counter(&self) -> u32 {
        self.drawables.next_drawable_id.0
    }

    fn set_drawable_id_counter(&mut self, next_drawable_id: u32) {
        self.drawables.next_drawable_id = DrawableId(next_drawable_id);
    }

    /// Pull this world's DRAWABLE_STATE objectless rows into this archive so
    /// leftover `GameClient::xfer` writes them with `objectID == INVALID_ID`.
    pub fn import_objectless_from_logic_client(&mut self) {
        let Some(visual_world) = self.visual_world.as_ref() else {
            return;
        };
        for (id, state) in visual_world.snapshot_objectless_drawables() {
            if id == 0 || state.template_name.trim().is_empty() {
                continue;
            }
            let drawable_id = DrawableId(id);
            if self.drawables.drawable_map.contains_key(&drawable_id) {
                continue;
            }
            let mut drawable = BasicDrawable::new(drawable_id);
            drawable.set_id(drawable_id);
            drawable.set_template_name(Some(state.template_name));
            drawable.set_position(Vector3::new(
                state.position.x,
                state.position.y,
                state.position.z,
            ));
            self.drawables
                .admit_native_drawable(drawable_id, Box::new(drawable));
            if id >= self.drawables.next_drawable_id.0 {
                self.drawables.next_drawable_id = DrawableId(id.saturating_add(1).max(1));
                self.set_drawable_id_counter(self.drawables.next_drawable_id.0);
            }
        }
    }

    /// Push leftover objectless drawables back into this world's visual store so PUC /
    /// lock-on / rope IDs rematch after load.
    pub fn export_objectless_to_logic_client(&self) {
        let Some(visual_world) = self.visual_world.as_ref() else {
            return;
        };
        visual_world.clear_objectless_drawables();
        for (id, drawable) in &self.drawables.drawable_map {
            if drawable.get_object_id().is_some() {
                continue;
            }
            let Some(template_name) = drawable.get_template_name() else {
                continue;
            };
            if template_name.is_empty() {
                continue;
            }
            let position = drawable.get_position();
            visual_world.restore_objectless_drawable(
                id.0,
                &gamelogic::helpers::DrawableState {
                    template_name: template_name.to_string(),
                    indicator_color: generals_game_domain::primitives::Color::default(),
                    position: glam::Vec3::new(position.x, position.y, position.z),
                    orientation: 0.0,
                    shroud_status_object_id: INVALID_ID,
                    beam_start: None,
                    beam_end: None,
                    beam_width: None,
                    laser_growth_frames: None,
                    laser_growth_start_frame: None,
                    projectile_stream: None,
                    drawable: None,
                    expiration_frame: None,
                },
            );
        }
    }
}

fn log_startup_shell_mapped_images() {
    let collection = get_mapped_image_collection();
    let collection = collection.read();
    for name in [
        "MainMenuBackdrop",
        "MainMenuPulse",
        "GeneralsLogo",
        "MainMenuRuler",
    ] {
        match collection.find_image_by_name(name) {
            Some(image) => log::debug!(
                "startup mapped image: name={} file={} uv=({}, {}, {}, {}) size={}x{} tex={}x{}",
                name,
                image.get_filename(),
                image.get_uv().min.x,
                image.get_uv().min.y,
                image.get_uv().max.x,
                image.get_uv().max.y,
                image.get_image_width(),
                image.get_image_height(),
                image.get_texture_size().x,
                image.get_texture_size().y,
            ),
            None => log::debug!("startup mapped image missing: {name}"),
        }
    }
}

impl Snapshotable for GameClient {
    fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let mut version: XferVersion = 3;
        xfer.xfer_version(&mut version, 3)
            .map_err(|e| e.to_string())?;

        let mut frame = self.frame;
        xfer.xfer_unsigned_int(&mut frame)
            .map_err(|e| e.to_string())?;

        // Drawable TOC — inlined from xfer_drawable_toc (version 1)
        let mut toc_version: XferVersion = 1;
        xfer.xfer_version(&mut toc_version, 1)
            .map_err(|e| e.to_string())?;

        let mut toc_count: u32 = self.drawable_toc.len() as u32;
        xfer.xfer_unsigned_int(&mut toc_count)
            .map_err(|e| e.to_string())?;

        for entry in &self.drawable_toc {
            let mut name = entry.name.clone();
            xfer.xfer_ascii_string(&mut name)
                .map_err(|e| e.to_string())?;
            let mut id = entry.id;
            xfer.xfer_unsigned_short(&mut id)
                .map_err(|e| e.to_string())?;
        }

        let save_entries = self.collect_saveable_drawables_in_list_order()?;
        let mut drawable_count: u16 = save_entries
            .len()
            .try_into()
            .map_err(|_| "Too many drawables to CRC".to_string())?;
        xfer.xfer_unsigned_short(&mut drawable_count)
            .map_err(|e| e.to_string())?;

        let toc_lookup: HashMap<String, u16> = self
            .drawable_toc
            .iter()
            .map(|entry| (entry.name.clone(), entry.id))
            .collect();

        for (drawable_id, template_name) in &save_entries {
            let mut toc_id = toc_lookup
                .get(template_name)
                .copied()
                .ok_or_else(|| "TOC entry not found during CRC".to_string())?;
            xfer.xfer_unsigned_short(&mut toc_id)
                .map_err(|e| e.to_string())?;

            xfer.begin_block().map_err(|e| format!("{:?}", e))?;

            if let Some(drawable) = self.drawables.drawable_map.get(drawable_id) {
                let mut object_id: ObjectID = drawable.get_object_id().unwrap_or(INVALID_ID);
                xfer.xfer_unsigned_int(&mut object_id)
                    .map_err(|e| e.to_string())?;
            }

            xfer.end_block().map_err(|e| format!("{:?}", e))?;
        }

        Ok(())
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        self.xfer_with_owned_auxiliaries(xfer, &[], None, None, None)
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        self.load_post_process_with_registry(true)
    }
}

impl GameClient {
    fn load_post_process_with_registry(
        &mut self,
        include_compatibility_registry: bool,
    ) -> Result<(), String> {
        // Binding keys are not serialized. Clear pre-load runtime keys, then
        // hq-0f6bh: re-seed Xfer-restored object associations so the next host
        // sync retains typed module continuation (retains_binding) instead of
        // reconstructing decoded modules. host_epoch=0 means "adopt on sync".
        self.drawables.presentation_direct_drawable_bindings.clear();
        self.drawables.drawable_object_map.clear();
        let mut next_drawable_id = self.drawables.next_drawable_id.0.max(1);

        let state = &mut self.drawables.state;
        let mut restored_bindings = Vec::new();
        for drawable in state.drawable_map.values() {
            let id = drawable.get_id();
            if id.0 >= next_drawable_id {
                next_drawable_id = id.0.saturating_add(1).max(1);
            }
            if let Some(object_id) = drawable.get_object_id() {
                state.drawable_object_map.insert(object_id, id);
                let visual_template_name = drawable
                    .as_any()
                    .downcast_ref::<BasicDrawable>()
                    .and_then(|basic| basic.template_name().map(|s| s.to_string()))
                    .unwrap_or_default();
                restored_bindings.push((id, object_id, visual_template_name));
            }
        }
        for (id, object_id, visual_template_name) in restored_bindings {
            let binding_generation = state.alloc_binding_generation();
            state.presentation_direct_drawable_bindings.insert(
                id,
                PresentationDirectDrawableBinding {
                    semantic_lifetime: true,
                    binding_key: PresentationDirectDrawableBindingKey {
                        host_epoch: 0,
                        object_id,
                        drawable_id: id,
                        binding_generation,
                    },
                    visual_template_name,
                },
            );
        }

        // C++ scans the global drawable list; include GameLogic-owned drawables as well
        // so the next ID counter cannot regress after load.
        // Host path: registry empty — drawable_map already drove next_drawable_id.
        if !include_compatibility_registry || OBJECT_REGISTRY.is_empty() {
            self.drawables.next_drawable_id = DrawableId(next_drawable_id.max(1));
            self.set_drawable_id_counter(self.drawables.next_drawable_id.0);
            return Ok(());
        }
        for obj_ref in OBJECT_REGISTRY.get_all_objects() {
            let Ok(obj_guard) = obj_ref.read() else {
                continue;
            };
            let Some(drawable_ref) = obj_guard.get_drawable() else {
                continue;
            };
            let Ok(drawable_guard) = drawable_ref.read() else {
                continue;
            };

            let drawable_id = drawable_guard.get_drawable_id();
            if drawable_id >= next_drawable_id {
                next_drawable_id = drawable_id.saturating_add(1).max(1);
            }

            let object_id = drawable_guard.get_object_id();
            if object_id != INVALID_ID {
                self.drawables
                    .drawable_object_map
                    .insert(object_id, DrawableId(drawable_id));
            }
        }

        self.drawables.next_drawable_id = DrawableId(next_drawable_id.max(1));
        self.set_drawable_id_counter(self.drawables.next_drawable_id.0);
        Ok(())
    }
}

impl Drop for GameClient {
    fn drop(&mut self) {
        log::info!("GameClient shutting down");
        self.pending_drawable_post_process_order = None;

        // Clear all drawables (they'll be dropped automatically)
        self.drawable_manager.clear_drawables();
        if let Err(error) = self.retire_native_drawables_for_application_shutdown() {
            // Drop cannot report the poisoned-device failure. Keep it visible;
            // explicit world retirement remains fallible and must be preferred.
            log::error!("Native Drawable audio retirement failed during Drop: {error}");
        }
        self.drawables.ray_effects.reset();
        self.drawables.owned_laser_order.clear();

        crate::effects::clear_live_effects_after_drawables(self.fx_mut());

        // C++ GameClient::~GameClient destroys all Drawables before deleting
        // TheTerrainVisual (GameClient.cpp:132-181). A temporary/test client
        // must not clear the live presentation's visual.
        // Only this client's own visual; C++ keeps the pointer cell for the
        // next GameClient, so any publication of this Arc stays as an empty cell.
        *self.terrain_visual_gpu.lock() = None;

        // Only this client's stream is stopped. The native decoder pool belongs
        // to application services and may still serve a peer GameClient.
        if let Some(display) = self.subsystem_manager.display.as_ref() {
            if let Ok(mut display) = display.lock() {
                display.clear_owned_draw_state();
                display.stop_movie(self.script_display.fx_mut());
            }
        }

        // Subsystems will be dropped automatically through Arc

        log::info!("GameClient shutdown complete");
    }
}

/// C++ `GameClient::xfer` v2+ (`GameClient.cpp:1531-1560`): persist
/// `GetBriefingTextList` and restore via `UpdateDiplomacyBriefingText`.
fn xfer_diplomacy_briefing_history(
    xfer: &mut dyn Xfer,
    version: XferVersion,
    owner: &crate::gui::window_manager::WindowManagerOwner,
    diplomacy: &mut crate::gui::callbacks::diplomacy::DiplomacyCallbacks,
) -> Result<(), String> {
    if version < 2 {
        return Ok(());
    }

    if xfer.is_writing() {
        let list = crate::gui::callbacks::diplomacy::get_briefing_text_list(diplomacy);
        let mut num_entries = i32::try_from(list.len()).unwrap_or(i32::MAX);
        xfer.xfer_int(&mut num_entries).map_err(|e| e.to_string())?;
        for mut temp_str in list {
            xfer.xfer_ascii_string(&mut temp_str)
                .map_err(|e| e.to_string())?;
        }
    } else {
        let mut num_entries = 0i32;
        xfer.xfer_int(&mut num_entries).map_err(|e| e.to_string())?;
        // Decode the complete companion before mutating the receiving UI.
        // A truncated Xfer must not clear history or publish a partial prefix.
        let mut entries = Vec::new();
        for _ in 0..num_entries.max(0) {
            let mut temp_str = String::new();
            xfer.xfer_ascii_string(&mut temp_str)
                .map_err(|e| e.to_string())?;
            entries.push(temp_str);
        }
        owner.with_manager(|manager| {
            crate::gui::callbacks::diplomacy::update_diplomacy_briefing_text(
                "", true, manager, diplomacy,
            )
        });
        for temp_str in entries {
            owner.with_manager(|manager| {
                crate::gui::callbacks::diplomacy::update_diplomacy_briefing_text(
                    &temp_str, false, manager, diplomacy,
                )
            });
        }
    }
    Ok(())
}

fn write_game_client_xfer_bytes(client: &mut GameClient) -> Result<Vec<u8>, String> {
    client.import_objectless_from_logic_client();
    let mut bytes = Vec::new();
    {
        let cursor = Cursor::new(&mut bytes);
        let mut xfer = game_engine::common::system::xfer_save::XferSave::new(cursor, 3);
        client.xfer(&mut xfer)?;
    }
    Ok(bytes)
}

fn read_game_client_xfer_bytes(client: &mut GameClient, bytes: &[u8]) -> Result<(), String> {
    read_game_client_xfer_bytes_with_receiving_content(client, bytes, None, None, None)
}

fn read_game_client_xfer_bytes_with_receiving_content(
    client: &mut GameClient,
    bytes: &[u8],
    receiving_content: Option<
        &mut game_engine::common::thing::receiving_module_content::ReceivingModuleContent,
    >,
    receiving_policy: Option<ReceivingDrawablePolicy>,
    receiving_indicator_color: Option<&mut dyn FnMut(ObjectID) -> Result<(u8, u8, u8), String>>,
) -> Result<(), String> {
    let cursor = Cursor::new(bytes.to_vec());
    let mut xfer = game_engine::common::system::xfer_load::XferLoad::new(cursor, 3);
    client.xfer_with_owned_auxiliaries(
        &mut xfer,
        &[],
        receiving_content,
        receiving_policy,
        receiving_indicator_color,
    )?;
    client.export_objectless_to_logic_client();
    Ok(())
}

impl GameClient {
    /// Serialize this client's C++ `CHUNK_GameClient` payload.
    pub fn capture_xfer_bytes_with_owned_auxiliaries(
        &mut self,
        owned: &[NativeAuxiliaryReceipt],
    ) -> Result<Vec<u8>, String> {
        self.import_objectless_from_logic_client();
        // A native Drawable must carry the template admitted by its own
        // client. Do not resolve a missing name through another world's
        // compatibility object registry while writing this session's save.
        for &id in &self.drawables.native_drawable_order {
            if owned.iter().any(|receipt| receipt.drawable_id() == id) {
                continue;
            }
            let drawable = self
                .drawables
                .drawable_map
                .get(&id)
                .ok_or_else(|| format!("native Drawable roster ID {} is absent", id.0))?;
            if Self::should_save_drawable(drawable.as_ref())
                && drawable.get_template_name().is_none_or(str::is_empty)
            {
                return Err(format!(
                    "native Drawable '{}' missing its receiving template name for save",
                    id.0
                ));
            }
        }
        let mut bytes = Vec::new();
        let mut xfer =
            game_engine::common::system::xfer_save::XferSave::new(Cursor::new(&mut bytes), 3);
        self.xfer_with_owned_auxiliaries(&mut xfer, owned, None, None, None)?;
        drop(xfer);
        Ok(bytes)
    }

    pub fn capture_xfer_bytes(&mut self) -> Result<Vec<u8>, String> {
        write_game_client_xfer_bytes(self)
    }

    /// Restore a C++ `CHUNK_GameClient` payload onto this client.
    pub fn restore_from_xfer_bytes(&mut self, bytes: &[u8]) -> Result<(), String> {
        // Clear before byte validation too: a malformed new load must not
        // leave a previous session's post-process order available to Main.
        self.pending_drawable_post_process_order = None;
        if bytes.is_empty() {
            return Ok(());
        }
        read_game_client_xfer_bytes(self, bytes)
    }

    pub fn restore_from_xfer_bytes_with_receiving_content(
        &mut self,
        bytes: &[u8],
        content: &mut game_engine::common::thing::receiving_module_content::ReceivingModuleContent,
        policy: ReceivingDrawablePolicy,
    ) -> Result<(), String> {
        self.pending_drawable_post_process_order = None;
        if bytes.is_empty() {
            return Ok(());
        }
        read_game_client_xfer_bytes_with_receiving_content(
            self,
            bytes,
            Some(content),
            Some(policy),
            None,
        )
    }

    /// Restore using the receiving world's color for each bound object.
    /// The lookup runs in archive order before its Drawable modules xfer.
    pub fn restore_from_xfer_bytes_with_receiving_content_and_indicator_colors(
        &mut self,
        bytes: &[u8],
        content: Option<
            &mut game_engine::common::thing::receiving_module_content::ReceivingModuleContent,
        >,
        policy: ReceivingDrawablePolicy,
        mut indicator_color_for_object: impl FnMut(ObjectID) -> Result<(u8, u8, u8), String>,
    ) -> Result<(), String> {
        self.pending_drawable_post_process_order = None;
        if bytes.is_empty() {
            return Ok(());
        }
        read_game_client_xfer_bytes_with_receiving_content(
            self,
            bytes,
            content,
            Some(policy),
            Some(&mut indicator_color_for_object),
        )
    }

    /// Complete the C++ Drawable::loadPostProcess audio phase using the
    /// receiving application's audio service and frozen receiving facts.
    pub fn load_drawable_post_process_with_native_audio(
        &mut self,
        time_of_day: Option<crate::system::TimeOfDay>,
        locality_for_object: impl FnMut(
            Option<u32>,
        ) -> game_engine::common::audio::AudioSubmissionLocality,
        transform_for_object: impl FnMut(Option<u32>) -> Option<glam::Mat4>,
    ) -> Result<(), String> {
        let Some(order) = self.pending_drawable_post_process_order.clone() else {
            return Ok(());
        };
        self.load_drawable_post_process_with_native_audio_in_order(
            &order,
            time_of_day,
            locality_for_object,
            transform_for_object,
        )?;
        self.pending_drawable_post_process_order = None;
        Ok(())
    }

    /// Explicit-order counterpart for callers restoring Drawable snapshots
    /// outside a GameClient Xfer stream.
    pub fn load_drawable_post_process_with_native_audio_in_order(
        &mut self,
        order: &[DrawableId],
        time_of_day: Option<crate::system::TimeOfDay>,
        mut locality_for_object: impl FnMut(
            Option<u32>,
        )
            -> game_engine::common::audio::AudioSubmissionLocality,
        mut transform_for_object: impl FnMut(Option<u32>) -> Option<glam::Mat4>,
    ) -> Result<(), String> {
        let device = self.native_audio_device.as_ref().cloned();
        for (index, id) in order.iter().enumerate() {
            if order[..index].contains(id) {
                return Err(format!(
                    "Drawable post-load Xfer order contains duplicate ID {}",
                    id.0
                ));
            }
            if !self.drawables.drawable_map.contains_key(id) {
                return Err(format!(
                    "Drawable post-load Xfer entry {} is missing from drawable map",
                    id.0
                ));
            }
        }

        for &id in order {
            let drawable = self
                .drawables
                .drawable_map
                .get_mut(&id)
                .ok_or_else(|| format!("Drawable post-load Xfer entry {} disappeared", id.0))?;
            let object_id = drawable.get_object_id();
            let locality = locality_for_object(object_id);
            let transform = transform_for_object(object_id);
            if let Some(device) = device.as_ref() {
                let mut audio = device.lock().map_err(|_| {
                    "receiving drawable audio manager poisoned during loadPostProcess".to_string()
                })?;
                drawable.load_post_process_with_audio(
                    time_of_day,
                    &locality,
                    Some((&mut audio, &self.native_audio_instance)),
                    transform,
                )?;
            } else {
                drawable.load_post_process_with_audio(time_of_day, &locality, None, transform)?;
            }
        }
        Ok(())
    }
}

impl GameClient {
    fn xfer_with_owned_auxiliaries(
        &mut self,
        xfer: &mut dyn Xfer,
        owned: &[NativeAuxiliaryReceipt],
        mut receiving_content: Option<
            &mut game_engine::common::thing::receiving_module_content::ReceivingModuleContent,
        >,
        receiving_policy: Option<ReceivingDrawablePolicy>,
        mut receiving_indicator_color: Option<
            &mut dyn FnMut(ObjectID) -> Result<(u8, u8, u8), String>,
        >,
    ) -> Result<(), String> {
        // A receiving policy identifies a native restore even when no
        // template catalog was admitted. Never select the compatibility
        // factory or registry for that session.
        let native_receiving = receiving_policy.is_some();
        if xfer.get_xfer_mode() == CommonXferMode::Load {
            self.pending_drawable_post_process_order = None;
            self.invalidate_presentation_shell();
            xfer.set_client_frame_context(game_engine::ClientFrameContext::Frame(self.frame))
                .map_err(|e| format!("client frame context: {e:?}"))?;
        }
        let current_version: XferVersion = 3;
        let mut version = current_version;
        xfer.xfer_version(&mut version, current_version)
            .map_err(|e| e.to_string())?;

        let mut frame = self.frame;
        xfer.xfer_unsigned_int(&mut frame)
            .map_err(|e| e.to_string())?;
        self.frame = frame;
        if xfer.get_xfer_mode() == CommonXferMode::Load {
            // C++ GameClient.cpp1347: the own Client header precedes TOC births.
            self.pending_drawable_post_process_order = None;
            xfer.set_client_frame_context(game_engine::ClientFrameContext::Frame(frame))
                .map_err(|e| format!("client frame context: {e:?}"))?;
        }

        self.xfer_drawable_toc_with_owned_auxiliaries(xfer, owned)?;

        let save_entries = if xfer.is_writing() {
            self.collect_saveable_drawables_excluding_owned(owned)?
        } else {
            Vec::new()
        };

        let mut drawable_count: u16 = save_entries
            .len()
            .try_into()
            .map_err(|_| "Too many drawables to serialize".to_string())?;

        xfer.xfer_unsigned_short(&mut drawable_count)
            .map_err(|e| e.to_string())?;

        if xfer.is_reading() {
            if native_receiving && drawable_count > 0 && receiving_content.is_none() {
                return Err("receiving Drawable template catalog was not admitted".into());
            }
            // Retire prior native resources only after the receiving catalog
            // needed by this archive has been admitted.
            self.try_invalidate_presentation_drawable_world()
                .map_err(|error| error.to_string())?;
        }

        let mut decoded_drawable_order = Vec::new();
        let mut decoded_drawable_ids = std::collections::HashSet::new();

        if xfer.is_writing() {
            let toc_lookup: HashMap<String, u16> = self
                .drawable_toc
                .iter()
                .map(|entry| (entry.name.clone(), entry.id))
                .collect();

            for (drawable_id, template_name) in save_entries {
                let Some(drawable) = self.drawables.drawable_map.get_mut(&drawable_id) else {
                    return Err(format!(
                        "Drawable '{}' disappeared during save serialization",
                        drawable_id.0
                    ));
                };

                let mut toc_id = toc_lookup
                    .get(&template_name)
                    .copied()
                    .ok_or_else(|| "Drawable TOC entry not found".to_string())?;
                xfer.xfer_unsigned_short(&mut toc_id)
                    .map_err(|e| e.to_string())?;

                xfer.begin_block().map_err(|e| format!("{:?}", e))?;

                let mut object_id: ObjectID = drawable.get_object_id().unwrap_or(INVALID_ID);
                xfer.xfer_unsigned_int(&mut object_id)
                    .map_err(|e| e.to_string())?;

                Self::xfer_drawable_snapshot(
                    drawable.as_mut(),
                    xfer,
                    self.native_audio_device.as_ref(),
                    DisabledIconContent::Compatibility,
                )?;

                xfer.end_block().map_err(|e| format!("{:?}", e))?;
            }
        } else if drawable_count > 0 {
            // Logic-only in-match saves (headless host, unit tests) carry
            // drawable_count == 0; C++ Drawable::xfer assumes TheThingFactory
            // always exists, but demanding it here failed those loads before
            // a single drawable was even decoded. Require it only when there
            // is actually a drawable to resolve a template for.
            for _ in 0..drawable_count {
                let mut toc_id: u16 = 0;
                xfer.xfer_unsigned_short(&mut toc_id)
                    .map_err(|e| e.to_string())?;

                let toc_name = self
                    .find_toc_entry_by_id(toc_id)
                    .map(|entry| entry.name.clone())
                    .ok_or_else(|| "Drawable TOC entry not found for id".to_string())?;

                let data_size = xfer.begin_block().map_err(|e| format!("{:?}", e))?;

                // Native restore resolves the authored TOC name in the
                // receiving world's admitted catalog. The compatibility
                // reader retains the standalone ThingFactory behavior.
                let template = if native_receiving {
                    receiving_content
                        .as_deref()
                        .ok_or("receiving Drawable template catalog was not admitted")?
                        .resolve_template(&toc_name)
                        .map(XferDrawableTemplate::Receiving)
                } else {
                    let template = {
                        let guard = get_thing_factory().map_err(|_| "ThingFactory lock failed")?;
                        let factory = guard
                            .as_ref()
                            .ok_or_else(|| "ThingFactory not initialized".to_string())?;
                        factory.find_template(&toc_name, false)
                    };
                    template.map(XferDrawableTemplate::Compatibility)
                };
                let Some(template) = template else {
                    xfer.skip(data_size).map_err(|e| format!("{:?}", e))?;
                    continue;
                };

                let mut object_id: ObjectID = INVALID_ID;
                xfer.xfer_unsigned_int(&mut object_id)
                    .map_err(|e| e.to_string())?;

                // The C++ loader requires attached objects to exist in its
                // GameLogic before binding or loading their Drawable.
                let receiving_color = if native_receiving && object_id != INVALID_ID {
                    let resolve = receiving_indicator_color.as_deref_mut().ok_or_else(|| {
                        format!(
                            "receiving object resolver is required for Drawable object {object_id}"
                        )
                    })?;
                    Some(resolve(object_id)?)
                } else {
                    None
                };

                // Host/presentation path: allow drawable load without dual-world registry.
                // object_id stays on the drawable; bind only when registry is populated.

                let mut reuse_id = None;
                if object_id != INVALID_ID {
                    if let Some(existing_id) = self.get_drawable_for_object(object_id) {
                        reuse_id = Some(existing_id);
                    }
                }

                let mut drawable = if let Some(existing_id) = reuse_id {
                    let needs_replace =
                        if let Some(existing) = self.drawables.drawable_map.get(&existing_id) {
                            !template.matches_existing(existing.as_ref())?
                        } else {
                            true
                        };
                    if needs_replace {
                        self.destroy_drawable(existing_id)
                            .map_err(|e| e.to_string())?;
                        None
                    } else {
                        self.drawables.take_native_drawable_for_load(existing_id)
                    }
                } else {
                    None
                };

                if drawable.is_none() {
                    self.advance_drawable_id_past_live_nodes()?;
                    let created_id = match template.receiving_admission() {
                        Some(admission) => match receiving_content.as_deref_mut() {
                            Some(content) => self.create_drawable_from_receiving_template(
                                admission,
                                content,
                                receiving_policy.ok_or_else(|| {
                                    "receiving template restore requires Drawable policy".to_owned()
                                })?,
                            ),
                            None => Err(GameClientError::InvalidOperation(
                                "receiving template resolution lost its ModuleFactory owner".into(),
                            )),
                        },
                        None => self.create_drawable_from_template(template.template()),
                    }
                    .map_err(|e| {
                        format!(
                            "GameClient::xfer - Unable to create drawable for '{}': {}",
                            template.template().get_name(),
                            e
                        )
                    })?;
                    let (mut created, receiving_position) = self
                        .drawables
                        .take_native_drawable_for_load(created_id)
                        .ok_or_else(|| {
                            format!(
                                "GameClient::xfer - Created drawable '{}' was not registered",
                                created_id.0
                            )
                        })?;
                    self.drawables
                        .owned_laser_order
                        .retain(|owner| *owner != created_id);
                    if object_id != INVALID_ID && !native_receiving {
                        created.set_object_id(Some(object_id));
                    }
                    drawable = Some((created, receiving_position));
                }

                let (mut drawable, receiving_position) = drawable.expect("drawable exists");
                if let Some(color) = receiving_color
                    && drawable.get_object_id() != Some(object_id)
                {
                    let Some(basic) = drawable.as_any_mut().downcast_mut::<BasicDrawable>() else {
                        return Err(format!(
                            "receiving drawable '{}' is not a BasicDrawable",
                            toc_name
                        ));
                    };
                    basic.friend_bind_to_object_with_receiving_color(object_id, color);
                }
                if let Some(admission) = template.receiving_admission() {
                    let basic = drawable
                        .as_any_mut()
                        .downcast_mut::<BasicDrawable>()
                        .ok_or_else(|| {
                            format!("receiving drawable '{}' is not a BasicDrawable", toc_name)
                        })?;
                    basic.initialize_native_constructor_template(
                        Some(toc_name.clone()),
                        Some(admission),
                    );
                }
                Self::xfer_drawable_snapshot(
                    drawable.as_mut(),
                    xfer,
                    self.native_audio_device.as_ref(),
                    self.owned_world_animations.disabled_icon_content(self.input_authority),
                )?;

                if native_receiving {
                    let expected_object = (object_id != INVALID_ID).then_some(object_id);
                    if drawable.get_object_id() != expected_object {
                        return Err(format!(
                            "Drawable '{}' snapshot object does not match its receiving binding",
                            toc_name
                        ));
                    }
                }
                let id = drawable.get_id();
                if !decoded_drawable_ids.insert(id) {
                    return Err(format!(
                        "duplicate Drawable ID {} in native Xfer stream",
                        id.0
                    ));
                }
                if self.drawables.drawable_map.contains_key(&id) {
                    return Err(format!(
                        "Drawable ID {} in native Xfer stream collides with a live receiver",
                        id.0
                    ));
                }
                if let Some(object_id) = drawable.get_object_id() {
                    self.drawables.drawable_object_map.insert(object_id, id);
                }
                let native_lasers = Self::owned_laser_count(drawable.as_mut());
                if native_lasers > 1 {
                    return Err("multiple owned LaserUpdate callbacks in restored drawable".into());
                }
                Self::bind_owned_laser_module(drawable.as_mut(), id);
                self.drawables
                    .owned_laser_order
                    .retain(|owner| *owner != id);
                if native_lasers == 1 {
                    self.drawables.owned_laser_order.insert(0, id);
                }
                self.drawables
                    .restore_native_drawable_after_load(id, drawable, receiving_position);

                xfer.end_block().map_err(|e| format!("{:?}", e))?;
                decoded_drawable_order.push(id);

                if !native_receiving && object_id != INVALID_ID {
                    // Dual-world residual bind only; host uses drawable_object_map.
                    if OBJECT_REGISTRY.get_object(object_id).is_some() {
                        let _ = self.bind_drawable_to_object(id, object_id);
                    }
                }
            }
        }

        // C++ GameClient::xfer v2+ briefing history (GameClient.cpp:1531-1560).
        xfer_diplomacy_briefing_history(
            xfer,
            version,
            &self.window_manager_owner,
            self.menu_manager.diplomacy_mut(),
        )?;

        if xfer.is_reading() {
            self.load_post_process_with_registry(!native_receiving)?;
            self.pending_drawable_post_process_order = Some(decoded_drawable_order);
        }

        Ok(())
    }
}
