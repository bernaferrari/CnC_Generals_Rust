//! `ContainModuleInterface` and `ContainerInterface` implementations for `OpenContain`.

use super::super::ContainerInterface;
use super::{CONTAIN_MAX_UNKNOWN, OpenContain};
use crate::common::{Coord3D, GameResult, KindOf, Matrix3D, ObjectID, PlayerMaskType, UnsignedInt};
use crate::damage::DamageInfo;
use crate::modules::{ContainModuleInterface, ContainWant, ExitDoorType, UpdateSleepTime};
use crate::object::Object;
use crate::object::die::DieMuxDataExt;

impl ContainModuleInterface for OpenContain {
    fn bind_owning_world(
        &mut self,
        world: &std::sync::Weak<crate::system::engine_stores::WorldServices>,
    ) {
        OpenContain::bind_owning_world(self, world);
    }

    fn supports_owned_numbered_exit(&self) -> bool {
        self.module_data.read().number_of_exit_paths > 0
    }

    fn finish_owned_numbered_exit(
        &mut self,
        world: &mut dyn crate::modules::ai_world::AiWorld,
    ) -> crate::modules::OwnedContainExitPath {
        self.finish_numbered_exit_with_world(world)
    }

    fn supports_owned_zero_path_exit(&self) -> bool {
        self.module_data.read().number_of_exit_paths <= 0
    }

    fn finish_owned_zero_path_exit(&mut self, world: &mut dyn crate::modules::ai_world::AiWorld) {
        self.finish_zero_path_exit_with_world(world);
    }

    fn supports_owned_enter(&self) -> bool {
        true
    }

    fn remove_from_contain_with_world(
        &mut self,
        id: ObjectID,
        expose: bool,
        world: &mut dyn crate::modules::ai_world::AiWorld,
    ) -> Result<(), String> {
        self.remove_with_world(id, expose, world)
    }

    fn add_to_contain_with_world(
        &mut self,
        passenger: ObjectID,
        world: &mut dyn crate::modules::ai_world::AiWorld,
    ) -> Result<(), String> {
        self.enter_with_world(passenger, world)
    }

    fn snapshot_load_post_process_with_world(
        &mut self,
        world: &mut dyn crate::modules::ai_world::AiWorld,
    ) -> Result<(), String> {
        self.load_post_process_with_world(world)
    }

    fn can_contain(&self, object_id: ObjectID) -> bool {
        self.objects()
            .with_object(object_id, |obj_guard| {
                OpenContain::is_valid_container_for(self, obj_guard, true)
            })
            .unwrap_or(false)
    }

    fn contain_object(&mut self, object_id: ObjectID) -> Result<(), String> {
        self.add_to_contain(object_id).map_err(|e| e.to_string())
    }

    fn release_object(&mut self, object_id: ObjectID) -> Result<(), String> {
        self.remove_from_contain(object_id, false)
            .map_err(|e| e.to_string())
    }

    fn remove_from_contain(
        &mut self,
        object_id: ObjectID,
        expose_stealth: bool,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        OpenContain::remove_from_contain(self, object_id, expose_stealth).map_err(|e| e.into())
    }

    fn get_contained_objects(&self) -> std::borrow::Cow<'_, [ObjectID]> {
        std::borrow::Cow::Borrowed(&self.contained_object_ids)
    }

    fn get_contained_count(&self) -> usize {
        self.contained_object_ids.len()
    }

    fn get_stealth_units_contained(&self) -> UnsignedInt {
        OpenContain::get_stealth_units_contained(self)
    }

    fn get_max_capacity(&self) -> usize {
        let capacity = self.module_data.read().contain_max;
        if capacity < 0 {
            usize::MAX
        } else {
            capacity as usize
        }
    }

    fn update(&mut self) -> Result<UpdateSleepTime, Box<dyn std::error::Error + Send + Sync>> {
        OpenContain::update(self).map_err(|e| e.into())
    }

    fn on_damage(
        &mut self,
        info: &mut DamageInfo,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        OpenContain::on_damage(self, info).map_err(|e| e.into())
    }

    fn on_die(
        &mut self,
        damage_info: Option<&DamageInfo>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        OpenContain::on_die(self, damage_info).map_err(|e| e.into())
    }

    fn on_die_with_owner(
        &mut self,
        owner: &Object,
        damage_info: Option<&DamageInfo>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        OpenContain::on_die_for_owner(self, Some(owner), damage_info).map_err(|e| e.into())
    }

    fn on_collide_enter(
        &mut self,
        other_id: ObjectID,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        OpenContain::on_collide_enter(self, other_id).map_err(|e| e.into())
    }

    fn on_delete(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        OpenContain::on_delete(self).map_err(|e| e.into())
    }

    fn is_valid_container_for(&self, obj: &Object, check_capacity: bool) -> bool {
        OpenContain::is_valid_container_for(self, obj, check_capacity)
    }

    fn is_valid_container_for_with_world(
        &self,
        obj: &Object,
        owner: &Object,
        capacity: bool,
        world: &dyn crate::modules::ai_world::AiWorld,
    ) -> bool {
        OpenContain::is_valid_container_for_with_world(self, obj, owner, capacity, world)
    }

    fn is_valid_container_for_with_owner(
        &self,
        obj: &Object,
        owner: &Object,
        check_capacity: bool,
    ) -> bool {
        OpenContain::is_valid_container_for_with_owner(self, obj, owner, check_capacity)
    }

    fn add_to_contain(
        &mut self,
        obj: &Object,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.contain_object(obj.get_id()).map_err(|e| e.into())
    }

    fn add_to_contain_list(
        &mut self,
        obj: &Object,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        OpenContain::add_to_contain_list(self, obj.get_id()).map_err(|e| e.into())
    }

    fn enable_load_sounds(
        &mut self,
        enabled: bool,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        OpenContain::enable_load_sounds(self, enabled);
        Ok(())
    }

    fn on_object_wants_to_enter_or_exit(
        &mut self,
        obj: &Object,
        want: ContainWant,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        OpenContain::on_object_wants_to_enter_or_exit(self, obj, want);
        Ok(())
    }

    fn is_immune_to_clear_building_attacks(&self) -> bool {
        true
    }

    fn is_passenger_allowed_to_fire(&self, id: Option<ObjectID>) -> bool {
        OpenContain::is_passenger_allowed_to_fire(self, id)
    }

    fn passes_weapon_bonus_to_passengers(&self) -> bool {
        OpenContain::passes_weapon_bonus_to_passengers(self)
    }

    fn set_rally_point(&mut self, pos: Coord3D) {
        OpenContain::set_rally_point(self, pos);
    }

    fn get_rally_point(&self) -> Option<Coord3D> {
        OpenContain::get_rally_point(self)
    }

    fn reserve_door_for_exit(
        &mut self,
        _spawner: Option<&Object>,
        _spawn: Option<&Object>,
    ) -> ExitDoorType {
        let _ = (_spawner, _spawn);
        ExitDoorType::Primary
    }

    fn unreserve_door_for_exit(&mut self, door: ExitDoorType) {
        let _ = OpenContain::unreserve_door_for_exit(self, door);
    }

    fn exit_object_via_door(
        &mut self,
        obj_id: ObjectID,
        door: ExitDoorType,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let Some(_obj) = self.objects().get_object(obj_id) else {
            return Ok(());
        };

        OpenContain::exit_object_via_door(self, obj_id, door).map_err(|err| err.into())
    }

    fn exit_object_in_a_hurry(
        &mut self,
        obj_id: ObjectID,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let Some(_obj) = self.objects().get_object(obj_id) else {
            return Ok(());
        };

        OpenContain::exit_object_in_a_hurry(self, obj_id).map_err(|err| err.into())
    }

    fn set_passenger_allowed_to_fire(&mut self, allowed: bool) {
        OpenContain::set_passenger_allowed_to_fire(self, allowed);
    }

    fn has_objects_wanting_to_enter_or_exit(&self) -> bool {
        OpenContain::has_objects_wanting_to_enter_or_exit(self)
    }

    fn on_containing(
        &mut self,
        obj_id: ObjectID,
        was_selected: bool,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let Some(_obj) = self.objects().get_object(obj_id) else {
            return Ok(());
        };

        OpenContain::on_containing(self, obj_id, was_selected).map_err(|e| e.into())
    }

    fn get_player_who_entered(&self) -> PlayerMaskType {
        self.player_who_entered
    }

    fn on_removing(
        &mut self,
        obj_id: ObjectID,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let Some(_obj) = self.objects().get_object(obj_id) else {
            return Ok(());
        };

        OpenContain::on_removing(self, obj_id).map_err(|e| e.into())
    }

    fn remove_all_contained(
        &mut self,
        expose_stealth: bool,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        OpenContain::remove_all_contained(self, expose_stealth).map_err(|e| e.into())
    }

    fn harm_and_force_exit_all_contained(
        &mut self,
        damage_info: &mut DamageInfo,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        OpenContain::harm_and_force_exit_all_contained(self, damage_info).map_err(|e| e.into())
    }

    fn kill_all_contained(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        OpenContain::kill_all_contained(self).map_err(|e| e.into())
    }

    fn process_damage_to_contained(&mut self, percent_damage: f32) {
        let _ = OpenContain::process_damage_to_contained(self, percent_damage);
    }

    fn on_selling(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        OpenContain::on_selling(self).map_err(|e| e.into())
    }

    fn supports_owned_lifecycle(&self) -> bool {
        true
    }

    fn owned_physical_members(&self) -> Option<Vec<ObjectID>> {
        Some(self.contained_object_ids.clone())
    }

    fn owned_death_policy(
        &self,
        owner: &Object,
        damage: &DamageInfo,
    ) -> Option<crate::modules::OwnedContainDeathPolicy> {
        let data = self.module_data.read();
        Some(crate::modules::OwnedContainDeathPolicy {
            applicable: data.die_mux_data.is_die_applicable(owner, damage),
            damage_percent: data.damage_percentage_to_units,
            burned: data.is_burned_death_to_units,
            destroy_blocked: None,
        })
    }

    fn supports_owned_redeployment(&self) -> bool {
        true
    }

    fn begin_owned_redeployment(&mut self) -> Vec<ObjectID> {
        OpenContain::begin_owned_redeployment(self)
    }

    fn owned_next_firepoint(&mut self, bones: &[Matrix3D]) -> Option<Matrix3D> {
        OpenContain::owned_next_firepoint(self, bones)
    }

    fn owned_firepoint_index(&self) -> usize {
        self.fire_point_next as usize
    }

    fn advance_owned_firepoint(&mut self) {
        OpenContain::advance_owned_firepoint(self);
    }

    fn redeploy_riders_at(&mut self, owner_pos: &Coord3D, fire_points: &[Matrix3D]) {
        OpenContain::redeploy_riders_at(self, owner_pos, fire_points);
    }

    fn passengers_in_turret(&self) -> bool {
        self.module_data.read().passengers_in_turret
    }

    fn mark_all_passengers_detected(&mut self) {
        // Use the trait default body via Super? Inherent delegates to trait.
        // Re-implement here so OpenContain callers hit the same path.
        for object_id in self.contained_object_ids.clone() {
            let Some(obj) = self.objects().get_object(object_id) else {
                continue;
            };
            let Ok(obj_guard) = obj.read() else {
                continue;
            };
            if !obj_guard.is_kind_of(KindOf::StealthGarrison) {
                continue;
            }
            if let Some(stealth) = obj_guard.get_stealth()
                && let Ok(mut stealth_guard) = stealth.lock()
            {
                stealth_guard.mark_as_detected();
            }
        }
    }

    fn client_visible_contained_flash_as_selected(
        &mut self,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        OpenContain::client_visible_contained_flash_as_selected(self).map_err(|e| e.into())
    }
}

impl ContainerInterface for OpenContain {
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
        let current = self.get_contain_count();
        let max = match self.get_contain_max() {
            CONTAIN_MAX_UNKNOWN => u32::MAX,
            value if value < 0 => u32::MAX,
            value => value as u32,
        };
        (current, max)
    }
}
