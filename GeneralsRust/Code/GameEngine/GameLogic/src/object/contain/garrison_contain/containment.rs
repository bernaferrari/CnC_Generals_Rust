impl GarrisonContain {
    fn garrison_point_object(&self, point_index: usize) -> Option<Arc<RwLock<Object>>> {

        let id = self.garrison_point_data.get(point_index)?.object_id;
        if id == INVALID_ID {
            return None;
        }
        self.base.objects().get_object(id)
    }

    /// Create a new GarrisonContain module
    pub fn new(
        object: Weak<RwLock<Object>>,
        module_data: ModuleDataHandle,
    ) -> GameResult<Self> {
        let data = ModuleDataView::new(module_data.clone(), |data| {
            data.downcast_ref::<ContainModuleDataAdapter<GarrisonContainModuleData>>()
                .expect("garrison contain module data has an incompatible type").contain_data()
        });
        drop(data.read());
        let base = OpenContain::new(object.clone(), module_data)?;

        Ok(Self {
            base,
            module_data: data,
            original_team: None,
            garrison_point_data: std::array::from_fn(|_| GarrisonPointData::default()),
            garrison_points_in_use: 0,
            garrison_points: [[Coord3D::default(); MAX_GARRISON_POINTS];
                MAX_GARRISON_POINT_CONDITIONS],
            exit_rally_point: Coord3D::default(),
            station_point_list: Vec::new(),
            station_garrison_points_initialized: false,
            garrison_points_initialized: false,
            hide_garrisoned_state_from_non_allies: false,
            rally_valid: false,
            evac_disposition: EvacDisposition::BurstFromCenter,
            object_id: object
                .upgrade()
                .and_then(|arc| arc.read().ok().map(|g| g.get_id()))
                .unwrap_or(crate::common::INVALID_ID),
        })
    }

    /// Get the object this module belongs to
    pub fn get_object_id(&self) -> ObjectID {
        self.object_id
    }

    fn with_owner_object<R>(&self, f: impl FnOnce(&Object) -> R) -> Option<R> {
        let id = self.get_object_id();
        if id == crate::common::INVALID_ID {
            return None;
        }
        self.base.objects().with_object(id, f)
    }

    fn with_owner_object_mut<R>(&self, f: impl FnOnce(&mut Object) -> R) -> Option<R> {
        let id = self.get_object_id();
        if id == crate::common::INVALID_ID {
            return None;
        }
        self.base.objects().with_object_mut(id, f)
    }

    /// Short-lived Arc resolve; prefer `with_owner_object` / `get_object_id`.
    pub fn get_object(&self) -> Option<Arc<RwLock<Object>>> {

        let id = self.get_object_id();
        if id == crate::common::INVALID_ID {
            return None;
        }
        self.base.objects().get_object(id)
    }

    /// Update method called once per frame
    /// C++ reference: GarrisonContain::update() lines 180-220
    pub fn update(&mut self) -> GameResult<UpdateSleepTime> {

        if let Err(err) = self.base.update() {
            log::warn!("GarrisonContain::update base update failed: {}", err);
        }

        let contained_ids = self.base.get_contained_object_ids().to_vec();
        for object_id in contained_ids {
            let is_dead = self.base.objects()
                .with_object(object_id, |guard| guard.is_effectively_dead())
                .unwrap_or(false);
            if is_dead {
                // C++ GarrisonContain.cpp:909 calls removeFromContain(contained) with
                // default exposeStealthUnits = FALSE (OpenContain.h:135).
                if let Err(err) = self.remove_from_contain(object_id, false) {
                    log::warn!(
                        "GarrisonContain::update failed to remove dead {}: {}",
                        object_id,
                        err
                    );
                    continue;
                }
                if let Some(obj) = self.base.objects().get_object(object_id) {
                    if let Ok(mut contained) = obj.try_write() {
                        contained.set_safe_occlusion_frame(
                            self.base.logic_frame()
                                + crate::common::LOGICFRAMES_PER_SECOND * 1000,
                        );
                    } else {
                        log::warn!(
                            "GarrisonContain::update occlusion lock busy for {}",
                            object_id
                        );
                    }
                }
            }
        }

        // Match objects to garrison points (includes effects/targets)
        if let Err(err) = self.match_objects_to_garrison_points() {
            log::warn!("GarrisonContain::update match points failed: {}", err);
        }

        // C++ line 185-195: Heal objects if configured to do so
        let (do_heal, heal_frames) = {
            let data = self.module_data.read();
            (data.do_heal_objects, data.frames_for_full_heal)
        };
        if do_heal {
            if let Err(err) = self.heal_objects(heal_frames) {
                log::warn!("GarrisonContain::update heal failed: {}", err);
            }
        }

        // Move objects with this container if mobile garrison
        let mobile_garrison = self.module_data.read().mobile_garrison;
        if mobile_garrison && self.with_owner_object(|owner| owner.is_mobile()).unwrap_or(false)
        {
            if let Err(err) = self.move_objects_with_me() {
                log::warn!("GarrisonContain::update move failed: {}", err);
            }
        }

        Ok(UpdateSleepTime::None)
    }

    /// Check if this is a garrisonable unit
    pub fn is_garrisonable(&self) -> bool {
        true
    }

    /// Check if this container can be busted by a bunker buster
    pub fn is_bustable(&self) -> bool {
        true
    }

    /// Check if immune to clear building attacks (toxins, fire, etc.)
    /// Matches C++ GarrisonContain::isImmuneToClearBuildingAttacks
    pub fn is_immune_to_clear_building_attacks(&self) -> bool {
        self.module_data.read().immune_to_clear_building_attacks
    }

    /// Check if this is a heal container (not a transport)
    pub fn is_heal_contain(&self) -> bool {
        false
    }

    /// Check if this is a tunnel container
    pub fn is_tunnel_contain(&self) -> bool {
        false
    }

    /// Check if passenger is allowed to fire
    pub fn is_passenger_allowed_to_fire(&self, id: Option<ObjectId>) -> bool {
        let _ = id;
        if self
            .with_owner_object(|owner| owner.is_disabled_by_type(DisabledType::DisabledSubdued))
            .unwrap_or(false)
        {
            return false;
        }
        true
    }

    /// Check if this is an enclosing container for the given object
    pub fn is_enclosing_container_for(&self, obj: &Object) -> bool {
        self.is_enclosing_container_for_internal(Some(obj))
    }

    fn is_enclosing_container_for_any(&self) -> bool {
        self.is_enclosing_container_for_internal(None)
    }

    fn is_enclosing_container_for_internal(&self, _obj: Option<&Object>) -> bool {
        self.module_data.read().is_enclosing_container
    }

    /// Check if this is a special overlord style container
    pub fn is_special_overlord_style_container(&self) -> bool {
        false
    }

    /// Add object to containment using garrison virtual callbacks.
    pub fn add_to_contain(&mut self, obj_id: ObjectID) -> GameResult<()> {

        let obj = self.base.objects()
            .get_object(obj_id)
            .ok_or("Contain object not found")?;
        if super::should_cancel_containment_after_booby_trap(
            &self.base.objects(),
            {
                let id = self.get_object_id();
                if id == crate::common::INVALID_ID {
                    None
                } else {
                    Some(id)
                }
            },
            obj_id,
        ) {
            return Ok(());
        }

        let Ok(obj_guard) = obj.try_read() else {
            return Err(GameError::LockError.into());
        };
        let was_selected = obj_guard
            .get_drawable()
            .and_then(|drawable| drawable.try_read().ok().map(|draw| draw.is_selected()))
            .unwrap_or(false);
        if !self.is_valid_container_for(&obj_guard, true) {
            return Err("Object not valid for this container".into());
        }
        let already_listed = self.base.get_contained_object_ids().contains(&obj_id);
        let contained_by = obj_guard.get_contained_by();
        if contained_by.is_some() && (already_listed || contained_by != Some(self.get_object_id()))
        {
            return Ok(());
        }
        let should_hide = self.is_enclosing_container_for_internal(Some(&obj_guard));
        drop(obj_guard);

        self.base.add_to_contain_list(obj_id)?;

        if should_hide {
            let _ = self.base.add_or_remove_obj_from_world(obj_id, false);
        }

        self.redeploy_occupants()?;
        if let Err(err) = self.on_containing(obj_id, was_selected) {
            self.base.unlink_contained_id(obj_id);
            if should_hide {
                let _ = self.base.add_or_remove_obj_from_world(obj_id, true);
            }
            let _ = self.redeploy_occupants();
            return Err(err);
        }
        self.base.do_load_sound();
        Ok(())
    }

    /// Remove object from containment using garrison virtual callbacks.
    pub fn remove_from_contain(
        &mut self,
        obj_id: ObjectID,
        expose_stealth_units: bool,
    ) -> GameResult<()> {

        let obj = self.base.objects()
            .get_object(obj_id)
            .ok_or("Contain object not found")?;
        let owner_id = self.get_object_id();
        if owner_id != crate::common::INVALID_ID {
            let Ok(obj_guard) = obj.try_read() else {
                return Err(GameError::LockError.into());
            };
            if obj_guard.get_contained_by() != Some(owner_id) {
                return Ok(());
            }
        }

        let Some(stealth_garrison) = self.base.remove_from_contain_list(obj_id) else {
            return Err(GameError::LockError.into());
        };

        if expose_stealth_units {
            if let Ok(obj_guard) = obj.try_read() {
                if let Some(stealth) = obj_guard.get_stealth() {
                    if let Ok(mut stealth_guard) = stealth.try_lock() {
                        stealth_guard.mark_as_detected();
                    } else {
                        log::warn!(
                            "GarrisonContain::remove_from_contain stealth lock busy for {}",
                            obj_id
                        );
                    }
                }
            } else {
                log::warn!(
                    "GarrisonContain::remove_from_contain stealth read busy for {}",
                    obj_id
                );
            }
        }

        self.base.do_unload_sound();

        // C++ OpenContain.cpp:639-659: world re-add, setPosition(container pos),
        // setLayer(container layer), THEN onRemoving/onRemovedFrom so GarrisonContain's
        // ground-Z correction for non-enclosing garrisons is the final word.
        let enclosing = obj
            .try_read()
            .map(|guard| self.is_enclosing_container_for_internal(Some(&guard)))
            .unwrap_or(false);
        if enclosing {
            let _ = self.base.add_or_remove_obj_from_world(obj_id, true);
        }
        let owner_id = self.get_object_id();
        if owner_id != crate::common::INVALID_ID {
            if let Some(owner_arc) = self.base.objects().get_object(owner_id) {
                if let Ok(owner_guard) = owner_arc.try_read() {
                    let pos = *owner_guard.get_position();
                    let layer = owner_guard.get_layer();
                    drop(owner_guard);
                    if let Ok(mut obj_guard) = obj.try_write() {
                        if enclosing {
                            if let Err(err) = obj_guard.set_position(&pos) {
                                log::warn!(
                                    "GarrisonContain::remove_from_contain failed to place object {}: {}",
                                    obj_guard.get_id(),
                                    err
                                );
                            }
                        }
                        obj_guard.set_layer(layer);
                    }
                }
            }
        }

        if let Err(err) = self.on_removing(obj_id) {
            let _ = self.base.add_to_contain_list_id(obj_id, stealth_garrison);
            if enclosing {
                let _ = self.base.add_or_remove_obj_from_world(obj_id, false);
            }
            return Err(err);
        }

        if let Err(err) = self.base.note_removed_from(obj_id) {
            let _ = self.base.add_to_contain_list_id(obj_id, stealth_garrison);
            if enclosing {
                let _ = self.base.add_or_remove_obj_from_world(obj_id, false);
            }
            return Err(err);
        }
        Ok(())
    }

    /// Remove all contained objects
    pub fn remove_all_contained(&mut self, expose_stealth_units: bool) -> GameResult<()> {
        if self.base.get_contain_count() > 0 {
            self.validate_rally_point()?;
        }
        let object_ids = self.base.get_contained_object_ids().to_vec();
        for object_id in object_ids {
            if let Err(err) = self.remove_from_contain(object_id, expose_stealth_units) {
                log::warn!(
                    "GarrisonContain::remove_all_contained failed for {}: {}",
                    object_id,
                    err
                );
            }
        }
        if let Err(err) = self.recalc_apparent_controlling_player() {
            log::warn!(
                "GarrisonContain::remove_all_contained recalc failed: {}",
                err
            );
        }
        Ok(())
    }

    /// Exit object via door
    pub fn exit_object_via_door(
        &mut self,
        exit_id: ObjectID,
        exit_door: ExitDoorType,
    ) -> GameResult<()> {

        let _ = exit_door;
        let exit_obj = self.base.objects()
            .get_object(exit_id)
            .ok_or("exit object not found")?;
        // C++ removeFromContain defaults exposeStealthUnits = FALSE.
        self.remove_from_contain(exit_id, false)?;

        let owner_id = self.get_object_id();
        if owner_id == crate::common::INVALID_ID {
            if let Err(err) = self.recalc_apparent_controlling_player() {
                log::warn!(
                    "GarrisonContain::exit_object_via_door recalc failed: {}",
                    err
                );
            }
            return Ok(());
        }

        let evac = self.evac_disposition;
        let enclosing = exit_obj
            .try_read()
            .ok()
            .map(|g| self.is_enclosing_container_for(&*g))
            .unwrap_or(false);
        let mut exit_loco = None;
        if let Some(ai) = exit_obj
            .try_read()
            .ok()
            .and_then(|exit_guard| exit_guard.get_ai_update_interface())
        {
            ai.with_cur_locomotor(&mut |loco| exit_loco = Some(loco.clone()));
        }

        let Some((mut start_pos, mut end_pos, exit_angle, left_or_right)) =
            self.with_owner_object(|owner| {
                let mut start_pos = *owner.get_position();
                let exit_angle = owner.get_orientation();

                // C++ cliff-bunker walk: if the rider cannot stand at the
                // building origin, try front then back along facing.
                if let Some(loco) = exit_loco.as_ref() {
                    if !Self::valid_ground_terrain(loco, &start_pos) {
                        let offset = owner.get_geometry_info().get_major_radius();
                        start_pos.x -= offset * exit_angle.cos();
                        start_pos.y -= offset * exit_angle.sin();
                        if !Self::valid_ground_terrain(loco, &start_pos) {
                            start_pos.x += 2.0 * offset * exit_angle.cos();
                            start_pos.y += 2.0 * offset * exit_angle.sin();
                            if !Self::valid_ground_terrain(loco, &start_pos) {
                                start_pos = *owner.get_position();
                            }
                        }
                    }
                }

                let left_or_right =
                    matches!(evac, EvacDisposition::ToLeft | EvacDisposition::ToRight);
                let mut end_pos = start_pos;
                if left_or_right {
                    let geom = owner.get_geometry_info();
                    let (door, walk) = generals_sim::garrison::side_evacuation_offsets(
                        geom.get_major_radius(),
                        geom.get_minor_radius(),
                        matches!(evac, EvacDisposition::ToLeft),
                        get_game_logic_random_value_real,
                    );
                    start_pos = Self::transform_local(owner, Coord3D::new(door.x, door.y, 0.0));
                    end_pos = Self::transform_local(owner, Coord3D::new(walk.x, walk.y, 0.0));
                }

                (start_pos, end_pos, exit_angle, left_or_right)
            })
        else {
            if let Err(err) = self.recalc_apparent_controlling_player() {
                log::warn!(
                    "GarrisonContain::exit_object_via_door recalc failed: {}",
                    err
                );
            }
            return Ok(());
        };

        if left_or_right {
            if let Ok(mut exit_guard) = exit_obj.try_write() {
                let _ = exit_guard.set_position(&start_pos);
                let _ = exit_guard.set_orientation(exit_angle);
            } else {
                log::warn!(
                    "GarrisonContain::exit_object_via_door place lock busy for {}",
                    exit_id
                );
            }
        } else {
            // Burst-from-center: only enclosing occupants are snapped.
            if enclosing {
                if let Some(terrain) = TheTerrainLogic::get() {
                    start_pos.z = terrain.get_ground_height(start_pos.x, start_pos.y, None);
                }
                if let Ok(mut exit_guard) = exit_obj.try_write() {
                    let _ = exit_guard.set_position(&start_pos);
                } else {
                    log::warn!(
                        "GarrisonContain::exit_object_via_door burst place lock busy for {}",
                        exit_id
                    );
                }
            }
            if let Ok(mut exit_guard) = exit_obj.try_write() {
                let _ = exit_guard.set_orientation(exit_angle);
            } else {
                log::warn!(
                    "GarrisonContain::exit_object_via_door facing lock busy for {}",
                    exit_id
                );
            }
            end_pos = start_pos;
        }

        if let Ok(exit_guard) = exit_obj.try_read() {
            if let Some(ai) = exit_guard.get_ai_update_interface() {
                ai.ai_follow_path(&[end_pos], Some(owner_id), CommandSourceType::FromAi);
            }
        } else {
            log::warn!(
                "GarrisonContain::exit_object_via_door follow lock busy for {}",
                exit_id
            );
        }

        if let Err(err) = self.recalc_apparent_controlling_player() {
            log::warn!(
                "GarrisonContain::exit_object_via_door recalc failed: {}",
                err
            );
        }
        Ok(())
    }

    fn valid_ground_terrain(loco: &crate::locomotor::Locomotor, pos: &Coord3D) -> bool {
        let mut set = LocomotorSet::new();
        set.add_locomotor("cur".to_string(), loco.clone());
        the_ai()
            .read()
            .ok()
            .and_then(|ai| ai.pathfinder())
            .and_then(|pf| {
                pf.read().ok().map(|pf| {
                    pf.valid_movement_terrain(
                        generals_sim::pathfinding::PathfindLayerEnum::Ground,
                        &set,
                        pos,
                    )
                })
            })
            .unwrap_or(true)
    }

    fn transform_local(owner: &Object, local: Coord3D) -> Coord3D {
        if let Some(draw) = owner.get_drawable() {
            if let Ok(draw_guard) = draw.read() {
                return draw_guard.get_transform_matrix().transform_point3(local);
            }
        }
        let angle = owner.get_orientation();
        let pos = owner.get_position();
        let cos = angle.cos();
        let sin = angle.sin();
        Coord3D::new(
            pos.x + local.x * cos - local.y * sin,
            pos.y + local.x * sin + local.y * cos,
            pos.z + local.z,
        )
    }

    /// Exit object by budding (no-op for garrison)
    pub fn exit_object_by_budding(
        &mut self,
        _new_obj_id: ObjectID,
        _bud_host_id: ObjectID,
    ) -> GameResult<()> {
        // No-op for garrison contain
        Ok(())
    }
}
