use super::*;

/// Retail HoldTheLinePlanArmorDamageScalar (LESS is better — damage taken mult).
pub const HOLD_THE_LINE_ARMOR_DAMAGE_SCALAR: f32 = 0.9;

/// Retail SearchAndDestroyPlanSightRangeScalar.
pub const SEARCH_AND_DESTROY_SIGHT_RANGE_SCALAR: f32 = 1.2;

/// Retail GameData.ini WeaponBonus BATTLEPLAN_BOMBARDMENT DAMAGE 120%.
pub const BOMBARDMENT_DAMAGE_MULT: f32 = 1.20;

/// Retail GameData.ini WeaponBonus BATTLEPLAN_SEARCHANDDESTROY RANGE 120%.
pub const SEARCH_AND_DESTROY_RANGE_MULT: f32 = 1.20;

/// Retail StrategyCenterHoldTheLineMaxHealthScalar.
pub const STRATEGY_CENTER_HOLD_THE_LINE_MAX_HEALTH_SCALAR: f32 = 2.0;

/// Retail StrategyCenterSearchAndDestroySightRangeScalar.
pub const STRATEGY_CENTER_SEARCH_AND_DESTROY_SIGHT_SCALAR: f32 = 2.0;

/// Retail BattlePlanChangeParalyzeTime (ms).
pub const BATTLE_PLAN_PARALYZE_TIME_MS: u32 = 5000;

/// Logic frames per second (host fixed step).
pub const BATTLE_PLAN_LOGIC_FPS: f32 = 30.0;

/// Retail BattlePlanChangeParalyzeTime → frames at 30 FPS (5000 / (1000/30) = 150).
pub const BATTLE_PLAN_PARALYZE_FRAMES: u32 = 150;

/// Residual announcement audio (pack/unpack sounds fail-closed).
pub const BATTLE_PLAN_BOMBARDMENT_AUDIO: &str = "StrategyCenter_BombardmentPlanAnnouncement";
pub const BATTLE_PLAN_HOLD_THE_LINE_AUDIO: &str = "StrategyCenter_HoldTheLineAnnouncement";
pub const BATTLE_PLAN_SEARCH_AND_DESTROY_AUDIO: &str =
    "StrategyCenter_SearchAndDestroyAnnouncement";

// --- StealthDetectorUpdate residual (Strategy Center ModuleTag_16) ---

/// Retail StealthDetectorUpdate DetectionRange for Strategy Center.
pub const STRATEGY_CENTER_STEALTH_DETECTION_RANGE: f32 = 500.0;

/// Retail StealthDetectorUpdate DetectionRate (ms).
pub const STRATEGY_CENTER_STEALTH_DETECTION_RATE_MS: u32 = 500;

/// DetectionRate → frames at 30 FPS (500 / (1000/30) = 15).
pub const STRATEGY_CENTER_STEALTH_DETECTION_RATE_FRAMES: u32 = 15;

/// C++ `markAsDetected(updateRate + 1)` residual hold frames for Strategy Center.
/// Ensures detected status survives until the next DetectionRate wake.
pub const STRATEGY_CENTER_STEALTH_DETECTION_HOLD_FRAMES: u32 =
    STRATEGY_CENTER_STEALTH_DETECTION_RATE_FRAMES + 1;

/// Retail StrategyCenterSearchAndDestroyDetectsStealth.
pub const STRATEGY_CENTER_SEARCH_AND_DESTROY_DETECTS_STEALTH: bool = true;

/// Residual pack/unpack audio event names (retail *PlanPack/UnpackSoundName).
pub const BATTLE_PLAN_BOMBARDMENT_UNPACK_AUDIO: &str = "StrategyCenter_BombardmentPlanUnpackSound";
pub const BATTLE_PLAN_BOMBARDMENT_PACK_AUDIO: &str = "StrategyCenter_BombardmentPlanPackSound";
pub const BATTLE_PLAN_HOLD_THE_LINE_UNPACK_AUDIO: &str = "StrategyCenter_HoldTheLinePlanUnpack";
pub const BATTLE_PLAN_HOLD_THE_LINE_PACK_AUDIO: &str = "StrategyCenter_HoldTheLinePlanPack";
pub const BATTLE_PLAN_SEARCH_AND_DESTROY_UNPACK_AUDIO: &str =
    "StrategyCenter_SearchAndDestroyPlanUnpack";
pub const BATTLE_PLAN_SEARCH_AND_DESTROY_PACK_AUDIO: &str =
    "StrategyCenter_SearchAndDestroyPlanPack";
pub const BATTLE_PLAN_SEARCH_AND_DESTROY_IDLE_AUDIO: &str =
    "StrategyCenter_SearchAndDestroyPlanIdleLoop";

// --- Wave 62 Strategy Center body + battle-plan residual pack constants ---

/// Retail BattlePlanUpdate message labels.
pub const BATTLE_PLAN_BOMBARDMENT_MESSAGE: &str = "MESSAGE:BattlePlanBombardmentInitiated";
pub const BATTLE_PLAN_HOLD_THE_LINE_MESSAGE: &str = "MESSAGE:BattlePlanHoldTheLineInitiated";
pub const BATTLE_PLAN_SEARCH_AND_DESTROY_MESSAGE: &str =
    "MESSAGE:BattlePlanSearchAndDestroyInitiated";

/// Whether residual StealthDetectorUpdate should be enabled for a plan.
pub fn strategy_center_stealth_detector_enabled_for_plan(plan: HostBattlePlan) -> bool {
    STRATEGY_CENTER_SEARCH_AND_DESTROY_DETECTS_STEALTH
        && matches!(plan, HostBattlePlan::SearchAndDestroy)
}

/// Host residual StealthDetector enable: DetectionRange when S&D enables module.
pub fn strategy_center_stealth_detection_range_when_enabled() -> f32 {
    STRATEGY_CENTER_STEALTH_DETECTION_RANGE
}

// --- VisionObjectName residual (retail createVisionObject disabled) ---

/// Retail Strategy Center BattlePlanUpdate VisionObjectName honesty.
///
/// C++ `BattlePlanUpdate::createVisionObject()` exists but the call site is
/// commented out (`//createVisionObject();`). Host residual documents this
/// as intentionally dead retail path — do not claim spawn residual.
pub const STRATEGY_CENTER_VISION_OBJECT_NAME: &str = "VisionObjectName";

/// Whether retail C++ actually spawns VisionObject residual for Strategy Center.
///
/// Always **false** — createVisionObject is disabled in retail C++.
pub fn strategy_center_vision_object_spawn_enabled_in_retail() -> bool {
    false
}

/// Convert BattlePlanChangeParalyzeTime ms → logic frames (30 FPS residual).
pub fn battle_plan_paralyze_frames_from_ms(ms: u32) -> u32 {
    if ms == 0 {
        return 0;
    }
    ((ms as f32) / (1000.0 / BATTLE_PLAN_LOGIC_FPS)).round() as u32
}

/// Absolute host frame when DISABLED_PARALYZED residual expires.
pub fn battle_plan_paralyze_until_frame(current_frame: u32) -> u32 {
    current_frame.saturating_add(BATTLE_PLAN_PARALYZE_FRAMES.max(1))
}

/// USA Strategy Center battle plan residual kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HostBattlePlan {
    /// PLANSTATUS_BOMBARDMENT — army DAMAGE 120% residual.
    Bombardment = 1,
    /// PLANSTATUS_HOLDTHELINE — army armor damage scalar 0.9 residual.
    HoldTheLine = 2,
    /// PLANSTATUS_SEARCHANDDESTROY — army RANGE 120% + sight 1.2 residual.
    SearchAndDestroy = 3,
}

impl HostBattlePlan {
    /// Parse residual plan from 1..=3 (fail-closed: unknown → Bombardment).
    pub fn from_u8(v: u8) -> Self {
        match v {
            2 => HostBattlePlan::HoldTheLine,
            3 => HostBattlePlan::SearchAndDestroy,
            _ => HostBattlePlan::Bombardment,
        }
    }

    pub fn as_u8(self) -> u8 {
        self as u8
    }

    /// Retail WeaponBonus DAMAGE multiplier for army members (1.0 if not Bombardment).
    pub fn army_damage_multiplier(self) -> f32 {
        match self {
            HostBattlePlan::Bombardment => BOMBARDMENT_DAMAGE_MULT,
            _ => 1.0,
        }
    }

    /// Retail armor damage scalar for army members (1.0 if not HoldTheLine).
    /// LESS is better — multiplies incoming damage.
    pub fn army_armor_damage_scalar(self) -> f32 {
        match self {
            HostBattlePlan::HoldTheLine => HOLD_THE_LINE_ARMOR_DAMAGE_SCALAR,
            _ => 1.0,
        }
    }

    /// Retail WeaponBonus RANGE multiplier for army members (1.0 if not S&D).
    pub fn army_range_multiplier(self) -> f32 {
        match self {
            HostBattlePlan::SearchAndDestroy => SEARCH_AND_DESTROY_RANGE_MULT,
            _ => 1.0,
        }
    }

    /// Retail sight-range scalar for army members (1.0 if not S&D).
    pub fn army_sight_range_scalar(self) -> f32 {
        match self {
            HostBattlePlan::SearchAndDestroy => SEARCH_AND_DESTROY_SIGHT_RANGE_SCALAR,
            _ => 1.0,
        }
    }

    /// Residual announcement audio event name.
    pub fn activate_audio(self) -> &'static str {
        match self {
            HostBattlePlan::Bombardment => BATTLE_PLAN_BOMBARDMENT_AUDIO,
            HostBattlePlan::HoldTheLine => BATTLE_PLAN_HOLD_THE_LINE_AUDIO,
            HostBattlePlan::SearchAndDestroy => BATTLE_PLAN_SEARCH_AND_DESTROY_AUDIO,
        }
    }

    /// Door OPENING residual for this plan.
    pub fn door_opening(self) -> HostBattlePlanDoor {
        match self {
            HostBattlePlan::Bombardment => HostBattlePlanDoor::Door1Opening,
            HostBattlePlan::HoldTheLine => HostBattlePlanDoor::Door2Opening,
            HostBattlePlan::SearchAndDestroy => HostBattlePlanDoor::Door3Opening,
        }
    }

    /// Door WAITING_TO_CLOSE residual for this plan (ACTIVE).
    pub fn door_waiting(self) -> HostBattlePlanDoor {
        match self {
            HostBattlePlan::Bombardment => HostBattlePlanDoor::Door1WaitingToClose,
            HostBattlePlan::HoldTheLine => HostBattlePlanDoor::Door2WaitingToClose,
            HostBattlePlan::SearchAndDestroy => HostBattlePlanDoor::Door3WaitingToClose,
        }
    }

    /// Door CLOSING residual for this plan (PACKING).
    pub fn door_closing(self) -> HostBattlePlanDoor {
        match self {
            HostBattlePlan::Bombardment => HostBattlePlanDoor::Door1Closing,
            HostBattlePlan::HoldTheLine => HostBattlePlanDoor::Door2Closing,
            HostBattlePlan::SearchAndDestroy => HostBattlePlanDoor::Door3Closing,
        }
    }

    /// Residual unpack audio for this plan.
    pub fn unpack_audio(self) -> &'static str {
        match self {
            HostBattlePlan::Bombardment => BATTLE_PLAN_BOMBARDMENT_UNPACK_AUDIO,
            HostBattlePlan::HoldTheLine => BATTLE_PLAN_HOLD_THE_LINE_UNPACK_AUDIO,
            HostBattlePlan::SearchAndDestroy => BATTLE_PLAN_SEARCH_AND_DESTROY_UNPACK_AUDIO,
        }
    }

    /// Residual pack audio for this plan.
    pub fn pack_audio(self) -> &'static str {
        match self {
            HostBattlePlan::Bombardment => BATTLE_PLAN_BOMBARDMENT_PACK_AUDIO,
            HostBattlePlan::HoldTheLine => BATTLE_PLAN_HOLD_THE_LINE_PACK_AUDIO,
            HostBattlePlan::SearchAndDestroy => BATTLE_PLAN_SEARCH_AND_DESTROY_PACK_AUDIO,
        }
    }

    /// Retail `BattlePlanUpdate` GameText initiation message label
    /// (`BattlePlanUpdate.cpp:533`, `:552`, `:571`).
    pub fn message_label(self) -> &'static str {
        match self {
            HostBattlePlan::Bombardment => BATTLE_PLAN_BOMBARDMENT_MESSAGE,
            HostBattlePlan::HoldTheLine => BATTLE_PLAN_HOLD_THE_LINE_MESSAGE,
            HostBattlePlan::SearchAndDestroy => BATTLE_PLAN_SEARCH_AND_DESTROY_MESSAGE,
        }
    }
}

#[inline]
fn contains_ascii_ci(haystack: &str, needle_lower: &str) -> bool {
    let h = haystack.as_bytes();
    let n = needle_lower.as_bytes();
    !n.is_empty()
        && h.len() >= n.len()
        && h.windows(n.len()).any(|w| w.eq_ignore_ascii_case(n))
}

/// Whether template is a residual USA Strategy Center building.
///
/// Fail-closed: name residual (not full BattlePlanUpdate module matrix).
pub fn is_strategy_center_template(template_name: &str) -> bool {
    // Fast zero-allocation prefilter: every strategy center name contains
    // "strategy" (case-insensitively) even before stripping punctuation.
    if !contains_ascii_ci(template_name, "strategy") {
        return false;
    }
    let n = alnum_lower(template_name);
    if n.is_empty() {
        return false;
    }
    if n.contains("weapon")
        || n.contains("projectile")
        || n.contains("debris")
        || n.contains("hulk")
        || n.contains("dead")
        || n.starts_with("upgrade")
        || n.contains("crate")
        || n.contains("commandset")
        || n.contains("gun")
    {
        return false;
    }
    n.contains("strategycenter")
}

fn alnum_lower(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

/// Whether residual unit can receive Strategy Center army battle-plan bonuses.
///
/// Retail BattlePlanUpdate ValidMemberKindOf / InvalidMemberKindOf residual:
/// - Valid: INFANTRY | CAN_ATTACK | VEHICLE
/// - Invalid: DOZER | STRUCTURE | AIRCRAFT | DRONE
/// Host residual also requires same-team + alive + not under construction.
pub fn is_legal_battle_plan_member(
    is_infantry: bool,
    is_vehicle: bool,
    can_attack: bool,
    is_structure: bool,
    is_aircraft: bool,
    is_dozer: bool,
    is_drone: bool,
    is_alive: bool,
    same_team: bool,
    under_construction: bool,
) -> bool {
    if !is_alive || !same_team || under_construction {
        return false;
    }
    if is_structure || is_aircraft || is_dozer || is_drone {
        return false;
    }
    // ValidMember residual: INFANTRY | CAN_ATTACK | VEHICLE
    is_infantry || is_vehicle || can_attack
}

/// C++ retail `ValidMemberKindOf = INFANTRY CAN_ATTACK VEHICLE`
/// (`FactionBuilding.ini` BattlePlanUpdate) as exact `KindOf.h` bits.
pub const BATTLE_PLAN_VALID_MEMBER_KINDOF_MASK: u128 =
    game_engine::common::system::kind_of::KindOfMask::INFANTRY.bits()
        | game_engine::common::system::kind_of::KindOfMask::CAN_ATTACK.bits()
        | game_engine::common::system::kind_of::KindOfMask::VEHICLE.bits();

/// C++ retail `InvalidMemberKindOf = DOZER STRUCTURE AIRCRAFT DRONE` as exact
/// `KindOf.h` bits.
pub const BATTLE_PLAN_INVALID_MEMBER_KINDOF_MASK: u128 =
    game_engine::common::system::kind_of::KindOfMask::DOZER.bits()
        | game_engine::common::system::kind_of::KindOfMask::STRUCTURE.bits()
        | game_engine::common::system::kind_of::KindOfMask::AIRCRAFT.bits()
        | game_engine::common::system::kind_of::KindOfMask::DRONE.bits();

/// C++ `paralyzeTroop` / battle-plan membership mask test
/// (`BattlePlanUpdate.cpp:696-705`): any valid bit and no invalid bit.
/// There is no alive, constructed, weapon-runtime, or range predicate here.
pub fn is_legal_battle_plan_member_cpp_mask(mask: u128) -> bool {
    (mask & BATTLE_PLAN_VALID_MEMBER_KINDOF_MASK) != 0
        && (mask & BATTLE_PLAN_INVALID_MEMBER_KINDOF_MASK) == 0
}

pub(super) fn neutral_battle_plan_bonuses() -> BattlePlanBonuses {
    BattlePlanBonuses {
        armor_scalar: 1.0,
        sight_range_scalar: 1.0,
        bombardment: 0,
        hold_the_line: 0,
        search_and_destroy: 0,
        valid_kind_of: BATTLE_PLAN_VALID_MEMBER_KINDOF_MASK,
        invalid_kind_of: BATTLE_PLAN_INVALID_MEMBER_KINDOF_MASK,
    }
}

impl HostBattlePlan {
    /// Player bonus delta for the selected retail battle plan.
    pub(crate) fn bonuses(self) -> BattlePlanBonuses {
        BattlePlanBonuses {
            armor_scalar: self.army_armor_damage_scalar(),
            sight_range_scalar: self.army_sight_range_scalar(),
            bombardment: i32::from(self == Self::Bombardment),
            hold_the_line: i32::from(self == Self::HoldTheLine),
            search_and_destroy: i32::from(self == Self::SearchAndDestroy),
            ..neutral_battle_plan_bonuses()
        }
    }
}
