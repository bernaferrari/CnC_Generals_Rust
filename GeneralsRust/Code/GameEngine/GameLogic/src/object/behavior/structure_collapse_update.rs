//! StructureCollapseUpdate - Building collapse death animation
//! Author: EA Pacific (C++ version) | Rust conversion: 2025

use crate::common::{
    AsciiString, Coord3D, GameLogicRandomValue, ModelConditionFlags, ObjectID, PLAYERMASK_ALL,
    Real, UnsignedInt,
};
use crate::helpers::{TheFXListStore, TheGameLogic, TheObjectCreationListStore};
use crate::modules::{
    BehaviorModuleInterface, DieModuleInterface, UpdateModuleInterface, UpdateSleepTime,
};
use crate::object::DrawableArcExt;
use crate::object::Object as GameObject;
use crate::object::die::DieMuxDataExt;
use crate::physics::GRAVITY;
use game_engine::common::global_data;
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::thing::module::{Module, NameKeyType};
use glam::Vec4;
use std::sync::{Arc, RwLock};

/// Wave 362: host-only path has no dual-world factory objects.
#[inline]
fn dual_world_registry_unavailable() -> bool {
    crate::object::registry::OBJECT_REGISTRY.is_empty()
}

const MAX_IDX: usize = 32;

pub use generals_sim::object::structure_collapse_update::{
    SC_PHASE_COUNT, StructureCollapsePhaseType, StructureCollapseUpdateModuleData,
};

impl crate::common::types::ModuleData for StructureCollapseUpdateModuleData {}

#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StructureCollapseStateType {
    Standing,
    WaitingForCollapseStart,
    Collapsing,
    Done,
}

pub struct StructureCollapseUpdate {
    object_id: ObjectID,
    module_data: game_engine::common::thing::module::ModuleDataHandle,
    next_call_frame_and_phase: UnsignedInt,
    collapse_frame: UnsignedInt,
    burst_frame: UnsignedInt,
    collapse_state: StructureCollapseStateType,
    collapse_velocity: Real,
    current_height: Real,
}

impl StructureCollapseUpdate {
    pub fn new_with_data(
        object: Arc<RwLock<GameObject>>,
        module_data: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        if !module_data.is::<StructureCollapseUpdateModuleData>() {
            return Err("Invalid module data".into());
        }
        let forever = UpdateSleepTime::Forever.to_u32();
        if let Ok(obj) = object.read() {
            obj.reschedule_installed_update(&module_data, forever);
        }

        Ok(Self {
            object_id: object
                .read()
                .ok()
                .map(|g| g.get_id())
                .unwrap_or(crate::common::INVALID_ID),
            module_data,
            next_call_frame_and_phase: forever,
            collapse_frame: 0,
            burst_frame: 0,
            collapse_state: StructureCollapseStateType::Standing,
            collapse_velocity: 0.0,
            current_height: 0.0,
        })
    }


    fn build_non_dup_indices(range: usize, count: usize) -> Vec<usize> {
        let mut indices = Vec::with_capacity(count);
        while indices.len() < count {
            let idx = GameLogicRandomValue(0, range as i32 - 1) as usize;
            if !indices.contains(&idx) {
                indices.push(idx);
            }
        }
        indices
    }

    fn do_phase_stuff(&self, phase: StructureCollapsePhaseType, target: &Coord3D) {
        // Wave 362: empty dual-world → no-op.
        if dual_world_registry_unavailable() {
            return;
        }

        let (fxs, fx_count, ocls, ocl_count) = {
            let guard = self.module_data.read();
            let data = guard
                .as_any()
                .downcast_ref::<StructureCollapseUpdateModuleData>()
                .expect("StructureCollapseUpdate module data");
            let phase_idx = phase.idx();
            (
                data.fxs[phase_idx].clone(),
                data.fx_count[phase_idx] as usize,
                data.ocls[phase_idx].clone(),
                data.ocl_count[phase_idx] as usize,
            )
        };
        let list_size = fxs.len();
        if list_size > 0 {
            debug_assert!(
                fx_count <= list_size && fx_count <= MAX_IDX,
                "StructureCollapseUpdate FX count exceeds list size or MAX_IDX"
            );
            for idx in Self::build_non_dup_indices(list_size, fx_count) {
                if let Some(Some(fx_name)) = fxs.get(idx) {
                    if let Some(fx) = TheFXListStore::find_fx_list(fx_name) {
                        let _ = fx.do_fx_at_position(target);
                    }
                }
            }
        }

        let list_size = ocls.len();
        if list_size > 0 {
            debug_assert!(
                ocl_count <= list_size && ocl_count <= MAX_IDX,
                "StructureCollapseUpdate OCL count exceeds list size or MAX_IDX"
            );
            let ctx = crate::object_creation_list::live_creation_context();
            let Some(owner_arc) = (if self.object_id == crate::common::INVALID_ID {
                None
            } else {
                crate::helpers::TheGameLogic::find_object_by_id(self.object_id)
                    .or_else(|| crate::object::registry::OBJECT_REGISTRY.get_object(self.object_id))
            }) else {
                return;
            };
            let orientation = {
                let Ok(owner_guard) = owner_arc.read() else {
                    return;
                };
                owner_guard.get_orientation()
            };
            let Ok(owner_guard) = owner_arc.read() else {
                return;
            };
            let primary = *target;
            let secondary = *target;
            for idx in Self::build_non_dup_indices(list_size, ocl_count) {
                if let Some(Some(ocl_name)) = ocls.get(idx) {
                    if let Some(ocl) = TheObjectCreationListStore::find_object_creation_list(ocl_name)
                    {
                        let _ = ocl.create_with_angle(
                            &ctx,
                            Some(&*owner_guard),
                            &primary,
                            &secondary,
                            orientation,
                            0,
                        );
                    }
                }
            }
        }
    }

    fn do_collapse_done_stuff(&self) {
        // Wave 362: empty dual-world → no-op.
        if dual_world_registry_unavailable() {
            return;
        }

        let Some(object_arc) = (if self.object_id == crate::common::INVALID_ID {
            None
        } else {
            crate::helpers::TheGameLogic::find_object_by_id(self.object_id)
                .or_else(|| crate::object::registry::OBJECT_REGISTRY.get_object(self.object_id))
        }) else {
            return;
        };
        let Ok(obj) = object_arc.read() else {
            return;
        };
        if let Some(module) = obj.find_update_module("BoneFXUpdate") {
            module.with_module(|module| {
                if let Some(bone_fx) = module.get_bone_fx_control_interface() {
                    bone_fx.stop_all_bone_fx();
                }
            });
        } else if let Some(mut behavior) = obj.find_update_behavior("BoneFXUpdate") {
            if let Ok(mut behavior) = behavior.access() {
                if let Some(bone_fx) = behavior.get_bone_fx_control_interface() {
                    bone_fx.stop_all_bone_fx();
                }
            }
        }
    }

    /// Begin the structure collapse animation
    /// C++ Reference: StructureCollapseUpdate.cpp - beginStructureCollapse()
    pub fn begin_collapse(&mut self, _damage_info: &crate::damage::DamageInfo) {
        // Wave 362: empty dual-world → no-op.
        if dual_world_registry_unavailable() {
            return;
        }

        let current_frame = TheGameLogic::get_frame();

        // Calculate random delay within range
        // C++ uses GameLogicRandomValue for this
        let random_delay = {
            let guard = self.module_data.read();
            let data = guard.as_any().downcast_ref::<StructureCollapseUpdateModuleData>().expect("StructureCollapseUpdate module data");
            GameLogicRandomValue(data.min_collapse_delay as i32, data.max_collapse_delay as i32) as UnsignedInt
        };
        self.collapse_frame = current_frame.wrapping_add(random_delay);

        if let Some(object_arc) = (if self.object_id == crate::common::INVALID_ID {
            None
        } else {
            crate::helpers::TheGameLogic::find_object_by_id(self.object_id)
                .or_else(|| crate::object::registry::OBJECT_REGISTRY.get_object(self.object_id))
        }) {
            if let Ok(obj) = object_arc.read() {
                self.next_call_frame_and_phase = current_frame.saturating_add(1);
                obj.reschedule_installed_update(&self.module_data, self.next_call_frame_and_phase);
                let pos = *obj.get_position();
                self.do_phase_stuff(StructureCollapsePhaseType::Initial, &pos);
            }
        }

        self.collapse_state = StructureCollapseStateType::WaitingForCollapseStart;
        self.current_height = 0.0;
    }
}

impl UpdateModuleInterface for StructureCollapseUpdate {
    fn update_simple(&mut self) -> UpdateSleepTime {
        // Wave 362: empty dual-world → Forever.
        if dual_world_registry_unavailable() {
            return UpdateSleepTime::Forever;
        }

        let (max_shudder, min_burst_delay, max_burst_delay, collapse_damping, big_burst_frequency) = {
            let guard = self.module_data.read();
            let data = guard.as_any().downcast_ref::<StructureCollapseUpdateModuleData>().expect("StructureCollapseUpdate module data");
            (data.max_shudder, data.min_burst_delay, data.max_burst_delay, data.collapse_damping, data.big_burst_frequency)
        };
        let now = TheGameLogic::get_frame();
        let Some(object_arc) = (if self.object_id == crate::common::INVALID_ID {
            None
        } else {
            crate::helpers::TheGameLogic::find_object_by_id(self.object_id)
                .or_else(|| crate::object::registry::OBJECT_REGISTRY.get_object(self.object_id))
        }) else {
            return UpdateSleepTime::Forever;
        };

        loop {
            match self.collapse_state {
                StructureCollapseStateType::Standing => return UpdateSleepTime::Forever,
                StructureCollapseStateType::WaitingForCollapseStart => {
                    if let Ok(obj) = object_arc.read() {
                        if let Some(drawable) = obj.get_drawable() {
                            let shudder = Coord3D::new(
                                crate::system::engine_stores::active_services().client_random_value_real(
                                    -max_shudder,
                                    max_shudder,
                                ),
                                crate::system::engine_stores::active_services().client_random_value_real(
                                    -max_shudder,
                                    max_shudder,
                                ),
                                0.0,
                            );
                            let mut inst = drawable.get_instance_matrix();
                            inst.w_axis = Vec4::new(shudder.x, shudder.y, shudder.z, inst.w_axis.w);
                            drawable.set_instance_matrix(Some(&inst));
                        }

                        if now >= self.collapse_frame {
                            self.collapse_state = StructureCollapseStateType::Collapsing;
                            let pos = *obj.get_position();
                            self.do_phase_stuff(StructureCollapsePhaseType::Burst, &pos);
                            let burst_delay = GameLogicRandomValue(
                                min_burst_delay as i32,
                                max_burst_delay as i32,
                            ) as UnsignedInt;
                            self.burst_frame = now.wrapping_add(burst_delay);
                            continue;
                        }
                    }
                    return UpdateSleepTime::None;
                }
                StructureCollapseStateType::Collapsing => {
                    if let Ok(mut obj) = object_arc.write() {
                        self.current_height -= self.collapse_velocity;
                        let gravity = global_data::read_safe()
                            .map(|data| data.gravity)
                            .unwrap_or(GRAVITY);
                        self.collapse_velocity -=
                            gravity * (1.0 - collapse_damping);

                        if let Some(drawable) = obj.get_drawable() {
                            let shudder = Coord3D::new(
                                crate::system::engine_stores::active_services().client_random_value_real(
                                    -max_shudder,
                                    max_shudder,
                                ),
                                crate::system::engine_stores::active_services().client_random_value_real(
                                    -max_shudder,
                                    max_shudder,
                                ),
                                self.current_height,
                            );
                            let mut inst = drawable.get_instance_matrix();
                            inst.w_axis = Vec4::new(shudder.x, shudder.y, shudder.z, inst.w_axis.w);
                            drawable.set_instance_matrix(Some(&inst));
                        }

                        if now >= self.burst_frame {
                            let pos = *obj.get_position();
                            if GameLogicRandomValue(1, big_burst_frequency) == 1 {
                                self.do_phase_stuff(StructureCollapsePhaseType::Burst, &pos);
                            } else {
                                self.do_phase_stuff(StructureCollapsePhaseType::Delay, &pos);
                            }
                            let burst_delay = GameLogicRandomValue(
                                min_burst_delay as i32,
                                max_burst_delay as i32,
                            ) as UnsignedInt;
                            self.burst_frame = self.burst_frame.wrapping_add(burst_delay);
                        }

                        let template_geo = obj.get_template().get_template_geometry_info();
                        if self.current_height + template_geo.get_max_height_above_position() <= 0.0
                        {
                            self.collapse_state = StructureCollapseStateType::Done;
                            let pos = *obj.get_position();
                            self.do_phase_stuff(StructureCollapsePhaseType::Final, &pos);
                            self.do_collapse_done_stuff();

                            if let Some(drawable) = obj.get_drawable() {
                                drawable.clear_model_condition_state(ModelConditionFlags::RUBBLE);
                                drawable
                                    .set_model_condition_state(ModelConditionFlags::POST_COLLAPSE);
                            }

                            let orientation = obj.get_orientation();
                            let _ = obj.set_orientation(orientation);

                            if let Some(body) = obj.get_body_module() {
                                if let Ok(mut body_guard) = body.lock() {
                                    let _ = body_guard.update_body_particle_systems();
                                }
                            }

                            if let Some(drawable) = obj.get_drawable() {
                                let mut inst = drawable.get_instance_matrix();
                                inst.w_axis = Vec4::new(0.0, 0.0, 0.0, inst.w_axis.w);
                                drawable.set_instance_matrix(Some(&inst));
                            }
                            return UpdateSleepTime::Forever;
                        }
                    }
                    return UpdateSleepTime::None;
                }
                StructureCollapseStateType::Done => return UpdateSleepTime::Forever,
            }
        }
    }
}

impl DieModuleInterface for StructureCollapseUpdate {
    fn on_die(
        &mut self,
        damage_info: &crate::damage::DamageInfo,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        // Wave 362: empty dual-world → Ok(()).
        if dual_world_registry_unavailable() {
            return Ok(());
        }

        let Some(object_arc) = (if self.object_id == crate::common::INVALID_ID {
            None
        } else {
            crate::helpers::TheGameLogic::find_object_by_id(self.object_id)
                .or_else(|| crate::object::registry::OBJECT_REGISTRY.get_object(self.object_id))
        }) else {
            return Ok(());
        };
        let Ok(obj_read) = object_arc.read() else {
            return Ok(());
        };

        if !self.module_data.read().as_any()
            .downcast_ref::<StructureCollapseUpdateModuleData>()
            .expect("StructureCollapseUpdate module data")
            .die_mux_data.is_die_applicable(&*obj_read, damage_info)
        {
            return Ok(());
        }

        if let Some(ai) = obj_read.get_ai_update_interface() {
            if let Ok(mut ai_guard) = ai.lock() {
                ai_guard.mark_as_dead();
            }
        }

        TheGameLogic::deselect_object(&*obj_read, PLAYERMASK_ALL, true)?;

        drop(obj_read);
        self.begin_collapse(damage_info);

        Ok(())
    }
}

impl BehaviorModuleInterface for StructureCollapseUpdate {
    fn get_module_name(&self) -> &'static str {
        "StructureCollapseUpdate"
    }
    fn get_update(&mut self) -> Option<&mut dyn UpdateModuleInterface> {
        Some(self)
    }

    fn get_die(&mut self) -> Option<&mut dyn DieModuleInterface> {
        Some(self)
    }
}


/// Glue that exposes StructureCollapseUpdate through the common Module trait.
pub struct StructureCollapseUpdateModule {
    behavior: StructureCollapseUpdate,
    module_name_key: NameKeyType,
    module_data: game_engine::common::thing::module::ModuleDataHandle,
}

impl StructureCollapseUpdateModule {
    pub fn initial_wake_frame(&self) -> UnsignedInt {
        self.behavior.next_call_frame_and_phase
    }

    pub fn new(
        behavior: StructureCollapseUpdate,
        module_name: &AsciiString,
        module_data: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Self {
        let module_name_key = NameKeyGenerator::name_to_key(module_name.as_str());
        Self {
            behavior,
            module_name_key,
            module_data,
        }
    }

    pub fn behavior_mut(&mut self) -> &mut StructureCollapseUpdate {
        &mut self.behavior
    }
}


impl Module for StructureCollapseUpdateModule {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }

    fn get_module_name_key(&self) -> NameKeyType {
        self.module_name_key
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_data.read().get_module_tag_name_key()
    }

    fn get_module_data(&self) -> game_engine::common::thing::module::ModuleDataRead<'_> {
        game_engine::common::thing::module::ModuleDataRead::shared(&self.module_data)
    }

    /// C++ `UpdateModule : Module` interface query
    /// (`Module::DynamicInterfaceCast(ModuleInterfaceType::UPDATE)`): forwards
    /// to the wrapped behavior's per-frame hooks. Replaces the former
    /// `as_any().downcast_mut::<Self>()` branch in `ModuleUpdateProxy`.
    fn get_update_module_interface(
        &mut self,
    ) -> Option<&mut dyn game_engine::common::thing::update_module::UpdateModuleInterface> {
        Some(self.behavior_mut())
    }

    /// C++ `UpdateModule` initial wake frame, reached through the typed
    /// `Module::get_initial_wake_frame()` accessor instead of the former
    /// `as_any().downcast_ref::<Self>()` chain in `initial_update_wake_frame`.
    fn get_initial_wake_frame(&mut self) -> Option<u32> {
        Some(self.initial_wake_frame())
    }
}

pub struct StructureCollapseUpdateFactory;
impl StructureCollapseUpdateFactory {
    pub fn create_behavior(
        thing: Arc<RwLock<GameObject>>,
        module_data: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Result<Box<dyn BehaviorModuleInterface>, Box<dyn std::error::Error + Send + Sync>> {
        Ok(Box::new(StructureCollapseUpdate::new_with_data(thing, module_data)?))
    }
}
