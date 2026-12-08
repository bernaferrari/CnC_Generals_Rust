//! StealthDetectorUpdate - Rust conversion of C++ StealthDetectorUpdate
//!
//! Update module that detects stealthed units within a radius.
//! Author: Steven Johnson, May 2002 (C++ version)
//! Rust conversion: 2025

use crate::common::{
    AsciiString, Bool, Coord3D, DisabledMaskType, KindOf, KindOfMaskType,
    ObjectShroudStatus, ObjectStatusMaskType, ObjectStatusTypes, ParticleSystemID,
    UnsignedInt, XferVersion,
};
use crate::helpers::{
    EvaEvent, TheAudio, TheEva, TheGameText, TheInGameUI, TheParticleSystemManager,
    ThePartitionManager,
};
use crate::modules::{BehaviorModuleInterface, UpdateModuleInterface, UpdateSleepTime};
use crate::object::behavior::behavior_module::xfer_update_module_base_state;
use crate::object::{INVALID_ID as OBJECT_INVALID_ID, Object as GameObject, ObjectID};
use crate::stealth_update::StealthUpdateHandle;
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::system::{Snapshotable, Xfer};
use game_engine::common::thing::module::Thing as ModuleThing;
use game_engine::common::thing::module::{
    Module, ModuleData, NameKeyType as EngineNameKeyType,
    StealthDetectorControlInterface,
};
use generals_sim::stealth_detector::StealthDetectorUpdateModuleData;
use std::sync::{Arc, RwLock, Weak};

/// Wave 388: host-only path has no dual-world factory objects.
#[inline]
fn dual_world_registry_unavailable() -> bool {
    crate::object::registry::OBJECT_REGISTRY.is_empty()
}

fn eva_event_from_name(name: &str) -> Option<EvaEvent> {
    match name {
        "EnemyBlackLotusDetected" => Some(EvaEvent::EnemyBlackLotusDetected),
        "EnemyJarmenKellDetected" => Some(EvaEvent::EnemyJarmenKellDetected),
        "EnemyColonelBurtonDetected" => Some(EvaEvent::EnemyColonelBurtonDetected),
        "OwnBlackLotusDetected" => Some(EvaEvent::OwnBlackLotusDetected),
        "OwnJarmenKellDetected" => Some(EvaEvent::OwnJarmenKellDetected),
        "OwnColonelBurtonDetected" => Some(EvaEvent::OwnColonelBurtonDetected),
        _ => None,
    }
}

fn play_misc_stealth_sound(audio: Option<TheAudio>, discovered: bool, player_index: i32) {
    let Some(audio) = audio else {
        return;
    };
    let name = {
        let misc = audio.misc_audio_ini();
        if discovered {
            misc.stealth_discovered_sound.playable_event_name()
        } else {
            misc.stealth_neutralized_sound.playable_event_name()
        }
        .to_string()
    };
    if name.is_empty() {
        return;
    }
    let mut event = crate::common::audio::AudioEventRts::new(&name);
    event.set_player_index(player_index as u32);
    audio.add_audio_event(&event);
}

fn emit_first_detection_feedback(
    detector: &GameObject,
    target: &GameObject,
    stealth: &StealthUpdateHandle,
) {
    use crate::common::Relationship;
    use crate::player::{PLAYER_INDEX_INVALID, player_list};
    use game_engine::common::system::radar::{
        Coord3D as RadarCoord3D, RadarEventType, get_radar_system,
    };

    if detector.relationship_to(target) == Relationship::Allies {
        return;
    }
    let __player_list_arc = player_list();
        let local_index = __player_list_arc.read()
        .ok()
        .map(|list| list.get_local_player_index() as i32)
        .unwrap_or(PLAYER_INDEX_INVALID);
    let pos = *target.get_position();
    let radar_loc = RadarCoord3D::new(pos.x, pos.y, pos.z);
    let is_mine = target.is_kind_of(KindOf::Mine)
        || target.is_kind_of(KindOf::BoobyTrap)
        || target.is_kind_of(KindOf::Demotrap);

    let detector_local = detector
        .get_controlling_player_id()
        .map(|id| id as i32 == local_index)
        .unwrap_or(false);
    if detector_local {
        let do_feedback = get_radar_system()
            .write()
            .map(|mut radar| radar.try_stealth_discovered_event(&radar_loc))
            .unwrap_or(false);
        if do_feedback {
            if let Some(player_id) = detector.get_controlling_player_id() {
                play_misc_stealth_sound(TheAudio::of_object(detector), true, player_id as i32);
            }
            TheInGameUI::display_message_for(
                detector,
                &TheGameText::fetch_for(detector, "MESSAGE:StealthDiscovered"),
            );
            if let Ok(stealth_guard) = stealth.lock() {
                if let Some(name) = stealth_guard.enemy_detection_eva_event() {
                    if let Some(event) = eva_event_from_name(&name) {
                        let _ = TheEva::set_should_play_for(detector, event);
                    }
                }
            }
        }
    }

    let target_local = target
        .get_controlling_player_id()
        .map(|id| id as i32 == local_index)
        .unwrap_or(false);
    if target_local {
        let do_feedback = if let Ok(mut radar) = get_radar_system().write() {
            if is_mine {
                radar.try_stealth_neutralized_event(&radar_loc)
            } else {
                radar.create_event(&radar_loc, RadarEventType::StealthNeutralized, 4.0);
                true
            }
        } else {
            false
        };
        if do_feedback {
            if let Some(player_id) = target.get_controlling_player_id() {
                play_misc_stealth_sound(TheAudio::of_object(detector), false, player_id as i32);
            }
            TheInGameUI::display_message_for(
                target,
                &TheGameText::fetch_for(target, "MESSAGE:StealthNeutralized"),
            );
            if let Ok(stealth_guard) = stealth.lock() {
                if let Some(name) = stealth_guard.own_detection_eva_event() {
                    if let Some(event) = eva_event_from_name(&name) {
                        let _ = TheEva::set_should_play_for(target, event);
                    }
                }
            }
        }
    }
}

#[allow(dead_code)]
const UPDATE_SLEEP_NONE: UpdateSleepTime = UpdateSleepTime::None;
#[allow(dead_code)]
const UPDATE_SLEEP_FOREVER: UpdateSleepTime = UpdateSleepTime::Forever;

/// StealthDetectorUpdate behavior module
pub struct StealthDetectorUpdate {
    object_id: ObjectID,
    owner: std::sync::Weak<RwLock<GameObject>>,
    module_data: game_engine::common::thing::module::ModuleDataView<StealthDetectorUpdateModuleData>,
    next_call_frame_and_phase: UnsignedInt,
    enabled: Bool,
    grid_particle_ids: Vec<ParticleSystemID>,
    ping_particle_id: Option<ParticleSystemID>,
    beacon_particle_id: Option<ParticleSystemID>,
}

impl StealthDetectorUpdate {
    /// Create a new StealthDetectorUpdate instance
    pub fn new(object: Arc<RwLock<GameObject>>, handle: game_engine::common::thing::module::ModuleDataHandle) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        if !handle.is::<StealthDetectorUpdateModuleData>() {
            return Err("Invalid module data type for StealthDetectorUpdate".into());
        }
        let module_data = game_engine::common::thing::module::ModuleDataView::new(handle, |data| data.as_any().downcast_ref::<StealthDetectorUpdateModuleData>().expect("StealthDetectorUpdate module data"));
        let (enabled, update_rate) = {
            let data = module_data.read();
            (!data.initially_disabled, data.update_rate.max(1))
        };
        let object_id = object
            .read()
            .ok()
            .map(|g| g.get_id())
            .unwrap_or(crate::common::INVALID_ID);
        // C++ StealthDetectorUpdate.cpp:67-70 — random first wake so detectors
        // do not all scan on the same frame.
        let next_call_frame_and_phase = if enabled {
            let now = crate::helpers::TheGameLogic::get_frame();
            generals_sim::stealth_detector::first_scan_frame(
                now,
                update_rate,
                game_engine::common::random_value::get_game_logic_random_value,
            )
        } else {
            UpdateSleepTime::Forever.to_u32()
        };

        Ok(Self {
            object_id,
            owner: Arc::downgrade(&object),
            module_data,
            next_call_frame_and_phase,
            enabled,
            grid_particle_ids: Vec::new(),
            ping_particle_id: None,
            beacon_particle_id: None,
        })
    }

    fn sleep_for_owner(&self, owner: &GameObject) -> Option<UpdateSleepTime> {
        if !self.enabled || owner.is_effectively_dead() {
            Some(UpdateSleepTime::Forever)
        } else if owner.test_status(ObjectStatusTypes::UnderConstruction) {
            Some(UpdateSleepTime::None)
        } else if owner.test_status(ObjectStatusTypes::Sold) {
            Some(UpdateSleepTime::Forever)
        } else {
            None
        }
    }

    fn detection_sleep(&self) -> UpdateSleepTime {
        UpdateSleepTime::from_u32(self.module_data.read().update_rate)
    }

    /// An actual installed, effect-free detector scan against a supplied
    /// source-only spatial index. Rich targets/presentation require the broader
    /// native detection operation; they must never be discovered ambiently here.
    pub(crate) fn update_empty_partition_with_owner(
        &mut self,
        owner: &Arc<RwLock<GameObject>>,
        spatial: &crate::object_manager::ObjectManager,
    ) -> Result<UpdateSleepTime, String> {
        let bound = self.owner.upgrade().ok_or("detector owner disappeared")?;
        if !Arc::ptr_eq(&bound, owner) {
            return Err("detector owner belongs to another allocation".into());
        }
        let owner = owner.read().map_err(|_| "detector owner poisoned")?;
        if owner.get_id() != self.object_id {
            return Err("detector owner identity changed".into());
        }
        let data = self.module_data.read();
        if owner.get_contained_by().is_some()
            || data.ping_sound.is_some()
            || data.loud_ping_sound.is_some()
            || data.ir_beacon_particle_sys.is_some()
            || data.ir_particle_sys.is_some()
            || data.ir_bright_particle_sys.is_some()
            || data.ir_grid_particle_sys.is_some()
            || !self.grid_particle_ids.is_empty()
            || self.ping_particle_id.is_some()
            || self.beacon_particle_id.is_some()
        {
            return Err("native detector contain/audio/particle operation not admitted".into());
        }
        let range = generals_sim::stealth_detector::effective_detection_range(
            data.detection_range,
            owner.get_vision_range(),
        );
        if !range.is_finite() || range < 0.0 {
            return Err("native detector range invalid".into());
        }
        if !spatial.has_only_spatial_object(self.object_id) {
            return Err("native detector requires its complete source-only spatial index".into());
        }
        let nearby = spatial.find_objects_in_radius(*owner.get_position(), range);
        if !nearby.contains(&self.object_id) || nearby.iter().any(|id| *id != self.object_id) {
            return Err("native detector requires its admitted source-only spatial index".into());
        }
        if let Some(sleep) = self.sleep_for_owner(&owner) {
            return Ok(sleep);
        }
        // The real query found only this detector, which the C++ scan skips.
        // No configured presentation or existing particles require side effects.
        Ok(UpdateSleepTime::from_u32(data.update_rate))
    }

    /// Check if detector is enabled
    pub fn is_enabled(&self) -> Bool {
        self.enabled
    }

    /// C++ StealthDetectorUpdate.cpp:82–85: change state and compute the wake.
    /// Scheduling belongs to the driving owner; this operation cannot discover
    /// another world or re-enter the Object/module/scheduler locks.
    pub fn set_enabled(&mut self, enabled: Bool, current_frame: UnsignedInt) -> UnsignedInt {
        self.enabled = enabled;
        self.next_call_frame_and_phase = if enabled {
            current_frame.saturating_add(1)
        } else {
            UpdateSleepTime::Forever.to_u32()
        };
        self.next_call_frame_and_phase
    }

    fn clear_grid_particles(&mut self) {
        if let Some(ps_manager) = TheParticleSystemManager::get() {
            for system_id in self.grid_particle_ids.drain(..) {
                ps_manager.destroy_particle_system(system_id);
            }
        } else {
            self.grid_particle_ids.clear();
        }
    }

    fn clear_ping_beacon_particles(&mut self) {
        if let Some(ps_manager) = TheParticleSystemManager::get() {
            if let Some(system_id) = self.ping_particle_id.take() {
                ps_manager.destroy_particle_system(system_id);
            }
            if let Some(system_id) = self.beacon_particle_id.take() {
                ps_manager.destroy_particle_system(system_id);
            }
        } else {
            self.ping_particle_id = None;
            self.beacon_particle_id = None;
        }
    }

    fn passes_kindof_filters(
        &self,
        obj: &GameObject,
        required_mask: KindOfMaskType,
        forbidden_mask: KindOfMaskType,
    ) -> bool {
        obj.is_kind_of_multi(required_mask, forbidden_mask)
    }

    /// Perform detection scan
    /// Matches C++ StealthDetectorUpdate.cpp lines 164-335
    fn perform_detection_scan(&mut self) -> Bool {
        // Wave 388: empty dual-world → false.
        if dual_world_registry_unavailable() {
            return false;
        }

        if !self.enabled {
            return false;
        }

        if let Some(object) = (if self.object_id == crate::common::INVALID_ID {
            None
        } else {
            crate::helpers::TheGameLogic::find_object_by_id(self.object_id)
                .or_else(|| crate::object::registry::OBJECT_REGISTRY.get_object(self.object_id))
        }) {
            if let Ok(obj) = object.read() {
                let self_id = obj.get_id();
                // Get object position (C++ line 179)
                let position = *obj.get_position();

                let data = self.module_data.read();
                // Use detection range or vision range (C++ lines 172-176)
                let vision_range = generals_sim::stealth_detector::effective_detection_range(
                    data.detection_range,
                    obj.get_vision_range(),
                );

                // Query nearby objects within detection_range using partition manager
                // C++ lines 179-181: ThePartitionManager->iterateObjectsInRange
                let nearby_objects = ThePartitionManager::get()
                    .map(|p| p.get_objects_in_range(&position, vision_range))
                    .unwrap_or_default();
                let mut found_someone = false;

                // For each nearby object (C++ lines 182-335)
                for obj_id in nearby_objects {
                    if let Some(hit) = crate::object::registry::OBJECT_REGISTRY
                        .with_object(obj_id, |target| {
                            if obj_id == self_id {
                                return None;
                            }

                            // Check if effectively dead (C++ lines 184-185)
                            if target.is_effectively_dead() {
                                return None;
                            }

                            if obj.is_off_map() != target.is_off_map() {
                                return None;
                            }

                            let relationship = obj.relationship_to(target);
                            if !matches!(
                                relationship,
                                crate::common::Relationship::Enemies
                                    | crate::common::Relationship::Neutral
                            ) {
                                return None;
                            }

                            // Apply KindOf filters (C++ line 168)
                            if !self.passes_kindof_filters(
                                target,
                                data.extra_detect_kindof,
                                data.extra_detect_kindof_not,
                            ) {
                                return None;
                            }

                            // C++ StealthDetectorUpdate.cpp:105-118 — the scan
                            // filter admits stealthed objects, or garrisonable
                            // containers whose stealth-garrison count is nonzero.
                            let stealth_garrison = target
                                .get_contain()
                                .and_then(|contain| {
                                    contain.lock().ok().map(|contain_guard| {
                                        contain_guard.is_garrisonable()
                                            && contain_guard.get_stealth_units_contained() > 0
                                    })
                                })
                                .unwrap_or(false);
                            if !target.is_stealthed() && !stealth_garrison {
                                return None;
                            }

                            // C++ lines 187-310 branch on the stealth module,
                            // not on the object's current STEALTHED status.
                            let stealth = target.get_stealth_module();
                            if stealth.is_some() {
                                let distance = (*target.get_position() - position).length();
                                if distance > vision_range {
                                    return None;
                                }
                                let was_detected = target
                                    .get_status_bits()
                                    .contains(ObjectStatusMaskType::DETECTED);
                                if !was_detected {
                                    if let Some(stealth_module) = &stealth {
                                        emit_first_detection_feedback(&obj, target, stealth_module);
                                    }
                                }
                                return Some((true, stealth, *target.get_position(), None));
                            }

                            if stealth_garrison {
                                if let Some(contain) = target.get_contain() {
                                    return Some((false, None, *target.get_position(), Some(contain)));
                                }
                            }

                            None
                        })
                        .flatten()
                    {
                        match hit {
                            (true, stealth_module, target_pos, _) => {
                                found_someone = true;

                                if let Some(stealth_module) = stealth_module {
                                    if let Ok(mut stealth_guard) = stealth_module.lock() {
                                        stealth_guard.mark_as_detected_for(
                                            data.update_rate.saturating_add(1),
                                        );
                                    }
                                }

                                // C++ StealthDetectorUpdate.cpp:284-290 — heat-vision
                                // second pass, skipped for mines.
                                crate::object::registry::OBJECT_REGISTRY.with_object(
                                    obj_id,
                                    |target| {
                                        if target.is_kind_of(KindOf::Mine) {
                                            return;
                                        }
                                        if let Some(drawable) = target.get_drawable() {
                                            if let Ok(mut draw_guard) = drawable.write() {
                                                draw_guard.set_second_material_pass_opacity(1.0);
                                            }
                                        }
                                    },
                                );

                                if let Some(template_name) =
                                    data.ir_grid_particle_sys.as_ref()
                                {
                                    if let Some(ps_manager) = TheParticleSystemManager::get() {
                                        if let Some(system_id) = ps_manager
                                            .create_particle_system(Some(template_name.as_str()))
                                        {
                                            let mut grid_pos = target_pos;
                                            grid_pos.z = position.z + 17.0;
                                            let ix = grid_pos.x as i32;
                                            let iy = grid_pos.y as i32;
                                            grid_pos.x -= (ix % 12) as f32;
                                            grid_pos.y -= (iy % 12) as f32;
                                            ps_manager
                                                .set_particle_system_position(system_id, &grid_pos);
                                            self.grid_particle_ids.push(system_id);
                                        }
                                    }
                                }
                            }
                            (false, _, _, Some(contain)) => {
                                if let Ok(contain_guard) = contain.lock() {
                                    for &rider_id in contain_guard.get_contained_objects().iter() {
                                        if let Some((stealth_module, reveal_rider)) =
                                            crate::object::registry::OBJECT_REGISTRY
                                                .with_object(rider_id, |rider_guard| {
                                                    rider_guard.get_stealth_module().map(|module| {
                                                        let reveal_rider = rider_guard
                                                            .get_controlling_player_id()
                                                            != obj.get_controlling_player_id()
                                                            && obj.relationship_to(rider_guard)
                                                                != crate::common::Relationship::Allies;
                                                        (module, reveal_rider)
                                                    })
                                                })
                                                .flatten()
                                        {
                                            // C++ lines 321-329 count every rider
                                            // with a stealth module, but reveal only
                                            // another player's non-allied rider.
                                            found_someone = true;
                                            if reveal_rider {
                                                if let Ok(mut stealth_guard) = stealth_module.lock() {
                                                    stealth_guard.mark_as_detected_for(
                                                        data.update_rate.saturating_add(2),
                                                    );
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                }

                return found_someone;
            }
        }

        false
    }
}

impl Snapshotable for StealthDetectorUpdate {
    fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let mut version: u8 = 0;
        xfer.xfer_version(&mut version, 1)
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let mut version: XferVersion = 1;
        xfer.xfer_version(&mut version, 1)
            .map_err(|e| format!("Failed to xfer version: {:?}", e))?;
        xfer_update_module_base_state(xfer, &mut self.next_call_frame_and_phase)?;
        xfer.xfer_bool(&mut self.enabled)
            .map_err(|e| format!("Failed to xfer enabled: {:?}", e))?;
        Ok(())
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        Ok(())
    }
}

impl UpdateModuleInterface for StealthDetectorUpdate {
    /// Update callback - matches C++ StealthDetectorUpdate::update (lines 123-401)
    fn update_simple(&mut self) -> UpdateSleepTime {
        // Wave 388: empty dual-world → Forever.
        if dual_world_registry_unavailable() {
            return UpdateSleepTime::Forever;
        }

        if !self.enabled {
            self.clear_grid_particles();
            self.clear_ping_beacon_particles();
            return UpdateSleepTime::Forever;
        }

        if let Some(object) = (if self.object_id == crate::common::INVALID_ID {
            None
        } else {
            crate::helpers::TheGameLogic::find_object_by_id(self.object_id)
                .or_else(|| crate::object::registry::OBJECT_REGISTRY.get_object(self.object_id))
        }) {
            if let Ok(obj) = object.read() {
                if let Some(sleep) = self.sleep_for_owner(&obj) {
                    if sleep == UpdateSleepTime::Forever {
                        self.clear_grid_particles();
                        self.clear_ping_beacon_particles();
                    }
                    return sleep;
                }

                // C++ StealthDetectorUpdate.cpp:139-161 — garrisonable containers
                // require CanDetectWhileGarrisoned; other containers require
                // CanDetectWhileTransported. One matching flag is enough.
                if let Some(contained_by_id) = obj.get_contained_by() {
                    let garrisonable = crate::object::registry::OBJECT_REGISTRY
                        .with_object(contained_by_id, |container| {
                            container
                                .get_contain()
                                .and_then(|contain| {
                                    contain.lock().ok().map(|guard| guard.is_garrisonable())
                                })
                                .unwrap_or(false)
                        })
                        .unwrap_or(false);
                    let can_detect = {
                        let data = self.module_data.read();
                        generals_sim::stealth_detector::detector_can_scan_while_contained(
                            true,
                            garrisonable,
                            data.can_detect_while_garrisoned,
                            data.can_detect_while_transported,
                        )
                    };
                    if !can_detect {
                        return self.detection_sleep();
                    }
                }

                self.clear_grid_particles();
                // Perform the actual detection scan
                let found_someone = self.perform_detection_scan();

                // C++ StealthDetectorUpdate.cpp:338-343 — IR pulse only if
                // shroud <= PARTIAL_CLEAR AND (not STEALTHED OR local owner).
                let is_visible = if let Ok(obj_guard) = object.read() {
                    let __player_list_arc = crate::player::ThePlayerList();
                        let local_player_index = __player_list_arc.read()
                        .ok()
                        .map(|list| list.get_local_player_index() as i32)
                        .unwrap_or(-1);
                    let shroud = obj_guard.get_shrouded_status(local_player_index as i32);
                    let shroud_visible = (shroud as u8) <= (ObjectShroudStatus::PartialClear as u8);
                    let stealthed = obj_guard
                        .get_status_bits()
                        .contains(ObjectStatusMaskType::STEALTHED);
                    let local_owner = obj_guard
                        .get_controlling_player_id()
                        .map(|id| id as i32 == local_player_index)
                        .unwrap_or(false);
                    shroud_visible && (!stealthed || local_owner)
                } else {
                    false
                };

                if is_visible {
                    self.clear_ping_beacon_particles();
                    let data = self.module_data.read();
                    let ping_template = if found_someone {
                        &data.ir_bright_particle_sys
                    } else {
                        &data.ir_particle_sys
                    };

                    if let Some(template_name) = ping_template.as_ref() {
                        if let Some(ps_manager) = TheParticleSystemManager::get() {
                            if let Some(system_id) =
                                ps_manager.create_particle_system(Some(template_name.as_str()))
                            {
                                let mut ping_pos = *obj.get_position();
                                if !data.ir_particle_sys_bone.is_empty() {
                                    if let Some(drawable) = obj.get_drawable() {
                                        if let Ok(drawable_guard) = drawable.read() {
                                            if let Some(bone_matrix) = drawable_guard
                                                .get_current_worldspace_client_bone_positions(
                                                    &data.ir_particle_sys_bone,
                                                )
                                            {
                                                let translation = bone_matrix.w_axis;
                                                ping_pos = Coord3D::new(
                                                    translation.x,
                                                    translation.y,
                                                    translation.z,
                                                );
                                            }
                                        }
                                    }
                                }
                                ps_manager.set_particle_system_position(system_id, &ping_pos);
                                ps_manager
                                    .attach_particle_system_to_object(system_id, obj.get_id());
                                self.ping_particle_id = Some(system_id);
                            }
                        }
                    }

                    if let Some(template_name) = data.ir_beacon_particle_sys.as_ref() {
                        if let Some(ps_manager) = TheParticleSystemManager::get() {
                            if let Some(system_id) =
                                ps_manager.create_particle_system(Some(template_name.as_str()))
                            {
                                ps_manager
                                    .set_particle_system_position(system_id, obj.get_position());
                                ps_manager
                                    .attach_particle_system_to_object(system_id, obj.get_id());
                                self.beacon_particle_id = Some(system_id);
                            }
                        }
                    }

                    let ping_sound = if found_someone {
                        &data.loud_ping_sound
                    } else {
                        &data.ping_sound
                    };

                    if let Some(sound_name) = ping_sound.as_ref() {
                        if let Some(audio) = TheAudio::of_object(&obj) {
                            let mut event =
                                crate::common::audio::AudioEventRts::new(sound_name.clone());
                            event.set_object_id(obj.get_id());
                            audio.add_audio_event(&event);
                        }
                    }
                } else {
                    self.clear_ping_beacon_particles();
                }

                // Return sleep time for next update (C++ line 400)
                return self.detection_sleep();
            }
        }

        UpdateSleepTime::Forever
    }

    fn get_disabled_types_to_process(&self) -> DisabledMaskType {
        DisabledMaskType::HELD
    }
}

impl BehaviorModuleInterface for StealthDetectorUpdate {
    fn get_module_name(&self) -> &'static str {
        "StealthDetectorUpdate"
    }

    fn get_update(&mut self) -> Option<&mut dyn UpdateModuleInterface> {
        Some(self)
    }
}

impl StealthDetectorControlInterface for StealthDetectorUpdate {
    fn set_sd_enabled(&mut self, enabled: bool, current_frame: u32) -> u32 {
        self.set_enabled(enabled, current_frame)
    }
}

/// Glue that exposes StealthDetectorUpdate through the common Module trait.
pub struct StealthDetectorUpdateModule {
    behavior: StealthDetectorUpdate,
    module_name_key: EngineNameKeyType,
    module_data: game_engine::common::thing::module::ModuleDataHandle,
}

impl StealthDetectorUpdateModule {
    pub fn initial_wake_frame(&self) -> UnsignedInt {
        self.behavior.next_call_frame_and_phase
    }

    pub fn new(
        behavior: StealthDetectorUpdate,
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

    pub fn behavior_mut(&mut self) -> &mut StealthDetectorUpdate {
        &mut self.behavior
    }
}

impl Snapshotable for StealthDetectorUpdateModule {
    fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        self.behavior.crc(xfer)
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        self.behavior.xfer(xfer)
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        self.behavior.load_post_process()
    }
}

impl Module for StealthDetectorUpdateModule {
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

    fn get_stealth_detector_control_interface(
        &mut self,
    ) -> Option<&mut dyn StealthDetectorControlInterface> {
        Some(&mut self.behavior)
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

    /// C++ `UpdateModule` initial wake frame, reached through the typed
    /// `Module::get_initial_wake_frame()` accessor instead of the former
    /// `as_any().downcast_ref::<Self>()` chain in `initial_update_wake_frame`.
    fn get_initial_wake_frame(&mut self) -> Option<u32> {
        Some(self.initial_wake_frame())
    }
}

// Factory for creating StealthDetectorUpdate instances
pub struct StealthDetectorUpdateFactory;

impl StealthDetectorUpdateFactory {
    pub fn create_behavior(
        thing: Arc<RwLock<GameObject>>,
        module_data: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Result<Box<dyn BehaviorModuleInterface>, Box<dyn std::error::Error + Send + Sync>> {
        let behavior = StealthDetectorUpdate::new(thing, module_data)?;
        Ok(Box::new(behavior))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_stealth_detector_creation() {
        let data = StealthDetectorUpdateModuleData::default();
        assert_eq!(data.update_rate, 1);
        assert_eq!(data.detection_range, 0.0);
        assert!(!data.initially_disabled);
    }

    #[test]
    fn stealth_detector_processes_held_disabled_like_cpp() {
        let detector = StealthDetectorUpdate {
            object_id: crate::common::INVALID_ID,
            owner: std::sync::Weak::new(),
            module_data: game_engine::common::thing::module::ModuleDataView::new(game_engine::common::thing::module::ModuleDataHandle::new(StealthDetectorUpdateModuleData::default()), |data| data.as_any().downcast_ref::<StealthDetectorUpdateModuleData>().unwrap()),
            next_call_frame_and_phase: 0,
            enabled: true,
            grid_particle_ids: Vec::new(),
            ping_particle_id: None,
            beacon_particle_id: None,
        };

        assert_eq!(
            detector.get_disabled_types_to_process(),
            DisabledMaskType::HELD
        );
    }
}

#[cfg(test)]
#[path = "stealth_detector_update_tests.rs"]
pub(crate) mod stealth_detector_update_tests;
