//! FirestormDynamicGeometryInfoUpdate - Rust conversion of C++ FirestormDynamicGeometryInfoUpdate
//!
//! Update module that adds firestorm effects (particle systems, scorch, damage)
//! to the dynamic geometry transition.
//! Author: Graham Smallwood, April 2002 (C++ version)
//! Rust conversion: 2025

use crate::common::EmissionVolumeType;
use crate::common::types::ParticleSystemManagerInterface;
use crate::common::{Coord3D, ObjectID};
use crate::damage::{DamageInfo, DamageInfoInput, DamageType, DeathType};
use crate::helpers::{
    TheFXList, TheGameClient, TheGameLogic, TheParticleSystemManager, ThePartitionManager,
    TheTerrainLogic,
};
use crate::modules::{
    BehaviorModuleInterface, UPDATE_SLEEP_NONE, UpdateModuleInterface, UpdateSleepTime,
};
use crate::object::Object as GameObject;
use crate::object::behavior::dynamic_geometry_info_update::DynamicGeometryInfoUpdateLogic;
use std::sync::{Arc, RwLock};

use generals_sim::helix_napalm::{FirestormVisualEffects, update_firestorm_visuals};
pub use generals_sim::helix_napalm::FIRESTORM_SYSTEMS as MAX_FIRESTORM_SYSTEMS;
pub use generals_sim::object::firestorm_dynamic_geometry_info_update::FirestormDynamicGeometryInfoUpdateModuleData;
pub const INVALID_PARTICLE_SYSTEM_ID: u32 = 0;

/// FirestormDynamicGeometryInfoUpdate - firestorm effects during geometry transition
pub struct FirestormDynamicGeometryInfoUpdate {
    object_id: ObjectID,
    module_data: game_engine::common::thing::module::ModuleDataHandle,
    pub logic: DynamicGeometryInfoUpdateLogic,

    particle_system_ids: [u32; MAX_FIRESTORM_SYSTEMS],
    effects_fired: bool,
    scorch_placed: bool,
    last_damage_frame: u32,
}

impl FirestormDynamicGeometryInfoUpdate {
    pub fn new_with_module_data(
        object: Arc<RwLock<GameObject>>,
        module_data: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let logic = {
            let guard = module_data.read();
            let data = guard.downcast_ref::<FirestormDynamicGeometryInfoUpdateModuleData>()
                .ok_or("Invalid module data")?;
            DynamicGeometryInfoUpdateLogic::new(&data.base)
        };

        Ok(Self {
            object_id: object
                .read()
                .ok()
                .map(|g| g.get_id())
                .unwrap_or(crate::common::INVALID_ID),
            logic,
            module_data,
            particle_system_ids: [INVALID_PARTICLE_SYSTEM_ID; MAX_FIRESTORM_SYSTEMS],
            effects_fired: false,
            scorch_placed: false,
            last_damage_frame: 0,
        })
    }

    /// C++ FirestormDynamicGeometryInfoUpdate::doDamageScan.
    fn do_damage_scan(&mut self, object: &GameObject) {
        let pos = *object.get_position();
        let radius = object.get_geometry_info().get_bounding_circle_radius();

        if radius <= 0.0 {
            return;
        }
        let (damage_amount, max_height_for_damage) = {
            let guard = self.module_data.read();
            let data = guard.downcast_ref::<FirestormDynamicGeometryInfoUpdateModuleData>()
                .expect("Invalid module data");
            (data.damage_amount, data.max_height_for_damage)
        };

        let damage_info = DamageInfo {
            input: DamageInfoInput {
                amount: damage_amount,
                damage_type: DamageType::Flame,
                death_type: DeathType::Burned,
                source_id: object.get_id(),
                ..Default::default()
            },
            ..Default::default()
        };

        if let Some(partition) = ThePartitionManager::get() {
            for id in partition.get_objects_in_range_boundary_2d(&pos, radius) {
                let Some(target_arc) = TheGameLogic::find_object_by_id(id) else {
                    continue;
                };
                let Ok(mut target) = target_arc.write() else {
                    continue;
                };

                if target.get_position().z > pos.z + max_height_for_damage {
                    continue;
                }

                let mut dmg = damage_info.clone();
                dmg.sync_from_input();
                let _ = target.attempt_damage(&mut dmg);
            }
        }
    }
}

// The Core module still runs through its original service adapters.
struct CoreFirestormVisuals {
    particles: Option<Arc<dyn ParticleSystemManagerInterface>>,
}

impl FirestormVisualEffects for CoreFirestormVisuals {
    fn ground_height(&self, position: Coord3D) -> f32 {
        TheTerrainLogic::get().map_or(0.0, |terrain| terrain.get_height_at(position.x, position.z))
    }

    fn spawn_particle(&mut self, name: &str, position: Coord3D) -> Option<u32> {
        let manager = self.particles.as_ref()?;
        let template = manager.find_template(name)?;
        let id = manager.create_particle_system(template)?;
        manager.set_particle_system_position(id, &Coord3D::new(position.x, position.z, position.y));
        Some(id)
    }

    fn play_fx(&mut self, name: &str, position: Coord3D) {
        if let Some(fx) = TheFXList::get() {
            fx.do_fx_at_position(name, &Coord3D::new(position.x, position.z, position.y));
        }
    }

    fn follow_radius(&mut self, id: u32, radius: f32) -> bool {
        let Some(manager) = self.particles.as_ref() else {
            return false;
        };
        if manager.find_particle_system(id).is_none() {
            return false;
        }
        match manager.get_particle_system_emission_volume_type(id).unwrap_or(EmissionVolumeType::Sphere) {
            EmissionVolumeType::Sphere | EmissionVolumeType::None => {
                manager.set_particle_system_emission_volume_sphere_radius(id, radius);
            }
            EmissionVolumeType::Cylinder => {
                manager.set_particle_system_emission_volume_cylinder_radius(id, radius);
            }
        }
        true
    }
}

impl UpdateModuleInterface for FirestormDynamicGeometryInfoUpdate {
    fn update_simple(&mut self) -> UpdateSleepTime {
        let obj_arc = match (if self.object_id == crate::common::INVALID_ID {
            None
        } else {
            crate::helpers::TheGameLogic::find_object_by_id(self.object_id)
                .or_else(|| crate::object::registry::OBJECT_REGISTRY.get_object(self.object_id))
        }) {
            Some(arc) => arc,
            None => return UPDATE_SLEEP_NONE,
        };

        let mut obj = match obj_arc.write() {
            Ok(guard) => guard,
            Err(_) => return UPDATE_SLEEP_NONE,
        };

        // Call base transition logic
        let res = self.logic.update_step(&mut obj);

        // Don't do firestorm stuff if still in initial delay
        if !self.logic.started {
            return res;
        }

        // Fired effects for the first time + emission-volume follow.
        let pos = *obj.get_position();
        let major_radius = obj.get_geometry_info().get_major_radius();
        let handle = self.module_data.clone();
        let guard = handle.read();
        let data = guard.downcast_ref::<FirestormDynamicGeometryInfoUpdateModuleData>()
            .expect("Invalid module data");
        update_firestorm_visuals(
            &data.visual,
            Coord3D::new(pos.x, pos.z, pos.y),
            major_radius,
            &mut self.particle_system_ids,
            &mut self.effects_fired,
            &mut CoreFirestormVisuals {
                particles: TheParticleSystemManager::get()
                    .and_then(TheParticleSystemManager::borrowed_manager),
            },
        );

        // Place scorch mark when reversed
        if self.logic.switched_directions && !self.scorch_placed {
            if let Some(client) = TheGameClient::get() {
                client.add_scorch(obj.get_position(), data.scorch_size, 0);
                // 0 = default scorch type
            }
            self.scorch_placed = true;
        }

        // Periodic damage scan
        let current_frame = TheGameLogic::get_frame();
        let damage_due = data.damage_due_since(current_frame, self.last_damage_frame);
        drop(guard);
        if damage_due
        {
            self.do_damage_scan(&obj);
            self.last_damage_frame = current_frame;
        }

        res
    }
}

impl BehaviorModuleInterface for FirestormDynamicGeometryInfoUpdate {
    fn get_module_name(&self) -> &'static str {
        "FirestormDynamicGeometryInfoUpdate"
    }

    fn get_update(&mut self) -> Option<&mut dyn UpdateModuleInterface> {
        Some(self)
    }
}


pub struct FirestormDynamicGeometryInfoUpdateFactory;
impl FirestormDynamicGeometryInfoUpdateFactory {
    pub fn create_behavior(
        thing: Arc<RwLock<GameObject>>,
        module_data: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Result<Box<dyn BehaviorModuleInterface>, Box<dyn std::error::Error + Send + Sync>> {
        Ok(Box::new(FirestormDynamicGeometryInfoUpdate::new_with_module_data(
            thing,
            module_data,
        )?))
    }
}

#[cfg(test)]
mod receiving_parser_tests {
    use super::*;
    use game_engine::common::ini::INI;

    #[test]
    fn firestorm_parses_mixed_original_base_and_leaf_fields_in_one_body() {
        let mut data = FirestormDynamicGeometryInfoUpdateModuleData::default();
        let mut ini = INI::new();
        ini.with_inline_source("ScorchSize = 50\nInitialHeight = 8\nParticleSystem16 = ActualFire\nInitialDelay = 1500ms\nDamageAmount = 4\nTransitionTime = 2000ms\nDelayBetweenDamageFrames = 50ms\nReverseAtTransitionTime = Yes\nEnd\n", |ini| data.parse_from_ini(ini)).unwrap();
        assert_eq!(data.base.initial_height, 8.0);
        assert_eq!(data.base.initial_delay, 45);
        assert_eq!(data.base.transition_time, 60);
        assert!(data.base.reverse_at_transition_time);
        assert_eq!(data.scorch_size, 50.0);
        assert_eq!(data.damage_amount, 4.0);
        assert_eq!(data.visual.particle_systems[15].as_deref(), Some("ActualFire"));
        assert_eq!(
            data.delay_between_damage_frames, 1.5,
            "CPP parseDurationReal preserves fractional logic frames"
        );
        assert_eq!(data.max_height_for_damage, 20.0);
        assert!(
            ini.with_inline_source(
                "InitialHeight = 1\nScorchSize = 2\nUnknownFirestormField = 3\nEnd\n",
                |ini| data.parse_from_ini(ini)
            )
            .is_err()
        );
    }

    #[test]
    fn firestorm_damage_guard_uses_original_real_interval_and_unsigned_frame_delta() {
        let data = FirestormDynamicGeometryInfoUpdateModuleData {
            delay_between_damage_frames: 1.5,
            ..Default::default()
        };
        assert!(!data.damage_due_since(10, 10));
        assert!(!data.damage_due_since(11, 10));
        assert!(data.damage_due_since(12, 10));
        assert!(!data.damage_due_since(0, u32::MAX));
        assert!(data.damage_due_since(1, u32::MAX));
    }
}
