impl ContainModuleInterface for GarrisonContain {
    fn bind_owning_world(&mut self, world: &std::sync::Weak<crate::system::engine_stores::WorldServices>) {
        self.base.bind_owning_world(world);
    }

    fn can_contain(&self, object_id: ObjectID) -> bool {
        // A garrison cannot board itself. Reject before borrowing the owner
        // again through the registry (the caller may hold that exact object).
        if object_id == INVALID_ID || object_id == self.base.get_object_id() {
            return false;
        }
        self.base.objects()
            .with_object(object_id, |passenger| {
                self.is_valid_container_for(passenger, true)
            })
            .unwrap_or(false)
    }

    fn contain_object(&mut self, object_id: ObjectID) -> Result<(), String> {
        self.add_to_contain(object_id).map_err(|e| e.to_string())
    }

    fn release_object(&mut self, object_id: ObjectID) -> Result<(), String> {
        self.remove_from_contain(object_id, true)
            .map_err(|e| e.to_string())
    }

    fn remove_from_contain(
        &mut self,
        object_id: ObjectID,
        expose_stealth: bool,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        GarrisonContain::remove_from_contain(self, object_id, expose_stealth).map_err(|e| e.into())
    }

    fn get_contained_objects(&self) -> std::borrow::Cow<'_, [ObjectID]> {
        ContainModuleInterface::get_contained_objects(&self.base)
    }

    fn get_contained_count(&self) -> usize {
        ContainModuleInterface::get_contained_count(&self.base)
    }

    fn get_player_who_entered(&self) -> PlayerMaskType {
        self.base.get_player_who_entered()
    }

    fn get_max_capacity(&self) -> usize {
        let max = self.base.get_contain_max();
        if max < 0 { usize::MAX } else { max as usize }
    }



    fn set_evac_disposition(&mut self, disposition: crate::common::UnsignedInt) {
        let mapped = match disposition {
            1 => EvacDisposition::ToLeft,
            2 => EvacDisposition::ToRight,
            3 => EvacDisposition::BurstFromCenter,
            _ => EvacDisposition::Invalid,
        };
        GarrisonContain::set_evac_disposition(self, mapped);
    }

    fn on_owner_created(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.on_object_created().map_err(|e| e.into())
    }

    fn update(&mut self) -> Result<UpdateSleepTime, Box<dyn std::error::Error + Send + Sync>> {
        GarrisonContain::update(self).map_err(|e| e.into())
    }

    fn on_damage(
        &mut self,
        damage_info: &mut DamageInfo,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        GarrisonContain::on_damage(self, damage_info).map_err(|e| e.into())
    }

    fn on_body_damage_state_change(
        &mut self,
        damage_info: &DamageInfo,
        old_state: BodyDamageType,
        new_state: BodyDamageType,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        GarrisonContain::on_body_damage_state_change(self, Some(damage_info), old_state, new_state)
            .map_err(|e| e.into())
    }

    fn on_die(
        &mut self,
        damage_info: Option<&DamageInfo>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.base.on_die(damage_info).map_err(|e| e.into())
    }

    fn on_die_with_owner(
        &mut self,
        owner: &Object,
        damage_info: Option<&DamageInfo>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.base
            .on_die_for_owner(Some(owner), damage_info)
            .map_err(|e| e.into())
    }

    fn on_collide_enter(
        &mut self,
        other_id: ObjectID,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        if !self.base.collide_enter_eject_foreign(other_id)? {
            return Ok(());
        }
        let Some(other) = self.base.objects().get_object(other_id) else {
            return Ok(());
        };
        let valid = other
            .try_read()
            .map(|guard| self.is_valid_container_for(&*guard, true))
            .unwrap_or(false);
        if valid {
            self.add_to_contain(other_id)?;
        }
        Ok(())
    }

    fn is_valid_container_for(&self, obj: &Object, check_capacity: bool) -> bool {
        GarrisonContain::is_valid_container_for(self, obj, check_capacity)
    }

    fn is_valid_container_for_with_world(
        &self,
        obj: &Object,
        owner: &Object,
        check_capacity: bool,
        world: &dyn crate::modules::ai_world::AiWorld,
    ) -> bool {
        self.admits_with_world(obj, owner, check_capacity, world)
    }

    fn is_valid_container_for_with_owner(
        &self,
        obj: &Object,
        owner: &Object,
        check_capacity: bool,
    ) -> bool {
        self.admits_with_owner(obj, owner, check_capacity)
    }

    fn add_to_contain(
        &mut self,
        obj: &Object,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.contain_object(obj.get_id()).map_err(|e| e.into())
    }

    fn enable_load_sounds(
        &mut self,
        enabled: bool,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.base.enable_load_sounds(enabled);
        Ok(())
    }

    fn on_object_wants_to_enter_or_exit(
        &mut self,
        obj: &Object,
        want: ContainWant,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.base.on_object_wants_to_enter_or_exit(obj, want);
        Ok(())
    }

    fn is_garrisonable(&self) -> bool {
        GarrisonContain::is_garrisonable(self)
    }

    fn calc_best_garrison_position(&self, source_pos: &mut Coord3D, target_pos: &Coord3D) -> bool {
        GarrisonContain::calc_best_garrison_position(self, source_pos, target_pos)
    }

    fn is_bustable(&self) -> bool {
        GarrisonContain::is_bustable(self)
    }

    fn is_heal_contain(&self) -> bool {
        GarrisonContain::is_heal_contain(self)
    }

    fn is_immune_to_clear_building_attacks(&self) -> bool {
        GarrisonContain::is_immune_to_clear_building_attacks(self)
    }

    fn get_stealth_units_contained(&self) -> UnsignedInt {
        self.base.get_stealth_units_contained()
    }

    fn get_apparent_controlling_player(
        &self,
        observing_player: Option<&Player>,
    ) -> Option<Arc<RwLock<Player>>> {
        GarrisonContain::get_apparent_controlling_player(self, observing_player)
    }

    fn apparent_controlling_player_for_owner(
        &self,
        owner: &Object,
        observing_player: Option<&Player>,
        player_by_id: &dyn Fn(crate::common::Int) -> Option<Arc<RwLock<Player>>>,
    ) -> Option<Arc<RwLock<Player>>> {
        let my_player = owner
            .get_controlling_player_id()
            .and_then(|id| player_by_id(id as crate::common::Int));
        self.apparent_player_for_controller(my_player, observing_player, player_by_id)
    }

    fn is_passenger_allowed_to_fire(&self, id: Option<ObjectID>) -> bool {
        GarrisonContain::is_passenger_allowed_to_fire(self, id)
    }

    fn passes_weapon_bonus_to_passengers(&self) -> bool {
        self.base.passes_weapon_bonus_to_passengers()
    }

    fn set_passenger_allowed_to_fire(&mut self, allowed: bool) {
        self.base.set_passenger_allowed_to_fire(allowed);
    }

    fn on_containing(
        &mut self,
        obj_id: ObjectID,
        was_selected: bool,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {

        let Some(obj) = self.base.objects().get_object(obj_id) else {
            return Ok(());
        };

        GarrisonContain::on_containing(self, obj_id, was_selected).map_err(|e| e.into())
    }

    fn on_removing(
        &mut self,
        obj_id: ObjectID,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {

        let Some(obj) = self.base.objects().get_object(obj_id) else {
            return Ok(());
        };

        GarrisonContain::on_removing(self, obj_id).map_err(|e| e.into())
    }

    fn remove_all_contained(
        &mut self,
        expose_stealth: bool,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        GarrisonContain::remove_all_contained(self, expose_stealth).map_err(|e| e.into())
    }

    fn on_selling(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        GarrisonContain::on_selling(self).map_err(|e| e.into())
    }

    fn redeploy_riders_at(&mut self, _owner_pos: &Coord3D, _fire_points: &[Matrix3D]) {
        let _ = self.redeploy_occupants();
    }

    fn passengers_in_turret(&self) -> bool {
        self.base.passengers_in_turret()
    }

    fn harm_and_force_exit_all_contained(
        &mut self,
        damage_info: &mut DamageInfo,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        while let Some(object_id) = self.get_contained_objects().first().cloned() {
            let _ = self.release_object(object_id);
            let _ = self.base.objects().with_object_mut(object_id, |guard| {
                let _ = guard.attempt_damage(damage_info);
            });
        }
        Ok(())
    }

    fn kill_all_contained(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        // C++ OpenContain.cpp:411-438: unlink from contain list, invoke
        // onRemoving + onRemovedFrom, and kill in place (no world re-add,
        // no container position snap, no stealth exposure).
        while let Some(object_id) = self.get_contained_objects().first().cloned() {
            let _ = self.base.remove_from_contain_list(object_id);
            let _ = self.on_removing(object_id);
            let _ = self.base.note_removed_from(object_id);
            let _ = self.base.objects().with_object_mut(object_id, |guard| {
                guard.kill(None, None);
            });
        }
        Ok(())
    }

    fn process_damage_to_contained(&mut self, percent_damage: f32) {
        let _ = self.base.process_damage_to_contained(percent_damage);
    }

    fn is_displayed_on_control_bar(&self) -> bool {
        GarrisonContain::is_displayed_on_control_bar(self)
    }

    fn client_visible_contained_flash_as_selected(
        &mut self,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.base
            .client_visible_contained_flash_as_selected()
            .map_err(|e| e.into())
    }

    fn is_enclosing_container_for(&self, _obj: &Object) -> bool {
        self.is_enclosing_container_for_any()
    }

    fn attempt_best_fire_point_position(
        &mut self,
        source_id: ObjectID,
        weapon: &Weapon,
        victim_id: ObjectID,
    ) -> bool {
        GarrisonContain::attempt_best_fire_point_position(self, source_id, weapon, victim_id)
    }

    fn attempt_best_fire_point_position_coord(
        &mut self,
        source_id: ObjectID,
        weapon: &Weapon,
        target_pos: &Coord3D,
    ) -> bool {
        GarrisonContain::attempt_best_fire_point_position_coord(self, source_id, weapon, target_pos)
    }
}

impl ContainerInterface for GarrisonContain {
    fn can_contain(&self, obj: &Object) -> bool {
        self.is_valid_container_for(obj, true)
    }

    fn add_object(&mut self, obj_id: ObjectID) -> GameResult<()> {
        self.add_to_contain(obj_id)
    }

    fn remove_object(&mut self, obj_id: ObjectID) -> GameResult<()> {
        self.remove_from_contain(obj_id, false)
    }

    fn get_usage(&self) -> (u32, u32) {
        let current = self.base.get_contain_count();
        let max = match self.base.get_contain_max() {
            super::CONTAIN_MAX_UNKNOWN => u32::MAX,
            value if value < 0 => u32::MAX,
            value => value as u32,
        };
        (current, max)
    }
}
