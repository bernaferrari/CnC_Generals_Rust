//! AiGroup command dispatch, membership, attitude, speed, and movement helpers.
//!
//! C++ authority: `GeneralsMD/Code/GameEngine/Source/GameLogic/AI/AIGroup.cpp`.

use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use super::{
    AiCommandInterface, AiCommandParams, AiCommandType, AiError, AiGroup, AttitudeType, ObjectId,
    dual_world_registry_unavailable,
};
use crate::common::{CommandSourceType, Coord2D, Coord3D, DisabledType, FormationID, KindOf, Real};
use crate::modules::{AIAttitudeType, AIUpdateInterface, AIUpdateInterfaceExt};
use crate::object::Object;
use crate::object::registry::OBJECT_REGISTRY;
use crate::path::PATHFIND_CELL_SIZE_F;

fn lookup_member_ai(obj_id: ObjectId) -> Option<Arc<Mutex<dyn AIUpdateInterface>>> {
    OBJECT_REGISTRY
        .with_object(obj_id, |obj_guard| obj_guard.get_ai_update_interface())
        .flatten()
}

fn to_module_attitude(attitude: AttitudeType) -> AIAttitudeType {
    match attitude {
        AttitudeType::Aggressive => AIAttitudeType::Aggressive,
        AttitudeType::Alert => AIAttitudeType::Defensive,
        AttitudeType::Sleep => AIAttitudeType::Sleep,
        AttitudeType::Passive => AIAttitudeType::Passive,
        AttitudeType::Normal | AttitudeType::Invalid => AIAttitudeType::Normal,
    }
}

fn from_module_attitude(attitude: AIAttitudeType) -> AttitudeType {
    match attitude {
        AIAttitudeType::Aggressive => AttitudeType::Aggressive,
        AIAttitudeType::Defensive => AttitudeType::Alert,
        AIAttitudeType::Passive => AttitudeType::Passive,
        AIAttitudeType::Sleep => AttitudeType::Sleep,
        AIAttitudeType::Normal => AttitudeType::Normal,
    }
}

impl AiGroup {
    pub fn get_id(&self) -> u32 {
        self.id
    }

    pub fn add(&mut self, obj: ObjectId) {
        if !self.member_list.contains(&obj) {
            self.member_list.push(obj);
            self.dirty = true;
        }
    }

    pub fn remove(&mut self, obj: ObjectId) -> bool {
        self.remove_member_with_departure(obj, || {})
    }

    pub(crate) fn remove_owned_member(&mut self, owner: &mut Object) -> bool {
        self.remove_member_with_departure(owner.get_id(), || owner.leave_group())
    }

    fn remove_member_with_departure(&mut self, obj: ObjectId, departure: impl FnOnce()) -> bool {
        let Some(position) = self.member_list.iter().position(|&id| id == obj) else {
            return false;
        };
        self.member_list.remove(position);
        departure(); // CPP AIGroup::remove clears Object backlink before dirty.
        self.dirty = true;
        self.member_list.is_empty()
    }

    pub fn is_member(&self, obj: ObjectId) -> bool {
        self.member_list.contains(&obj)
    }

    pub fn get_count(&self) -> usize {
        self.member_list.len()
    }

    pub fn is_empty(&self) -> bool {
        self.member_list.is_empty()
    }

    pub fn get_all_ids(&self) -> &Vec<ObjectId> {
        &self.member_list
    }

    pub fn recompute_group_speed(&mut self) {
        self.dirty = true;
    }

    pub fn set_attitude(&mut self, attitude: AttitudeType) -> Result<(), AiError> {
        // Wave 263: empty dual-world → Ok(()).
        if dual_world_registry_unavailable() {
            return Ok(());
        }

        let module_attitude = to_module_attitude(attitude);
        for obj_id in &self.member_list {
            let Some(ai) = lookup_member_ai(*obj_id) else {
                continue;
            };
            let Ok(mut ai_guard) = ai.lock() else {
                continue;
            };
            let _ = ai_guard.set_attitude(module_attitude);
        }
        Ok(())
    }

    pub fn get_attitude(&self) -> Result<AttitudeType, AiError> {
        // Wave 263: empty dual-world → empty group residual.
        if dual_world_registry_unavailable() {
            return Err(AiError::EmptyGroup);
        }

        for obj_id in &self.member_list {
            let Some(ai) = lookup_member_ai(*obj_id) else {
                continue;
            };
            let Ok(ai_guard) = ai.lock() else {
                continue;
            };
            return Ok(from_module_attitude(ai_guard.get_attitude()));
        }
        Ok(AttitudeType::Normal)
    }

    fn all_ai_members(
        &self,
        mut predicate: impl FnMut(&dyn AIUpdateInterface, &Object) -> bool,
    ) -> bool {
        // Wave 263: empty dual-world → fail-closed.
        if dual_world_registry_unavailable() {
            return false;
        }

        for obj_id in &self.member_list {
            let matches = OBJECT_REGISTRY
                .with_object(*obj_id, |obj_guard| {
                    let ai = obj_guard.get_ai_update_interface()?;
                    let Ok(ai_guard) = ai.lock() else {
                        return None;
                    };
                    Some(predicate(&*ai_guard, obj_guard))
                })
                .flatten();
            if matches == Some(false) {
                return false;
            }
        }
        true
    }

    pub fn is_idle(&self) -> bool {
        // C++ AIGroup::isIdle — every AI member idle or effectively dead.
        self.all_ai_members(|ai_guard, obj_guard| {
            ai_guard.is_idle() || obj_guard.is_effectively_dead()
        })
    }

    pub fn is_busy(&self) -> bool {
        // C++ AIGroup::isBusy — every AI member busy and alive; empty → true.
        self.all_ai_members(|ai_guard, obj_guard| {
            ai_guard.is_busy() && !obj_guard.is_effectively_dead()
        })
    }

    pub fn get_speed(&mut self) -> Real {
        if self.dirty {
            self.recompute();
        }
        self.speed
    }

    /// The caller supplies the speed read from its already-borrowed installed
    /// AI, before borrowing this group. Both runtime handles must match the
    /// resolved member; this is not a detached-AI or ObjectID-only shortcut.
    pub(crate) fn get_speed_with_borrowed_member(
        &mut self,
        owner: &Arc<RwLock<Object>>,
        installed_ai: &Arc<Mutex<dyn AIUpdateInterface>>,
        speed: Real,
    ) -> Real {
        if self.dirty {
            self.recompute_with_borrowed_member(Some((owner, installed_ai, speed)));
        }
        self.speed
    }

    fn sum_positions(&self, require_ai: bool) -> (Coord3D, i32) {
        let mut count = 0;
        let mut center = Coord3D::new(0.0, 0.0, 0.0);
        for obj_id in &self.member_list {
            let Some(pos) = OBJECT_REGISTRY
                .with_object(*obj_id, |obj_guard| {
                    if obj_guard.is_disabled_by_type(DisabledType::Held) {
                        return None;
                    }
                    if require_ai && obj_guard.get_ai_update_interface().is_none() {
                        return None;
                    }
                    Some(*obj_guard.get_position())
                })
                .flatten()
            else {
                continue;
            };
            center.x += pos.x;
            center.y += pos.y;
            center.z += pos.z;
            count += 1;
        }
        (center, count)
    }

    pub fn get_center(&self) -> Option<Coord3D> {
        // Wave 263: empty dual-world → None.
        if dual_world_registry_unavailable() {
            return None;
        }

        // Prefer AI-capable objects first; fall back to all members.
        let (mut center, mut count) = self.sum_positions(true);
        if count == 0 {
            (center, count) = self.sum_positions(false);
        }

        if count > 0 {
            center.x /= count as f32;
            center.y /= count as f32;
            center.z /= count as f32;
            Some(center)
        } else {
            None
        }
    }

    fn sorted_movers(&self, target: &Coord3D) -> Vec<(ObjectId, f32)> {
        let mut movers = Vec::new();
        for obj_id in &self.member_list {
            let Some(key) = OBJECT_REGISTRY
                .with_object(*obj_id, |obj| {
                    if obj.is_disabled_by_type(DisabledType::Held)
                        || obj.is_kind_of(KindOf::Immobile)
                        || obj.get_ai_update_interface().is_none()
                    {
                        return None;
                    }
                    let p = obj.get_position();
                    let dx = p.x - target.x;
                    let dy = p.y - target.y;
                    Some(dx * dx + dy * dy)
                })
                .flatten()
            else {
                continue;
            };
            movers.push((*obj_id, key));
        }
        movers.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
        movers
    }

    pub fn group_move_to_position(
        &self,
        position: &Coord3D,
        add_waypoint: bool,
        cmd_source: CommandSourceType,
    ) {
        // Wave 263: empty dual-world → no factory object walks.
        if dual_world_registry_unavailable() {
            return;
        }

        // C++ AIGroup::groupMoveToPosition residual (shared with ai/group.rs AIGroup).
        let goal = *position;
        let Some(center0) = self.get_center() else {
            return;
        };
        let mut center = center0;

        // Bounds for click-to-gather.
        let mut min_x = f32::MAX;
        let mut min_y = f32::MAX;
        let mut max_x = f32::MIN;
        let mut max_y = f32::MIN;
        let mut count = 0i32;
        let mut formation_id = None;
        for obj_id in &self.member_list {
            let _ = OBJECT_REGISTRY.with_object(*obj_id, |obj| {
                if obj.is_disabled_by_type(DisabledType::Held)
                    || obj.get_ai_update_interface().is_none()
                {
                    return;
                }
                let p = obj.get_position();
                min_x = min_x.min(p.x);
                max_x = max_x.max(p.x);
                min_y = min_y.min(p.y);
                max_y = max_y.max(p.y);
                let fid = obj.get_formation_id();
                if count == 0 {
                    formation_id = Some(fid);
                } else if formation_id.map(|id| id != fid).unwrap_or(true) {
                    formation_id = None;
                }
                count += 1;
            });
        }
        let mut is_formation = formation_id.map(|id| !id.is_none()).unwrap_or(false) && count >= 2;
        if add_waypoint {
            is_formation = false;
        }

        let mut tighten_group = false;
        if !is_formation && matches!(cmd_source, CommandSourceType::FromPlayer) {
            let gather_factor = game_engine::common::ini::get_global_data()
                .map(|d| d.read().group_move_click_to_gather_factor)
                .unwrap_or(0.0);
            if gather_factor > 0.0 && count > 0 {
                let cx = (min_x + max_x) * 0.5;
                let cy = (min_y + max_y) * 0.5;
                let hx = (max_x - min_x) * 0.5 * gather_factor;
                let hy = (max_y - min_y) * 0.5 * gather_factor;
                if goal.x >= cx - hx && goal.x <= cx + hx && goal.y >= cy - hy && goal.y <= cy + hy
                {
                    tighten_group = true;
                }
            }
        }

        for obj_id in &self.member_list {
            let _ = OBJECT_REGISTRY.with_object(*obj_id, |obj| {
                if obj.is_kind_of(KindOf::ProducedAtHelipad) {
                    is_formation = false;
                } else if obj.is_kind_of(KindOf::Aircraft)
                    && let Some(ai) = obj.get_ai_update_interface()
                    && let Ok(ai_guard) = ai.lock()
                    && !ai_guard.is_doing_ground_movement()
                {
                    tighten_group = false;
                    is_formation = false;
                }
            });
        }

        if tighten_group {
            is_formation = false;
            if !add_waypoint && count > 0 {
                let cell = PATHFIND_CELL_SIZE_F;
                let dx = ((max_x - min_x) / cell) as i32;
                let dy = ((max_x - min_x) / cell) as i32;
                if dx * dy < 2000 {
                    // Tighten: same path as free move about click as center goal.
                    self.group_tighten_to_position(&goal, add_waypoint, cmd_source);
                    return;
                }
            }
        }

        let movers = self.sorted_movers(&goal);

        let mut first = true;
        let mut goal_pos = goal;
        for (member_id, _) in movers {
            let _ = OBJECT_REGISTRY.with_object_mut(member_id, |obj| {
                obj.set_formation_id(FormationID::NONE);
            });

            if first {
                if is_formation {
                    if let Some(v) =
                        OBJECT_REGISTRY.with_object(member_id, |obj| obj.get_formation_offset())
                    {
                        goal_pos.x -= v.x;
                        goal_pos.y -= v.y;
                    }
                } else if let Some(p) =
                    OBJECT_REGISTRY.with_object(member_id, |obj| *obj.get_position())
                {
                    center = p;
                }
                first = false;
            }

            let dest =
                self.compute_individual_destination(member_id, &goal_pos, &center, is_formation);

            let Some(ai) = lookup_member_ai(member_id) else {
                continue;
            };
            if add_waypoint {
                ai.ai_follow_path_append(&dest, cmd_source);
            } else {
                ai.ai_move_to_position(&dest, false, cmd_source);
            }
        }
    }

    /// C++ AIGroup::groupTightenToPosition residual.
    pub fn group_tighten_to_position(
        &self,
        position: &Coord3D,
        add_waypoint: bool,
        cmd_source: CommandSourceType,
    ) {
        // Wave 263: empty dual-world → no factory object walks.
        if dual_world_registry_unavailable() {
            return;
        }

        let movers = self.sorted_movers(position);
        let mut heli_idx = 0i32;
        for (member_id, _) in movers {
            let _ = OBJECT_REGISTRY.with_object(member_id, |obj| {
                let Some(ai) = obj.get_ai_update_interface() else {
                    return;
                };
                if add_waypoint {
                    ai.ai_follow_path_append(position, cmd_source);
                    return;
                }
                if obj.is_kind_of(KindOf::ProducedAtHelipad) {
                    let mut heli_offs = *position;
                    crate::ai::ai_group::get_helicopter_offset(&mut heli_offs, heli_idx);
                    heli_idx += 1;
                    ai.ai_tighten_to_position(&heli_offs, CommandSourceType::FromAi);
                } else {
                    ai.ai_tighten_to_position(position, cmd_source);
                }
            });
        }
    }

    /// C++ AIGroup::computeIndividualDestination residual.
    fn compute_individual_destination(
        &self,
        object_id: ObjectId,
        group_dest: &Coord3D,
        center: &Coord3D,
        is_formation: bool,
    ) -> Coord3D {
        // Wave 263: empty dual-world → passthrough destination.
        if dual_world_registry_unavailable() {
            let _ = (object_id, center, is_formation);
            return *group_dest;
        }

        OBJECT_REGISTRY
            .with_object(object_id, |obj| {
                let pos = obj.get_position();
                let mut v = if is_formation {
                    obj.get_formation_offset()
                } else {
                    Coord2D::new(pos.x - center.x, pos.y - center.y)
                };
                let mut length = (v.x * v.x + v.y * v.y).sqrt();
                let max_length = 6.0 * obj.get_geometry_info().get_bounding_circle_radius();
                if length > max_length {
                    length = max_length;
                }
                if length > 0.001 {
                    // normalize then scale — match C++ v.normalize(); v *= length
                    let nlen = (v.x * v.x + v.y * v.y).sqrt();
                    if nlen > 0.001 {
                        v.x = (v.x / nlen) * length;
                        v.y = (v.y / nlen) * length;
                    }
                }
                Coord3D::new(group_dest.x + v.x, group_dest.y + v.y, group_dest.z)
            })
            .unwrap_or(*group_dest)
    }

    pub fn group_attack_move_to_position(&self, position: &Coord3D, cmd_source: CommandSourceType) {
        let mut params = AiCommandParams::new(AiCommandType::AttackMoveToPosition, cmd_source);
        params.pos = *position;
        self.dispatch_command_to_members(&params);
    }

    pub fn get_special_power_source_object(
        &self,
        _special_power_id: u32,
    ) -> Option<Arc<RwLock<Object>>> {
        // Wave 263: empty dual-world → None.
        if dual_world_registry_unavailable() {
            return None;
        }

        self.member_list
            .iter()
            .find_map(|obj_id| OBJECT_REGISTRY.get_object(*obj_id))
    }

    /// Find a member having any command button of this GUI command type.
    /// C++ AIGroup.cpp:3189-3216 compares `commandButton->getCommandType()
    /// == type` across the member command set; button identity is not part
    /// of source-member selection.
    pub fn get_command_button_source_object(
        &self,
        command_type: crate::commands::command::CommandType,
    ) -> Option<Arc<RwLock<Object>>> {
        // Wave 263: empty dual-world → None.
        if dual_world_registry_unavailable() {
            return None;
        }

        for &member_id in &self.member_list {
            let has_command_button = OBJECT_REGISTRY
                .with_object(member_id, |obj_ref| {
                    let Some(control_bar) = crate::control_bar::control_bar_bridge_for(obj_ref)
                    else {
                        return false;
                    };
                    let command_set_name = obj_ref.get_command_set_string();
                    let Some(command_set) = control_bar.find_command_set_by_name(command_set_name)
                    else {
                        return false;
                    };
                    command_set
                        .buttons
                        .iter()
                        .flatten()
                        .any(|button| button.get_command_type() == command_type)
                })
                .unwrap_or(false);
            if has_command_button {
                return OBJECT_REGISTRY.get_object(member_id);
            }
        }

        None
    }

    fn recompute(&mut self) {
        self.recompute_with_borrowed_member(None);
    }

    fn recompute_with_borrowed_member(
        &mut self,
        borrowed: Option<(
            &Arc<RwLock<Object>>,
            &Arc<Mutex<dyn AIUpdateInterface>>,
            Real,
        )>,
    ) {
        // Wave 263: empty dual-world → no factory object walks.
        if dual_world_registry_unavailable() {
            return;
        }

        if !self.dirty {
            return;
        }

        let mut min_speed = Real::INFINITY;
        // Snapshot the length, then copy each ID in the original order. The
        // observation helper does not mutate membership or allocate in production.
        for member_index in 0..self.member_list.len() {
            let obj_id = self.member_list[member_index];
            self.observe_speed_member(obj_id);
            // Same registry resolution and Object read lifetime as with_object.
            let Some(member) = OBJECT_REGISTRY.get_object(obj_id) else {
                continue;
            };
            let Ok(object) = member.read() else {
                continue;
            };
            let Some(member_ai) = object.get_ai_update_interface() else {
                continue;
            };
            let speed = if let Some((_, _, speed)) = borrowed
                .filter(|(owner, ai, _)| Arc::ptr_eq(&member, owner) && Arc::ptr_eq(&member_ai, ai))
            {
                self.observe_borrowed_speed_hit();
                speed.max(0.0)
            } else {
                let Ok(ai_guard) = member_ai.lock() else {
                    continue;
                };
                ai_guard.get_speed().max(0.0)
            };
            drop(object);
            min_speed = min_speed.min(speed);
        }
        if !min_speed.is_finite() {
            min_speed = 0.0;
        }
        self.speed = min_speed;
        self.dirty = false;
    }

    fn dispatch_command_to_members(&self, params: &AiCommandParams) {
        // Wave 263: empty dual-world → no factory object walks.
        if dual_world_registry_unavailable() {
            return;
        }

        for obj_id in &self.member_list {
            let Some(ai) = lookup_member_ai(*obj_id) else {
                continue;
            };
            let Ok(mut ai_guard) = ai.lock() else {
                continue;
            };
            let _ = ai_guard.execute_command(params);
        }
    }
}

impl AiCommandInterface for AiGroup {
    fn ai_do_command(&mut self, params: &AiCommandParams) -> Result<(), AiError> {
        // Wave 263: empty dual-world → Ok(()).
        if dual_world_registry_unavailable() {
            return Ok(());
        }

        for obj_id in &self.member_list {
            let dispatch_started = Instant::now();
            if let Some(ai) = lookup_member_ai(*obj_id)
                && let Ok(mut ai_guard) = ai.lock()
            {
                let _ = ai_guard.execute_command(params);
            }
            let elapsed = dispatch_started.elapsed();
            if elapsed >= Duration::from_millis(200) {
                log::warn!(
                    "Slow AI group command dispatch: cmd={:?} object_id={} elapsed={:?}",
                    params.cmd,
                    obj_id,
                    elapsed
                );
            }
        }
        Ok(())
    }
}
