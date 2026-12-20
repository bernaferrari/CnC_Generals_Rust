//! TransitionDamageFX - damage module that triggers FX on damage state transitions.
//! Ported from GameLogic/Object/Damage/TransitionDamageFX.cpp.

use crate::common::ObjectID;
use std::sync::{Arc, RwLock};

use crate::common::{
    AsciiString, Coord3D, DamageTypeFlags, NameKeyType, Real, TheFXListStore,
    TheObjectCreationListStore, game_logic_random_value,
};
use crate::damage::{BodyDamageType, DamageInfo, get_damage_type_flag};
use crate::helpers::{TheGameLogic, TheParticleSystemManager};
use crate::modules::{BehaviorModuleInterface, BodyModuleInterfaceExt, DamageModuleInterface};
use crate::object::Object as GameObject;
use crate::object::body::body_module::is_condition_worse;
use crate::object::drawable::Drawable;
use crate::object::registry::OBJECT_REGISTRY;
use crate::object_creation_list::live_creation_context;
use crate::object_creation_list::nuggets::INVALID_ANGLE;
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::thing::module::{
    Module, ModuleDataHandle, ModuleDataView,
    NameKeyType as EngineNameKeyType, Thing as ModuleThing,
};
pub use generals_sim::object::transition_damage_fx::{
    BODY_DAMAGE_TYPE_COUNT, DAMAGE_MODULE_MAX_FX, FXDamageFXListInfo, FXDamageLocType,
    FXDamageOCLInfo, FXDamageParticleSystemInfo, FXLocInfo, TransitionDamageFXModuleData,
};

/// Wave 416: host-only path has no dual-world factory objects.
#[inline]
fn dual_world_registry_unavailable() -> bool {
    crate::object::registry::OBJECT_REGISTRY.is_empty()
}

const INVALID_PARTICLE_SYSTEM_ID: crate::common::ParticleSystemID = 0;

#[derive(Debug)]
pub struct TransitionDamageFX {
    object_id: ObjectID,
    module_data: ModuleDataView<TransitionDamageFXModuleData>,
    particle_system_ids:
        [[crate::common::ParticleSystemID; DAMAGE_MODULE_MAX_FX]; BODY_DAMAGE_TYPE_COUNT],
}

impl TransitionDamageFX {
    pub fn new(
        object: Arc<RwLock<GameObject>>,
        module_data: ModuleDataHandle,
    ) -> Self {
        Self {
            object_id: object
                .read()
                .ok()
                .map(|g| g.get_id())
                .unwrap_or(crate::common::INVALID_ID),
            module_data: ModuleDataView::new(module_data, |data| {
                data.as_any().downcast_ref::<TransitionDamageFXModuleData>()
                    .expect("TransitionDamageFX module data expected")
            }),
            particle_system_ids: [[INVALID_PARTICLE_SYSTEM_ID; DAMAGE_MODULE_MAX_FX];
                BODY_DAMAGE_TYPE_COUNT],
        }
    }

    pub fn from_module_thing(
        thing: Arc<dyn ModuleThing>,
        module_data: ModuleDataHandle,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let module_object = thing
            .as_object()
            .ok_or_else(|| "TransitionDamageFX requires an owning object".to_string())?;
        let object_id = module_object.get_object_id();
        let object = OBJECT_REGISTRY
            .get_object(object_id)
            .ok_or_else(|| format!("TransitionDamageFX requires object {object_id}"))?;
        Ok(Self::new(object, module_data))
    }

    fn get_local_effect_pos(loc_info: &FXLocInfo, drawable: Option<&Drawable>) -> Coord3D {
        if loc_info.loc_type == FXDamageLocType::Bone {
            if let Some(drawable) = drawable {
                if !loc_info.random_bone {
                    let positions =
                        drawable.get_pristine_bone_positions(loc_info.bone_name.as_str(), 0, 1);
                    if let Some(pos) = positions.first() {
                        return *pos;
                    }
                    return loc_info.loc;
                }

                const MAX_BONES: usize = 32;
                let positions =
                    drawable.get_pristine_bone_positions(loc_info.bone_name.as_str(), 1, MAX_BONES);
                if positions.is_empty() {
                    return loc_info.loc;
                }
                let pick = game_logic_random_value(0, positions.len() as u32 - 1) as usize;
                return positions[pick];
            }
        }

        loc_info.loc
    }

    fn resolve_damage_source_pos(damage_info: &DamageInfo) -> Option<Coord3D> {
        // Wave 416: empty dual-world → None.
        if dual_world_registry_unavailable() {
            return None;
        }

        if damage_info.input.source_id == crate::common::INVALID_ID {
            return None;
        }
        TheGameLogic::find_object_by_id(damage_info.input.source_id)
            .and_then(|source| source.read().ok().map(|guard| *guard.get_position()))
    }

    fn should_play_for_damage_type(mask: DamageTypeFlags, last_damage: Option<DamageInfo>) -> bool {
        match last_damage {
            Some(info) => get_damage_type_flag(mask, info.input.damage_type),
            None => true,
        }
    }

    fn clear_particle_systems_for_state(&mut self, state: BodyDamageType) {
        let state_index = state as usize;
        if let Some(ps_manager) = TheParticleSystemManager::get() {
            for id in &mut self.particle_system_ids[state_index] {
                if *id != INVALID_PARTICLE_SYSTEM_ID {
                    ps_manager.destroy_particle_system(*id);
                    *id = INVALID_PARTICLE_SYSTEM_ID;
                }
            }
        } else {
            for id in &mut self.particle_system_ids[state_index] {
                *id = INVALID_PARTICLE_SYSTEM_ID;
            }
        }
    }

    fn play_fx_for_state(
        &mut self,
        object: &GameObject,
        drawable: Option<&Drawable>,
        damage_source_pos: Option<Coord3D>,
        last_damage: Option<DamageInfo>,
        new_state: BodyDamageType,
    ) {
        let module_data = self.module_data.read();
        let state_index = new_state as usize;
        for i in 0..DAMAGE_MODULE_MAX_FX {
            if let Some(fx_name) = &module_data.fx_list[state_index][i].fx {
                if Self::should_play_for_damage_type(
                    module_data.damage_fx_types,
                    last_damage.clone(),
                ) {
                    if let Some(fx) = TheFXListStore::lookup_fx_list(fx_name) {
                        let mut pos = Self::get_local_effect_pos(
                            &module_data.fx_list[state_index][i].loc_info,
                            drawable,
                        );
                        let world = object.convert_bone_pos_to_world_pos(Some(&pos), None);
                        let translation = world.w_axis;
                        pos = Coord3D::new(translation.x, translation.y, translation.z);
                        let _ = fx.do_fx_at_position(&pos);
                    } else {
                        log::warn!("TransitionDamageFX: unresolved FXList '{}'", fx_name);
                    }
                }
            }

            if let Some(ocl_name) = &module_data.ocl[state_index][i].ocl {
                if Self::should_play_for_damage_type(
                    module_data.damage_ocl_types,
                    last_damage.clone(),
                ) {
                    if let Some(ocl) =
                        TheObjectCreationListStore::find_object_creation_list(ocl_name)
                    {
                        let mut pos = Self::get_local_effect_pos(
                            &module_data.ocl[state_index][i].loc_info,
                            drawable,
                        );
                        let world = object.convert_bone_pos_to_world_pos(Some(&pos), None);
                        let translation = world.w_axis;
                        pos = Coord3D::new(translation.x, translation.y, translation.z);
                        let secondary = damage_source_pos.unwrap_or(pos);
                        let ctx = live_creation_context();
                        let _ = ocl.create_with_angle(
                            &ctx,
                            Some(object),
                            &pos,
                            &secondary,
                            INVALID_ANGLE,
                            0,
                        );
                    } else {
                        log::warn!("TransitionDamageFX: unresolved OCL '{}'", ocl_name);
                    }
                }
            }

            if let Some(template_name) =
                &module_data.particle_system[state_index][i].particle_system_name
            {
                if Self::should_play_for_damage_type(
                    module_data.damage_particle_types,
                    last_damage.clone(),
                ) {
                    if let Some(ps_manager) = TheParticleSystemManager::get() {
                        if let Some(system_id) =
                            ps_manager.create_particle_system(Some(template_name.as_str()))
                        {
                            let pos = Self::get_local_effect_pos(
                                &module_data.particle_system[state_index][i].loc_info,
                                drawable,
                            );
                            ps_manager.set_particle_system_position(system_id, &pos);
                            ps_manager.attach_particle_system_to_object(system_id, object.get_id());
                            self.particle_system_ids[state_index][i] = system_id;
                        }
                    }
                }
            }
        }
    }



    fn load_post_process(&mut self) -> Result<(), String> {
        Ok(())
    }

    fn on_object_created(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }
}

impl DamageModuleInterface for TransitionDamageFX {
    fn receive_damage(
        &mut self,
        _object_id: crate::common::ObjectID,
        _damage: &DamageInfo,
    ) -> Real {
        0.0
    }

    fn on_damage(
        &mut self,
        _damage_info: &mut DamageInfo,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }

    fn on_healing(
        &mut self,
        _damage_info: &mut DamageInfo,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }

    fn on_body_damage_state_change(
        &mut self,
        damage_info: &DamageInfo,
        old_state: BodyDamageType,
        new_state: BodyDamageType,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        // Wave 416: empty dual-world → Ok(()).
        if dual_world_registry_unavailable() {
            return Ok(());
        }

        let Some(object_arc) = (if self.object_id == crate::common::INVALID_ID {
            None
        } else {
            crate::object::registry::OBJECT_REGISTRY.get_object(self.object_id)
        }) else {
            return Ok(());
        };
        let Ok(object_guard) = object_arc.read() else {
            return Ok(());
        };

        self.clear_particle_systems_for_state(old_state);

        if !is_condition_worse(new_state, old_state) {
            return Ok(());
        }

        let last_damage = object_guard
            .get_body_module()
            .and_then(|body| body.get_last_damage_info());

        let damage_source_pos = Self::resolve_damage_source_pos(damage_info);

        let drawable = object_guard.get_drawable();
        let drawable_guard = drawable.as_ref().and_then(|d| d.read().ok());

        self.play_fx_for_state(
            &object_guard,
            drawable_guard.as_deref(),
            damage_source_pos,
            last_damage,
            new_state,
        );

        Ok(())
    }
}

impl BehaviorModuleInterface for TransitionDamageFX {
    fn get_module_name(&self) -> &str {
        "TransitionDamageFX"
    }

    fn get_damage(&mut self) -> Option<&mut dyn DamageModuleInterface> {
        Some(self)
    }
}

/// Glue module implementing engine Module for TransitionDamageFX.
pub struct TransitionDamageFXModule {
    behavior: TransitionDamageFX,
    module_name_key: NameKeyType,
    module_data: ModuleDataHandle,
}

impl TransitionDamageFXModule {
    pub fn new(
        behavior: TransitionDamageFX,
        module_name: &AsciiString,
        module_data: ModuleDataHandle,
    ) -> Self {
        assert!(
            ModuleDataHandle::ptr_eq(behavior.module_data.handle(), &module_data),
            "TransitionDamageFX behavior and module must share module data"
        );
        let module_name_key = NameKeyGenerator::name_to_key(module_name.as_str());
        Self {
            behavior,
            module_name_key,
            module_data,
        }
    }

    pub fn behavior_mut(&mut self) -> &mut TransitionDamageFX {
        &mut self.behavior
    }
}


impl Module for TransitionDamageFXModule {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }

    fn get_module_name_key(&self) -> EngineNameKeyType {
        self.module_name_key
    }

    fn get_module_tag_name_key(&self) -> EngineNameKeyType {
        self.module_data.read().get_module_tag_name_key()
    }

    fn get_module_data(&self) -> game_engine::common::thing::module::ModuleDataRead<'_> {
        game_engine::common::thing::module::ModuleDataRead::shared(&self.module_data)
    }

    fn on_object_created(&mut self) {
        let _ = self.behavior.on_object_created();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use game_engine::common::ini::INI;

    #[test]
    fn parse_fx_entry_keeps_missing_reference_none() {
        let mut ini = INI::new();
        let mut data = TransitionDamageFXModuleData::default();
        ini.with_inline_source(
            "DamagedFXList1 = Loc X:0 Y:0 Z:0 FXList:MissingTransitionFx_ParityTest_20260302\nEnd\n",
            |ini| data.parse_from_ini(ini),
        )
        .expect("parse should succeed");
        let name = data.fx_list[BodyDamageType::Damaged as usize][0]
            .fx
            .as_deref()
            .expect("authored FX name should be stored");
        assert_eq!(name, "MissingTransitionFx_ParityTest_20260302");
        assert!(TheFXListStore::lookup_fx_list(name).is_none());
    }
}
