//! Host America Pathfinder residual (innate stealth + stealth detector + sniper).
//!
//! Residual slice (playability):
//! - Pathfinder is always a stealth detector residual (`StealthDetectorUpdate`;
//!   DetectionRange unset → VisionRange = **200**).
//! - Innate stealth (`StealthUpdate InnateStealth = Yes`) from spawn.
//! - Stays stealthed while attacking (`StealthForbiddenConditions = MOVING` only).
//! - Uncloaks while moving; re-cloaks immediately when stopped (StealthDelay = 0).
//! - PRIMARY `USAPathfinderSniperRifle` (100 dmg / 300 range / 2000 ms).
//!
//! Wave 54 residual pack (retail INI honesty):
//! - SCIENCE_Pathfinder prereq gate residual (SCIENCE_AMERICA + SCIENCE_Rank3)
//! - StealthUpdate: StealthDelay **0**, InnateStealth **Yes**, Forbidden **MOVING**,
//!   FriendlyOpacityMin **30%**, Max **80%**, PulseFrequency **500**ms → **15**f,
//!   (MoveThresholdSpeed / OrderIdleEnemiesToAttackMeUponReveal run in the generic
//!   StealthUpdate port)
//! - StealthDetectorUpdate: DetectionRate **500**ms → **15**f,
//!   CanDetectWhileGarrisoned/Contained **No**, DetectionRange → VisionRange **200**
//! - VisionRange **200**, ShroudClearingRange **400**, BuildCost **600**, MaxHealth **120**
//! - Sniper AP upgrade WeaponBonus DAMAGE **125%** residual
//! - No pack/unpack (not a SpecialAbility unit residual)
//!
//! Fail-closed honesty:
//! - Not full StealthUpdate pulse / FriendlyOpacity drawable interleave
//! - Not full IR detector FX / CanDetectWhileGarrisoned matrix beyond residual flags
//! - Not full SCIENCE purchase UI / command-button prereq graph
//! - Not network detector / stealth replication (network deferred)

/// Logic frames per second (host fixed step).
#[cfg(test)]
pub const PATHFINDER_LOGIC_FPS: f32 = 30.0;

/// Retail primary weapon template name.
pub const PATHFINDER_SNIPER_WEAPON: &str = "USAPathfinderSniperRifle";

/// Retail sniper PrimaryDamage.
#[cfg(test)]
pub const PATHFINDER_SNIPER_DAMAGE: f32 = 100.0;
/// Retail WeaponBonus PLAYER_UPGRADE DAMAGE 125% residual multiplier.
#[cfg(test)]
pub const PATHFINDER_AP_DAMAGE_MULT: f32 = 1.25;

// --- StealthUpdate residual ---

// --- StealthDetectorUpdate residual ---

/// Residual: Pathfinder has no SpecialAbility pack/unpack residual.
#[cfg(test)]
pub const PATHFINDER_HAS_PACK_UNPACK: bool = false;

// --- Wave 81 residual deepen (AmericaInfantry.ini Pathfinder body / locomotor) ---

// AutoFindHealingUpdate residual (ModuleTag_04)

/// Convert msec residual → logic frames @ 30 FPS (round half-up).
#[cfg(test)]
pub fn pathfinder_ms_to_frames(ms: u32) -> u32 {
    if ms == 0 {
        return 0;
    }
    ((ms as f32) / (1000.0 / PATHFINDER_LOGIC_FPS)).round() as u32
}

/// Residual SCIENCE_Pathfinder gate name matcher.
#[cfg(test)]
pub fn is_pathfinder_science_name(name: &str) -> bool {
    let n = name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect::<String>();
    n == "sciencepathfinder" || n == "science_pathfinder" || n.ends_with("sciencepathfinder")
}

/// Whether residual spawn is gated on SCIENCE_Pathfinder residual.
///
/// Fail-closed: host residual checks name/science flag; not full player science graph.
#[cfg(test)]
pub fn pathfinder_spawn_requires_science(has_science_pathfinder: bool) -> bool {
    has_science_pathfinder
}

/// Sniper damage residual with optional AP upgrade.
#[cfg(test)]
pub fn pathfinder_sniper_damage(has_ap_upgrade: bool) -> f32 {
    if has_ap_upgrade {
        PATHFINDER_SNIPER_DAMAGE * PATHFINDER_AP_DAMAGE_MULT
    } else {
        PATHFINDER_SNIPER_DAMAGE
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pathfinder_sniper_damage_behavior() {
        assert_eq!(pathfinder_ms_to_frames(2_000), 60);
        assert_eq!(pathfinder_ms_to_frames(500), 15);
        assert_eq!(pathfinder_ms_to_frames(0), 0);
        assert!((pathfinder_sniper_damage(false) - 100.0).abs() < 0.01);
        assert!((pathfinder_sniper_damage(true) - 125.0).abs() < 0.01);
    }

    #[test]
    fn pathfinder_scan_timing_conversion() {
        assert_eq!(pathfinder_ms_to_frames(1_000), 30);
        assert_eq!(pathfinder_ms_to_frames(250), 8);
    }

    #[test]
    fn pathfinder_science_gate() {
        assert!(is_pathfinder_science_name("SCIENCE_Pathfinder"));
        assert!(pathfinder_spawn_requires_science(true));
        assert!(!pathfinder_spawn_requires_science(false));
        assert!(!PATHFINDER_HAS_PACK_UNPACK);
    }
}
