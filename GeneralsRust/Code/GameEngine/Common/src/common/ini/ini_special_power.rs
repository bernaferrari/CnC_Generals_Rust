////////////////////////////////////////////////////////////////////////////////
//                                                                            //
//  (c) 2001-2003 Electronic Arts Inc.                                       //
//                                                                            //
////////////////////////////////////////////////////////////////////////////////

//! FILE: ini_special_power.rs
//! Author: Colin Day, April 2002 (Converted to Rust)
//! Desc:   Special Power INI database

use crate::common::owned_lock::{ProjectedReadGuard, ProjectedWriteGuard};
use std::collections::HashMap;
use std::sync::{RwLock, RwLockReadGuard, RwLockWriteGuard};

use crate::common::ascii_string::AsciiString;
use crate::common::ini::INILoadType;

/// Result type for special power parsing operations
pub type SpecialPowerResult<T> = Result<T, SpecialPowerError>;

/// Errors that can occur during special power parsing
#[derive(Debug, Clone, PartialEq)]
pub enum SpecialPowerError {
    InvalidName,
    InvalidType,
    ParseError(String),
    StoreError(String),
    NotFound,
}

const CPP_SPECIAL_POWER_FIELDS: &[&str] = &[
    "ReloadTime",
    "RequiredScience",
    "InitiateSound",
    "InitiateAtLocationSound",
    "PublicTimer",
    "Enum",
    "DetectionTime",
    "SharedSyncedTimer",
    "ViewObjectDuration",
    "ViewObjectRange",
    "RadiusCursorRadius",
    "ShortcutPower",
    "AcademyClassify",
];

fn is_cpp_special_power_field(key: &str) -> bool {
    CPP_SPECIAL_POWER_FIELDS
        .iter()
        .any(|field| field.eq_ignore_ascii_case(key))
}

fn parse_cpp_special_power_field_for_table(value: &str) -> Result<Box<dyn std::any::Any>, String> {
    Ok(Box::new(AsciiString::from(value)) as Box<dyn std::any::Any>)
}

impl std::fmt::Display for SpecialPowerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SpecialPowerError::InvalidName => write!(f, "Invalid special power name"),
            SpecialPowerError::InvalidType => write!(f, "Invalid special power type"),
            SpecialPowerError::ParseError(msg) => write!(f, "Parse error: {}", msg),
            SpecialPowerError::StoreError(msg) => write!(f, "Store error: {}", msg),
            SpecialPowerError::NotFound => write!(f, "Special power not found"),
        }
    }
}

impl std::error::Error for SpecialPowerError {}

/// Special power types
#[derive(Debug, Clone, PartialEq)]
pub enum SpecialPowerType {
    Airstrike,
    Artillery,
    Heal,
    Repair,
    Nuke,
    EMP,
    SpyDrone,
    Radar,
    Superweapon,
    Support,
    Custom(String),
}

impl SpecialPowerType {
    pub fn from_string(s: &str) -> Self {
        match s.to_lowercase().as_str() {
            "airstrike" => Self::Airstrike,
            "artillery" => Self::Artillery,
            "heal" => Self::Heal,
            "repair" => Self::Repair,
            "nuke" => Self::Nuke,
            "emp" => Self::EMP,
            "spydrone" => Self::SpyDrone,
            "radar" => Self::Radar,
            "superweapon" => Self::Superweapon,
            "support" => Self::Support,
            _ => Self::Custom(s.to_string()),
        }
    }

    pub fn as_str(&self) -> &str {
        match self {
            Self::Airstrike => "Airstrike",
            Self::Artillery => "Artillery",
            Self::Heal => "Heal",
            Self::Repair => "Repair",
            Self::Nuke => "Nuke",
            Self::EMP => "EMP",
            Self::SpyDrone => "SpyDrone",
            Self::Radar => "Radar",
            Self::Superweapon => "Superweapon",
            Self::Support => "Support",
            Self::Custom(name) => name,
        }
    }
}

/// Special power definition
#[derive(Debug, Clone)]
pub struct SpecialPowerTemplate {
    pub name: AsciiString,
    pub id: u32,
    pub power_type: SpecialPowerType,
    pub prerequisite_science: Vec<AsciiString>,
    pub required_science: i32,
    pub recharge_time: f32,
    pub init_charge_time: f32,
    pub cost: u32,
    pub range: f32,
    pub radius: f32,
    pub damage: f32,
    pub shared_sync_group: AsciiString,
    pub view_object_name: AsciiString,
    pub view_object_duration: f32,
    pub icon_name: AsciiString,
    pub button_border_type: AsciiString,
    pub description: AsciiString,
    pub sound_effect: AsciiString,
    pub flags: u32,
    pub detection_time: u32,
    pub public_timer: bool,
    pub shared_synced_timer: bool,
    pub shortcut_power: bool,
    pub properties: HashMap<String, String>,
}

impl SpecialPowerTemplate {
    pub fn new(name: AsciiString) -> Self {
        Self {
            name,
            id: 0,
            power_type: SpecialPowerType::Custom("Unknown".to_string()),
            prerequisite_science: Vec::new(),
            required_science: -1,
            recharge_time: 0.0,
            init_charge_time: 0.0,
            cost: 0,
            range: 0.0,
            radius: 0.0,
            damage: 0.0,
            shared_sync_group: AsciiString::from(""),
            view_object_name: AsciiString::from(""),
            view_object_duration: 0.0,
            icon_name: AsciiString::from(""),
            button_border_type: AsciiString::from(""),
            description: AsciiString::from(""),
            sound_effect: AsciiString::from(""),
            flags: 0,
            detection_time: 30 * 10,
            public_timer: false,
            shared_synced_timer: false,
            shortcut_power: false,
            properties: HashMap::new(),
        }
    }

    /// Get the field parse table for this template
    pub fn get_field_parse(
        &self,
    ) -> Vec<(
        &'static str,
        fn(&str) -> Result<Box<dyn std::any::Any>, String>,
    )> {
        CPP_SPECIAL_POWER_FIELDS
            .iter()
            .map(|field| {
                (
                    *field,
                    parse_cpp_special_power_field_for_table
                        as fn(&str) -> Result<Box<dyn std::any::Any>, String>,
                )
            })
            .collect()
    }

    /// Update template from properties
    pub fn update_from_properties(
        &mut self,
        properties: &HashMap<String, String>,
    ) -> SpecialPowerResult<()> {
        for (key, value) in properties {
            match key.as_str() {
                "Enum" => {
                    self.power_type = SpecialPowerType::from_string(value);
                }
                "RequiredScience" => {
                    let science = value.split_whitespace().next().unwrap_or("");
                    let Some(store) = crate::common::rts::get_science_store() else {
                        return Err(SpecialPowerError::ParseError(
                            "Science store is not initialized".to_string(),
                        ));
                    };
                    let id = store.get_science_from_internal_name(science);
                    if id == crate::common::rts::SCIENCE_INVALID {
                        return Err(SpecialPowerError::ParseError(format!(
                            "Unknown RequiredScience '{}'",
                            science
                        )));
                    }
                    self.required_science = id;
                }
                "ReloadTime" => {
                    self.recharge_time = duration_frames(value)? as f32;
                }
                "DetectionTime" => {
                    self.detection_time = duration_frames(value)?;
                }
                "InitiateSound" => {
                    self.sound_effect = AsciiString::from(value);
                }
                "ViewObjectDuration" => {
                    self.view_object_duration = duration_frames(value)? as f32;
                }
                "ViewObjectRange" => {
                    self.range = parse_f32_field(key, value)?;
                }
                "RadiusCursorRadius" => {
                    self.radius = parse_f32_field(key, value)?;
                }
                "PublicTimer" => {
                    self.public_timer = parse_bool(value).map_err(SpecialPowerError::ParseError)?;
                }
                "SharedSyncedTimer" => {
                    self.shared_synced_timer =
                        parse_bool(value).map_err(SpecialPowerError::ParseError)?;
                }
                "ShortcutPower" => {
                    self.shortcut_power =
                        parse_bool(value).map_err(SpecialPowerError::ParseError)?;
                }
                _ => {
                    if is_cpp_special_power_field(key) {
                        if value.trim().is_empty() {
                            return Err(SpecialPowerError::ParseError(format!(
                                "Invalid {} value: missing token",
                                key
                            )));
                        }
                        self.properties.insert(key.clone(), value.clone());
                    } else {
                        return Err(SpecialPowerError::ParseError(format!(
                            "Unknown special power field '{}'",
                            key
                        )));
                    }
                }
            }
        }

        Ok(())
    }

    pub fn get_name(&self) -> &AsciiString {
        &self.name
    }

    pub fn is_valid(&self) -> bool {
        !self.name.is_empty()
    }

    pub fn is_superweapon(&self) -> bool {
        matches!(
            self.power_type,
            SpecialPowerType::Superweapon | SpecialPowerType::Nuke
        )
    }
    pub fn has_prerequisite_science(&self, science: &AsciiString) -> bool {
        self.prerequisite_science.contains(science)
    }
}

/// Special power store - manages all special power templates
#[derive(Debug)]
pub struct SpecialPowerStore {
    templates: HashMap<String, SpecialPowerTemplate>,
    template_order: Vec<String>,
    next_special_power_id: u32,
}

impl SpecialPowerStore {
    pub fn new() -> Self {
        Self {
            templates: HashMap::new(),
            template_order: Vec::new(),
            next_special_power_id: 0,
        }
    }

    fn next_template_id(&mut self) -> u32 {
        self.next_special_power_id += 1;
        self.next_special_power_id
    }

    fn assign_id_if_needed(&mut self, template: &mut SpecialPowerTemplate) {
        if template.id == 0 {
            template.id = self.next_template_id();
        } else {
            self.next_special_power_id = self.next_special_power_id.max(template.id);
        }
    }

    /// Find a template by name
    pub fn find_template(&self, name: &AsciiString) -> Option<&SpecialPowerTemplate> {
        self.templates.get(name.as_str())
    }

    /// Find a template by C++ SpecialPowerTemplate ID
    pub fn find_template_by_id(&self, id: u32) -> Option<&SpecialPowerTemplate> {
        self.template_order
            .iter()
            .filter_map(|name| self.templates.get(name.as_str()))
            .find(|template| template.id == id)
    }

    /// Get a template by vector index, matching C++ WorldBuilder access.
    pub fn get_template_by_index(&self, index: usize) -> Option<&SpecialPowerTemplate> {
        let name = self.template_order.get(index)?;
        self.templates.get(name.as_str())
    }

    /// Find a mutable template by name
    pub fn find_template_mut(&mut self, name: &AsciiString) -> Option<&mut SpecialPowerTemplate> {
        self.templates.get_mut(name.as_str())
    }

    /// Create a new template
    pub fn new_template(&mut self, name: AsciiString) -> &mut SpecialPowerTemplate {
        let key = name.as_str().to_string();
        let mut template = SpecialPowerTemplate::new(name);
        self.assign_id_if_needed(&mut template);
        match self.templates.entry(key) {
            std::collections::hash_map::Entry::Occupied(mut entry) => {
                entry.insert(template);
                entry.into_mut()
            }
            std::collections::hash_map::Entry::Vacant(entry) => {
                self.template_order.push(entry.key().clone());
                entry.insert(template)
            }
        }
    }

    /// Get or create a template
    pub fn get_or_create_template(&mut self, name: &AsciiString) -> &mut SpecialPowerTemplate {
        match self.templates.entry(name.as_str().to_string()) {
            std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
            std::collections::hash_map::Entry::Vacant(entry) => {
                let mut template = SpecialPowerTemplate::new(name.clone());
                self.next_special_power_id += 1;
                template.id = self.next_special_power_id;
                self.template_order.push(entry.key().clone());
                entry.insert(template)
            }
        }
    }

    /// Register a template
    pub fn register_template(&mut self, mut template: SpecialPowerTemplate) {
        self.assign_id_if_needed(&mut template);
        let name = template.name.as_str().to_string();
        if !self.templates.contains_key(&name) {
            self.template_order.push(name.clone());
        }
        self.templates.insert(name, template);
    }

    pub fn register_definition(
        &mut self,
        name: AsciiString,
        properties: &HashMap<String, String>,
        load_type: INILoadType,
    ) -> SpecialPowerResult<()> {
        let mut template = if let Some(existing) = self.find_template(&name).cloned() {
            if load_type != INILoadType::CreateOverrides {
                return Err(SpecialPowerError::ParseError(format!(
                    "Special power '{}' already exists",
                    name.as_str()
                )));
            }
            existing
        } else {
            let mut template = self
                .find_template(&AsciiString::from("DefaultSpecialPower"))
                .cloned()
                .unwrap_or_else(|| SpecialPowerTemplate::new(name.clone()));
            template.name = name;
            template.id = 0;
            template
        };

        template.update_from_properties(properties)?;
        if !template.is_valid() {
            return Err(SpecialPowerError::ParseError(
                "Invalid special power template configuration".to_string(),
            ));
        }

        self.register_template(template);
        Ok(())
    }

    /// Get all template names
    pub fn get_template_names(&self) -> Vec<&String> {
        self.template_order
            .iter()
            .filter(|name| self.templates.contains_key(name.as_str()))
            .collect()
    }

    /// Get templates by type
    pub fn get_templates_by_type(
        &self,
        power_type: &SpecialPowerType,
    ) -> Vec<&SpecialPowerTemplate> {
        self.template_order
            .iter()
            .filter_map(|name| self.templates.get(name.as_str()))
            .filter(|t| &t.power_type == power_type)
            .collect()
    }

    /// Remove a template
    pub fn remove_template(&mut self, name: &AsciiString) -> bool {
        let removed = self.templates.remove(name.as_str()).is_some();
        if removed {
            self.template_order
                .retain(|template_name| template_name != name.as_str());
        }
        removed
    }

    /// Clear all templates
    pub fn clear(&mut self) {
        self.templates.clear();
        self.template_order.clear();
        self.next_special_power_id = 0;
    }

    /// Get template count
    pub fn get_template_count(&self) -> usize {
        self.templates.len()
    }

    /// Parse special power definition - equivalent to original parseSpecialPowerDefinition
    pub fn parse_special_power_definition(name: AsciiString) -> SpecialPowerResult<()> {
        // In the original C++, this would delegate to SpecialPowerStore::parseSpecialPowerDefinition
        println!("Parsing special power definition for: {}", name.as_str());
        Ok(())
    }
}

impl Default for SpecialPowerStore {
    fn default() -> Self {
        Self::new()
    }
}

/// Initialize the global special power store

/// Get a reference to the global special power store

fn ini_special_power_cell() -> crate::common::owned_lock::ProjectedRwLock<
    crate::common::ini_stores::AssetIniDefs,
    SpecialPowerStore,
> {
    crate::common::common_services::common_services().ini.special_power_handle()
}

fn special_power_store_mut()
-> ProjectedWriteGuard<crate::common::ini_stores::AssetIniDefs, SpecialPowerStore> {
    let cell = ini_special_power_cell();
    cell.write_arc()
}

fn special_power_store()
-> ProjectedReadGuard<crate::common::ini_stores::AssetIniDefs, SpecialPowerStore> {
    let cell = ini_special_power_cell();
    cell.read_arc()
}

pub fn initialize_special_power_store() {
    let _ = ini_special_power_cell();
}

pub fn get_special_power_store()
-> Option<ProjectedReadGuard<crate::common::ini_stores::AssetIniDefs, SpecialPowerStore>> {
    Some(special_power_store())
}

pub fn get_special_power_store_mut()
-> Option<ProjectedWriteGuard<crate::common::ini_stores::AssetIniDefs, SpecialPowerStore>> {
    Some(special_power_store_mut())
}

pub fn parse_bool(value: &str) -> Result<bool, String> {
    match value.trim().to_lowercase().as_str() {
        "true" | "yes" | "1" => Ok(true),
        "false" | "no" | "0" => Ok(false),
        _ => Err(format!("Invalid boolean value: {}", value)),
    }
}
fn duration_frames(value: &str) -> SpecialPowerResult<u32> {
    crate::common::ini::ini::INI::parse_duration_unsigned_int(value).map_err(|_| {
        SpecialPowerError::ParseError(format!("Invalid duration '{}'", value))
    })
}

fn parse_f32_field(field_name: &str, value: &str) -> SpecialPowerResult<f32> {
    value.parse::<f32>().map_err(|e| {
        SpecialPowerError::ParseError(format!("Invalid {} value '{}': {}", field_name, value, e))
    })
}

fn parse_u32_field(field_name: &str, value: &str) -> SpecialPowerResult<u32> {
    value.parse::<u32>().map_err(|e| {
        SpecialPowerError::ParseError(format!("Invalid {} value '{}': {}", field_name, value, e))
    })
}

/// INI parsing functions for special powers
pub struct IniSpecialPower;

impl IniSpecialPower {
    /// Parse special power definition - equivalent to INI::parseSpecialPowerDefinition
    pub fn parse_special_power_definition(name: AsciiString) -> SpecialPowerResult<()> {
        // Validate name
        if name.is_empty() {
            return Err(SpecialPowerError::InvalidName);
        }

        // Initialize store if needed
        initialize_special_power_store();

        // Delegate to SpecialPowerStore
        SpecialPowerStore::parse_special_power_definition(name)
    }

    /// Parse a complete special power block from INI data
    pub fn parse_special_power_block(
        name: AsciiString,
        properties: HashMap<String, String>,
    ) -> SpecialPowerResult<SpecialPowerTemplate> {
        // Validate name
        if name.is_empty() {
            return Err(SpecialPowerError::InvalidName);
        }

        // Create template
        let mut template = SpecialPowerTemplate::new(name);

        // Update template from properties
        template.update_from_properties(&properties)?;

        // Validate template
        if !template.is_valid() {
            return Err(SpecialPowerError::ParseError(
                "Invalid special power template configuration".to_string(),
            ));
        }

        Ok(template)
    }

    /// Register a special power template
    pub fn register_template(template: SpecialPowerTemplate) -> SpecialPowerResult<()> {
        initialize_special_power_store();

        let mut store = get_special_power_store_mut()
            .ok_or_else(|| SpecialPowerError::StoreError("Store not initialized".to_string()))?;

        store.register_template(template);
        Ok(())
    }

    pub fn register_definition(
        name: AsciiString,
        properties: HashMap<String, String>,
        load_type: INILoadType,
    ) -> SpecialPowerResult<()> {
        if name.is_empty() {
            return Err(SpecialPowerError::InvalidName);
        }

        initialize_special_power_store();

        let mut store = get_special_power_store_mut()
            .ok_or_else(|| SpecialPowerError::StoreError("Store not initialized".to_string()))?;
        store.register_definition(name, &properties, load_type)
    }

    /// Find a special power template by name
    pub fn find_template_by_name(name: &AsciiString) -> Option<SpecialPowerTemplate> {
        if let Some(store) = get_special_power_store() {
            store.find_template(name).cloned()
        } else {
            None
        }
    }

    /// Validate special power name format
    pub fn validate_name(name: &AsciiString) -> bool {
        !name.is_empty() && name.len() < 128 // Reasonable length limit
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_special_power_type_parsing() {
        assert_eq!(
            SpecialPowerType::from_string("airstrike"),
            SpecialPowerType::Airstrike
        );
        assert_eq!(
            SpecialPowerType::from_string("NUKE"),
            SpecialPowerType::Nuke
        );
        assert_eq!(
            SpecialPowerType::from_string("CustomPower"),
            SpecialPowerType::Custom("CustomPower".to_string())
        );
    }

    #[test]
    fn test_special_power_template_creation() {
        let name = AsciiString::from("TestSpecialPower");
        let template = SpecialPowerTemplate::new(name.clone());

        assert_eq!(template.name, name);
        assert_eq!(template.recharge_time, 0.0);
        assert_eq!(template.cost, 0);
        assert!(template.is_valid());
    }

    #[test]
    fn test_special_power_store() {
        let mut store = SpecialPowerStore::new();
        let name = AsciiString::from("TestPower");

        // Create new template
        let template = store.new_template(name.clone());
        template.power_type = SpecialPowerType::Airstrike;
        template.cost = 1000;

        // Find template
        let found = store.find_template(&name);
        assert!(found.is_some());
        assert_eq!(found.unwrap().cost, 1000);
        assert!(matches!(
            found.unwrap().power_type,
            SpecialPowerType::Airstrike
        ));

        // Count templates
        assert_eq!(store.get_template_count(), 1);
    }

    #[test]
    fn special_power_store_enumerates_in_registration_order() {
        let mut store = SpecialPowerStore::new();

        let mut first = SpecialPowerTemplate::new(AsciiString::from("FirstPower"));
        first.power_type = SpecialPowerType::Support;
        let mut second = SpecialPowerTemplate::new(AsciiString::from("SecondPower"));
        second.power_type = SpecialPowerType::Airstrike;
        let mut third = SpecialPowerTemplate::new(AsciiString::from("ThirdPower"));
        third.power_type = SpecialPowerType::Support;

        store.register_template(first);
        store.register_template(second);
        store.register_template(third);

        let names: Vec<&str> = store
            .get_template_names()
            .into_iter()
            .map(String::as_str)
            .collect();
        assert_eq!(names, vec!["FirstPower", "SecondPower", "ThirdPower"]);

        let support_names: Vec<&str> = store
            .get_templates_by_type(&SpecialPowerType::Support)
            .into_iter()
            .map(|template| template.name.as_str())
            .collect();
        assert_eq!(support_names, vec!["FirstPower", "ThirdPower"]);
    }

    #[test]
    fn special_power_store_assigns_cpp_ids_and_index_lookup() {
        let mut store = SpecialPowerStore::new();

        let first = store.new_template(AsciiString::from("FirstPower")).id;
        let second = store.new_template(AsciiString::from("SecondPower")).id;
        let mut explicit = SpecialPowerTemplate::new(AsciiString::from("ExplicitPower"));
        explicit.id = 10;
        store.register_template(explicit);
        let after_explicit = store
            .new_template(AsciiString::from("AfterExplicitPower"))
            .id;

        assert_eq!(first, 1);
        assert_eq!(second, 2);
        assert_eq!(after_explicit, 11);

        assert_eq!(
            store
                .find_template_by_id(10)
                .map(|template| template.name.as_str()),
            Some("ExplicitPower")
        );
        assert_eq!(
            store
                .get_template_by_index(1)
                .map(|template| template.name.as_str()),
            Some("SecondPower")
        );
        assert!(store.get_template_by_index(4).is_none());
    }

    #[test]
    fn special_power_definition_rejects_duplicate_without_override_load() {
        let mut store = SpecialPowerStore::new();
        let name = AsciiString::from("ExistingPower");
        let properties = HashMap::new();

        store
            .register_definition(name.clone(), &properties, INILoadType::Overwrite)
            .unwrap();

        let result = store.register_definition(name, &properties, INILoadType::Overwrite);
        assert!(matches!(result, Err(SpecialPowerError::ParseError(_))));
        assert_eq!(store.get_template_count(), 1);
    }

    #[test]
    fn special_power_override_preserves_existing_id_and_order() {
        let mut store = SpecialPowerStore::new();

        let first_name = AsciiString::from("FirstPower");
        let second_name = AsciiString::from("SecondPower");
        let mut first_properties = HashMap::new();
        first_properties.insert("RadiusCursorRadius".to_string(), "100".to_string());
        let mut second_properties = HashMap::new();
        second_properties.insert("RadiusCursorRadius".to_string(), "200".to_string());

        store
            .register_definition(
                first_name.clone(),
                &first_properties,
                INILoadType::Overwrite,
            )
            .unwrap();
        store
            .register_definition(
                second_name.clone(),
                &second_properties,
                INILoadType::Overwrite,
            )
            .unwrap();

        let first_id = store.find_template(&first_name).unwrap().id;
        let second_id = store.find_template(&second_name).unwrap().id;
        let mut override_properties = HashMap::new();
        override_properties.insert("RadiusCursorRadius".to_string(), "777".to_string());
        store
            .register_definition(
                first_name.clone(),
                &override_properties,
                INILoadType::CreateOverrides,
            )
            .unwrap();

        let first = store.find_template(&first_name).unwrap();
        assert_eq!(first.id, first_id);
        assert_eq!(first.radius, 777.0);
        assert_eq!(store.find_template(&second_name).unwrap().id, second_id);
        assert_eq!(
            store
                .get_template_by_index(0)
                .map(|template| template.name.as_str()),
            Some("FirstPower")
        );
        assert_eq!(
            store
                .get_template_by_index(1)
                .map(|template| template.name.as_str()),
            Some("SecondPower")
        );
        assert_eq!(store.get_template_count(), 2);
    }

    #[test]
    fn test_template_properties_update() {
        if crate::common::rts::get_science_store().is_none() {
            crate::common::rts::init_science_store();
        }
        if let Some(mut store) = crate::common::rts::get_science_store_mut() {
            store.add_science(crate::common::rts::ScienceInfo::new(
                crate::common::rts::SCIENCE_INVALID,
                "SCIENCE_Nuke",
            ));
        }
        let expected = crate::common::rts::get_science_store()
            .map(|store| store.get_science_from_internal_name("SCIENCE_Nuke"))
            .unwrap_or(crate::common::rts::SCIENCE_INVALID);
        assert_ne!(expected, crate::common::rts::SCIENCE_INVALID);

        let mut template = SpecialPowerTemplate::new(AsciiString::from("Test"));
        let mut properties = HashMap::new();
        properties.insert("Enum".to_string(), "SPECIAL_NEUTRON_MISSILE".to_string());
        properties.insert("ReloadTime".to_string(), "120".to_string());
        properties.insert("RequiredScience".to_string(), "SCIENCE_Nuke".to_string());
        properties.insert(
            "InitiateSound".to_string(),
            "NeutronMissileLaunch".to_string(),
        );
        properties.insert("PublicTimer".to_string(), "Yes".to_string());
        properties.insert("ViewObjectDuration".to_string(), "90".to_string());
        properties.insert("ViewObjectRange".to_string(), "250.5".to_string());
        properties.insert("RadiusCursorRadius".to_string(), "1000.0".to_string());

        template.update_from_properties(&properties).unwrap();

        assert!(matches!(
            template.power_type,
            SpecialPowerType::Custom(ref name) if name == "SPECIAL_NEUTRON_MISSILE"
        ));
        assert_eq!(template.recharge_time, 4.0);
        assert_eq!(template.required_science, expected);
        assert_eq!(template.sound_effect.as_str(), "NeutronMissileLaunch");
        assert_eq!(template.view_object_duration, 3.0);
        assert_eq!(template.range, 250.5);
        assert_eq!(template.radius, 1000.0);
        assert!(template.public_timer);
        assert_eq!(template.detection_time, 300);
    }

    #[test]
    fn special_power_block_rejects_fields_outside_cpp_parse_table() {
        let mut properties = HashMap::new();
        properties.insert("Type".to_string(), "Nuke".to_string());
        assert!(
            IniSpecialPower::parse_special_power_block(AsciiString::from("RustType"), properties)
                .is_err()
        );

        let mut properties = HashMap::new();
        properties.insert("RechargeTime".to_string(), "120".to_string());
        assert!(
            IniSpecialPower::parse_special_power_block(
                AsciiString::from("RustRechargeTime"),
                properties
            )
            .is_err()
        );

        let mut properties = HashMap::new();
        properties.insert("TotallyUnknown".to_string(), "value".to_string());
        assert!(
            IniSpecialPower::parse_special_power_block(
                AsciiString::from("UnknownSpecialPowerField"),
                properties
            )
            .is_err()
        );
    }

    #[test]
    fn special_power_block_rejects_malformed_cpp_values() {
        let mut properties = HashMap::new();
        properties.insert("ReloadTime".to_string(), "later".to_string());
        assert!(
            IniSpecialPower::parse_special_power_block(
                AsciiString::from("BadReloadTime"),
                properties
            )
            .is_err()
        );

        let mut properties = HashMap::new();
        properties.insert("ViewObjectRange".to_string(), "far".to_string());
        assert!(
            IniSpecialPower::parse_special_power_block(
                AsciiString::from("BadViewObjectRange"),
                properties
            )
            .is_err()
        );

        let mut properties = HashMap::new();
        properties.insert("SharedSyncedTimer".to_string(), "sometimes".to_string());
        assert!(
            IniSpecialPower::parse_special_power_block(
                AsciiString::from("BadSharedSyncedTimer"),
                properties
            )
            .is_err()
        );
    }

    #[test]
    fn test_prerequisite_science() {
        let mut template = SpecialPowerTemplate::new(AsciiString::from("TestPower"));
        template
            .prerequisite_science
            .push(AsciiString::from("SCIENCE_NuclearReactor"));

        assert!(template.has_prerequisite_science(&AsciiString::from("SCIENCE_NuclearReactor")));
        assert!(!template.has_prerequisite_science(&AsciiString::from("SCIENCE_BasicWeapons")));
        assert_eq!(template.required_science, crate::common::rts::SCIENCE_INVALID);
    }

    #[test]
    fn test_validate_name() {
        assert!(IniSpecialPower::validate_name(&AsciiString::from(
            "ValidName"
        )));
        assert!(!IniSpecialPower::validate_name(&AsciiString::from("")));
    }
}
