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
    SpecialPowerTemplate as RtsSpecialPowerTemplate, SpecialPowerType as RtsSpecialPowerType,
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
    SpecialPowerType::from_str(token)
        .or_else(|| SpecialPowerType::from_str(&token.to_ascii_uppercase()))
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

fn map_rts_power_type(power_type: RtsSpecialPowerType) -> SpecialPowerType {
    match power_type {
        RtsSpecialPowerType::Invalid => SpecialPowerType::Invalid,
        RtsSpecialPowerType::DaisyCutter => SpecialPowerType::DaisyCutter,
        RtsSpecialPowerType::ParadropAmerica => SpecialPowerType::ParadropAmerica,
        RtsSpecialPowerType::CarpetBomb => SpecialPowerType::CarpetBomb,
        RtsSpecialPowerType::ClusterMines => SpecialPowerType::ClusterMines,
        RtsSpecialPowerType::EmpPulse => SpecialPowerType::EmpPulse,
        RtsSpecialPowerType::NapalmStrike => SpecialPowerType::NapalmStrike,
        RtsSpecialPowerType::CashHack => SpecialPowerType::CashHack,
        RtsSpecialPowerType::NeutronMissile => SpecialPowerType::NeutronMissile,
        RtsSpecialPowerType::SpySatellite => SpecialPowerType::SpySatellite,
        RtsSpecialPowerType::Defector => SpecialPowerType::Defector,
        RtsSpecialPowerType::TerrorCell => SpecialPowerType::TerrorCell,
        RtsSpecialPowerType::Ambush => SpecialPowerType::Ambush,
        RtsSpecialPowerType::BlackMarketNuke => SpecialPowerType::BlackMarketNuke,
        RtsSpecialPowerType::AnthraxBomb => SpecialPowerType::AnthraxBomb,
        RtsSpecialPowerType::ScudStorm => SpecialPowerType::ScudStorm,
        RtsSpecialPowerType::Demoralize => SpecialPowerType::Demoralize,
        RtsSpecialPowerType::CrateDrop => SpecialPowerType::CrateDrop,
        RtsSpecialPowerType::A10ThunderboltStrike => SpecialPowerType::A10ThunderboltStrike,
        RtsSpecialPowerType::DetonateDirtyNuke => SpecialPowerType::DetonateDirtyNuke,
        RtsSpecialPowerType::ArtilleryBarrage => SpecialPowerType::ArtilleryBarrage,
        RtsSpecialPowerType::MissileDefenderLaserGuidedMissiles => {
            SpecialPowerType::MissileDefenderLaserGuidedMissiles
        }
        RtsSpecialPowerType::RemoteCharges => SpecialPowerType::RemoteCharges,
        RtsSpecialPowerType::TimedCharges => SpecialPowerType::TimedCharges,
        RtsSpecialPowerType::HelixNapalmBomb => SpecialPowerType::HelixNapalmBomb,
        RtsSpecialPowerType::HackerDisableBuilding => SpecialPowerType::HackerDisableBuilding,
        RtsSpecialPowerType::TankHunterTntAttack => SpecialPowerType::TankHunterTntAttack,
        RtsSpecialPowerType::BlackLotusCaptureBuilding => {
            SpecialPowerType::BlackLotusCaptureBuilding
        }
        RtsSpecialPowerType::BlackLotusDisableVehicleHack => {
            SpecialPowerType::BlackLotusDisableVehicleHack
        }
        RtsSpecialPowerType::BlackLotusStealCashHack => SpecialPowerType::BlackLotusStealCashHack,
        RtsSpecialPowerType::InfantryCaptureBuilding => SpecialPowerType::InfantryCaptureBuilding,
        RtsSpecialPowerType::RadarVanScan => SpecialPowerType::RadarVanScan,
        RtsSpecialPowerType::SpyDrone => SpecialPowerType::SpyDrone,
        RtsSpecialPowerType::DisguiseAsVehicle => SpecialPowerType::DisguiseAsVehicle,
        RtsSpecialPowerType::BoobyTrap => SpecialPowerType::BoobyTrap,
        RtsSpecialPowerType::RepairVehicles => SpecialPowerType::RepairVehicles,
        RtsSpecialPowerType::ParticleUplinkCannon => SpecialPowerType::ParticleUplinkCannon,
        RtsSpecialPowerType::CashBounty => SpecialPowerType::CashBounty,
        RtsSpecialPowerType::ChangeBattlePlans => SpecialPowerType::ChangeBattlePlans,
        RtsSpecialPowerType::CiaIntelligence => SpecialPowerType::CiaIntelligence,
        RtsSpecialPowerType::CleanupArea => SpecialPowerType::CleanupArea,
        RtsSpecialPowerType::LaunchBaikonurRocket => SpecialPowerType::LaunchBaikonurRocket,
        RtsSpecialPowerType::SpectreGunship => SpecialPowerType::SpectreGunship,
        RtsSpecialPowerType::GpsScrambler => SpecialPowerType::GpsScrambler,
        RtsSpecialPowerType::Frenzy => SpecialPowerType::Frenzy,
        RtsSpecialPowerType::SneakAttack => SpecialPowerType::SneakAttack,
        RtsSpecialPowerType::ChinaCarpetBomb => SpecialPowerType::ChinaCarpetBomb,
        RtsSpecialPowerType::EarlyChinaCarpetBomb => SpecialPowerType::EarlyChinaCarpetBomb,
        RtsSpecialPowerType::LeafletDrop => SpecialPowerType::LeafletDrop,
        RtsSpecialPowerType::EarlyLeafletDrop => SpecialPowerType::EarlyLeafletDrop,
        RtsSpecialPowerType::EarlyFrenzy => SpecialPowerType::EarlyFrenzy,
        RtsSpecialPowerType::CommunicationsDownload => SpecialPowerType::CommunicationsDownload,
        RtsSpecialPowerType::EarlyRepairVehicles => SpecialPowerType::EarlyRepairVehicles,
        RtsSpecialPowerType::TankParadrop => SpecialPowerType::TankParadrop,
        RtsSpecialPowerType::SupwParticleUplinkCannon => SpecialPowerType::SupwParticleUplinkCannon,
        RtsSpecialPowerType::AirfDaisyCutter => SpecialPowerType::AirfDaisyCutter,
        RtsSpecialPowerType::NukeClusterMines => SpecialPowerType::NukeClusterMines,
        RtsSpecialPowerType::NukeNeutronMissile => SpecialPowerType::NukeNeutronMissile,
        RtsSpecialPowerType::AirfA10ThunderboltStrike => SpecialPowerType::AirfA10ThunderboltStrike,
        RtsSpecialPowerType::AirfSpectreGunship => SpecialPowerType::AirfSpectreGunship,
        RtsSpecialPowerType::InfaParadropAmerica => SpecialPowerType::InfaParadropAmerica,
        RtsSpecialPowerType::SlthGpsScrambler => SpecialPowerType::SlthGpsScrambler,
        RtsSpecialPowerType::AirfCarpetBomb => SpecialPowerType::AirfCarpetBomb,
        RtsSpecialPowerType::SuprCruiseMissile => SpecialPowerType::SuprCruiseMissile,
        RtsSpecialPowerType::LazrParticleUplinkCannon => SpecialPowerType::LazrParticleUplinkCannon,
        RtsSpecialPowerType::SupwNeutronMissile => SpecialPowerType::SupwNeutronMissile,
        RtsSpecialPowerType::BattleshipBombardment => SpecialPowerType::BattleshipBombardment,
    }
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
        .with_power_type(map_rts_power_type(src.power_type))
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::object::Object;
    use crate::object::registry::OBJECT_REGISTRY;
    use crate::player::{Player, player_list};
    use std::sync::RwLock;

    #[test]
    fn test_special_power_template_creation() {
        let template = SpecialPowerTemplate::new("TestPower".to_string(), 1)
            .with_power_type(SpecialPowerType::CarpetBomb)
            .with_reload_time(3000)
            .with_public_timer(true);

        assert_eq!(template.get_name(), "TestPower");
        assert_eq!(template.get_id(), 1);
        assert_eq!(
            template.get_special_power_type(),
            SpecialPowerType::CarpetBomb
        );
        assert_eq!(template.get_reload_time(), 3000);
        assert!(template.has_public_timer());
    }

    #[test]
    fn test_special_power_store() {
        let mut store = SpecialPowerStore::new();

        let template = SpecialPowerTemplate::new("TestPower".to_string(), 1)
            .with_power_type(SpecialPowerType::NapalmStrike)
            .with_reload_time(5000);

        store.add_template(template);

        assert_eq!(store.get_num_special_powers(), 1);

        let found = store.find_special_power_template("TestPower");
        assert!(found.is_some());
        assert_eq!(
            found.unwrap().get_special_power_type(),
            SpecialPowerType::NapalmStrike
        );

        let found_by_id = store.find_special_power_template_by_id(1);
        assert!(found_by_id.is_some());
    }

    #[test]
    fn can_use_special_power_requires_matching_object_module() {
        OBJECT_REGISTRY.clear();
        player_list().write().unwrap().clear();

        let store = SpecialPowerStore::new();
        let template = SpecialPowerTemplate::new("MissingModulePower".to_string(), 77);
        let object = Arc::new(RwLock::new(Object::new_test(9001, 100.0)));
        OBJECT_REGISTRY.register_object(9001, &object);

        assert!(!store.can_use_special_power(9001, &template));

        OBJECT_REGISTRY.clear();
    }

    #[test]
    fn special_power_store_indexes_in_insertion_order() {
        let mut store = SpecialPowerStore::new();

        store.add_template(SpecialPowerTemplate::new("FirstPower".to_string(), 20));
        store.add_template(SpecialPowerTemplate::new("SecondPower".to_string(), 10));
        store.add_template(SpecialPowerTemplate::new("ThirdPower".to_string(), 30));

        assert_eq!(
            store
                .get_special_power_template_by_index(0)
                .map(SpecialPowerTemplate::get_name),
            Some("FirstPower")
        );
        assert_eq!(
            store
                .get_special_power_template_by_index(1)
                .map(SpecialPowerTemplate::get_name),
            Some("SecondPower")
        );
        assert_eq!(
            store
                .get_special_power_template_by_index(2)
                .map(SpecialPowerTemplate::get_name),
            Some("ThirdPower")
        );
        assert!(store.get_special_power_template_by_index(3).is_none());
    }

    #[test]
    fn ini_special_power_radius_cursor_defaults_to_zero_when_absent() {
        let mut ini_template = IniSpecialPowerTemplate::new(AsciiString::from("NoCursorRadius"));
        ini_template
            .properties
            .insert("ReloadTime".to_string(), "1000".to_string());
        ini_template.radius = 50.0;

        let template =
            build_from_ini_special_power(&AsciiString::from("NoCursorRadius"), 1, &ini_template);

        assert_eq!(template.get_radius_cursor_radius(), 0.0);
    }

    #[test]
    fn ini_special_power_radius_cursor_uses_explicit_cpp_field() {
        let mut ini_template = IniSpecialPowerTemplate::new(AsciiString::from("HasCursorRadius"));
        ini_template
            .properties
            .insert("RadiusCursorRadius".to_string(), "60".to_string());
        ini_template.radius = 50.0;

        let template =
            build_from_ini_special_power(&AsciiString::from("HasCursorRadius"), 2, &ini_template);

        assert_eq!(template.get_radius_cursor_radius(), 60.0);
    }

    #[test]
    fn ini_special_power_generic_fields_do_not_populate_cpp_template_fields() {
        let mut ini_template = IniSpecialPowerTemplate::new(AsciiString::from("GenericOnly"));
        ini_template.recharge_time = 30.0;
        ini_template.range = 100.0;
        ini_template.view_object_duration = 10.0;

        let template =
            build_from_ini_special_power(&AsciiString::from("GenericOnly"), 3, &ini_template);

        assert_eq!(template.get_reload_time(), 30);
        assert_eq!(template.get_view_object_duration(), 10);
        assert_eq!(template.get_view_object_range(), 100.0);
    }

    #[test]
    fn ini_special_power_cpp_fields_populate_timing_and_view_fields() {
        let mut ini_template = IniSpecialPowerTemplate::new(AsciiString::from("CppFields"));
        ini_template
            .properties
            .insert("ReloadTime".to_string(), "3000".to_string());
        ini_template
            .properties
            .insert("ViewObjectDuration".to_string(), "1500ms".to_string());
        ini_template
            .properties
            .insert("ViewObjectRange".to_string(), "250".to_string());
        ini_template.recharge_time = 30.0;
        ini_template.range = 100.0;

        let template =
            build_from_ini_special_power(&AsciiString::from("CppFields"), 4, &ini_template);

        assert_eq!(template.get_reload_time(), 90);
        assert_eq!(template.get_view_object_duration(), 45);
        assert_eq!(template.get_view_object_range(), 250.0);
    }

    #[test]
    fn test_audio_event() {
        use game_engine::common::audio::{AudioEventRts, OwnerType};
        use game_engine::common::system::geometry::Coord3D;
        let mut event = AudioEventRts::with_event_name("TestSound");
        event.set_object_id(42);
        event.set_position(&Coord3D::new(100.0, 200.0, 50.0));
        event.set_player_index(1);

        assert_eq!(event.event_name, "TestSound");
        assert_eq!(event.object_id, 42);
        // C++ AudioEventRTS.cpp:529-567 rejects changing the owner kind.
        assert_eq!(event.position_of_audio, Coord3D::ZERO);
        assert_eq!(event.owner_type, OwnerType::Object);
        assert_eq!(event.player_index, 1);

        let mut positional = AudioEventRts::with_event_name("TestSound");
        positional.set_position(&Coord3D::new(100.0, 200.0, 50.0));
        positional.set_object_id(42);
        positional.set_player_index(1);
        assert_eq!(positional.event_name, "TestSound");
        assert_eq!(
            positional.get_position().copied(),
            Some(Coord3D::new(100.0, 200.0, 50.0))
        );
        assert_eq!(positional.object_id, u32::MAX);
        assert_eq!(positional.owner_type, OwnerType::Positional);
        assert_eq!(positional.player_index, 1);
    }

    #[test]
    fn parse_duration_frames_uses_canonical_duration_parser() {
        assert_eq!(parse_duration_frames("1500ms"), Some(45));
        // C++ INI::parseDurationUnsignedInt (INI.cpp:1693-1697) uses scanUnsignedInt ("%u"):
        // "1.5s" scans 1 ms -> ceil(1 * 30 / 1000) == 1 frame.
        assert_eq!(parse_duration_frames("1.5s"), Some(1));
        assert_eq!(parse_duration_frames(""), None);
    }

    #[test]
    fn parse_academy_classification_accepts_cpp_tokens() {
        assert_eq!(
            parse_academy_classification("ACT_SUPERPOWER"),
            AcademyClassificationType::Superweapon
        );
        assert_eq!(
            parse_academy_classification("SUPERPOWER"),
            AcademyClassificationType::Superweapon
        );
    }
}
