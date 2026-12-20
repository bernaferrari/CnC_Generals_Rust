use super::*;

// --- TurretAI idle mood-target residual (friend_checkForIdleMoodTarget) ---

/// C++ `AttitudeType` residual for AI mood matrix (AI.h).
///
/// Strategy Center host residual stores this on the object for TurretAI
/// `getMoodMatrixActionAdjustment(MM_Action_Idle)` gates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[repr(i8)]
pub enum HostAiAttitude {
    /// AI_SLEEP = -2 — idle mood-target blocked (MAA_Affect_Range_IgnoreAll).
    Sleep = -2,
    /// AI_PASSIVE = -1 — idle mood-target only via last-damage retaliate
    /// (MAA_Affect_Range_WaitForAttack).
    Passive = -1,
    /// AI_NORMAL = 0 — free idle mood-target residual.
    #[default]
    Normal = 0,
    /// AI_ALERT = 1 — free acquire (host residual same as Normal for SC gun).
    Alert = 1,
    /// AI_AGGRESSIVE = 2 — free acquire (host residual same as Normal for SC gun).
    Aggressive = 2,
}

impl HostAiAttitude {
    /// Parse residual attitude from C++ AttitudeType ordinals (-2..=2).
    /// Fail-closed: unknown → Normal.
    pub fn from_i8(v: i8) -> Self {
        match v {
            -2 => HostAiAttitude::Sleep,
            -1 => HostAiAttitude::Passive,
            1 => HostAiAttitude::Alert,
            2 => HostAiAttitude::Aggressive,
            _ => HostAiAttitude::Normal,
        }
    }

    pub fn as_i8(self) -> i8 {
        self as i8
    }

    /// C++ `getMoodMatrixActionAdjustment(MM_Action_Idle)` residual flags.
    ///
    /// Returns (allow_free_acquire, wait_for_attack_only):
    /// - Sleep → free=false (IgnoreAll)
    /// - Passive → free=false, wait_for_attack=true
    /// - Normal/Alert/Aggressive → free=true
    pub fn idle_mood_acquire_mode(self) -> (bool, bool) {
        match self {
            HostAiAttitude::Sleep => (false, false),
            HostAiAttitude::Passive => (false, true),
            HostAiAttitude::Normal | HostAiAttitude::Alert | HostAiAttitude::Aggressive => {
                (true, false)
            }
        }
    }

    /// Whether idle mood matrix blocks all auto-acquire (MAA_Affect_Range_IgnoreAll).
    pub fn idle_mood_ignore_all(self) -> bool {
        matches!(self, HostAiAttitude::Sleep)
    }

    /// Whether idle mood matrix is WaitForAttack-only (Passive retaliate).
    pub fn idle_mood_wait_for_attack(self) -> bool {
        matches!(self, HostAiAttitude::Passive)
    }
}

/// C++ MAA_Affect_Range_IgnoreAll residual bit honesty (for presentation/debug).
pub const MAA_AFFECT_RANGE_IGNORE_ALL: u32 = 0x0000_0010;
/// C++ MAA_Affect_Range_WaitForAttack residual bit honesty.
pub const MAA_AFFECT_RANGE_WAIT_FOR_ATTACK: u32 = 0x0000_0020;
/// C++ MAA_Action_Ok residual bit honesty.
pub const MAA_ACTION_OK: u32 = 0x0000_0001;

/// C++ `getMoodMatrixActionAdjustment(MM_Action_Idle)` residual for AI controllers.
///
/// Host residual of AIUpdate.cpp Idle switch:
/// - Sleep → Ok | IgnoreAll
/// - Passive → Ok | WaitForAttack
/// - Normal → Ok
/// - Alert → Ok | Alert (host SC treats as free acquire)
/// - Aggressive → Ok | Aggressive (host SC treats as free acquire)
pub fn strategy_center_idle_mood_adjustment(attitude: HostAiAttitude) -> u32 {
    match attitude {
        HostAiAttitude::Sleep => MAA_ACTION_OK | MAA_AFFECT_RANGE_IGNORE_ALL,
        HostAiAttitude::Passive => MAA_ACTION_OK | MAA_AFFECT_RANGE_WAIT_FOR_ATTACK,
        HostAiAttitude::Normal => MAA_ACTION_OK,
        HostAiAttitude::Alert => MAA_ACTION_OK | 0x0000_0040, // MAA_Affect_Range_Alert
        HostAiAttitude::Aggressive => MAA_ACTION_OK | 0x0000_0080, // Aggressive
    }
}

/// Whether idle mood-target residual may acquire an enemy.
///
/// C++ TurretAI::friend_checkForIdleMoodTarget residual gates:
/// - Bombardment ACTIVE turret idle (not attacking / no forced target busy)
/// - Mood matrix does not IgnoreAll (Sleep blocks)
/// - Passive only when WaitForAttack last-damage source is present (caller)
/// - Enemy legal + in StrategyCenterGun range band
pub fn strategy_center_mood_target_eligible(
    bombardment_active: bool,
    is_alive: bool,
    is_busy: bool,
    has_mood_target: bool,
) -> bool {
    strategy_center_mood_target_eligible_with_attitude(
        bombardment_active,
        is_alive,
        is_busy,
        has_mood_target,
        HostAiAttitude::Normal,
        true, // free acquire path (not wait-for-attack gated)
    )
}

/// Mood-target eligibility with C++ AttitudeType residual matrix.
///
/// `passive_has_last_damage_source`: for Passive, C++ getNextMoodTarget returns
/// only the last damage source — host residual requires that source is present
/// and was already validated legal by the caller when true.
pub fn strategy_center_mood_target_eligible_with_attitude(
    bombardment_active: bool,
    is_alive: bool,
    is_busy: bool,
    has_mood_target: bool,
    attitude: HostAiAttitude,
    passive_has_last_damage_source: bool,
) -> bool {
    if !bombardment_active || !is_alive || is_busy || has_mood_target {
        return false;
    }
    let (free, wait_for_attack) = attitude.idle_mood_acquire_mode();
    if free {
        return true;
    }
    // Sleep: IgnoreAll → no acquire.
    // Passive: WaitForAttack → only if last damage source residual exists.
    wait_for_attack && passive_has_last_damage_source
}

/// Whether a residual enemy is legal for idle mood-target residual.
///
/// Uses weapon range band only (legacy host residual). Prefer
/// `strategy_center_mood_target_enemy_legal_with_vision` for Partition vision.
pub fn strategy_center_mood_target_enemy_legal(
    enemy_alive: bool,
    same_team: bool,
    is_neutral: bool,
    under_construction: bool,
    is_air: bool,
    distance: f32,
) -> bool {
    strategy_center_mood_target_enemy_legal_with_vision(
        enemy_alive,
        same_team,
        is_neutral,
        under_construction,
        is_air,
        distance,
        f32::MAX, // no vision gate (legacy)
    )
}

/// Retail AmericaStrategyCenter VisionRange residual.
pub const STRATEGY_CENTER_BASE_VISION_RANGE: f32 = 400.0;

/// Effective mood-target vision residual (Partition getNextMoodTarget filter).
///
/// C++ AI vision uses object VisionRange; Strategy Center SearchAndDestroy
/// BattlePlan multiplies sight by `STRATEGY_CENTER_SEARCH_AND_DESTROY_SIGHT_SCALAR`
/// (**2.0**). Weapon range band remains separate for fire legality.
pub fn strategy_center_mood_vision_range(search_and_destroy_active: bool) -> f32 {
    if search_and_destroy_active {
        STRATEGY_CENTER_BASE_VISION_RANGE * STRATEGY_CENTER_SEARCH_AND_DESTROY_SIGHT_SCALAR
    } else {
        STRATEGY_CENTER_BASE_VISION_RANGE
    }
}

/// C++ `BattlePlanUpdate::setBattlePlan(PLANSTATUS_SEARCHANDDESTROY)`
/// (`BattlePlanUpdate.cpp:804-810`) multiplies the Strategy Center's own
/// vision + shroud-clearing ranges by
/// `StrategyCenterSearchAndDestroySightRangeScalar` (retail **2.0**).
/// Scalar `1.0` is a no-op, matching the C++ `!= 1.0f` gate.
pub fn apply_strategy_center_search_and_destroy_sight(
    vision_range: f32,
    shroud_clearing_range: f32,
) -> (f32, f32) {
    scale_strategy_center_search_and_destroy_sight(
        vision_range,
        shroud_clearing_range,
        STRATEGY_CENTER_SEARCH_AND_DESTROY_SIGHT_SCALAR,
        false,
    )
}

/// C++ removal (`BattlePlanUpdate.cpp:745-749`) divides both ranges by the
/// same building sight scalar so fog returns to the authored 400.
pub fn remove_strategy_center_search_and_destroy_sight(
    vision_range: f32,
    shroud_clearing_range: f32,
) -> (f32, f32) {
    scale_strategy_center_search_and_destroy_sight(
        vision_range,
        shroud_clearing_range,
        STRATEGY_CENTER_SEARCH_AND_DESTROY_SIGHT_SCALAR,
        true,
    )
}

pub(super) fn scale_strategy_center_search_and_destroy_sight(
    vision_range: f32,
    shroud_clearing_range: f32,
    scalar: f32,
    invert: bool,
) -> (f32, f32) {
    if (scalar - 1.0).abs() < f32::EPSILON {
        return (vision_range, shroud_clearing_range);
    }
    if invert {
        if scalar.abs() < f32::EPSILON {
            return (vision_range, shroud_clearing_range);
        }
        (vision_range / scalar, shroud_clearing_range / scalar)
    } else {
        (vision_range * scalar, shroud_clearing_range * scalar)
    }
}

/// Whether distance is within residual mood vision range (Partition vision filter).
pub fn strategy_center_mood_target_in_vision(distance: f32, vision_range: f32) -> bool {
    vision_range > 0.0 && distance <= vision_range + f32::EPSILON
}

/// Mood-target enemy legal with Partition vision residual + weapon range band.
///
/// C++ path: getNextMoodTarget filters by vision; TurretAI then aims if legal.
/// Host residual requires:
/// - basic legality (alive, enemy, ground, not UC)
/// - within vision residual (`vision_range`)
/// - within StrategyCenterGun range band (min **100** / max **400**)
pub fn strategy_center_mood_target_enemy_legal_with_vision(
    enemy_alive: bool,
    same_team: bool,
    is_neutral: bool,
    under_construction: bool,
    is_air: bool,
    distance: f32,
    vision_range: f32,
) -> bool {
    enemy_alive
        && !same_team
        && !is_neutral
        && !under_construction
        && !is_air
        && strategy_center_mood_target_in_vision(distance, vision_range)
        && strategy_center_gun_in_range(distance)
}

/// Whether a mood-set residual target should be cleared (out of range / dead).
///
/// C++ AIM state: mood-set target nuked when `nothingInRange` and not primary goal.
pub fn strategy_center_mood_target_should_clear(
    target_was_set_by_mood: bool,
    target_alive: bool,
    in_weapon_range: bool,
) -> bool {
    target_was_set_by_mood && (!target_alive || !in_weapon_range)
}

/// Whether a mood-set residual target should clear under vision+weapon residual.
///
/// Clears when dead, out of weapon band, or outside vision residual.
pub fn strategy_center_mood_target_should_clear_with_vision(
    target_was_set_by_mood: bool,
    target_alive: bool,
    in_weapon_range: bool,
    in_vision: bool,
) -> bool {
    target_was_set_by_mood && (!target_alive || !in_weapon_range || !in_vision)
}
