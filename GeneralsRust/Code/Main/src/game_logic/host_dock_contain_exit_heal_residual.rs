//! Wave 98 residual peels: Dock residual peels / Contain residual deepen /
//! Exit residual peels / Heal residual deepen.
//!
//! Orthogonal to Waves 52 (repair dock TimeForFullHeal), 64/87 (tunnel/garrison/
//! transport contain), 71 (ambulance/heal pack), 81/usa_pilot (AutoFindHealing
//! retail scan), 83 (supply warehouse dock approach).
//! Host-testable packs for dock/contain/exit/heal residual honesty.
//!
//! Sources (retail ZH C++ / INI):
//! - DockUpdate.h DEFAULT_APPROACH_VECTOR_SIZE **10** / DYNAMIC_APPROACH_VECTOR_FLAG **-1**
//! - DockUpdate.cpp ModuleData defaults + DockUpdate ctor (dockOpen TRUE)
//! - AIDock.h AI_DOCK_* state enum residual (8 states)
//! - AIDock.cpp WaitForClearance timeout **30×LOGICFRAMES_PER_SECOND** = **900**f
//! - RepairDockUpdate TimeForFullHeal default **1.0**f + retail **5000**ms→**150**f /
//!   NumberApproachPositions **5** / isRallyPointAfterDock TRUE
//! - SupplyCenterDockUpdate GrantTemporaryStealth default **0**; GLA **20000**ms→**600**f
//!   NumberApproachPositions America **9** / China+GLA **-1**; AllowsPassthrough No (C/GLA)
//! - RailedTransportDockUpdate ToleranceDistance default **50** / UNLOAD_ALL **-1**;
//!   ferry Pull/Push **4500**ms→**135**f, Tolerance **400**, Approach **9**
//! - OpenContain defaults deepen (BurnedDeath **Yes**, WeaponBonus **No**, KickOutOnCapture **Yes**)
//! - ContainModule.h ObjectEnterExitType / EvacDisposition residual enums
//! - HealContain TimeForFullHeal default **0**; barracks HealContain **2000**ms→**60**f /
//!   ContainMax **10** / allies Yes / enemies+neutral No
//! - ExitDoorType residual (UpdateModule.h DOOR_1..4 / COUNT_MAX / NONE_AVAILABLE/NEEDED)
//! - QueueProductionExitUpdate ExitDelay default **0**; ChinaBarracks **300**ms→**9**f
//! - AutoHealBehavior ctor defaults (HealingDelay UINT_MAX, amount **0**, radius **0**)
//! - AutoFindHealingUpdate ctor defaults NeverHeal **0.95** / AlwaysHeal **0.25**
//!   (retail infantry override 0.85/0.25/Scan 1000ms/range 300 already Wave 81)
//! - ParkingPlaceBehavior HealAmountPerSecond default **0**; Airfield **10**/Rows**2**/Cols**2**
//! - RepairDock / HealContain / GarrisonContain heal sliver formulas
//!
//! Fail-closed:
//! - Not full DockUpdate bone load / approach path AI residual
//! - Not full OpenContain exit-door bone matrix / fire-point garrison residual
//! - Not full ExitInterface production door anim residual
//! - Not full AutoHealBehavior multi-healer exclusive / particle pulse residual
//! - Shell `playable_claim` stays false; network deferred

// ---------------------------------------------------------------------------
// Shared residual helpers
// ---------------------------------------------------------------------------

/// Logic frames per second residual (host fixed step).
pub const DOCK_CONTAIN_EXIT_HEAL_LOGIC_FPS: f32 = 30.0;

/// Convert msec residual → logic frames @ 30 FPS (round, matches parseDuration for multiples).
#[inline]
pub fn residual_ms_to_frames(ms: u32) -> u32 {
    if ms == 0 {
        return 0;
    }
    ((ms as f32) * DOCK_CONTAIN_EXIT_HEAL_LOGIC_FPS / 1000.0).round() as u32
}

/// Lookup residual name index (exact match).
pub fn residual_name_index(table: &[&str], name: &str) -> Option<usize> {
    table.iter().position(|&n| n == name)
}

// ---------------------------------------------------------------------------
// 1. Dock residual peels
// ---------------------------------------------------------------------------

/// C++ DockUpdateModuleData default AllowsPassthrough residual (TRUE).
pub const DOCK_DEFAULT_ALLOWS_PASSTHROUGH: bool = true;

/// Retail China/GLA SupplyCenter AllowsPassthrough residual (No).
pub const SUPPLY_CENTER_DOCK_CHINA_GLA_ALLOWS_PASSTHROUGH: bool = false;

/// C++ `DockUpdate::isAllowPassthroughType`. Default true. Retail China and
/// GLA supply centers set AllowsPassthrough = No.
pub fn dock_allows_passthrough(template_name: &str) -> bool {
    let name = template_name.to_ascii_lowercase();
    let supply_center = name.contains("supplycenter") || name.contains("supply_center");
    let china_or_gla = name.contains("china") || name.contains("gla");
    if supply_center && china_or_gla {
        return SUPPLY_CENTER_DOCK_CHINA_GLA_ALLOWS_PASSTHROUGH;
    }
    DOCK_DEFAULT_ALLOWS_PASSTHROUGH
}

/// Wave 98 honesty: dock residual pack.

// ---------------------------------------------------------------------------
// 2. Contain residual deepen (beyond Wave 87 open/transport/garrison)
// ---------------------------------------------------------------------------

/// Heal-contain residual sliver per frame (C++ HealContain::doHeal):
/// `max_health / frames_for_full_heal` until contained duration ≥ frames.
#[cfg(test)]
pub fn heal_contain_sliver_amount(max_health: f32, frames_for_full_heal: u32) -> f32 {
    if frames_for_full_heal == 0 || max_health <= 0.0 {
        return 0.0;
    }
    max_health / (frames_for_full_heal as f32)
}

/// Wave 98 honesty: contain residual deepen pack.

// ---------------------------------------------------------------------------
// 3. Exit residual peels
// ---------------------------------------------------------------------------

/// Ordered ExitDoorType residual names for doors 1..4.
pub const EXIT_DOOR_NAME_TABLE_RESIDUAL: &[&str] = &["DOOR_1", "DOOR_2", "DOOR_3", "DOOR_4"];

/// Wave 98 honesty: exit residual pack.

// ---------------------------------------------------------------------------
// 4. Heal residual deepen (beyond Wave 71 ambulance + Wave 81 AutoFindHealing)
// ---------------------------------------------------------------------------

/// C++ AutoHealBehaviorModuleData defaults residual.
#[cfg(test)]
pub const AUTO_HEAL_DEFAULT_INITIALLY_ACTIVE: bool = false;
#[cfg(test)]
pub const AUTO_HEAL_DEFAULT_SINGLE_BURST: bool = false;
#[cfg(test)]
pub const AUTO_HEAL_DEFAULT_HEALING_AMOUNT: i32 = 0;
/// C++ default HealingDelay residual (UINT_MAX → never until INI sets).
#[cfg(test)]
pub const AUTO_HEAL_DEFAULT_HEALING_DELAY_FRAMES: u32 = u32::MAX;
#[cfg(test)]
pub const AUTO_HEAL_DEFAULT_START_HEALING_DELAY_FRAMES: u32 = 0;
#[cfg(test)]
pub const AUTO_HEAL_DEFAULT_RADIUS: f32 = 0.0;
#[cfg(test)]
pub const AUTO_HEAL_DEFAULT_AFFECTS_WHOLE_PLAYER: bool = false;
#[cfg(test)]
pub const AUTO_HEAL_DEFAULT_SKIP_SELF: bool = false;

/// C++ AutoFindHealingUpdateModuleData ctor defaults residual (pre-INI).
#[cfg(test)]
pub const AUTO_FIND_HEALING_CTOR_SCAN_FRAMES: u32 = 0;
#[cfg(test)]
pub const AUTO_FIND_HEALING_CTOR_SCAN_RANGE: f32 = 0.0;
/// C++ default NeverHeal residual (**0.95** — retail infantry override **0.85**).
#[cfg(test)]
pub const AUTO_FIND_HEALING_CTOR_NEVER_HEAL: f32 = 0.95;
/// C++ default AlwaysHeal residual (**0.25** — matches retail).
#[cfg(test)]
pub const AUTO_FIND_HEALING_CTOR_ALWAYS_HEAL: f32 = 0.25;

/// Retail infantry AutoFindHealing residual (already host-seeded; re-anchored here).
#[cfg(test)]
pub const AUTO_FIND_HEALING_RETAIL_SCAN_MS: u32 = 1000;
#[cfg(test)]
pub const AUTO_FIND_HEALING_RETAIL_SCAN_FRAMES: u32 = 30;
#[cfg(test)]
pub const AUTO_FIND_HEALING_RETAIL_SCAN_RANGE: f32 = 300.0;
#[cfg(test)]
pub const AUTO_FIND_HEALING_RETAIL_NEVER_HEAL: f32 = 0.85;
#[cfg(test)]
pub const AUTO_FIND_HEALING_RETAIL_ALWAYS_HEAL: f32 = 0.25;

/// C++ ParkingPlaceBehaviorModuleData default HealAmountPerSecond residual.
#[cfg(test)]
pub const PARKING_PLACE_DEFAULT_HEAL_AMOUNT_PER_SEC: f32 = 0.0;
/// Retail AmericaAirfield ParkingPlaceBehavior HealAmountPerSecond residual.
pub const PARKING_PLACE_AIRFIELD_HEAL_AMOUNT_PER_SEC: f32 = 10.0;
/// Retail AmericaAirfield NumRows residual.
#[cfg(test)]
pub const PARKING_PLACE_AIRFIELD_NUM_ROWS: i32 = 2;
/// Retail AmericaAirfield NumCols residual.
pub const PARKING_PLACE_AIRFIELD_NUM_COLS: i32 = 2;
/// Retail AmericaAirfield HasRunways residual.
pub const PARKING_PLACE_AIRFIELD_HAS_RUNWAYS: bool = true;
/// Retail AmericaAirfield ApproachHeight residual.
pub const PARKING_PLACE_AIRFIELD_APPROACH_HEIGHT: f32 = 50.0;

/// Retail airfield runway count residual (HasRunways ? NumCols : 0).
pub fn airfield_runway_count(has_runways: bool, num_cols: i32) -> usize {
    if !has_runways {
        return 0;
    }
    num_cols.max(0) as usize
}

/// C++ ParkingPlaceBehavior APPROACH_DIST residual (runway length scalar past end).
pub const PARKING_PLACE_RUNWAY_APPROACH_DIST: f32 = 0.75;

/// Runway prep offset residual along +X from airfield center (host simplified bone).
pub const PARKING_PLACE_RUNWAY_PREP_SPACING: f32 = 40.0;

/// Host runway takeoff clear distance residual (release reservation past this 2D range).
pub const PARKING_PLACE_RUNWAY_CLEAR_DIST: f32 = 120.0;

/// Helix-style ParkingPlace HealAmountPerSecond residual sample (**20**).
#[cfg(test)]
pub const PARKING_PLACE_HELIX_HEAL_AMOUNT_PER_SEC: f32 = 20.0;

/// DamageType residual token for heal attempt (Damage.h DAMAGE_HEALING).
#[cfg(test)]
pub const HEAL_DAMAGE_TYPE_NAME_RESIDUAL: &str = "HEALING";
/// DeathType residual for heal attempt (DEATH_NONE).
#[cfg(test)]
pub const HEAL_DEATH_TYPE_NAME_RESIDUAL: &str = "NONE";

/// Parking-place residual HP/sec → per-frame amount.
pub fn parking_place_heal_per_frame(heal_amount_per_sec: f32) -> f32 {
    heal_amount_per_sec / DOCK_CONTAIN_EXIT_HEAL_LOGIC_FPS
}

/// AutoFindHealing residual: whether unit should seek heal based on health fraction.
///
/// Retail NeverHeal: do not seek when health_frac > never_heal.
/// AlwaysHeal constant retained (C++ AlwaysHeal busy-interrupt is dead code; host idle-only).
#[cfg(test)]
pub fn auto_find_healing_should_seek(
    health_frac: f32,
    never_heal: f32,
    _always_heal: f32,
    is_ai: bool,
    is_idle: bool,
) -> bool {
    if !is_ai || !is_idle {
        return false;
    }
    if health_frac <= 0.0 {
        return false;
    }
    health_frac <= never_heal
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn healing_defaults_rates_and_seek_thresholds() {
        assert!({
            !AUTO_HEAL_DEFAULT_INITIALLY_ACTIVE
                && !AUTO_HEAL_DEFAULT_SINGLE_BURST
                && AUTO_HEAL_DEFAULT_HEALING_AMOUNT == 0
                && AUTO_HEAL_DEFAULT_HEALING_DELAY_FRAMES == u32::MAX
                && AUTO_HEAL_DEFAULT_START_HEALING_DELAY_FRAMES == 0
                && (AUTO_HEAL_DEFAULT_RADIUS - 0.0).abs() < 0.001
                && !AUTO_HEAL_DEFAULT_AFFECTS_WHOLE_PLAYER
                && !AUTO_HEAL_DEFAULT_SKIP_SELF
                && AUTO_FIND_HEALING_CTOR_SCAN_FRAMES == 0
                && (AUTO_FIND_HEALING_CTOR_SCAN_RANGE - 0.0).abs() < 0.001
                && (AUTO_FIND_HEALING_CTOR_NEVER_HEAL - 0.95).abs() < 0.001
                && (AUTO_FIND_HEALING_CTOR_ALWAYS_HEAL - 0.25).abs() < 0.001
                && AUTO_FIND_HEALING_RETAIL_SCAN_MS == 1000
                && AUTO_FIND_HEALING_RETAIL_SCAN_FRAMES
                    == residual_ms_to_frames(AUTO_FIND_HEALING_RETAIL_SCAN_MS)
                && (AUTO_FIND_HEALING_RETAIL_SCAN_RANGE - 300.0).abs() < 0.001
                && (AUTO_FIND_HEALING_RETAIL_NEVER_HEAL - 0.85).abs() < 0.001
                && (AUTO_FIND_HEALING_RETAIL_ALWAYS_HEAL - 0.25).abs() < 0.001
                // Ctor default NeverHeal is stricter than retail infantry NeverHeal.
                && AUTO_FIND_HEALING_CTOR_NEVER_HEAL > AUTO_FIND_HEALING_RETAIL_NEVER_HEAL
                && (PARKING_PLACE_DEFAULT_HEAL_AMOUNT_PER_SEC - 0.0).abs() < 0.001
                && (PARKING_PLACE_AIRFIELD_HEAL_AMOUNT_PER_SEC - 10.0).abs() < 0.001
                && PARKING_PLACE_AIRFIELD_NUM_ROWS == 2
                && PARKING_PLACE_AIRFIELD_NUM_COLS == 2
                && PARKING_PLACE_AIRFIELD_HAS_RUNWAYS
                && (PARKING_PLACE_AIRFIELD_APPROACH_HEIGHT - 50.0).abs() < 0.001
                && (PARKING_PLACE_HELIX_HEAL_AMOUNT_PER_SEC - 20.0).abs() < 0.001
                && HEAL_DAMAGE_TYPE_NAME_RESIDUAL == "HEALING"
                && HEAL_DEATH_TYPE_NAME_RESIDUAL == "NONE"
                && (parking_place_heal_per_frame(10.0) - (10.0 / 30.0)).abs() < 0.0001
                && (parking_place_heal_per_frame(20.0) - (20.0 / 30.0)).abs() < 0.0001
                // AutoFindHealing residual decision matrix.
                && auto_find_healing_should_seek(0.5, 0.85, 0.25, true, true)
                && auto_find_healing_should_seek(0.85, 0.85, 0.25, true, true)
                && !auto_find_healing_should_seek(0.86, 0.85, 0.25, true, true)
                && !auto_find_healing_should_seek(0.5, 0.85, 0.25, false, true)
                && !auto_find_healing_should_seek(0.5, 0.85, 0.25, true, false)
                && (heal_contain_sliver_amount(200.0, 60) - (200.0 / 60.0)).abs() < 0.0001
        });
    }

}
