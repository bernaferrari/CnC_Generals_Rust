//! NeutronMissileSlowDeathUpdate - Neutron missile superweapon slow death behavior
//! Port of C++ NeutronMissileSlowDeathBehavior (NeutronMissileSlowDeathUpdate.cpp)

use crate::common::{Bool, KindOf, ObjectID, Real, UnsignedInt};
use crate::damage::DamageInfo;
use crate::damage::{DamageType, DeathType};
use crate::helpers::{
    TheFXListStore, TheGameClient, TheGameLogic, ThePartitionManager, TheTerrainLogic,
};
use crate::modules::{
    BehaviorModuleInterface, SlowDeathBehaviorInterface, UpdateModuleInterface, UpdateSleepTime,
};
use crate::object::Object as GameObject;
use crate::object::behavior::slow_death_behavior::SlowDeathPhaseType;
use crate::object::behavior::topple_update::{TOPPLE_OPTIONS_NO_BOUNCE, TOPPLE_OPTIONS_NO_FX};
use crate::object::registry::OBJECT_REGISTRY;
use game_engine::common::ini::INI;
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::thing::module::{
    Module as EngineModule, ModuleData as EngineModuleData, NameKeyType, Object as ModuleObject,
    Thing as ModuleThing,
};
use log::warn;
use std::sync::{Arc, RwLock};

pub use generals_sim::object::slow_death_data::{
    BlastInfo, MAX_NEUTRON_BLASTS, NeutronMissileSlowDeathUpdateModuleData,
};

impl crate::common::types::ModuleData for NeutronMissileSlowDeathUpdateModuleData {}

/// Wave 396: host-only path has no dual-world factory objects.
#[inline]
fn dual_world_registry_unavailable() -> bool {
    crate::object::registry::OBJECT_REGISTRY.is_empty()
}

const SCORCH_1: i32 = 1;
const SLOW_DEATH_ACTIVATED: UnsignedInt = 1 << 0;

pub struct NeutronMissileSlowDeathUpdate {
    object_id: ObjectID,
    module_data: game_engine::common::thing::module::ModuleDataView<NeutronMissileSlowDeathUpdateModuleData>,
    activated: Bool,
    next_call_frame_and_phase: UnsignedInt,
    slow_death_sink_frame: UnsignedInt,
    slow_death_midpoint_frame: UnsignedInt,
    slow_death_destruction_frame: UnsignedInt,
    slow_death_accelerated_time_scale: Real,
    slow_death_flags: UnsignedInt,
    scorch_placed: Bool,
    activation_frame: UnsignedInt,
    completed_blasts: [Bool; MAX_NEUTRON_BLASTS],
    completed_scorch_blasts: [Bool; MAX_NEUTRON_BLASTS],
}

impl NeutronMissileSlowDeathUpdate {
    pub fn new(
        object: Arc<RwLock<GameObject>>,
        module_data: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        if !module_data.is::<NeutronMissileSlowDeathUpdateModuleData>() { return Err("Invalid module data".into()); }
        let module_data = game_engine::common::thing::module::ModuleDataView::new(module_data, |data| data.as_any().downcast_ref::<NeutronMissileSlowDeathUpdateModuleData>().expect("NeutronMissileSlowDeathUpdate module data type"));

        Ok(Self {
            object_id: object
                .read()
                .ok()
                .map(|g| g.get_id())
                .unwrap_or(crate::common::INVALID_ID),
            module_data,
            activated: false,
            next_call_frame_and_phase: 0,
            slow_death_sink_frame: 0,
            slow_death_midpoint_frame: 0,
            slow_death_destruction_frame: 0,
            slow_death_accelerated_time_scale: 1.0,
            slow_death_flags: 0,
            scorch_placed: false,
            activation_frame: 0,
            completed_blasts: [false; MAX_NEUTRON_BLASTS],
            completed_scorch_blasts: [false; MAX_NEUTRON_BLASTS],
        })
    }

    fn is_slow_death_activated(&self) -> bool {
        self.activated || (self.slow_death_flags & SLOW_DEATH_ACTIVATED) != 0
    }

    fn ensure_activation(&mut self, obj: &GameObject) {
        if self.activation_frame != 0 {
            return;
        }

        let mut pos = *obj.get_position();
        pos.z = TheTerrainLogic::get()
            .map(|terrain| terrain.get_ground_height(pos.x, pos.y, None))
            .unwrap_or(0.0);
        self.activation_frame = TheGameLogic::get_frame();

        let fx_name = self.module_data.read().fx_list.clone();
        if let Some(fx_name) = fx_name {
            if let Some(fx) = TheFXListStore::find_fx_list(&fx_name) {
                let _ = fx.do_fx_at_position(&pos);
            }
        }
    }

    fn do_blast(&mut self, blast_info: &BlastInfo, obj: &GameObject) {
        // Wave 396: empty dual-world → no-op.
        if dual_world_registry_unavailable() {
            return;
        }

        if blast_info.outer_radius <= 0.0 {
            return;
        }

        let Some(partition) = ThePartitionManager::get() else {
            return;
        };

        let missile_pos = *obj.get_position();
        let mut damage_info = DamageInfo::with_simple(
            blast_info.min_damage,
            obj.get_id(),
            DamageType::Explosion,
            DeathType::Exploded,
        );

        let candidates = partition.get_objects_in_range(&missile_pos, blast_info.outer_radius);
        for id in candidates {
            let scorch_size = self.module_data.read().scorch_size;
            let place_scorch = !self.scorch_placed;
            let did_scorch = OBJECT_REGISTRY.with_object_mut(id, |other| {
                let other_pos = *other.get_position();
                let force_vector = other_pos - missile_pos;

                if let Some(module) = other.find_update_module("ToppleUpdate") {
                    module.with_module(|module| {
                        if let Some(topple) = module.get_topple_control_interface() {
                            topple.apply_toppling_force(
                                force_vector.x,
                                force_vector.y,
                                force_vector.z,
                                blast_info.topple_speed,
                                TOPPLE_OPTIONS_NO_BOUNCE | TOPPLE_OPTIONS_NO_FX,
                            );
                        }
                    });
                }

                let dist = force_vector.length();
                let amount = if dist <= blast_info.inner_radius {
                    blast_info.max_damage
                } else {
                    let denom =
                        (blast_info.outer_radius - blast_info.inner_radius + 0.01).max(0.01);
                    let percent =
                        (1.0 - ((dist - blast_info.inner_radius) / denom)).clamp(0.0, 1.0);
                    let mut scaled = blast_info.max_damage * percent;
                    if scaled < blast_info.min_damage {
                        scaled = blast_info.min_damage;
                    }
                    scaled
                };

                let mut scorched = false;
                if amount > 0.0 {
                    damage_info.input.amount = amount;
                    damage_info.sync_from_input();
                    let _ = other.attempt_damage(&mut damage_info);

                    if place_scorch {
                        if let Some(client) = TheGameClient::get() {
                            client.add_scorch(&missile_pos, scorch_size, SCORCH_1);
                            scorched = true;
                        }
                    }
                }
                scorched
            });
            if did_scorch == Some(true) {
                self.scorch_placed = true;
            }
        }
    }

    fn do_scorch_blast(&mut self, blast_info: &BlastInfo, obj: &GameObject) {
        // Wave 396: empty dual-world → no-op.
        if dual_world_registry_unavailable() {
            return;
        }

        if blast_info.outer_radius <= 0.0 {
            return;
        }

        let Some(partition) = ThePartitionManager::get() else {
            return;
        };

        let missile_pos = *obj.get_position();
        let candidates = partition.get_objects_in_range(&missile_pos, blast_info.outer_radius);
        for id in candidates {
            let _ = OBJECT_REGISTRY.with_object_mut(id, |other| {
                other.set_model_condition_state(crate::common::ModelConditionFlags::BURNED);

                if other.is_kind_of(KindOf::Shrubbery) {
                    if let Some(drawable) = other.get_drawable() {
                        if let Ok(mut draw_guard) = drawable.write() {
                            draw_guard.set_shadows_enabled(false);
                        }
                    }
                }
            });
        }
    }
}

impl UpdateModuleInterface for NeutronMissileSlowDeathUpdate {
    fn update_simple(&mut self) -> UpdateSleepTime {
        // Wave 396: empty dual-world → Forever.
        if dual_world_registry_unavailable() {
            return UpdateSleepTime::Forever;
        }

        if !self.is_slow_death_activated() {
            return UpdateSleepTime::None;
        }

        let Some(object_arc) = (if self.object_id == crate::common::INVALID_ID {
            None
        } else {
            crate::helpers::TheGameLogic::find_object_by_id(self.object_id)
                .or_else(|| crate::object::registry::OBJECT_REGISTRY.get_object(self.object_id))
        }) else {
            return UpdateSleepTime::Forever;
        };
        let Ok(obj) = object_arc.read() else {
            return UpdateSleepTime::None;
        };

        self.ensure_activation(&obj);

        let curr_frame = TheGameLogic::get_frame();
        let elapsed = (curr_frame - self.activation_frame) as Real;

        for i in 0..MAX_NEUTRON_BLASTS {
            let blast = self.module_data.read().blast_info[i];
            if !blast.enabled {
                continue;
            }

            if !self.completed_blasts[i] && elapsed > blast.delay {
                self.do_blast(&blast, &obj);
                self.completed_blasts[i] = true;
            }

            if !self.completed_scorch_blasts[i] && elapsed > blast.scorch_delay {
                self.do_scorch_blast(&blast, &obj);
                self.completed_scorch_blasts[i] = true;
            }
        }

        UpdateSleepTime::None
    }
}

impl SlowDeathBehaviorInterface for NeutronMissileSlowDeathUpdate {
    fn is_slow_death_active(&self) -> bool {
        self.is_slow_death_activated()
    }

    fn begin_slow_death(
        &mut self,
        _damage_info: &DamageInfo,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.activated = true;
        self.slow_death_flags |= SLOW_DEATH_ACTIVATED;
        self.activation_frame = 0;
        Ok(())
    }

    fn get_probability_modifier(&self, _damage_info: &DamageInfo) -> i32 {
        self.module_data.read().base.probability_modifier.max(1)
    }

    fn is_die_applicable(&self, _damage_info: &DamageInfo) -> bool {
        true
    }

    fn get_slow_death_phase(&self) -> u32 {
        if !self.is_slow_death_activated() {
            return SlowDeathPhaseType::Initial as u32;
        }

        let mut all_done = true;
        for i in 0..MAX_NEUTRON_BLASTS {
            if !self.module_data.read().blast_info[i].enabled {
                continue;
            }

            if !self.completed_blasts[i] || !self.completed_scorch_blasts[i] {
                all_done = false;
                break;
            }
        }

        if all_done {
            SlowDeathPhaseType::Final as u32
        } else {
            SlowDeathPhaseType::Midpoint as u32
        }
    }
}

impl BehaviorModuleInterface for NeutronMissileSlowDeathUpdate {
    fn get_module_name(&self) -> &'static str {
        "NeutronMissileSlowDeathBehavior"
    }

    fn get_update(&mut self) -> Option<&mut dyn UpdateModuleInterface> {
        Some(self)
    }

    fn get_slow_death_behavior_interface(&mut self) -> Option<&mut dyn SlowDeathBehaviorInterface> {
        Some(self)
    }
}


pub struct NeutronMissileSlowDeathUpdateFactory;
impl NeutronMissileSlowDeathUpdateFactory {
    pub fn create_behavior(
        thing: Arc<RwLock<GameObject>>,
        module_data: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Result<Box<dyn BehaviorModuleInterface>, Box<dyn std::error::Error + Send + Sync>> {
        Ok(Box::new(NeutronMissileSlowDeathUpdate::new(
            thing,
            module_data,
        )?))
    }
}

pub struct NeutronMissileSlowDeathUpdateModule {
    module_name_key: NameKeyType,
    module_data: game_engine::common::thing::module::ModuleDataHandle,
    behavior: NeutronMissileSlowDeathUpdate,
}

impl NeutronMissileSlowDeathUpdateModule {
    fn new(
        module_name: &str,
        module_data: game_engine::common::thing::module::ModuleDataHandle,
        behavior: NeutronMissileSlowDeathUpdate,
    ) -> Self {
        Self {
            module_name_key: NameKeyGenerator::name_to_key(module_name),
            module_data,
            behavior,
        }
    }
}


impl EngineModule for NeutronMissileSlowDeathUpdateModule {
    fn get_module_name_key(&self) -> NameKeyType {
        self.module_name_key
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_data.read().get_module_tag_name_key()
    }

    fn get_module_data(&self) -> game_engine::common::thing::module::ModuleDataRead<'_> {
        game_engine::common::thing::module::ModuleDataRead::shared(&self.module_data)
    }
}

pub fn neutron_missile_slow_death_data_factory(ini: Option<&mut INI>) -> Box<dyn EngineModuleData> {
    let mut data = NeutronMissileSlowDeathUpdateModuleData::default();
    if let Some(ini) = ini {
        if let Err(err) = data.parse_from_ini(ini) {
            warn!(
                "Failed to parse NeutronMissileSlowDeathBehavior data at line {}: {}",
                ini.get_line_num(),
                err
            );
        }
    }
    Box::new(data)
}

pub fn neutron_missile_slow_death_module_factory(
    thing: Arc<dyn ModuleThing>,
    module_data: game_engine::common::thing::module::ModuleDataHandle,
) -> Box<dyn EngineModule> {
    assert!(module_data.is::<NeutronMissileSlowDeathUpdateModuleData>(), "NeutronMissileSlowDeathUpdateModuleData expected");

    let object_id = thing
        .as_object()
        .map(ModuleObject::get_object_id)
        .unwrap_or(crate::common::INVALID_ID);
    let object = TheGameLogic::find_object_by_id(object_id)
        .expect("NeutronMissileSlowDeathBehavior requires an owning object");
    let behavior = NeutronMissileSlowDeathUpdate::new(object, module_data.clone())
        .expect("NeutronMissileSlowDeathBehavior failed to initialize");

    Box::new(NeutronMissileSlowDeathUpdateModule::new(
        "NeutronMissileSlowDeathBehavior",
        module_data,
        behavior,
    ))
}
