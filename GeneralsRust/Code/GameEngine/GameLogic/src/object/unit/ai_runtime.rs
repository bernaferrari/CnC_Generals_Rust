//! Machine-independent native UnitAI operations and the short-lived callback view.

mod goal_cells;
mod locomotion;
mod mood;
mod pathing;
mod state_loan;

pub(in crate::object::unit) use mood::is_attacking_for_runtime;

use super::ai_core::UnitAiState;
use super::ai_helpers::RappelState;
use super::registry::get_unit_arc;
use crate::ai::the_ai;
use crate::ai::turret::{TurretAI, TurretStateMachine};
use crate::common::{
    CommandSourceType, Coord3D, INVALID_ID, KindOf, LOGICFRAMES_PER_SECOND, ModelConditionFlags,
    ObjectID, Real, TurretType,
};
use crate::helpers::{TheGameLogic, TheTerrainLogic};
use crate::modules::PhysicsBehaviorExt;
use crate::modules::FAST_AS_POSSIBLE;
use crate::object::Object;
use crate::object::registry::OBJECT_REGISTRY;
use crate::physics::GRAVITY;
use crate::weapon::WeaponSlotType;
use log::error;
use std::sync::{Arc, RwLock, Weak};

impl UnitAiState {
    /// Upgrade this runtime's construction-bound owner. A stale native owner
    /// never selects another instance by numeric ObjectID.
    pub(super) fn native_owner(&self) -> Option<Arc<RwLock<Object>>> {
        self.owner.as_ref().and_then(Weak::upgrade)
    }

    /// C++ `TheLocomotorStore` of the engine that owns this unit's Object.
    pub(super) fn owning_locomotor_store(&self) -> Option<Arc<crate::locomotor::LocomotorStore>> {
        #[cfg(test)]
        if self.owner.is_none() {
            return self.fixture_locomotors.clone();
        }
        self.native_owner()?.read().ok()?.owning_locomotor_store()
    }

    pub(super) fn get_supply_truck_ai_interface(
        &self,
    ) -> Option<&dyn crate::modules::SupplyTruckAIInterface> {
        if let Some(ai) = self.components.chinook_ai.as_ref() {
            Some(ai as &dyn crate::modules::SupplyTruckAIInterface)
        } else if let Some(ai) = self.components.worker_ai.as_ref() {
            Some(ai as &dyn crate::modules::SupplyTruckAIInterface)
        } else {
            self.components
                .supply_truck_ai
                .as_ref()
                .map(|ai| ai as &dyn crate::modules::SupplyTruckAIInterface)
        }
    }

    pub(super) fn get_supply_truck_ai_interface_mut(
        &mut self,
    ) -> Option<&mut dyn crate::modules::SupplyTruckAIInterface> {
        if let Some(ai) = self.components.chinook_ai.as_mut() {
            Some(ai as &mut dyn crate::modules::SupplyTruckAIInterface)
        } else if let Some(ai) = self.components.worker_ai.as_mut() {
            Some(ai as &mut dyn crate::modules::SupplyTruckAIInterface)
        } else {
            self.components
                .supply_truck_ai
                .as_mut()
                .map(|ai| ai as &mut dyn crate::modules::SupplyTruckAIInterface)
        }
    }

    pub(super) fn get_preferred_height(&self) -> Option<Real> {
        self.data.get_preferred_height()
    }

    pub(super) fn with_cur_locomotor(&self, f: &mut dyn FnMut(&crate::locomotor::Locomotor)) {
        self.data.with_cur_locomotor(f)
    }

    pub(super) fn with_cur_locomotor_mut(
        &mut self,
        f: &mut dyn FnMut(&mut crate::locomotor::Locomotor),
    ) {
        self.data.with_cur_locomotor_mut(f)
    }

    pub(super) fn get_last_command_source(&self) -> CommandSourceType {
        self.data.get_last_command_source()
    }

    pub(super) fn set_last_command_source(&mut self, source: CommandSourceType) {
        self.data.set_last_command_source(source)
    }

    pub(super) fn set_locomotor_goal_orientation(&mut self, angle: Real) {
        self.data.set_locomotor_goal_orientation(angle)
    }

    pub(super) fn set_locomotor_goal_position_explicit(&mut self, pos: Coord3D) {
        self.data.set_locomotor_goal_position_explicit(pos)
    }

    pub(super) fn friend_ending_move(&mut self) {
        self.data.friend_ending_move()
    }

    pub(super) fn friend_starting_move(&mut self) {
        self.data.friend_starting_move()
    }

    pub(super) fn get_desired_speed(&self) -> Real {
        self.data.get_desired_speed()
    }

    pub(super) fn set_desired_speed(&mut self, speed: Real) {
        self.data.set_desired_speed(speed)
    }

    pub(super) fn is_in_rappel_state(&self) -> bool {
        self.data.is_in_rappel_state()
    }

    pub(super) fn is_doing_combat_drop(&self) -> bool {
        self.components
            .chinook_ai
            .as_ref()
            .map(|ai| ai.is_doing_combat_drop())
            .unwrap_or(false)
    }

    pub(super) fn is_temporarily_preventing_aim_success(&self) -> bool {
        self.components
            .jet_ai
            .as_ref()
            .map(|jet| jet.is_temporarily_preventing_aim_success())
            .unwrap_or(false)
    }

    pub(super) fn add_targeter(&mut self, id: ObjectID, add: bool) {
        if let Some(jet_ai) = self.components.jet_ai.as_mut() {
            jet_ai.add_targeter(id, add);
        }
    }

    pub(super) fn clear_guard_target_type(&mut self) {
        self.data.clear_guard_target_type()
    }

    pub(super) fn set_turret_target_object(
        &mut self,
        turret: TurretType,
        target_id: Option<ObjectID>,
        force_attacking: bool,
    ) {
        if let Some(machine) = self.ensure_turret_machine(turret) {
            machine
                .turret_mut()
                .set_current_target_with_force(target_id, force_attacking);
        }
    }

    pub(super) fn is_weapon_slot_on_turret_and_aiming_at_target(
        &self,
        slot: WeaponSlotType,
        target: ObjectID,
    ) -> bool {
        self.data
            .is_weapon_slot_on_turret_and_aiming_at_target(slot, target)
    }

    pub(super) fn ignore_obstacle(
        &mut self,
        obj_id: Option<ObjectID>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.data.ignore_obstacle(obj_id)
    }

    pub(super) fn ignore_obstacle_id(
        &mut self,
        id: ObjectID,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.data.ignore_obstacle_id(id)
    }

    pub(super) fn set_current_goal_path_index(
        &mut self,
        index: i32,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.data.set_current_goal_path_index(index)
    }

    pub(super) fn get_current_goal_path_index(&self) -> i32 {
        self.data.get_current_goal_path_index()
    }

    pub(super) fn set_can_path_through_units(
        &mut self,
        value: bool,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.data.set_can_path_through_units(value)
    }

    pub(super) fn get_can_path_through_units(&self) -> bool {
        self.data.get_can_path_through_units()
    }

    pub(super) fn get_crate_id(&self) -> ObjectID {
        self.crate_created
    }

    pub(super) fn get_current_victim(&self) -> Option<ObjectID> {
        (self.current_victim_id != INVALID_ID).then_some(self.current_victim_id)
    }

    pub(super) fn set_current_victim(&mut self, victim: Option<ObjectID>) {
        // AIUpdate.cpp:4173–4190 notifies the old target synchronously before
        // clearing the victim. A self-target uses this exact runtime instead
        // of trying to lock its cached interface while we are executing it.
        if victim.is_none() && self.current_victim_id != INVALID_ID {
            let old_id = self.current_victim_id;
            if old_id == self.unit_id {
                self.add_targeter(self.unit_id, false);
            } else if let Some(ai) = OBJECT_REGISTRY
                .with_object(old_id, |old_guard| old_guard.get_ai_update_interface())
                .flatten()
                && let Ok(mut ai_guard) = ai.lock()
            {
                ai_guard.add_targeter(self.unit_id, false);
            }
        }

        // A non-null assignment deliberately does not add a targeter yet.
        self.current_victim_id = victim.unwrap_or(INVALID_ID);
    }

    pub(super) fn check_for_crate_to_pickup_id(&mut self) -> ObjectID {
        if self.crate_created == crate::common::INVALID_ID {
            return INVALID_ID;
        }
        // C++ clears m_crateCreated before the lookup, so the processed marker
        // does not yield a crate object from this path.
        self.crate_created = crate::common::INVALID_ID;
        INVALID_ID
    }

    pub(super) fn set_original_victim_pos(&mut self, pos: Option<Coord3D>) {
        self.data.set_original_victim_pos(pos)
    }

    pub(super) fn set_prior_waypoint_id(&mut self, waypoint_id: crate::waypoint::WaypointId) {
        self.data.set_prior_waypoint_id(waypoint_id)
    }

    pub(super) fn set_current_waypoint_id(&mut self, waypoint_id: crate::waypoint::WaypointId) {
        self.data.set_current_waypoint_id(waypoint_id)
    }

    pub(super) fn set_completed_waypoint_id(
        &mut self,
        waypoint_id: Option<crate::waypoint::WaypointId>,
    ) {
        self.data.set_completed_waypoint_id(waypoint_id)
    }

    pub(super) fn set_allow_invalid_position(
        &mut self,
        allow: bool,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.data.set_allow_invalid_position(allow)
    }

    pub(super) fn set_precise_z_pos(
        &mut self,
        precise: bool,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.data.set_precise_z_pos(precise)
    }

    pub(super) fn snap_closest_goal_position(
        &mut self,
        owner: &Object,
        goal: &mut Coord3D,
    ) -> bool {
        let Some(pathfinder) = the_ai().read().ok().and_then(|ai| ai.pathfinder()) else {
            return false;
        };
        let Some(pathfinder) = pathfinder.read().ok() else {
            return false;
        };
        pathfinder.snap_closest_goal_position_with_observations(
            owner,
            &self.data.locomotor_set,
            goal,
            Some(self.data.get_ignored_obstacle_id()),
            Some(self.data.is_aircraft_that_adjusts_destination()),
            None,
        );
        true
    }

    pub(super) fn adjust_destination(&mut self, goal: &mut Coord3D) -> bool {
        let Some(owner) = self.native_owner() else {
            return false;
        };
        let Ok(owner) = owner.read() else {
            return false;
        };
        if self.data.locomotor_set.get_active().is_none() {
            return false;
        }
        let ai = the_ai();
        let Some(pathfinder) = ai.read().ok().and_then(|ai| ai.pathfinder()) else {
            return false;
        };
        let Some(pathfinder) = pathfinder.read().ok() else {
            return false;
        };
        let mut candidate = *goal;
        let is_human = owner
            .with_controlling_player(|player| {
                player.get_player_type() != crate::player::PlayerType::Computer
            })
            .unwrap_or(true);
        if !pathfinder.adjust_destination_with_observations(
            &owner,
            &self.data.locomotor_set,
            &mut candidate,
            self.data.get_ignored_obstacle_id(),
            self.data.is_aircraft_that_adjusts_destination(),
            is_human,
            None,
        ) {
            return false;
        }
        *goal = candidate;
        true
    }

    pub(super) fn set_adjusts_destination(&mut self, adjust: bool) {
        if let Some(unit) = get_unit_arc(self.unit_id)
            && let Ok(mut guard) = unit.write()
        {
            guard.path_adjusts_destination = adjust;
            if let Some(state) = guard.path_following_state.as_mut() {
                state.adjusts_destination = adjust;
            }
        }
    }

    pub(super) fn owner_object_id(&self) -> Option<ObjectID> {
        (self.unit_id != INVALID_ID).then_some(self.unit_id)
    }

    pub(super) fn wake_up_now(&self) {
        let now = TheGameLogic::get_frame();
        let object = match self.owner.as_ref() {
            Some(owner) => owner.upgrade(),
            None => OBJECT_REGISTRY.get_object(self.unit_id),
        };
        if let Some(object) = object
            && let Ok(guard) = object.read()
        {
            guard.reschedule_ai_update(now.saturating_add(1));
        }
    }

    pub(super) fn friend_get_turret_sync(&self) -> TurretType {
        self.data.friend_get_turret_sync()
    }

    pub(super) fn friend_set_turret_sync(&mut self, turret: TurretType) {
        self.data.friend_set_turret_sync(turret)
    }

    pub(super) fn ensure_turret_machine(
        &mut self,
        turret: TurretType,
    ) -> Option<&mut TurretStateMachine> {
        match turret {
            TurretType::Primary => {
                if self.data.turret_primary_machine.is_none() {
                    self.data.turret_primary_machine =
                        self.build_turret_machine(TurretType::Primary);
                }
                self.data.turret_primary_machine.as_mut()
            }
            TurretType::Secondary => {
                if self.data.turret_secondary_machine.is_none() {
                    self.data.turret_secondary_machine =
                        self.build_turret_machine(TurretType::Secondary);
                }
                self.data.turret_secondary_machine.as_mut()
            }
            TurretType::Invalid => None,
        }
    }

    /// C++ `UnitAI::UnitAI` turret build (AIUpdate.cpp): create the `TurretAI`,
    /// apply `TurretAIData`, then construct `TurretStateMachine`, which defines
    /// the states and enters IDLE (TurretAI.cpp:248-298). The turret bundle is
    /// owned outright — no shared handle.
    pub(super) fn build_turret_machine(&self, turret: TurretType) -> Option<TurretStateMachine> {
        // C++ AIUpdate only constructs configured turrets. Clearing a target
        // on an absent turret is a no-op, not a new Idle state (and RNG draw).
        let data = match turret {
            TurretType::Primary => self.data.turret_primary_data.as_ref()?,
            TurretType::Secondary => self.data.turret_secondary_data.as_ref()?,
            TurretType::Invalid => return None,
        };
        let owner_id = match self.owner.as_ref() {
            Some(owner) => owner.upgrade()?.read().ok()?.get_id(),
            None => {
                let unit = get_unit_arc(self.unit_id)?;
                unit.read().ok()?.base_arc().read().ok()?.get_id()
            }
        };
        let mut turret_ai = TurretAI::new(owner_id);
        let slot = match turret {
            TurretType::Primary => WeaponSlotType::Primary,
            TurretType::Secondary => WeaponSlotType::Secondary,
            TurretType::Invalid => WeaponSlotType::Primary,
        };
        turret_ai.set_weapon_slot(slot);
        let mask = match slot {
            WeaponSlotType::Primary => 1u32 << 0,
            WeaponSlotType::Secondary => 1u32 << 1,
            WeaponSlotType::Tertiary => 1u32 << 2,
        };
        turret_ai.apply_config(data);
        if data.turret_weapon_slots == 0 {
            error!("TurretAIData missing ControlledWeaponSlots; applying slot fallback.");
            turret_ai.set_turret_weapon_slots_mask(mask);
        }
        Some(TurretStateMachine::new(turret_ai))
    }

    /// Resolve the existing admitted owner; legacy Unit test fixtures retain
    /// their actual base Object, rather than constructing a second owner.
    pub(super) fn rappel_owner(&self) -> Option<Arc<RwLock<Object>>> {
        if let Some(owner) = self.owner.as_ref() {
            // Expired native identity cannot select another world's same ID.
            return owner.upgrade();
        }
        OBJECT_REGISTRY.get_object(self.unit_id).or_else(|| {
            get_unit_arc(self.unit_id).and_then(|unit| unit.read().ok().map(|unit| unit.base_arc()))
        })
    }

    pub(super) fn start_rappel_state(
        &mut self,
        owner: &Arc<RwLock<Object>>,
        target_id: Option<ObjectID>,
    ) -> Result<(), String> {
        // C++ AIStates.cpp:481-514 — release the exact owner before callbacks
        // that can synchronously inspect or reschedule that Object.
        let physics = {
            let mut obj = owner.write().map_err(|_| "base object lock poisoned")?;
            if !obj.is_kind_of(KindOf::CanRappel) {
                return Err("unit cannot rappel".to_string());
            }
            obj.set_model_condition_state(ModelConditionFlags::RAPPELLING);
            obj.get_physics()
        };
        if let Some(physics) = physics {
            physics.reset_dynamic_physics();
        }

        // No owner guard spans the target query, including target == owner.
        let target = target_id.and_then(|id| {
            OBJECT_REGISTRY
                .with_object(id, |obj| {
                    (!obj.is_effectively_dead() && obj.is_kind_of(KindOf::Structure))
                        .then(|| (id, obj.get_geometry_info().get_max_height_above_position()))
                })
                .flatten()
        });
        let terrain = TheTerrainLogic::get().ok_or("terrain logic unavailable")?;
        let mut obj = owner.write().map_err(|_| "base object lock poisoned")?;
        let pos = *obj.get_position();
        let layer = terrain.get_highest_layer_for_destination(&pos);
        let mut dest_z = terrain.get_layer_height(pos.x, pos.y, layer);
        if let Some((_, height)) = target {
            dest_z += height;
        } else {
            obj.set_layer(layer);
            obj.set_destination_layer(layer);
        }
        let max_rappel_rate = GRAVITY.abs() * (LOGICFRAMES_PER_SECOND as Real) * 2.5;
        self.data.rappel_state = Some(RappelState {
            rappel_rate: -self.data.desired_speed.min(max_rappel_rate),
            dest_z,
            target_is_bldg: target.is_some(),
            target_id: target.map(|(id, _)| id),
        });
        Ok(())
    }

    pub(super) fn finish_rappel_state(&mut self) {
        if let Some(owner) = self.rappel_owner()
            && let Ok(mut obj) = owner.write()
        {
            obj.clear_model_condition_state(ModelConditionFlags::RAPPELLING);
        }
        self.data.desired_speed = FAST_AS_POSSIBLE;
        self.data.rappel_state = None;
        if self.data.current_command == Some(crate::ai::AiCommandType::RappelInto) {
            self.data.current_command = None;
        }
    }

    pub(super) fn idle_blocked_by_specialized_ai(&self) -> bool {
        self.components
            .jet_ai
            .as_ref()
            .is_some_and(|ai| ai.should_block_idle(self.data.pending_command))
            || self
                .components
                .hack_internet_ai
                .as_ref()
                .is_some_and(|ai| ai.has_pending_command())
    }

    pub(super) fn set_final_position(&mut self, position: &Coord3D) {
        self.data.final_position = *position;
        self.data.do_final_position = false;
    }

    pub(super) fn remove_pathfinder_goal(&mut self) {
        self.remove_stored_pathfinder_goal();
    }

    pub(super) fn set_locomotor_goal_position_on_path(&mut self) {
        self.data.set_locomotor_goal_position_on_path();
    }

    pub(super) fn is_idle_with_parent_state(&self, parent_is_idle: bool) -> bool {
        !self.idle_blocked_by_specialized_ai() && parent_is_idle
    }
}
