//! StructureToppleUpdate - Building topple and crushing behavior
//! Author: EA Pacific (C++ version) | Rust conversion: 2025

use generals_sim::structure_topple::{
    STRUCTURE_TOPPLE_THETA_CEILING, crushing_distances, damage_line_offsets, facing_width,
    max_crush_distance,
};
use crate::common::{
    AsciiString, Coord2D, Coord3D, GameLogicRandomValue, GameLogicRandomValueReal, Matrix3D,
    ModelConditionFlags, ObjectID, PLAYERMASK_ALL, Real, UnsignedInt,
};
use crate::damage::{DamageInfo, DamageType, get_damage_type_flag};
use crate::helpers::{
    TheFXListStore, TheGameLogic, TheObjectCreationListStore, TheTerrainLogic, TheWeaponStore,
};
use crate::modules::{
    BehaviorModuleInterface, DieModuleInterface, UpdateModuleInterface, UpdateSleepTime,
};
use crate::object::DrawableArcExt;
use crate::object::Object as GameObject;
use crate::object::die::DieMuxDataExt;
use crate::object_creation_list::nuggets::INVALID_ANGLE;
use crate::scripting::engine::get_script_engine;
use crate::weapon::with_weapon_store;
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::thing::module::{Module, NameKeyType};
use std::sync::{Arc, RwLock};

/// Wave 315: host-only path has no dual-world factory objects.
#[inline]
fn dual_world_registry_unavailable() -> bool {
    crate::object::registry::OBJECT_REGISTRY.is_empty()
}

const MAX_IDX: usize = 32;
const TOPPLE_ACCELERATION_FACTOR: Real = 0.02;

pub use generals_sim::object::structure_topple_update::{
    AngleFXInfo, FXBoneInfo, StructureTopplePhaseType, StructureToppleUpdateModuleData,
};

impl crate::common::types::ModuleData for StructureToppleUpdateModuleData {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StructureToppleStateType {
    Standing,
    WaitingForToppleStart,
    Toppling,
    WaitingForDone,
    Done,
}

pub struct StructureToppleUpdate {
    object_id: ObjectID,
    module_data: game_engine::common::thing::module::ModuleDataView<StructureToppleUpdateModuleData>,
    next_call_frame_and_phase: UnsignedInt,
    topple_frame: UnsignedInt,
    topple_direction: Coord2D,
    topple_state: StructureToppleStateType,
    topple_velocity: Real,
    accumulated_angle: Real,
    structural_integrity: Real,
    last_crushed_location: Real,
    next_burst_frame: i32,
    delay_burst_location: Coord3D,
    building_height: Real,
}

impl StructureToppleUpdate {
    pub fn new_with_data(
        object: Arc<RwLock<GameObject>>,
        handle: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        if !handle.is::<StructureToppleUpdateModuleData>() {
            return Err("Invalid module data".into());
        }
        let module_data = game_engine::common::thing::module::ModuleDataView::new(handle, |data| data.as_any().downcast_ref::<StructureToppleUpdateModuleData>().expect("StructureToppleUpdate module data"));
        let forever = UpdateSleepTime::Forever.to_u32();
        if let Ok(building) = object.read() {
            building.reschedule_installed_update(module_data.handle(), forever);
        }

        let building_height = object
            .read()
            .map(|obj| obj.get_geometry_info().get_max_height_above_position())
            .unwrap_or(0.0);

        Ok(Self {
            object_id: object
                .read()
                .ok()
                .map(|g| g.get_id())
                .unwrap_or(crate::common::INVALID_ID),
            module_data,
            next_call_frame_and_phase: forever,
            topple_frame: 0,
            topple_direction: Coord2D::ZERO,
            topple_state: StructureToppleStateType::Standing,
            topple_velocity: 0.0,
            accumulated_angle: 0.001,
            structural_integrity: 0.0,
            last_crushed_location: 0.0,
            next_burst_frame: -1,
            delay_burst_location: Coord3D::ZERO,
            building_height,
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

    fn do_phase_stuff(&self, phase: StructureTopplePhaseType, target: &Coord3D) {
        // Wave 315: empty dual-world → no-op.
        if dual_world_registry_unavailable() {
            return;
        }

        let (ocls, count) = {
            let data = self.module_data.read();
            let phase_idx = phase.idx();
            (data.ocls[phase_idx].clone(), data.ocl_count[phase_idx] as usize)
        };
        let list_size = ocls.len();
        if list_size == 0 {
            return;
        }
        debug_assert!(
            count <= list_size && count <= MAX_IDX,
            "StructureToppleUpdate OCL count exceeds list size or MAX_IDX"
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
        let Ok(owner_guard) = owner_arc.read() else {
            return;
        };
        let primary = *target;
        let secondary = *target;
        for idx in Self::build_non_dup_indices(list_size, count) {
            if let Some(Some(ocl_name)) = ocls.get(idx) {
                if let Some(ocl) = TheObjectCreationListStore::find_object_creation_list(ocl_name) {
                    let _ = ocl.create_with_angle(
                        &ctx,
                        Some(&*owner_guard),
                        &primary,
                        &secondary,
                        INVALID_ANGLE,
                        0,
                    );
                }
            }
        }
    }

    fn should_play_damage_fx(
        last_damage_type: Option<DamageType>,
        mask: crate::damage::DamageTypeFlags,
    ) -> bool {
        last_damage_type
            .map(|dmg| get_damage_type_flag(mask, dmg))
            .unwrap_or(true)
    }

    fn begin_structure_topple(&mut self, damage_info: &DamageInfo) {
        // Wave 315: empty dual-world → no-op.
        if dual_world_registry_unavailable() {
            return;
        }

        let now = TheGameLogic::get_frame();
        let delay = {
            let data = self.module_data.read();
            GameLogicRandomValue(data.min_topple_delay as i32, data.max_topple_delay as i32) as UnsignedInt
        };
        self.topple_frame = now.wrapping_add(delay);

        let Some(object_arc) = (if self.object_id == crate::common::INVALID_ID {
            None
        } else {
            crate::helpers::TheGameLogic::find_object_by_id(self.object_id)
                .or_else(|| crate::object::registry::OBJECT_REGISTRY.get_object(self.object_id))
        }) else {
            return;
        };
        let Ok(building) = object_arc.read() else {
            return;
        };

        let attacker = TheGameLogic::find_object_by_id(damage_info.input.source_id);
        let topple_angle = if let Some(attacker_arc) = attacker {
            if let Ok(attacker_guard) = attacker_arc.read() {
                let attacker_pos = attacker_guard.get_position();
                let building_pos = building.get_position();
                let dir = Coord2D::new(
                    building_pos.x - attacker_pos.x,
                    building_pos.y - attacker_pos.y,
                );
                let base_angle = dir.y.atan2(dir.x);
                base_angle
                    + GameLogicRandomValueReal(
                        -std::f32::consts::PI / 8.0,
                        std::f32::consts::PI / 8.0,
                    )
            } else {
                GameLogicRandomValueReal(0.0, 2.0 * std::f32::consts::PI)
            }
        } else {
            GameLogicRandomValueReal(0.0, 2.0 * std::f32::consts::PI)
        };

        self.topple_direction = Coord2D::new(topple_angle.cos(), topple_angle.sin());
        if let Ok(engine_guard) = get_script_engine().read() {
            if let Some(engine) = engine_guard.as_ref() {
                let mut direction =
                    Coord3D::new(self.topple_direction.x, self.topple_direction.y, 0.0);
                engine.adjust_topple_direction(&building, &mut direction);
                self.topple_direction = Coord2D::new(direction.x, direction.y);
            }
        }

        let geo = building.get_geometry_info();
        let average_radius = (geo.get_major_radius() + geo.get_minor_radius()) * 0.5;
        let explosion_radius = average_radius * 0.90;

        self.delay_burst_location.x =
            building.get_position().x + explosion_radius * topple_angle.cos();
        self.delay_burst_location.y =
            building.get_position().y + explosion_radius * topple_angle.sin();
        self.delay_burst_location.z = TheTerrainLogic::get()
            .map(|terrain| {
                terrain.get_ground_height(
                    self.delay_burst_location.x,
                    self.delay_burst_location.y,
                    None,
                )
            })
            .unwrap_or(0.0);

        self.do_topple_start_fx(&building);
        let burst_delay = {
            let data = self.module_data.read();
            crate::system::engine_stores::active_services().client_random_value(data.min_topple_burst_delay as i32, data.max_topple_burst_delay as i32)
        };
        self.next_burst_frame = (now as i32).wrapping_add(burst_delay);
        self.topple_state = StructureToppleStateType::WaitingForToppleStart;
        self.next_call_frame_and_phase = now.saturating_add(1);
        building.reschedule_installed_update(self.module_data.handle(), self.next_call_frame_and_phase);
    }

    fn do_topple_start_fx(&self, building: &GameObject) {
        let last_damage_type = building.get_body_module().and_then(|body| {
            body.lock()
                .ok()
                .and_then(|b| b.get_last_damage_info().map(|info| info.damage_type))
        });

        let (damage_fx_types, start_fx_name) = {
            let data = self.module_data.read();
            (data.damage_fx_types, data.topple_start_fx_list.clone())
        };
        if Self::should_play_damage_fx(last_damage_type, damage_fx_types) {
            if let Some(fx) = start_fx_name
                .as_deref()
                .and_then(TheFXListStore::find_fx_list)
            {
                let _ = fx.do_fx_at_position(building.get_position());
            }
        }
        self.do_phase_stuff(StructureTopplePhaseType::Initial, building.get_position());
    }

    fn do_topple_delay_burst_fx(&mut self) {
        // Wave 315: empty dual-world → no-op.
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
        let Ok(building) = object_arc.read() else {
            return;
        };
        let last_damage_type = building.get_body_module().and_then(|body| {
            body.lock()
                .ok()
                .and_then(|b| b.get_last_damage_info().map(|info| info.damage_type))
        });

        let (damage_fx_types, delay_fx_name, fx_bones) = {
            let data = self.module_data.read();
            (
                data.damage_fx_types,
                data.topple_delay_fx_list.clone(),
                data.fx_bones.clone(),
            )
        };
        if Self::should_play_damage_fx(last_damage_type, damage_fx_types) {
            if let Some(fx) = delay_fx_name
                .as_deref()
                .and_then(TheFXListStore::find_fx_list)
            {
                let _ = fx.do_fx_at_position(&self.delay_burst_location);
            }
        }

        if Self::should_play_damage_fx(last_damage_type, damage_fx_types) {
            if let Some(drawable) = building.get_drawable() {
                if let Some(ps_manager) = crate::helpers::TheParticleSystemManager::get() {
                    for bone in &fx_bones {
                        let Some(system_id) = ps_manager.create_particle_system(
                            bone.particle_system_template.as_ref().map(|s| s.as_str()),
                        ) else {
                            continue;
                        };

                        let mut bone_positions = [Coord3D::ZERO; 1];
                        let mut bone_transforms = [Matrix3D::IDENTITY; 1];
                        let mut found = false;

                        for module_handle in drawable.get_draw_modules() {
                            if let Some(count) =
                                module_handle.with_object_draw_interface(|draw_module| {
                                    draw_module.get_pristine_bone_positions(
                                        &ModelConditionFlags::PRISTINE,
                                        bone.bone_name.as_str(),
                                        0,
                                        &mut bone_positions,
                                        &mut bone_transforms,
                                        1,
                                    )
                                })
                            {
                                if count == 1 {
                                    found = true;
                                    break;
                                }
                            }
                        }

                        if found {
                            ps_manager.set_particle_system_position(system_id, &bone_positions[0]);
                            ps_manager
                                .attach_particle_system_to_drawable(system_id, drawable.get_id());
                        }
                    }
                }
            }
        }
        self.do_phase_stuff(StructureTopplePhaseType::Delay, &self.delay_burst_location);
    }

    fn do_topple_done_stuff(&self) {
        // Wave 315: empty dual-world → no-op.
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
        let Ok(building) = object_arc.read() else {
            return;
        };

        if let Some(module) = building.find_update_module("BoneFXUpdate") {
            module.with_module(|module| {
                if let Some(bone_fx) = module.get_bone_fx_control_interface() {
                    bone_fx.stop_all_bone_fx();
                }
            });
        } else if let Some(mut behavior) = building.find_update_behavior("BoneFXUpdate") {
            if let Ok(mut behavior) = behavior.access() {
                if let Some(bone_fx) = behavior.get_bone_fx_control_interface() {
                    bone_fx.stop_all_bone_fx();
                }
            }
        }

        let orig_angle = building.get_orientation();
        let topple_angle = self.topple_direction.y.atan2(self.topple_direction.x);
        drop(building);

        {
            let Ok(mut building) = object_arc.write() else {
                return;
            };
            let _ = building.set_orientation(orig_angle);
            let mut xfrm = building.get_transform_matrix();
            let rot = Matrix3D::from_rotation_z(topple_angle - orig_angle);
            xfrm = rot * xfrm;
            building.set_transform_matrix(&xfrm);
        }
    }

    fn do_angle_fx(&self, cur_angle: Real, new_angle: Real) {
        // Wave 315: empty dual-world → no-op.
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
        let Ok(building) = object_arc.read() else {
            return;
        };
        let last_damage_type = building.get_body_module().and_then(|body| {
            body.lock()
                .ok()
                .and_then(|b| b.get_last_damage_info().map(|info| info.damage_type))
        });

        let (damage_fx_types, angle_fx_names) = {
            let data = self.module_data.read();
            let names: Vec<Option<String>> = data
                .angle_fx
                .iter()
                .filter(|info| info.angle > cur_angle && info.angle <= new_angle)
                .map(|info| info.fx_list.clone())
                .collect();
            (data.damage_fx_types, names)
        };
        for fx_name in angle_fx_names {
            if Self::should_play_damage_fx(last_damage_type, damage_fx_types) {
                if let Some(fx) = fx_name
                    .as_deref()
                    .and_then(TheFXListStore::find_fx_list)
                {
                    let _ = fx.do_fx_obj(&object_arc, None);
                }
            }
        }
    }

    fn apply_crushing_damage(&mut self, theta: Real) {
        // Wave 315: empty dual-world → no-op.
        if dual_world_registry_unavailable() {
            return;
        }

        if theta > STRUCTURE_TOPPLE_THETA_CEILING {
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
        let Ok(building) = object_arc.read() else {
            return;
        };

        let orientation_angle = building.get_orientation();
        let topple_angle = self.topple_direction.y.atan2(self.topple_direction.x);
        let geo = building.get_geometry_info();
        let facing_width = facing_width(
            orientation_angle,
            topple_angle,
            geo.get_major_radius(),
            geo.get_minor_radius(),
        );

        let crushing_weapon_name = self.module_data.read().crushing_weapon_name.clone();
        let weapon_template = with_weapon_store(|store| {
            store
                .find_weapon_template(crushing_weapon_name.as_str())
                .cloned()
        })
        .ok()
        .flatten();

        let Some(wt) = weapon_template else {
            return;
        };

        let max_distance =
            max_crush_distance(self.building_height, theta);
        let (js, new_last) =
            crushing_distances(self.last_crushed_location, max_distance);
        for j in js {
            let jcos = j * topple_angle.cos();
            let jsin = j * topple_angle.sin();
            self.do_damage_line(&building, &wt, jcos, jsin, facing_width, topple_angle);
        }

        let jcos = max_distance * topple_angle.cos();
        let jsin = max_distance * topple_angle.sin();
        self.do_damage_line(&building, &wt, jcos, jsin, facing_width, topple_angle);
        self.last_crushed_location = new_last;
    }

    fn do_damage_line(
        &self,
        building: &GameObject,
        weapon: &Arc<crate::weapon::WeaponTemplate>,
        jcos: Real,
        jsin: Real,
        facing_width: Real,
        topple_angle: Real,
    ) {
        let last_damage_type = building.get_body_module().and_then(|body| {
            body.lock()
                .ok()
                .and_then(|b| b.get_last_damage_info().map(|info| info.damage_type))
        });

        let Some(terrain) = TheTerrainLogic::get() else {
            return;
        };

        let source_id = building.get_id();

        let (damage_fx_types, crushing_fx_name) = {
            let data = self.module_data.read();
            (data.damage_fx_types, data.crushing_fx_list.clone())
        };
        for (ox, oy) in damage_line_offsets(facing_width, topple_angle) {
            let mut target = Coord3D::new(
                building.get_position().x + jcos + ox,
                building.get_position().y + jsin + oy,
                0.0,
            );
            target.z = terrain.get_ground_height(target.x, target.y, None);

            if let Some(store) = TheWeaponStore::get() {
                let _ = store.create_and_fire_temp_weapon_at_pos(weapon, source_id, &target);
            }

            if Self::should_play_damage_fx(last_damage_type, damage_fx_types) {
                if let Some(fx) = crushing_fx_name
                    .as_deref()
                    .and_then(TheFXListStore::find_fx_list)
                {
                    let _ = fx.do_fx_at_position(&target);
                }
            }
        }

        let mut debris_target = Coord3D::new(
            building.get_position().x + jcos,
            building.get_position().y + jsin,
            0.0,
        );
        debris_target.z = terrain.get_ground_height(debris_target.x, debris_target.y, None);
        self.do_phase_stuff(StructureTopplePhaseType::Final, &debris_target);
    }
}

impl UpdateModuleInterface for StructureToppleUpdate {
    fn update_simple(&mut self) -> UpdateSleepTime {
        // Wave 315: empty dual-world → Forever sleep.
        if dual_world_registry_unavailable() {
            return UpdateSleepTime::Forever;
        }

        let Some(object_arc) = (if self.object_id == crate::common::INVALID_ID {
            None
        } else {
            crate::helpers::TheGameLogic::find_object_by_id(self.object_id)
                .or_else(|| crate::object::registry::OBJECT_REGISTRY.get_object(self.object_id))
        }) else {
            return UpdateSleepTime::Forever;
        };

        if matches!(self.topple_state, StructureToppleStateType::Standing) {
            return UpdateSleepTime::Forever;
        }

        let last_damage_type = object_arc.read().ok().and_then(|building| {
            building.get_body_module().and_then(|body| {
                body.lock()
                    .ok()
                    .and_then(|b| b.get_last_damage_info().map(|info| info.damage_type))
            })
        });

        let now = TheGameLogic::get_frame();
        if matches!(
            self.topple_state,
            StructureToppleStateType::WaitingForToppleStart
        ) {
            if now as i32 >= self.next_burst_frame {
                self.do_topple_delay_burst_fx();
                let burst_delay = {
                    let data = self.module_data.read();
                    crate::system::engine_stores::active_services().client_random_value(data.min_topple_burst_delay as i32, data.max_topple_burst_delay as i32)
                };
                self.next_burst_frame = (now as i32).wrapping_add(burst_delay);
            }
            if now >= self.topple_frame {
                self.topple_state = StructureToppleStateType::Toppling;
                self.structural_integrity = self.module_data.read().structural_integrity;
            }
        }

        if matches!(self.topple_state, StructureToppleStateType::Toppling) {
            let topple_accel = TOPPLE_ACCELERATION_FACTOR
                * (self.accumulated_angle.sin() * (1.0 - self.structural_integrity));
            self.topple_velocity += topple_accel;

            if self.structural_integrity > 0.0 {
                self.structural_integrity *= self.module_data.read().structural_decay;
                if self.structural_integrity < 0.0 {
                    self.structural_integrity = 0.0;
                }
            }

            self.do_angle_fx(
                self.accumulated_angle,
                self.accumulated_angle + self.topple_velocity,
            );
            self.accumulated_angle += self.topple_velocity;
            self.apply_crushing_damage(std::f32::consts::PI / 2.0 - self.accumulated_angle);

            if self.accumulated_angle >= std::f32::consts::PI / 2.0 {
                self.topple_velocity -= self.accumulated_angle - std::f32::consts::PI / 2.0;
                self.accumulated_angle = std::f32::consts::PI / 2.0;
                self.topple_state = StructureToppleStateType::WaitingForDone;

                self.apply_crushing_damage(0.0);
                let pos = object_arc
                    .read()
                    .ok()
                    .map(|b| *b.get_position())
                    .unwrap_or(Coord3D::ZERO);
                self.do_phase_stuff(StructureTopplePhaseType::Final, &pos);

                let (damage_fx_types, done_fx_name) = {
                    let data = self.module_data.read();
                    (data.damage_fx_types, data.topple_done_fx_list.clone())
                };
                if Self::should_play_damage_fx(last_damage_type, damage_fx_types) {
                    if let Some(fx) = done_fx_name
                        .as_deref()
                        .and_then(TheFXListStore::find_fx_list)
                    {
                        let _ = fx.do_fx_obj(&object_arc, None);
                    }
                }
                self.topple_frame = now;
            }

            if now as i32 >= self.next_burst_frame {
                self.do_topple_delay_burst_fx();
                let burst_delay = {
                    let data = self.module_data.read();
                    crate::system::engine_stores::active_services().client_random_value(data.min_topple_burst_delay as i32, data.max_topple_burst_delay as i32)
                };
                self.next_burst_frame = (now as i32).wrapping_add(burst_delay);
            }

            let mut xfrm = object_arc
                .read()
                .ok()
                .map(|b| b.get_transform_matrix())
                .unwrap_or(Matrix3D::IDENTITY);
            let rot_x = Matrix3D::from_rotation_x(-self.topple_velocity * self.topple_direction.y);
            let rot_y = Matrix3D::from_rotation_y(self.topple_velocity * self.topple_direction.x);
            xfrm = rot_y * rot_x * xfrm;
            if let Ok(mut building) = object_arc.write() {
                building.set_transform_matrix(&xfrm);
            }
        }

        if matches!(self.topple_state, StructureToppleStateType::WaitingForDone) {
            if self.topple_frame <= TheGameLogic::get_frame() {
                if let Ok(building) = object_arc.read() {
                    if let Some(drawable) = building.get_drawable() {
                        drawable.clear_model_condition_state(ModelConditionFlags::RUBBLE);
                        drawable.set_model_condition_state(ModelConditionFlags::POST_COLLAPSE);
                    }

                    if let Some(body) = building.get_body_module() {
                        if let Ok(mut body_guard) = body.lock() {
                            let _ = body_guard.update_body_particle_systems();
                        }
                    }
                }

                self.do_topple_done_stuff();
                self.topple_state = StructureToppleStateType::Done;
                return UpdateSleepTime::Forever;
            }
        }

        UpdateSleepTime::None
    }
}

impl DieModuleInterface for StructureToppleUpdate {
    fn on_die(
        &mut self,
        damage_info: &DamageInfo,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        // Wave 315: empty dual-world → Ok(()).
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

        if !self.module_data.read().die_mux_data.is_die_applicable(&*obj_read, damage_info)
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
        self.begin_structure_topple(damage_info);
        Ok(())
    }
}

impl BehaviorModuleInterface for StructureToppleUpdate {
    fn get_module_name(&self) -> &'static str {
        "StructureToppleUpdate"
    }

    fn get_update(&mut self) -> Option<&mut dyn UpdateModuleInterface> {
        Some(self)
    }

    fn get_die(&mut self) -> Option<&mut dyn DieModuleInterface> {
        Some(self)
    }
}


/// Glue that exposes StructureToppleUpdate through the common Module trait.
pub struct StructureToppleUpdateModule {
    behavior: StructureToppleUpdate,
    module_name_key: NameKeyType,
    module_data: game_engine::common::thing::module::ModuleDataHandle,
}

impl StructureToppleUpdateModule {
    pub fn initial_wake_frame(&self) -> UnsignedInt {
        self.behavior.next_call_frame_and_phase
    }

    pub fn new(
        behavior: StructureToppleUpdate,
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

    pub fn behavior_mut(&mut self) -> &mut StructureToppleUpdate {
        &mut self.behavior
    }
}


impl Module for StructureToppleUpdateModule {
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

pub struct StructureToppleUpdateFactory;
impl StructureToppleUpdateFactory {
    pub fn create_behavior(
        thing: Arc<RwLock<GameObject>>,
        module_data: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Result<Box<dyn BehaviorModuleInterface>, Box<dyn std::error::Error + Send + Sync>> {
        Ok(Box::new(StructureToppleUpdate::new_with_data(thing, module_data)?))
    }
}
