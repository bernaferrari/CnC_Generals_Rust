// FILE: special_power_template.rs
// Port of SpecialPower.h and SpecialPower.cpp
// Author: Rust Port
// Desc: Special power templates and the system that holds them

use crate::common::AsciiString;
use crate::common::science::{SCIENCE_INVALID, ScienceType};
use crate::object::special_power_types::SpecialPowerType;
use game_engine::common::ini::ini::INI;
use game_engine::common::ini::ini_special_power::{
    SpecialPowerTemplate as IniSpecialPowerTemplate,
    get_special_power_store as get_ini_special_power_store,
};
use game_engine::common::rts::get_science_store;
use game_engine::common::rts::special_power::{
    AcademyClassificationType as RtsAcademyClassificationType,
    SpecialPowerTemplate as RtsSpecialPowerTemplate,
    get_special_power_store as get_rts_special_power_store,
};
use std::collections::HashMap;
use std::sync::{Arc, OnceLock, RwLock, RwLockReadGuard, RwLockWriteGuard};

/// Wave 342: host-only path has no dual-world factory objects.
#[inline]
fn dual_world_registry_unavailable() -> bool {
    crate::object::registry::OBJECT_REGISTRY.is_empty()
}

pub use generals_sim::special_power_template::{AcademyClassificationType, SpecialPowerTemplate};

/// Special power store - manages all special power templates
#[derive(Debug, Default)]
pub struct SpecialPowerStore {
    /// Template IDs in C++ m_specialPowerTemplates insertion order
    template_order: Vec<u32>,

    /// Templates stored by name (shared Arc matches C++ SpecialPowerStore pointer identity).
    templates_by_name: HashMap<String, Arc<SpecialPowerTemplate>>,

    /// Templates stored by ID
    templates_by_id: HashMap<u32, Arc<SpecialPowerTemplate>>,

    /// Next available ID
    next_id: u32,
}

impl SpecialPowerStore {
    /// Create a new special power store
    pub fn new() -> Self {
        Self {
            template_order: Vec::new(),
            templates_by_name: HashMap::new(),
            templates_by_id: HashMap::new(),
            next_id: 1,
        }
    }

    /// Initialize the store
    pub fn init(&mut self) {
        // Initialization logic if needed
    }

    /// Update the store each frame
    pub fn update(&mut self) {
        // Update logic if needed
    }

    /// Reset the store
    pub fn reset(&mut self) {
        self.template_order.clear();
        self.templates_by_name.clear();
        self.templates_by_id.clear();
        self.next_id = 1;
    }

    /// Add a special power template and return its shared canonical `Arc`.
    pub fn add_template_shared(&mut self, template: SpecialPowerTemplate) -> Arc<SpecialPowerTemplate> {
        let name = template.get_name().to_string();
        let id = template.get_id();

        if !self.templates_by_id.contains_key(&id) {
            self.template_order.push(id);
        }
        if id >= self.next_id {
            self.next_id = id + 1;
        }
        let shared = Arc::new(template);
        self.templates_by_name.insert(name, Arc::clone(&shared));
        self.templates_by_id.insert(id, Arc::clone(&shared));
        shared
    }

    /// Add a special power template
    pub fn add_template(&mut self, template: SpecialPowerTemplate) {
        let _ = self.add_template_shared(template);
    }

    /// Find a special power template by name
    pub fn find_special_power_template(&self, name: &str) -> Option<&SpecialPowerTemplate> {
        self.templates_by_name.get(name).map(|arc| arc.as_ref())
    }

    /// Find a canonical shared `Arc<SpecialPowerTemplate>` by name.
    pub fn find_special_power_template_arc(&self, name: &str) -> Option<Arc<SpecialPowerTemplate>> {
        self.templates_by_name.get(name).map(Arc::clone)
    }

    /// Find a special power template by ID
    pub fn find_special_power_template_by_id(&self, id: u32) -> Option<&SpecialPowerTemplate> {
        self.templates_by_id.get(&id).map(|arc| arc.as_ref())
    }

    /// Get a special power template by index (for tools/WorldBuilder)
    pub fn get_special_power_template_by_index(
        &self,
        index: usize,
    ) -> Option<&SpecialPowerTemplate> {
        let id = self.template_order.get(index)?;
        self.templates_by_id.get(id).map(|arc| arc.as_ref())
    }

    /// Get the number of special powers
    pub fn get_num_special_powers(&self) -> usize {
        self.template_order.len()
    }

    /// Get the next available ID
    pub fn get_next_id(&mut self) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    /// Check if an object can use a special power.
    /// Matches C++ `SpecialPowerStore::canUseSpecialPower`.
    pub fn can_use_special_power(&self, object_id: u32, template: &SpecialPowerTemplate) -> bool {
        // Wave 342: empty dual-world → false.
        if dual_world_registry_unavailable() {
            return false;
        }

        use crate::object::registry::OBJECT_REGISTRY;

        OBJECT_REGISTRY
            .with_object(object_id, |obj_guard| {
                self.can_use_special_power_for_object(obj_guard, template)
            })
            .unwrap_or(false)
    }

    /// Object-reference variant used when the caller already owns the object.
    pub fn can_use_special_power_for_object(
        &self,
        obj: &crate::object::Object,
        template: &SpecialPowerTemplate,
    ) -> bool {
        if !obj.has_special_power_module_for_power(template) {
            return false;
        }

        let required = template.get_required_science();
        if required == SCIENCE_INVALID {
            return true;
        }

        let Some(player) = obj.get_controlling_player() else {
            return false;
        };
        let Ok(player_guard) = player.read() else {
            return false;
        };

        player_guard.has_science(required)
    }
}

pub fn get_special_power_store_arc() -> game_engine::common::owned_lock::ProjectedRwLock<
    crate::system::engine_stores::WorldDefStores,
    SpecialPowerStore,
> {
    crate::system::engine_stores::active_services().special_power_store()
}

pub fn get_special_power_store() -> Option<
    game_engine::common::owned_lock::ProjectedRwLock<
        crate::system::engine_stores::WorldDefStores,
        SpecialPowerStore,
    >,
> {
    Some(get_special_power_store_arc())
}

pub fn get_special_power_store_mut() -> Option<
    game_engine::common::owned_lock::ProjectedRwLock<
        crate::system::engine_stores::WorldDefStores,
        SpecialPowerStore,
    >,
> {
    Some(get_special_power_store_arc())
}

/// Lock the active world's special-power store for reading.
pub fn with_special_power_store<R>(f: impl FnOnce(&SpecialPowerStore) -> R) -> Option<R> {
    let arc = get_special_power_store_arc();
    let guard = arc.read();
    Some(f(&*guard))
}

pub fn with_special_power_store_mut<R>(f: impl FnOnce(&mut SpecialPowerStore) -> R) -> Option<R> {
    let arc = get_special_power_store_arc();
    let mut guard = arc.write();
    Some(f(&mut *guard))
}

/// INI.cpp1330-1349 stores NULL for None or an unresolved definition in release.
/// Bound missing input is authoritative and never creates a process template.
/// Detached Core adapters retain their original process catalog lookup.
pub(crate) fn special_power_template_from_ini(
    ini: &INI,
    name: &AsciiString,
) -> Option<Arc<SpecialPowerTemplate>> {
    if let Some(definitions) = ini.receiving_special_power_definitions() {
        let definition = definitions.find_template(name.as_str())?;
        let store_arc = get_special_power_store_arc();
        {
            let store = store_arc.read();
            if let Some(existing) = store.find_special_power_template_arc(definition.name.as_str()) {
                return Some(existing);
            }
        }
        let template = convert_from_rts_special_power(definition);
        {
            let mut store = store_arc.write();
            if let Some(existing) = store.find_special_power_template_arc(template.get_name()) {
                return Some(existing);
            }
            return Some(store.add_template_shared(template));
        }
    }
    Some(find_or_create_special_power_template(name))
}

pub fn find_or_create_special_power_template(name: &AsciiString) -> Arc<SpecialPowerTemplate> {
    let store_arc = get_special_power_store_arc();
    {
        let store = store_arc.read();
        if let Some(template) = store.find_special_power_template_arc(name.as_str()) {
            return template;
        }
    }

    // Boot parses SpecialPower.ini into the Common RTS store. Live modules must
    // consume that table (C++ SpecialPowerStore::parseSpecialPowerDefinition).
    let rts_store = get_rts_special_power_store();
    if let Some(rts_template) = rts_store.find_template(name.as_str()) {
        let template = convert_from_rts_special_power(rts_template);
        drop(rts_store);
        let mut store = store_arc.write();
        if let Some(existing) = store.find_special_power_template_arc(template.get_name()) {
            return existing;
        }
        return store.add_template_shared(template);
    }
    drop(rts_store);

    let mut store = store_arc.write();
    if let Some(existing) = store.find_special_power_template_arc(name.as_str()) {
        return existing;
    }
    let id = store.get_next_id();
    let template = match get_ini_special_power_store()
        .and_then(|ini_store| ini_store.find_template(name).cloned())
    {
        Some(ini_template) => build_from_ini_special_power(name, id, &ini_template),
        None => SpecialPowerTemplate::new(name.to_string(), id),
    };
    store.add_template_shared(template)
}

fn parse_bool_property(value: &str) -> bool {
    matches!(
        value.trim().to_ascii_lowercase().as_str(),
        "1" | "true" | "yes"
    )
}

fn parse_duration_frames(value: &str) -> Option<u32> {
    INI::parse_duration_unsigned_int(value).ok()
}

fn parse_academy_classification(value: &str) -> AcademyClassificationType {
    match value.trim().to_ascii_uppercase().as_str() {
        "TACTICAL" => AcademyClassificationType::Tactical,
        "STRATEGIC" => AcademyClassificationType::Strategic,
        "SUPERWEAPON" | "SUPERPOWER" | "ACT_SUPERPOWER" => AcademyClassificationType::Superweapon,
        "DEFENSIVE" => AcademyClassificationType::Defensive,
        "ECONOMIC" => AcademyClassificationType::Economic,
        _ => AcademyClassificationType::Invalid,
    }
}

fn parse_special_power_enum(value: &str) -> Option<SpecialPowerType> {
    let token = value.trim();
    SpecialPowerType::from_exact_name(token)
        .or_else(|| SpecialPowerType::from_exact_name(&token.to_ascii_uppercase()))
}

fn map_science_from_names(names: &[AsciiString]) -> ScienceType {
    let Some(first) = names.first() else {
        return SCIENCE_INVALID;
    };
    if let Some(store) = get_science_store() {
        return store.get_science_from_internal_name(first.as_str());
    }
    SCIENCE_INVALID
}

fn map_rts_academy(classification: RtsAcademyClassificationType) -> AcademyClassificationType {
    match classification {
        RtsAcademyClassificationType::Superpower => AcademyClassificationType::Superweapon,
        RtsAcademyClassificationType::None | RtsAcademyClassificationType::UpgradeRadar => {
            AcademyClassificationType::Invalid
        }
    }
}

fn convert_from_rts_special_power(src: &RtsSpecialPowerTemplate) -> SpecialPowerTemplate {
    SpecialPowerTemplate::new(src.name.clone(), src.id)
        .with_power_type(src.power_type)
        .with_reload_time(src.reload_time)
        .with_required_science(src.required_science)
        .with_initiate_sound(src.initiate_sound.clone())
        .with_initiate_at_location_sound(src.initiate_at_location_sound.clone())
        .with_academy_classification(map_rts_academy(src.academy_classification_type))
        .with_detection_time(src.detection_time)
        .with_view_object_duration(src.view_object_duration)
        .with_view_object_range(src.view_object_range)
        .with_radius_cursor_radius(src.radius_cursor_radius)
        .with_public_timer(src.public_timer)
        .with_shared_n_sync(src.shared_n_sync)
        .with_shortcut_power(src.shortcut_power)
}

fn build_from_ini_special_power(
    name: &AsciiString,
    id: u32,
    ini_template: &IniSpecialPowerTemplate,
) -> SpecialPowerTemplate {
    let mut template = SpecialPowerTemplate::new(name.to_string(), id);
    let props = &ini_template.properties;

    if let Some(enum_value) = props.get("Enum") {
        if let Some(kind) = parse_special_power_enum(enum_value) {
            template = template.with_power_type(kind);
        }
    }

    if let Some(reload) = props
        .get("ReloadTime")
        .and_then(|value| parse_duration_frames(value))
    {
        template = template.with_reload_time(reload);
    } else {
        template = template.with_reload_time(ini_template.recharge_time.round().max(0.0) as u32);
    }

    if ini_template.required_science != crate::common::science::SCIENCE_INVALID {
        template = template.with_required_science(ini_template.required_science);
    } else if let Some(science_value) = props.get("RequiredScience") {
        let sciences: Vec<AsciiString> = science_value
            .split_whitespace()
            .map(AsciiString::from)
            .collect();
        template = template.with_required_science(map_science_from_names(&sciences));
    }

    if let Some(sound) = props.get("InitiateSound") {
        template = template.with_initiate_sound(sound.clone());
    } else if !ini_template.sound_effect.is_empty() {
        template = template.with_initiate_sound(ini_template.sound_effect.as_str().to_string());
    }

    if let Some(sound) = props.get("InitiateAtLocationSound") {
        template = template.with_initiate_at_location_sound(sound.clone());
    }

    if let Some(value) = props.get("PublicTimer") {
        template = template.with_public_timer(parse_bool_property(value));
    } else {
        template = template.with_public_timer(ini_template.public_timer);
    }

    if let Some(value) = props.get("SharedSyncedTimer") {
        template = template.with_shared_n_sync(parse_bool_property(value));
    } else if ini_template.shared_synced_timer {
        template = template.with_shared_n_sync(true);
    } else if !ini_template.shared_sync_group.is_empty() {
        template = template.with_shared_n_sync(true);
    }

    if let Some(value) = props.get("ShortcutPower") {
        template = template.with_shortcut_power(parse_bool_property(value));
    } else {
        template = template.with_shortcut_power(ini_template.shortcut_power);
    }

    if let Some(value) = props.get("DetectionTime") {
        if let Some(frames) = parse_duration_frames(value) {
            template = template.with_detection_time(frames);
        }
    } else {
        template = template.with_detection_time(ini_template.detection_time);
    }

    if let Some(value) = props.get("ViewObjectDuration") {
        if let Some(frames) = parse_duration_frames(value) {
            template = template.with_view_object_duration(frames);
        }
    } else {
        template = template
            .with_view_object_duration(ini_template.view_object_duration.round().max(0.0) as u32);
    }

    if let Some(value) = props.get("ViewObjectRange") {
        if let Ok(range) = value.parse::<f32>() {
            template = template.with_view_object_range(range);
        }
    } else {
        template = template.with_view_object_range(ini_template.range);
    }

    if let Some(value) = props.get("RadiusCursorRadius") {
        if let Ok(radius) = value.parse::<f32>() {
            template = template.with_radius_cursor_radius(radius);
        }
    }

    if let Some(value) = props.get("AcademyClassify") {
        template = template.with_academy_classification(parse_academy_classification(value));
    }

    template
}
