//! Host GLA Saboteur residual (structure sabotage crate-collide path).
//!
//! Residual slice (playability):
//! - `GLAInfantrySaboteur` / Chem_/Demo_/Slth_ / TestSaboteur walks to enemy
//!   structure and applies type-specific residual (C++ Sabotage*CrateCollide):
//!   - **Power plant** (`FS_POWER` / powerplant name): player power brownout for
//!     `SabotagePowerDuration = 30000` ms → **900** frames
//!   - **Supply center** (`FS_SUPPLY_CENTER` / supply name): steal **1000** cash
//!   - **Military factory** (barracks / warfactory / airfield): `DISABLED_HACKED`
//!     for **30000** ms → **900** frames
//!   - **Superweapon / Strategy Center / Command Center**: reset special-power
//!     recharge residual (`startPowerRecharge` honesty)
//!   - **Internet Center**: `DISABLED_HACKED` for **15000** ms → **450** frames
//!   - **Fake building** (`FS_FAKE`): kill structure (unresistable residual)
//! - On success saboteur is consumed (C++ CrateCollide destroyObject).
//!
//! Wave 70 residual pack (retail GLAInfantry.ini sabotage crate modules):
//! - Effect residual: Power/Military SabotageDuration **30000**ms → **900**f,
//!   Internet **15000**ms → **450**f, StealCashAmount **1000**.
//! - Body residual: MaxHealth **120**, Vision **150**/Shroud **300**, BuildCost **800**,
//!   BuildTime **15**s → **450**f, slots **1**, Geometry CYLINDER **10**/**12**,
//!   Speed **30**/Damaged **20**, IsTrainable **No**, StealthDelay **2500**ms → **75**f.
//! - Focused tests assert the effect/body constants and registry counters directly.
//!
//! Fail-closed honesty:
//! - Not full BuildingPickup CrateCollide goal-object gate edge matrix
//! - Not full EVA / floating-text / radar infiltration FX matrix
//! - Not full internet-center spy-vision / contained-hacker disable iterate
//! - Not network saboteur replication (network deferred)

use crate::game_logic::{GameLogic, KindOf, Object, ObjectId};
use game_engine::common::system::kind_of::KindOfMask;
use generals_sim::crate_pickup::power_plant_sabotage::PowerPlantSabotagePickup;
use serde::{Deserialize, Serialize};

/// Logic frames per second (host fixed step).
pub const SABOTEUR_LOGIC_FPS: f32 = 30.0;

/// Retail SabotagePowerDuration 30000 ms → 900 frames @ 30 FPS.
pub const SABOTEUR_POWER_DURATION_FRAMES: u32 = 900;
/// Retail military factory SabotageDuration 30000 ms → 900 frames.
pub const SABOTEUR_MILITARY_DURATION_FRAMES: u32 = 900;
/// Retail Internet Center SabotageDuration 15000 ms → 450 frames.
pub const SABOTEUR_INTERNET_DURATION_FRAMES: u32 = 450;
/// Retail Supply Center StealCashAmount.
pub const SABOTEUR_STEAL_CASH_AMOUNT: u32 = 1000;
/// Retail SabotagePowerDuration residual (msec).
pub const SABOTEUR_POWER_DURATION_MS: u32 = 30_000;
/// Retail military factory SabotageDuration residual (msec).
pub const SABOTEUR_MILITARY_DURATION_MS: u32 = 30_000;
/// Retail Internet Center SabotageDuration residual (msec).
pub const SABOTEUR_INTERNET_DURATION_MS: u32 = 15_000;
/// Retail MaxHealth residual.
pub const SABOTEUR_MAX_HEALTH: f32 = 120.0;
/// Retail VisionRange residual.
pub const SABOTEUR_VISION_RANGE: f32 = 150.0;
/// Retail ShroudClearingRange residual.
pub const SABOTEUR_SHROUD_CLEARING_RANGE: f32 = 300.0;
/// Retail BuildCost residual.
pub const SABOTEUR_BUILD_COST: u32 = 800;
/// Retail BuildTime residual (seconds).
pub const SABOTEUR_BUILD_TIME_SEC: f32 = 15.0;
/// BuildTime 15s → 450 frames @ 30 FPS.
pub const SABOTEUR_BUILD_TIME_FRAMES: u32 = 450;
/// Retail TransportSlotCount residual.
pub const SABOTEUR_TRANSPORT_SLOT_COUNT: u32 = 1;
/// Retail Geometry CYLINDER MajorRadius residual.
pub const SABOTEUR_GEOMETRY_RADIUS: f32 = 10.0;
/// Retail GeometryHeight residual.
pub const SABOTEUR_GEOMETRY_HEIGHT: f32 = 12.0;
/// Retail SaboteurGroundLocomotor Speed residual.
pub const SABOTEUR_LOCOMOTOR_SPEED: f32 = 30.0;
/// Retail SaboteurGroundLocomotor SpeedDamaged residual.
pub const SABOTEUR_LOCOMOTOR_SPEED_DAMAGED: f32 = 20.0;
/// Retail ExperienceValue residual.
pub const SABOTEUR_EXPERIENCE_VALUE: [u32; 4] = [15, 15, 30, 40];
/// Retail IsTrainable residual (Saboteur cannot gain XP).
pub const SABOTEUR_IS_TRAINABLE: bool = false;
/// Retail StealthUpdate StealthDelay residual (msec) — innate stealth residual.
pub const SABOTEUR_STEALTH_DELAY_MS: u32 = 2_500;
/// StealthDelay 2500ms → 75 frames @ 30 FPS.
pub const SABOTEUR_STEALTH_DELAY_FRAMES: u32 = 75;

/// Residual audio when sabotage succeeds (building sabotaged cue).
pub const SABOTEUR_SUCCESS_AUDIO: &str = "BuildingSabotaged";
/// Residual cash-steal audio honesty.
pub const SABOTEUR_CASH_STEAL_AUDIO: &str = "MoneyWithdrawSound";
/// Residual superweapon timer-reset audio honesty.
pub const SABOTEUR_RESET_TIMER_AUDIO: &str = "SabotageResetTimerBuilding";
/// C++ MiscAudio m_sabotageShutDownBuilding residual.
pub const SABOTEUR_SHUTDOWN_AUDIO: &str = "SabotageShutDownBuilding";
/// C++ Drawable::flashAsSelected envelope decay residual (play color,0,4).
pub const SABOTEUR_FLASH_DECAY_FRAMES: u32 = 4;

/// Linear residual intensity for selection flash envelope (1.0 → 0.0).
#[inline]
pub fn selection_flash_intensity(remaining: u32) -> f32 {
    if remaining == 0 || SABOTEUR_FLASH_DECAY_FRAMES == 0 {
        return 0.0;
    }
    (remaining as f32 / SABOTEUR_FLASH_DECAY_FRAMES as f32).clamp(0.0, 1.0)
}

/// C++ GUI:AddCash floating text over saboteur (pos.z + 20).
pub const SABOTEUR_ADD_CASH_Z_OFFSET: f32 = 20.0;
/// C++ GUI:LoseCash floating text over victim (pos.z + 30).
pub const SABOTEUR_LOSE_CASH_Z_OFFSET: f32 = 30.0;
/// C++ GameMakeColor(0,255,0,255) residual for AddCash.
pub const SABOTEUR_ADD_CASH_COLOR_RGBA: (u8, u8, u8, u8) = (0, 255, 0, 255);
/// C++ GameMakeColor(255,0,0,255) residual for LoseCash.
pub const SABOTEUR_LOSE_CASH_COLOR_RGBA: (u8, u8, u8, u8) = (255, 0, 0, 255);
pub const SABOTEUR_ADD_CASH_TEXT_KEY: &str = "GUI:AddCash";
pub const SABOTEUR_LOSE_CASH_TEXT_KEY: &str = "GUI:LoseCash";

/// Kind of sabotage residual applied to a structure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SaboteurEffectKind {
    /// Player power brownout residual.
    PowerPlant,
    /// Steal cash residual.
    SupplyCenter,
    /// C++ SabotageSupplyDropzoneCrateCollide — OCL reset + cash steal.
    SupplyDropzone,
    /// Structure DISABLED_HACKED residual (production pause).
    MilitaryFactory,
    /// Superweapon / strategy / command special-power recharge reset.
    SuperweaponOrCommand,
    /// Internet Center DISABLED_HACKED residual (shorter).
    InternetCenter,
    /// Fake building destroy residual.
    FakeBuilding,
}

impl SaboteurEffectKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::PowerPlant => "PowerPlant",
            Self::SupplyCenter => "SupplyCenter",
            Self::SupplyDropzone => "SupplyDropzone",
            Self::MilitaryFactory => "MilitaryFactory",
            Self::SuperweaponOrCommand => "SuperweaponOrCommand",
            Self::InternetCenter => "InternetCenter",
            Self::FakeBuilding => "FakeBuilding",
        }
    }

    /// Absolute until-frame for DISABLED_HACKED residual kinds (None otherwise).
    pub fn disabled_hacked_until(self, current_frame: u32) -> Option<u32> {
        match self {
            Self::MilitaryFactory => {
                Some(current_frame.saturating_add(SABOTEUR_MILITARY_DURATION_FRAMES))
            }
            Self::InternetCenter => {
                Some(current_frame.saturating_add(SABOTEUR_INTERNET_DURATION_FRAMES))
            }
            _ => None,
        }
    }

    pub fn power_sabotage_until(self, current_frame: u32) -> Option<u32> {
        match self {
            Self::PowerPlant => Some(current_frame.saturating_add(SABOTEUR_POWER_DURATION_FRAMES)),
            _ => None,
        }
    }

    pub fn steals_cash(self) -> bool {
        matches!(self, Self::SupplyCenter | Self::SupplyDropzone)
    }

    /// C++ CrateCollide::doSabotageFeedbackFX sound selection residual.
    /// FakeBuilding returns None (no additional feedback).
    pub fn feedback_audio(self) -> Option<&'static str> {
        match self {
            Self::FakeBuilding => None,
            Self::SuperweaponOrCommand => Some(SABOTEUR_RESET_TIMER_AUDIO),
            Self::SupplyCenter | Self::SupplyDropzone => Some(SABOTEUR_CASH_STEAL_AUDIO),
            Self::PowerPlant | Self::MilitaryFactory | Self::InternetCenter => {
                Some(SABOTEUR_SHUTDOWN_AUDIO)
            }
        }
    }

    /// C++ SabotageVictimType residual label for honesty/tests.
    pub fn victim_type_label(self) -> &'static str {
        match self {
            Self::PowerPlant => "SAB_VICTIM_POWER_PLANT",
            Self::SupplyCenter => "SAB_VICTIM_SUPPLY_CENTER",
            Self::SupplyDropzone => "SAB_VICTIM_DROP_ZONE",
            Self::MilitaryFactory => "SAB_VICTIM_MILITARY_FACTORY",
            Self::SuperweaponOrCommand => "SAB_VICTIM_SUPERWEAPON",
            Self::InternetCenter => "SAB_VICTIM_INTERNET_CENTER",
            Self::FakeBuilding => "SAB_VICTIM_FAKE_BUILDING",
        }
    }

    pub fn destroys_target(self) -> bool {
        matches!(self, Self::FakeBuilding)
    }

    pub fn resets_special_power(self) -> bool {
        matches!(self, Self::SuperweaponOrCommand)
    }

    pub fn resets_ocl_timer(self) -> bool {
        matches!(self, Self::SupplyDropzone)
    }
}

/// Host residual honesty counters for Saboteur path.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HostSaboteurRegistry {
    /// Successful sabotage completions (any kind).
    pub sabotages: u32,
    /// Power-plant brownouts applied.
    pub power_plants: u32,
    /// Supply cash steals applied.
    pub supply_steals: u32,
    /// Total cash stolen residual.
    pub cash_stolen_total: u32,
    /// Military factory disables applied.
    pub military_disables: u32,
    /// Superweapon / command timer resets.
    pub superweapon_resets: u32,
    /// Internet center disables.
    pub internet_disables: u32,
    /// SpyVisionUpdate setDisabledUntilFrame residual (all team centers).
    pub internet_spy_vision_disables: u32,
    /// Contained hackers DISABLED_HACKED residual count.
    pub internet_hackers_disabled: u32,
    /// Superweapon startPowerRecharge residual applications.
    pub superweapon_power_resets: u32,
    /// Fake building DETONATED residual kills.
    pub fake_detonated: u32,
    /// Radar tryInfiltrationEvent residual fires.
    pub infiltration_events: u32,
    /// EVA BuildingSabotaged residual fires.
    pub eva_building_sabotaged: u32,
    /// EVA CashStolen residual fires.
    pub eva_cash_stolen: u32,
    /// doSabotageFeedbackFX residual applications (audio and/or flash).
    pub feedback_fx: u32,
    /// flashAsSelected residual applications.
    pub flash_as_selected: u32,
    /// GUI:AddCash/LoseCash floating text pairs from cash sabotage.
    pub cash_floating_texts: u32,
    /// EVA UnitLost residual fires.
    pub eva_unit_lost: u32,
    /// EVA BuildingLost residual fires.
    pub eva_building_lost: u32,
    /// Fake buildings destroyed.
    pub fakes_destroyed: u32,
    /// Saboteurs consumed on success.
    pub saboteurs_consumed: u32,
}

impl HostSaboteurRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn record(&mut self, kind: SaboteurEffectKind, cash_stolen: u32) {
        self.sabotages = self.sabotages.saturating_add(1);
        match kind {
            SaboteurEffectKind::PowerPlant => {
                self.power_plants = self.power_plants.saturating_add(1);
            }
            SaboteurEffectKind::SupplyCenter | SaboteurEffectKind::SupplyDropzone => {
                self.supply_steals = self.supply_steals.saturating_add(1);
                self.cash_stolen_total = self.cash_stolen_total.saturating_add(cash_stolen);
            }
            SaboteurEffectKind::MilitaryFactory => {
                self.military_disables = self.military_disables.saturating_add(1);
            }
            SaboteurEffectKind::SuperweaponOrCommand => {
                self.superweapon_resets = self.superweapon_resets.saturating_add(1);
            }
            SaboteurEffectKind::InternetCenter => {
                self.internet_disables = self.internet_disables.saturating_add(1);
            }
            SaboteurEffectKind::FakeBuilding => {
                self.fakes_destroyed = self.fakes_destroyed.saturating_add(1);
            }
        }
    }

    pub fn record_consumed(&mut self) {
        self.saboteurs_consumed = self.saboteurs_consumed.saturating_add(1);
    }
    pub fn record_internet_spy_vision_disable(&mut self, centers: u32, hackers: u32) {
        self.internet_spy_vision_disables =
            self.internet_spy_vision_disables.saturating_add(centers);
        self.internet_hackers_disabled = self.internet_hackers_disabled.saturating_add(hackers);
    }

    pub fn record_superweapon_power_reset(&mut self) {
        self.superweapon_power_resets = self.superweapon_power_resets.saturating_add(1);
    }

    pub fn record_fake_detonated(&mut self) {
        self.fake_detonated = self.fake_detonated.saturating_add(1);
    }

    pub fn record_infiltration_event(&mut self) {
        self.infiltration_events = self.infiltration_events.saturating_add(1);
    }

    pub fn record_eva_building_sabotaged(&mut self) {
        self.eva_building_sabotaged = self.eva_building_sabotaged.saturating_add(1);
    }

    pub fn record_eva_cash_stolen(&mut self) {
        self.eva_cash_stolen = self.eva_cash_stolen.saturating_add(1);
    }

    pub fn record_feedback_fx(&mut self) {
        self.feedback_fx = self.feedback_fx.saturating_add(1);
    }

    pub fn record_flash_as_selected(&mut self) {
        self.flash_as_selected = self.flash_as_selected.saturating_add(1);
    }

    pub fn record_cash_floating_texts(&mut self) {
        self.cash_floating_texts = self.cash_floating_texts.saturating_add(1);
    }

    pub fn record_eva_unit_lost(&mut self) {
        self.eva_unit_lost = self.eva_unit_lost.saturating_add(1);
    }

    pub fn record_eva_building_lost(&mut self) {
        self.eva_building_lost = self.eva_building_lost.saturating_add(1);
    }
}

/// Whether template is a residual living GLA Saboteur infantry.
///
/// Fail-closed: name residual. Excludes weapons / science / command tokens.
pub fn is_saboteur_template(template_name: &str) -> bool {
    let n = template_name.to_ascii_lowercase();
    if n.is_empty() {
        return false;
    }
    if n.contains("weapon")
        || n.contains("projectile")
        || n.contains("debris")
        || n.contains("hulk")
        || n.contains("dead")
        || n.starts_with("upgrade")
        || n.contains("science")
        || n.contains("command")
        || n.contains("button")
        || n.contains("portrait")
        || n.contains("crate")
        || n.contains("locomotor")
        || n.contains("voice")
    {
        return false;
    }
    if n == "testsaboteur" || n == "test_saboteur" || n == "gla_saboteur" {
        return true;
    }
    n.contains("saboteur")
}

impl GameLogic {
    /// CrateCollide.cpp:127–168 and SabotagePowerPlantCrateCollide.cpp:56–84.
    /// The action check and contact walk observe the same receiving rules.
    pub(crate) fn power_plant_sabotage_durations<'a>(
        &'a self,
        source: &'a Object,
        target: &'a Object,
    ) -> impl Iterator<Item = u32> + 'a {
        let template = source.get_template();
        let legacy_duration = (template.receiving_client_template.is_none()
            && is_saboteur_template(&source.template_name))
        .then_some(SABOTEUR_POWER_DURATION_FRAMES);
        let target_player = target.owner_player_id.and_then(|id| self.get_player(id));
        let eligible = !template.power_plant_sabotage_rules.is_empty()
            && target.is_kind_of(KindOf::FSPower)
            && target.is_alive()
            && !target.is_kind_of(KindOf::Parachute)
            && !target_player.is_some_and(|player| player.is_reserved_neutral())
            && self.object_relationship(source, target) == game_engine::common::game_common::Relationship::Enemies;
        let rules = if eligible {
            &*template.power_plant_sabotage_rules
        } else {
            &[]
        };
        let pickup = PowerPlantSabotagePickup {
            target_kinds: KindOfMask::from_bits_retain(target.kind_of_cpp_mask()),
            target_has_ai: target.has_ai_update_interface(),
            source_above_terrain: source.is_above_terrain(),
            same_owner: source.owner_player_id == target.owner_player_id,
            target_owner_is_human: target_player.map(|player| player.is_human),
        };
        rules
            .iter()
            .filter(move |rule| {
                rule.allows_pickup(pickup, |science| {
                    target_player.is_some_and(|player| player.has_unlocked_science(science))
                })
            })
            .map(|rule| rule.duration_frames)
            .chain(legacy_duration)
    }

    /// Authored `SabotageSupplyCenterCrateCollide::m_stealCashAmount` or retail
    /// fallback for legacy unauthored saboteur templates.
    pub(crate) fn sabotage_supply_center_steal_cash_amount(&self, source: &Object) -> Option<u32> {
        use gamelogic::object::collide::crate_collide::sabotage_supply_center_crate_collide::SabotageSupplyCenterCrateCollideModuleData;
        use generals_sim::crate_pickup::CrateCollideDataAdapter;

        let template = source.get_template();
        if template.receiving_client_template.is_some() {
            return template
                .authored_module_data::<CrateCollideDataAdapter<SabotageSupplyCenterCrateCollideModuleData>>(
                    "SabotageSupplyCenterCrateCollide",
                )
                .map(|adapter| adapter.data.steal_cash_amount);
        }
        is_saboteur_template(&source.template_name).then_some(SABOTEUR_STEAL_CASH_AMOUNT)
    }

    /// Authored `SabotageSupplyDropzoneCrateCollide::m_stealCashAmount` or retail
    /// fallback for legacy unauthored saboteur templates.
    pub(crate) fn sabotage_supply_dropzone_steal_cash_amount(
        &self,
        source: &Object,
    ) -> Option<u32> {
        use gamelogic::object::collide::crate_collide::sabotage_supply_dropzone_crate_collide::SabotageSupplyDropzoneCrateCollideModuleData;
        use generals_sim::crate_pickup::CrateCollideDataAdapter;

        let template = source.get_template();
        if template.receiving_client_template.is_some() {
            return template
                .authored_module_data::<CrateCollideDataAdapter<SabotageSupplyDropzoneCrateCollideModuleData>>(
                    "SabotageSupplyDropzoneCrateCollide",
                )
                .map(|adapter| adapter.data.steal_cash_amount);
        }
        is_saboteur_template(&source.template_name).then_some(SABOTEUR_STEAL_CASH_AMOUNT)
    }

    /// Authored `SabotageMilitaryFactoryCrateCollide::m_sabotageFrames` or retail
    /// fallback for legacy unauthored saboteur templates.
    pub(crate) fn sabotage_military_factory_duration_frames(&self, source: &Object) -> Option<u32> {
        use gamelogic::object::collide::crate_collide::sabotage_military_factory_crate_collide::SabotageMilitaryFactoryCrateCollideModuleData;
        use generals_sim::crate_pickup::CrateCollideDataAdapter;

        let template = source.get_template();
        if template.receiving_client_template.is_some() {
            return template
                .authored_module_data::<CrateCollideDataAdapter<SabotageMilitaryFactoryCrateCollideModuleData>>(
                    "SabotageMilitaryFactoryCrateCollide",
                )
                .map(|adapter| adapter.data.sabotage_frames);
        }
        is_saboteur_template(&source.template_name).then_some(SABOTEUR_MILITARY_DURATION_FRAMES)
    }

    /// Authored `SabotageInternetCenterCrateCollide::m_sabotageFrames` or retail
    /// fallback for legacy unauthored saboteur templates.
    pub(crate) fn sabotage_internet_center_duration_frames(&self, source: &Object) -> Option<u32> {
        use gamelogic::object::collide::crate_collide::sabotage_internet_center_crate_collide::SabotageInternetCenterCrateCollideModuleData;
        use generals_sim::crate_pickup::CrateCollideDataAdapter;

        let template = source.get_template();
        if template.receiving_client_template.is_some() {
            return template
                .authored_module_data::<CrateCollideDataAdapter<SabotageInternetCenterCrateCollideModuleData>>(
                    "SabotageInternetCenterCrateCollide",
                )
                .map(|adapter| adapter.data.sabotage_frames);
        }
        is_saboteur_template(&source.template_name).then_some(SABOTEUR_INTERNET_DURATION_FRAMES)
    }

    /// True when `source` authors the sabotage collide module matching `effect`
    /// (or is a legacy unauthored saboteur template).
    pub(crate) fn saboteur_supports_effect(&self, source: &Object, effect: SaboteurEffectKind) -> bool {
        let template = source.get_template();
        if template.receiving_client_template.is_some() {
            return match effect {
                SaboteurEffectKind::PowerPlant => !template.power_plant_sabotage_rules.is_empty(),
                SaboteurEffectKind::SupplyCenter => {
                    self.sabotage_supply_center_steal_cash_amount(source).is_some()
                }
                SaboteurEffectKind::SupplyDropzone => {
                    self.sabotage_supply_dropzone_steal_cash_amount(source).is_some()
                }
                SaboteurEffectKind::MilitaryFactory => {
                    self.sabotage_military_factory_duration_frames(source).is_some()
                }
                SaboteurEffectKind::InternetCenter => {
                    self.sabotage_internet_center_duration_frames(source).is_some()
                }
                SaboteurEffectKind::SuperweaponOrCommand => {
                    template.authors_behavior_module("SabotageSuperweaponCrateCollide")
                        || template.authors_behavior_module("SabotageCommandCenterCrateCollide")
                }
                SaboteurEffectKind::FakeBuilding => {
                    template.authors_behavior_module("SabotageFakeBuildingCrateCollide")
                }
            };
        }
        is_saboteur_template(&source.template_name)
    }

    /// True when `source` can issue a sabotage command against `target`.
    pub(crate) fn saboteur_can_issue_against(&self, source: &Object, target: &Object) -> bool {
        if self.sabotage_actor_target_relationship(source, target)
            != game_engine::common::game_common::Relationship::Enemies
        {
            return false;
        }
        if target.is_kind_of(KindOf::FSPower)
            && source.get_template().receiving_client_template.is_some()
        {
            return self.power_plant_sabotage_durations(source, target).next().is_some();
        }
        if source.get_template().receiving_client_template.is_some() {
            if let Some(effect) = classify_sabotage_target(
                &target.template_name,
                target.is_kind_of(KindOf::FSPower),
                target.is_kind_of(KindOf::PowerPlant),
                target.is_kind_of(KindOf::FSSupplyCenter),
                target.is_kind_of(KindOf::SupplyCenter),
                target.is_kind_of(KindOf::FSBarracks),
                target.is_kind_of(KindOf::FSWarFactory),
                target.is_kind_of(KindOf::FSAirfield),
                target.is_kind_of(KindOf::FSSuperweapon),
                target.is_kind_of(KindOf::FSStrategyCenter),
                target.is_kind_of(KindOf::CommandCenter),
                target.is_kind_of(KindOf::FSInternetCenter),
                target.is_kind_of(KindOf::FSFake),
                target.is_kind_of(KindOf::FSSupplyDropzone),
                is_aircraft_carrier_template(&target.template_name),
            ) {
                return self.saboteur_supports_effect(source, effect);
            }
            return false;
        }
        is_saboteur_template(&source.template_name)
    }
}

/// Classify residual sabotage effect from structure KindOf / template name.
///
/// Order mirrors C++ multi-module CrateCollide first-valid selection residual
/// (name + KindOf gates). Returns None when structure is not a sabotage target.
pub fn classify_sabotage_target(
    template_name: &str,
    is_fs_power: bool,
    is_power_plant: bool,
    is_fs_supply_center: bool,
    is_supply_center: bool,
    is_fs_barracks: bool,
    is_fs_war_factory: bool,
    is_fs_airfield: bool,
    is_fs_superweapon: bool,
    is_fs_strategy_center: bool,
    is_command_center: bool,
    is_fs_internet_center: bool,
    is_fs_fake: bool,
    is_fs_supply_dropzone: bool,
    is_aircraft_carrier: bool,
) -> Option<SaboteurEffectKind> {
    let n = template_name.to_ascii_lowercase();

    // Fake buildings first (kill residual).
    if is_fs_fake || n.contains("fake") {
        return Some(SaboteurEffectKind::FakeBuilding);
    }
    // Power plants.
    if is_fs_power
        || is_power_plant
        || n.contains("powerplant")
        || n.contains("power_plant")
        || (n.contains("power") && n.contains("plant"))
    {
        return Some(SaboteurEffectKind::PowerPlant);
    }
    // C++ SabotageSupplyDropzoneCrateCollide::isValidToExecute requires
    // KINDOF_FS_SUPPLY_DROPZONE (before supply-center cash steal).
    if is_fs_supply_dropzone || is_supply_dropzone_template(&n) {
        return Some(SaboteurEffectKind::SupplyDropzone);
    }
    // Supply centers.
    if is_fs_supply_center
        || is_supply_center
        || n.contains("supplycenter")
        || n.contains("supply_center")
        || n.contains("supplystash")
        || n.contains("supply_stash")
    {
        return Some(SaboteurEffectKind::SupplyCenter);
    }
    // Internet centers before generic factory names.
    if is_fs_internet_center || n.contains("internetcenter") || n.contains("internet_center") {
        return Some(SaboteurEffectKind::InternetCenter);
    }
    // Superweapon / strategy / command.
    if is_fs_superweapon
        || is_fs_strategy_center
        || is_command_center
        || n.contains("superweapon")
        || n.contains("strategycenter")
        || n.contains("strategy_center")
        || n.contains("commandcenter")
        || n.contains("command_center")
        || n.contains("particleuplink")
        || n.contains("nuclearmissile")
        || n.contains("scudstorm")
    {
        return Some(SaboteurEffectKind::SuperweaponOrCommand);
    }
    // C++ SabotageMilitaryFactoryCrateCollide::isValidToExecute
    // (`SabotageMilitaryFactoryCrateCollide.cpp:74-78`): aircraft carriers
    // cannot be factory-sabotaged, even if they also carry FS_AIRFIELD.
    if is_aircraft_carrier || is_aircraft_carrier_template(&n) {
        return None;
    }
    // Military factories.
    if is_fs_barracks
        || is_fs_war_factory
        || is_fs_airfield
        || n.contains("barracks")
        || n.contains("warfactory")
        || n.contains("war_factory")
        || n.contains("airfield")
        || n.contains("air_field")
        || n.contains("armsdealer")
        || n.contains("arms_dealer")
        || n.contains("warfactory")
        || n.contains("warfact")
    {
        return Some(SaboteurEffectKind::MilitaryFactory);
    }

    None
}

/// C++ KINDOF_FS_SUPPLY_DROPZONE name residual (structure, not crate payload).
pub fn is_supply_dropzone_template(template_name: &str) -> bool {
    crate::game_logic::host_supply_drop_zone::is_supply_drop_zone_template(template_name)
}

/// C++ KINDOF_AIRCRAFT_CARRIER residual (host KindOf has no AircraftCarrier).
pub fn is_aircraft_carrier_template(template_name: &str) -> bool {
    let n = template_name.to_ascii_lowercase();
    n.contains("aircraftcarrier") || n.contains("aircraft_carrier")
}

/// Absolute power-sabotage expiry frame residual.
pub fn power_sabotage_until_frame(current_frame: u32) -> u32 {
    current_frame.saturating_add(SABOTEUR_POWER_DURATION_FRAMES)
}

/// Absolute military DISABLED_HACKED expiry frame residual.
pub fn military_disable_until_frame(current_frame: u32) -> u32 {
    current_frame.saturating_add(SABOTEUR_MILITARY_DURATION_FRAMES)
}

/// Absolute internet DISABLED_HACKED expiry frame residual.
pub fn internet_disable_until_frame(current_frame: u32) -> u32 {
    current_frame.saturating_add(SABOTEUR_INTERNET_DURATION_FRAMES)
}

/// Convert msec residual → logic frames @ 30 FPS (round half-up).
pub fn saboteur_ms_to_frames(ms: u32) -> u32 {
    if ms == 0 {
        return 0;
    }
    ((ms as f32) * SABOTEUR_LOGIC_FPS / 1000.0).round() as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sabotage_pickup_science_and_human_gate_belong_to_the_victim() {
        use crate::game_logic::{Player, Team};
        use game_engine::common::rts::science::{ScienceInfo, ScienceNameFacts, ScienceStore};
        use std::sync::Arc;

        let science = "SCIENCE_TargetLicense";
        let mut store = ScienceStore::new();
        store.add_science(ScienceInfo::new(701, science));
        let ini = "
Object MissionCharge
  KindOf = INFANTRY
  Body = ActiveBody ActorBody
    MaxHealth = 100
    InitialHealth = 100
  End
  Behavior = SabotagePowerPlantCrateCollide PowerTag
    BuildingPickup = Yes
    HumanOnly = Yes
    PickupScience = SCIENCE_TargetLicense
    SabotagePowerDuration = 1000
  End
  Behavior = SabotagePowerPlantCrateCollide SecondPowerTag
    RequiredKindOf = +FS_POWER
    BuildingPickup = Yes
    HumanOnly = Yes
    PickupScience = SCIENCE_TargetLicense
    SabotagePowerDuration = 1500ms
  End
End
Object CandidatePlant
  KindOf = STRUCTURE FS_POWER
  Body = ActiveBody PlantBody
    MaxHealth = 100
    InitialHealth = 100
  End
End";
        let content = crate::assets::ReceivingObjectContent::from_sources_with_sciences(
            [("sabotage.ini".into(), ini.into())],
            Arc::new(ScienceNameFacts::from_store(&store)),
        )
        .unwrap();
        let mut world = GameLogic::new();
        world.admit_receiving_module_content(content).unwrap();
        let mut attacker = Player::new(0, Team::GLA, "Attacker", true);
        attacker.alliance_team = 0;
        world.add_player(attacker);
        let mut victim = Player::new(1, Team::USA, "Victim", true);
        victim.alliance_team = 1;
        world.add_player(victim);
        let source = world
            .create_object_for_player("MissionCharge", 0, glam::Vec3::ZERO)
            .unwrap();
        let target = world
            .create_object_for_player("CandidatePlant", 1, glam::Vec3::X)
            .unwrap();
        let durations = |world: &GameLogic| {
            world
                .power_plant_sabotage_durations(
                    world.host_object(source).unwrap(),
                    world.host_object(target).unwrap(),
                )
                .collect::<Vec<_>>()
        };
        assert!(durations(&world).is_empty());
        assert!(world.get_player_mut(0).unwrap().unlock_science(science));
        assert!(durations(&world).is_empty());
        assert!(world.get_player_mut(1).unwrap().unlock_science(science));
        assert_eq!(durations(&world), [30, 45]);
        world.get_player_mut(1).unwrap().is_human = false;
        assert!(durations(&world).is_empty());
    }

    #[test]
    fn saboteur_template_matrix() {
        assert!(is_saboteur_template("GLAInfantrySaboteur"));
        assert!(is_saboteur_template("Chem_GLAInfantrySaboteur"));
        assert!(is_saboteur_template("Demo_GLAInfantrySaboteur"));
        assert!(is_saboteur_template("Slth_GLAInfantrySaboteur"));
        assert!(is_saboteur_template("TestSaboteur"));
        assert!(is_saboteur_template("GLA_Saboteur"));
        assert!(!is_saboteur_template("GLAInfantryRebel"));
        assert!(!is_saboteur_template("GLAInfantryHijacker"));
        assert!(!is_saboteur_template("SaboteurWeapon"));
        assert!(!is_saboteur_template(
            "Command_ConstructGLAInfantrySaboteur"
        ));
    }

    #[test]
    fn classify_sabotage_target_matrix() {
        fn cls(name: &str, flags: [bool; 14]) -> Option<SaboteurEffectKind> {
            classify_sabotage_target(
                name, flags[0], flags[1], flags[2], flags[3], flags[4], flags[5], flags[6],
                flags[7], flags[8], flags[9], flags[10], flags[11], flags[12], flags[13],
            )
        }
        let none = [false; 14];
        let mut power = none;
        power[0] = true;
        power[1] = true;
        assert_eq!(
            cls("AmericaPowerPlant", power),
            Some(SaboteurEffectKind::PowerPlant)
        );
        let mut supply = none;
        supply[2] = true;
        supply[3] = true;
        assert_eq!(
            cls("AmericaSupplyCenter", supply),
            Some(SaboteurEffectKind::SupplyCenter)
        );
        let mut factory = none;
        factory[5] = true;
        assert_eq!(
            cls("AmericaWarFactory", factory),
            Some(SaboteurEffectKind::MilitaryFactory)
        );
        let mut cmd = none;
        cmd[9] = true;
        assert_eq!(
            cls("AmericaCommandCenter", cmd),
            Some(SaboteurEffectKind::SuperweaponOrCommand)
        );
        let mut net = none;
        net[10] = true;
        assert_eq!(
            cls("ChinaInternetCenter", net),
            Some(SaboteurEffectKind::InternetCenter)
        );
        let mut fake = none;
        fake[11] = true;
        assert_eq!(
            cls("GLAFakeBarracks", fake),
            Some(SaboteurEffectKind::FakeBuilding)
        );
        assert_eq!(cls("AmericaBunker", none), None);
        // C++ SabotageSupplyDropzoneCrateCollide.cpp:74 — KINDOF_FS_SUPPLY_DROPZONE.
        let mut drop = none;
        drop[12] = true;
        assert_eq!(
            cls("AmericaSupplyDropZone", drop),
            Some(SaboteurEffectKind::SupplyDropzone)
        );
        assert_eq!(
            cls("AmericaSupplyDropZone", none),
            Some(SaboteurEffectKind::SupplyDropzone)
        );
        // C++ SabotageMilitaryFactoryCrateCollide.cpp:74-78 — reject carrier.
        let mut carrier = none;
        carrier[6] = true; // is_fs_airfield
        carrier[13] = true; // is_aircraft_carrier
        assert_eq!(cls("AmericaAircraftCarrier", carrier), None);
        assert_eq!(cls("AmericaAircraftCarrier", none), None);
        assert!(SaboteurEffectKind::SupplyDropzone.steals_cash());
        assert!(SaboteurEffectKind::SupplyDropzone.resets_ocl_timer());
        assert_eq!(
            SaboteurEffectKind::SupplyDropzone.victim_type_label(),
            "SAB_VICTIM_DROP_ZONE"
        );
    }

    #[test]
    fn registry_records_sabotage_counters() {
        let mut reg = HostSaboteurRegistry::new();
        assert_eq!(reg.sabotages, 0);
        reg.record(SaboteurEffectKind::PowerPlant, 0);
        assert_eq!(reg.power_plants, 1);
        assert_eq!(reg.sabotages, 1);
        reg.record(SaboteurEffectKind::SupplyCenter, 1000);
        assert_eq!(reg.supply_steals, 1);
        assert_eq!(reg.cash_stolen_total, 1000);
        assert_eq!(reg.sabotages, 2);
        reg.record_consumed();
        assert_eq!(reg.saboteurs_consumed, 1);
    }

    #[test]
    fn duration_frame_constants() {
        assert_eq!(SABOTEUR_POWER_DURATION_FRAMES, 900);
        assert_eq!(SABOTEUR_MILITARY_DURATION_FRAMES, 900);
        assert_eq!(SABOTEUR_INTERNET_DURATION_FRAMES, 450);
        assert_eq!(SABOTEUR_STEAL_CASH_AMOUNT, 1000);
        assert_eq!(power_sabotage_until_frame(10), 910);
        assert_eq!(
            SaboteurEffectKind::MilitaryFactory.disabled_hacked_until(5),
            Some(905)
        );
    }

    #[test]
    fn saboteur_effect_and_body_constants_match_retail() {
        assert_eq!(saboteur_ms_to_frames(30_000), 900);
        assert_eq!(saboteur_ms_to_frames(15_000), 450);
        assert_eq!(saboteur_ms_to_frames(2_500), 75);
        assert_eq!(SABOTEUR_POWER_DURATION_FRAMES, 900);
        assert_eq!(SABOTEUR_MILITARY_DURATION_FRAMES, 900);
        assert_eq!(SABOTEUR_INTERNET_DURATION_FRAMES, 450);
        assert_eq!(SABOTEUR_BUILD_TIME_FRAMES, 450);
        assert_eq!(SABOTEUR_STEAL_CASH_AMOUNT, 1_000);
        assert_eq!(SABOTEUR_TRANSPORT_SLOT_COUNT, 1);
        assert!(!SABOTEUR_IS_TRAINABLE);
        assert!(SaboteurEffectKind::SupplyCenter.steals_cash());
        assert!(SaboteurEffectKind::FakeBuilding.destroys_target());
        assert!(SaboteurEffectKind::SuperweaponOrCommand.resets_special_power());
        assert_eq!(
            SaboteurEffectKind::MilitaryFactory.disabled_hacked_until(0),
            Some(900)
        );
        assert_eq!(
            SaboteurEffectKind::InternetCenter.disabled_hacked_until(0),
            Some(450)
        );
        assert_eq!(
            SaboteurEffectKind::PowerPlant.power_sabotage_until(0),
            Some(900)
        );
    }
}
