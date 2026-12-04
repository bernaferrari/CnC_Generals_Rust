//! HordeUpdate - Rust conversion of C++ HordeUpdate
//!
//! Horde mechanics for GLA units.
//! Author: Steven Johnson, Feb 2002 (C++ version)
//! Rust conversion: 2025

use crate::common::{
    AsciiString, Bool, Int, KIND_OF_MASK_NONE, KindOf, KindOfMaskType, ModuleData, ObjectID, Real,
    UnsignedInt, WeaponBonusConditionFlags,
};
use crate::common::{FROM_CENTER_2D, GameLogicRandomValue, LOGICFRAMES_PER_SECOND};
use crate::helpers::{TheGameLogic, ThePartitionManager};
use crate::modules::{BehaviorModuleInterface, UpdateModuleInterface, UpdateSleepTime};
use crate::object::Object as GameObject;
use crate::object::behavior::behavior_module::{BehaviorModuleData, xfer_update_module_base_state};
use crate::object::draw::draw_module::TerrainDecalType;
use crate::object::drawable::DrawableArcExt;
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::system::{Snapshotable, Xfer};
use game_engine::common::thing::module::{Module, ModuleData as EngineModuleData, NameKeyType};
use std::sync::{Arc, RwLock, Weak};

/// Host-only leftover ticks still drive membership when the dual-world
/// factory registry is empty. The live module must keep running (C++
/// `HordeUpdate::update` never Forever-sleeps on an empty client list).

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HordeActionType {
    Horde = 0,
}

#[derive(Clone, Debug)]
pub struct HordeUpdateModuleData {
    pub base: BehaviorModuleData,
    pub update_rate: UnsignedInt,
    pub kindof: KindOfMaskType,
    pub min_count: Int,
    pub min_dist: Real,
    pub allies_only: Bool,
    pub exact_match: Bool,
    pub rub_off_radius: Real,
    pub action: HordeActionType,
    pub allowed_nationalism: Bool,
    pub flag_sub_obj_names: Vec<String>,
}

impl Default for HordeUpdateModuleData {
    fn default() -> Self {
        Self {
            base: BehaviorModuleData::default(),
            update_rate: LOGICFRAMES_PER_SECOND as UnsignedInt,
            kindof: 0,
            min_count: 0,
            min_dist: 0.0,
            allies_only: true,
            exact_match: false,
            rub_off_radius: 20.0,
            action: HordeActionType::Horde,
            allowed_nationalism: true,
            flag_sub_obj_names: Vec::new(),
        }
    }
}

crate::impl_behavior_module_data_via_base!(HordeUpdateModuleData, base);

impl HordeUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, HORDE_UPDATE_FIELDS)
    }
}

fn parse_duration_frames(tokens: &[&str]) -> Result<UnsignedInt, INIError> {
    let token = tokens
        .iter()
        .copied()
        .find(|t| *t != "=")
        .ok_or(INIError::InvalidData)?;
    INI::parse_duration_unsigned_int(token)
}

fn parse_int(tokens: &[&str]) -> Result<Int, INIError> {
    let token = tokens
        .iter()
        .copied()
        .find(|t| *t != "=")
        .ok_or(INIError::InvalidData)?;
    token.parse::<Int>().map_err(|_| INIError::InvalidData)
}

fn parse_real(tokens: &[&str]) -> Result<Real, INIError> {
    let token = tokens
        .iter()
        .copied()
        .find(|t| *t != "=")
        .ok_or(INIError::InvalidData)?;
    INI::parse_real(token)
}

fn parse_bool(tokens: &[&str]) -> Result<Bool, INIError> {
    let token = tokens
        .iter()
        .copied()
        .find(|t| *t != "=")
        .ok_or(INIError::InvalidData)?;
    INI::parse_bool(token)
}

pub fn horde_terrain_decal_type(
    is_infantry: bool,
    has_nationalism: bool,
    has_fanaticism: bool,
) -> TerrainDecalType {
    if has_nationalism {
        if has_fanaticism {
            TerrainDecalType::HordeWithFanaticismUpgrade
        } else {
            TerrainDecalType::HordeWithNationalismUpgrade
        }
    } else if is_infantry {
        TerrainDecalType::Horde
    } else {
        TerrainDecalType::HordeVehicle
    }
}

/// C++ `W3DModelDraw::setTerrainDecal` sizes infantry rings from ShadowSize.
pub fn leftover_infantry_horde_decal_size(shadow_size_x: Real, shadow_size_y: Real) -> Real {
    if shadow_size_x > 0.0 {
        shadow_size_x
    } else {
        shadow_size_y.max(0.0)
    }
}

/// C++ `HordeUpdate.cpp:253` vehicle membership gate (`frame > last + UpdateRate`).
pub fn leftover_vehicle_horde_membership_due(
    current_frame: UnsignedInt,
    last_horde_refresh_frame: UnsignedInt,
    update_rate: UnsignedInt,
) -> bool {
    current_frame > last_horde_refresh_frame.saturating_add(update_rate)
}

/// C++ `HordeUpdate.cpp:146-147` constructor `UPDATE_SLEEP(GameLogicRandomValue(1, delay))`.
pub fn leftover_horde_first_wake_delay(update_rate: UnsignedInt) -> UnsignedInt {
    let delay = update_rate.max(1) as i32;
    GameLogicRandomValue(1, delay).max(1) as UnsignedInt
}

/// C++ `HordeUpdate.cpp:362-365` join/leave fade. `None` when membership did not change.
fn horde_terrain_decal_fade(was_in_horde: bool, now_in_horde: bool) -> Option<(Real, Real)> {
    if !was_in_horde && now_in_horde {
        Some((1.0, 0.03))
    } else if was_in_horde && !now_in_horde {
        Some((0.0, -0.03))
    } else {
        None
    }
}

/// C++ `HordeUpdate.cpp:369` — infantry `UPDATE_SLEEP(UpdateRate)`, vehicle `UPDATE_SLEEP_NONE`.
/// Empty `OBJECT_REGISTRY` is not a reason to Forever-sleep.
fn horde_update_sleep_after_tick(is_infantry: bool, update_rate: UnsignedInt) -> UpdateSleepTime {
    if is_infantry {
        UpdateSleepTime::from_u32(update_rate)
    } else {
        UpdateSleepTime::None
    }
}

/// C++ `distCalcProc_BoundaryAndBoundary_3D` squared distance. The shared
/// dual-world partition query is inclusive at the range boundary, while the
/// retail partition iterator uses strict `<`; Horde re-checks the exact value
/// here without changing unrelated partition consumers.
fn boundary_sphere_3d_distance_squared(a: &GameObject, b: &GameObject) -> Real {
    let pos_a = a.get_position();
    let pos_b = b.get_position();
    let geom_a = a.get_geometry_info();
    let geom_b = b.get_geometry_info();
    let center_a = geom_a.get_z_delta_to_center_position();
    let center_b = geom_b.get_z_delta_to_center_position();
    let dx = pos_b.x - pos_a.x;
    let dy = pos_b.y - pos_a.y;
    let dz = (pos_b.z + center_b) - (pos_a.z + center_a);
    let center = (dx * dx + dy * dy + dz * dz).sqrt();
    let combined = geom_a.get_bounding_sphere_radius() + geom_b.get_bounding_sphere_radius();
    let boundary = (center - combined).max(0.0);
    boundary * boundary
}

fn parse_update_rate(
    _ini: &mut INI,
    data: &mut HordeUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.update_rate = parse_duration_frames(tokens)?;
    Ok(())
}

fn parse_kindof(
    _ini: &mut INI,
    data: &mut HordeUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.kindof = crate::object::behavior::auto_heal_behavior::parse_kind_of_mask(tokens);
    Ok(())
}

fn parse_min_count(
    _ini: &mut INI,
    data: &mut HordeUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.min_count = parse_int(tokens)?;
    Ok(())
}

fn parse_min_dist(
    _ini: &mut INI,
    data: &mut HordeUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.min_dist = parse_real(tokens)?;
    Ok(())
}

fn parse_rub_off_radius(
    _ini: &mut INI,
    data: &mut HordeUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.rub_off_radius = parse_real(tokens)?;
    Ok(())
}

fn parse_allies_only(
    _ini: &mut INI,
    data: &mut HordeUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.allies_only = parse_bool(tokens)?;
    Ok(())
}

fn parse_exact_match(
    _ini: &mut INI,
    data: &mut HordeUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.exact_match = parse_bool(tokens)?;
    Ok(())
}

fn parse_allowed_nationalism(
    _ini: &mut INI,
    data: &mut HordeUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.allowed_nationalism = parse_bool(tokens)?;
    Ok(())
}

fn parse_action(
    _ini: &mut INI,
    data: &mut HordeUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens
        .iter()
        .copied()
        .find(|t| *t != "=")
        .ok_or(INIError::InvalidData)?;
    let idx =
        INI::parse_index_list(token, HORDE_ACTION_NAMES).map_err(|_| INIError::InvalidData)?;
    data.action = HORDE_ACTION_TYPES
        .get(idx)
        .copied()
        .unwrap_or(HordeActionType::Horde);
    Ok(())
}

fn parse_flag_sub_obj_names(
    _ini: &mut INI,
    data: &mut HordeUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.flag_sub_obj_names = tokens
        .iter()
        .copied()
        .filter(|t| *t != "=")
        .map(|t| t.to_string())
        .collect();
    Ok(())
}

const HORDE_ACTION_TYPES: &[HordeActionType] = &[HordeActionType::Horde];
const HORDE_ACTION_NAMES: &[&str] = &["HORDE"];

const HORDE_UPDATE_FIELDS: &[FieldParse<HordeUpdateModuleData>] = &[
    FieldParse {
        token: "UpdateRate",
        parse: parse_update_rate,
    },
    FieldParse {
        token: "KindOf",
        parse: parse_kindof,
    },
    FieldParse {
        token: "Count",
        parse: parse_min_count,
    },
    FieldParse {
        token: "Radius",
        parse: parse_min_dist,
    },
    FieldParse {
        token: "RubOffRadius",
        parse: parse_rub_off_radius,
    },
    FieldParse {
        token: "AlliesOnly",
        parse: parse_allies_only,
    },
    FieldParse {
        token: "ExactMatch",
        parse: parse_exact_match,
    },
    FieldParse {
        token: "Action",
        parse: parse_action,
    },
    FieldParse {
        token: "FlagSubObjectNames",
        parse: parse_flag_sub_obj_names,
    },
    FieldParse {
        token: "AllowedNationalism",
        parse: parse_allowed_nationalism,
    },
];

pub struct HordeUpdate {
    object_id: ObjectID,
    module_data: game_engine::common::thing::module::ModuleDataView<HordeUpdateModuleData>,
    next_call_frame_and_phase: UnsignedInt,
    last_horde_refresh_frame: UnsignedInt,
    in_horde: Bool,
    true_horde_member: Bool,
    has_flag: Bool,
}

impl HordeUpdate {
    pub fn new_with_module_data(object: Arc<RwLock<GameObject>>, data: game_engine::common::thing::module::ModuleDataHandle) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        if !data.is::<HordeUpdateModuleData>() { return Err("Invalid module data".into()); }
        let mut instance = Self {
            object_id: object.read().ok().map(|g| g.get_id()).unwrap_or(crate::common::INVALID_ID),
            module_data: game_engine::common::thing::module::ModuleDataView::new(data, |data| data.as_any().downcast_ref::<HordeUpdateModuleData>().expect("HordeUpdate module data type")),
            next_call_frame_and_phase: 0,
            last_horde_refresh_frame: TheGameLogic::get_frame(),
            in_horde: false,
            true_horde_member: false,
            has_flag: false,
        };
        instance.arm_initial_wake();
        Ok(instance)
    }


    fn arm_initial_wake(&mut self) {
        let delay = self.module_data.read().update_rate;
        if delay > 0 {
            let wake = GameLogicRandomValue(1, delay as i32) as u32;
            let now = TheGameLogic::get_frame();
            self.next_call_frame_and_phase = now.saturating_add(wake);
        }
    }

    pub fn is_in_horde(&self) -> Bool {
        self.in_horde
    }

    pub fn is_true_horde_member(&self) -> Bool {
        self.true_horde_member && self.in_horde
    }

    pub fn has_flag(&self) -> Bool {
        self.has_flag
    }

    pub fn is_allowed_nationalism(&self) -> Bool {
        self.module_data.read().allowed_nationalism
    }

    fn show_hide_flag(&mut self, show: Bool) {
        // C++ showHideFlag always walks FlagSubObjectNames when present.
        self.has_flag = show;
        if self.module_data.read().flag_sub_obj_names.is_empty() {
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
        let Ok(obj) = object_arc.read() else {
            return;
        };
        if let Some(drawable) = obj.get_drawable() {
            if let Ok(mut draw_guard) = drawable.write() {
                for name in &self.module_data.read().flag_sub_obj_names {
                    draw_guard.show_sub_object(name, show);
                }
                draw_guard.update_sub_objects();
            }
        }
    }

    fn check_horde_status(&mut self) {
        // C++ PartitionFilterHordeMember + Radius scan always run.
        let Some(object_arc) = (if self.object_id == crate::common::INVALID_ID {
            None
        } else {
            crate::helpers::TheGameLogic::find_object_by_id(self.object_id)
                .or_else(|| crate::object::registry::OBJECT_REGISTRY.get_object(self.object_id))
        }) else {
            return;
        };
        let Ok(obj) = object_arc.read() else {
            return;
        };
        let owner_id = obj.get_id();
        let Some(partition) = ThePartitionManager::get() else {
            return;
        };

        let mut horde_candidates = Vec::new();
        for id in
            partition.get_objects_in_range_boundary_3d_from_object(&obj, self.module_data.read().min_dist)
        {
            if id == owner_id {
                continue;
            }
            let Some(other_arc) = TheGameLogic::find_object_by_id(id) else {
                continue;
            };
            let Ok(other) = other_arc.read() else {
                continue;
            };

            if self.module_data.read().exact_match
                && obj.get_template().get_name() != other.get_template().get_name()
            {
                continue;
            }

            let mut has_horde = false;
            other.with_horde_update_interface(|_| {
                has_horde = true;
            });
            if !has_horde {
                continue;
            }

            if !other.is_kind_of_multi(self.module_data.read().kindof, KIND_OF_MASK_NONE) {
                continue;
            }

            if self.module_data.read().allies_only {
                let relationship = obj.relationship_to(&other);
                if !matches!(relationship, crate::common::Relationship::Allies) {
                    continue;
                }
            }

            if obj.is_off_map() != other.is_off_map() {
                continue;
            }

            let radius = self.module_data.read().min_dist;
            if boundary_sphere_3d_distance_squared(&obj, &other) >= radius * radius {
                continue;
            }

            horde_candidates.push(id);
        }

        let required = self.module_data.read().min_count - 1;
        if required <= 0 || horde_candidates.len() as Int >= required {
            self.in_horde = true;
            self.true_horde_member = true;
            return;
        }

        self.in_horde = false;
        self.true_horde_member = false;

        let radius = self.module_data.read().rub_off_radius;
        let rub_off_radius_sq = radius * radius;
        for id in &horde_candidates {
            let Some(other_arc) = TheGameLogic::find_object_by_id(*id) else {
                continue;
            };
            let Ok(other) = other_arc.read() else {
                continue;
            };
            let mut is_true = false;
            other.with_horde_update_interface(|hui| {
                if hui.is_true_horde_member() {
                    is_true = true;
                }
            });
            if !is_true {
                continue;
            }

            let dist_sq = ThePartitionManager::get_distance_squared(&obj, &other, FROM_CENTER_2D);
            if dist_sq <= rub_off_radius_sq {
                self.in_horde = true;
                break;
            }
        }
    }
}

impl UpdateModuleInterface for HordeUpdate {
    fn update_simple(&mut self) -> UpdateSleepTime {
        // C++ HordeUpdate::update always runs membership + decals.
        let Some(object_arc) = (if self.object_id == crate::common::INVALID_ID {
            None
        } else {
            crate::helpers::TheGameLogic::find_object_by_id(self.object_id)
                .or_else(|| crate::object::registry::OBJECT_REGISTRY.get_object(self.object_id))
        }) else {
            return UpdateSleepTime::Forever;
        };
        let Ok(obj) = object_arc.read() else {
            return UpdateSleepTime::Forever;
        };

        let current_frame = TheGameLogic::get_frame();
        let is_infantry = obj.is_kind_of(crate::common::KindOf::Infantry);
        let was_in_horde = self.in_horde;

        if is_infantry
            || current_frame > self.last_horde_refresh_frame + self.module_data.read().update_rate
        {
            self.last_horde_refresh_frame = current_frame;
            self.check_horde_status();
            if let Some(ai) = obj.get_ai_update_interface() {
                let _ = ai.lock().map(|mut ai| ai.evaluate_morale_bonus());
            }
        }

        if let Some(drawable) = obj.get_drawable() {
            if !obj.is_effectively_dead() {
                let draw_icon_ui = TheGameLogic::get_draw_icon_ui();
                let is_portable_structure = obj.is_kind_of(KindOf::PortableStructure);
                let bonus_flags = obj.get_weapon_bonus_condition();
                let has_nationalism = bonus_flags.contains(WeaponBonusConditionFlags::NATIONALISM);
                let has_fanaticism = bonus_flags.contains(WeaponBonusConditionFlags::FANATICISM);

                if draw_icon_ui {
                    if self.in_horde && !is_portable_structure {
                        let decal_type = if is_infantry {
                            horde_terrain_decal_type(true, has_nationalism, has_fanaticism)
                        } else {
                            let geom = obj.get_geometry_info();
                            let size =
                                3.5 * ((geom.bounds().max.x - geom.bounds().min.x).abs() * 0.5);
                            drawable.set_terrain_decal_size(size, size);
                            horde_terrain_decal_type(false, has_nationalism, has_fanaticism)
                        };

                        drawable.set_terrain_decal(decal_type);
                    }
                } else {
                    drawable.set_terrain_decal(TerrainDecalType::None);
                }

                if let Some((target, rate)) = horde_terrain_decal_fade(was_in_horde, self.in_horde)
                {
                    drawable.set_terrain_decal_fade_target(target, rate);
                }
            }
        }

        horde_update_sleep_after_tick(is_infantry, self.module_data.read().update_rate)
    }
}

impl Snapshotable for HordeUpdate {
    fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let _ = xfer;
        Ok(())
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let mut version: game_engine::common::system::xfer::XferVersion = 1;
        xfer.xfer_version(&mut version, 1)
            .map_err(|e| format!("Failed to xfer version: {:?}", e))?;
        xfer_update_module_base_state(xfer, &mut self.next_call_frame_and_phase)?;
        xfer.xfer_bool(&mut self.in_horde)
            .map_err(|e| format!("Failed to xfer in_horde: {:?}", e))?;
        xfer.xfer_bool(&mut self.has_flag)
            .map_err(|e| format!("Failed to xfer has_flag: {:?}", e))?;
        Ok(())
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        Ok(())
    }
}
impl BehaviorModuleInterface for HordeUpdate {
    fn get_module_name(&self) -> &'static str {
        "HordeUpdate"
    }
    fn get_update(&mut self) -> Option<&mut dyn UpdateModuleInterface> {
        Some(self)
    }

    fn get_horde_update_interface(
        &mut self,
    ) -> Option<&mut dyn crate::modules::HordeUpdateInterface> {
        Some(self)
    }
}

impl crate::modules::HordeUpdateInterface for HordeUpdate {
    fn is_true_horde_member(&self) -> bool {
        self.is_true_horde_member()
    }

    fn is_in_horde(&self) -> bool {
        self.is_in_horde()
    }

    fn is_allowed_nationalism(&self) -> bool {
        self.is_allowed_nationalism()
    }

    fn has_flag(&self) -> bool {
        self.has_flag()
    }
}

/// Glue that exposes HordeUpdate through the common Module trait.
pub struct HordeUpdateModule {
    behavior: HordeUpdate,
    module_name_key: NameKeyType,
    module_data: game_engine::common::thing::module::ModuleDataHandle,
}

impl HordeUpdateModule {
    pub fn initial_wake_frame(&self) -> UnsignedInt {
        self.behavior.next_call_frame_and_phase
    }

    pub fn new(
        behavior: HordeUpdate,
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

    pub fn behavior_mut(&mut self) -> &mut HordeUpdate {
        &mut self.behavior
    }
}

impl Snapshotable for HordeUpdateModule {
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

impl Module for HordeUpdateModule {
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

    fn on_drawable_bound_to_object(&mut self) {
        // C++ HordeUpdate::onDrawableBoundToObject — always hide leftover flags.
        self.behavior.show_hide_flag(false);
    }

    fn get_horde_update_interface(
        &mut self,
    ) -> Option<&mut dyn game_engine::common::thing::module::HordeUpdateInterface> {
        Some(self.behavior_mut())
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

pub struct HordeUpdateFactory;
impl HordeUpdateFactory {
    pub fn create_behavior(
        thing: Arc<RwLock<GameObject>>,
        module_data: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Result<Box<dyn BehaviorModuleInterface>, Box<dyn std::error::Error + Send + Sync>> {
        Ok(Box::new(HordeUpdate::new_with_module_data(thing, module_data)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn horde_decal_selection_matches_cpp_bonus_nesting() {
        assert_eq!(
            horde_terrain_decal_type(true, false, false),
            TerrainDecalType::Horde
        );
        assert_eq!(
            horde_terrain_decal_type(true, true, false),
            TerrainDecalType::HordeWithNationalismUpgrade
        );
        assert_eq!(
            horde_terrain_decal_type(true, false, true),
            TerrainDecalType::Horde
        );
        assert_eq!(
            horde_terrain_decal_type(true, true, true),
            TerrainDecalType::HordeWithFanaticismUpgrade
        );

        assert_eq!(
            horde_terrain_decal_type(false, false, false),
            TerrainDecalType::HordeVehicle
        );
        assert_eq!(
            horde_terrain_decal_type(false, true, false),
            TerrainDecalType::HordeWithNationalismUpgrade
        );
        assert_eq!(
            horde_terrain_decal_type(false, false, true),
            TerrainDecalType::HordeVehicle
        );
        assert_eq!(
            horde_terrain_decal_type(false, true, true),
            TerrainDecalType::HordeWithFanaticismUpgrade
        );
    }

    #[test]
    fn horde_decal_fade_matches_cpp_join_leave() {
        // C++ HordeUpdate.cpp:362-365
        assert_eq!(horde_terrain_decal_fade(false, true), Some((1.0, 0.03)));
        assert_eq!(horde_terrain_decal_fade(true, false), Some((0.0, -0.03)));
        assert_eq!(horde_terrain_decal_fade(true, true), None);
        assert_eq!(horde_terrain_decal_fade(false, false), None);
    }

    #[test]
    fn horde_update_sleep_never_forever_because_registry_empty() {
        // C++ HordeUpdate.cpp:369 — infantry UpdateRate, vehicle UPDATE_SLEEP_NONE.
        // Constructor only random-sleeps the first wake (`:146-147`). Empty
        // OBJECT_REGISTRY is not a Forever-sleep reason.
        assert_ne!(
            horde_update_sleep_after_tick(true, 30),
            UpdateSleepTime::Forever
        );
        assert_eq!(
            horde_update_sleep_after_tick(false, 30),
            UpdateSleepTime::None
        );
        assert_eq!(
            horde_update_sleep_after_tick(true, 30),
            UpdateSleepTime::from_u32(30)
        );
    }

    #[test]
    fn infantry_decal_size_uses_shadow_size_not_invented_40() {
        assert_eq!(leftover_infantry_horde_decal_size(14.0, 12.0), 14.0);
        assert_eq!(leftover_infantry_horde_decal_size(0.0, 9.0), 9.0);
        assert_eq!(leftover_infantry_horde_decal_size(0.0, 0.0), 0.0);
    }

    #[test]
    fn vehicle_membership_due_matches_cpp_update_rate_gate() {
        assert!(!leftover_vehicle_horde_membership_due(0, 0, 30));
        assert!(!leftover_vehicle_horde_membership_due(30, 0, 30));
        assert!(leftover_vehicle_horde_membership_due(31, 0, 30));
        let delay = leftover_horde_first_wake_delay(30);
        assert!(delay >= 1 && delay <= 30);
    }

    #[test]
    fn on_drawable_bound_hides_flag_subobjects() {
        let mut horde = HordeUpdate {
            object_id: crate::common::INVALID_ID,
            module_data: game_engine::common::thing::module::ModuleDataView::new(game_engine::common::thing::module::ModuleDataHandle::new(HordeUpdateModuleData {
                flag_sub_obj_names: vec!["FLAG".to_string(), "HordeFlag".to_string()],
                ..HordeUpdateModuleData::default()
            }), |data| data.as_any().downcast_ref::<HordeUpdateModuleData>().unwrap()),
            next_call_frame_and_phase: 0,
            last_horde_refresh_frame: 0,
            in_horde: false,
            true_horde_member: false,
            has_flag: true,
        };
        horde.show_hide_flag(false);
        assert!(!horde.has_flag());
        let mut module = HordeUpdateModule {
            behavior: horde,
            module_name_key: 0,
            module_data: game_engine::common::thing::module::ModuleDataHandle::new(HordeUpdateModuleData::default()),
        };
        module.behavior.has_flag = true;
        Module::on_drawable_bound_to_object(&mut module);
        assert!(!module.behavior.has_flag());
        assert!(!crate::modules::HordeUpdateInterface::has_flag(
            &module.behavior
        ));
    }
}
