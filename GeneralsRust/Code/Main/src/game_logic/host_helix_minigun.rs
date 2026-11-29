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
pub const HELIX_LOGIC_FPS: f32 = 30.0;

/// Retail HelixMinigunWeapon template name.
pub const HELIX_MINIGUN_WEAPON: &str = "HelixMinigunWeapon";

/// Retail HelixMinigunWeapon PrimaryDamage.
pub const HELIX_MINIGUN_DAMAGE: f32 = 6.0;
/// Retail PrimaryDamageRadius residual (0 = intended-only).
pub const HELIX_MINIGUN_PRIMARY_RADIUS: f32 = 0.0;
/// Retail AttackRange.
pub const HELIX_MINIGUN_RANGE: f32 = 115.0;
/// Retail DelayBetweenShots residual (msec).
pub const HELIX_MINIGUN_DELAY_MS: u32 = 100;
/// Retail DelayBetweenShots 100ms → 3 frames @ 30 FPS.
pub const HELIX_MINIGUN_DELAY_FRAMES: u32 = 3;
/// Retail DamageType residual.
pub const HELIX_MINIGUN_DAMAGE_TYPE: &str = "COMANCHE_VULCAN";
/// Retail DeathType residual.
pub const HELIX_MINIGUN_DEATH_TYPE: &str = "NORMAL";
/// Retail ClipSize residual (0 == infinite).
pub const HELIX_MINIGUN_CLIP_SIZE: u32 = 0;
/// Retail ClipReloadTime residual (msec).
pub const HELIX_MINIGUN_CLIP_RELOAD_MS: u32 = 0;
/// Retail FireFX residual.
pub const HELIX_MINIGUN_FIRE_FX: &str = "WeaponFX_Comanche20mmCannonFire";
/// Retail AntiAirborneVehicle residual.
pub const HELIX_MINIGUN_ANTI_AIRBORNE_VEHICLE: bool = false;
/// Retail AntiAirborneInfantry residual.
pub const HELIX_MINIGUN_ANTI_AIRBORNE_INFANTRY: bool = true;
/// Residual fire audio.
pub const HELIX_MINIGUN_FIRE_AUDIO: &str = "HelixWeaponMachineGun";

// --- Body residual (ChinaVehicleHelix) ---

/// Retail MaxHealth residual.
pub const HELIX_MAX_HEALTH: f32 = 300.0;
/// Retail VisionRange residual.
pub const HELIX_VISION_RANGE: f32 = 200.0;
/// Retail ShroudClearingRange residual.
pub const HELIX_SHROUD_CLEARING_RANGE: f32 = 600.0;
/// Retail BuildCost residual.
pub const HELIX_BUILD_COST: u32 = 1_500;
/// Retail BuildTime residual (seconds).
pub const HELIX_BUILD_TIME_SEC: f32 = 20.0;
/// Retail BuildTime → frames @ 30 FPS.
pub const HELIX_BUILD_TIME_FRAMES: u32 = 600;

/// Convert msec residual → logic frames @ 30 FPS (round half-up).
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
