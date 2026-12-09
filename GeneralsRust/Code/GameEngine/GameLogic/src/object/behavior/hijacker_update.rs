//! HijackerUpdate - Rust conversion of C++ HijackerUpdate
//!
//! Allows hijacker to stay with hijacked vehicle until it dies.
//! Author: Mark Lorenzen, July 2002 (C++ version)
//! Rust conversion: 2025

use crate::common::xfer::XferExt;
use crate::common::{
    Bool, CommandSourceType, Coord3D, ModuleData, ObjectID, ObjectStatusMaskType, UnsignedInt,
};
use crate::helpers::TheGameLogic;
use crate::modules::{
    AIUpdateInterfaceExt, BehaviorModuleInterface, UpdateModuleInterface, UpdateSleepTime,
};
use crate::object::behavior::behavior_module::{BehaviorModuleData, xfer_update_module_base_state};
use crate::object::registry::OBJECT_REGISTRY;
use crate::object::{INVALID_ID as OBJECT_INVALID_ID, Object as GameObject};
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::system::{Snapshotable, Xfer, XferVersion};
use game_engine::common::thing::module::HijackerControlInterface;
use std::sync::{Arc, RwLock, Weak};

/// Wave 288: host-only path has no dual-world factory objects.
#[inline]
fn dual_world_registry_unavailable() -> bool {
    OBJECT_REGISTRY.is_empty()
}

#[derive(Clone, Debug)]
pub struct HijackerUpdateModuleData {
    pub base: BehaviorModuleData,
    pub attach_to_bone: String,
    pub parachute_name: String,
}

impl Default for HijackerUpdateModuleData {
    fn default() -> Self {
        Self {
            base: BehaviorModuleData::default(),
            attach_to_bone: String::new(),
            parachute_name: String::new(),
        }
    }
}

crate::impl_behavior_module_data_via_base!(HijackerUpdateModuleData, base);

impl HijackerUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, HIJACKER_UPDATE_FIELDS)
    }
}

fn parse_attach_to_target_bone(
    _ini: &mut INI,
    data: &mut HijackerUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens
        .iter()
        .copied()
        .find(|token| *token != "=")
        .ok_or(INIError::InvalidData)?;
    data.attach_to_bone = token.to_string();
    Ok(())
}

fn parse_parachute_name(
    _ini: &mut INI,
    data: &mut HijackerUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens
        .iter()
        .copied()
        .find(|token| *token != "=")
        .ok_or(INIError::InvalidData)?;
    data.parachute_name = token.to_string();
    Ok(())
}

const HIJACKER_UPDATE_FIELDS: &[FieldParse<HijackerUpdateModuleData>] = &[
    FieldParse {
        token: "AttachToTargetBone",
        parse: parse_attach_to_target_bone,
    },
    FieldParse {
        token: "ParachuteName",
        parse: parse_parachute_name,
    },
];

pub struct HijackerUpdate {
    object_id: ObjectID,
    #[allow(dead_code)]
    module_data: game_engine::common::thing::module::ModuleDataHandle,
    /// UpdateModule scheduler state serialized by the C++ base class.
    next_call_frame_and_phase: UnsignedInt,
    target_id: ObjectID,
    eject_pos: Coord3D,
    update: Bool,
    is_in_vehicle: Bool,
    was_target_airborne: Bool,
}

impl HijackerUpdate {
    pub fn new_with_module_data(
        object: Arc<RwLock<GameObject>>,
        module_data: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        if !module_data.is::<HijackerUpdateModuleData>() {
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
            target_id: OBJECT_INVALID_ID,
            eject_pos: Coord3D {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            update: false,
            is_in_vehicle: false,
            was_target_airborne: false,
        })
    }

    pub fn set_target_object(&mut self, target_id: ObjectID) {
        self.target_id = target_id;
    }

    pub fn get_target_object(&self) -> ObjectID {
        self.target_id
    }

    pub fn set_update(&mut self, update: Bool) {
        self.update = update;
    }

    pub fn set_is_in_vehicle(&mut self, is_in_vehicle: Bool) {
        self.is_in_vehicle = is_in_vehicle;
    }
}

impl UpdateModuleInterface for HijackerUpdate {
    fn update_simple(&mut self) -> UpdateSleepTime {
        // Wave 288: empty dual-world → no factory object walks.
        if dual_world_registry_unavailable() {
            return UpdateSleepTime::None;
        }

        if !self.update {
            return UpdateSleepTime::None;
        }

        if self.is_in_vehicle {
            if let Some(target_arc) = TheGameLogic::find_object_by_id(self.target_id) {
                if let Ok(target_guard) = target_arc.read() {
                    let target_pos = *target_guard.get_position();
                    let target_has_tracker =
                        target_guard.with_experience_tracker(|_| ()).is_some();
                    let target_level = target_guard.get_veterancy_level();
                    self.was_target_airborne = target_guard.is_significantly_above_terrain();
                    self.eject_pos = target_pos;
                    // Release the target read guard before any write phase below:
                    // the veterancy merge takes `target_arc.write()`, and re-entrant
                    // locking on the same RwLock would deadlock.
                    drop(target_guard);
                    if let Some(hijacker_arc) = (if self.object_id == crate::common::INVALID_ID {
                        None
                    } else {
                        crate::helpers::TheGameLogic::find_object_by_id(self.object_id).or_else(
                            || crate::object::registry::OBJECT_REGISTRY.get_object(self.object_id),
                        )
                    }) {
                        if let Ok(mut hijacker_guard) = hijacker_arc.write() {
                            let hijacker_has_tracker =
                                hijacker_guard.with_experience_tracker(|_| ()).is_some();
                            let hijacker_level = hijacker_guard.get_veterancy_level();
                            let _ = hijacker_guard.set_position(&target_pos);
                            drop(hijacker_guard);

                            if target_has_tracker && hijacker_has_tracker {
                                let highest_level = target_level.max(hijacker_level);
                                // C++ HijackerUpdate.cpp:74-77 sets BOTH trackers to the
                                // highest level via `setVeterancyLevel(highestLevel)`
                                // (ExperienceTracker.h:30 default `provideFeedback = TRUE`),
                                // and the C++ tracker fires Object::onVeterancyLevelChanged
                                // itself (ExperienceTracker.cpp:82-95) — weapon-set swap,
                                // body notify, promotion anim + sound included.
                                if Arc::ptr_eq(&target_arc, &hijacker_arc) {
                                    if let Ok(mut target_guard) = target_arc.write() {
                                        target_guard.set_veterancy_level_with_side_effects(
                                            highest_level,
                                            true,
                                        );
                                    }
                                } else {
                                    if let Ok(mut hijacker_guard) = hijacker_arc.write() {
                                        hijacker_guard.set_veterancy_level_with_side_effects(
                                            highest_level,
                                            true,
                                        );
                                    }
                                    if let Ok(mut target_guard) = target_arc.write() {
                                        target_guard.set_veterancy_level_with_side_effects(
                                            highest_level,
                                            true,
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
            } else {
                if let Some(hijacker_arc) = (if self.object_id == crate::common::INVALID_ID {
                    None
                } else {
                    crate::helpers::TheGameLogic::find_object_by_id(self.object_id).or_else(|| {
                        crate::object::registry::OBJECT_REGISTRY.get_object(self.object_id)
                    })
                }) {
                    if let Ok(hijacker_guard) = hijacker_arc.read() {
                        if let Some(container_id) = hijacker_guard.get_container_id() {
                            let _ = crate::object::registry::OBJECT_REGISTRY.with_object(
                                container_id,
                                |container_guard| {
                                    if let Some(contain_arc) = container_guard.get_contain() {
                                        if let Ok(mut contain_guard) = contain_arc.lock() {
                                            let _ = contain_guard
                                                .release_object(hijacker_guard.get_id());
                                        }
                                    }
                                },
                            );
                        }
                    }
                    if let Ok(mut hijacker_guard) = hijacker_arc.write() {
                        let _ = hijacker_guard.set_position(&self.eject_pos);
                        if let Some(drawable) = hijacker_guard.get_drawable() {
                            if let Ok(mut drawable_guard) = drawable.write() {
                                let _ = drawable_guard.set_drawable_hidden(false);
                            }
                        }
                        hijacker_guard.set_status(
                            ObjectStatusMaskType::NO_COLLISIONS
                                | ObjectStatusMaskType::MASKED
                                | ObjectStatusMaskType::UNSELECTABLE,
                            false,
                        );
                        hijacker_guard.handle_partition_cell_maintenance();
                        let ai = hijacker_guard.get_ai();
                        drop(hijacker_guard);

                        if let Some(ai) = ai {
                            ai.ai_idle(CommandSourceType::FromAi);
                        }

                        // C++ HijackerUpdate.cpp:104-122: when the hijacked
                        // vehicle died significantly above terrain, spawn the
                        // authored ParachuteName container at m_ejectPos and
                        // place the hijacker inside it.
                        if self.was_target_airborne {
                            let parachute_name = self
                                .module_data
                                .read()
                                .as_any()
                                .downcast_ref::<HijackerUpdateModuleData>()
                                .map(|data| data.parachute_name.clone())
                                .unwrap_or_default();
                            if !parachute_name.is_empty() {
                                if let (Some(put_in_container_tmpl), Ok(factory)) = (
                                    crate::helpers::TheThingFactory::find_template(&parachute_name),
                                    crate::helpers::TheThingFactory::get(),
                                ) {
                                    let team = hijacker_arc.read().ok().and_then(|g| g.get_team());
                                    let container_res = match team {
                                        Some(team_arc) => factory.new_object_with_team_handle(
                                            put_in_container_tmpl,
                                            team_arc,
                                        ),
                                        None => factory.new_object_optional_team(
                                            put_in_container_tmpl,
                                            None,
                                        ),
                                    };
                                    if let Ok(container) = container_res {
                                        if let Ok(mut container_guard) = container.write() {
                                            let _ = container_guard.set_position(&self.eject_pos);
                                        }
                                        let contain_arc = container
                                            .read()
                                            .ok()
                                            .and_then(|g| g.get_contain());
                                        if let Some(contain_arc) = contain_arc {
                                            if let Ok(mut contain_guard) = contain_arc.lock() {
                                                let (valid, hijacker_id) = hijacker_arc
                                                    .read()
                                                    .ok()
                                                    .map(|g| {
                                                        (
                                                            contain_guard
                                                                .is_valid_container_for(&*g, true),
                                                            g.get_id(),
                                                        )
                                                    })
                                                    .unwrap_or((false, OBJECT_INVALID_ID));
                                                if valid && hijacker_id != OBJECT_INVALID_ID {
                                                    let _ = contain_guard
                                                        .contain_object(hijacker_id);
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                self.target_id = OBJECT_INVALID_ID;
                self.is_in_vehicle = false;
                self.update = false;
                self.was_target_airborne = false;
                return UpdateSleepTime::None;
            }

            return UpdateSleepTime::None;
        }

        self.was_target_airborne = false;
        UpdateSleepTime::None
    }
}

impl BehaviorModuleInterface for HijackerUpdate {
    fn get_module_name(&self) -> &'static str {
        "HijackerUpdate"
    }
    fn get_update(&mut self) -> Option<&mut dyn UpdateModuleInterface> {
        Some(self)
    }

    fn get_hijacker_control_interface(&mut self) -> Option<&mut dyn HijackerControlInterface> {
        Some(self)
    }
}

impl HijackerControlInterface for HijackerUpdate {
    fn configure_hijacked_vehicle(&mut self, target_id: ObjectID) {
        self.set_target_object(target_id);
        self.set_update(true);
        self.set_is_in_vehicle(true);
    }
}

impl Snapshotable for HijackerUpdate {
    fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let mut version: u8 = 0;
        xfer.xfer_version(&mut version, 1)
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let mut version: XferVersion = 1;
        xfer.xfer_version(&mut version, 1)
            .map_err(|e| format!("HijackerUpdate xfer version: {:?}", e))?;
        xfer_update_module_base_state(xfer, &mut self.next_call_frame_and_phase)?;
        xfer.xfer_object_id(&mut self.target_id)
            .map_err(|e| format!("HijackerUpdate xfer target_id: {:?}", e))?;
        xfer.xfer_coord3d(&mut self.eject_pos);
        xfer.xfer_bool(&mut self.update)
            .map_err(|e| format!("HijackerUpdate xfer update: {:?}", e))?;
        xfer.xfer_bool(&mut self.is_in_vehicle)
            .map_err(|e| format!("HijackerUpdate xfer is_in_vehicle: {:?}", e))?;
        xfer.xfer_bool(&mut self.was_target_airborne)
            .map_err(|e| format!("HijackerUpdate xfer was_target_airborne: {:?}", e))?;
        Ok(())
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        Ok(())
    }
}

pub struct HijackerUpdateFactory;
impl HijackerUpdateFactory {
    pub fn create_behavior(
        thing: Arc<RwLock<GameObject>>,
        module_data: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Result<Box<dyn BehaviorModuleInterface>, Box<dyn std::error::Error + Send + Sync>> {
        Ok(Box::new(HijackerUpdate::new_with_module_data(thing, module_data)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::{ObjectStatusTypes, VeterancyLevel};
    use crate::experience::ExperienceTracker;
    use crate::object::registry::OBJECT_REGISTRY;
    use std::sync::Mutex;
    use crate::weapon::WeaponSetType;

    fn module_data() -> game_engine::common::thing::module::ModuleDataHandle {
        game_engine::common::thing::module::ModuleDataHandle::new(HijackerUpdateModuleData::default())
    }

    #[test]
    fn inactive_hijacker_update_runs_again_next_frame_like_cpp() {
        let hijacker = Arc::new(RwLock::new(GameObject::new_test(9301, 100.0)));
        let mut update = HijackerUpdate::new_with_module_data(Arc::clone(&hijacker), module_data()).unwrap();

        assert!(matches!(update.update_simple(), UpdateSleepTime::None));
    }

    #[test]
    fn hijacker_in_vehicle_tracks_target_position_each_frame() {
        let hijacker = Arc::new(RwLock::new(GameObject::new_test(9302, 100.0)));
        let target = Arc::new(RwLock::new(GameObject::new_test(9303, 100.0)));
        let target_pos = Coord3D {
            x: 35.0,
            y: -12.0,
            z: 4.0,
        };
        target.write().unwrap().set_position(&target_pos).unwrap();
        OBJECT_REGISTRY.register_object(9302, &hijacker);
        OBJECT_REGISTRY.register_object(9303, &target);

        let mut update = HijackerUpdate::new_with_module_data(Arc::clone(&hijacker), module_data()).unwrap();
        update.configure_hijacked_vehicle(9303);

        assert!(matches!(update.update_simple(), UpdateSleepTime::None));
        assert_eq!(*hijacker.read().unwrap().get_position(), target_pos);
        assert_eq!(update.eject_pos, target_pos);
        assert_eq!(update.target_id, 9303);
        assert!(update.update);
        assert!(update.is_in_vehicle);

        OBJECT_REGISTRY.unregister_object(9302);
        OBJECT_REGISTRY.unregister_object(9303);
    }

    #[test]
    fn hijacker_in_vehicle_keeps_highest_veterancy_with_target() {
        let hijacker = Arc::new(RwLock::new(GameObject::new_test(9304, 100.0)));
        let target = Arc::new(RwLock::new(GameObject::new_test(9305, 100.0)));
        let mut hijacker_tracker = Box::new(ExperienceTracker::new(9304));
        let mut target_tracker = Box::new(ExperienceTracker::new(9305));
        hijacker.write().unwrap().experience_tracker = Some(hijacker_tracker);
        target.write().unwrap().experience_tracker = Some(target_tracker);
        {
            let mut guard = hijacker.write().unwrap();
            let required: [i32; 4] =
                std::array::from_fn(|level| guard.get_template().get_experience_required(level));
            guard.with_experience_tracker_mut(|t| {
                t.set_veterancy_level_with_requirements(VeterancyLevel::Veteran, &required)
            });
        }
        {
            let mut guard = target.write().unwrap();
            let required: [i32; 4] =
                std::array::from_fn(|level| guard.get_template().get_experience_required(level));
            guard.with_experience_tracker_mut(|t| {
                t.set_veterancy_level_with_requirements(VeterancyLevel::Elite, &required)
            });
        }
        OBJECT_REGISTRY.register_object(9304, &hijacker);
        OBJECT_REGISTRY.register_object(9305, &target);

        let mut update = HijackerUpdate::new_with_module_data(Arc::clone(&hijacker), module_data()).unwrap();
        update.configure_hijacked_vehicle(9305);

        assert!(matches!(update.update_simple(), UpdateSleepTime::None));
        let hijacker_level = hijacker
            .read()
            .unwrap()
            .with_experience_tracker(|t| t.get_veterancy_level());
        let target_level = target
            .read()
            .unwrap()
            .with_experience_tracker(|t| t.get_veterancy_level());
        assert_eq!(hijacker_level, Some(VeterancyLevel::Elite));
        assert_eq!(target_level, Some(VeterancyLevel::Elite));

        OBJECT_REGISTRY.unregister_object(9304);
        OBJECT_REGISTRY.unregister_object(9305);
    }

    #[test]
    fn hijacker_merge_fires_cpp_on_veterancy_level_changed_side_effects() {
        // C++ HijackerUpdate.cpp:74-77 setVeterancyLevel(highestLevel) fires
        // Object::onVeterancyLevelChanged from inside the tracker
        // (ExperienceTracker.cpp:82-95) — the Elite weapon-set flag must land
        // on BOTH hijacker and vehicle, not just the tracker level.
        let hijacker = Arc::new(RwLock::new(GameObject::new_test(9309, 100.0)));
        let target = Arc::new(RwLock::new(GameObject::new_test(9310, 100.0)));
        hijacker.write().unwrap().experience_tracker = Some(Box::new(ExperienceTracker::new(9309)));
        target.write().unwrap().experience_tracker = Some(Box::new(ExperienceTracker::new(9310)));
        // C++ ExperienceTracker.cpp:82-95 only notifies on a level change.
        // Initialize the vehicle through its Object so its existing Elite
        // tracker and side effects agree before the unchanged-level merge.
        assert!(
            target
                .write()
                .unwrap()
                .set_veterancy_level_with_side_effects(VeterancyLevel::Elite, false,)
        );
        assert!(
            target
                .read()
                .unwrap()
                .test_weapon_set_flag(WeaponSetType::Elite)
        );
        assert_eq!(
            hijacker.read().unwrap().get_veterancy_level(),
            VeterancyLevel::Regular
        );
        OBJECT_REGISTRY.register_object(9309, &hijacker);
        OBJECT_REGISTRY.register_object(9310, &target);

        let mut update = HijackerUpdate::new_with_module_data(Arc::clone(&hijacker), module_data()).unwrap();
        update.configure_hijacked_vehicle(9310);
        assert!(matches!(update.update_simple(), UpdateSleepTime::None));
        assert_eq!(
            hijacker.read().unwrap().get_veterancy_level(),
            VeterancyLevel::Elite
        );
        assert_eq!(
            target.read().unwrap().get_veterancy_level(),
            VeterancyLevel::Elite
        );

        assert!(
            hijacker
                .read()
                .unwrap()
                .test_weapon_set_flag(WeaponSetType::Elite),
            "hijacker weapon set must follow the merged Elite level"
        );
        assert!(
            target
                .read()
                .unwrap()
                .test_weapon_set_flag(WeaponSetType::Elite),
            "vehicle weapon set must follow the merged Elite level"
        );

        OBJECT_REGISTRY.unregister_object(9309);
        OBJECT_REGISTRY.unregister_object(9310);
    }

    #[test]
    fn missing_target_restores_hijacker_object_state() {
        let hijacker = Arc::new(RwLock::new(GameObject::new_test(9306, 100.0)));
        let eject_pos = Coord3D {
            x: 8.0,
            y: 9.0,
            z: 10.0,
        };
        {
            let mut hijacker_guard = hijacker.write().unwrap();
            hijacker_guard
                .set_position(&Coord3D {
                    x: 1.0,
                    y: 2.0,
                    z: 3.0,
                })
                .unwrap();
            hijacker_guard.set_status(ObjectStatusMaskType::NO_COLLISIONS, true);
            hijacker_guard.set_status(ObjectStatusMaskType::MASKED, true);
            hijacker_guard.set_status(ObjectStatusMaskType::UNSELECTABLE, true);
        }
        OBJECT_REGISTRY.register_object(9306, &hijacker);

        let mut update = HijackerUpdate::new_with_module_data(Arc::clone(&hijacker), module_data()).unwrap();
        update.configure_hijacked_vehicle(99_999);
        update.eject_pos = eject_pos;
        update.was_target_airborne = true;

        assert!(matches!(update.update_simple(), UpdateSleepTime::None));
        assert_eq!(update.target_id, OBJECT_INVALID_ID);
        assert!(!update.update);
        assert!(!update.is_in_vehicle);
        assert!(!update.was_target_airborne);

        let hijacker_guard = hijacker.read().unwrap();
        assert_eq!(*hijacker_guard.get_position(), eject_pos);
        assert!(!hijacker_guard.test_status(ObjectStatusTypes::NoCollisions));
        assert!(!hijacker_guard.test_status(ObjectStatusTypes::Masked));
        assert!(!hijacker_guard.test_status(ObjectStatusTypes::Unselectable));

        OBJECT_REGISTRY.unregister_object(9306);
    }

    #[test]
    fn airborne_missing_target_spawns_authored_parachute_and_contains_hijacker() {
        #[cfg(not(target_arch = "wasm32"))]
        if let crate::test_process::TestProcess::ParentVerified = crate::test_process::run_bounded(
            "object::behavior::hijacker_update::tests::airborne_missing_target_spawns_authored_parachute_and_contains_hijacker",
            "GENERALS_HIJACKER_AIRBORNE_PARACHUTE_CHILD",
        ) {
            return;
        }

        use game_engine::common::thing::module_factory::{get_module_factory, init_module_factory};
        use game_engine::common::thing::thing_factory::{get_thing_factory, init_thing_factory};

        if get_thing_factory().unwrap().is_none() {
            init_thing_factory().unwrap();
        }
        if get_module_factory().unwrap().is_none() {
            init_module_factory().unwrap();
        }
        crate::contain_module_overrides::ensure_module_overrides_installed().unwrap();

        assert_eq!(
            get_thing_factory()
                .unwrap()
                .as_mut()
                .unwrap()
                .load_ini_text(
                    "Object HijackerTestParachute\n\
                     Behavior = ParachuteContain ModuleTag_01\n\
                       PitchRateMax = 66\n\
                       RollRateMax = 66\n\
                     End\n\
                    End\n\
                    Object HijackerTestInfantry\n\
                     KindOf = INFANTRY\n\
                     TransportSlotCount = 1\n\
                    End\n"
                ),
            2
        );

        let factory = crate::helpers::TheThingFactory::get().unwrap();
        let hijacker_tmpl =
            crate::helpers::TheThingFactory::find_template("HijackerTestInfantry").unwrap();
        let hijacker = factory
            .new_object_optional_team(hijacker_tmpl, None)
            .unwrap();
        let hijacker_id = hijacker.read().unwrap().get_id();
        OBJECT_REGISTRY.register_object(hijacker_id, &hijacker);

        let eject_pos = Coord3D {
            x: 42.0,
            y: 55.0,
            z: 90.0,
        };
        let mut data = HijackerUpdateModuleData::default();
        data.parachute_name = "HijackerTestParachute".to_string();
        let handle = game_engine::common::thing::module::ModuleDataHandle::new(data);

        let mut update = HijackerUpdate::new_with_module_data(Arc::clone(&hijacker), handle).unwrap();
        update.configure_hijacked_vehicle(99_998);
        update.eject_pos = eject_pos;
        update.was_target_airborne = true;

        assert!(matches!(update.update_simple(), UpdateSleepTime::None));
        assert!(!update.was_target_airborne);

        // Find the newly spawned HijackerTestParachute in the registry and verify
        // it sits at eject_pos and contains the hijacker.
        let mut found_parachute = false;
        for id in OBJECT_REGISTRY.get_all_object_ids() {
            if id == hijacker_id {
                continue;
            }
            if let Some(obj) = OBJECT_REGISTRY.get_object(id) {
                let guard = obj.read().unwrap();
                if guard.get_template().get_name().as_str() == "HijackerTestParachute" {
                    assert_eq!(*guard.get_position(), eject_pos);
                    let contain = guard.get_contain().expect("parachute must have contain module");
                    let contain_guard = contain.lock().unwrap();
                    assert!(
                        contain_guard.get_contained_objects().contains(&hijacker_id),
                        "hijacker must be contained inside spawned parachute"
                    );
                    found_parachute = true;
                }
            }
        }
        assert!(
            found_parachute,
            "airborne hijacker eject must spawn authored ParachuteName container"
        );
    }
}
