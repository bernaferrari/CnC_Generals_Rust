//! Port of `GeneralsMD/Code/GameEngine/Source/GameLogic/Object/Behavior/BattleBusSlowDeathBehavior.cpp`.
//!
//! BattleBusSlowDeathBehavior – Rust conversion of the C++ BattleBusSlowDeathBehavior.
//!
//! The classic Battle Bus has a bespoke two-phase slow death: it can fake a death by
//! throwing itself into the air, damaging passengers, and eventually collapsing into
//! the genuine slow-death sequence. The full animation stack depends on the generic
//! SlowDeathBehavior implementation plus FX/OCL assets. Those systems are still under
//! active porting, so this module currently wires the data model, module-factory glue,
//! and high-level state machine while deferring the missing engine hooks until dependent systems land.

use log::warn;
use std::any::Any;
use std::sync::{Arc, RwLock};

use crate::common::{AsciiString, Bool, Coord3D, DisabledType, Int, ModelConditionFlags, ObjectID, Real, UnsignedInt};
use crate::damage::{DamageInfo, DamageType, DeathType};
use crate::helpers::{TheFXListStore, TheGameLogic, TheObjectCreationListStore};
use crate::modules::{
    BehaviorModuleInterface, ContainModuleInterfaceExt, DieModuleInterface,
    SlowDeathBehaviorInterface, UpdateModuleInterface, UpdateSleepTime,
};
use crate::object::behavior::slow_death_behavior::{SlowDeathBehavior, SlowDeathPhaseType};
use crate::object::die::DieMuxDataExt;
use crate::object::{
    INVALID_ID as OBJECT_INVALID_ID, Object as GameObject, registry::OBJECT_REGISTRY,
};
use game_engine::common::ini::INI;
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::thing::module::{
    Module as EngineModule, ModuleData as ThingModuleData, NameKeyType,
    Thing as ModuleThing,
};

use crate::effects::{FXList, ObjectCreationList};

pub use generals_sim::object::slow_death_data::BattleBusSlowDeathBehaviorModuleData;

/// Wave 414: host-only path has no dual-world factory objects.
#[inline]
fn dual_world_registry_unavailable() -> bool {
    crate::object::registry::OBJECT_REGISTRY.is_empty()
}


// -------------------------------------------------------------------------------------------------
// Behavior implementation
// -------------------------------------------------------------------------------------------------

const GROUND_CHECK_DELAY: UnsignedInt = 10;
const EMPTY_HULK_CHECK_DELAY: UnsignedInt = 15;

pub struct BattleBusSlowDeathBehavior {
    module_data: game_engine::common::thing::module::ModuleDataHandle,
    object_id: ObjectID,
    base_behavior: Option<SlowDeathBehavior>,
    last_damage_info: Option<DamageInfo>,
    is_real_death: Bool,
    is_in_first_death: Bool,
    ground_check_frame: UnsignedInt,
    penalty_death_frame: UnsignedInt,
}

impl BattleBusSlowDeathBehavior {
    fn construct_with_object(
        object_id: ObjectID,
        module_data: game_engine::common::thing::module::ModuleDataHandle,
        object: Option<Arc<RwLock<GameObject>>>,
    ) -> Self {
        Self {
            module_data,
            object_id,
            base_behavior: None,
            last_damage_info: None,
            is_real_death: false,
            is_in_first_death: false,
            ground_check_frame: 0,
            penalty_death_frame: 0,
        }
    }

    pub fn from_module_thing(
        thing: Arc<dyn ModuleThing>,
        module_data: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let module_object = thing
            .as_object()
            .ok_or_else(|| "BattleBusSlowDeathBehavior requires an owning object".to_string())?;

        let object_id = module_object.get_object_id();
        Ok(Self::construct_with_object(object_id, module_data, None))
    }

    fn get_object(
        &self,
    ) -> Result<Arc<RwLock<GameObject>>, Box<dyn std::error::Error + Send + Sync>> {
        // Wave 414: empty dual-world → Err.
        if dual_world_registry_unavailable() {
            return Err("BattleBusSlowDeathBehavior missing owning object id".into());
        }

        if self.object_id == OBJECT_INVALID_ID {
            return Err("BattleBusSlowDeathBehavior missing owning object id".into());
        }
        OBJECT_REGISTRY.get_object(self.object_id).ok_or_else(|| {
            format!(
                "BattleBusSlowDeathBehavior object {} not registered",
                self.object_id
            )
            .into()
        })
    }
    fn with_object<R>(&self, f: impl FnOnce(&GameObject) -> R) -> Option<R> {
        // Wave 414: empty dual-world → None.
        if dual_world_registry_unavailable() {
            return None;
        }

        if self.object_id == OBJECT_INVALID_ID {
            return None;
        }
        OBJECT_REGISTRY.with_object(self.object_id, f)
    }

    fn with_object_mut<R>(&self, f: impl FnOnce(&mut GameObject) -> R) -> Option<R> {
        // Wave 414: empty dual-world → None.
        if dual_world_registry_unavailable() {
            return None;
        }

        if self.object_id == OBJECT_INVALID_ID {
            return None;
        }
        OBJECT_REGISTRY.with_object_mut(self.object_id, f)
    }

    fn get_current_frame(&self) -> UnsignedInt {
        TheGameLogic::get_frame()
    }

    fn ensure_base_behavior(
        &mut self,
    ) -> Result<&mut SlowDeathBehavior, Box<dyn std::error::Error + Send + Sync>> {
        if self.base_behavior.is_none() {
            let view = game_engine::common::thing::module::ModuleDataView::new(
                self.module_data.clone(),
                |data| &data.downcast_ref::<BattleBusSlowDeathBehaviorModuleData>().expect("invalid battle bus module data").base,
            );
            let base = SlowDeathBehavior::new_with_object_id_and_view(self.object_id, view)?;
            self.base_behavior = Some(base);
        }

        Ok(self.base_behavior.as_mut().expect("base behavior set"))
    }

    fn begin_base_slow_death(
        &mut self,
        damage_info: &DamageInfo,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let base = self.ensure_base_behavior()?;
        base.begin_slow_death(damage_info)
    }

    fn execute_fx_at_object_id(
        &self,
        fx: &FXList,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        fx.do_fx_obj_ids(self.object_id, None, None)
    }

    fn execute_ocl_at_object_id(
        &self,
        ocl: &Arc<ObjectCreationList>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let position = self
            .with_object(|obj_guard| *obj_guard.get_position())
            .ok_or_else(|| {
                std::io::Error::other("BattleBusSlowDeathBehavior missing owning object")
            })?;
        ocl.create_at_position(&position, self.object_id)
    }

    fn damage_passengers(
        &self,
        damage_percent: Real,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        // C++ BattleBusSlowDeathBehavior: getContain()->processDamageToContained(percent)
        if dual_world_registry_unavailable() {
            return Ok(());
        }
        let _ = self.with_object(|obj_guard| {
            if let Some(contain) = obj_guard.get_contain() {
                contain.process_damage_to_contained(damage_percent);
            }
        });
        Ok(())
    }

    fn has_hit_ground(&self) -> Result<Bool, Box<dyn std::error::Error + Send + Sync>> {
        self.with_object(|obj_guard| !obj_guard.is_above_terrain())
            .ok_or_else(|| {
                std::io::Error::other("BattleBusSlowDeathBehavior missing owning object").into()
            })
    }

    fn finish_first_death(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let (fx_name, ocl_name) = {
            let guard = self.module_data.read();
            let data = guard.downcast_ref::<BattleBusSlowDeathBehaviorModuleData>().expect("invalid battle bus module data");
            (data.fx_hit_ground.clone(), data.ocl_hit_ground.clone())
        };
        if let Some(fx_name) = fx_name {
            if let Some(fx) = TheFXListStore::lookup_fx_list(&fx_name) {
                self.execute_fx_at_object_id(&fx)?;
            }
        }
        if let Some(ocl_name) = ocl_name {
            if let Some(ocl) = TheObjectCreationListStore::find_object_creation_list(&ocl_name) {
                self.execute_ocl_at_object_id(&ocl)?;
            }
        }

        self.is_in_first_death = false;

        let _ = self.with_object_mut(|obj_guard| {
            obj_guard.set_model_condition_state(ModelConditionFlags::SECOND_LIFE);
            obj_guard.set_disabled(DisabledType::Held);
        });

        let _ = self.with_object(|obj_guard| {
            if let Some(ai) = obj_guard.get_ai() {
                if let Ok(mut ai_guard) = ai.lock() {
                    let _ = ai_guard.ai_idle();
                }
            }
            if let Some(physics) = obj_guard.get_physics() {
                if let Ok(mut physics_guard) = physics.access() {
                    physics_guard.clear_acceleration();
                    physics_guard.scrub_velocity_2d(0.0);
                }
            }
        });

        Ok(())
    }
}

impl SlowDeathBehaviorInterface for BattleBusSlowDeathBehavior {
    fn is_slow_death_active(&self) -> bool {
        if self.is_in_first_death {
            return true;
        }

        self.base_behavior
            .as_ref()
            .map(|base| base.is_slow_death_active())
            .unwrap_or(false)
    }

    fn begin_slow_death(
        &mut self,
        damage_info: &DamageInfo,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let (fx_name, ocl_name, throw_force, percent_damage_to_passengers) = {
            let guard = self.module_data.read();
            let data = guard.downcast_ref::<BattleBusSlowDeathBehaviorModuleData>().expect("invalid battle bus module data");
            (
                data.fx_start_undeath.clone(),
                data.ocl_start_undeath.clone(),
                data.throw_force,
                data.percent_damage_to_passengers,
            )
        };
        self.last_damage_info = Some(damage_info.clone());

        if !self.is_real_death {
            // C++ lines 122-157: We can intercept and do our extra slow death
            self.is_in_first_death = true;
            self.ground_check_frame = self.get_current_frame() + GROUND_CHECK_DELAY;
            self.penalty_death_frame = 0;

            // C++ lines 128-130: First do the special effects
            if let Some(fx_name) = fx_name {
                if let Some(fx) = TheFXListStore::lookup_fx_list(&fx_name) {
                    self.execute_fx_at_object_id(&fx)?;
                }
            }
            if let Some(ocl_name) = ocl_name {
                if let Some(ocl) = TheObjectCreationListStore::find_object_creation_list(&ocl_name) {
                    self.execute_ocl_at_object_id(&ocl)?;
                }
            }

            // C++ lines 132-151: AI idle + physics throw
            let _ = self.with_object(|obj_guard| {
                if let Some(ai) = obj_guard.get_ai() {
                    if let Ok(mut ai_guard) = ai.lock() {
                        let _ = ai_guard.ai_idle();
                    }
                }
                if let Some(physics) = obj_guard.get_physics() {
                    if let Ok(mut physics_guard) = physics.access() {
                        physics_guard.clear_acceleration();
                        physics_guard.scrub_velocity_2d(0.0);
                        let throw_velocity = Coord3D::new(0.0, 0.0, throw_force);
                        physics_guard.apply_shock(&throw_velocity);
                        physics_guard.apply_random_rotation();
                    }
                }
            });

            // C++ lines 153-155: Hit those inside for some damage
            if percent_damage_to_passengers > 0.0 {
                self.damage_passengers(percent_damage_to_passengers)?;
            }

            let now = TheGameLogic::get_frame();
            if let Some(object) = TheGameLogic::find_object_by_id(self.object_id)
                .or_else(|| crate::object::registry::OBJECT_REGISTRY.get_object(self.object_id))
            {
                if let Ok(guard) = object.read() {
                    guard.reschedule_installed_update(&self.module_data, now.saturating_add(1));
                }
            }
        } else {
            // C++ lines 159-163: If a real death, delegate to base SlowDeathBehavior
            self.is_in_first_death = false;
            self.begin_base_slow_death(damage_info)?;
        }

        Ok(())
    }

    fn get_probability_modifier(&self, damage_info: &DamageInfo) -> Int {
        let guard = self.module_data.read();
        let data = guard.downcast_ref::<BattleBusSlowDeathBehaviorModuleData>().expect("invalid battle bus module data");
        let overkill_damage =
            damage_info.output.actual_damage_dealt - damage_info.output.actual_damage_clipped;
        let Some(max_health) = self.with_object(|obj_read| {
            if let Some(body_arc) = obj_read.get_body_module() {
                if let Ok(body_guard) = body_arc.lock() {
                    body_guard.get_max_health()
                } else {
                    1.0
                }
            } else {
                1.0
            }
        }) else {
            return data.base.probability_modifier;
        };

        let overkill_percent = if max_health > 0.0 {
            overkill_damage / max_health
        } else {
            0.0
        };
        let overkill_modifier =
            (overkill_percent * data.base.modifier_bonus_per_overkill_percent) as Int;

        (data.base.probability_modifier + overkill_modifier).max(1)
    }

    fn is_die_applicable(&self, damage_info: &DamageInfo) -> bool {
        let guard = self.module_data.read();
        let data = guard.downcast_ref::<BattleBusSlowDeathBehaviorModuleData>().expect("invalid battle bus module data");
        self.with_object(|obj_read| {
            data
                .base
                .die_mux_data
                .is_die_applicable(obj_read, damage_info)
        })
        .unwrap_or(false)
    }

    fn get_slow_death_phase(&self) -> u32 {
        if self.is_in_first_death {
            return SlowDeathPhaseType::Initial as u32;
        }

        if self.is_real_death {
            if let Some(base) = self.base_behavior.as_ref() {
                return base.get_slow_death_phase();
            }
        }

        SlowDeathPhaseType::Final as u32
    }
}

impl BattleBusSlowDeathBehavior {
    fn current_contain_count(
        &self,
    ) -> Result<Option<usize>, Box<dyn std::error::Error + Send + Sync>> {
        let Some(count) = self.with_object(|obj_guard| {
            obj_guard.get_contain().and_then(|contain| {
                contain
                    .lock()
                    .ok()
                    .map(|contain_guard| contain_guard.get_contained_count())
            })
        }) else {
            return Err(
                std::io::Error::other("BattleBusSlowDeathBehavior missing owning object").into(),
            );
        };
        Ok(count)
    }
}

// -------------------------------------------------------------------------------------------------
// Update / module plumbing
// -------------------------------------------------------------------------------------------------

impl UpdateModuleInterface for BattleBusSlowDeathBehavior {
    fn update(&mut self) -> Result<UpdateSleepTime, Box<dyn std::error::Error + Send + Sync>> {
        let empty_hulk_destruction_delay = {
            let guard = self.module_data.read();
            guard.downcast_ref::<BattleBusSlowDeathBehaviorModuleData>().expect("invalid battle bus module data").empty_hulk_destruction_delay
        };
        let now = self.get_current_frame();

        if self.is_in_first_death {
            if now > self.ground_check_frame && self.has_hit_ground()? {
                self.finish_first_death()?;
                if empty_hulk_destruction_delay == 0 {
                    return Ok(crate::modules::UPDATE_SLEEP_FOREVER);
                }
                return Ok(UpdateSleepTime::None);
            }
            return Ok(UpdateSleepTime::None);
        }

        if self.is_real_death {
            let base = self.ensure_base_behavior()?;
            return UpdateModuleInterface::update(base);
        }

        let Some(contain_count) = self.current_contain_count()? else {
            return Ok(crate::modules::UPDATE_SLEEP_FOREVER);
        };

        if self.penalty_death_frame != 0 {
            if contain_count > 0 {
                self.penalty_death_frame = 0;
                return Ok(UpdateSleepTime::Frames(EMPTY_HULK_CHECK_DELAY));
            }
            if now > self.penalty_death_frame {
                let _ = self.with_object_mut(|obj_guard| {
                    obj_guard.kill(Some(DamageType::Penalty), Some(DeathType::Extra4));
                });
                return Ok(crate::modules::UPDATE_SLEEP_FOREVER);
            }
            return Ok(UpdateSleepTime::Frames(EMPTY_HULK_CHECK_DELAY));
        }

        if contain_count == 0 {
            self.penalty_death_frame = now + empty_hulk_destruction_delay;
        }

        Ok(UpdateSleepTime::Frames(EMPTY_HULK_CHECK_DELAY))
    }
}

impl BehaviorModuleInterface for BattleBusSlowDeathBehavior {
    fn get_update(&mut self) -> Option<&mut dyn UpdateModuleInterface> {
        Some(self)
    }

    fn get_slow_death_behavior_interface(&mut self) -> Option<&mut dyn SlowDeathBehaviorInterface> {
        Some(self)
    }

    fn get_die(&mut self) -> Option<&mut dyn DieModuleInterface> {
        Some(self)
    }
}


impl DieModuleInterface for BattleBusSlowDeathBehavior {
    fn on_die(
        &mut self,
        damage_info: &DamageInfo,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.is_real_death = true;
        self.is_in_first_death = false;
        let base = self.ensure_base_behavior()?;
        DieModuleInterface::on_die(base, damage_info)
    }
}

// -------------------------------------------------------------------------------------------------
// Module wrapper
// -------------------------------------------------------------------------------------------------

pub struct BattleBusSlowDeathBehaviorModule {
    behavior: BattleBusSlowDeathBehavior,
    module_name_key: NameKeyType,
    module_data: game_engine::common::thing::module::ModuleDataHandle,
}

impl BattleBusSlowDeathBehaviorModule {
    pub fn new(
        behavior: BattleBusSlowDeathBehavior,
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

    pub fn behavior_mut(&mut self) -> &mut BattleBusSlowDeathBehavior {
        &mut self.behavior
    }
}


impl EngineModule for BattleBusSlowDeathBehaviorModule {
    fn get_module_name_key(&self) -> NameKeyType {
        self.module_name_key
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_data.read().get_module_tag_name_key()
    }

    fn get_module_data(&self) -> game_engine::common::thing::module::ModuleDataRead<'_> {
            game_engine::common::thing::module::ModuleDataRead::shared(&self.module_data)
        }

    fn on_object_created(&mut self) {}

    fn on_delete(&mut self) {}

    /// C++ `UpdateModule : Module` interface query
    /// (`Module::DynamicInterfaceCast(ModuleInterfaceType::UPDATE)`): forwards
    /// to the wrapped behavior's per-frame hooks. Replaces the former
    /// `as_any().downcast_mut::<Self>()` branch in `ModuleUpdateProxy`.
    fn get_update_module_interface(
        &mut self,
    ) -> Option<&mut dyn game_engine::common::thing::update_module::UpdateModuleInterface> {
        Some(self.behavior_mut())
    }

    /// Sleepy-update subset (disabled-state mask + phase hint); see
    /// `Module::get_sleepy_update_interface` for why this set is narrower than
    /// the full update interface.
    fn get_sleepy_update_interface(
        &mut self,
    ) -> Option<&mut dyn game_engine::common::thing::update_module::UpdateModuleInterface> {
        Some(self.behavior_mut())
    }
}

// -------------------------------------------------------------------------------------------------
// Factory helpers
// -------------------------------------------------------------------------------------------------

pub fn battle_bus_slow_death_data_factory(ini: Option<&mut INI>) -> Box<dyn ThingModuleData> {
    let mut data = BattleBusSlowDeathBehaviorModuleData::default();

    if let Some(ini) = ini {
        if let Err(err) = data.parse_from_ini(ini) {
            warn!(
                "Failed to parse BattleBusSlowDeathBehavior data at line {}: {}",
                ini.get_line_num(),
                err
            );
        }
    }

    Box::new(data)
}

pub fn battle_bus_slow_death_module_factory(
    thing: Arc<dyn ModuleThing>,
    module_data: game_engine::common::thing::module::ModuleDataHandle,
) -> Box<dyn EngineModule> {
    assert!(module_data.is::<BattleBusSlowDeathBehaviorModuleData>());
    let behavior = BattleBusSlowDeathBehavior::from_module_thing(thing, module_data.clone())
        .expect("BattleBusSlowDeathBehavior requires an owning object");

    let module_name = AsciiString::from("BattleBusSlowDeathBehavior");
    Box::new(BattleBusSlowDeathBehaviorModule::new(
        behavior,
        &module_name,
        module_data,
    ))
}

// -------------------------------------------------------------------------------------------------
// Basic smoke test (module override wiring)
// -------------------------------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use game_engine::common::thing::module::Object as ModuleObject;
    use generals_sim::object::slow_death_data::{
        parse_battle_bus_base_probability_modifier, parse_battle_bus_fx_ref,
    };

    #[derive(Debug, Clone)]
    struct StubThing;

    impl ModuleObject for StubThing {
        fn get_object_id(&self) -> ObjectID {
            0
        }

        fn upgrade_handle(&self) -> Option<Arc<RwLock<dyn ModuleObject>>> {
            None
        }
    }

    impl ModuleThing for StubThing {
        fn as_object(&self) -> Option<&dyn ModuleObject> {
            Some(self)
        }

        fn as_drawable(&self) -> Option<&dyn game_engine::common::thing::module::Drawable> {
            None
        }
    }

    #[test]
    fn data_factory_produces_defaults() {
        let data = battle_bus_slow_death_data_factory(None);
        let typed = data
            .as_ref()
            .downcast_ref::<BattleBusSlowDeathBehaviorModuleData>()
            .expect("battle bus slow death data");
        assert_eq!(typed.throw_force, 1.0);
        assert!(typed.fx_start_undeath.is_none());
    }

    #[test]
    fn cloned_data_keeps_inherited_fields_independently_parseable() {
        let original = BattleBusSlowDeathBehaviorModuleData::default();
        let mut fork = original.clone();
        parse_battle_bus_base_probability_modifier(&mut INI::new(), &mut fork, &["42"])
            .expect("parse inherited field in cloned data");
        assert_eq!(original.base.probability_modifier, 10);
        assert_eq!(fork.base.probability_modifier, 42);
    }

    #[test]
    fn module_factory_downcasts_data() {
        let data = game_engine::common::thing::module::ModuleDataHandle::new(BattleBusSlowDeathBehaviorModuleData::default());
        let thing: Arc<dyn ModuleThing> = Arc::new(StubThing);
        let module = battle_bus_slow_death_module_factory(thing, data);
        assert!(
            module
                .get_module_data()
                .as_any()
                .downcast_ref::<BattleBusSlowDeathBehaviorModuleData>()
                .is_some()
        );
    }

    #[test]
    fn parse_fx_ref_keeps_missing_reference_none() {
        let mut ini = INI::new();
        let mut data = BattleBusSlowDeathBehaviorModuleData::default();
        parse_battle_bus_fx_ref(
            &mut ini,
            &mut data,
            &["MissingBattleBusFx_ParityTest_20260302"],
            |d, fx| d.fx_hit_ground = fx,
        )
        .expect("parse should succeed");
        assert!(data.fx_hit_ground.is_none());
    }

    #[test]
    fn parse_duration_frames_matches_cpp_scan_unsigned_int() {
        assert_eq!(
            INI::parse_duration_unsigned_int("1500ms").expect("duration"),
            45
        );
        // C++ INI::parseDurationUnsignedInt (INI.cpp:1693-1697) uses scanUnsignedInt ("%u"):
        // "1.5s" scans 1 ms -> ceil(1 * 30 / 1000) == 1 frame.
        assert_eq!(
            INI::parse_duration_unsigned_int("1.5s").expect("duration"),
            1
        );
    }
}
