// BoneFXUpdate - Bone-attached effects for damage states
// Ported to Rust from C++ BoneFXUpdate.cpp

use std::sync::Arc;

use crate::common::{AsciiString, name_key_generate};
use crate::damage::DamageTypeFlags;
use crate::helpers::{
    TheGameLogic, TheObjectCreationListStore, TheParticleSystemManager, get_fx_list_manager,
};
use crate::object::registry::OBJECT_REGISTRY;
use crate::object_creation_list::{live_creation_context, nuggets::INVALID_ANGLE};
use crate::prelude::*;
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::thing::module::{
    BoneFxControlInterface, Module, ModuleDataHandle, ModuleDataRead, NameKeyType,
};
use generals_sim::object::bone_fx::{BODY_DAMAGE_TYPE_COUNT, BONE_FX_MAX_BONES, BoneFxSlot};
pub use generals_sim::object::bone_fx::{BONE_FX_UPDATE_FIELDS, BoneFXUpdateModuleData};

/// Wave 404: host-only path has no dual-world factory objects.
#[inline]
fn dual_world_registry_unavailable() -> bool {
    crate::object::registry::OBJECT_REGISTRY.is_empty()
}

fn body_damage_type_from_index(index: u32) -> Option<BodyDamageType> {
    match index {
        0 => Some(BodyDamageType::Pristine),
        1 => Some(BodyDamageType::Damaged),
        2 => Some(BodyDamageType::ReallyDamaged),
        3 => Some(BodyDamageType::Rubble),
        _ => None,
    }
}

fn authored_bone_name(slot: &Option<BoneFxSlot>) -> String {
    slot.as_ref().map_or_else(String::new, |slot| slot.bone.clone())
}

fn sample_delay(slot: &BoneFxSlot) -> i32 {
    RandomVariable::new(slot.delay_min, slot.delay_max).get_value() as i32
}

fn initial_fx_frame(slot: Option<&BoneFxSlot>, now: i32) -> i32 {
    slot.filter(|slot| !slot.bone.is_empty())
        .map_or(-1, |slot| now + sample_delay(slot))
}

fn next_fx_frame(slot: Option<&BoneFxSlot>) -> i32 {
    slot.filter(|slot| !slot.only_once)
        .map_or(-1, |slot| TheGameLogic::get_frame() as i32 + sample_delay(slot))
}

fn resolve_fx_list(name: &str) -> Option<FXListId> {
    if name.is_empty() {
        return None;
    }
    let id = crate::helpers::TheFXListStore::lookup_fx_list(name).map(|fx| fx.id());
    if id.is_none() {
        log::warn!("BoneFXUpdate: unresolved FXList '{}'", name);
    }
    id
}

fn resolve_ocl(name: &str) -> Option<ObjectCreationListId> {
    if name.is_empty() {
        return None;
    }
    if TheObjectCreationListStore::find_object_creation_list(name).is_some() {
        Some(name_key_generate(name) as ObjectCreationListId)
    } else {
        log::warn!("BoneFXUpdate: unresolved OCL '{}'", name);
        None
    }
}

/// BoneFXUpdate - Manages effects attached to bones for different damage states.
/// Matches C++ BoneFXUpdate.cpp:53-530
#[derive(Debug, Clone)]
pub struct BoneFXUpdate {
    object_id: ObjectID,
    module_data: ModuleDataHandle,
    next_call_frame_and_phase: UnsignedInt,
    /// Next frame to trigger FX for each damage state and bone.
    next_fx_frame: [[i32; BONE_FX_MAX_BONES]; BODY_DAMAGE_TYPE_COUNT],
    /// Next frame to trigger OCL for each damage state and bone.
    next_ocl_frame: [[i32; BONE_FX_MAX_BONES]; BODY_DAMAGE_TYPE_COUNT],
    /// Next frame to trigger particle system for each damage state and bone.
    next_particle_system_frame: [[i32; BONE_FX_MAX_BONES]; BODY_DAMAGE_TYPE_COUNT],
    /// Bone positions for FX.
    fx_bone_positions: [[Coord3D; BONE_FX_MAX_BONES]; BODY_DAMAGE_TYPE_COUNT],
    /// Bone positions for OCL.
    ocl_bone_positions: [[Coord3D; BONE_FX_MAX_BONES]; BODY_DAMAGE_TYPE_COUNT],
    /// Bone positions for particle systems.
    ps_bone_positions: [[Coord3D; BONE_FX_MAX_BONES]; BODY_DAMAGE_TYPE_COUNT],
    /// Whether bones have been resolved for each damage state.
    bones_resolved: [bool; BODY_DAMAGE_TYPE_COUNT],
    /// Active particle system IDs.
    particle_system_ids: Vec<ParticleSystemId>,
    /// Whether the module is active.
    active: bool,
    /// Current body damage state.
    cur_body_state: BodyDamageType,
}

impl BoneFXUpdate {
    /// Create new BoneFXUpdate module.
    /// Matches C++ BoneFXUpdate.cpp:53-72
    pub fn new(object_id: ObjectID, module_data: ModuleDataHandle) -> Self {
        Self {
            object_id,
            module_data,
            next_call_frame_and_phase: 0,
            next_fx_frame: [[-1; BONE_FX_MAX_BONES]; BODY_DAMAGE_TYPE_COUNT],
            next_ocl_frame: [[-1; BONE_FX_MAX_BONES]; BODY_DAMAGE_TYPE_COUNT],
            next_particle_system_frame: [[-1; BONE_FX_MAX_BONES]; BODY_DAMAGE_TYPE_COUNT],
            fx_bone_positions: [[Coord3D::origin(); BONE_FX_MAX_BONES]; BODY_DAMAGE_TYPE_COUNT],
            ocl_bone_positions: [[Coord3D::origin(); BONE_FX_MAX_BONES]; BODY_DAMAGE_TYPE_COUNT],
            ps_bone_positions: [[Coord3D::origin(); BONE_FX_MAX_BONES]; BODY_DAMAGE_TYPE_COUNT],
            bones_resolved: [false; BODY_DAMAGE_TYPE_COUNT],
            particle_system_ids: Vec::new(),
            active: false,
            cur_body_state: BodyDamageType::Pristine,
        }
    }

    fn data(&self) -> parking_lot::MappedRwLockReadGuard<'_, BoneFXUpdateModuleData> {
        game_engine::common::thing::module::ModuleDataGuard::map(self.module_data.read(), |data| {
            data.as_any().downcast_ref::<BoneFXUpdateModuleData>().expect("invalid BoneFXUpdate data")
        })
    }

    /// Change body damage state.
    /// Matches C++ BoneFXUpdate.cpp:351-356
    pub fn change_body_damage_state(
        &mut self,
        _old_state: BodyDamageType,
        new_state: BodyDamageType,
    ) {
        self.cur_body_state = new_state;
        self.kill_running_particle_systems();
        let now = TheGameLogic::get_frame() as i32;
        self.init_times(now);
    }

    /// Change body damage state without external context (legacy call sites).
    pub fn change_body_damage_state_simple(
        &mut self,
        old_state: BodyDamageType,
        new_state: BodyDamageType,
    ) {
        self.change_body_damage_state(old_state, new_state);
    }

    /// Stop all bone FX.
    /// Matches C++ BoneFXUpdate.cpp:520-530
    pub fn stop_all_bone_fx_simple(&mut self) {
        for i in 0..BODY_DAMAGE_TYPE_COUNT {
            for j in 0..BONE_FX_MAX_BONES {
                self.next_fx_frame[i][j] = -1;
                self.next_ocl_frame[i][j] = -1;
                self.next_particle_system_frame[i][j] = -1;
            }
        }
        self.kill_running_particle_systems();
    }

    fn update_internal(&mut self) -> UpdateSleepTime {
        let now = TheGameLogic::get_frame() as i32;

        if !self.active {
            self.init_times(now);
            self.active = true;
        }

        let state_idx = self.cur_body_state as usize;
        for i in 0..BONE_FX_MAX_BONES {
            if self.next_fx_frame[state_idx][i] != -1 && self.next_fx_frame[state_idx][i] <= now {
                self.do_fx_list_at_bone(i);
                let next = next_fx_frame(self.data().authored.fx[state_idx][i].as_ref());
                self.next_fx_frame[state_idx][i] = next;
            }

            if self.next_ocl_frame[state_idx][i] != -1 && self.next_ocl_frame[state_idx][i] <= now {
                self.do_ocl_at_bone(i);
                let next = next_fx_frame(self.data().authored.ocl[state_idx][i].as_ref());
                self.next_ocl_frame[state_idx][i] = next;
            }

            if self.next_particle_system_frame[state_idx][i] != -1
                && self.next_particle_system_frame[state_idx][i] <= now
            {
                let ps = self.data().particle_templates[state_idx][i];
                if let Some(ps) = ps {
                    self.do_particle_system_at_bone(ps, i);
                }
                let next = next_fx_frame(self.data().authored.psys[state_idx][i].as_ref());
                self.next_particle_system_frame[state_idx][i] = next;
            }
        }

        UpdateSleepTime::None
    }

    /// Initialize timing for all FX.
    /// Matches C++ BoneFXUpdate.cpp:297-319
    fn init_times(&mut self, now: i32) {
        let state_idx = self.cur_body_state as usize;
        for i in 0..BONE_FX_MAX_BONES {
            let (fx, ocl, particle) = {
                let data = self.data();
                (
                    initial_fx_frame(data.authored.fx[state_idx][i].as_ref(), now),
                    initial_fx_frame(data.authored.ocl[state_idx][i].as_ref(), now),
                    initial_fx_frame(data.authored.psys[state_idx][i].as_ref(), now),
                )
            };
            self.next_fx_frame[state_idx][i] = fx;
            self.next_ocl_frame[state_idx][i] = ocl;
            self.next_particle_system_frame[state_idx][i] = particle;
        }
    }

    fn resolve_bone_locations(&mut self) {
        // Wave 404: empty dual-world → no-op.
        if dual_world_registry_unavailable() {
            return;
        }

        let state_idx = self.cur_body_state as usize;
        let Some(drawable) = OBJECT_REGISTRY
            .with_object(self.object_id, |object_guard| object_guard.get_drawable())
            .flatten()
        else {
            return;
        };
        let Ok(draw_guard) = drawable.read() else {
            return;
        };

        for i in 0..BONE_FX_MAX_BONES {
            let (fx_bone, ocl_bone, particle_bone) = {
                let data = self.data();
                (
                    authored_bone_name(&data.authored.fx[state_idx][i]),
                    authored_bone_name(&data.authored.ocl[state_idx][i]),
                    authored_bone_name(&data.authored.psys[state_idx][i]),
                )
            };
            if !fx_bone.is_empty() {
                let positions = draw_guard.get_pristine_bone_positions(fx_bone.as_str(), 0, 1);
                if let Some(pos) = positions.first() {
                    self.fx_bone_positions[state_idx][i] = *pos;
                }
            }
            if !ocl_bone.is_empty() {
                let positions = draw_guard.get_pristine_bone_positions(ocl_bone.as_str(), 0, 1);
                if let Some(pos) = positions.first() {
                    self.ocl_bone_positions[state_idx][i] = *pos;
                }
            }
            if !particle_bone.is_empty() {
                let positions = draw_guard.get_pristine_bone_positions(particle_bone.as_str(), 0, 1);
                if let Some(pos) = positions.first() {
                    self.ps_bone_positions[state_idx][i] = *pos;
                }
            }
        }

        self.bones_resolved[state_idx] = true;
    }

    /// Execute FX list at a bone position.
    /// Matches C++ BoneFXUpdate.cpp:360-383
    fn do_fx_list_at_bone(&mut self, bone_index: usize) {
        // Wave 404: empty dual-world → no-op.
        if dual_world_registry_unavailable() {
            return;
        }

        let state_idx = self.cur_body_state as usize;
        let fx_list = {
            let data = self.data();
            data.fx_lists[state_idx][bone_index].or_else(|| {
                data.authored.fx[state_idx][bone_index]
                    .as_ref()
                    .and_then(|slot| resolve_fx_list(&slot.name))
            })
        };
        let Some(fx_list) = fx_list else {
            return;
        };
        if !self.bones_resolved[state_idx] {
            self.resolve_bone_locations();
        }
        let bone_position = self.fx_bone_positions[state_idx][bone_index];

        let Some(new_pos) = OBJECT_REGISTRY
            .with_object(self.object_id, |object_guard| {
                if let Some(body_module) = object_guard.get_body_module() {
                    if let Some(last_damage_info) = body_module.get_last_damage_info() {
                        if !DamageTypeFlags::from_bits_truncate(self.data().authored.damage_fx_types)
                            .contains_damage_type(last_damage_info.input.damage_type)
                        {
                            return None;
                        }
                    }
                }

                let world_transform =
                    object_guard.convert_bone_pos_to_world_pos(Some(&bone_position), None);
                let translation = world_transform.w_axis;
                Some(Coord3D {
                    x: translation.x,
                    y: translation.y,
                    z: translation.z,
                })
            })
            .flatten()
        else {
            return;
        };

        if let Some(manager) = get_fx_list_manager() {
            manager.do_fx_pos(fx_list, &new_pos, None);
        }
    }

    /// Execute OCL at a bone position.
    /// Matches C++ BoneFXUpdate.cpp:387-408
    fn do_ocl_at_bone(&mut self, bone_index: usize) {
        // Wave 404: empty dual-world → no-op.
        if dual_world_registry_unavailable() {
            return;
        }

        let state_idx = self.cur_body_state as usize;
        let ocl = {
            let data = self.data();
            data.object_creation_lists[state_idx][bone_index].or_else(|| {
                data.authored.ocl[state_idx][bone_index]
                    .as_ref()
                    .and_then(|slot| resolve_ocl(&slot.name))
            })
        };
        let Some(ocl) = ocl else {
            return;
        };
        if !self.bones_resolved[state_idx] {
            self.resolve_bone_locations();
        }
        let bone_position = self.ocl_bone_positions[state_idx][bone_index];

        let Some(ocl_name) = NameKeyGenerator::key_to_name(ocl as NameKeyType) else {
            return;
        };
        let Some(ocl_handle) =
            TheObjectCreationListStore::find_object_creation_list(ocl_name.as_str())
        else {
            return;
        };
        let ctx = live_creation_context();
        let _ = OBJECT_REGISTRY.with_object(self.object_id, |object_guard| {
            if let Some(body_module) = object_guard.get_body_module() {
                if let Some(last_damage_info) = body_module.get_last_damage_info() {
                    if !DamageTypeFlags::from_bits_truncate(self.data().authored.damage_ocl_types)
                        .contains_damage_type(last_damage_info.input.damage_type)
                    {
                        return;
                    }
                }
            }

            let world_transform =
                object_guard.convert_bone_pos_to_world_pos(Some(&bone_position), None);
            let translation = world_transform.w_axis;
            let new_pos = Coord3D {
                x: translation.x,
                y: translation.y,
                z: translation.z,
            };
            let _ = ocl_handle.create_without_secondary(
                &ctx,
                Some(object_guard),
                &new_pos,
                INVALID_ANGLE,
                0,
            );
        });
    }

    /// Execute particle system at a bone position.
    /// Matches C++ BoneFXUpdate.cpp:412-438
    fn do_particle_system_at_bone(
        &mut self,
        particle_system_template: ParticleSystemTemplateId,
        bone_index: usize,
    ) {
        // Wave 404: empty dual-world → no-op.
        if dual_world_registry_unavailable() {
            return;
        }

        let state_idx = self.cur_body_state as usize;
        if !self.bones_resolved[state_idx] {
            self.resolve_bone_locations();
        }
        let bone_position = self.ps_bone_positions[state_idx][bone_index];

        let Some(template_name) =
            NameKeyGenerator::key_to_name(particle_system_template as NameKeyType)
        else {
            return;
        };
        let Some(ps_manager) = TheParticleSystemManager::get() else {
            return;
        };

        let damage_rejected = OBJECT_REGISTRY
            .with_object(self.object_id, |object_guard| {
                object_guard
                    .get_body_module()
                    .and_then(|body_module| body_module.get_last_damage_info())
                    .is_some_and(|last_damage_info| {
                        !DamageTypeFlags::from_bits_truncate(self.data().authored.damage_particle_types)
                            .contains_damage_type(last_damage_info.input.damage_type)
                    })
            })
            .unwrap_or(false);
        if damage_rejected {
            return;
        }

        let Some(psys_id) = ps_manager.create_particle_system(Some(template_name.as_str())) else {
            return;
        };

        self.particle_system_ids.push(psys_id);
        ps_manager.set_particle_system_position(psys_id, &bone_position);
        ps_manager.attach_particle_system_to_object(psys_id, self.object_id);

        let hidden = OBJECT_REGISTRY
            .with_object(self.object_id, |object_guard| {
                object_guard.get_drawable().and_then(|drawable| {
                    drawable
                        .read()
                        .ok()
                        .map(|draw_guard| draw_guard.is_drawable_effectively_hidden())
                })
            })
            .flatten()
            .unwrap_or(false);
        if hidden {
            ps_manager.stop_particle_system(psys_id);
        }
    }

    /// Kill all running particle systems.
    /// Matches C++ BoneFXUpdate.cpp:464-473
    fn kill_running_particle_systems(&mut self) {
        if let Some(ps_manager) = TheParticleSystemManager::get() {
            for system_id in &self.particle_system_ids {
                ps_manager.destroy_particle_system(*system_id);
            }
        }
        self.particle_system_ids.clear();
    }


}

impl UpdateModuleInterface for BoneFXUpdate {
    fn update_simple(&mut self) -> UpdateSleepTime {
        self.update_internal()
    }
}

impl BehaviorModuleInterface for BoneFXUpdate {
    fn get_module_name(&self) -> &'static str {
        "BoneFXUpdate"
    }

    fn get_update(&mut self) -> Option<&mut dyn UpdateModuleInterface> {
        Some(self)
    }

    fn get_bone_fx_control_interface(&mut self) -> Option<&mut dyn BoneFxControlInterface> {
        Some(self)
    }
}

impl BoneFxControlInterface for BoneFXUpdate {
    fn change_body_damage_state(&mut self, old_state: u32, new_state: u32) {
        let Some(old_state) = body_damage_type_from_index(old_state) else {
            return;
        };
        let Some(new_state) = body_damage_type_from_index(new_state) else {
            return;
        };
        self.change_body_damage_state_simple(old_state, new_state);
    }

    fn stop_all_bone_fx(&mut self) {
        self.stop_all_bone_fx_simple();
    }
}


/// Glue that exposes BoneFXUpdate through the common Module trait.
pub struct BoneFXUpdateModule {
    behavior: BoneFXUpdate,
    module_name_key: NameKeyType,
    module_data: ModuleDataHandle,
}

impl BoneFXUpdateModule {
    pub fn new(
        mut behavior: BoneFXUpdate,
        module_name: &AsciiString,
        module_data: ModuleDataHandle,
    ) -> Self {
        let module_name_key = NameKeyGenerator::name_to_key(module_name.as_str());
        behavior.module_data = module_data.clone();
        Self {
            behavior,
            module_name_key,
            module_data,
        }
    }

    pub fn behavior_mut(&mut self) -> &mut BoneFXUpdate {
        &mut self.behavior
    }
}


impl Module for BoneFXUpdateModule {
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

    fn get_module_data(&self) -> ModuleDataRead<'_> {
        ModuleDataRead::shared(&self.module_data)
    }

    fn get_bone_fx_control_interface(&mut self) -> Option<&mut dyn BoneFxControlInterface> {
        Some(self)
    }

    fn on_delete(&mut self) {
        self.behavior.kill_running_particle_systems();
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
}

impl BoneFxControlInterface for BoneFXUpdateModule {
    fn change_body_damage_state(&mut self, old_state: u32, new_state: u32) {
        BoneFxControlInterface::change_body_damage_state(&mut self.behavior, old_state, new_state);
    }

    fn stop_all_bone_fx(&mut self) {
        self.behavior.stop_all_bone_fx();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use game_engine::common::ini::INI;

    #[test]
    fn parse_fx_entry_keeps_missing_reference_none() {
        let mut data = BoneFXUpdateModuleData::default();
        let parse = BONE_FX_UPDATE_FIELDS
            .iter()
            .find(|field| field.token == "PristineFXList1")
            .expect("PristineFXList1 field")
            .parse;
        parse(
            &mut INI::new(),
            &mut data,
            &[
                "Bone:Root",
                "OnlyOnce:Yes",
                "0",
                "0",
                "FXList:MissingBoneFx_ParityTest_20260302",
            ],
        )
        .expect("parse should succeed");
        assert!(data.fx_lists[0][0].is_none());
        assert_eq!(
            data.authored.fx[0][0].as_ref().unwrap().name,
            "MissingBoneFx_ParityTest_20260302"
        );
    }

    #[test]
    fn bone_fx_update_exposes_typed_control_interface() {
        let data = ModuleDataHandle::new(BoneFXUpdateModuleData::default());
        let mut module = BoneFXUpdateModule::new(
            BoneFXUpdate::new(1, data.clone()),
            &AsciiString::from("BoneFXUpdate"),
            data,
        );

        let control = module
            .get_bone_fx_control_interface()
            .expect("BoneFXUpdate should expose BoneFxControlInterface");
        control.change_body_damage_state(
            BodyDamageType::Pristine as u32,
            BodyDamageType::Damaged as u32,
        );
        assert_eq!(module.behavior.cur_body_state, BodyDamageType::Damaged);

        let control = module
            .get_bone_fx_control_interface()
            .expect("BoneFXUpdate should expose BoneFxControlInterface");
        control.stop_all_bone_fx();
        assert!(
            module
                .behavior
                .next_fx_frame
                .iter()
                .flatten()
                .all(|frame| *frame == -1)
        );
    }
}
