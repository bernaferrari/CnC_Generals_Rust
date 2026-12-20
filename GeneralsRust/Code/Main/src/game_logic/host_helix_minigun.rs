//! Host China Helix PRIMARY minigun residual (HelixMinigunWeapon).
//!
//! Residual slice (playability):
//! - `ChinaVehicleHelix` / general variants spawn with PRIMARY
//!   `HelixMinigunWeapon`: PrimaryDamage **6** / radius **0** (intended-only),
//!   range **115**, Delay **100**ms → 3 frames.
//! - AntiAirborneInfantry residual honesty (`can_target_air = true` for
//!   airborne infantry residual; AntiAirborneVehicle = No).
//! - Minigun remains PRIMARY even when gattling/propaganda/bunker addons install
//!   (retail keeps HelixMinigun always — portable gattling is separate residual).
//!
//! Wave 63 residual pack (retail INI honesty):
//! - Weapon residual: PrimaryDamage **6**, radius **0**, AttackRange **115**,
//!   Delay **100**ms → **3**f, DamageType **COMANCHE_VULCAN**, DeathType **NORMAL**,
//!   ClipSize **0**, ClipReload **0**, FireFX **WeaponFX_Comanche20mmCannonFire**,
//!   AntiAirborneVehicle **No** / AntiAirborneInfantry **Yes**.
//! - Body residual: MaxHealth **300**, Vision **200**, Shroud **600**,
//!   BuildCost **1500**, BuildTime **20**s → **600**f.
//!
//! Fail-closed honesty:
//! - Not full ChinookAIUpdate rotor wash / AutoAcquire idle matrix beyond host AI
//! - Not full COMANCHE_VULCAN damage-type Stinger-site soldier-preserve matrix
//! - Not full Helix gattling addon dual-stream simultaneous fire matrix
//! - Not network Helix minigun replication (network deferred)

/// Logic frames per second (host fixed step).
#[cfg(test)]
pub const HELIX_LOGIC_FPS: f32 = 30.0;

/// Retail HelixMinigunWeapon template name.
pub const HELIX_MINIGUN_WEAPON: &str = "HelixMinigunWeapon";

/// Retail HelixMinigunWeapon PrimaryDamage.
pub const HELIX_MINIGUN_DAMAGE: f32 = 6.0;
/// Retail AttackRange.
pub const HELIX_MINIGUN_RANGE: f32 = 115.0;

// --- Body residual (ChinaVehicleHelix) ---

/// Convert msec residual → logic frames @ 30 FPS (round half-up).
#[cfg(test)]
pub fn helix_ms_to_frames(ms: u32) -> u32 {
    if ms == 0 {
        return 0;
    }
    ((ms as f32) * HELIX_LOGIC_FPS / 1000.0).round() as u32
}

/// Reload time seconds residual for delay frames @ 30 FPS.
pub fn delay_frames_to_reload_secs(delay_frames: u32) -> f32 {
    (delay_frames.max(1) as f32) / 30.0
}

/// Legal residual minigun target.
#[cfg(test)]
pub fn is_legal_helix_minigun_target(
    is_alive: bool,
    is_self: bool,
    under_construction: bool,
    is_combat_kind: bool,
) -> bool {
    is_alive && !is_self && !under_construction && is_combat_kind
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legal_target_gate() {
        assert!(is_legal_helix_minigun_target(true, false, false, true));
        assert!(!is_legal_helix_minigun_target(false, false, false, true));
        assert!(!is_legal_helix_minigun_target(true, true, false, true));
        assert!(!is_legal_helix_minigun_target(true, false, true, true));
        assert!(!is_legal_helix_minigun_target(true, false, false, false));
    }

    #[test]
    fn helix_ms_to_frames_conversion() {
        assert_eq!(helix_ms_to_frames(100), 3);
        assert_eq!(helix_ms_to_frames(0), 0);
    }
}
