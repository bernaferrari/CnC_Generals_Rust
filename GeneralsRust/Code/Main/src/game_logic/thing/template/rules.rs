use super::*;

/// ActiveBody subclasses expose health/history; InactiveBody inherits the
/// empty BodyModule interface. This is effective immutable content, not status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) enum BodyKind {
    Active,
    Inactive,
    /// ActiveBody-family ImmortalBody (ImmortalBody.cpp:31-37 health floor).
    Immortal,
    /// ActiveBody-family HighlanderBody (HighlanderBody.cpp:33-34 floor;
    /// DAMAGE_UNRESISTABLE still kills).
    Highlander,
}

impl BodyKind {
    pub(crate) fn from_module_class(name: &str) -> Option<Self> {
        if name.eq_ignore_ascii_case("InactiveBody") {
            Some(Self::Inactive)
        } else if name.eq_ignore_ascii_case("ImmortalBody") {
            Some(Self::Immortal)
        } else if name.eq_ignore_ascii_case("HighlanderBody") {
            Some(Self::Highlander)
        } else if [
            "ActiveBody",
            "StructureBody",
            "HiveStructureBody",
            "UndeadBody",
        ]
        .iter()
        .any(|class| name.eq_ignore_ascii_case(class))
        {
            Some(Self::Active)
        } else {
            None
        }
    }
}

/// C++ `UpgradeMuxData` trigger fields of one authored upgrade module
/// (`TriggeredBy`, `ConflictsWith`, `RequiresAllTriggers`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpgradeMuxTriggers {
    pub triggered_by: Vec<String>,
    pub conflicts_with: Vec<String>,
    pub requires_all: bool,
}

impl UpgradeMuxTriggers {
    /// UpgradeMux::testUpgradeConditions against the upgrade set `has`.
    pub fn satisfied_by(&self, has: &impl Fn(&str) -> bool) -> bool {
        if self.triggered_by.is_empty() || self.conflicts_with.iter().any(|name| has(name)) {
            return false;
        }
        if self.requires_all {
            self.triggered_by.iter().all(|name| has(name))
        } else {
            self.triggered_by.iter().any(|name| has(name))
        }
    }
}

/// One authored `HordeUpdate` module (HordeUpdate.cpp `HordeUpdateModuleData`).
/// Defaults are the C++ module-data constructor values.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HordeUpdateRules {
    /// `UpdateRate` in logic frames (default LOGICFRAMES_PER_SECOND).
    pub update_rate_frames: u32,
    /// `KindOf` the other object must match (C++ `isKindOfMulti`).
    pub kind_of_mask: u128,
    /// `Count` — members within `Radius` (including self) for true hordesman.
    pub min_count: i32,
    /// `Radius` — FROM_BOUNDINGSPHERE_3D scan range.
    pub min_dist: f32,
    /// `RubOffRadius` — FROM_CENTER_2D honorary distance to a true member.
    pub rub_off_radius: f32,
    pub allies_only: bool,
    pub exact_match: bool,
    pub allowed_nationalism: bool,
}

impl Default for HordeUpdateRules {
    fn default() -> Self {
        Self {
            update_rate_frames: 30,
            kind_of_mask: 0,
            min_count: 0,
            min_dist: 0.0,
            rub_off_radius: 20.0,
            allies_only: true,
            exact_match: false,
            allowed_nationalism: true,
        }
    }
}

/// One authored `ModelConditionUpgrade` (ModelConditionUpgrade.cpp).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelConditionUpgradeRule {
    /// Module tag; keys the Object's `UpgradeMux::m_upgradeExecuted` latch.
    pub tag: String,
    pub mux: UpgradeMuxTriggers,
    /// `ConditionFlag` as a C++ ModelConditionFlags bit index.
    pub condition_bit: Option<u32>,
}

/// One authored `SubObjectsUpgrade` (SubObjectsUpgrade.cpp).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubObjectsUpgradeRule {
    /// Module tag; keys the Object's `UpgradeMux::m_upgradeExecuted` latch.
    pub tag: String,
    pub mux: UpgradeMuxTriggers,
    pub show: Vec<String>,
    pub hide: Vec<String>,
}

/// Name-based compatibility checks used by recurring host updates.
#[derive(Debug, Clone)]
pub(crate) struct LegacyTemplateTraits {
    pub(super) source_name: String,
    pub(crate) wave_guide: bool,
    pub(crate) ambulance_healer: bool,
    pub(crate) microwave_tank: bool,
    pub(crate) black_market: bool,
    pub(crate) fake_black_market: bool,
    pub(crate) oil_derrick: bool,
    pub(crate) supply_drop_zone: bool,
    pub(crate) missile_launcher: Option<crate::command_system::SpecialPowerType>,
    pub(crate) bridge_span: bool,
    pub(crate) height_die: Option<crate::game_logic::host_height_die::HeightDieIni>,
    pub(crate) lifetime_msec_range: Option<(u32, u32)>,
    pub(crate) gla_worker: bool,
    pub(crate) auto_find_healing: bool,
    pub(crate) mobile_name_fallback: bool,
    pub(crate) angry_mob_nexus: bool,
}

fn contains_ascii_icase(haystack: &str, needle: &[u8]) -> bool {
    let bytes = haystack.as_bytes();
    bytes.len() >= needle.len()
        && bytes
            .windows(needle.len())
            .any(|w| w.iter().zip(needle).all(|(a, b)| a.to_ascii_lowercase() == *b))
}

impl LegacyTemplateTraits {
    pub(super) fn from_name(name: &str) -> Self {
        use crate::game_logic::{
            host_black_market, host_ecm_jam, host_gla_worker, host_heal, host_height_die,
            host_microwave, host_missile_launcher_building_update, host_oil_derrick,
            host_supply_drop_zone, host_usa_pilot, host_wave_guide,
        };

        Self {
            source_name: name.to_owned(),
            wave_guide: host_wave_guide::is_wave_guide_template(name),
            ambulance_healer: host_heal::is_ambulance_healer(name),
            microwave_tank: host_microwave::is_microwave_tank(name),
            black_market: host_black_market::is_black_market_template(name),
            fake_black_market: host_black_market::is_fake_black_market_template(name),
            oil_derrick: host_oil_derrick::is_oil_derrick_template(name),
            supply_drop_zone: host_supply_drop_zone::is_supply_drop_zone_template(name),
            missile_launcher: host_missile_launcher_building_update::special_power_from_object_template(name),
            bridge_span: generals_sim::bridge_behavior::is_bridge_span_template(name),
            height_die: host_height_die::height_die_ini_for_template(name),
            lifetime_msec_range: crate::game_logic::object::lifetime_msec_range_for_template(name),
            gla_worker: host_gla_worker::is_gla_worker_template(name),
            auto_find_healing: host_usa_pilot::is_auto_find_healing_template(name),
            mobile_name_fallback: contains_ascii_icase(name, b"dozer")
                || contains_ascii_icase(name, b"worker")
                || contains_ascii_icase(name, b"construction"),
            angry_mob_nexus: crate::game_logic::host_angry_mob::is_angry_mob_nexus_template(name),
        }
    }
}
