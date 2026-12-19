impl GarrisonContain {
    /// Called when this object starts containing another object
    pub fn on_containing(&mut self, obj_id: ObjectID, was_selected: bool) -> GameResult<()> {

        let Some(obj) = self.base.objects().get_object(obj_id) else {
            return Ok(());
        };

        self.base.on_containing(obj_id, was_selected)?;

        // Set object as held and disable
        let Ok(mut contained) = obj.try_write() else {
            self.base.unlink_contained_id(obj_id);
            return Err(GameError::LockError.into());
        };
        contained.set_disabled_held(true)?;
        contained.set_weapon_bonus_condition(WeaponBonusConditionType::Garrisoned);
        if let Some(player) = contained.get_controlling_player() {
            if let Ok(mut player_guard) = player.try_write() {
                player_guard
                    .get_academy_stats_mut()
                    .record_building_garrisoned();
            }
        }
        drop(contained);

        let enclosing = self.module_data.read().is_enclosing_container;
        let owner_pos = self.with_owner_object_mut(|owner| {
            owner.set_status(ObjectStatusMaskType::CAN_ATTACK, true);
            enclosing.then(|| *owner.get_position())
        });
        if let Some(Some(pos)) = owner_pos {
            if let Ok(mut contained) = obj.try_write() {
                if let Err(err) = contained.set_position(&pos) {
                    log::debug!("GarrisonContain::on_containing set_position failed: {err}");
                }
            } else {
                log::warn!("GarrisonContain::on_containing place lock busy");
            }
        }

        // Recalculate apparent controlling player
        if let Err(err) = self.recalc_apparent_controlling_player() {
            log::warn!("GarrisonContain::on_containing recalc failed: {}", err);
        }

        // If selected, deselect from UI
        if let Ok(contained) = obj.try_read() {
            if let Some(draw) = contained.get_drawable() {
                let selected = draw
                    .try_read()
                    .map(|guard| guard.is_selected())
                    .unwrap_or(false);
                if selected {
                    TheInGameUI::deselect_drawable(contained.owning_world_services().as_deref(), &draw);
                }
            }
        }

        // Ensure garrison/station points are initialized when first occupied.
        if self.base.get_contain_count() > 0 {
            if self.is_enclosing_container_for_any() {
                let _ = self.load_garrison_points();
            } else {
                let _ = self.load_station_garrison_points();
            }
        }

        Ok(())
    }

    /// Called when removing an object from containment
    pub fn on_removing(&mut self, obj_id: ObjectID) -> GameResult<()> {

        let Some(obj) = self.base.objects().get_object(obj_id) else {
            return Ok(());
        };

        if let Err(err) = self.base.on_removing(obj_id) {
            log::warn!(
                "GarrisonContain::on_removing base exit failed for {}: {}",
                obj_id,
                err
            );
        }

        if let Ok(contained) = obj.try_read() {
            if self.is_enclosing_container_for_internal(Some(&contained)) {
                drop(contained);
                if let Err(err) = self.remove_object_from_garrison_point(obj_id, None) {
                    log::warn!(
                        "GarrisonContain::on_removing garrison point remove failed for {}: {}",
                        obj_id,
                        err
                    );
                }
            } else {
                if let Err(err) = self.remove_object_from_station_point(&contained) {
                    log::warn!(
                        "GarrisonContain::on_removing station point remove failed for {}: {}",
                        obj_id,
                        err
                    );
                }
                if let Some(terrain) = TheTerrainLogic::get() {
                    let pos = contained.get_position();
                    let ground_z = terrain.get_ground_height(pos.x, pos.y, None);
                    drop(contained);
                    if let Ok(mut contained) = obj.try_write() {
                        let mut adjusted = *contained.get_position();
                        adjusted.z = ground_z;
                        let _ = contained.set_position(&adjusted);
                    }
                }
            }
        }

        if let Ok(mut contained) = obj.try_write() {
            contained.clear_weapon_bonus_condition(WeaponBonusConditionType::Garrisoned);
        }

        // Clear disabled state
        if let Ok(mut contained) = obj.try_write() {
            if let Err(err) = contained.set_disabled_held(false) {
                log::warn!(
                    "GarrisonContain::on_removing failed to clear held for {}: {}",
                    obj_id,
                    err
                );
            }
        }

        if self.base.get_contain_count() == 0 {
            let restore_team = self.original_team.as_ref().and_then(|t| t.upgrade());
            let cleared_team = match self.with_owner_object_mut(|owner| -> GameResult<bool> {
                let mut cleared = false;
                if owner.get_team().is_some() {
                    owner.set_team(restore_team.clone())?;
                    cleared = true;
                }
                owner.clear_status(ObjectStatusMaskType::CAN_ATTACK);
                owner.clear_model_condition_state(ModelConditionFlags::GARRISONED);
                Ok(cleared)
            }) {
                Some(Ok(cleared)) => Some(cleared),
                Some(Err(err)) => {
                    log::warn!("GarrisonContain::on_removing team restore failed: {}", err);
                    None
                }
                None => None,
            };
            if cleared_team == Some(true) {
                self.original_team = None;
            }
            self.hide_garrisoned_state_from_non_allies = false;
        } else if self.base.get_stealth_units_contained() != self.base.get_contain_count() {
            self.hide_garrisoned_state_from_non_allies = false;
        }

        if let Ok(mut guard) = obj.try_write() {
            let current_frame = self.base.logic_frame();
            let occlusion_delay = guard.get_template().get_occlusion_delay();
            guard.set_safe_occlusion_frame(current_frame + occlusion_delay);
        }

        if let Err(err) = self.recalc_apparent_controlling_player() {
            log::warn!("GarrisonContain::on_removing recalc failed: {}", err);
        }

        Ok(())
    }

    /// Called when selling this container
    pub fn on_selling(&mut self) -> GameResult<()> {
        // C++ GarrisonContain::onSelling: force-empty, then OpenContain evac.
        if let Err(err) = self.remove_all_contained(false) {
            log::warn!("GarrisonContain::on_selling remove_all failed: {}", err);
        }
        if let Err(err) = self.base.on_selling() {
            log::warn!("GarrisonContain::on_selling base evac failed: {}", err);
        }
        Ok(())
    }

    /// Handle body damage state change
    pub fn on_body_damage_state_change(
        &mut self,
        _damage_info: Option<&DamageInfo>,
        _old_state: BodyDamageType,
        new_state: BodyDamageType,
    ) -> GameResult<()> {
        // If crossing ReallyDamaged threshold, eject all passengers unless allowed
        if new_state == BodyDamageType::ReallyDamaged {
            let allow_until_destroyed = self
                .with_owner_object(|owner_guard| {
                    owner_guard.is_kind_of(KindOf::GarrisonableUntilDestroyed)
                })
                .unwrap_or(false);
            if !allow_until_destroyed && self.base.get_contain_count() > 0 {
                let _ = self.order_all_passengers_to_exit(CommandSourceType::FromAi, false);
                return Ok(());
            }
        }
        // C++ OpenContain model-condition change → GarrisonContain::redeployOccupants
        // so Damaged / ReallyDamaged FIREPOINT bones replace the pristine set.
        if self.base.get_contain_count() > 0
            && matches!(
                new_state,
                BodyDamageType::Damaged | BodyDamageType::ReallyDamaged
            )
        {
            let _ = self.redeploy_occupants();
        }
        Ok(())
    }

    /// Get apparent controlling player
    pub fn get_apparent_controlling_player(
        &self,
        observing_player: Option<&Player>,
    ) -> Option<Arc<RwLock<Player>>> {
        let my_player = self
            .with_owner_object(|owner| owner.get_controlling_player())
            .flatten();
        self.apparent_player_for_controller(my_player, observing_player, |index| {
            self.base
                .players()
                .and_then(|players| players.read().ok()?.get_player(index).cloned())
        })
    }
    fn apparent_player_for_controller(
        &self,
        my_player: Option<Arc<RwLock<Player>>>,
        observing_player: Option<&Player>,
        player: impl Fn(i32) -> Option<Arc<RwLock<Player>>>,
    ) -> Option<Arc<RwLock<Player>>> {
        if self.hide_garrisoned_state_from_non_allies {
            if let (Some(original_team), Some(my_player), Some(observer)) = (
                self.original_team.as_ref(),
                my_player.clone(),
                observing_player,
            ) {
                if let Some(observer_team) = observer.get_default_team() {
                    if let Ok(observer_team_guard) = observer_team.read() {
                        let relation = my_player
                            .read()
                            .ok()
                            .map(|guard| guard.get_relationship_with_team(&observer_team_guard))
                            .unwrap_or(Relationship::Neutral);
                        if hide_returns_original_controller(
                            true, true, true, true, relation,
                        ) {
                            if let Ok(original_guard) = original_team.upgrade()?.read() {
                                if let Some(controller_id) =
                                    original_guard.get_controlling_player_id()
                                {
                                    return player(controller_id as i32);
                                }
                            }
                        }
                    }
                }
            }
        }

        my_player
    }

    /// Recalculate apparent controlling player
    pub fn recalc_apparent_controlling_player(&mut self) -> GameResult<()> {

        // Record original team first time
        if self.original_team.is_none() {
            if let Some(team) = self.with_owner_object(|owner| owner.get_team()).flatten() {
                self.original_team = Some(Arc::downgrade(&team));
            }
        }

        if self.get_object_id() == crate::common::INVALID_ID {
            return Ok(());
        }

        let contain_count = self.base.get_contain_count() as usize;
        let contained_ids = self.base.get_contained_object_ids().to_vec();
        let mut hide_garrison = false;
        let mut rider_team: Option<Arc<RwLock<Team>>> = None;

        if contain_count > 0 {
            if let Some(&first_id) = contained_ids.first() {
                if let Some(first) = self.base.objects().get_object(first_id) {
                    if let Ok(rider) = first.read() {
                        let detected = rider.test_status(ObjectStatusTypes::Detected);
                        let stealth_count = self.base.get_stealth_units_contained() as usize;
                        hide_garrison = !detected && stealth_count == contain_count;

                        rider_team = rider.get_controlling_player().and_then(|player| {
                            player.read().ok().and_then(|p| p.get_default_team())
                        });
                    }
                }
            }
        }

        let team_none = self
            .with_owner_object(|owner| owner.get_team().is_none())
            .unwrap_or(true);
        if team_none {
            self.original_team = None;
        }
        let original_team = self.original_team.as_ref().and_then(|t| t.upgrade());
        let _ = self.with_owner_object_mut(|owner| {
            if contain_count > 0 {
                if let Some(team) = rider_team.clone() {
                    let _ = owner.set_team(Some(team));
                }
            } else {
                let _ = owner.set_team(original_team.clone());
            }
        });
        if contain_count > 0 {
            self.hide_garrisoned_state_from_non_allies = hide_garrison;
        } else {
            self.hide_garrisoned_state_from_non_allies = false;
        }

        let mut set_model_garrisoned = false;
        if contain_count > 0 {
            if let Some(&first_id) = contained_ids.first() {
                let detected = self.base.objects()
                    .with_object(first_id, |occupant| {
                        occupant.test_status(ObjectStatusTypes::Detected)
                    })
                    .unwrap_or(false);
                let local_player = self
                    .base
                    .players()
                    .and_then(|list| list.read().ok()?.get_local_player().cloned());
                let apparent = local_player
                    .as_ref()
                    .and_then(|local| local.read().ok())
                    .and_then(|local| self.get_apparent_controlling_player(Some(&local)));
                let controlling = self
                    .with_owner_object(|owner| owner.get_controlling_player())
                    .flatten();
                if detected
                    || (apparent.is_some()
                        && controlling.is_some()
                        && Arc::ptr_eq(apparent.as_ref().unwrap(), controlling.as_ref().unwrap()))
                {
                    set_model_garrisoned = true;
                }
            }
        }

        let _ = self.with_owner_object(|owner_guard| {
            if let Some(drawable) = owner_guard.get_drawable() {
                if set_model_garrisoned {
                    drawable.set_model_condition_state(ModelConditionFlags::GARRISONED);
                } else {
                    drawable.clear_model_condition_state(ModelConditionFlags::GARRISONED);
                }

                if let Some(local_player) = self
                    .base
                    .players()
                    .and_then(|list| list.read().ok()?.get_local_player().cloned())
                {
                    if let Ok(local_guard) = local_player.read() {
                        if let Some(controller) =
                            self.get_apparent_controlling_player(Some(&local_guard))
                        {
                            if let Ok(controller_guard) = controller.read() {
                                let time_of_day = self.base.time_of_day();
                                let color = match time_of_day {
                                    crate::common::audio::TimeOfDay::Night => {
                                        controller_guard.get_player_night_color()
                                    }
                                    _ => controller_guard.get_player_color(),
                                };
                                if let Ok(mut draw_guard) = drawable.write() {
                                    draw_guard.set_indicator_color(color);
                                }
                            }
                        }
                    }
                }
            }
        });

        if contain_count > 0 {
            if self.is_enclosing_container_for_any() {
                let _ = self.load_garrison_points();
            } else {
                let _ = self.load_station_garrison_points();
            }
        }

        Ok(())
    }

    /// Check if displayed on control bar
    pub fn is_displayed_on_control_bar(&self) -> bool {
        true
    }

    /// Handle damage event
    pub fn on_damage(&mut self, _info: &mut DamageInfo) -> GameResult<()> {
        Ok(())
    }

    /// Set evacuation disposition
    pub fn set_evac_disposition(&mut self, disp: EvacDisposition) {
        self.evac_disposition = disp;
    }

    /// C++ GarrisonContain::redeployOccupants: keep placeFrame, reset station
    /// bones for the new transform/damage model, rematch, then restore frames.
    fn redeploy_occupants(&mut self) -> GameResult<()> {
        let saved: Vec<(ObjectID, u32)> = self
            .garrison_point_data
            .iter()
            .filter(|point| point.object_id != INVALID_ID)
            .map(|point| (point.object_id, point.place_frame))
            .collect();
        self.station_garrison_points_initialized = false;
        self.match_objects_to_garrison_points()?;
        for (obj_id, place_frame) in saved {
            if let Some(index) = self
                .garrison_point_data
                .iter()
                .position(|point| point.object_id == obj_id)
            {
                self.garrison_point_data[index].place_frame = place_frame;
            }
        }
        Ok(())
    }

    /// Handle object creation
    fn on_object_created(&mut self) -> GameResult<()> {
        self.load_garrison_points()?;
        self.load_station_garrison_points()?;

        let roster = self.module_data.read().initial_roster.clone();
        if roster.count <= 0 || roster.template_name.is_empty() {
            return Ok(());
        }
        let Some((roster, owner_name, controller, contain)) = self
            .with_owner_object(|owner_guard| {
                let roster = roster.clone();
                let owner_name = owner_guard.get_name().to_string();
                let contain = owner_guard.get_contain()?;
                let controller = owner_guard.get_controlling_player()?;
                Some((roster, owner_name, controller, contain))
            })
            .flatten()
        else {
            return Ok(());
        };
        let team = controller
            .read()
            .ok()
            .and_then(|guard| guard.get_default_team());
        let Some(team) = team else {
            return Ok(());
        };
        let team_guard = team.read().map_err(|_| GameError::LockError)?;

        let Some(template) = TheThingFactory::find_template(&roster.template_name) else {
            return Err(format!(
                "GarrisonContain::on_object_created: template '{}' not found",
                roster.template_name
            )
            .into());
        };
        let factory = TheThingFactory::get().map_err(|e| e.to_string())?;

        for _ in 0..roster.count {
            let payload = factory.new_object(template.clone(), &*team_guard)?;
            let payload_id = payload.read().map_err(|_| GameError::LockError)?.get_id();
            let mut contain_guard = contain.lock().map_err(|_| GameError::LockError)?;
            if contain_guard.can_contain(payload_id) {
                contain_guard
                    .contain_object(payload_id)
                    .map_err(|e| e.to_string())?;
            } else {
                return Err(format!(
                    "GarrisonContain::on_object_created: {} is full or not valid for payload {}",
                    owner_name, roster.template_name
                )
                .into());
            }
        }

        Ok(())
    }
}
