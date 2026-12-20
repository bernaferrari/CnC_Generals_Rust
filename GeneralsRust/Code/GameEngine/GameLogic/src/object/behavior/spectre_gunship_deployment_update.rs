//! SpectreGunshipDeploymentUpdate - Rust conversion of C++ SpectreGunshipDeploymentUpdate
//! Spawns and dispatches the Spectre gunship from the command center.

use crate::command_button::CommandButton;
use crate::common::science::ScienceType;
use crate::common::{
    AsciiString, Coord3D, DisabledMaskType, ObjectID, ObjectStatusTypes, UnsignedInt,
};
use crate::helpers::{TheGameLogic, TheTerrainLogic, TheThingFactory};
use crate::modules::{
    AIUpdateInterfaceExt, BehaviorModuleInterface, SpecialPowerCommandOptions,
    SpecialPowerModuleInterface, SpecialPowerUpdateInterface, UpdateModuleInterface,
    UpdateSleepTime,
};
use crate::object::Object as GameObject;
use crate::object::SpecialPowerTemplate;
use crate::object::special_power_module::Waypoint;
use crate::object::update::does_special_power_update_pass_science_test_for_object;
use crate::object_creation_list::nuggets::INVALID_ANGLE;
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::thing::module::{Module, ModuleData as EngineModuleData, NameKeyType};
pub use generals_sim::object::spectre_gunship_deployment_update::{
    GUNSHIP_CREATE_LOC_NAMES, GUNSHIP_CREATE_LOC_TYPES, GunshipCreateLocType,
    SpectreGunshipDeploymentUpdateModuleData,
};
use std::sync::{Arc, RwLock};

/// Wave 359: host-only path has no dual-world factory objects.
#[inline]
fn dual_world_registry_unavailable() -> bool {
    crate::object::registry::OBJECT_REGISTRY.is_empty()
}

pub struct SpectreGunshipDeploymentUpdate {
    object_id: ObjectID,
    module_data: game_engine::common::thing::module::ModuleDataHandle,
    next_call_frame_and_phase: UnsignedInt,
    initial_target_position: Coord3D,
    gunship_id: ObjectID,
}

impl SpectreGunshipDeploymentUpdate {

    pub fn new_with_module_data(
        object: Arc<RwLock<GameObject>>,
        module_data: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        if !module_data.is::<SpectreGunshipDeploymentUpdateModuleData>() {
            return Err("Invalid module data".into());
        }
        Ok(Self {
            object_id: object
                .read()
                .ok()
                .map(|g| g.get_id())
                .unwrap_or(crate::common::INVALID_ID),
            module_data,
            next_call_frame_and_phase: 0,
            initial_target_position: Coord3D::ZERO,
            gunship_id: crate::common::INVALID_ID,
        })
    }

    fn with_special_power_module<F, R>(&mut self, func: F) -> Option<R>
    where
        F: FnOnce(&mut dyn SpecialPowerModuleInterface) -> R,
    {
        let mut func = Some(func);
        let obj_arc = (if self.object_id == crate::common::INVALID_ID {
            None
        } else {
            crate::helpers::TheGameLogic::find_object_by_id(self.object_id)
                .or_else(|| crate::object::registry::OBJECT_REGISTRY.get_object(self.object_id))
        })?;
        let obj = obj_arc.read().ok()?;
        let data = self.module_data.read();
        let data = data.as_any().downcast_ref::<SpectreGunshipDeploymentUpdateModuleData>().expect("SpectreGunshipDeploymentUpdate module data");
        let template = data.special_power_template.as_ref()?;
        obj.with_special_power_module_mut_by_name(template.as_str(), |module| {
            let func = func.take().expect("special power callback already used");
            func(module)
        })
    }

    fn compute_creation_point(&self, source: Coord3D, target: Coord3D) -> Coord3D {
        let Some(terrain) = TheTerrainLogic::get() else {
            return source;
        };

        let data = self.module_data.read();
        let data = data.as_any().downcast_ref::<SpectreGunshipDeploymentUpdateModuleData>().expect("SpectreGunshipDeploymentUpdate module data");
        match data.create_loc {
            GunshipCreateLocType::CreateAtEdgeNearSource => {
                terrain.find_closest_edge_point(&source)
            }
            GunshipCreateLocType::CreateAtEdgeFarthestFromSource => {
                terrain.find_farthest_edge_point(&source)
            }
            GunshipCreateLocType::CreateAtEdgeNearTarget => {
                terrain.find_closest_edge_point(&target)
            }
            GunshipCreateLocType::CreateAtEdgeFarthestFromTarget => {
                terrain.find_farthest_edge_point(&target)
            }
        }
    }
}

impl UpdateModuleInterface for SpectreGunshipDeploymentUpdate {
    fn update(&mut self) -> Result<UpdateSleepTime, Box<dyn std::error::Error + Send + Sync>> {
        // Wave 359: empty dual-world → Ok(UpdateSleepTime::Forever).
        if dual_world_registry_unavailable() {
            return Ok(UpdateSleepTime::Forever);
        }

        let Some(obj_arc) = (if self.object_id == crate::common::INVALID_ID {
            None
        } else {
            crate::helpers::TheGameLogic::find_object_by_id(self.object_id)
                .or_else(|| crate::object::registry::OBJECT_REGISTRY.get_object(self.object_id))
        }) else {
            return Ok(UpdateSleepTime::None);
        };
        let Ok(obj) = obj_arc.read() else {
            return Ok(UpdateSleepTime::None);
        };

        if obj.test_status(ObjectStatusTypes::Sold)
            || obj.is_under_construction()
            || obj.is_effectively_dead()
        {
            return Ok(UpdateSleepTime::Forever);
        }

        Ok(UpdateSleepTime::None)
    }

    fn get_disabled_types_to_process(&self) -> DisabledMaskType {
        DisabledMaskType::DISABLED_SUBDUED
            | DisabledMaskType::DISABLED_UNDERPOWERED
            | DisabledMaskType::DISABLED_EMP
            | DisabledMaskType::DISABLED_HACKED
    }
}

impl SpecialPowerUpdateInterface for SpectreGunshipDeploymentUpdate {
    fn does_special_power_update_pass_science_test(&self) -> bool {
        // Wave 359: empty dual-world → false.
        if dual_world_registry_unavailable() {
            return false;
        }

        let Some(obj_arc) = (if self.object_id == crate::common::INVALID_ID {
            None
        } else {
            crate::helpers::TheGameLogic::find_object_by_id(self.object_id)
                .or_else(|| crate::object::registry::OBJECT_REGISTRY.get_object(self.object_id))
        }) else {
            return false;
        };
        let Ok(obj) = obj_arc.read() else {
            return false;
        };
        does_special_power_update_pass_science_test_for_object(
            &obj,
            self.get_extra_required_science(),
        )
    }

    fn get_extra_required_science(&self) -> ScienceType {
        self.module_data.read().as_any().downcast_ref::<SpectreGunshipDeploymentUpdateModuleData>().expect("SpectreGunshipDeploymentUpdate module data").extra_required_science
    }

    fn initiate_intent_to_do_special_power(
        &mut self,
        special_power_template: &SpecialPowerTemplate,
        _target_obj: Option<ObjectID>,
        target_pos: Option<&Coord3D>,
        _waypoint: Option<&Waypoint>,
        command_options: SpecialPowerCommandOptions,
    ) -> bool {
        // Wave 359: empty dual-world → false.
        if dual_world_registry_unavailable() {
            return false;
        }

        let matches_module = self
            .with_special_power_module(|module| module.is_module_for_power(special_power_template))
            .unwrap_or(false);
        if !matches_module {
            return false;
        }

        let Some(target_pos) = target_pos else {
            return false;
        };

        if !command_options.contains(SpecialPowerCommandOptions::COMMAND_FIRED_BY_SCRIPT) {
            self.initial_target_position = *target_pos;
        } else {
            let now = TheGameLogic::get_frame();
            let _ = self.with_special_power_module(|module| module.set_ready_frame(now));
            self.initial_target_position = *target_pos;
        }

        let Some(obj_arc) = (if self.object_id == crate::common::INVALID_ID {
            None
        } else {
            crate::helpers::TheGameLogic::find_object_by_id(self.object_id)
                .or_else(|| crate::object::registry::OBJECT_REGISTRY.get_object(self.object_id))
        }) else {
            return false;
        };
        let Ok(obj) = obj_arc.read() else {
            return false;
        };

        if TheGameLogic::find_object_by_id(self.gunship_id).is_some() {
            self.gunship_id = crate::common::INVALID_ID;
        }

        let (gunship_template, orbit_radius) = {
            let data = self.module_data.read();
            let data = data.as_any().downcast_ref::<SpectreGunshipDeploymentUpdateModuleData>().expect("SpectreGunshipDeploymentUpdate module data");
            (TheThingFactory::find_template(data.gunship_template_name.as_str()), data.gunship_orbit_radius)
        };
        let mut gunship_arc = None;
        if let (Some(gunship_template), Some(team)) = (
            gunship_template,
            obj.get_team(),
        ) {
            if let (Ok(team_guard), Ok(factory)) = (team.read(), TheThingFactory::get()) {
                if let Ok(new_gunship) = factory.new_object(gunship_template, &*team_guard) {
                    gunship_arc = Some(new_gunship);
                }
            }
        }

        if let Some(gunship_arc) = gunship_arc.as_ref() {
            if let Ok(mut gunship) = gunship_arc.write() {
                gunship.set_producer(Some(&*obj));
                let source_pos = *obj.get_position();
                let mut creation_coord = self.compute_creation_point(source_pos, *target_pos);
                let mut delta = self.initial_target_position - creation_coord;
                let dist = delta.length();
                if dist > 0.0 {
                    delta = delta.normalize() * (dist + orbit_radius);
                    creation_coord = self.initial_target_position - delta;
                }
                creation_coord.z = gunship
                    .get_ai_update_interface()
                    .and_then(|ai| ai.get_preferred_height())
                    .unwrap_or(0.0);
                let _ = gunship.set_position(&creation_coord);
                let orient = (self.initial_target_position.y - creation_coord.y)
                    .atan2(self.initial_target_position.x - creation_coord.x);
                let _ = gunship.set_orientation(orient);
            }

            self.gunship_id = gunship_arc
                .read()
                .map(|o| o.get_id())
                .unwrap_or(crate::common::INVALID_ID);

            if let Ok(gunship) = gunship_arc.write() {
                let _ = gunship.with_special_power_module_mut_by_name(
                    special_power_template.get_name(),
                    |sp| {
                        let loc = self.initial_target_position;
                        sp.mark_special_power_triggered(Some(&loc));
                        sp.do_special_power_at_location(&loc, INVALID_ANGLE, command_options);
                    },
                );
            }

            obj.with_controlling_player(|player| {
                if let Ok(gunship) = gunship_arc.read() {
                    let _ = TheGameLogic::select_object(
                        &*gunship,
                        true,
                        player.get_player_mask(),
                        true,
                    );
                }
            });
        } else {
            self.gunship_id = crate::common::INVALID_ID;
        }

        let location = self.initial_target_position;
        let _ = self.with_special_power_module(|module| {
            module.mark_special_power_triggered(Some(&location));
        });

        true
    }

    fn is_special_ability(&self) -> bool {
        false
    }

    fn is_special_power(&self) -> bool {
        true
    }

    fn is_active(&self) -> bool {
        false
    }

    fn get_command_option(&self) -> SpecialPowerCommandOptions {
        SpecialPowerCommandOptions::NONE
    }

    fn does_special_power_have_overridable_destination_active(&self) -> bool {
        false
    }

    fn does_special_power_have_overridable_destination(&self) -> bool {
        false
    }

    fn set_special_power_overridable_destination(&mut self, _location: &Coord3D) {}

    fn is_power_currently_in_use(&self, _command: Option<&CommandButton>) -> bool {
        false
    }

    fn update_special_power(
        &mut self,
        _frame_time: f32,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }

    fn is_power_ready(&self) -> bool {
        true
    }
}

impl BehaviorModuleInterface for SpectreGunshipDeploymentUpdate {
    fn get_module_name(&self) -> &'static str {
        "SpectreGunshipDeploymentUpdate"
    }

    fn get_update(&mut self) -> Option<&mut dyn UpdateModuleInterface> {
        Some(self)
    }

    fn get_special_power_update_interface(
        &mut self,
    ) -> Option<&mut dyn SpecialPowerUpdateInterface> {
        Some(self)
    }

    fn on_object_created(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        // Wave 359: empty dual-world → Ok(()).
        if dual_world_registry_unavailable() {
            return Ok(());
        }

        let Some(obj_arc) = (if self.object_id == crate::common::INVALID_ID {
            None
        } else {
            crate::helpers::TheGameLogic::find_object_by_id(self.object_id)
                .or_else(|| crate::object::registry::OBJECT_REGISTRY.get_object(self.object_id))
        }) else {
            return Ok(());
        };
        let obj = obj_arc.read().ok();
        if let Some(obj) = obj {
            let data = self.module_data.read();
            let data = data.as_any().downcast_ref::<SpectreGunshipDeploymentUpdateModuleData>().expect("SpectreGunshipDeploymentUpdate module data");
            if let Some(template) = &data.special_power_template {
                let _ = template;
            } else {
                return Err(format!(
                    "SpectreGunshipDeploymentUpdate missing SpecialPowerTemplate on object {}",
                    obj.get_template().get_name().as_str()
                )
                .into());
            }
        }
        Ok(())
    }
}


pub struct SpectreGunshipDeploymentUpdateFactory;

impl SpectreGunshipDeploymentUpdateFactory {
    pub fn create_behavior(
        thing: Arc<RwLock<GameObject>>,
        module_data: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Result<Box<dyn BehaviorModuleInterface>, Box<dyn std::error::Error + Send + Sync>> {
        Ok(Box::new(SpectreGunshipDeploymentUpdate::new_with_module_data(
            thing,
            module_data,
        )?))
    }
}

pub struct SpectreGunshipDeploymentUpdateModule {
    behavior: SpectreGunshipDeploymentUpdate,
    module_name_key: NameKeyType,
}

impl SpectreGunshipDeploymentUpdateModule {
    pub fn new(
        behavior: SpectreGunshipDeploymentUpdate,
        module_name: &AsciiString,
    ) -> Self {
        let module_name_key = NameKeyGenerator::name_to_key(module_name.as_str());
        Self {
            behavior,
            module_name_key,
        }
    }

    pub fn behavior_mut(&mut self) -> &mut SpectreGunshipDeploymentUpdate {
        &mut self.behavior
    }
}


impl Module for SpectreGunshipDeploymentUpdateModule {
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
        self.behavior.module_data.read().get_module_tag_name_key()
    }

    fn get_module_data(&self) -> game_engine::common::thing::module::ModuleDataRead<'_> {
        game_engine::common::thing::module::ModuleDataRead::shared(&self.behavior.module_data)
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

    /// Sleepy-update subset (disabled-state mask + phase hint); see
    /// `Module::get_sleepy_update_interface` for why this set is narrower than
    /// the full update interface.
    fn get_sleepy_update_interface(
        &mut self,
    ) -> Option<&mut dyn game_engine::common::thing::update_module::UpdateModuleInterface> {
        Some(self.behavior_mut())
    }
}
