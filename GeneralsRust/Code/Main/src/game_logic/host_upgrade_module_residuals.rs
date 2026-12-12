//! Host upgrade-module residuals: UnpauseSpecialPower / WeaponBonus.
//!
//! C++ modules:
//! - `UnpauseSpecialPowerUpgrade::upgradeImplementation` →
//!   matching `SpecialPowerModule::pauseCountdown(FALSE)`
//! - `WeaponBonusUpgrade::upgradeImplementation` →
//!   `Object::setWeaponBonusCondition(WEAPONBONUSCONDITION_PLAYER_UPGRADE)`
//!
//! Residual playability slice:
//! - AP Bullets/Rockets, Uranium Shells, Laser Missiles, Chain Guns, Camo, Composite Armor
//!   set PLAYER_UPGRADE weapon-bonus condition bit
//! - Cost multiplier applied at train/construct afford+spend residual
//!
//! Fail-closed: not full KindOf mask multi-bit TEST_KINDOFMASK_MULTI matrix /
//! SpecialPowerModule pausedPercent frame-slide Xfer / WeaponBonus.ini table merge.

use crate::command_system::SpecialPowerType;
use crate::game_logic::KindOf;
use crate::game_logic::host_enum_table_residual::weapon_bonus_condition_name_index;
use serde::{Deserialize, Serialize};

/// C++ WEAPONBONUSCONDITION_PLAYER_UPGRADE residual ordinal.
pub fn player_upgrade_weapon_bonus_bit() -> u32 {
    weapon_bonus_condition_name_index("PLAYER_UPGRADE").unwrap_or(5) as u32
}

/// One KindOfPercentProductionChange residual entry (C++ ref-counted).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KindOfProductionCostChange {
    /// Exact C++ KindOfMaskType value. Zero is the valid NONE mask and matches
    /// every template under TEST_KINDOFMASK_MULTI.
    #[serde(default)]
    pub kind_of_bits: u128,
    /// Legacy symbolic value retained for old host-only snapshot records.
    pub kind_of: String,
    pub percent: f32,
    pub ref_count: u32,
}

impl KindOfProductionCostChange {
    // Old host snapshots store names, while Player Xfer restores retail masks.
    // Unknown names must never alias NONE, which discounts every template.
    fn symbolic_mask(name: &str) -> Option<u128> {
        use game_engine::common::system::kind_of::KindOfMask;

        let name = name.trim();
        if name.eq_ignore_ascii_case("NONE") {
            return Some(0);
        }
        // An unknown qualifier must not widen a discount to every base unit.
        let bits = name.split_whitespace().try_fold(0, |mask, token| {
            KindOfMask::from_string(token).map(|flag| mask | flag.bits())
        })?;
        (bits != 0).then_some(bits)
    }

    fn mask(&self) -> Option<u128> {
        if self.kind_of_bits != 0 {
            Some(self.kind_of_bits)
        } else {
            Self::symbolic_mask(&self.kind_of)
        }
    }

    pub fn new(kind_of: impl Into<String>, percent: f32) -> Self {
        Self {
            kind_of_bits: 0,
            kind_of: kind_of.into(),
            percent,
            ref_count: 1,
        }
    }
}

/// C++ Player::addKindOfProductionCostChange: exact mask and float equality,
/// with the native unsigned reference count behavior.
pub fn add_authored_kind_of_production_cost_change(
    list: &mut Vec<KindOfProductionCostChange>,
    kind_of_bits: u128,
    percent: f32,
) {
    if let Some(entry) = list
        .iter_mut()
        .find(|entry| entry.percent == percent && entry.mask() == Some(kind_of_bits))
    {
        entry.ref_count = entry.ref_count.wrapping_add(1);
    } else {
        list.push(KindOfProductionCostChange {
            kind_of_bits,
            kind_of: if kind_of_bits == 0 {
                "NONE".to_owned()
            } else {
                String::new()
            },
            percent,
            ref_count: 1,
        });
    }
}

/// C++ Player::removeKindOfProductionCostChange exact lookup/ref decrement.
pub fn remove_authored_kind_of_production_cost_change(
    list: &mut Vec<KindOfProductionCostChange>,
    kind_of_bits: u128,
    percent: f32,
) {
    let Some(index) = list
        .iter()
        .position(|entry| entry.percent == percent && entry.mask() == Some(kind_of_bits))
    else {
        return;
    };
    list[index].ref_count = list[index].ref_count.wrapping_sub(1);
    if list[index].ref_count == 0 {
        list.remove(index);
    }
}

/// C++ TEST_KINDOFMASK_MULTI(templateKindOf, authoredKindOf, NONE): all
/// authored bits must be present; each matching list row multiplies once.
pub fn production_cost_factor_for_mask(
    list: &[KindOfProductionCostChange],
    template_kind_of_bits: u128,
) -> f32 {
    list.iter().fold(1.0, |factor, entry| {
        if entry
            .mask()
            .is_some_and(|mask| template_kind_of_bits & mask == mask)
        {
            factor * (1.0 + entry.percent)
        } else {
            factor
        }
    })
}

/// C++ Player::addKindOfProductionCostChange residual.
pub fn add_kind_of_production_cost_change(
    list: &mut Vec<KindOfProductionCostChange>,
    kind_of: &str,
    percent: f32,
) {
    if let Some(bits) = KindOfProductionCostChange::symbolic_mask(kind_of) {
        return add_authored_kind_of_production_cost_change(list, bits, percent);
    }
    if let Some(entry) = list.iter_mut().find(|entry| {
        entry.kind_of_bits == 0
            && entry.percent == percent
            && entry.kind_of.eq_ignore_ascii_case(kind_of)
    }) {
        entry.ref_count = entry.ref_count.wrapping_add(1);
    } else {
        list.push(KindOfProductionCostChange::new(kind_of, percent));
    }
}

/// C++ Player::removeKindOfProductionCostChange residual.
pub fn remove_kind_of_production_cost_change(
    list: &mut Vec<KindOfProductionCostChange>,
    kind_of: &str,
    percent: f32,
) {
    if let Some(bits) = KindOfProductionCostChange::symbolic_mask(kind_of) {
        return remove_authored_kind_of_production_cost_change(list, bits, percent);
    }
    if let Some(index) = list.iter().position(|entry| {
        entry.kind_of_bits == 0
            && entry.percent == percent
            && entry.kind_of.eq_ignore_ascii_case(kind_of)
    }) {
        list[index].ref_count = list[index].ref_count.wrapping_sub(1);
        if list[index].ref_count == 0 {
            list.remove(index);
        }
    }
}

/// C++ Player::getProductionCostChangeBasedOnKindOf residual.
/// Returns multiplicative factor starting at 1.0.
pub fn production_cost_factor_for_kindof(
    list: &[KindOfProductionCostChange],
    kind_names: &[&str],
) -> f32 {
    // Player snapshot restore canonicalizes symbolic entries into retail masks.
    // A template without a receiving INI definition still supplies kind names.
    // Match both representations in list order, including mixed post-load rows.
    let mut template_bits = None;
    let mut factor = 1.0_f32;
    for entry in list {
        let applies = match entry.mask() {
            Some(0) => true,
            Some(mask) => {
                let bits = *template_bits.get_or_insert_with(|| {
                    use game_engine::common::system::kind_of::KindOfMask;
                    kind_names
                        .iter()
                        .filter_map(|name| KindOfMask::from_string(name))
                        .fold(0, |mask, flag| mask | flag.bits())
                });
                bits & mask == mask
            }
            None => kind_names
                .iter()
                .any(|kind| entry.kind_of.eq_ignore_ascii_case(kind)),
        };
        if applies {
            factor *= 1.0 + entry.percent;
        }
    }
    factor
}

/// Map KindOf bits used for residual cost peels into name tokens.
pub fn kindof_cost_tokens(
    is_vehicle: bool,
    is_infantry: bool,
    is_aircraft: bool,
    is_structure: bool,
) -> Vec<&'static str> {
    let mut v = Vec::new();
    if is_vehicle {
        v.push("VEHICLE");
    }
    if is_infantry {
        v.push("INFANTRY");
    }
    if is_aircraft {
        v.push("AIRCRAFT");
    }
    if is_structure {
        v.push("STRUCTURE");
    }
    v
}

/// UnpauseSpecialPowerUpgrade peels: upgrade → special power type residual.
pub fn unpause_power_for_upgrade(upgrade: &str) -> Option<SpecialPowerType> {
    let n = upgrade.to_ascii_lowercase();
    if n.contains("infantrycapturebuilding") || n.contains("capturebuilding") {
        // Ranger/RedGuard/Rebel capture share Upgrade_InfantryCaptureBuilding.
        return Some(SpecialPowerType::RangerCaptureBuilding);
    }
    if n.contains("radarvanscan") || n.contains("radar_van_scan") {
        return Some(SpecialPowerType::RadarScan);
    }
    if n.contains("helixnapalm") || n.contains("helix_napalm") {
        return Some(SpecialPowerType::HelixNapalmBomb);
    }
    if n.contains("helixnuke") || n.contains("helix_nuke") {
        // C++ UnpauseSpecialPowerUpgrade matches SpecialPowerTemplate
        // Nuke_SpecialAbilityHelixNukeBomb — not the NuclearMissile SW.
        return Some(SpecialPowerType::HelixNukeBomb);
    }
    None
}

/// Powers that retail StartsPaused=Yes and need UnpauseSpecialPowerUpgrade.
pub fn power_starts_paused(power: &SpecialPowerType) -> bool {
    matches!(
        power,
        SpecialPowerType::RangerCaptureBuilding
            | SpecialPowerType::RedGuardCaptureBuilding
            | SpecialPowerType::RebelCaptureBuilding
            | SpecialPowerType::RadarScan
            | SpecialPowerType::HelixNapalmBomb
            | SpecialPowerType::HelixNukeBomb
    )
}

/// Expand capture unpause to all three faction capture powers.
pub fn unpause_power_family(power: SpecialPowerType) -> Vec<SpecialPowerType> {
    match power {
        SpecialPowerType::RangerCaptureBuilding
        | SpecialPowerType::RedGuardCaptureBuilding
        | SpecialPowerType::RebelCaptureBuilding => vec![
            SpecialPowerType::RangerCaptureBuilding,
            SpecialPowerType::RedGuardCaptureBuilding,
            SpecialPowerType::RebelCaptureBuilding,
        ],
        other => vec![other],
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HostUpgradeModuleResidualLog {
    pub cost_modifier_applications: u32,
    pub unpause_applications: u32,
    pub weapon_bonus_applications: u32,
    pub weapon_set_applications: u32,
    pub armor_set_applications: u32,
    pub locomotor_set_applications: u32,
    pub last_upgrade: String,
}

impl HostUpgradeModuleResidualLog {
    pub fn record_cost(&mut self, upgrade: &str) {
        self.cost_modifier_applications = self.cost_modifier_applications.saturating_add(1);
        self.last_upgrade = upgrade.to_string();
    }
    pub fn record_unpause(&mut self, upgrade: &str) {
        self.unpause_applications = self.unpause_applications.saturating_add(1);
        self.last_upgrade = upgrade.to_string();
    }
    pub fn record_weapon_bonus(&mut self, upgrade: &str) {
        self.weapon_bonus_applications = self.weapon_bonus_applications.saturating_add(1);
        self.last_upgrade = upgrade.to_string();
    }
    pub fn record_weapon_set(&mut self, upgrade: &str) {
        self.weapon_set_applications = self.weapon_set_applications.saturating_add(1);
        self.last_upgrade = upgrade.to_string();
    }
    pub fn record_armor_set(&mut self, upgrade: &str) {
        self.armor_set_applications = self.armor_set_applications.saturating_add(1);
        self.last_upgrade = upgrade.to_string();
    }
    pub fn record_locomotor_set(&mut self, upgrade: &str) {
        self.locomotor_set_applications = self.locomotor_set_applications.saturating_add(1);
        self.last_upgrade = upgrade.to_string();
    }
}

/// Apply a modified build cost with C++ `ThingTemplate::calcCostToBuild`
/// integer-return semantics.
///
/// C++ multiplies the authored integer cost by the Player's real modifiers,
/// then converts the result to `Int` at the return boundary.  That conversion
/// truncates toward zero; rounding would overcharge values such as
/// `101 * 0.8` to 81 instead of the retail 80.
pub fn apply_production_cost_factor(base_supplies: u32, factor: f32) -> u32 {
    if base_supplies == 0 {
        return 0;
    }
    let f = factor.max(0.0);
    let v = (base_supplies as f32) * f;
    // C++ `Real` cost then `Int` return conversion.
    v.trunc().max(0.0) as u32
}

/// KindOf token match helper from host KindOf flags.
pub fn tokens_from_kindof(k: KindOf) -> Vec<&'static str> {
    // KindOf is bitflags-like in host — use is_* helpers via match on known bits.
    // Callers pass explicit booleans when KindOf API differs.
    let _ = k;
    Vec::new()
}

// ---------------------------------------------------------------------------
// WeaponSetUpgrade / ArmorUpgrade / LocomotorSetUpgrade residuals
// ---------------------------------------------------------------------------

/// Residual name peels used only when Object INI is unavailable.
/// Retail LocomotorSetUpgrade TriggeredBy: WorkerShoes, NuclearTanks.
/// Heroic rank (`Upgrade_Veterancy_HEROIC`) and AutoLoader are not modules —
/// C++ only swaps via `Behavior = LocomotorSetUpgrade`.
fn is_residual_locomotor_set_upgrade_peel(upgrade: &str) -> bool {
    let n = upgrade.to_ascii_lowercase();
    n.contains("workershoes") || n.contains("nucleartanks")
}

/// C++ `LocomotorSetUpgrade` residual peel (no template). Heroic / AutoLoader
/// are not peels — they only fire when the object authors the module.
pub fn is_locomotor_set_upgrade(upgrade: &str) -> bool {
    is_residual_locomotor_set_upgrade_peel(upgrade)
}

/// Authored `Behavior = LocomotorSetUpgrade` + `TriggeredBy` on `template_name`.
/// `None` when the asset catalog is missing or the template is unknown.
pub fn template_locomotor_set_upgrade_triggered(
    template_name: &str,
    upgrade_name: &str,
) -> Option<bool> {
    let am = crate::assets::get_asset_manager()?;
    let mgr = am.lock().ok()?;
    let def = mgr
        .get_object_definition(template_name)
        .or_else(|| mgr.resolve_object_definition(template_name, None))?;
    Some(definition_locomotor_set_upgrade_triggered(
        &def,
        upgrade_name,
    ))
}

fn definition_locomotor_set_upgrade_triggered(
    definition: &crate::assets::ini_parser::ObjectDefinition,
    upgrade_name: &str,
) -> bool {
    definition.behavior_modules.iter().any(|module| {
        module
            .class_name
            .eq_ignore_ascii_case("LocomotorSetUpgrade")
            && module.attribute("TriggeredBy").is_some_and(|triggered| {
                crate::game_logic::host_status_bits_upgrade::triggered_by_lists_upgrade(
                    triggered,
                    upgrade_name,
                )
            })
    })
}

/// C++ only `LocomotorSetUpgrade::upgradeImplementation` swaps. INI module
/// wins when the template is known; residual peels cover catalog-less tests.
pub fn should_apply_locomotor_set_upgrade(template_name: &str, upgrade: &str) -> bool {
    match template_locomotor_set_upgrade_triggered(template_name, upgrade) {
        Some(has_module) => has_module,
        None => is_residual_locomotor_set_upgrade_peel(upgrade),
    }
}

/// The canonical C++ set ordinal, shared with GameLogic.
pub use game_engine::common::thing::ai_update_data::LocomotorSetType as HostLocomotorSetKind;

/// Object-owned, declaration-ordered members of one authored Locomotor row.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AuthoredLocomotorSet {
    pub kind: HostLocomotorSetKind,
    pub members: Vec<String>,
}

pub fn locomotor_set_kind_from_token(token: &str) -> Option<HostLocomotorSetKind> {
    [
        HostLocomotorSetKind::Normal,
        HostLocomotorSetKind::NormalUpgraded,
        HostLocomotorSetKind::Freefall,
        HostLocomotorSetKind::Wander,
        HostLocomotorSetKind::Panic,
        HostLocomotorSetKind::Taxiing,
        HostLocomotorSetKind::Supersonic,
        HostLocomotorSetKind::Sluggish,
    ]
    .into_iter()
    .find(|kind| locomotor_set_kind_token(*kind).eq_ignore_ascii_case(token))
}

/// C++ `TheLocomotorSetNames` token for `getCurLocomotorSetType`.
pub fn locomotor_set_kind_token(kind: HostLocomotorSetKind) -> &'static str {
    match kind {
        HostLocomotorSetKind::Invalid => "INVALID_LOCOMOTORSET",
        HostLocomotorSetKind::Normal => "SET_NORMAL",
        HostLocomotorSetKind::NormalUpgraded => "SET_NORMAL_UPGRADED",
        HostLocomotorSetKind::Freefall => "SET_FREEFALL",
        HostLocomotorSetKind::Panic => "SET_PANIC",
        HostLocomotorSetKind::Wander => "SET_WANDER",
        HostLocomotorSetKind::Taxiing => "SET_TAXIING",
        HostLocomotorSetKind::Supersonic => "SET_SUPERSONIC",
        HostLocomotorSetKind::Sluggish => "SET_SLUGGISH",
    }
}

/// Retail SET_NORMAL / SET_NORMAL_UPGRADED / SET_PANIC / SET_TAXIING /
/// SET_SUPERSONIC / SET_SLUGGISH names for known templates.
pub fn locomotor_name_for_set_kind(
    template_name: &str,
    kind: HostLocomotorSetKind,
) -> Option<&'static str> {
    let t = template_name.to_ascii_lowercase();
    if t.contains("combatbike") {
        return Some(match kind {
            HostLocomotorSetKind::Normal | HostLocomotorSetKind::NormalUpgraded => {
                crate::game_logic::locomotor_bootstrap::COMBAT_BIKE_GROUND_LOCOMOTOR
            }
            HostLocomotorSetKind::Sluggish => {
                crate::game_logic::locomotor_bootstrap::COMBAT_BIKE_TERRORIST_GROUND_LOCOMOTOR
            }
            _ => return None,
        });
    }
    if crate::game_logic::host_aurora_bomb::is_aurora_aircraft_template(template_name) {
        return Some(match kind {
            HostLocomotorSetKind::Normal | HostLocomotorSetKind::NormalUpgraded => {
                crate::game_logic::locomotor_bootstrap::AURORA_NORMAL_LOCOMOTOR
            }
            HostLocomotorSetKind::Taxiing => {
                crate::game_logic::locomotor_bootstrap::RAPTOR_TAXIING_LOCOMOTOR
            }
            HostLocomotorSetKind::Supersonic => {
                crate::game_logic::locomotor_bootstrap::AURORA_SUPERSONIC_LOCOMOTOR
            }
            HostLocomotorSetKind::Sluggish => {
                crate::game_logic::locomotor_bootstrap::AURORA_SLUGGISH_LOCOMOTOR
            }
            _ => return None,
        });
    }
    if t.contains("raptor") || t.contains("stealthfighter") || t.contains("stealth_fighter") {
        return Some(match kind {
            HostLocomotorSetKind::Normal | HostLocomotorSetKind::NormalUpgraded => {
                crate::game_logic::locomotor_bootstrap::RAPTOR_JET_LOCOMOTOR
            }
            HostLocomotorSetKind::Taxiing => {
                crate::game_logic::locomotor_bootstrap::RAPTOR_TAXIING_LOCOMOTOR
            }
            _ => return None,
        });
    }
    if t.contains("mig") {
        return Some(match kind {
            HostLocomotorSetKind::Normal | HostLocomotorSetKind::NormalUpgraded => {
                crate::game_logic::locomotor_bootstrap::MIG_LOCOMOTOR
            }
            HostLocomotorSetKind::Taxiing => {
                crate::game_logic::locomotor_bootstrap::AIRPLANE_TAXIING_LOCOMOTOR
            }
            _ => return None,
        });
    }
    if t.contains("chinook") || t.contains("a10") || t.contains("thunderbolt") || t.contains("b52")
    {
        return Some(match kind {
            HostLocomotorSetKind::Normal | HostLocomotorSetKind::NormalUpgraded => {
                crate::game_logic::locomotor_bootstrap::locomotor_name_for_unit(template_name)
                    .unwrap_or(crate::game_logic::locomotor_bootstrap::CHINOOK_LOCOMOTOR)
            }
            HostLocomotorSetKind::Taxiing => {
                if t.contains("chinook") {
                    crate::game_logic::locomotor_bootstrap::HELICOPTER_TAXIING_LOCOMOTOR
                } else {
                    crate::game_logic::locomotor_bootstrap::AIRPLANE_TAXIING_LOCOMOTOR
                }
            }
            _ => return None,
        });
    }
    if t.contains("jet") {
        return Some(match kind {
            HostLocomotorSetKind::Normal | HostLocomotorSetKind::NormalUpgraded => {
                crate::game_logic::locomotor_bootstrap::locomotor_name_for_unit(template_name)
                    .unwrap_or(crate::game_logic::locomotor_bootstrap::RAPTOR_JET_LOCOMOTOR)
            }
            HostLocomotorSetKind::Taxiing => {
                crate::game_logic::locomotor_bootstrap::AIRPLANE_TAXIING_LOCOMOTOR
            }
            _ => return None,
        });
    }
    if t.contains("worker") {
        return Some(match kind {
            HostLocomotorSetKind::Normal => "FastHumanLocomotor",
            HostLocomotorSetKind::NormalUpgraded => "WorkerShoesLocomotor",
            HostLocomotorSetKind::Panic => "PanicHumanLocomotor",
            HostLocomotorSetKind::Wander => "WanderHumanLocomotor",
            _ => return None,
        });
    }
    if crate::game_logic::host_nuclear_tanks::is_overlord_chassis_for_nuclear_speed(template_name) {
        return Some(match kind {
            HostLocomotorSetKind::Normal => "OverlordLocomotor",
            HostLocomotorSetKind::NormalUpgraded => "NuclearOverlordLocomotor",
            HostLocomotorSetKind::Panic | HostLocomotorSetKind::Wander => "OverlordLocomotor",
            _ => return None,
        });
    }
    if crate::game_logic::host_nuclear_tanks::is_nuclear_tanks_eligible(template_name)
        || t.contains("battlemaster")
    {
        return Some(match kind {
            HostLocomotorSetKind::Normal => "BattleMasterLocomotor",
            HostLocomotorSetKind::NormalUpgraded => "NuclearBattleMasterLocomotor",
            HostLocomotorSetKind::Panic | HostLocomotorSetKind::Wander => "BattleMasterLocomotor",
            _ => return None,
        });
    }
    // Civilian / infantry / angry-mob members share C++ PanicHuman / WanderHuman sets.
    if is_human_panic_wander_template(&t) {
        return Some(match kind {
            HostLocomotorSetKind::Normal | HostLocomotorSetKind::NormalUpgraded => {
                "FastHumanLocomotor"
            }
            HostLocomotorSetKind::Panic => "PanicHumanLocomotor",
            HostLocomotorSetKind::Wander => "WanderHumanLocomotor",
            _ => return None,
        });
    }
    None
}

fn is_human_panic_wander_template(t: &str) -> bool {
    t.contains("infantry")
        || t.contains("civilian")
        || t.contains("civ")
        || t.contains("angry")
        || t.contains("mob")
        || t.contains("human")
        || t.contains("rebel")
        || t.contains("pilot")
        || t.contains("terror")
        || t.contains("hijacker")
        || t.contains("saboteur")
        || t.contains("ranger")
        || t.contains("pathfinder")
        || t.contains("colonel")
        || t.contains("lotus")
        || t.contains("redguard")
        || t.contains("minigun")
        || t.contains("hacker")
        || t.contains("tankhunter")
        || t.contains("worker")
        || t.contains("flee")
}

fn locomotor_binding_for_set(
    template_name: &str,
    kind: HostLocomotorSetKind,
    store: Option<&game_engine::common::ini::ini_locomotor::LocomotorStore>,
) -> Option<(&'static str, crate::game_logic::locomotor_bootstrap::LocomotorDefinition)> {
    let name = locomotor_name_for_set_kind(template_name, kind)?;
    let binding =
        crate::game_logic::locomotor_bootstrap::resolve_host_locomotor_binding_in(store, name)?;
    Some((name, binding))
}

/// C++ `AIUpdateInterface::chooseLocomotorSet` residual — swap the whole template.
/// `cell_surfaces == 0` keeps the historical object-mask fallback.
pub fn apply_locomotor_set_kind(
    obj: &mut crate::game_logic::object::Object,
    kind: HostLocomotorSetKind,
) -> bool {
    apply_locomotor_set_kind_for_surfaces(obj, kind, 0)
}

pub fn apply_locomotor_set_kind_for_surfaces(
    obj: &mut crate::game_logic::object::Object,
    kind: HostLocomotorSetKind,
    cell_surfaces: u32,
) -> bool {
    apply_locomotor_set_kind_for_surfaces_in(obj, kind, cell_surfaces, None)
}

pub(crate) fn apply_locomotor_set_kind_for_surfaces_in(
    obj: &mut crate::game_logic::object::Object,
    kind: HostLocomotorSetKind,
    cell_surfaces: u32,
    store: Option<&game_engine::common::ini::ini_locomotor::LocomotorStore>,
) -> bool {
    let kind = if kind == HostLocomotorSetKind::Normal && obj.locomotor_upgrade {
        HostLocomotorSetKind::NormalUpgraded
    } else {
        kind
    };
    let token = locomotor_set_kind_token(kind);
    if obj.jet_ai.cur_locomotor_set.as_deref() == Some(token) {
        return true;
    }
    if let Some(sets) = &obj.thing().template.authored_locomotor_sets {
        let Some(row) = sets.iter().find(|row| row.kind == kind) else {
            return false;
        };
        let names = row.members.clone();
        // Resolve every member before changing live state. C++ rejects unknown
        // templates while parsing the row, before chooseLocomotorSet runs.
        if names.iter().any(|name| {
            crate::game_logic::locomotor_bootstrap::resolve_host_locomotor_binding_in(store, name)
                .is_none()
        }) {
            return false;
        }
        let selected = if cell_surfaces != 0 {
            crate::game_logic::locomotor_bootstrap::choose_best_locomotor_name_for_surfaces_in(
                &names,
                cell_surfaces,
                store,
            )
            .or_else(|| {
                crate::game_logic::locomotor_bootstrap::choose_best_locomotor_name_for_surfaces_in(
                    &names,
                    obj.locomotor_surfaces | crate::game_logic::object::LOCO_SURFACE_AIR,
                    store,
                )
            })
        } else {
            crate::game_logic::locomotor_bootstrap::choose_best_locomotor_name_for_surfaces_in(
                &names,
                obj.locomotor_surfaces | crate::game_logic::object::LOCO_SURFACE_AIR,
                store,
            )
            .or_else(|| {
                crate::game_logic::locomotor_bootstrap::choose_best_locomotor_name_for_surfaces_in(
                    &names,
                    crate::game_logic::object::LOCO_SURFACE_GROUND,
                    store,
                )
            })
        };
        let member_count = names.len();
        obj.locomotor_set_names = names;
        obj.selected_locomotor_definition = None;
        obj.cur_locomotor_name = selected.clone();
        obj.jet_ai.cur_locomotor_set = Some(token.to_string());
        // C++ chooseLocomotorSetExplicit constructs a Locomotor for every
        // member in declaration order (3 logic-stream draws each) before the
        // active pick; seed the full set, not just the active member.
        let mut active_wander = None;
        if let Some(name) = selected {
            if let Some(binding) =
                crate::game_logic::locomotor_bootstrap::resolve_host_locomotor_binding_in(
                    store, &name,
                )
            {
                crate::game_logic::locomotor_bootstrap::apply_host_locomotor_facts(obj, &binding);
                let index = obj
                    .locomotor_set_names
                    .iter()
                    .position(|member| *member == name)
                    .unwrap_or(0);
                active_wander = Some((index, binding.wander_length_factor));
            }
        }
        crate::game_logic::locomotor_bootstrap::seed_locomotor_set_wander_phase(
            obj,
            member_count,
            active_wander,
        );
        obj.precise_z_pos = false;
        obj.no_slow_down_as_approaching_dest = false;
        obj.ultra_accurate = false;
        return true;
    }
    let selection = locomotor_binding_for_set(&obj.template_name, kind, store).or_else(|| {
        if obj.is_kind_of(crate::game_logic::KindOf::Infantry)
            || obj.is_kind_of(crate::game_logic::KindOf::CanBeRepulsed)
            || obj.angry_mob_member
        {
            locomotor_binding_for_set("CivilianInfantry", kind, store)
        } else if kind == HostLocomotorSetKind::Taxiing
            && (obj.is_kind_of(crate::game_logic::KindOf::Aircraft)
                || obj.object_type == crate::game_logic::ObjectType::Aircraft)
        {
            locomotor_binding_for_set("AmericaJetRaptor", kind, store)
        } else {
            None
        }
    });
    let Some((name, binding)) = selection else {
        return false;
    };
    crate::game_logic::locomotor_bootstrap::apply_host_locomotor_binding(obj, &binding);
    obj.locomotor_set_names = vec![name.to_owned()];
    obj.cur_locomotor_name = Some(name.to_owned());
    obj.jet_ai.cur_locomotor_set = Some(token.to_string());
    true
}

/// C++ `chooseLocomotorSet` + `setModelConditionState(MODELCONDITION_PANICKING)`.
pub fn apply_choose_locomotor_set(
    obj: &mut crate::game_logic::object::Object,
    kind: HostLocomotorSetKind,
    panicking: bool,
) -> bool {
    apply_choose_locomotor_set_in(obj, kind, panicking, None)
}

pub(crate) fn apply_choose_locomotor_set_in(
    obj: &mut crate::game_logic::object::Object,
    kind: HostLocomotorSetKind,
    panicking: bool,
    store: Option<&game_engine::common::ini::ini_locomotor::LocomotorStore>,
) -> bool {
    let applied = apply_locomotor_set_kind_for_surfaces_in(obj, kind, 0, store);
    obj.is_panicking = panicking;
    let bit = crate::game_logic::host_enum_table_residual::panicking_model_bit();
    if panicking {
        obj.model_condition_bits |= 1u128 << bit;
    } else {
        obj.model_condition_bits &= !(1u128 << bit);
    }
    applied
}

/// C++ `chooseLocomotorSet` + `chooseLocomotorSetExplicit` (nulls the current
/// locomotor) + `chooseGoodLocomotorFromCurrentSet`. A cell miss is the GROUND
/// member, not the object-mask pick and not the previous locomotor. Pose flags
/// clear only when the chosen member actually changes.
pub(crate) fn apply_choose_locomotor_set_for_cell(
    obj: &mut crate::game_logic::object::Object,
    kind: HostLocomotorSetKind,
    panicking: bool,
    cell_surfaces: u32,
    store: Option<&game_engine::common::ini::ini_locomotor::LocomotorStore>,
) -> bool {
    let prev = obj.cur_locomotor_name.clone();
    let applied = apply_locomotor_set_for_cell_change(obj, kind, cell_surfaces, &prev, store);
    obj.is_panicking = panicking;
    let bit = crate::game_logic::host_enum_table_residual::panicking_model_bit();
    if panicking {
        obj.model_condition_bits |= 1u128 << bit;
    } else {
        obj.model_condition_bits &= !(1u128 << bit);
    }
    applied
}

fn apply_locomotor_set_for_cell_change(
    obj: &mut crate::game_logic::object::Object,
    kind: HostLocomotorSetKind,
    cell_surfaces: u32,
    prev: &Option<String>,
    store: Option<&game_engine::common::ini::ini_locomotor::LocomotorStore>,
) -> bool {
    let kind = if kind == HostLocomotorSetKind::Normal && obj.locomotor_upgrade {
        HostLocomotorSetKind::NormalUpgraded
    } else {
        kind
    };
    let token = locomotor_set_kind_token(kind);
    if obj.jet_ai.cur_locomotor_set.as_deref() == Some(token) {
        return true;
    }
    let Some(sets) = obj.thing().template.authored_locomotor_sets.clone() else {
        return apply_locomotor_set_kind_for_surfaces_in(obj, kind, 0, store);
    };
    let Some(row) = sets.into_iter().find(|row| row.kind == kind) else {
        return false;
    };
    let names = row.members;
    if names.iter().any(|name| {
        crate::game_logic::locomotor_bootstrap::resolve_host_locomotor_binding_in(store, name)
            .is_none()
    }) {
        return false;
    }
    let selected =
        crate::game_logic::locomotor_bootstrap::choose_best_locomotor_name_for_surfaces_in(
            &names,
            cell_surfaces,
            store,
        )
        .or_else(|| {
            crate::game_logic::locomotor_bootstrap::choose_best_locomotor_name_for_surfaces_in(
                &names,
                crate::game_logic::object::LOCO_SURFACE_GROUND,
                store,
            )
        });
    let changed = match (prev.as_deref(), selected.as_deref()) {
        (Some(prev_name), Some(next_name)) => !prev_name.eq_ignore_ascii_case(next_name),
        (None, None) => false,
        _ => true,
    };
    let member_count = names.len();
    obj.locomotor_set_names = names;
    obj.selected_locomotor_definition = None;
    obj.cur_locomotor_name = selected.clone();
    obj.jet_ai.cur_locomotor_set = Some(token.to_string());
    // C++ chooseLocomotorSetExplicit constructs a Locomotor for every member
    // in declaration order (3 logic-stream draws each) before the active
    // pick; seed the full set, not just the active member.
    let mut active_wander = None;
    if let Some(name) = selected {
        if let Some(binding) =
            crate::game_logic::locomotor_bootstrap::resolve_host_locomotor_binding_in(store, &name)
        {
            crate::game_logic::locomotor_bootstrap::apply_host_locomotor_facts(obj, &binding);
            let index = obj
                .locomotor_set_names
                .iter()
                .position(|member| *member == name)
                .unwrap_or(0);
            active_wander = Some((index, binding.wander_length_factor));
        }
    }
    crate::game_logic::locomotor_bootstrap::seed_locomotor_set_wander_phase(
        obj,
        member_count,
        active_wander,
    );
    if changed {
        obj.precise_z_pos = false;
        obj.no_slow_down_as_approaching_dest = false;
        obj.ultra_accurate = false;
    }
    true
}

/// C++ `LocomotorSetUpgrade::upgradeImplementation` live apply.
/// Sets `m_upgradedLocomotors` and installs SET_NORMAL_UPGRADED only when this
/// object authors the module (or a WorkerShoes / NuclearTanks residual peel).
pub fn apply_locomotor_set_upgrade(
    obj: &mut crate::game_logic::object::Object,
    upgrade: &str,
) -> bool {
    apply_locomotor_set_upgrade_in(obj, upgrade, None)
}

pub(crate) fn apply_locomotor_set_upgrade_in(
    obj: &mut crate::game_logic::object::Object,
    upgrade: &str,
    locomotors: Option<&game_engine::common::ini::ini_locomotor::LocomotorStore>,
) -> bool {
    let triggered = match &obj.thing().template.receiving_object_definition {
        Some(definition) => definition_locomotor_set_upgrade_triggered(definition, upgrade),
        None if locomotors.is_some() => is_residual_locomotor_set_upgrade_peel(upgrade),
        None => should_apply_locomotor_set_upgrade(&obj.template_name, upgrade),
    };
    if !triggered {
        return false;
    }
    obj.set_locomotor_upgrade_in(true, locomotors);
    true
}

/// C++ ARMORSET_PLAYER_UPGRADE residual ordinal (ArmorSetType.h).
pub const ARMORSET_PLAYER_UPGRADE: u8 = 1; // after ARMORSET_VETERAN=0 in residual peel; host uses bool

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::locomotor_bootstrap::LocomotorDefinition;

    const DEG_TO_RAD: f32 = std::f32::consts::PI / 180.0;

    fn fixture_locomotor_set(
        template: &str,
        kind: HostLocomotorSetKind,
    ) -> Option<(&'static str, LocomotorDefinition)> {
        locomotor_binding_for_set(template, kind, None)
    }

    fn fixture_upgraded_locomotor(
        upgrade: &str,
        template: &str,
    ) -> Option<(&'static str, LocomotorDefinition)> {
        is_residual_locomotor_set_upgrade_peel(upgrade)
            .then(|| fixture_locomotor_set(template, HostLocomotorSetKind::NormalUpgraded))
            .flatten()
    }

    #[test]
    fn authored_locomotor_taxi_values_match_retail_jets_and_helicopters() {
        for (name, locomotor, speed, acceleration, turn_degrees, braking) in [
            (
                "AmericaJetRaptor",
                "BasicJetTaxiLocomotor",
                50.0,
                100.0,
                180.0,
                999999.0,
            ),
            (
                "ChinaJetMIG",
                "BasicJetTaxiLocomotor",
                50.0,
                100.0,
                180.0,
                999999.0,
            ),
            (
                "AmericaVehicleChinook",
                "BasicHelicopterTaxiLocomotor",
                30.0,
                30.0,
                90.0,
                50.0,
            ),
        ] {
            let (taxi_name, taxi) = fixture_locomotor_set(name, HostLocomotorSetKind::Taxiing).unwrap();
            assert_eq!(taxi_name, locomotor);
            assert!((taxi.movement.max_speed - speed).abs() < 0.01);
            assert!((taxi.movement.acceleration - acceleration).abs() < 0.01);
            assert!((taxi.movement.turn_rate - turn_degrees * DEG_TO_RAD).abs() < 0.001);
            // sec²→frame²→sec² round-trip through the C++ per-frame store
            // introduces sub-unit f32 error at BIGNUM braking magnitudes.
            assert!((taxi.braking - braking).abs() < 0.5);
        }
    }

    #[test]
    fn authored_locomotor_runtime_template_starts_with_normal_not_last_row() {
        let mut parser = crate::assets::IniParser::new();
        parser
            .parse_ini_content(
                r#"
    Object AuthoredAircraft
      KindOf = AIRCRAFT SELECTABLE
      Behavior = JetAIUpdate ModuleTag_AI
      End
      Locomotor = SET_NORMAL RaptorJetLocomotor
      Locomotor = SET_TAXIING BasicJetTaxiLocomotor
    End
    "#,
                "authored_locomotor.ini",
            )
            .unwrap();
        let template = crate::game_logic::GameLogic::build_template_from_object_definition(
            "AuthoredAircraft",
            parser.get_definition("AuthoredAircraft").unwrap(),
            None,
        );
        assert_eq!(
            template.locomotor_name.as_deref(),
            Some("RaptorJetLocomotor")
        );
        assert_eq!(template.locomotor_set_names, vec!["RaptorJetLocomotor"]);
    }

    #[test]
    fn authored_locomotor_sets_are_instance_owned_and_missing_switch_is_inert() {
        use crate::game_logic::{Object, ObjectId, Team, ThingTemplate};
        let mut template = ThingTemplate::new("AmericaJetRaptor");
        template.authored_locomotor_sets = Some(vec![
            AuthoredLocomotorSet {
                kind: HostLocomotorSetKind::Normal,
                members: vec!["RaptorJetLocomotor".into()],
            },
            AuthoredLocomotorSet {
                kind: HostLocomotorSetKind::Taxiing,
                members: vec!["BasicJetTaxiLocomotor".into()],
            },
        ]);
        let mut first = Object::new(template.clone(), ObjectId(101), Team::USA);
        let mut second = Object::new(template, ObjectId(102), Team::USA);
        second
            .template_mut()
            .authored_locomotor_sets
            .as_mut()
            .unwrap()[1]
            .members = vec!["BasicHelicopterTaxiLocomotor".into()];
        assert!(apply_locomotor_set_kind(
            &mut first,
            HostLocomotorSetKind::Taxiing
        ));
        assert!(apply_locomotor_set_kind(
            &mut second,
            HostLocomotorSetKind::Taxiing
        ));
        assert_eq!(
            first.cur_locomotor_name.as_deref(),
            Some("BasicJetTaxiLocomotor")
        );
        assert_eq!(
            second.cur_locomotor_name.as_deref(),
            Some("BasicHelicopterTaxiLocomotor")
        );
        assert!((first.movement.max_speed - 50.0).abs() < 0.01);
        assert!((second.movement.max_speed - 30.0).abs() < 0.01);
        assert!(!apply_locomotor_set_kind(
            &mut first,
            HostLocomotorSetKind::Supersonic
        ));
        assert_eq!(
            first.jet_ai.cur_locomotor_set.as_deref(),
            Some("SET_TAXIING")
        );
        assert_eq!(
            first.cur_locomotor_name.as_deref(),
            Some("BasicJetTaxiLocomotor")
        );
        first.precise_z_pos = true;
        assert!(apply_locomotor_set_kind(
            &mut first,
            HostLocomotorSetKind::Taxiing
        ));
        assert!(
            first.precise_z_pos,
            "same-set selection must not reinitialize the locomotor"
        );
        assert!(apply_locomotor_set_kind(
            &mut first,
            HostLocomotorSetKind::Normal
        ));
        assert_eq!(
            first.cur_locomotor_name.as_deref(),
            Some("RaptorJetLocomotor")
        );
    }

    #[test]
    fn ground_cell_picks_the_ground_member_not_the_air_member() {
        use crate::game_logic::{LOCO_SURFACE_GROUND, Object, ObjectId, Team, ThingTemplate};
        let mut template = ThingTemplate::new("MixedLoco");
        template.authored_locomotor_sets = Some(vec![AuthoredLocomotorSet {
            kind: HostLocomotorSetKind::Normal,
            members: vec![
                "RaptorJetLocomotor".into(),
                "CombatBikeGroundLocomotor".into(),
            ],
        }]);
        let mut obj = Object::new(template, ObjectId(201), Team::USA);
        assert!(apply_locomotor_set_kind_for_surfaces(
            &mut obj,
            HostLocomotorSetKind::Normal,
            LOCO_SURFACE_GROUND,
        ));
        assert_eq!(
            obj.cur_locomotor_name.as_deref(),
            Some("CombatBikeGroundLocomotor")
        );
    }

    #[test]
    fn authored_locomotor_upgrade_waits_until_normal_is_selected() {
        use crate::game_logic::{Object, ObjectId, Team, ThingTemplate};
        let mut template = ThingTemplate::new("AuthoredWorker");
        template.authored_locomotor_sets = Some(vec![
            AuthoredLocomotorSet {
                kind: HostLocomotorSetKind::Normal,
                members: vec!["FastHumanLocomotor".into()],
            },
            AuthoredLocomotorSet {
                kind: HostLocomotorSetKind::NormalUpgraded,
                members: vec!["WorkerShoesLocomotor".into()],
            },
            AuthoredLocomotorSet {
                kind: HostLocomotorSetKind::Panic,
                members: vec!["PanicHumanLocomotor".into()],
            },
        ]);
        let mut worker = Object::new(template, ObjectId(103), Team::GLA);
        assert!(apply_locomotor_set_kind(
            &mut worker,
            HostLocomotorSetKind::Panic
        ));
        worker.set_locomotor_upgrade(true);
        assert_eq!(
            worker.jet_ai.cur_locomotor_set.as_deref(),
            Some("SET_PANIC")
        );
        assert!(apply_locomotor_set_kind(
            &mut worker,
            HostLocomotorSetKind::Normal
        ));
        assert_eq!(
            worker.jet_ai.cur_locomotor_set.as_deref(),
            Some("SET_NORMAL_UPGRADED")
        );
        assert_eq!(
            worker.cur_locomotor_name.as_deref(),
            Some("WorkerShoesLocomotor")
        );
        worker.set_locomotor_upgrade(false);
        assert_eq!(
            worker.jet_ai.cur_locomotor_set.as_deref(),
            Some("SET_NORMAL")
        );
        assert_eq!(
            worker.cur_locomotor_name.as_deref(),
            Some("FastHumanLocomotor")
        );
    }

    #[test]
    fn authored_locomotor_set_tokens_preserve_all_original_ordinals() {
        for (ordinal, token) in [
            "SET_NORMAL",
            "SET_NORMAL_UPGRADED",
            "SET_FREEFALL",
            "SET_WANDER",
            "SET_PANIC",
            "SET_TAXIING",
            "SET_SUPERSONIC",
            "SET_SLUGGISH",
        ]
        .into_iter()
        .enumerate()
        {
            let kind = locomotor_set_kind_from_token(token).unwrap();
            assert_eq!(kind as i32, ordinal as i32);
            assert_eq!(locomotor_set_kind_token(kind), token);
        }
        assert_eq!(HostLocomotorSetKind::Invalid as i32, -1);
        assert!(locomotor_set_kind_from_token("SET_UNKNOWN").is_none());
    }

    #[test]
    fn cost_reduction_multiplies_0_9() {
        let mut list = Vec::new();
        add_kind_of_production_cost_change(&mut list, "VEHICLE", -0.10);
        let f = production_cost_factor_for_kindof(&list, &["VEHICLE"]);
        assert!((f - 0.9).abs() < 1e-5);
        assert_eq!(apply_production_cost_factor(1000, f), 900);
    }

    #[test]
    fn fallback_quote_matches_all_restored_bits_and_new_symbolic_changes_once() {
        use game_engine::common::system::kind_of::KindOfMask;
        let mut list = Vec::new();
        let mask = (KindOfMask::VEHICLE | KindOfMask::AIRCRAFT).bits();
        add_authored_kind_of_production_cost_change(&mut list, mask, -0.25);
        add_authored_kind_of_production_cost_change(&mut list, mask, -0.25);
        list.push(KindOfProductionCostChange::new("VEHICLE", -0.5));
        assert_eq!(production_cost_factor_for_kindof(&list, &["VEHICLE"]), 0.5);
        assert_eq!(production_cost_factor_for_kindof(&list, &["VEHICLE", "AIRCRAFT"]), 0.375);
        assert_eq!(production_cost_factor_for_kindof(&list, &["INFANTRY"]), 1.0);
    }

    #[test]
    fn symbolic_change_reuses_and_removes_restored_mask() {
        use game_engine::common::system::kind_of::KindOfMask;
        let mask = (KindOfMask::VEHICLE | KindOfMask::AIRCRAFT).bits();
        let mut list = Vec::new();
        add_authored_kind_of_production_cost_change(&mut list, mask, -0.25);
        add_kind_of_production_cost_change(&mut list, "aircraft VEHICLE", -0.25);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].ref_count, 2);
        assert_eq!(production_cost_factor_for_mask(&list, mask), 0.75);
        remove_kind_of_production_cost_change(&mut list, "VEHICLE AIRCRAFT", -0.2500001);
        assert_eq!(list[0].ref_count, 2);
        remove_kind_of_production_cost_change(&mut list, "VEHICLE AIRCRAFT", -0.25);
        remove_authored_kind_of_production_cost_change(&mut list, mask, -0.25);
        assert!(list.is_empty());
    }

    #[test]
    fn legacy_names_are_distinct_from_universal_discount() {
        use game_engine::common::system::kind_of::KindOfMask;
        let mixed = KindOfProductionCostChange::new("VEHICLE MOD_CUSTOM", -0.5);
        assert_eq!(production_cost_factor_for_mask(&[mixed], KindOfMask::VEHICLE.bits()), 1.0);
        let mut list = vec![
            KindOfProductionCostChange::new("MOD_CUSTOM", -0.5),
            KindOfProductionCostChange::new("VEHICLE", -0.5),
        ];
        add_authored_kind_of_production_cost_change(&mut list, 0, -0.5);
        assert_eq!(
            production_cost_factor_for_mask(&list, KindOfMask::VEHICLE.bits()),
            0.25
        );
        remove_authored_kind_of_production_cost_change(&mut list, 0, -0.5);
        remove_authored_kind_of_production_cost_change(&mut list, KindOfMask::VEHICLE.bits(), -0.5);
        assert_eq!(list.len(), 1);
        assert_eq!(
            production_cost_factor_for_kindof(&list, &["MOD_CUSTOM"]),
            0.5
        );
        assert_eq!(production_cost_factor_for_mask(&list, 0), 1.0);
    }

    #[test]
    fn cost_change_refcounts() {
        let mut list = Vec::new();
        add_kind_of_production_cost_change(&mut list, "VEHICLE", -0.10);
        add_kind_of_production_cost_change(&mut list, "VEHICLE", -0.10);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].ref_count, 2);
        remove_kind_of_production_cost_change(&mut list, "VEHICLE", -0.10);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].ref_count, 1);
        remove_kind_of_production_cost_change(&mut list, "VEHICLE", -0.10);
        assert!(list.is_empty());
    }

    #[test]
    fn unpause_capture_upgrade() {
        assert_eq!(
            unpause_power_for_upgrade("Upgrade_InfantryCaptureBuilding"),
            Some(SpecialPowerType::RangerCaptureBuilding)
        );
        assert_eq!(
            unpause_power_for_upgrade("Upgrade_GLARadarVanScan"),
            Some(SpecialPowerType::RadarScan)
        );
        assert_eq!(
            unpause_power_for_upgrade("Upgrade_HelixNapalmBomb"),
            Some(SpecialPowerType::HelixNapalmBomb)
        );
        assert_eq!(
            unpause_power_for_upgrade("Nuke_Upgrade_HelixNukeBomb"),
            Some(SpecialPowerType::HelixNukeBomb)
        );
        assert!(power_starts_paused(&SpecialPowerType::HelixNukeBomb));
        assert_ne!(
            unpause_power_for_upgrade("Nuke_Upgrade_HelixNukeBomb"),
            Some(SpecialPowerType::NuclearMissile)
        );
    }

    #[test]
    fn player_upgrade_bit_is_stable() {
        assert_eq!(player_upgrade_weapon_bonus_bit(), 5);
    }

    /// C++ `LocomotorSetUpgrade.cpp:30` + `AIUpdate.cpp:784-803` swaps the
    /// whole SET_NORMAL_UPGRADED template, not a max_speed peel.
    #[test]
    fn locomotor_set_upgrade_swaps_turn_accel_brake_surfaces() {
        let (shoes_name, shoes) = fixture_upgraded_locomotor("Upgrade_GLAWorkerShoes", "GLAInfantryWorker")
            .expect("WorkerShoes SET_NORMAL_UPGRADED");
        assert_eq!(shoes_name, "WorkerShoesLocomotor");
        assert!((shoes.movement.max_speed - 30.0).abs() < 0.05);
        assert!((shoes.max_speed_damaged - 20.0).abs() < 0.01);
        assert!((shoes.movement.acceleration - 150.0).abs() < 0.01);
        assert!((shoes.acceleration_damaged - 75.0).abs() < 0.01);
        assert!((shoes.movement.turn_rate - 500.0 * DEG_TO_RAD).abs() < 0.001);
        assert!((shoes.braking - 150.0).abs() < 0.01);
        assert!(shoes.stick_to_ground);
        assert_eq!(
            shoes.locomotor_surfaces,
            crate::game_logic::object::LOCO_SURFACE_GROUND
                | crate::game_logic::object::LOCO_SURFACE_RUBBLE
        );

        let (nuclear_name, nuclear) = fixture_upgraded_locomotor("Upgrade_ChinaNuclearTanks", "ChinaTankBattleMaster")
            .expect("Nuclear Battlemaster SET_NORMAL_UPGRADED");
        assert_eq!(nuclear_name, "NuclearBattleMasterLocomotor");
        assert!((nuclear.movement.max_speed - 35.0).abs() < 0.05);
        assert!(
            (nuclear.movement.acceleration - shoes.movement.acceleration).abs() > 1.0
                || (nuclear.movement.turn_rate - shoes.movement.turn_rate).abs() > 0.1,
            "upgraded tank template must differ in accel/turn from worker shoes"
        );
    }

    /// C++ `chooseLocomotorSet(LOCOMOTORSET_PANIC)` (AIStates.cpp:2272) installs
    /// the panic template's turn/accel/brake, not a speed scalar.
    #[test]
    fn panic_and_veteran_set_switch_is_whole_template() {
        let (_, normal) = fixture_locomotor_set("GLAInfantryWorker", HostLocomotorSetKind::Normal)
            .expect("SET_NORMAL");
        let (panic_name, panic) = fixture_locomotor_set("GLAInfantryWorker", HostLocomotorSetKind::Panic)
            .expect("SET_PANIC");
        assert!(
            fixture_upgraded_locomotor("Upgrade_Veterancy_HEROIC", "GLAInfantryWorker").is_none(),
            "Heroic rank is giveUpgrade, not LocomotorSetUpgrade"
        );
        assert!(
            fixture_upgraded_locomotor("Tank_Upgrade_ChinaTankAutoLoader", "ChinaTankBattleMaster")
                .is_none(),
            "AutoLoader is WeaponSetUpgrade, not LocomotorSetUpgrade"
        );
        assert_eq!(panic_name, "PanicHumanLocomotor");
        // Retail FastHuman and PanicHuman both have Speed=25; turning,
        // damaged speed and wander behavior distinguish the sets.
        assert!((normal.movement.max_speed - 25.0).abs() < 0.01);
        assert!((panic.movement.max_speed - 25.0).abs() < 0.01);
        assert!((panic.movement.turn_rate - 350.0 * DEG_TO_RAD).abs() < 0.001);
        assert!((panic.max_speed_damaged - 10.0).abs() < 0.01);
        assert!(
            (panic.movement.acceleration - normal.movement.acceleration).abs() > 1.0
                || (panic.movement.turn_rate - normal.movement.turn_rate).abs() > 0.1
                || (panic.braking - normal.braking).abs() > 1.0,
            "panic must swap accel/turn/brake, not speed only"
        );
    }

    /// Live apply must write turn/accel/brake/surfaces, not max_speed only.
    #[test]
    fn apply_locomotor_set_upgrade_writes_whole_template() {
        use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
        let mut t = ThingTemplate::new("GLAInfantryWorker");
        t.add_kind_of(KindOf::Infantry);
        let mut obj = Object::new(t, ObjectId(1), Team::GLA);
        obj.movement.max_speed = 10.0;
        obj.movement.acceleration = 5.0;
        obj.movement.turn_rate = 1.0;
        obj.braking = 50.0;
        obj.locomotor_surfaces = 0;
        assert!(apply_locomotor_set_upgrade(
            &mut obj,
            "Upgrade_GLAWorkerShoes"
        ));
        assert!(obj.locomotor_upgrade);
        assert!(
            (obj.movement.max_speed - 30.0).abs() < 0.05,
            "WorkerShoes speed, got {}",
            obj.movement.max_speed
        );
        assert!(
            obj.movement.acceleration > 5.0,
            "must swap accel, got {}",
            obj.movement.acceleration
        );
        assert!(
            obj.movement.turn_rate > 1.0,
            "must swap turn, got {}",
            obj.movement.turn_rate
        );
        assert_ne!(obj.locomotor_surfaces, 0, "must swap surfaces");
    }

    /// C++ giveUpgrade(HEROIC) / AutoLoader WeaponSetUpgrade must not install
    /// SET_NORMAL_UPGRADED (Nuclear* 25→35 / 20→30) on China tanks.
    #[test]
    fn heroic_and_autoloader_do_not_swap_china_tank_loco() {
        use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
        let mut t = ThingTemplate::new("ChinaTankBattleMaster");
        t.add_kind_of(KindOf::Vehicle);
        let mut obj = Object::new(t, ObjectId(2), Team::China);
        obj.movement.max_speed = 25.0;
        obj.movement.acceleration = 10.0;
        obj.locomotor_upgrade = false;
        assert!(!apply_locomotor_set_upgrade(
            &mut obj,
            "Upgrade_Veterancy_HEROIC"
        ));
        assert!(!obj.locomotor_upgrade);
        assert!((obj.movement.max_speed - 25.0).abs() < 0.05);
        assert!(!apply_locomotor_set_upgrade(
            &mut obj,
            "Tank_Upgrade_ChinaTankAutoLoader"
        ));
        assert!(!obj.locomotor_upgrade);
        assert!((obj.movement.max_speed - 25.0).abs() < 0.05);
    }

    #[test]
    fn apply_panic_set_swaps_more_than_speed() {
        use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
        let mut t = ThingTemplate::new("GLAInfantryWorker");
        t.add_kind_of(KindOf::Infantry);
        let mut obj = Object::new(t, ObjectId(2), Team::GLA);
        obj.movement.max_speed = 25.0;
        obj.movement.acceleration = 100.0;
        obj.movement.turn_rate = 500.0 * std::f32::consts::PI / 180.0;
        obj.braking = 99999.0;
        assert!(apply_locomotor_set_kind(
            &mut obj,
            HostLocomotorSetKind::Panic
        ));
        assert!((obj.movement.max_speed - 25.0).abs() < 0.01);
        assert!((obj.movement.turn_rate - 350.0 * DEG_TO_RAD).abs() < 0.001);
        assert!((obj.movement.max_speed_damaged - 10.0).abs() < 0.01);
        assert!(
            (obj.movement.acceleration - 100.0).abs() > 1.0 || (obj.braking - 99999.0).abs() > 1.0,
            "panic must swap accel or brake, not speed only"
        );
    }

    #[test]
    fn taxiing_supersonic_sluggish_sets_swap_whole_template() {
        use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
        let (taxi_name, taxi) = fixture_locomotor_set("AmericaJetRaptor", HostLocomotorSetKind::Taxiing)
            .expect("SET_TAXIING");
        let (_, cruise) = fixture_locomotor_set("AmericaJetRaptor", HostLocomotorSetKind::Normal)
            .expect("SET_NORMAL");
        let (dash_name, dash) =
            fixture_locomotor_set("AmericaJetAurora", HostLocomotorSetKind::Supersonic)
                .expect("Aurora SET_SUPERSONIC");
        assert_eq!(taxi_name, "BasicJetTaxiLocomotor");
        assert!((taxi.movement.max_speed - 50.0).abs() < 0.05);
        assert!(
            (taxi.movement.max_speed - cruise.movement.max_speed).abs() > 1.0,
            "taxi must be slower than cruise"
        );
        assert!(
            (dash.movement.max_speed - cruise.movement.max_speed).abs() > 1.0,
            "supersonic must be faster than cruise"
        );
        assert_eq!(
            locomotor_set_kind_token(HostLocomotorSetKind::Taxiing),
            "SET_TAXIING"
        );
        assert_eq!(
            locomotor_set_kind_token(HostLocomotorSetKind::Supersonic),
            "SET_SUPERSONIC"
        );
        assert_eq!(
            locomotor_set_kind_token(HostLocomotorSetKind::Sluggish),
            "SET_SLUGGISH"
        );

        let mut t = ThingTemplate::new("AmericaJetRaptor");
        t.add_kind_of(KindOf::Aircraft);
        let mut jet = Object::new(t, ObjectId(3), Team::USA);
        jet.movement.max_speed = 175.0;
        assert!(apply_locomotor_set_kind(
            &mut jet,
            HostLocomotorSetKind::Taxiing
        ));
        assert_eq!(jet.jet_ai.cur_locomotor_set.as_deref(), Some("SET_TAXIING"));
        assert!((jet.movement.max_speed - 50.0).abs() < 0.05);
        assert!(!apply_locomotor_set_kind(
            &mut jet,
            HostLocomotorSetKind::Supersonic
        ));
        assert_eq!(jet.jet_ai.cur_locomotor_set.as_deref(), Some("SET_TAXIING"));
        assert!((jet.movement.max_speed - 50.0).abs() < 0.01);
        assert!(
            fixture_locomotor_set("ChinaJetMIG", HostLocomotorSetKind::Supersonic).is_none()
        );
        assert_eq!(dash_name, "AuroraJetSupersonicLocomotor");
        assert!((dash.movement.max_speed - 480.0).abs() < 0.01);
        assert!((dash.max_speed_damaged - 240.0).abs() < 0.01);
        assert!((dash.movement.acceleration - 480.0).abs() < 0.01);
        assert!((dash.braking - 10.0).abs() < 0.01);

        let (sluggish_name, sluggish) =
            fixture_locomotor_set("GLAVehicleCombatBike", HostLocomotorSetKind::Sluggish)
                .expect("SET_SLUGGISH");
        assert_eq!(
            sluggish_name,
            "CombatBikeTerroristGroundLocomotor"
        );
        // INIZH Locomotor.ini CombatBikeTerroristGroundLocomotor Speed=90
        // (";25% slower" than the SET_NORMAL 120 ground member).
        assert!((sluggish.movement.max_speed - 90.0).abs() < 0.05);
    }

    #[test]
    fn worker_shoes_use_each_receiving_worlds_locomotor() {
        use crate::game_logic::object::{LOCO_SURFACE_GROUND, LOCO_SURFACE_RUBBLE};
        use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate};
        use game_engine::common::ini::ini_locomotor::LocomotorStore;

        fn world(speed: f32, surfaces: &str) -> (GameLogic, crate::game_logic::ObjectId) {
            let mut world = GameLogic::new();
            let mut store = LocomotorStore::new_owned();
            store
                .apply_source(&format!(
                    "Locomotor WorkerShoesLocomotor\nSpeed = {speed}\nSurfaces = {surfaces}\nEnd\n"
                ))
                .unwrap();
            world.admit_locomotor_definitions(store).unwrap();
            world.add_player(Player::new(0, Team::GLA, "worker owner", true));
            crate::game_logic::host_upgrade_rules::register_test_upgrade(
                &mut world,
                "Upgrade_GLAWorkerShoes",
                "PLAYER",
                0,
                1,
            );
            let mut template = ThingTemplate::new("GLAInfantryWorker");
            template.add_kind_of(KindOf::Infantry).set_health(100.0);
            world.templates.insert(template.name.clone(), template);
            let id = world
                .create_object_for_player("GLAInfantryWorker", 0, glam::Vec3::ZERO)
                .unwrap();
            (world, id)
        }

        let (mut owner, owner_id) = world(30.0, "GROUND RUBBLE");
        let (mut peer, peer_id) = world(41.0, "GROUND");
        assert_eq!(owner_id, peer_id);
        owner.apply_upgrade_to_object(owner_id, "Upgrade_GLAWorkerShoes");
        assert!(!peer.host_object(peer_id).unwrap().locomotor_upgrade);
        peer.apply_upgrade_to_object(peer_id, "Upgrade_GLAWorkerShoes");

        for (world, id, speed, surfaces) in [
            (&owner, owner_id, 30.0, LOCO_SURFACE_GROUND | LOCO_SURFACE_RUBBLE),
            (&peer, peer_id, 41.0, LOCO_SURFACE_GROUND),
        ] {
            let worker = world.host_object(id).unwrap();
            assert_eq!(worker.cur_locomotor_name.as_deref(), Some("WorkerShoesLocomotor"));
            assert!((worker.movement.max_speed - speed).abs() < 0.01);
            assert_eq!(worker.locomotor_surfaces, surfaces);
            assert_eq!(worker.selected_locomotor_definition.unwrap().locomotor_surfaces, surfaces);
        }
    }

    #[test]
    fn authored_cost_modifier_uses_exact_mask_percent_and_refcount() {
        let mut list = Vec::new();
        let vehicle_aircraft = (1u128 << 4) | (1u128 << 5);
        add_authored_kind_of_production_cost_change(&mut list, vehicle_aircraft, -0.10);
        add_authored_kind_of_production_cost_change(&mut list, vehicle_aircraft, -0.10);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].ref_count, 2);
        assert_eq!(production_cost_factor_for_mask(&list, vehicle_aircraft), 0.9);
        assert_eq!(production_cost_factor_for_mask(&list, 1u128 << 4), 1.0);

        add_authored_kind_of_production_cost_change(&mut list, vehicle_aircraft, -0.20);
        assert_eq!(list.len(), 2, "exact float inequality creates a separate row");
        assert!((production_cost_factor_for_mask(&list, vehicle_aircraft) - 0.72).abs() < 1e-6);
        remove_authored_kind_of_production_cost_change(&mut list, vehicle_aircraft, -0.10);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].ref_count, 1);
        remove_authored_kind_of_production_cost_change(&mut list, vehicle_aircraft, -0.10);
        assert_eq!(list.len(), 1);
    }
}
