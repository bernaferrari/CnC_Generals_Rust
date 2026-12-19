impl GarrisonContain {
    /// Heal all contained objects
    fn heal_objects(&mut self, frames_for_full_heal: f32) -> GameResult<()> {


        let contained_ids = self.base.get_contained_object_ids().to_vec();
        for object_id in contained_ids {
            if let Some(obj) = self.base.objects().get_object(object_id) {
                if let Err(err) = self.heal_single_object(obj, frames_for_full_heal) {
                    log::warn!(
                        "GarrisonContain::heal_objects skipped {}: {}",
                        object_id,
                        err
                    );
                }
            }
        }
        Ok(())
    }

    /// Heal a single contained object
    /// C++ reference: GarrisonContain.cpp healContained() lines 280-310
    fn heal_single_object(
        &mut self,
        obj: Arc<RwLock<Object>>,
        frames_for_full_heal: f32,
    ) -> GameResult<()> {
        if frames_for_full_heal <= 0.0 {
            return Ok(());
        }

        let Ok(obj_guard) = obj.try_read() else {
            return Ok(());
        };
        let body = obj_guard.get_body_module();
        let contained_by_frame = obj_guard.get_contained_by_frame();
        drop(obj_guard);
        let Some(body) = body else {
            return Ok(());
        };
        let Ok(body_guard) = body.try_lock() else {
            return Ok(());
        };
        let max_health = body_guard.get_max_health();
        let current_health = body_guard.get_health();
        drop(body_guard);
        if current_health < max_health {
            let current_frame = self.base.logic_frame();
            let frames_contained = current_frame.saturating_sub(contained_by_frame);
            let heal_amount = heal_single_amount(
                max_health, frames_contained, frames_for_full_heal.max(1.0),
            );
            let mut heal_info = DamageInfo::new();
            heal_info.input.damage_type = DamageType::Healing;
            heal_info.input.death_type = DeathType::None;
            heal_info.input.amount = heal_amount;
            heal_info.sync_from_input();
            let Ok(mut obj_write) = obj.try_write() else {
                return Ok(());
            };
            if let Err(err) = obj_write.attempt_damage(&mut heal_info) {
                log::warn!("GarrisonContain::heal_single_object failed: {}", err);
            }
        }
        Ok(())
    }

    /// Move all contained objects with this container (mobile garrison)
    fn move_objects_with_me(&mut self) -> GameResult<()> {

        if let Some(pos) = self.with_owner_object(|owner| *owner.get_position()) {
            for object_id in self.base.get_contained_object_ids().to_vec() {
                if let Some(obj) = self.base.objects().get_object(object_id) {
                    if let Ok(mut contained) = obj.try_write() {
                        if let Err(err) = contained.set_position(&pos) {
                            log::debug!(
                                "GarrisonContain::move_objects_with_me set_position failed: {err}"
                            );
                        }
                    } else {
                        log::warn!(
                            "GarrisonContain::move_objects_with_me lock busy for {}",
                            object_id
                        );
                    }
                }
            }
        }
        Ok(())
    }

    /// Create garrison effect drawable (gun barrel)
    fn create_garrison_effect(
        &mut self,
        point_index: usize,
        pos: &Coord3D,
        obj: &Object,
    ) -> GameResult<()> {
        if !self.is_enclosing_container_for(obj) {
            return Ok(());
        }
        let Some(template) = TheThingFactory::find_template("GarrisonGun") else {
            log::warn!(
                "Warning, Object 'GarrisonGun' not found and is need for Garrison gun effects"
            );
            return Ok(());
        };
        let Some(client) = TheGameClient::get() else {
            return Ok(());
        };
        let drawable_id = client.create_drawable(template.as_ref());
        client.set_drawable_position(drawable_id, pos);
        let owner_id = self.get_object_id();
        if owner_id != crate::common::INVALID_ID {
            client.set_drawable_shroud_status_object_id(drawable_id, owner_id);
        }

        self.garrison_point_data[point_index].effect = client.get_drawable_arc(drawable_id);
        self.garrison_point_data[point_index].effect_id = Some(drawable_id);
        self.garrison_point_data[point_index].last_effect_frame = 0;
        Ok(())
    }
}
