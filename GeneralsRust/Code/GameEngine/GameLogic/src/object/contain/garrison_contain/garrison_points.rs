impl GarrisonContain {
    /// Validate and pick exit rally point if possible
    fn validate_rally_point(&mut self) -> GameResult<()> {
        let owner_id = self.get_object_id();
        if owner_id == crate::common::INVALID_ID {
            return Ok(());
        }
        let Some((owner_radius, owner_pos)) = self.with_owner_object(|owner_guard| {
            (
                owner_guard.get_geometry_info().get_bounding_circle_radius(),
                *owner_guard.get_position(),
            )
        }) else {
            return Ok(());
        };

        if self.rally_valid {
            let mut result = Coord3D::default();
            let mut options = FindPositionOptions::default();
            options.flags = FPF_IGNORE_ALLY_OR_NEUTRAL_UNITS;
            options.min_radius = 0.0;
            options.max_radius = 0.0;
            options.ignore_object_id = Some(owner_id);
            options.relationship_object_id = Some(owner_id);

            let mut valid = false;
            if let Some(partition) = ThePartitionManager::get() {
                valid = partition.find_position_around_with_options(
                    &self.exit_rally_point,
                    &options,
                    &mut result,
                );
            }
            if !valid {
                self.rally_valid = false;
            }
        }

        if !self.rally_valid {
            let mut options = FindPositionOptions::default();
            options.flags = FPF_IGNORE_ALLY_OR_NEUTRAL_UNITS;
            options.min_radius = owner_radius;
            options.max_radius = options.min_radius * 1.8;
            options.ignore_object_id = Some(owner_id);
            options.relationship_object_id = Some(owner_id);

            if let Some(partition) = ThePartitionManager::get() {
                self.rally_valid = partition.find_position_around_with_options(
                    &owner_pos,
                    &options,
                    &mut self.exit_rally_point,
                );
            } else {
                self.rally_valid = false;
            }
        }
        Ok(())
    }

    /// C++ GarrisonContain::calcBestGarrisonPosition (GarrisonContain.cpp:256).
    fn calc_best_garrison_position(&self, source_pos: &mut Coord3D, target_pos: &Coord3D) -> bool {
        if !self.garrison_points_initialized {
            return false;
        }
        let condition_index = self.find_condition_index();
        let point_index = self.find_closest_free_garrison_point_index(condition_index, target_pos);
        if point_index < 0 {
            return false;
        }
        let point_index = point_index as usize;
        if point_index >= MAX_GARRISON_POINTS {
            return false;
        }
        *source_pos = self.garrison_points[condition_index][point_index];
        true
    }

    /// Attempt best fire point position for object with weapon against victim
    fn attempt_best_fire_point_position(
        &mut self,
        source_id: ObjectID,
        weapon: &Weapon,
        victim_id: ObjectID,
    ) -> bool {

        let Some(victim) = self.base.objects().get_object(victim_id) else {
            return false;
        };
        let Some(source) = self.base.objects().get_object(source_id) else {
            return false;
        };

        if self.load_garrison_points().is_err() {
            return false;
        }
        let target_pos = victim.read().ok().map(|guard| *guard.get_position());
        let Some(target_pos) = target_pos else {
            return false;
        };

        let current_index = source
            .read()
            .ok()
            .and_then(|guard| self.get_object_garrison_point_index(&guard));
        if let Some(idx) = current_index {
            let _ = self.remove_object_from_garrison_point(source_id, Some(idx));
        }

        let _ =
            self.put_object_at_best_garrison_point(source_id, Some(victim_id), Some(&target_pos));

        let in_range = weapon.is_within_attack_range(source_id, Some(victim_id), None);
        if in_range {
            return true;
        }

        if let Some(idx) = source
            .read()
            .ok()
            .and_then(|guard| self.get_object_garrison_point_index(&guard))
        {
            let _ = self.remove_object_from_garrison_point(source_id, Some(idx));
        }
        false
    }

    /// Attempt best fire point position for object with weapon against position
    fn attempt_best_fire_point_position_coord(
        &mut self,
        source_id: ObjectID,
        weapon: &Weapon,
        target_pos: &Coord3D,
    ) -> bool {

        let Some(source) = self.base.objects().get_object(source_id) else {
            return false;
        };

        if self.load_garrison_points().is_err() {
            return false;
        }
        let current_index = source
            .read()
            .ok()
            .and_then(|guard| self.get_object_garrison_point_index(&guard));
        if let Some(idx) = current_index {
            let _ = self.remove_object_from_garrison_point(source_id, Some(idx));
        }

        let _ = self.put_object_at_best_garrison_point(source_id, None, Some(target_pos));
        let in_range = weapon.is_within_attack_range(source_id, None, Some(target_pos));
        if in_range {
            return true;
        }

        if let Some(idx) = source
            .read()
            .ok()
            .and_then(|guard| self.get_object_garrison_point_index(&guard))
        {
            let _ = self.remove_object_from_garrison_point(source_id, Some(idx));
        }
        false
    }

    /// Update effects (muzzle flashes, etc.)
    fn update_effects(&mut self) -> GameResult<()> {

        let current_frame = self.base.logic_frame();
        let contained_objects: Vec<_> = self
            .base
            .get_contained_object_ids()
            .iter()
            .filter_map(|&id| self.base.objects().get_object(id))
            .collect();

        // Check for objects that fired last frame and create muzzle flash
        for obj in &contained_objects {
            if let Ok(contained) = obj.read() {
                let last_shot_frame = contained.get_last_shot_fired_frame();

                // Did object fire last frame?
                if current_frame > 0 && last_shot_frame == current_frame - 1 {
                    let garrison_index = self.get_object_garrison_point_index(&contained);

                    if let Some(garrison_index) = garrison_index {
                        // Set muzzle flash effect
                        if let Some(ref mut effect) =
                            self.garrison_point_data[garrison_index].effect
                        {
                            // Check if weapon should show muzzle flash
                            if let Some((weapon, _slot)) = contained.get_current_weapon() {
                                let damage_type = weapon.get_damage_type();
                                // No muzzle flash for poison weapons
                                if damage_type != WeaponDamageType::Poison {
                                    if let Ok(mut eff) = effect.write() {
                                        eff.set_model_condition_state(ModelConditionState::FiringA);
                                        self.garrison_point_data[garrison_index]
                                            .last_effect_frame = current_frame;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        // Remove old firing effects
        for i in 0..MAX_GARRISON_POINTS {
            if let Some(ref mut effect) = self.garrison_point_data[i].effect {
                let last_effect_frame = self.garrison_point_data[i].last_effect_frame;

                // Clear muzzle flash after lifetime expires
                if last_effect_frame != 0
                    && current_frame > last_effect_frame + MUZZLE_FLASH_LIFETIME
                {
                    if let Ok(mut eff) = effect.write() {
                        eff.clear_model_condition_state(ModelConditionState::FiringA);
                        self.garrison_point_data[i].last_effect_frame = 0;
                    }
                }
            }
        }

        Ok(())
    }

    /// Load garrison point positions from art data
    fn load_garrison_points(&mut self) -> GameResult<()> {
        if self.garrison_points_initialized {
            return Ok(());
        }

        if !self.is_enclosing_container_for_any() {
            self.garrison_points_initialized = true;
            return Ok(());
        }

        let Some((base_pos, bone_sets)) = self.with_owner_object_mut(|owner| {
            let base_pos = *owner.get_position();
            let Some(drawable) = owner.get_drawable() else {
                return (base_pos, None);
            };

            let original_flags = drawable.get_model_condition_flags();

            let mut clear_flags = ModelConditionFlags::empty();
            clear_flags.set(ModelConditionFlags::REALLY_DAMAGED, true);
            clear_flags.set(ModelConditionFlags::RUBBLE, true);
            clear_flags.set(ModelConditionFlags::SPECIAL_DAMAGED, true);
            clear_flags.set(ModelConditionFlags::DAMAGED, true);

            let mut set_flags = ModelConditionFlags::empty();
            set_flags.set(ModelConditionFlags::GARRISONED, true);
            let _ = owner.clear_and_set_model_condition_flags(clear_flags, set_flags);
            let pristine = owner.get_multi_logical_bone_position("FIREPOINT", MAX_GARRISON_POINTS);

            let mut set_damaged = ModelConditionFlags::empty();
            set_damaged.set(ModelConditionFlags::DAMAGED, true);
            let _ = owner.clear_and_set_model_condition_flags(clear_flags, set_damaged);
            let damaged = owner.get_multi_logical_bone_position("FIREPOINT", MAX_GARRISON_POINTS);

            let mut clear_really = ModelConditionFlags::empty();
            clear_really.set(ModelConditionFlags::RUBBLE, true);
            clear_really.set(ModelConditionFlags::SPECIAL_DAMAGED, true);
            clear_really.set(ModelConditionFlags::DAMAGED, true);
            let mut set_really = ModelConditionFlags::empty();
            set_really.set(ModelConditionFlags::REALLY_DAMAGED, true);
            let _ = owner.clear_and_set_model_condition_flags(clear_really, set_really);
            let really = owner.get_multi_logical_bone_position("FIREPOINT", MAX_GARRISON_POINTS);

            let _ = owner
                .clear_and_set_model_condition_flags(ModelConditionFlags::all(), original_flags);

            (base_pos, Some((pristine, damaged, really)))
        }) else {
            return Ok(());
        };

        for condition_index in 0..MAX_GARRISON_POINT_CONDITIONS {
            for i in 0..MAX_GARRISON_POINTS {
                self.garrison_points[condition_index][i] = base_pos;
            }
        }

        if let Some((pristine, damaged, really)) = bone_sets {
            for (i, pos) in pristine.iter().enumerate() {
                if i < MAX_GARRISON_POINTS {
                    self.garrison_points[GARRISON_POINT_PRISTINE][i] = *pos;
                }
            }
            for (i, pos) in damaged.iter().enumerate() {
                if i < MAX_GARRISON_POINTS {
                    self.garrison_points[GARRISON_POINT_DAMAGED][i] = *pos;
                }
            }
            for (i, pos) in really.iter().enumerate() {
                if i < MAX_GARRISON_POINTS {
                    self.garrison_points[GARRISON_POINT_REALLY_DAMAGED][i] = *pos;
                }
            }
        }

        self.garrison_points_initialized = true;
        Ok(())
    }

    /// Put object at best garrison point for given target
    fn put_object_at_best_garrison_point(
        &mut self,
        obj_id: ObjectID,
        target_id: Option<ObjectID>,
        target_pos: Option<&Coord3D>,
    ) -> GameResult<()> {
        // C++ putObjectAtBestGarrisonPoint: already-placed occupants stay put.
        if let Some(obj) = self.base.objects().get_object(obj_id) {
            if let Ok(obj_guard) = obj.read() {
                if self.get_object_garrison_point_index(&obj_guard).is_some() {
                    return Ok(());
                }
            }
        }

        let mut resolved_target = target_pos.cloned();
        if let Some(tid) = target_id {
            if let Some(target_obj) = self.base.objects().get_object(tid) {
                if let Ok(target_guard) = target_obj.read() {
                    resolved_target = Some(*target_guard.get_position());
                }
            }
        }

        let condition_index = self.find_condition_index();

        if let Some(pos) = resolved_target.as_ref() {
            let point_index = self.find_closest_free_garrison_point_index(condition_index, pos);
            if point_index != -1 {
                self.put_object_at_garrison_point(
                    obj_id,
                    target_id,
                    condition_index,
                    point_index as usize,
                )?;
            }
        }

        Ok(())
    }

    /// Put object at specified garrison point
    fn put_object_at_garrison_point(
        &mut self,
        obj_id: ObjectID,
        target_id: Option<ObjectId>,
        condition_index: usize,
        point_index: usize,
    ) -> GameResult<()> {

        let obj = self.base.objects()
            .get_object(obj_id)
            .ok_or("garrison point object not found")?;
        if point_index >= MAX_GARRISON_POINTS || condition_index >= MAX_GARRISON_POINT_CONDITIONS {
            return Err("Invalid garrison point index".into());
        }

        if self.garrison_point_data[point_index].object_id != INVALID_ID {
            return Err("Garrison point is not empty".into());
        }

        // Set object position
        let pos = self.garrison_points[condition_index][point_index];
        if let Ok(mut object) = obj.write() {
            if let Err(err) = object.set_position(&pos) {
                log::debug!(
                    "GarrisonContain::put_object_at_garrison_point set_position failed: {err}"
                );
            }
        }

        // Save garrison point data (ID-first occupancy).
        let obj_id = obj
            .read()
            .ok()
            .map(|guard| guard.get_id())
            .unwrap_or(INVALID_ID);
        self.garrison_point_data[point_index].object_id = obj_id;
        self.garrison_point_data[point_index].target_id = target_id.unwrap_or(INVALID_ID);
        self.garrison_point_data[point_index].place_frame = self.base.logic_frame();
        self.garrison_points_in_use += 1;

        // Create effect drawable (gun barrel)
        if let Ok(obj_guard) = obj.read() {
            // C++: missing GarrisonGun is a warning; occupancy already succeeded.
            let _ = self.create_garrison_effect(point_index, &pos, &*obj_guard);
        }

        Ok(())
    }

    /// Remove object from garrison point
    fn remove_object_from_garrison_point(
        &mut self,
        obj_id: ObjectID,
        index: Option<usize>,
    ) -> GameResult<()> {

        let obj = self.base.objects().get_object(obj_id);
        let point_index = if let Some(idx) = index {
            idx
        } else {
            let mut found_index = None;
            for i in 0..MAX_GARRISON_POINTS {
                if self.garrison_point_data[i].object_id == obj_id {
                    found_index = Some(i);
                    break;
                }
            }
            match found_index {
                Some(found_index) => found_index,
                None => return Ok(()),
            }
        };

        if point_index >= MAX_GARRISON_POINTS {
            return Err("Invalid garrison point index".into());
        }

        let owner_id = self.get_object_id();
        if owner_id != crate::common::INVALID_ID {
            if let Some(obj) = obj {
                if let Some(pos) = self.base.objects()
                    .with_object(owner_id, |owner_guard| *owner_guard.get_position())
                {
                    if let Ok(mut obj_guard) = obj.write() {
                        if let Err(err) = obj_guard.set_position(&pos) {
                            log::debug!(
                                "GarrisonContain::remove_object_from_garrison_point set_position failed: {err}"
                            );
                        }
                    }
                }
            }
        }

        self.garrison_point_data[point_index].object_id = INVALID_ID;
        self.garrison_point_data[point_index].target_id = INVALID_ID;
        self.garrison_point_data[point_index].place_frame = 0;
        self.garrison_point_data[point_index].last_effect_frame = 0;

        if let Some(effect_id) = self.garrison_point_data[point_index].effect_id {
            if let Some(client) = TheGameClient::get() {
                client.destroy_drawable(effect_id);
            }
        }
        self.garrison_point_data[point_index].effect = None;
        self.garrison_point_data[point_index].effect_id = None;

        if self.garrison_points_in_use > 0 {
            self.garrison_points_in_use -= 1;
        }

        Ok(())
    }

    /// Add valid objects to garrison points
    fn add_valid_objects_to_garrison_points(&mut self) -> GameResult<()> {

        let contained_objects: Vec<_> = self
            .base
            .get_contained_object_ids()
            .iter()
            .filter_map(|&id| self.base.objects().get_object(id))
            .collect();

        for obj in contained_objects {
            if let Ok(contained) = obj.read() {
                // Check if object is attacking
                if contained.is_attacking() {
                    let obj_id = contained.get_id();
                    // Get target position (victim or target position)
                    if let Some(victim_id) = contained.get_current_victim_id() {
                        if let Some(target_obj) = self.base.objects().get_object(victim_id)
                            .or_else(|| {
                                self.base.objects().get_object(victim_id)
                            })
                        {
                            if let Ok(target) = target_obj.read() {
                                let target_pos = *target.get_position();
                                drop(target);
                                drop(contained);
                                self.put_object_at_best_garrison_point(
                                    obj_id,
                                    Some(victim_id),
                                    Some(&target_pos),
                                )?;
                            }
                        }
                    } else if let Some(target_pos) = contained.get_current_victim_pos() {
                        drop(contained);
                        self.put_object_at_best_garrison_point(obj_id, None, Some(&target_pos))?;
                    }
                }
            }
        }

        Ok(())
    }

    /// Remove invalid objects from garrison points
    fn remove_invalid_objects_from_garrison_points(&mut self) -> GameResult<()> {
        if self.garrison_points_in_use == 0 {
            return Ok(());
        }

        let mut to_remove = Vec::new();

        for i in 0..MAX_GARRISON_POINTS {
            if let Some(obj) = self.garrison_point_object(i) {
                if let Ok(contained) = obj.read() {
                    let mut target_is_valid = true;

                    // Check if object has a valid target
                    if let Some(goal_id) = contained.get_goal_object_id() {
                        // Check if weapon can still reach target
                        if let Some((weapon, _slot)) = contained.get_current_weapon() {
                            if !weapon.is_within_attack_range(
                                contained.get_id(),
                                Some(goal_id),
                                None,
                            ) {
                                target_is_valid = false;
                            }
                        } else {
                            target_is_valid = false;
                        }
                    }

                    // If not attacking or target invalid, remove from garrison point
                    if !contained.is_attacking() || !target_is_valid {
                        to_remove.push((obj.clone(), i));
                    }
                }
            }
        }

        // Remove invalid objects
        for (obj, index) in to_remove {
            self.remove_object_from_garrison_point(
                obj.read()
                    .ok()
                    .map(|g| g.get_id())
                    .unwrap_or(crate::common::INVALID_ID),
                Some(index),
            )?;
        }

        Ok(())
    }

    /// Track targets and keep attackers at closest garrison points
    fn track_targets(&mut self) -> GameResult<()> {

        // Only track if this is an enclosing container
        if !self.is_enclosing_container_for_any() {
            return Ok(());
        }

        let condition_index = self.find_condition_index();
        let contained_objects: Vec<_> = self
            .base
            .get_contained_object_ids()
            .iter()
            .filter_map(|&id| self.base.objects().get_object(id))
            .collect();

        for obj in contained_objects {
            if let Ok(contained) = obj.read() {
                // Only consider objects at garrison points
                let our_index = self.get_object_garrison_point_index(&contained);
                if let Some(our_index) = our_index {
                    // Get current target
                    let victim_pos = if let Some(victim_id) = contained.get_current_victim_id() {
                        self.base.objects().get_object(victim_id)
                            .or_else(|| {
                                self.base.objects().get_object(victim_id)
                            })
                            .and_then(|v| v.read().ok().map(|g| *g.get_position()))
                    } else {
                        contained.get_current_victim_pos()
                    };

                    if let Some(target_pos) = victim_pos {
                        let our_pos = *contained.get_position();

                        // Find closest free garrison point
                        let new_index = self
                            .find_closest_free_garrison_point_index(condition_index, &target_pos);
                        if new_index != -1 {
                            let new_index = new_index as usize;

                            // Calculate distances
                            let current_dist_sq = self.calc_dist_sqr(&target_pos, &our_pos);
                            let new_dist_sq = self.calc_dist_sqr(
                                &target_pos,
                                &self.garrison_points[condition_index][new_index],
                            );

                            // Switch to closer garrison point
                            if new_dist_sq < current_dist_sq {
                                let obj_clone = obj.clone();
                                drop(contained);
                                let rem_id = obj_clone
                                    .read()
                                    .ok()
                                    .map(|g| g.get_id())
                                    .unwrap_or(crate::common::INVALID_ID);
                                self.remove_object_from_garrison_point(rem_id, Some(our_index))?;

                                let target_id = obj_clone
                                    .read()
                                    .ok()
                                    .and_then(|c| c.get_current_victim_id());

                                let put_id = obj_clone
                                    .read()
                                    .ok()
                                    .map(|g| g.get_id())
                                    .unwrap_or(crate::common::INVALID_ID);
                                self.put_object_at_garrison_point(
                                    put_id,
                                    target_id,
                                    condition_index,
                                    new_index,
                                )?;
                            }

                            // Orient effect drawable towards target
                            if let Some(ref mut effect) = self.garrison_point_data[our_index].effect
                            {
                                // Calculate orientation towards target
                                let dx = target_pos.x - our_pos.x;
                                let dy = target_pos.y - our_pos.y;
                                let angle = dy.atan2(dx);

                                if let Ok(mut eff) = effect.write() {
                                    eff.set_orientation(angle);
                                }
                            }
                        }
                    }
                }
            }
        }

        Ok(())
    }

    /// Match objects to garrison points every frame
    fn match_objects_to_garrison_points(&mut self) -> GameResult<()> {
        if self.is_enclosing_container_for_any() {
            self.remove_invalid_objects_from_garrison_points()?;
            self.add_valid_objects_to_garrison_points()?;
            self.update_effects()?;
            self.track_targets()?;
        } else {
            self.position_objects_at_station_garrison_points()?;
        }
        Ok(())
    }

    /// Position objects at their assigned station garrison points
    fn position_objects_at_station_garrison_points(&mut self) -> GameResult<()> {

        if !self.station_garrison_points_initialized {
            self.load_station_garrison_points()?;
        }
        let contained_ids = self.base.get_contained_object_ids().to_vec();
        for object_id in contained_ids {
            let mut found = false;
            for station in &self.station_point_list {
                if station.occupant_id == Some(object_id) {
                    if let Some(obj) =
                        self.base.objects().get_object(object_id)
                    {
                        if let Ok(mut guard) = obj.write() {
                            if let Err(err) = guard.set_position(&station.position) {
                                log::debug!(
                                    "GarrisonContain::position_objects_at_station_garrison_points set_position failed: {err}"
                                );
                            }
                        }
                    }
                    found = true;
                    break;
                }
            }

            if !found {
                if let Some(obj) = self.base.objects().get_object(object_id) {
                    if let Ok(contained) = obj.read() {
                        if self.pick_a_station_for_me(&contained) {
                            drop(contained);
                            for station in &self.station_point_list {
                                if station.occupant_id == Some(object_id) {
                                    if let Ok(mut guard) = obj.write() {
                                        if let Err(err) = guard.set_position(&station.position) {
                                            log::debug!(
                                                "GarrisonContain::position_objects_at_station_garrison_points set_position failed: {err}"
                                            );
                                        }
                                    }
                                    found = true;
                                    break;
                                }
                            }
                        }
                    }
                }
            }

            if !found {
                return Err("No vacant station garrison point".into());
            }
        }
        Ok(())
    }

    /// Load station garrison points from art data
    fn load_station_garrison_points(&mut self) -> GameResult<()> {
        if self.station_garrison_points_initialized {
            return Ok(());
        }

        if self.is_enclosing_container_for_any() {
            self.station_garrison_points_initialized = true;
            return Ok(());
        }

        let contain_max = self.module_data.read().base.contain_max;
        let Some(positions) = self.with_owner_object_mut(|owner| {
            let Some(drawable) = owner.get_drawable() else {
                return None;
            };

            let original_flags = drawable.get_model_condition_flags();
            let mut clear_flags = ModelConditionFlags::empty();
            clear_flags.set(ModelConditionFlags::REALLY_DAMAGED, true);
            clear_flags.set(ModelConditionFlags::RUBBLE, true);
            clear_flags.set(ModelConditionFlags::SPECIAL_DAMAGED, true);
            clear_flags.set(ModelConditionFlags::DAMAGED, true);

            let mut set_flags = ModelConditionFlags::empty();
            set_flags.set(ModelConditionFlags::GARRISONED, true);
            let _ = owner.clear_and_set_model_condition_flags(clear_flags, set_flags);

            let max_points = if contain_max <= 0 {
                MAX_GARRISON_POINTS
            } else {
                contain_max.min(MAX_GARRISON_POINTS as i32) as usize
            };

            let positions = owner.get_multi_logical_bone_position("STATION", max_points);

            let _ = owner
                .clear_and_set_model_condition_flags(ModelConditionFlags::all(), original_flags);
            Some(positions)
        }) else {
            return Ok(());
        };

        if let Some(positions) = positions {
            self.station_point_list.clear();
            for pos in positions {
                self.station_point_list.push(StationPointData {
                    occupant_id: None,
                    position: pos,
                });
            }
        } else {
            self.station_garrison_points_initialized = true;
            return Ok(());
        }

        self.station_garrison_points_initialized = true;
        Ok(())
    }

    /// Pick a station for the given object
    fn pick_a_station_for_me(&mut self, obj: &Object) -> bool {
        let obj_id = obj.get_id();
        for station in &mut self.station_point_list {
            if station.occupant_id.is_none() {
                station.occupant_id = Some(obj_id);
                return true;
            }
        }
        false
    }

    /// Remove object from station point
    fn remove_object_from_station_point(&mut self, obj: &Object) -> GameResult<()> {
        let obj_id = obj.get_id();
        for station in &mut self.station_point_list {
            if station.occupant_id == Some(obj_id) {
                station.occupant_id = None;
            }
        }
        Ok(())
    }

    /// Find condition index based on current damage state
    fn find_condition_index(&self) -> usize {
        self.with_owner_object(|owner| {
            let Some(body) = owner.get_body_module() else {
                return GarrisonPointCondition::Pristine as usize;
            };
            let Ok(body_mod) = body.lock() else {
                return GarrisonPointCondition::Pristine as usize;
            };
            match body_mod.get_damage_state() {
                BodyDamageType::Pristine => GarrisonPointCondition::Pristine as usize,
                BodyDamageType::Damaged => GarrisonPointCondition::Damaged as usize,
                BodyDamageType::ReallyDamaged | BodyDamageType::Rubble => {
                    GarrisonPointCondition::ReallyDamaged as usize
                }
            }
        })
        .unwrap_or(GarrisonPointCondition::Pristine as usize)
    }

    /// Get object garrison point index
    fn get_object_garrison_point_index(&self, obj: &Object) -> Option<usize> {
        let obj_id = obj.get_id();
        for i in 0..MAX_GARRISON_POINTS {
            if let Some(point_obj) = self.garrison_point_object(i) {
                if point_obj.read().ok().map(|guard| guard.get_id()) == Some(obj_id) {
                    return Some(i);
                }
            }
        }
        None
    }

    /// Find closest free garrison point to target position
    fn find_closest_free_garrison_point_index(
        &self,
        condition_index: usize,
        target_pos: &Coord3D,
    ) -> i32 {
        if !self.garrison_points_initialized || self.garrison_points_in_use == MAX_GARRISON_POINTS {
            return -1;
        }

        let mut closest_index = -1i32;
        let mut closest_dist_sq = f32::MAX;

        for i in 0..MAX_GARRISON_POINTS {
            if self.garrison_point_data[i].object_id == INVALID_ID {
                let dist_sq =
                    self.calc_dist_sqr(target_pos, &self.garrison_points[condition_index][i]);
                if dist_sq < closest_dist_sq {
                    closest_dist_sq = dist_sq;
                    closest_index = i as i32;
                }
            }
        }

        closest_index
    }

    /// Calculate squared distance between two points
    fn calc_dist_sqr(&self, a: &Coord3D, b: &Coord3D) -> f32 {
        let dx = a.x - b.x;
        let dy = a.y - b.y;
        let dz = a.z - b.z;
        dx * dx + dy * dy + dz * dz
    }

    /// Get garrison point index for object (public accessor for other modules)
    pub fn get_garrison_point_index_for_object(&self, obj: &Object) -> Option<usize> {
        self.get_object_garrison_point_index(obj)
    }

    /// Check if unit can fire from current garrison point at target
    pub fn can_fire_at_target_from_garrison(&self, obj: &Object, _target_pos: &Coord3D) -> bool {
        self.get_object_garrison_point_index(obj)
            .map(|garrison_index| garrison_index < MAX_GARRISON_POINTS)
            .unwrap_or(false)
    }
}
