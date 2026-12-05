/// Game client bridge for drawables/scorch marks and visual effects
pub struct TheGameClient;

impl TheGameClient {
    pub fn get() -> Option<&'static Self> {
        static CLIENT: TheGameClient = TheGameClient;
        Some(&CLIENT)
    }

    /// Synchronize the client frame counter with the logic frame.
    ///
    /// ## C++ Reference: GameLogic.cpp line 3596
    /// C++: TheGameClient->setFrame(now);
    pub fn set_frame(&self, _frame: UnsignedInt) {
        // In the full implementation, this would sync the drawable/camera
        // frame counter so client-side animations and effects advance
        // in lock-step with the simulation. The current Rust client-side
        // does not maintain a separate frame counter.
        let _ = _frame; // suppress unused warning until full implementation
    }

    fn terrain_unit_moved_info(object: &Object, frame: u32) -> TerrainUnitMovedInfo {
        let pos = *object.get_position();
        let (dir_x, dir_y) = object.get_unit_direction_vector_2d();
        let geom = object.get_geometry_info();
        TerrainUnitMovedInfo {
            object_id: object.get_id() as u32,
            x: pos.x,
            y: pos.y,
            z: pos.z,
            dir_x,
            dir_y,
            major_radius: geom.get_major_radius(),
            minor_radius: geom.get_minor_radius(),
            is_box: false,
            crusher_level: object.get_crusher_level() as i32,
            immobile: object.is_kind_of(crate::common::KindOf::Immobile),
            frame,
        }
    }

    fn dispatch_terrain_unit_moved(&self, info: TerrainUnitMovedInfo) {
        if let Some(hook) = get_terrain_unit_moved_hook() {
            hook(info);
        }
    }

    /// Notify the renderer immediately using the object already owned by the
    /// caller. This avoids reacquiring the registry lock when movement occurs
    /// under that object's write guard. The hook remains synchronous and may
    /// run while that guard is held; callbacks must not re-enter the same object.
    pub fn notify_terrain_object_moved_from(&self, object: &Object) {
        let info = Self::terrain_unit_moved_info(object, TheGameLogic::get_frame());
        self.dispatch_terrain_unit_moved(info);
    }

    /// Notify by ID for callers that do not already own the object.
    pub fn notify_terrain_object_moved(&self, object_id: ObjectID) {
        // C++ W3DGameClient.cpp:202 dispatches unitMoved synchronously.
        let Some(info) = OBJECT_REGISTRY.with_object(object_id, |object| {
            Self::terrain_unit_moved_info(object, TheGameLogic::get_frame())
        }) else {
            return;
        };
        self.dispatch_terrain_unit_moved(info);
    }
    /// C++ `W3DGameClient::createRayEffectByTemplate` visuals from W3DLaserDraw.
    pub fn ray_effect_template_visuals(template_name: &str) -> Option<RayEffectTemplateVisuals> {
        let template = TheThingFactory::find_template(template_name)?;
        laser_visuals_from_thing_template(template.as_ref())
    }

    /// C++ `TheThingFactory->newDrawable` + midpoint + `initLaser`.
    pub fn create_ray_effect_drawable(
        &self,
        template_name: &str,
        start: &Coord3D,
        end: &Coord3D,
    ) -> Option<u32> {
        let template = TheThingFactory::find_template(template_name)?;
        let id = self.create_drawable(template.as_ref());
        if id == 0 {
            return None;
        }
        let mid = Coord3D::new(
            (end.x - start.x) * 0.5 + start.x,
            (end.y - start.y) * 0.5 + start.y,
            (end.z - start.z) * 0.5 + start.z,
        );
        self.set_drawable_position(id, &mid);
        self.init_drawable_laser(id, start, end, 0);
        Some(id)
    }

    /// C++ `W3DGameClient::createRayEffectByTemplate` visuals from the
    /// explicit receiving world's ThingFactory namespace.
    pub fn ray_effect_template_visuals_in(
        stores: &crate::system::engine_stores::WorldServices,
        template_name: &str,
    ) -> Option<RayEffectTemplateVisuals> {
        let template = TheThingFactory::find_template_in(stores.common(), template_name)?;
        laser_visuals_from_thing_template(template.as_ref())
    }

    /// C++ `TheThingFactory->newDrawable` + midpoint + `initLaser`, all in
    /// the explicitly supplied receiving world.
    pub fn create_ray_effect_drawable_in(
        stores: &Arc<crate::system::engine_stores::WorldServices>,
        template_name: &str,
        start: &Coord3D,
        end: &Coord3D,
    ) -> Option<u32> {
        let template = TheThingFactory::find_template_in(stores.common(), template_name)?;
        let id = Self::create_drawable_in(stores, template.as_ref());
        if id == 0 {
            return None;
        }
        let mid = Coord3D::new(
            (end.x - start.x) * 0.5 + start.x,
            (end.y - start.y) * 0.5 + start.y,
            (end.z - start.z) * 0.5 + start.z,
        );
        Self::set_drawable_position_in(stores, id, &mid);
        Self::init_drawable_laser_in(stores, id, start, end, 0);
        Some(id)
    }

    fn set_drawable_position_in(
        stores: &crate::system::engine_stores::WorldServices,
        id: u32,
        position: &Coord3D,
    ) {
        let visuals = stores.client_visuals();
        let mut map = visuals.drawables.lock().unwrap();
        if let Some(state) = map.get_mut(&id) {
            state.position = *position;
            if let Some(drawable) = state.drawable.as_ref() {
                if let Ok(mut guard) = drawable.write() {
                    guard.set_transform(Matrix3D::from_translation(*position));
                }
            }
        }
    }

    /// C++ `LaserUpdate::initLaser` in the explicit receiving world.
    fn init_drawable_laser_in(
        stores: &crate::system::engine_stores::WorldServices,
        id: u32,
        start: &Coord3D,
        end: &Coord3D,
        growth_frames: i32,
    ) {
        let visuals = stores.client_visuals();
        {
            let mut map = visuals.drawables.lock().unwrap();
            if let Some(state) = map.get_mut(&id) {
                state.beam_start = Some(*start);
                state.beam_end = Some(*end);
                if growth_frames != 0 {
                    state.laser_growth_frames = Some(growth_frames);
                    state.laser_growth_start_frame = Some(stores.logic_frame());
                }
            }
        }

        let Some(drawable) = Self::get_drawable_arc_in(stores, id) else {
            return;
        };
        let Ok(guard) = drawable.read() else {
            return;
        };
        for module in guard.modules() {
            module.with_module(|module| {
                if let Some(laser) = module.get_laser_update_interface() {
                    laser.init_laser(
                        None,
                        None,
                        Some(start.to_array()),
                        Some(end.to_array()),
                        String::new(),
                        growth_frames,
                    );
                }
            });
        }
    }

    pub fn create_drawable(&self, template: &dyn crate::common::ThingTemplate) -> u32 {
        Self::create_drawable_in(&crate::system::engine_stores::active_services(), template)
    }

    pub fn create_drawable_in(
        stores: &Arc<crate::system::engine_stores::WorldServices>,
        template: &dyn crate::common::ThingTemplate,
    ) -> u32 {
        let visuals = stores.client_visuals();
        let id = Drawable::allocate_drawable_id_in(stores);
        let beam_width = template
            .as_any()
            .downcast_ref::<EngineThingTemplateAdapter>()
            .and_then(|adapter| {
                adapter.draw_modules.iter().find_map(|entry| {
                    if entry.name.as_str().eq_ignore_ascii_case("W3DLaserDraw") {
                        entry
                            .data
                            .read()
                            .as_any()
                            .downcast_ref::<W3DLaserDrawModuleData>()
                            .map(|data| data.outer_beam_width * 0.5)
                    } else {
                        None
                    }
                })
            });

        let model_name = template.get_model_name().to_string();
        let drawable_type = if template.is_kind_of(KindOf::Structure) {
            DrawableType::Static
        } else {
            DrawableType::Animated
        };
        let mut drawable = Drawable::new(id, INVALID_ID, model_name, drawable_type);
        drawable.bind_visual_owner(ClientVisualHandle::new(Arc::clone(stores)).downgrade());
        let drawable = Arc::new(RwLock::new(drawable));

        let module_thing: Arc<dyn ModuleThing> = Arc::new(DrawableThingHandle::new(&drawable));
        let mut drawable_modules: Vec<(
            ModuleInterfaceType,
            AsciiString,
            AsciiString,
            game_engine::common::thing::module::ModuleDataHandle,
            Box<dyn Module>,
        )> = Vec::new();

        {
            let factory_guard = stores.common().module_factory.lock();
            if let Some(factory) = factory_guard.as_ref() {
                for entry in template.get_draw_module_info().iter() {
                    let module_name = entry.name.clone();
                    let module_data = entry.data.clone();
                    let module_data_for_entry = module_data.clone();
                    let interface_mask = entry.interface_flags();

                    if factory.find_module_interface_mask(&module_name, ModuleType::Draw)
                        == ModuleInterfaceType::NONE
                    {
                        continue;
                    }

                    if let Ok(module) = factory.new_module(
                        module_thing.clone(),
                        &module_name,
                        module_data,
                        ModuleType::Draw,
                    ) {
                        drawable_modules.push((
                            interface_mask,
                            module_name.clone(),
                            entry.module_tag.clone(),
                            module_data_for_entry,
                            module,
                        ));
                    }
                }

                for entry in template.get_client_update_module_info().iter() {
                    let module_name = entry.name.clone();
                    let module_data = entry.data.clone();
                    let module_data_for_entry = module_data.clone();
                    let interface_mask = entry.interface_flags();

                    if factory.find_module_interface_mask(&module_name, ModuleType::ClientUpdate)
                        == ModuleInterfaceType::NONE
                    {
                        continue;
                    }

                    if let Ok(module) = factory.new_module(
                        module_thing.clone(),
                        &module_name,
                        module_data,
                        ModuleType::ClientUpdate,
                    ) {
                        drawable_modules.push((
                            interface_mask,
                            module_name.clone(),
                            entry.module_tag.clone(),
                            module_data_for_entry,
                            module,
                        ));
                    }
                }
            }
        }

        if !drawable_modules.is_empty() {
            if let Ok(mut guard) = drawable.write() {
                for (interface_mask, name, tag, module_data, module) in drawable_modules {
                    let _ = guard.add_module(interface_mask, name, tag, module_data, module);
                }
            }
        }
        let mut map = visuals.drawables.lock().unwrap();
        map.insert(
            id,
            DrawableState {
                template_name: template.get_name().to_string(),
                indicator_color: Color::default(),
                position: Coord3D::ZERO,
                orientation: 0.0,
                shroud_status_object_id: INVALID_ID,
                beam_start: None,
                beam_end: None,
                beam_width,
                laser_growth_frames: None,
                laser_growth_start_frame: None,
                projectile_stream: None,
                drawable: Some(Arc::clone(&drawable)),
                expiration_frame: None,
            },
        );
        id
    }
}

fn laser_visuals_from_thing_template(
    template: &dyn crate::common::ThingTemplate,
) -> Option<RayEffectTemplateVisuals> {
    template
        .as_any()
        .downcast_ref::<EngineThingTemplateAdapter>()
        .and_then(|adapter| {
            adapter.draw_modules.iter().find_map(|entry| {
                if !entry.name.as_str().eq_ignore_ascii_case("W3DLaserDraw") {
                    return None;
                }
                let guard = entry.data.read();
                let data = guard.as_any().downcast_ref::<W3DLaserDrawModuleData>()?;
                let a = if data.outer_color.a == 0 {
                    1.0
                } else {
                    data.outer_color.a as f32 / 255.0
                };
                Some(RayEffectTemplateVisuals {
                    outer_beam_width: data.outer_beam_width.max(0.05),
                    color: [
                        data.outer_color.r as f32 / 255.0,
                        data.outer_color.g as f32 / 255.0,
                        data.outer_color.b as f32 / 255.0,
                        a,
                    ],
                    texture_name: data.texture_name.to_string(),
                    max_intensity_frames: data.max_intensity_frames,
                    fade_frames: data.fade_frames,
                })
            })
        })
}

impl TheGameClient {
    pub fn destroy_drawable(&self, id: u32) {
        Self::destroy_drawable_in(&crate::system::engine_stores::active_services(), id);
    }

    pub fn destroy_drawable_in(stores: &Arc<crate::system::engine_stores::WorldServices>, id: u32) {
        Self::remove_drawable_in(stores, id, None);
    }

    pub(crate) fn remove_bound_drawable_in(
        stores: &crate::system::engine_stores::WorldServices,
        id: u32,
        drawable: &Arc<RwLock<Drawable>>,
    ) {
        Self::remove_drawable_in(stores, id, Some(drawable));
    }

    fn remove_drawable_in(
        stores: &crate::system::engine_stores::WorldServices,
        id: u32,
        expected: Option<&Arc<RwLock<Drawable>>>,
    ) {
        let visuals = stores.client_visuals();
        let removed = {
            let mut map = visuals.drawables.lock().unwrap();
            if expected.is_some_and(|expected| {
                !map.get(&id)
                    .and_then(|state| state.drawable.as_ref())
                    .is_some_and(|registered| Arc::ptr_eq(registered, expected))
            }) {
                return;
            }
            map.remove(&id)
        };
        let removed_drawable = removed
            .and_then(|state| state.drawable)
            .and_then(|drawable| drawable.read().ok().map(|guard| guard.get_object_id()));

        if let Some(object_id) = removed_drawable {
            if object_id != INVALID_ID {
                visuals.model_draw_frames.lock().unwrap().remove(&object_id);
            }
        }

        let mut tree_map = visuals.terrain_trees.lock().unwrap();
        let removed = tree_map.remove(&id).is_some();
        drop(tree_map);

        if removed {
            let hook = stores
                .terrain_tree_hook()
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clone();
            if let Some(hook) = hook {
                hook(TerrainTreeEvent::Remove(id));
            }
        }
    }

    pub fn set_drawable_indicator_color(&self, id: u32, color: Color) {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        let mut map = visuals.drawables.lock().unwrap();
        if let Some(state) = map.get_mut(&id) {
            state.indicator_color = color;
            if let Some(drawable) = state.drawable.as_ref() {
                if let Ok(mut guard) = drawable.write() {
                    guard.set_indicator_color(color);
                }
            }
        }
    }

    pub fn set_drawable_position(&self, id: u32, position: &Coord3D) {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        let mut map = visuals.drawables.lock().unwrap();
        if let Some(state) = map.get_mut(&id) {
            state.position = *position;
            if let Some(drawable) = state.drawable.as_ref() {
                if let Ok(mut guard) = drawable.write() {
                    guard.set_transform(Matrix3D::from_translation(*position));
                }
            }
        }
    }

    pub fn set_drawable_orientation(&self, id: u32, orientation: Real) {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        let mut map = visuals.drawables.lock().unwrap();
        if let Some(state) = map.get_mut(&id) {
            state.orientation = orientation;
            if let Some(drawable) = state.drawable.as_ref() {
                if let Ok(mut guard) = drawable.write() {
                    let translation = guard.get_position();
                    let rotation = glam::Quat::from_rotation_z(orientation);
                    let transform = Matrix3D::from_scale_rotation_translation(
                        glam::Vec3::ONE,
                        rotation,
                        glam::Vec3::new(translation.x, translation.y, translation.z),
                    );
                    guard.set_transform(transform);
                }
            }
        }
    }

    pub fn set_drawable_hidden(&self, id: u32, hidden: bool) {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        let mut map = visuals.drawables.lock().unwrap();
        if let Some(state) = map.get_mut(&id) {
            if let Some(drawable) = state.drawable.as_ref() {
                if let Ok(mut guard) = drawable.write() {
                    let _ = guard.set_drawable_hidden(hidden);
                }
            }
        }
    }

    pub fn set_drawable_shroud_status_object_id(&self, id: u32, object_id: ObjectID) {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        let mut map = visuals.drawables.lock().unwrap();
        if let Some(state) = map.get_mut(&id) {
            state.shroud_status_object_id = object_id;
        }
    }

    pub fn set_drawable_beam(&self, id: u32, start: &Coord3D, end: &Coord3D) {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        let mut map = visuals.drawables.lock().unwrap();
        if let Some(state) = map.get_mut(&id) {
            state.beam_start = Some(*start);
            state.beam_end = Some(*end);
        }
    }

    /// C++ `LaserUpdate::initLaser` on the drawable ClientUpdate module.
    pub fn init_drawable_laser(&self, id: u32, start: &Coord3D, end: &Coord3D, growth_frames: i32) {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        {
            let mut map = visuals.drawables.lock().unwrap();
            if let Some(state) = map.get_mut(&id) {
                state.beam_start = Some(*start);
                state.beam_end = Some(*end);
                if growth_frames != 0 {
                    state.laser_growth_frames = Some(growth_frames);
                    state.laser_growth_start_frame = Some(TheGameLogic::get_frame());
                }
            }
        }

        let Some(drawable) = self.get_drawable_arc(id) else {
            return;
        };
        let Ok(guard) = drawable.read() else {
            return;
        };
        for module in guard.modules() {
            module.with_module(|module| {
                if let Some(laser) = module.get_laser_update_interface() {
                    laser.init_laser(
                        None,
                        None,
                        Some(start.to_array()),
                        Some(end.to_array()),
                        String::new(),
                        growth_frames,
                    );
                }
            });
        }
    }

    /// C++ `LaserUpdate::setDecayFrames` on the drawable ClientUpdate module.
    pub fn set_drawable_laser_decay_frames(&self, id: u32, decay_frames: u32) {
        let Some(drawable) = self.get_drawable_arc(id) else {
            return;
        };
        let Ok(guard) = drawable.read() else {
            return;
        };
        for module in guard.modules() {
            module.with_module(|module| {
                if let Some(laser) = module.get_laser_update_interface() {
                    laser.set_decay_frames(decay_frames);
                }
            });
        }
    }

    /// C++ `LaserUpdate::getCurrentLaserRadius`.
    pub fn get_current_laser_radius(&self, id: u32) -> Option<Real> {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        let (template_width, growth_frames, growth_start) = {
            let map = visuals.drawables.lock().ok()?;
            let state = map.get(&id)?;
            (
                state.beam_width.unwrap_or(1.0),
                state.laser_growth_frames,
                state.laser_growth_start_frame,
            )
        };

        if let Some(drawable) = self.get_drawable_arc(id) {
            if let Ok(guard) = drawable.read() {
                for module in guard.modules() {
                    let mut scale = None;
                    module.with_module(|module| {
                        if let Some(client_update) = module.get_client_update_interface() {
                            client_update.client_update();
                        }
                        if let Some(laser) = module.get_laser_update_interface() {
                            scale = Some(laser.get_width_scale());
                        }
                    });
                    if let Some(scale) = scale {
                        return Some(template_width * scale);
                    }
                }
            }
        }

        Some(template_width * laser_width_scalar(growth_frames, growth_start))
    }

    pub fn set_drawable_projectile_stream(
        &self,
        id: u32,
        lines: Vec<Vec<Coord3D>>,
        texture_name: AsciiString,
        width: Real,
        tile_factor: Real,
        scroll_rate: Real,
    ) {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        let mut map = visuals.drawables.lock().unwrap();
        if let Some(state) = map.get_mut(&id) {
            state.projectile_stream = Some(ProjectileStreamState {
                lines,
                texture_name,
                width,
                tile_factor,
                scroll_rate,
            });
        }
    }

    pub fn get_drawable_projectile_stream(&self, id: u32) -> Option<ProjectileStreamState> {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        let map = visuals.drawables.lock().ok()?;
        map.get(&id)
            .and_then(|state| state.projectile_stream.clone())
    }

    /// Begin a new C++ `Drawable::draw()` bridge frame for one bound object.
    ///
    /// This clears the previous committed records before the hidden early-out
    /// in `Drawable::draw`, so stale model output cannot survive a hidden,
    /// stealth, or shroud-suppressed frame.
    pub fn begin_object_model_draw_frame(&self, object_id: ObjectID) {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        if object_id == INVALID_ID {
            return;
        }

        let mut frames = visuals.model_draw_frames.lock().unwrap();
        let frame = frames.entry(object_id).or_default();
        frame.active_source = None;
        frame.active = None;
        frame.committed.clear();
    }

    /// Start one actual DRAW-interface module invocation.  The outer drawable
    /// commits its active record only after that module has returned, allowing
    /// Truck/Police subclasses to refine their own base W3D result without
    /// overwriting an earlier module in the same frame.
    pub fn begin_active_object_model_draw(
        &self,
        object_id: ObjectID,
        source: ModelDrawSourceIdentity,
    ) {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        if object_id == INVALID_ID {
            return;
        }

        let mut frames = visuals.model_draw_frames.lock().unwrap();
        let frame = frames.entry(object_id).or_default();
        frame.active_source = Some(source);
        frame.active = None;
    }

    /// Replace the active result of the current draw-module invocation.
    /// Results without an enclosing `begin_active_object_model_draw` are
    /// discarded rather than creating an unbound, guessed association.
    pub fn set_active_object_model_draw(&self, object_id: ObjectID, model_draw: ModelDrawState) {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        if object_id == INVALID_ID {
            return;
        }

        let mut frames = visuals.model_draw_frames.lock().unwrap();
        let Some(frame) = frames.get_mut(&object_id) else {
            return;
        };
        if frame.active_source.is_some() {
            frame.active = Some(model_draw);
        }
    }

    /// Mutate only the active result of the current draw-module invocation.
    /// In particular, this never exposes previously committed module output to
    /// a wrapper whose base module did not publish a result.
    pub fn with_active_object_model_draw<R>(
        &self,
        object_id: ObjectID,
        func: impl FnOnce(&mut ModelDrawState) -> R,
    ) -> Option<R> {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        if object_id == INVALID_ID {
            return None;
        }

        let mut frames = visuals.model_draw_frames.lock().ok()?;
        let frame = frames.get_mut(&object_id)?;
        frame.active.as_mut().map(func)
    }

    pub fn set_object_wheel_info(&self, object_id: ObjectID, info: DrawWheelInfo) {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        if object_id == INVALID_ID {
            return;
        }
        if let Ok(mut map) = visuals.wheel_info.lock() {
            map.insert(object_id, info);
        }
    }

    pub fn get_object_wheel_info(&self, object_id: ObjectID) -> Option<DrawWheelInfo> {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        if object_id == INVALID_ID {
            return None;
        }
        visuals
            .wheel_info
            .lock()
            .ok()
            .and_then(|map| map.get(&object_id).copied())
    }

    /// Commit the active output after its enclosing draw module completes.
    pub fn commit_active_object_model_draw(&self, object_id: ObjectID, logic_drawable_id: u32) {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        if object_id == INVALID_ID {
            return;
        }

        let mut frames = visuals.model_draw_frames.lock().unwrap();
        let Some(frame) = frames.get_mut(&object_id) else {
            return;
        };
        let source = frame.active_source.take();
        let active = frame.active.take();
        if let (Some(source), Some(mut active)) = (source, active) {
            active.source = source;
            active.logic_drawable_id = logic_drawable_id;
            frame.committed.push(active);
        }
    }

    /// Read the complete ordered W3D model output for a gameplay object.
    /// The client `DrawableID` map is intentionally not consulted here.
    pub fn object_model_draws(&self, object_id: ObjectID) -> Vec<ModelDrawState> {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        if object_id == INVALID_ID {
            return Vec::new();
        }

        visuals
            .model_draw_frames
            .lock()
            .ok()
            .and_then(|frames| frames.get(&object_id).map(|frame| frame.committed.clone()))
            .unwrap_or_default()
    }

    /// Build the exact logic-side input record available to a W3D ghost
    /// snapshot provider for one object.
    ///
    /// This is intentionally a source bridge, not a final
    /// `W3DGhostSnapshotCapture`: the logic side has the current Drawable
    /// transform/geometry and committed W3DModelDraw records, but it does not
    /// own the cloned W3D render object (class, object color/scale, and
    /// per-sub-object transforms). A device adapter must materialize those
    /// fields before registering the final capture hook.
    pub fn object_w3d_ghost_snapshot_source(
        &self,
        object_id: ObjectID,
    ) -> Option<crate::object::w3d_ghost_object::W3DGhostSnapshotCaptureSource> {
        if object_id == INVALID_ID {
            return None;
        }

        let object = TheGameLogic::find_object_by_id(object_id)?;
        let (drawable, geometry, position, angle) = {
            let object_guard = object.read().ok()?;
            (
                object_guard.get_drawable()?,
                object_guard.get_geometry_info().clone(),
                *object_guard.get_position(),
                object_guard.get_orientation(),
            )
        };

        let drawable_guard = drawable.read().ok()?;
        let drawable_id = drawable_guard.get_drawable_id();
        let world_scale = drawable_guard.get_world_scale();
        let source = crate::object::w3d_ghost_object::W3DGhostSnapshotCaptureSource {
            object_id,
            drawable_id,
            drawable_effectively_hidden: drawable_guard.is_drawable_effectively_hidden(),
            drawable_transform: crate::object::w3d_ghost_object::Matrix3x4::from_logic_matrix(
                drawable_guard.get_transform_matrix(),
            ),
            drawable_scale: [world_scale.x, world_scale.y, world_scale.z],
            model_draws: self.object_model_draws(object_id),
            geometry: crate::object::w3d_ghost_object::ParentGeometrySnapshot {
                geometry_type: crate::common::types::geometry_type_to_u32(
                    geometry.get_geometry_type(),
                ),
                is_small: geometry.get_is_small(),
                major_radius: geometry.get_major_radius(),
                minor_radius: geometry.get_minor_radius(),
                position: [position.x, position.y, position.z],
                angle,
            },
        };
        Some(source)
    }

    /// Remove all retained bridge state for an object that is being destroyed
    /// or rebound.  This is separate from `destroy_drawable`, because a
    /// DrawableID is not an ObjectID.
    pub fn clear_object_model_draws(&self, object_id: ObjectID) {
        Self::clear_object_model_draws_in(
            &crate::system::engine_stores::active_services(),
            object_id,
        );
    }

    pub(crate) fn clear_object_model_draws_in(
        stores: &crate::system::engine_stores::WorldServices,
        object_id: ObjectID,
    ) {
        let visuals = stores.client_visuals();
        if object_id != INVALID_ID {
            visuals.model_draw_frames.lock().unwrap().remove(&object_id);
        }
    }

    pub fn find_drawable_by_id(&self, id: u32) -> Option<DrawableState> {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        let map = visuals.drawables.lock().ok()?;
        map.get(&id).cloned()
    }

    /// Wave 1006: dual-world residual — count of host drawable state entries.
    pub fn drawable_count(&self) -> usize {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        visuals.drawables.lock().ok().map(|m| m.len()).unwrap_or(0)
    }

    /// Client-only drawables (RallyPointMarker) keyed by leftover drawable state.
    pub fn leftover_drawables_named(&self, template: &str) -> Vec<(u32, DrawableState)> {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        let Ok(map) = visuals.drawables.lock() else {
            return Vec::new();
        };
        map.iter()
            .filter(|(_, state)| state.template_name.eq_ignore_ascii_case(template))
            .map(|(id, state)| (*id, state.clone()))
            .collect()
    }

    /// C++ `GameClient::xfer` objectless drawables (`objectID == INVALID_ID`).
    /// PUC beams, jet lock-on, Chinook ropes, prison visuals, and FX tracers
    /// live here rather than on a host Object.
    pub fn snapshot_objectless_drawables(&self) -> Vec<(u32, DrawableState)> {
        ClientVisualHandle::new(crate::system::engine_stores::active_services())
            .snapshot_objectless_drawables()
    }

    /// Drop objectless DRAWABLE_STATE rows so load can replace the C++ list.
    pub fn clear_objectless_drawables(&self) {
        let ids: Vec<u32> = self
            .snapshot_objectless_drawables()
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        for id in ids {
            self.destroy_drawable(id);
        }
    }

    fn rekey_drawable_in(
        stores: &Arc<crate::system::engine_stores::WorldServices>,
        from: u32,
        to: u32,
    ) {
        let visuals = stores.client_visuals();
        if from == to || to == 0 {
            return;
        }
        let Ok(mut map) = visuals.drawables.lock() else {
            return;
        };
        let Some(mut state) = map.remove(&from) else {
            return;
        };
        if let Some(drawable) = state.drawable.as_ref() {
            if let Ok(mut guard) = drawable.write() {
                guard.set_drawable_id(to);
            }
        }
        map.insert(to, state);
        Drawable::retain_restored_drawable_id(stores, to);
    }

    /// Recreate one objectless drawable at the saved DrawableID so leftover
    /// PUC / Jet / Chinook / Prison IDs rematch after load.
    pub fn restore_objectless_drawable(&self, saved_id: u32, state: &DrawableState) {
        Self::restore_objectless_drawable_in(
            &crate::system::engine_stores::active_services(),
            saved_id,
            state,
        );
    }

    fn restore_objectless_drawable_in(
        stores: &Arc<crate::system::engine_stores::WorldServices>,
        saved_id: u32,
        state: &DrawableState,
    ) {
        if saved_id == 0 || state.template_name.trim().is_empty() {
            return;
        }
        let exists = stores
            .client_visuals()
            .drawables
            .lock()
            .ok()
            .is_some_and(|map| map.contains_key(&saved_id));
        if !exists {
            let Some(template) = TheThingFactory::find_template(state.template_name.as_str())
            else {
                return;
            };
            let created = Self::create_drawable_in(stores, template.as_ref());
            if created == 0 {
                return;
            }
            if created != saved_id {
                Self::rekey_drawable_in(stores, created, saved_id);
            }
        }

        // Keep the C++ xfer restoration sequence: position transform first,
        // then orientation transform, followed by shroud/beam/lifetime fields.
        let Ok(mut map) = stores.client_visuals().drawables.lock() else {
            return;
        };
        let Some(restored) = map.get_mut(&saved_id) else {
            return;
        };
        restored.position = state.position;
        if let Some(drawable) = restored.drawable.as_ref() {
            if let Ok(mut guard) = drawable.write() {
                guard.set_transform(Matrix3D::from_translation(state.position));
            }
        }
        restored.orientation = state.orientation;
        if let Some(drawable) = restored.drawable.as_ref() {
            if let Ok(mut guard) = drawable.write() {
                let translation = guard.get_position();
                let rotation = glam::Quat::from_rotation_z(state.orientation);
                guard.set_transform(Matrix3D::from_scale_rotation_translation(
                    glam::Vec3::ONE,
                    rotation,
                    glam::Vec3::new(translation.x, translation.y, translation.z),
                ));
            }
        }
        restored.shroud_status_object_id = state.shroud_status_object_id;
        if let (Some(start), Some(end)) = (state.beam_start, state.beam_end) {
            restored.beam_start = Some(start);
            restored.beam_end = Some(end);
        }
        if let Some(frame) = state.expiration_frame {
            restored.expiration_frame = Some(frame);
        }
    }

    pub fn restore_objectless_drawables(
        &self,
        entries: impl IntoIterator<Item = (u32, DrawableState)>,
    ) {
        for (id, state) in entries {
            self.restore_objectless_drawable(id, &state);
        }
    }

    pub fn get_drawable_beam_width(&self, id: u32) -> Option<Real> {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        let map = visuals.drawables.lock().ok()?;
        map.get(&id).and_then(|state| state.beam_width)
    }

    pub fn get_drawable_arc(&self, id: u32) -> Option<Arc<RwLock<Drawable>>> {
        Self::get_drawable_arc_in(&crate::system::engine_stores::active_services(), id)
    }

    pub fn get_drawable_arc_in(
        stores: &crate::system::engine_stores::WorldServices,
        id: u32,
    ) -> Option<Arc<RwLock<Drawable>>> {
        let visuals = stores.client_visuals();
        let map = visuals.drawables.lock().ok()?;
        map.get(&id)
            .and_then(|state| state.drawable.as_ref().cloned())
    }

    pub(crate) fn rekey_restored_drawable(
        stores: &crate::system::engine_stores::WorldServices,
        drawable: &Arc<RwLock<Drawable>>,
        provisional: u32,
    ) -> Result<(), &'static str> {
        let saved = drawable
            .read()
            .map_err(|_| "saved Drawable poisoned")?
            .get_drawable_id();
        if saved == provisional {
            return Ok(());
        }
        let mut drawables = stores
            .client_visuals()
            .drawables
            .lock()
            .map_err(|_| "Drawable index poisoned")?;
        let provisional_is_registered = drawables
            .get(&provisional)
            .and_then(|state| state.drawable.as_ref())
            .is_some_and(|registered| Arc::ptr_eq(registered, drawable));
        if saved == INVALID_ID {
            if provisional_is_registered {
                drawables.remove(&provisional);
            }
            return Ok(());
        }
        if !provisional_is_registered || drawables.contains_key(&saved) {
            drop(drawables);
            drawable
                .write()
                .map_err(|_| "saved Drawable poisoned")?
                .set_drawable_id(provisional);
            return Err("Drawable index cannot replace provisional identity");
        }
        let state = drawables
            .remove(&provisional)
            .expect("validated provisional Drawable");
        drawables.insert(saved, state);
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn register_drawable_arc_for_test(&self, id: u32, drawable: Arc<RwLock<Drawable>>) {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        let position = drawable
            .read()
            .ok()
            .map(|guard| guard.get_position())
            .unwrap_or(Coord3D::ZERO);
        let mut map = visuals.drawables.lock().unwrap();
        map.insert(
            id,
            DrawableState {
                template_name: "TestDrawable".to_string(),
                indicator_color: Color::default(),
                position,
                orientation: 0.0,
                shroud_status_object_id: INVALID_ID,
                beam_start: None,
                beam_end: None,
                beam_width: None,
                laser_growth_frames: None,
                laser_growth_start_frame: None,
                projectile_stream: None,
                drawable: Some(drawable),
                expiration_frame: None,
            },
        );
    }

    /// C++ `W3DTreeDraw::reactToTransformChange` reads `getDrawable()` current
    /// pose (`W3DTreeDraw.cpp:115-127`). Prefer a non-blocking drawable read so
    /// a caller already holding the drawable write lock (set_transform) can
    /// still fall back to the last bridged DRAWABLE_STATE pose.
    pub fn drawable_pose_for_tree(&self, id: u32) -> Option<(Coord3D, Real, Real)> {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        if id == INVALID_ID {
            return None;
        }
        let map = visuals.drawables.lock().ok()?;
        let state = map.get(&id)?;
        if let Some(drawable) = state.drawable.as_ref() {
            if let Ok(guard) = drawable.try_read() {
                let pos = guard.get_position();
                let transform = guard.get_transform_matrix();
                let (_, rotation, _) = transform.to_scale_rotation_translation();
                let (_, _, angle) = rotation.to_euler(glam::EulerRot::XYZ);
                let scale = guard.get_instance_scale();
                return Some((pos, angle, scale));
            }
        }
        Some((state.position, state.orientation, 1.0))
    }

    #[cfg(test)]
    pub(crate) fn seed_drawable_pose_for_test(
        &self,
        id: u32,
        position: Coord3D,
        orientation: Real,
    ) {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        let mut map = visuals.drawables.lock().unwrap();
        if let Some(state) = map.get_mut(&id) {
            state.position = position;
            state.orientation = orientation;
            return;
        }
        map.insert(
            id,
            DrawableState {
                template_name: "TestTree".to_string(),
                indicator_color: Color::default(),
                position,
                orientation,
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

    pub fn set_drawable_expiration_date(&self, id: u32, frame: UnsignedInt) {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        let mut map = visuals.drawables.lock().unwrap();
        if let Some(state) = map.get_mut(&id) {
            state.expiration_frame = Some(frame);
        }
    }

    pub fn set_drawable_expiration_date_in(
        stores: &crate::system::engine_stores::WorldServices,
        id: u32,
        frame: UnsignedInt,
    ) {
        let visuals = stores.client_visuals();
        let mut map = visuals.drawables.lock().unwrap();
        if let Some(state) = map.get_mut(&id) {
            state.expiration_frame = Some(frame);
        }
    }

    pub fn update_drawables(&self, frame: UnsignedInt) {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        let mut map = visuals.drawables.lock().unwrap();
        let expired: Vec<u32> = map
            .iter()
            .filter_map(|(id, state)| {
                if let Some(expiration) = state.expiration_frame {
                    if frame >= expiration {
                        return Some(*id);
                    }
                }
                None
            })
            .collect();

        for id in expired {
            map.remove(&id);
            let removed_tree = {
                let mut tree_map = visuals.terrain_trees.lock().unwrap();
                tree_map.remove(&id).is_some()
            };
            if removed_tree {
                if let Some(hook) = get_terrain_tree_hook() {
                    hook(TerrainTreeEvent::Remove(id));
                }
            }
        }
    }

    pub fn add_scorch(&self, _pos: &Coord3D, _size: Real, _scorch_type: i32) {
        if let Some(hook) = get_scorch_hook() {
            hook(_pos, _size, _scorch_type);
        }
    }

    pub fn get_animation_duration_ms(&self, animation_name: &str) -> Option<Real> {
        let hook = get_animation_metadata_hook()?;
        if animation_name.trim().is_empty() {
            return None;
        }
        hook(animation_name)
    }

    pub fn add_tree(
        &self,
        drawable_id: u32,
        location: &Coord3D,
        scale: Real,
        angle: Real,
        random_scale_amount: Real,
        module_data: &W3DTreeDrawModuleData,
    ) {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        if drawable_id == INVALID_ID {
            return;
        }

        let registration = TerrainTreeRegistration {
            drawable_id,
            location: *location,
            scale,
            angle,
            random_scale_amount,
            module_data: module_data.clone(),
        };

        let mut tree_map = visuals.terrain_trees.lock().unwrap();
        tree_map.insert(drawable_id, registration.clone());
        drop(tree_map);

        if let Some(hook) = get_terrain_tree_hook() {
            hook(TerrainTreeEvent::Add(registration));
        }
    }

    pub fn remove_tree(&self, drawable_id: u32) {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        if drawable_id == INVALID_ID {
            return;
        }

        if let Ok(mut tree_map) = visuals.terrain_trees.lock() {
            tree_map.remove(&drawable_id);
        }

        if let Some(hook) = get_terrain_tree_hook() {
            hook(TerrainTreeEvent::Remove(drawable_id));
        }
    }

    pub fn get_registered_tree(&self, drawable_id: u32) -> Option<TerrainTreeRegistration> {
        let stores = crate::system::engine_stores::active_services();
        let visuals = stores.client_visuals();
        let tree_map = visuals.terrain_trees.lock().ok()?;
        tree_map.get(&drawable_id).cloned()
    }
}

#[cfg(test)]
mod drawable_rekey_tests {
    use super::*;
    use crate::common::DefaultThingTemplate;
    use crate::system::engine_stores::{new_world_services, with_world_services};

    #[test]
    fn restored_drawable_id_advances_only_the_receiving_world() {
        let receiving = new_world_services();
        let peer = new_world_services();
        let template = DefaultThingTemplate::new("ObjectlessDraw".to_string());
        with_world_services(&peer, || {
            let received = TheGameClient::create_drawable_in(&receiving, &template);
            let peer_id = TheGameClient::create_drawable_in(&peer, &template);
            assert_eq!(received, peer_id);

            let restored = received + 100;
            TheGameClient::rekey_drawable_in(&receiving, received, restored);
            assert_eq!(
                TheGameClient::create_drawable_in(&receiving, &template),
                restored + 1,
                "the receiving world's next allocation follows the restored ID"
            );
            assert_eq!(
                TheGameClient::create_drawable_in(&peer, &template),
                peer_id + 1,
                "the active peer retains its own allocation sequence"
            );
        });
    }
}
