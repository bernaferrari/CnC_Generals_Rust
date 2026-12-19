//! Exit path cycling, door condition pulses, and hurry/door exit choreography.

use std::sync::{Arc, Mutex};

use super::{ObjectTemplate, OpenContain};
use crate::ai::the_ai;
use crate::common::{
    CommandSourceType, Coord3D, GameResult, KindOf, LOGICFRAMES_PER_SECOND, ObjectID,
    PathfindLayerEnum, UnsignedInt,
};
use crate::helpers::TheTerrainLogic;
use crate::modules::ExitDoorType;
use crate::object::Object;

struct ExitPrep {
    owner_id: ObjectID,
    end_pos: Coord3D,
    exit_path: Vec<Coord3D>,
    /// Physics descriptor and existing AI handle detached before exit callbacks.
    physics: Option<crate::object::PhysicsInterfaceHandle>,
    ai: Option<Arc<Mutex<dyn crate::modules::AIUpdateInterface>>>,
}

fn queue_produced_exit(
    objects: &crate::object::registry::ObjectLookup,
    obj_id: ObjectID,
    exit: crate::object::PendingProducedExit,
) {
    let Some(obj) = objects.get_object(obj_id) else {
        return;
    };
    let mut owner = crate::write_or_recover(&obj);
    owner.ai_pending_produced_exits.push(exit);
}

/// C++ reads `getAllowToFall`, sets false for `aiFollowPath`/`updateGoal`, then restores.
/// One canonical-state borrow reads and writes, then ends before AI callbacks.
/// `WouldBlock` means physics is already borrowed; never reenter that state.
pub(super) fn pause_allow_to_fall(physics: &crate::object::PhysicsInterfaceHandle) -> Option<bool> {
    let mut guard = crate::try_lock_result_or_recover(physics.try_access())?;
    let previous = guard.get_allow_to_fall();
    guard.set_allow_to_fall(false);
    Some(previous)
}

pub(super) fn restore_allow_to_fall(physics: &crate::object::PhysicsInterfaceHandle, allow: bool) {
    let Some(mut guard) = crate::try_lock_result_or_recover(physics.try_access()) else {
        return;
    };
    guard.set_allow_to_fall(allow);
}

impl OpenContain {
    /// Reserve door for exit
    pub fn reserve_door_for_exit(
        &self,
        obj_type: &ObjectTemplate,
        specific_object: &Object,
    ) -> GameResult<ExitDoorType> {
        let _ = (obj_type, specific_object);
        Ok(ExitDoorType::Primary)
    }

    pub(super) fn exit_bone_names_for_next_path(&mut self) -> (String, String) {
        let number_exits = self.module_data.read().number_of_exit_paths;
        let path = self
            .exit_path_cursor
            .select(number_exits)
            .expect("exit path requested only with a positive authored count");
        self.exit_path_cursor = path.next;
        path.bone_names()
    }

    fn next_exit_positions(&mut self, owner: &Object) -> (Coord3D, Coord3D) {
        if self.module_data.read().number_of_exit_paths <= 0 {
            let pos = *owner.get_position();
            return (pos, pos);
        }

        let (start_bone, end_bone) = self.exit_bone_names_for_next_path();
        let (_, start_pos, _) = owner.get_single_logical_bone_position(&start_bone);
        let (_, end_pos, _) = owner.get_single_logical_bone_position(&end_bone);
        (start_pos, end_pos)
    }

    fn next_exit_snapshot(
        &mut self,
    ) -> Option<(Coord3D, Coord3D, f32, PathfindLayerEnum, ObjectID)> {
        if self.module_data.read().number_of_exit_paths <= 0 {
            return None;
        }
        let (start_bone, end_bone) = self.exit_bone_names_for_next_path();
        self.with_object(|owner| {
            let (_, start_pos, _) = owner.get_single_logical_bone_position(&start_bone);
            let (_, end_pos, _) = owner.get_single_logical_bone_position(&end_bone);
            (
                start_pos,
                end_pos,
                owner.get_orientation(),
                owner.get_layer(),
                owner.get_id(),
            )
        })
    }

    fn destination_layer(pos: &Coord3D) -> PathfindLayerEnum {
        TheTerrainLogic::get()
            .map(|terrain| terrain.get_layer_for_destination(pos))
            .unwrap_or(PathfindLayerEnum::Ground)
    }

    pub(super) fn add_to_pathfind_map(object_id: ObjectID, pos: Coord3D) {
        let ai_store = the_ai();
        if let Ok(ai_guard) = ai_store.read()
            && let Some(pathfinder) = ai_guard.pathfinder()
            && let Ok(mut pf) = pathfinder.write()
        {
            pf.add_object_to_map(object_id, &[pos], false);
        }
    }

    fn refresh_owner_pathfind_goal(&self) {
        // The owner's AI updates its Object goal. End the Object borrow before
        // calling it, rather than discovering the same owner inside that borrow.
        let Some((owner_id, owner_pos, vehicle, owner_ai)) = self.with_object(|owner| {
            (
                owner.get_id(),
                *owner.get_position(),
                owner.is_kind_of(KindOf::Vehicle),
                owner.get_ai_update_interface(),
            )
        }) else {
            return;
        };
        let Some(owner_ai) = owner_ai else {
            return;
        };
        let Ok(mut owner_ai_guard) = owner_ai.try_lock() else {
            return;
        };
        if !owner_ai_guard.is_idle() || !vehicle {
            return;
        }
        let ai_store = the_ai();
        if let Ok(ai_guard) = ai_store.read()
            && let Some(pathfinder) = ai_guard.pathfinder()
            && let Ok(mut pf) = pathfinder.write()
        {
            pf.remove_object_from_map(owner_id, &[owner_pos]);
            pf.add_object_to_map(owner_id, &[owner_pos], false);
        }
        let owner_layer = Self::destination_layer(&owner_pos);
        let _ = owner_ai_guard.update_goal_position(&owner_pos, owner_layer);
    }

    fn prepare_removed_object(
        &mut self,
        obj_id: ObjectID,
        hurry: bool,
    ) -> GameResult<Option<ExitPrep>> {
        let Some(obj) = self.objects().get_object(obj_id) else {
            return Ok(None);
        };

        let owner_id = self.get_object_id();
        if owner_id == crate::common::INVALID_ID {
            return Ok(None);
        }

        if self
            .containment_door
            .open(self.module_data.read().door_open_time)
            .is_some()
        {
            self.set_door_condition(true);
        }
        if self.module_data.read().number_of_exit_paths <= 0 {
            if let Ok(rider) = obj.try_read() {
                Self::add_to_pathfind_map(obj_id, *rider.get_position());
            }
            return Ok(None);
        }

        let Some((start_pos, mut end_pos, exit_angle, owner_layer, owner_id)) =
            self.next_exit_snapshot()
        else {
            return Ok(None);
        };

        let (exit_id, physics, ai) = if let Ok(mut exit_guard) = obj.write() {
            let _ = exit_guard.set_position(&start_pos);
            let _ = exit_guard.set_orientation(exit_angle);
            exit_guard.set_layer(owner_layer);
            (
                exit_guard.get_id(),
                exit_guard.get_physics(),
                exit_guard.get_ai_update_interface(),
            )
        } else {
            return Ok(None);
        };

        Self::add_to_pathfind_map(exit_id, start_pos);
        // Hurry exits keep the original bone endpoint before adjustment;
        // ordinary exits duplicate the adjusted endpoint (OpenContain.cpp).
        let mut exit_path = Vec::with_capacity(3);
        if hurry {
            exit_path.push(end_pos);
        }
        if let Some(ai) = ai.as_ref() {
            self.refresh_owner_pathfind_goal();
            if let Ok(mut ai_guard) = ai.try_lock() {
                let _ = ai_guard.ignore_obstacle(None);
                ai_guard.set_ignore_collision_time(LOGICFRAMES_PER_SECOND as UnsignedInt);
                let _ = ai_guard.adjust_destination(&mut end_pos);
            }
        }
        if !hurry {
            exit_path.push(end_pos);
        }
        exit_path.push(end_pos);
        if self.rally_point_exists {
            exit_path.push(self.rally_point);
        }

        Ok(Some(ExitPrep {
            owner_id,
            end_pos,
            exit_path,
            physics,
            ai,
        }))
    }

    pub fn exit_object_via_door(
        &mut self,
        obj_id: ObjectID,
        exit_door: ExitDoorType,
    ) -> GameResult<()> {
        let Some(_obj) = self.objects().get_object(obj_id) else {
            return Ok(());
        };

        if matches!(exit_door, ExitDoorType::None | ExitDoorType::NoneAvailable) {
            return Ok(());
        }

        self.remove_from_contain(obj_id, false)?;
        self.exit_removed_object_via_door(obj_id)
    }

    /// Continue the inherited exit after the concrete container has run removal.
    /// Transport removal must clear its own held/loaded and capacity state first.
    pub(in crate::object::contain) fn exit_removed_object_via_door(
        &mut self,
        obj_id: ObjectID,
    ) -> GameResult<()> {
        let Some(prep) = self.prepare_removed_object(obj_id, false)? else {
            return Ok(());
        };

        // C++ clears allow-to-fall only around aiFollowPath + updateGoal, then restores
        // the copied flag. The canonical descriptor was taken in prepare_removed_object;
        // release its state borrow before AI callbacks re-query that same module.
        // ignoreObstacle(NULL) already ran in prepare when this call owns the clear.
        let paused_allow_to_fall = if prep.ai.is_some() {
            prep.physics.as_ref().and_then(pause_allow_to_fall)
        } else {
            None
        };

        let dispatched = match prep.ai.as_ref().and_then(|ai| ai.try_lock().ok()) {
            Some(mut ai_guard) => {
                let mut params = crate::ai::AiCommandParams::new(
                    crate::ai::AiCommandType::FollowPath,
                    CommandSourceType::FromAi,
                );
                params.coords = prep.exit_path.clone();
                params.obj = Some(prep.owner_id);
                let _ = ai_guard.execute_command(&params);
                let _ = ai_guard
                    .update_goal_position(&prep.end_pos, Self::destination_layer(&prep.end_pos));
                true
            }
            None => false,
        };
        if !dispatched {
            queue_produced_exit(
                &self.objects(),
                obj_id,
                crate::object::PendingProducedExit::Follow {
                    path: prep.exit_path,
                    ignore_id: prep.owner_id,
                    end: prep.end_pos,
                },
            );
        }

        if let Some(previous) = paused_allow_to_fall
            && let Some(physics) = prep.physics.as_ref()
        {
            restore_allow_to_fall(physics, previous);
        }

        Ok(())
    }

    pub fn exit_object_in_a_hurry(&mut self, obj_id: ObjectID) -> GameResult<()> {
        if self.objects().get_object(obj_id).is_none() {
            return Ok(());
        }
        self.remove_from_contain(obj_id, false)?;
        self.exit_removed_object_in_a_hurry(obj_id)
    }

    pub(in crate::object::contain) fn exit_removed_object_in_a_hurry(
        &mut self,
        obj_id: ObjectID,
    ) -> GameResult<()> {
        let Some(prep) = self.prepare_removed_object(obj_id, true)? else {
            return Ok(());
        };

        if let Some(ai) = prep.ai.as_ref() {
            if let Ok(mut ai_guard) = ai.try_lock() {
                ai_guard.do_quick_exit(&prep.exit_path);
                let _ = ai_guard
                    .update_goal_position(&prep.end_pos, Self::destination_layer(&prep.end_pos));
            } else {
                queue_produced_exit(
                    &self.objects(),
                    obj_id,
                    crate::object::PendingProducedExit::Quick(prep.exit_path),
                );
            }
        }

        Ok(())
    }

    /// Unreserve door for exit
    pub fn unreserve_door_for_exit(&self, exit_door: ExitDoorType) -> GameResult<()> {
        let _ = exit_door;
        Ok(())
    }

    /// Check if exit is currently busy
    pub fn is_exit_busy(&self) -> bool {
        // Implementation would check if exit paths are busy
        false
    }
}
