////////////////////////////////////////////////////////////////////////////////
//                                                                            //
//  (c) 2001-2003 Electronic Arts Inc.                                       //
//                                                                            //
////////////////////////////////////////////////////////////////////////////////

//! FILE: ini_terrain_bridge.rs
//! Author: Colin Day, December 2001 (Converted to Rust)
//! Desc:   Terrain bridge INI loading

use crate::common::ascii_string::AsciiString;
use crate::common::ini::{FieldParse, INI, INIError};
use crate::debug_assert_crash;
use parking_lot::RwLock;
use std::collections::HashMap;
use std::sync::Arc;

pub const BODYDAMAGETYPE_COUNT: usize = 5;
pub const MAX_BRIDGE_BODY_FX: usize = 3;

fn parse_body_damage_type(value: &str) -> Result<usize, INIError> {
    match value.trim().to_ascii_lowercase().as_str() {
        "pristine" => Ok(0),
        "light" => Ok(1),
        "medium" => Ok(2),
        "heavy" => Ok(3),
        "critical" => Ok(4),
        _ => value
            .parse::<usize>()
            .ok()
            .filter(|v| *v < BODYDAMAGETYPE_COUNT)
            .ok_or(INIError::InvalidData),
    }
}

struct BridgeParseContext {
    bridge: TerrainRoadType,
    properties: HashMap<String, String>,
}

impl BridgeParseContext {
    fn new(name: AsciiString) -> Self {
        Self {
            bridge: TerrainRoadType::new_bridge(name),
            properties: HashMap::new(),
        }
    }
}

fn store_property(
    ctx: &mut BridgeParseContext,
    key: &str,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = tokens
        .iter()
        .copied()
        .filter(|token| *token != "=")
        .collect::<Vec<_>>()
        .join(" ");

    if value.is_empty() {
        return Err(INIError::InvalidData);
    }

    ctx.properties.insert(key.to_string(), value);
    Ok(())
}

macro_rules! bridge_property_parser {
    ($fn_name:ident, $key:expr) => {
        #[allow(dead_code)]
        fn $fn_name(
            _: &mut INI,
            ctx: &mut BridgeParseContext,
            tokens: &[&str],
        ) -> Result<(), INIError> {
            store_property(ctx, $key, tokens)
        }
    };
}

bridge_property_parser!(parse_material_field, "Material");
bridge_property_parser!(parse_texture_field, "Texture");
bridge_property_parser!(parse_model_field, "Model");
bridge_property_parser!(parse_width_field, "Width");
bridge_property_parser!(parse_height_field, "Height");
bridge_property_parser!(parse_length_field, "Length");
bridge_property_parser!(parse_max_span_field, "MaxSpan");
bridge_property_parser!(parse_health_field, "Health");
bridge_property_parser!(parse_armor_field, "Armor");
bridge_property_parser!(parse_can_be_destroyed_field, "CanBeDestroyed");
bridge_property_parser!(parse_can_be_repaired_field, "CanBeRepaired");
bridge_property_parser!(parse_construction_time_field, "ConstructionTime");
bridge_property_parser!(parse_construction_cost_field, "ConstructionCost");
bridge_property_parser!(parse_movement_speed_modifier_field, "MovementSpeedModifier");
bridge_property_parser!(parse_supports_infantry_field, "SupportsInfantry");
bridge_property_parser!(parse_supports_vehicles_field, "SupportsVehicles");
bridge_property_parser!(parse_supports_tanks_field, "SupportsTanks");
bridge_property_parser!(parse_supports_aircraft_field, "SupportsAircraft");
bridge_property_parser!(parse_sound_effect_walking_field, "SoundEffectWalking");
bridge_property_parser!(parse_sound_effect_driving_field, "SoundEffectDriving");
bridge_property_parser!(
    parse_sound_effect_destruction_field,
    "SoundEffectDestruction"
);
bridge_property_parser!(
    parse_particle_effect_destruction_field,
    "ParticleEffectDestruction"
);
bridge_property_parser!(parse_bridge_scale_field, "BridgeScale");
bridge_property_parser!(parse_radar_color_field, "RadarColor");
bridge_property_parser!(parse_bridge_model_name_field, "BridgeModelName");
bridge_property_parser!(
    parse_bridge_model_name_damaged_field,
    "BridgeModelNameDamaged"
);
bridge_property_parser!(
    parse_bridge_model_name_really_damaged_field,
    "BridgeModelNameReallyDamaged"
);
bridge_property_parser!(
    parse_bridge_model_name_broken_field,
    "BridgeModelNameBroken"
);
bridge_property_parser!(parse_texture_damaged_field, "TextureDamaged");
bridge_property_parser!(parse_texture_really_damaged_field, "TextureReallyDamaged");
bridge_property_parser!(parse_texture_broken_field, "TextureBroken");
bridge_property_parser!(parse_tower_from_left_field, "TowerObjectNameFromLeft");
bridge_property_parser!(parse_tower_from_right_field, "TowerObjectNameFromRight");
bridge_property_parser!(parse_tower_to_left_field, "TowerObjectNameToLeft");
bridge_property_parser!(parse_tower_to_right_field, "TowerObjectNameToRight");
bridge_property_parser!(parse_scaffold_object_field, "ScaffoldObjectName");
bridge_property_parser!(
    parse_scaffold_support_object_field,
    "ScaffoldSupportObjectName"
);
bridge_property_parser!(
    parse_transition_effects_height_field,
    "TransitionEffectsHeight"
);
bridge_property_parser!(parse_num_fx_per_type_field, "NumFXPerType");

/// Bridge construction materials
#[derive(Debug, Clone, PartialEq)]
pub enum BridgeMaterial {
    Wood,
    Stone,
    Steel,
    Concrete,
    Rope,
    Custom(String),
}

impl BridgeMaterial {
    pub fn from_string(s: &str) -> Self {
        match s.to_lowercase().as_str() {
            "wood" => Self::Wood,
            "stone" => Self::Stone,
            "steel" => Self::Steel,
            "concrete" => Self::Concrete,
            "rope" => Self::Rope,
            _ => Self::Custom(s.to_string()),
        }
    }

    pub fn as_str(&self) -> &str {
        match self {
            Self::Wood => "Wood",
            Self::Stone => "Stone",
            Self::Steel => "Steel",
            Self::Concrete => "Concrete",
            Self::Rope => "Rope",
            Self::Custom(name) => name,
        }
    }
}

fn parse_f32_field(field_name: &str, value: &str) -> Result<f32, String> {
    value
        .parse::<f32>()
        .map_err(|e| format!("{}: invalid real value '{}': {}", field_name, value, e))
}

fn parse_usize_field(field_name: &str, value: &str) -> Result<usize, String> {
    value
        .parse::<usize>()
        .map_err(|e| format!("{}: invalid integer value '{}': {}", field_name, value, e))
}

fn parse_rgb_color_field(field_name: &str, value: &str) -> Result<(), String> {
    let parts: Vec<&str> = value.split_whitespace().collect();
    if parts.len() != 3 {
        return Err(format!(
            "{}: invalid RGB color '{}': expected three components",
            field_name, value
        ));
    }
    for part in parts {
        part.parse::<f32>()
            .map_err(|e| format!("{}: invalid RGB component '{}': {}", field_name, part, e))?;
    }
    Ok(())
}

/// Bridge connection points
#[derive(Debug, Clone)]
pub struct BridgeConnectionPoint {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub orientation: f32, // Angle in radians
}

impl Default for BridgeConnectionPoint {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            orientation: 0.0,
        }
    }
}

/// Terrain road type definition (includes bridges)
#[derive(Debug, Clone)]
pub struct TerrainRoadType {
    pub name: AsciiString,
    pub is_bridge: bool,
    pub material: BridgeMaterial,
    pub texture_name: AsciiString,
    pub model_name: AsciiString,
    pub width: f32,
    pub road_width_in_texture: f32,
    pub height: f32,
    pub length: f32,
    pub max_span: f32,
    pub health: f32,
    pub armor: f32,
    pub can_be_destroyed: bool,
    pub can_be_repaired: bool,
    pub construction_time: f32,
    pub construction_cost: u32,
    pub sound_effect_walking: AsciiString,
    pub sound_effect_driving: AsciiString,
    pub sound_effect_destruction: AsciiString,
    pub particle_effect_destruction: AsciiString,
    pub connection_points: Vec<BridgeConnectionPoint>,
    pub movement_speed_modifier: f32,
    pub supports_infantry: bool,
    pub supports_vehicles: bool,
    pub supports_tanks: bool,
    pub supports_aircraft: bool,
    pub bridge_scale: f32,
    pub scaffold_object_name: AsciiString,
    pub scaffold_support_object_name: AsciiString,
    pub radar_color: AsciiString,
    pub transition_effects_height: f32,
    pub num_fx_per_type: usize,
    pub bridge_model_name_damaged: AsciiString,
    pub bridge_model_name_really_damaged: AsciiString,
    pub bridge_model_name_broken: AsciiString,
    pub texture_damaged: AsciiString,
    pub texture_really_damaged: AsciiString,
    pub texture_broken: AsciiString,
    pub tower_object_name_from_left: AsciiString,
    pub tower_object_name_from_right: AsciiString,
    pub tower_object_name_to_left: AsciiString,
    pub tower_object_name_to_right: AsciiString,
    pub properties: HashMap<String, String>,
    pub damage_to_fx_string: [[AsciiString; MAX_BRIDGE_BODY_FX]; BODYDAMAGETYPE_COUNT],
    pub damage_to_ocl_string: [[AsciiString; MAX_BRIDGE_BODY_FX]; BODYDAMAGETYPE_COUNT],
    pub repair_to_fx_string: [[AsciiString; MAX_BRIDGE_BODY_FX]; BODYDAMAGETYPE_COUNT],
    pub repair_to_ocl_string: [[AsciiString; MAX_BRIDGE_BODY_FX]; BODYDAMAGETYPE_COUNT],
    pub damage_to_sound_string: [AsciiString; BODYDAMAGETYPE_COUNT],
    pub repair_to_sound_string: [AsciiString; BODYDAMAGETYPE_COUNT],
}

impl TerrainRoadType {
    pub fn new_bridge(name: AsciiString) -> Self {
        Self {
            name,
            is_bridge: true,
            material: BridgeMaterial::Wood,
            texture_name: AsciiString::from(""),
            model_name: AsciiString::from(""),
            width: 10.0,
            road_width_in_texture: 0.0,
            height: 5.0,
            length: 50.0,
            max_span: 100.0,
            health: 1000.0,
            armor: 100.0,
            can_be_destroyed: true,
            can_be_repaired: true,
            construction_time: 30.0,
            construction_cost: 500,
            sound_effect_walking: AsciiString::from(""),
            sound_effect_driving: AsciiString::from(""),
            sound_effect_destruction: AsciiString::from(""),
            particle_effect_destruction: AsciiString::from(""),
            connection_points: Vec::new(),
            movement_speed_modifier: 1.0,
            supports_infantry: true,
            supports_vehicles: true,
            supports_tanks: true,
            supports_aircraft: false,
            bridge_scale: 1.0,
            scaffold_object_name: AsciiString::from(""),
            scaffold_support_object_name: AsciiString::from(""),
            radar_color: AsciiString::from(""),
            transition_effects_height: 0.0,
            num_fx_per_type: 0,
            bridge_model_name_damaged: AsciiString::from(""),
            bridge_model_name_really_damaged: AsciiString::from(""),
            bridge_model_name_broken: AsciiString::from(""),
            texture_damaged: AsciiString::from(""),
            texture_really_damaged: AsciiString::from(""),
            texture_broken: AsciiString::from(""),
            tower_object_name_from_left: AsciiString::from(""),
            tower_object_name_from_right: AsciiString::from(""),
            tower_object_name_to_left: AsciiString::from(""),
            tower_object_name_to_right: AsciiString::from(""),
            properties: HashMap::new(),
            damage_to_fx_string: Default::default(),
            damage_to_ocl_string: Default::default(),
            repair_to_fx_string: Default::default(),
            repair_to_ocl_string: Default::default(),
            damage_to_sound_string: empty_ascii_array(),
            repair_to_sound_string: empty_ascii_array(),
        }
    }

    pub fn new_road(name: AsciiString) -> Self {
        Self {
            name,
            is_bridge: false,
            material: BridgeMaterial::Stone,
            texture_name: AsciiString::from(""),
            model_name: AsciiString::from(""),
            width: 8.0,
            road_width_in_texture: 0.0,
            height: 0.5,
            length: 0.0, // Roads are continuous
            max_span: 0.0,
            health: 500.0,
            armor: 50.0,
            can_be_destroyed: false,
            can_be_repaired: false,
            construction_time: 10.0,
            construction_cost: 100,
            sound_effect_walking: AsciiString::from(""),
            sound_effect_driving: AsciiString::from(""),
            sound_effect_destruction: AsciiString::from(""),
            particle_effect_destruction: AsciiString::from(""),
            connection_points: Vec::new(),
            movement_speed_modifier: 1.2, // Roads are faster
            supports_infantry: true,
            supports_vehicles: true,
            supports_tanks: true,
            supports_aircraft: false,
            bridge_scale: 1.0,
            scaffold_object_name: AsciiString::from(""),
            scaffold_support_object_name: AsciiString::from(""),
            radar_color: AsciiString::from(""),
            transition_effects_height: 0.0,
            num_fx_per_type: 0,
            bridge_model_name_damaged: AsciiString::from(""),
            bridge_model_name_really_damaged: AsciiString::from(""),
            bridge_model_name_broken: AsciiString::from(""),
            texture_damaged: AsciiString::from(""),
            texture_really_damaged: AsciiString::from(""),
            texture_broken: AsciiString::from(""),
            tower_object_name_from_left: AsciiString::from(""),
            tower_object_name_from_right: AsciiString::from(""),
            tower_object_name_to_left: AsciiString::from(""),
            tower_object_name_to_right: AsciiString::from(""),
            properties: HashMap::new(),
            damage_to_fx_string: Default::default(),
            damage_to_ocl_string: Default::default(),
            repair_to_fx_string: Default::default(),
            repair_to_ocl_string: Default::default(),
            damage_to_sound_string: empty_ascii_array(),
            repair_to_sound_string: empty_ascii_array(),
        }
    }

    /// Update bridge from properties
    pub fn update_from_properties(
        &mut self,
        properties: &HashMap<String, String>,
    ) -> Result<(), String> {
        for (key, value) in properties {
            match key.as_str() {
                "Material" => {
                    self.material = BridgeMaterial::from_string(value);
                }
                "Texture" => {
                    self.texture_name = AsciiString::from(value);
                }
                "Model" => {
                    self.model_name = AsciiString::from(value);
                }
                "Width" => {
                    if let Ok(width) = value.parse::<f32>() {
                        self.width = width;
                    }
                }
                "Height" => {
                    if let Ok(height) = value.parse::<f32>() {
                        self.height = height;
                    }
                }
                "Length" => {
                    if let Ok(length) = value.parse::<f32>() {
                        self.length = length;
                    }
                }
                "MaxSpan" => {
                    if let Ok(span) = value.parse::<f32>() {
                        self.max_span = span;
                    }
                }
                "Health" => {
                    if let Ok(health) = value.parse::<f32>() {
                        self.health = health;
                    }
                }
                "Armor" => {
                    if let Ok(armor) = value.parse::<f32>() {
                        self.armor = armor;
                    }
                }
                "CanBeDestroyed" => {
                    if let Ok(destroyable) = parse_bool(value) {
                        self.can_be_destroyed = destroyable;
                    }
                }
                "CanBeRepaired" => {
                    if let Ok(repairable) = parse_bool(value) {
                        self.can_be_repaired = repairable;
                    }
                }
                "ConstructionTime" => {
                    if let Ok(time) = value.parse::<f32>() {
                        self.construction_time = time;
                    }
                }
                "ConstructionCost" => {
                    if let Ok(cost) = value.parse::<u32>() {
                        self.construction_cost = cost;
                    }
                }
                "MovementSpeedModifier" => {
                    if let Ok(modifier) = value.parse::<f32>() {
                        self.movement_speed_modifier = modifier;
                    }
                }
                "SupportsInfantry" => {
                    if let Ok(supports) = parse_bool(value) {
                        self.supports_infantry = supports;
                    }
                }
                "SupportsVehicles" => {
                    if let Ok(supports) = parse_bool(value) {
                        self.supports_vehicles = supports;
                    }
                }
                "SupportsTanks" => {
                    if let Ok(supports) = parse_bool(value) {
                        self.supports_tanks = supports;
                    }
                }
                "SupportsAircraft" => {
                    if let Ok(supports) = parse_bool(value) {
                        self.supports_aircraft = supports;
                    }
                }
                "SoundEffectWalking" => {
                    self.sound_effect_walking = AsciiString::from(value);
                }
                "SoundEffectDriving" => {
                    self.sound_effect_driving = AsciiString::from(value);
                }
                "SoundEffectDestruction" => {
                    self.sound_effect_destruction = AsciiString::from(value);
                }
                "ParticleEffectDestruction" => {
                    self.particle_effect_destruction = AsciiString::from(value);
                }
                "BridgeScale" => {
                    self.bridge_scale = parse_f32_field(key, value)?;
                }
                "RadarColor" => {
                    self.radar_color = AsciiString::from(value);
                }
                "TransitionEffectsHeight" => {
                    self.transition_effects_height = parse_f32_field(key, value)?;
                }
                "NumFXPerType" => {
                    self.num_fx_per_type = parse_usize_field(key, value)?;
                }
                "BridgeModelName" => {
                    self.model_name = AsciiString::from(value);
                }
                "BridgeModelNameDamaged" => {
                    self.bridge_model_name_damaged = AsciiString::from(value);
                }
                "BridgeModelNameReallyDamaged" => {
                    self.bridge_model_name_really_damaged = AsciiString::from(value);
                }
                "BridgeModelNameBroken" => {
                    self.bridge_model_name_broken = AsciiString::from(value);
                }
                "TextureDamaged" => {
                    self.texture_damaged = AsciiString::from(value);
                }
                "TextureReallyDamaged" => {
                    self.texture_really_damaged = AsciiString::from(value);
                }
                "TextureBroken" => {
                    self.texture_broken = AsciiString::from(value);
                }
                "TowerObjectNameFromLeft" => {
                    self.tower_object_name_from_left = AsciiString::from(value);
                }
                "TowerObjectNameFromRight" => {
                    self.tower_object_name_from_right = AsciiString::from(value);
                }
                "TowerObjectNameToLeft" => {
                    self.tower_object_name_to_left = AsciiString::from(value);
                }
                "TowerObjectNameToRight" => {
                    self.tower_object_name_to_right = AsciiString::from(value);
                }
                "ScaffoldObjectName" => {
                    self.scaffold_object_name = AsciiString::from(value);
                }
                "ScaffoldSupportObjectName" => {
                    self.scaffold_support_object_name = AsciiString::from(value);
                }
                _ => {
                    // Store unknown properties
                    self.properties.insert(key.clone(), value.clone());
                }
            }
        }

        Ok(())
    }

    pub fn get_name(&self) -> &AsciiString {
        &self.name
    }

    pub fn is_bridge(&self) -> bool {
        self.is_bridge
    }

    pub fn is_valid(&self) -> bool {
        !self.name.is_empty() && self.width > 0.0
    }

    pub fn get_damage_to_fx_string(&self, state: usize, index: usize) -> Option<AsciiString> {
        if state >= BODYDAMAGETYPE_COUNT || index >= MAX_BRIDGE_BODY_FX {
            return None;
        }
        let value = &self.damage_to_fx_string[state][index];
        if value.is_empty() {
            None
        } else {
            Some(value.clone())
        }
    }

    pub fn get_damage_to_ocl_string(&self, state: usize, index: usize) -> Option<AsciiString> {
        if state >= BODYDAMAGETYPE_COUNT || index >= MAX_BRIDGE_BODY_FX {
            return None;
        }
        let value = &self.damage_to_ocl_string[state][index];
        if value.is_empty() {
            None
        } else {
            Some(value.clone())
        }
    }

    pub fn get_repaired_to_fx_string(&self, state: usize, index: usize) -> Option<AsciiString> {
        if state >= BODYDAMAGETYPE_COUNT || index >= MAX_BRIDGE_BODY_FX {
            return None;
        }
        let value = &self.repair_to_fx_string[state][index];
        if value.is_empty() {
            None
        } else {
            Some(value.clone())
        }
    }

    pub fn get_repaired_to_ocl_string(&self, state: usize, index: usize) -> Option<AsciiString> {
        if state >= BODYDAMAGETYPE_COUNT || index >= MAX_BRIDGE_BODY_FX {
            return None;
        }
        let value = &self.repair_to_ocl_string[state][index];
        if value.is_empty() {
            None
        } else {
            Some(value.clone())
        }
    }

    pub fn get_damage_to_sound_string(&self, state: usize) -> Option<AsciiString> {
        if state >= BODYDAMAGETYPE_COUNT {
            return None;
        }
        let value = &self.damage_to_sound_string[state];
        if value.is_empty() {
            None
        } else {
            Some(value.clone())
        }
    }

    pub fn get_repaired_to_sound_string(&self, state: usize) -> Option<AsciiString> {
        if state >= BODYDAMAGETYPE_COUNT {
            return None;
        }
        let value = &self.repair_to_sound_string[state];
        if value.is_empty() {
            None
        } else {
            Some(value.clone())
        }
    }

}

/// Terrain roads manager - manages both roads and bridges
#[derive(Debug)]
pub struct TerrainRoads {
    pub road_types: HashMap<String, TerrainRoadType>,
}

impl TerrainRoads {
    pub fn new() -> Self {
        Self {
            road_types: HashMap::new(),
        }
    }

    /// Find a bridge by name
    pub fn find_bridge(&self, name: &AsciiString) -> Option<&TerrainRoadType> {
        self.road_types
            .get(name.as_str())
            .filter(|road| road.is_bridge)
    }

    /// Find a mutable bridge by name
    pub fn find_bridge_mut(&mut self, name: &AsciiString) -> Option<&mut TerrainRoadType> {
        self.road_types
            .get_mut(name.as_str())
            .filter(|road| road.is_bridge)
    }

    /// Find a road by name
    pub fn find_road(&self, name: &AsciiString) -> Option<&TerrainRoadType> {
        self.road_types
            .get(name.as_str())
            .filter(|road| !road.is_bridge)
    }

    /// Find a mutable road by name
    pub fn find_road_mut(&mut self, name: &AsciiString) -> Option<&mut TerrainRoadType> {
        self.road_types
            .get_mut(name.as_str())
            .filter(|road| !road.is_bridge)
    }

    /// Create a new bridge
    pub fn new_bridge(&mut self, name: AsciiString) -> &mut TerrainRoadType {
        let default_template = {
            let default_name = AsciiString::from("DefaultBridge");
            self.find_bridge(&default_name).cloned()
        };

        let mut bridge = TerrainRoadType::new_bridge(name.clone());

        if let Some(default_bridge) = default_template {
            bridge.texture_name = default_bridge.texture_name.clone();
            bridge.bridge_scale = default_bridge.bridge_scale;
            bridge.model_name = default_bridge.model_name.clone();
            bridge.bridge_model_name_damaged = default_bridge.bridge_model_name_damaged.clone();
            bridge.bridge_model_name_really_damaged =
                default_bridge.bridge_model_name_really_damaged.clone();
            bridge.bridge_model_name_broken = default_bridge.bridge_model_name_broken.clone();
            bridge.texture_damaged = default_bridge.texture_damaged.clone();
            bridge.texture_really_damaged = default_bridge.texture_really_damaged.clone();
            bridge.texture_broken = default_bridge.texture_broken.clone();
            bridge.transition_effects_height = default_bridge.transition_effects_height;
            bridge.num_fx_per_type = default_bridge.num_fx_per_type;
            bridge.damage_to_sound_string = default_bridge.damage_to_sound_string.clone();
            bridge.repair_to_sound_string = default_bridge.repair_to_sound_string.clone();
            bridge.damage_to_ocl_string = default_bridge.damage_to_ocl_string.clone();
            bridge.damage_to_fx_string = default_bridge.damage_to_fx_string.clone();
            bridge.repair_to_ocl_string = default_bridge.repair_to_ocl_string.clone();
            bridge.repair_to_fx_string = default_bridge.repair_to_fx_string.clone();
        }

        match self.road_types.entry(name.as_str().to_string()) {
            std::collections::hash_map::Entry::Occupied(mut entry) => {
                entry.insert(bridge);
                entry.into_mut()
            }
            std::collections::hash_map::Entry::Vacant(entry) => entry.insert(bridge),
        }
    }

    /// Create a new road
    pub fn new_road(&mut self, name: AsciiString) -> &mut TerrainRoadType {
        let default_template = {
            let default_name = AsciiString::from("DefaultRoad");
            self.find_road(&default_name).cloned()
        };

        let mut road = TerrainRoadType::new_road(name.clone());

        if let Some(default_road) = default_template {
            road.texture_name = default_road.texture_name.clone();
            road.width = default_road.width;
            road.road_width_in_texture = default_road.road_width_in_texture;
        }

        match self.road_types.entry(name.as_str().to_string()) {
            std::collections::hash_map::Entry::Occupied(mut entry) => {
                entry.insert(road);
                entry.into_mut()
            }
            std::collections::hash_map::Entry::Vacant(entry) => entry.insert(road),
        }
    }

    /// Clear all road types
    pub fn clear(&mut self) {
        self.road_types.clear();
    }

}

impl Default for TerrainRoads {
    fn default() -> Self {
        Self::new()
    }
}

/// Get the terrain roads registry if it has already been initialized
pub fn get_terrain_roads() -> Option<
    crate::common::owned_lock::ProjectedRwLock<
        crate::common::ini_stores::WorldIniDefs,
        TerrainRoads,
    >,
> {
    Some(crate::common::common_services::common_services().ini.terrain_roads_handle())
}

/// Parse a boolean value from string
pub fn parse_bool(value: &str) -> Result<bool, String> {
    match value.trim().to_lowercase().as_str() {
        "true" | "yes" | "1" => Ok(true),
        "false" | "no" | "0" => Ok(false),
        _ => Err(format!("Invalid boolean value: {}", value)),
    }
}

fn empty_ascii_array<const N: usize>() -> [AsciiString; N] {
    std::array::from_fn(|_| AsciiString::default())
}

/// INI parsing functions for terrain bridges
pub struct IniTerrainBridge;

impl IniTerrainBridge {

    /// Find a terrain bridge by name
    pub fn find_terrain_bridge_by_name(name: &AsciiString) -> Option<TerrainRoadType> {
        get_terrain_roads()
            .and_then(|terrain_roads| terrain_roads.read().find_bridge(name).cloned())
    }

    /// Validate bridge name format
    pub fn validate_name(name: &AsciiString) -> bool {
        !name.is_empty() && name.len() < 128 // Reasonable length limit
    }

}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_bridge_material_parsing() {
        assert_eq!(BridgeMaterial::from_string("wood"), BridgeMaterial::Wood);
        assert_eq!(BridgeMaterial::from_string("STEEL"), BridgeMaterial::Steel);
        assert_eq!(
            BridgeMaterial::from_string("CustomMaterial"),
            BridgeMaterial::Custom("CustomMaterial".to_string())
        );
    }

    #[test]
    fn test_terrain_road_type_creation() {
        let name = AsciiString::from("TestBridge");
        let bridge = TerrainRoadType::new_bridge(name.clone());

        assert_eq!(bridge.name, name);
        assert!(bridge.is_bridge());
        assert!(bridge.can_be_destroyed);
        assert!(bridge.supports_tanks);
        assert!(bridge.is_valid());

        let road_name = AsciiString::from("TestRoad");
        let road = TerrainRoadType::new_road(road_name.clone());

        assert_eq!(road.name, road_name);
        assert!(!road.is_bridge());
        assert!(!road.can_be_destroyed);
        assert_eq!(road.movement_speed_modifier, 1.2);
    }

    #[test]
    fn test_terrain_roads_manager() {
        let mut manager = TerrainRoads::new();
        let bridge_name = AsciiString::from("TestBridge");
        let road_name = AsciiString::from("TestRoad");

        // Create new bridge
        let bridge = manager.new_bridge(bridge_name.clone());
        bridge.material = BridgeMaterial::Steel;
        bridge.max_span = 200.0;

        // Create new road
        let road = manager.new_road(road_name.clone());
        road.movement_speed_modifier = 1.5;

        // Find bridge and road
        let found_bridge = manager.find_bridge(&bridge_name);
        assert!(found_bridge.is_some());
        assert!(matches!(
            found_bridge.unwrap().material,
            BridgeMaterial::Steel
        ));
        assert_eq!(found_bridge.unwrap().max_span, 200.0);

        let found_road = manager.find_road(&road_name);
        assert!(found_road.is_some());
        assert_eq!(found_road.unwrap().movement_speed_modifier, 1.5);

        // Count items
        assert_eq!(manager.get_road_count(), 2);
        assert_eq!(manager.get_bridges().len(), 1);
        assert_eq!(manager.get_roads().len(), 1);
    }

    #[test]
    fn new_road_inherits_default_road_fields_like_cpp() {
        let mut manager = TerrainRoads::new();
        let default = manager.new_road(AsciiString::from("DefaultRoad"));
        default.texture_name = AsciiString::from("DefaultRoadTexture.tga");
        default.width = 22.0;
        default.road_width_in_texture = 96.0;

        let road = manager.new_road(AsciiString::from("DerivedRoad"));

        assert_eq!(road.texture_name.as_str(), "DefaultRoadTexture.tga");
        assert_eq!(road.width, 22.0);
        assert_eq!(road.road_width_in_texture, 96.0);
    }

    #[test]
    fn test_bridge_properties_update() {
        let mut bridge = TerrainRoadType::new_bridge(AsciiString::from("Test"));
        let mut properties = HashMap::new();
        properties.insert("Material".to_string(), "Concrete".to_string());
        properties.insert("Width".to_string(), "15.0".to_string());
        properties.insert("Health".to_string(), "2000.0".to_string());
        properties.insert("CanBeDestroyed".to_string(), "false".to_string());

        bridge.update_from_properties(&properties).unwrap();

        assert!(matches!(bridge.material, BridgeMaterial::Concrete));
        assert_eq!(bridge.width, 15.0);
        assert_eq!(bridge.health, 2000.0);
        assert!(!bridge.can_be_destroyed);
    }

    #[test]
    fn bridge_cpp_numeric_fields_reject_invalid_values() {
        let mut properties = HashMap::new();
        properties.insert("BridgeScale".to_string(), "wide".to_string());
        assert!(
            IniTerrainBridge::parse_terrain_bridge_block(
                AsciiString::from("BadBridgeScale"),
                properties
            )
            .is_err()
        );

        let mut properties = HashMap::new();
        properties.insert("TransitionEffectsHeight".to_string(), "high".to_string());
        assert!(
            IniTerrainBridge::parse_terrain_bridge_block(
                AsciiString::from("BadTransitionHeight"),
                properties,
            )
            .is_err()
        );

        let mut properties = HashMap::new();
        properties.insert("NumFXPerType".to_string(), "many".to_string());
        assert!(
            IniTerrainBridge::parse_terrain_bridge_block(AsciiString::from("BadNumFX"), properties)
                .is_err()
        );
    }

    #[test]
    fn bridge_block_rejects_fields_outside_cpp_parse_table() {
        for field in [
            "Material",
            "Model",
            "Width",
            "Height",
            "Length",
            "MaxSpan",
            "Health",
            "Armor",
            "CanBeDestroyed",
            "CanBeRepaired",
            "ConstructionTime",
            "ConstructionCost",
            "MovementSpeedModifier",
            "SupportsInfantry",
            "SupportsVehicles",
            "SupportsTanks",
            "SupportsAircraft",
            "SoundEffectWalking",
            "SoundEffectDriving",
            "SoundEffectDestruction",
            "ParticleEffectDestruction",
            "UnknownField",
        ] {
            let mut properties = HashMap::new();
            properties.insert(field.to_string(), "1".to_string());
            assert!(
                IniTerrainBridge::parse_terrain_bridge_block(
                    AsciiString::from("BadBridge"),
                    properties
                )
                .is_err(),
                "{} should be rejected because C++ TerrainRoadType bridge table does not parse it",
                field
            );
        }
    }

    #[test]
    fn bridge_block_rejects_malformed_cpp_values() {
        let mut properties = HashMap::new();
        properties.insert("RadarColor".to_string(), "red".to_string());
        assert!(
            IniTerrainBridge::parse_terrain_bridge_block(
                AsciiString::from("BadRadarColor"),
                properties
            )
            .is_err()
        );

        let mut properties = HashMap::new();
        properties.insert(
            "TransitionToFX".to_string(),
            "Transition:Damage ToState:Medium EffectNum:1 Unknown:BridgeFX".to_string(),
        );
        assert!(
            IniTerrainBridge::parse_terrain_bridge_block(
                AsciiString::from("BadTransitionLabel"),
                properties,
            )
            .is_err()
        );
    }

    #[test]
    fn test_connection_points() {
        let mut bridge = TerrainRoadType::new_bridge(AsciiString::from("TestBridge"));

        bridge.add_connection_point(0.0, 0.0, 0.0, 0.0);
        bridge.add_connection_point(50.0, 0.0, 0.0, std::f32::consts::PI);

        assert_eq!(bridge.connection_points.len(), 2);
        assert_eq!(bridge.connection_points[0].x, 0.0);
        assert_eq!(bridge.connection_points[1].x, 50.0);
        assert_eq!(
            bridge.connection_points[1].orientation,
            std::f32::consts::PI
        );
    }

    #[test]
    fn test_unit_support() {
        let mut bridge = TerrainRoadType::new_bridge(AsciiString::from("TestBridge"));
        bridge.supports_tanks = false;

        assert!(bridge.can_support_unit("infantry"));
        assert!(bridge.can_support_unit("vehicle"));
        assert!(!bridge.can_support_unit("tank"));
        assert!(!bridge.can_support_unit("aircraft"));
    }

    #[test]
    fn test_parse_bool() {
        assert_eq!(parse_bool("true"), Ok(true));
        assert_eq!(parse_bool("TRUE"), Ok(true));
        assert_eq!(parse_bool("yes"), Ok(true));
        assert_eq!(parse_bool("1"), Ok(true));

        assert_eq!(parse_bool("false"), Ok(false));
        assert_eq!(parse_bool("FALSE"), Ok(false));
        assert_eq!(parse_bool("no"), Ok(false));
        assert_eq!(parse_bool("0"), Ok(false));

        assert!(parse_bool("invalid").is_err());
    }

    #[test]
    fn test_validate_name() {
        assert!(IniTerrainBridge::validate_name(&AsciiString::from(
            "ValidName"
        )));
        assert!(!IniTerrainBridge::validate_name(&AsciiString::from("")));
    }
}
