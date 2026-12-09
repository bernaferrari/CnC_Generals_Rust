//! TensileFormationUpdate - Springy formation motion (avalanche behavior)
//! Author: EA Pacific (C++ version) | Rust conversion: 2025

use crate::ai::integration::with_ai_integration_mut;
use crate::common::GameLogicRandomValueReal;
use crate::common::xfer::XferExt;
use crate::common::{
    AsciiString, BodyDamageType, Bool, Coord3D, ICoord2D, INVALID_ID, KindOf, ModuleData, ObjectID,
    Real, UnsignedInt,
};
use crate::helpers::{TheAudio, TheGameLogic, ThePartitionManager, TheTerrainLogic};
use crate::modules::{
    BehaviorModuleInterface, UPDATE_SLEEP_NONE, UpdateModuleInterface, UpdateSleepTime,
};
use crate::object::behavior::behavior_module::{BehaviorModuleData, xfer_update_module_base_state};
use crate::object::registry::OBJECT_REGISTRY;
use crate::object::special_power_template::AudioEventRts;
use crate::object::{INVALID_ID as OBJECT_INVALID_ID, Object as GameObject};
use crate::path::{PATHFIND_CELL_SIZE_F, PathfindLayerEnum, grid_to_world, world_to_grid};
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::system::{Snapshotable, Xfer};
use game_engine::common::thing::module::{
    Module, ModuleData as EngineModuleData, NameKeyType, Object as ModuleObject,
    Thing as ModuleThing,
};
use log::warn;
use std::sync::{Arc, RwLock, Weak};

/// Wave 322: host-only path has no dual-world factory objects.
#[inline]
fn dual_world_registry_unavailable() -> bool {
    crate::object::registry::OBJECT_REGISTRY.is_empty()
}

const LINK_COUNT: usize = 4;

#[derive(Clone, Debug)]
pub struct TensileFormationUpdateModuleData {
    pub base: BehaviorModuleData,
    pub enabled: Bool,
    pub crack_sound: AudioEventRts,
}

impl Default for TensileFormationUpdateModuleData {
    fn default() -> Self {
        Self {
            base: BehaviorModuleData::default(),
            enabled: false,
            crack_sound: AudioEventRts::default(),
        }
    }
}

crate::impl_behavior_module_data_via_base!(TensileFormationUpdateModuleData, base);

impl TensileFormationUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, TENSILE_FORMATION_UPDATE_FIELDS)
    }
}

fn parse_enabled(
    _ini: &mut INI,
    data: &mut TensileFormationUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.enabled = INI::parse_bool(required_value(tokens)?)?;
    Ok(())
}

fn parse_crack_sound(
    _ini: &mut INI,
    data: &mut TensileFormationUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    if token.eq_ignore_ascii_case("NONE") {
        data.crack_sound = AudioEventRts::default();
    } else {
        data.crack_sound = AudioEventRts::new(INI::parse_ascii_string(token)?);
    }
    Ok(())
}

fn required_value<'a>(tokens: &'a [&str]) -> Result<&'a str, INIError> {
    match tokens {
        ["=", value, ..] => Ok(*value),
        [value, ..] if *value != "=" => Ok(*value),
        _ => Err(INIError::InvalidData),
    }
}

const TENSILE_FORMATION_UPDATE_FIELDS: &[FieldParse<TensileFormationUpdateModuleData>] = &[
    FieldParse {
        token: "Enabled",
        parse: parse_enabled,
    },
    FieldParse {
        token: "CrackSound",
        parse: parse_crack_sound,
    },
];

#[derive(Clone, Copy, Debug)]
struct TensileFormationLink {
    id: ObjectID,
    tensor: Coord3D,
}

impl Default for TensileFormationLink {
    fn default() -> Self {
        Self {
            id: OBJECT_INVALID_ID,
            tensor: Coord3D::ZERO,
        }
    }
}

#[allow(dead_code)]
pub struct TensileFormationUpdate {
    object_id: ObjectID,
    #[allow(dead_code)]
    module_data: game_engine::common::thing::module::ModuleDataHandle,
    next_call_frame_and_phase: UnsignedInt,
    enabled: Bool,
    crack_sound: AudioEventRts,
    crack_sound_handle: Option<u32>,
    inertia: Coord3D,
    links_inited: Bool,
    motionless_counter: u32,
    life: u32,
    lowest_slide_elevation: Real,
    links: [TensileFormationLink; LINK_COUNT],
}

impl TensileFormationUpdate {

    pub fn new_with_module_data(object: Arc<RwLock<GameObject>>, module_data: game_engine::common::thing::module::ModuleDataHandle) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        if !module_data.is::<TensileFormationUpdateModuleData>() {
            return Err("Invalid module data".into());
        }
        let (enabled, mut crack_sound) = {
            let data = module_data.read();
            let data = data.as_any().downcast_ref::<TensileFormationUpdateModuleData>().expect("TensileFormationUpdate module data");
            (data.enabled, data.crack_sound.clone())
        };

        let owner_id = object.read().map(|obj| obj.get_id()).unwrap_or(0);
        crack_sound.set_object_id(owner_id);

        let instance = Self {
            object_id: object
                .read()
                .ok()
                .map(|g| g.get_id())
                .unwrap_or(crate::common::INVALID_ID),
            module_data,
            next_call_frame_and_phase: 0,
            enabled,
            crack_sound,
            crack_sound_handle: None,
            inertia: Coord3D::ZERO,
            links_inited: false,
            motionless_counter: 0,
            life: 0,
            lowest_slide_elevation: 255.0,
            links: [TensileFormationLink::default(); LINK_COUNT],
        };

        instance.set_pathfinding_wall(true);

        Ok(instance)
    }

    fn set_enabled(&mut self, enabled: Bool) {
        self.enabled = enabled;
    }

    fn set_pathfinding_wall(&self, enable: Bool) {
        // Wave 322: empty dual-world → no-op.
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
        let Ok(obj_guard) = object_arc.read() else {
            return;
        };
        let pos = *obj_guard.get_position();
        let radius = obj_guard.get_geometry_info().get_bounding_circle_radius();
        let object_id = obj_guard.get_id();
        drop(obj_guard);

        let positions = Self::pathfinding_footprint_positions(&pos, radius);
        let _ = with_ai_integration_mut(|manager| {
            if enable {
                manager.add_pathfinding_obstacle(object_id, &positions, false)
            } else {
                manager.remove_pathfinding_obstacle(object_id, &positions)
            }
        });
    }

    fn pathfinding_footprint_positions(pos: &Coord3D, radius: Real) -> Vec<Coord3D> {
        let center = world_to_grid(pos);
        let cell_radius = (radius / PATHFIND_CELL_SIZE_F).ceil() as i32;
        let mut positions = Vec::new();

        for dy in -cell_radius..=cell_radius {
            for dx in -cell_radius..=cell_radius {
                let cell = ICoord2D::new(center.x + dx, center.y + dy);
                let world = grid_to_world(&cell, PathfindLayerEnum::Ground);
                let delta = Coord3D::new(world.x - pos.x, world.y - pos.y, 0.0);
                if delta.length_squared() <= radius * radius {
                    positions.push(world);
                }
            }
        }

        if positions.is_empty() {
            positions.push(*pos);
        }

        positions
    }

    fn init_links(&mut self) {
        // Wave 322: empty dual-world → no-op.
        if dual_world_registry_unavailable() {
            return;
        }

        self.links_inited = true;

        let Some(object_arc) = (if self.object_id == crate::common::INVALID_ID {
            None
        } else {
            crate::helpers::TheGameLogic::find_object_by_id(self.object_id)
                .or_else(|| crate::object::registry::OBJECT_REGISTRY.get_object(self.object_id))
        }) else {
            return;
        };
        let Ok(obj_guard) = object_arc.read() else {
            return;
        };
        let my_pos = *obj_guard.get_position();
        let Some(partition) = ThePartitionManager::get() else {
            return;
        };

        let query_radius = 1000.0;
        let mut closest_distance = 99999.9_f32;
        for id in partition.get_objects_in_range_boundary_3d_from_object(&obj_guard, query_radius) {
            let Some(other_arc) = TheGameLogic::find_object_by_id(id) else {
                continue;
            };
            let Ok(other) = other_arc.read() else {
                continue;
            };
            if other.find_update_module("TensileFormationUpdate").is_none() {
                continue;
            }
            let delta = *other.get_position() - my_pos;
            let this_distance = delta.length();
            if this_distance < closest_distance {
                closest_distance = this_distance;
                for idx in (1..LINK_COUNT).rev() {
                    self.links[idx] = self.links[idx - 1];
                }
                self.links[0] = TensileFormationLink { id, tensor: delta };
            }
        }

        drop(obj_guard);
        if let Ok(mut obj_guard) = object_arc.write() {
            let angle = GameLogicRandomValueReal(-std::f32::consts::PI, std::f32::consts::PI);
            let _ = obj_guard.set_orientation(angle);
        };
    }

    fn propagate_dislodgement(&self) {
        // Wave 322: empty dual-world → no-op.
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
        let Ok(obj_guard) = object_arc.read() else {
            return;
        };
        let Some(partition) = ThePartitionManager::get() else {
            return;
        };

        let query_radius = 100.0;
        for id in partition.get_objects_in_range_boundary_3d_from_object(&obj_guard, query_radius) {
            let Some(other_arc) = TheGameLogic::find_object_by_id(id) else {
                continue;
            };
            let Ok(other) = other_arc.write() else {
                continue;
            };
            if other.find_update_module("TensileFormationUpdate").is_none() {
                continue;
            }
            if let Some(body) = other.get_body_module() {
                if let Ok(mut body_guard) = body.lock() {
                    let _ = body_guard.set_damage_state(BodyDamageType::Damaged);
                }
            }
        }

        for link in self.links.iter() {
            if link.id == OBJECT_INVALID_ID {
                continue;
            }
            let Some(other_arc) = TheGameLogic::find_object_by_id(link.id) else {
                continue;
            };
            let Ok(other) = other_arc.write() else {
                continue;
            };
            if let Some(body) = other.get_body_module() {
                if let Ok(mut body_guard) = body.lock() {
                    let _ = body_guard.set_damage_state(BodyDamageType::Damaged);
                }
            }
        }
    }
}

impl UpdateModuleInterface for TensileFormationUpdate {
    fn update_simple(&mut self) -> UpdateSleepTime {
        // Wave 322: empty dual-world → Forever sleep.
        if dual_world_registry_unavailable() {
            return UpdateSleepTime::Forever;
        }

        if !self.links_inited {
            self.init_links();
        }

        if !self.enabled {
            let Some(object_arc) = (if self.object_id == crate::common::INVALID_ID {
                None
            } else {
                crate::helpers::TheGameLogic::find_object_by_id(self.object_id)
                    .or_else(|| crate::object::registry::OBJECT_REGISTRY.get_object(self.object_id))
            }) else {
                return UpdateSleepTime::Frames(30);
            };
            let Ok(obj_guard) = object_arc.read() else {
                return UpdateSleepTime::Frames(30);
            };
            let Some(body_arc) = obj_guard.get_body_module() else {
                return UpdateSleepTime::Frames(30);
            };
            let Ok(body_guard) = body_arc.lock() else {
                return UpdateSleepTime::Frames(30);
            };
            let damaged = matches!(
                body_guard.get_damage_state(),
                BodyDamageType::Damaged | BodyDamageType::ReallyDamaged | BodyDamageType::Rubble
            );
            if damaged {
                drop(body_guard);
                self.set_enabled(true);
                self.set_pathfinding_wall(false);
                if !TheAudio::of_object(&obj_guard).is_some_and(|audio| {
                    audio.is_currently_playing(self.crack_sound.get_playing_handle())
                }) {
                    if let Some(audio) = TheAudio::of_object(&obj_guard) {
                        let handle = audio.add_audio_event(&self.crack_sound);
                        self.crack_sound_handle = Some(handle);
                        self.crack_sound.set_playing_handle(handle);
                    }
                }
            } else {
                return UpdateSleepTime::Frames(30);
            }
        }

        let Some(object_arc) = (if self.object_id == crate::common::INVALID_ID {
            None
        } else {
            crate::helpers::TheGameLogic::find_object_by_id(self.object_id)
                .or_else(|| crate::object::registry::OBJECT_REGISTRY.get_object(self.object_id))
        }) else {
            return UPDATE_SLEEP_NONE;
        };
        let drawable = {
            let Ok(obj_guard) = object_arc.read() else {
                return UPDATE_SLEEP_NONE;
            };
            obj_guard.get_drawable()
        };
        if drawable.is_none() {
            return UPDATE_SLEEP_NONE;
        }

        self.life += 1;
        if self.life > 300 {
            if let Some(drawable) = drawable {
                if let Ok(mut draw_guard) = drawable.write() {
                    draw_guard
                        .clear_model_condition_state(crate::common::ModelConditionFlags::MOVING);
                    draw_guard
                        .clear_model_condition_state(crate::common::ModelConditionFlags::FREEFALL);
                    draw_guard.clear_model_condition_state(
                        crate::common::ModelConditionFlags::POST_COLLAPSE,
                    );
                }
            }
            let body = object_arc
                .read()
                .ok()
                .and_then(|obj_guard| obj_guard.get_body_module());
            if let Some(body) = body {
                if let Ok(mut body_guard) = body.lock() {
                    let _ = body_guard.set_damage_state(BodyDamageType::Rubble);
                }
            }
            self.set_pathfinding_wall(true);
            return UpdateSleepTime::Forever;
        }

        if self.life % 30 == 29 {
            self.propagate_dislodgement();
        }

        let (pos, major_radius, _object_id) = {
            let Ok(obj_guard) = object_arc.read() else {
                return UPDATE_SLEEP_NONE;
            };
            let pos = *obj_guard.get_position();
            let radius = obj_guard.get_geometry_info().get_major_radius();
            let object_id = obj_guard.get_id();
            (pos, radius, object_id)
        };

        let Some(terrain) = TheTerrainLogic::get() else {
            return UPDATE_SLEEP_NONE;
        };

        let mut normal = Coord3D::new(0.0, 0.0, 1.0);
        let _ = terrain.get_ground_height(pos.x, pos.y, Some(&mut normal));
        let steepness = 1.0 - normal.z;
        let mut slope = Coord3D::new(normal.x, normal.y, 0.0);
        slope *= 0.3 + steepness;
        self.inertia += slope;
        self.inertia *= 0.95;

        let mut new_pos = Coord3D::new(pos.x + self.inertia.x, pos.y + self.inertia.y, pos.z);
        new_pos.z = terrain.get_ground_height(new_pos.x, new_pos.y, None);

        if let Some(partition) = ThePartitionManager::get() {
            let mut closest_id = None;
            let mut closest_dist_sqr = major_radius * major_radius + 1.0;
            for id in partition.get_objects_in_range(&new_pos, major_radius) {
                if let Some(dist_sqr) = OBJECT_REGISTRY.with_object(id, |obj| {
                    let obj_pos = obj.get_position();
                    let dx = obj_pos.x - new_pos.x;
                    let dy = obj_pos.y - new_pos.y;
                    dx * dx + dy * dy
                }) {
                    if dist_sqr < closest_dist_sqr {
                        closest_dist_sqr = dist_sqr;
                        closest_id = Some(id);
                    }
                }
            }

            if let Some(tree_id) = closest_id {
                if let Some(tree_arc) = TheGameLogic::find_object_by_id(tree_id) {
                    if let Ok(mut tree) = tree_arc.write() {
                        if tree.is_kind_of(KindOf::Shrubbery) {
                            tree.topple(
                                &self.inertia,
                                self.inertia.length(),
                                crate::object::behavior::topple_update::TOPPLE_OPTIONS_NO_BOUNCE,
                            );
                        }
                    }
                }
            }
        }

        let mut tensor_sum = Coord3D::ZERO;
        for link in self.links.iter() {
            if link.id == OBJECT_INVALID_ID {
                continue;
            }
            let Some(other_arc) = TheGameLogic::find_object_by_id(link.id) else {
                continue;
            };
            let Ok(other) = other_arc.read() else {
                continue;
            };
            let desired_pos = *other.get_position() - link.tensor;
            new_pos.x = new_pos.x * 0.93 + desired_pos.x * 0.07;
            new_pos.y = new_pos.y * 0.93 + desired_pos.y * 0.07;
            let ground = terrain.get_ground_height(new_pos.x, new_pos.y, None);
            new_pos.z = self.lowest_slide_elevation.min(ground);

            tensor_sum += link.tensor.normalize_or_zero();
        }

        let _tensor_sum = tensor_sum.normalize_or_zero();
        let _inertia_normal = self.inertia.normalize_or_zero();

        if let Some(drawable) = drawable {
            if let Ok(mut draw_guard) = drawable.write() {
                draw_guard
                    .set_model_condition_state(crate::common::ModelConditionFlags::POST_COLLAPSE);
                if self.life < 200 {
                    draw_guard
                        .set_model_condition_state(crate::common::ModelConditionFlags::MOVING);
                } else {
                    draw_guard
                        .clear_model_condition_state(crate::common::ModelConditionFlags::MOVING);
                }
                if (pos.z - new_pos.z).abs() > 0.2 && self.life < 100 {
                    draw_guard
                        .set_model_condition_state(crate::common::ModelConditionFlags::FREEFALL);
                } else {
                    draw_guard
                        .clear_model_condition_state(crate::common::ModelConditionFlags::FREEFALL);
                }
            }
        }

        self.lowest_slide_elevation = new_pos.z;
        if let Ok(mut obj_guard) = object_arc.write() {
            let _ = obj_guard.set_position(&new_pos);
        }

        UPDATE_SLEEP_NONE
    }
}

impl BehaviorModuleInterface for TensileFormationUpdate {
    fn get_module_name(&self) -> &'static str {
        "TensileFormationUpdate"
    }
    fn get_update(&mut self) -> Option<&mut dyn UpdateModuleInterface> {
        Some(self)
    }
}

impl Snapshotable for TensileFormationUpdate {
    fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let mut version: u8 = 0;
        xfer.xfer_version(&mut version, 1)
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let mut version: game_engine::common::system::xfer::XferVersion = 1;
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

/// Glue that exposes TensileFormationUpdate through the common Module trait.
pub struct TensileFormationUpdateModule {
    behavior: TensileFormationUpdate,
    module_name_key: NameKeyType,
    module_data: game_engine::common::thing::module::ModuleDataHandle,
}

impl TensileFormationUpdateModule {
    pub fn new(
        behavior: TensileFormationUpdate,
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

    pub fn behavior_mut(&mut self) -> &mut TensileFormationUpdate {
        &mut self.behavior
    }
}

impl Snapshotable for TensileFormationUpdateModule {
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

impl Module for TensileFormationUpdateModule {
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
}

pub struct TensileFormationUpdateFactory;
impl TensileFormationUpdateFactory {
    pub fn create_behavior(
        thing: Arc<RwLock<GameObject>>,
        module_data: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Result<Box<dyn BehaviorModuleInterface>, Box<dyn std::error::Error + Send + Sync>> {
        Ok(Box::new(TensileFormationUpdate::new_with_module_data(thing, module_data)?))
    }
}

pub fn tensile_formation_update_data_factory(ini: Option<&mut INI>) -> Box<dyn EngineModuleData> {
    let mut data = TensileFormationUpdateModuleData::default();
    if let Some(ini) = ini {
        if let Err(err) = data.parse_from_ini(ini) {
            warn!(
                "Failed to parse TensileFormationUpdate module data at line {}: {}",
                ini.get_line_num(),
                err
            );
        }
    }
    Box::new(data)
}

pub fn tensile_formation_update_module_factory(
    thing: Arc<dyn ModuleThing>,
    module_data: game_engine::common::thing::module::ModuleDataHandle,
) -> Box<dyn Module> {
    assert!(module_data.is::<TensileFormationUpdateModuleData>());
    let owner_id = thing
        .as_object()
        .map(ModuleObject::get_object_id)
        .unwrap_or(INVALID_ID);
    let object =
        TheGameLogic::find_object_by_id(owner_id).expect("TensileFormationUpdate requires object");
    let behavior = TensileFormationUpdate::new_with_module_data(object, module_data.clone())
        .expect("TensileFormationUpdate failed to initialize");
    let module_name = AsciiString::from("TensileFormationUpdate");
    Box::new(TensileFormationUpdateModule::new(
        behavior,
        &module_name,
        module_data,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_cpp_constructor() {
        let data = TensileFormationUpdateModuleData::default();

        assert!(!data.enabled);
        assert_eq!(data.crack_sound.get_event_name(), "");
    }

    #[test]
    fn field_parsers_use_cpp_ini_token_handling() {
        let mut ini = INI::new();
        let mut data = TensileFormationUpdateModuleData::default();

        parse_enabled(&mut ini, &mut data, &["=", "yes"]).unwrap();
        parse_crack_sound(&mut ini, &mut data, &["=", "AvalancheCrack"]).unwrap();

        assert!(data.enabled);
        assert_eq!(data.crack_sound.get_event_name(), "AvalancheCrack");
    }

    #[test]
    fn crack_sound_none_clears_audio_event() {
        let mut ini = INI::new();
        let mut data = TensileFormationUpdateModuleData {
            crack_sound: AudioEventRts::new("AvalancheCrack"),
            ..Default::default()
        };

        parse_crack_sound(&mut ini, &mut data, &["=", "NONE"]).unwrap();

        assert_eq!(data.crack_sound.get_event_name(), "");
    }

    #[test]
    fn field_parsers_reject_missing_values() {
        let mut ini = INI::new();
        let mut data = TensileFormationUpdateModuleData::default();

        let enabled_err = parse_enabled(&mut ini, &mut data, &["="]).unwrap_err();
        let crack_err = parse_crack_sound(&mut ini, &mut data, &["="]).unwrap_err();

        assert!(matches!(enabled_err, INIError::InvalidData));
        assert!(matches!(crack_err, INIError::InvalidData));
    }
}
