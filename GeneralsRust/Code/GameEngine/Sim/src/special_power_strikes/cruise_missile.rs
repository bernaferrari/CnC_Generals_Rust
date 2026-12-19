//! CruiseMissile / MOAB / DaisyCutter residual constants.
// --- Cruise Missile residual (retail SupW_CruiseMissile / MOABDetonationWeapon) ---

/// Retail `MOABDetonationWeapon` PrimaryDamage (CruiseMissile FireWeaponWhenDead).
pub const CRUISE_MISSILE_DAMAGE: f32 = 2000.0;
/// Retail `MOABDetonationWeapon` PrimaryDamageRadius.
pub const CRUISE_MISSILE_RADIUS: f32 = 150.0;
/// Residual inner full-damage radius (host falloff; retail MOAB is flat primary).
pub const CRUISE_MISSILE_FALLOFF_INNER: f32 = 90.0;
/// Residual loft/approach frames before impact damage applies
/// (fail-closed vs full NeutronMissileUpdate DistanceToTravelBeforeTurning /
/// SpecialSpeedTime / HeightDieUpdate / MissileLauncherBuildingUpdate doors).
pub const CRUISE_MISSILE_IMPACT_DELAY_FRAMES: u32 = 180;

// --- MOABFlameWeapon secondary residual (MOABGas SlowDeath MIDPOINT / tree-ignite) ---

/// Retail `MOABFlameWeapon` PrimaryDamage (spot of flame to light trees).
pub const MOAB_FLAME_DAMAGE: f32 = 5.0;
/// Retail `MOABFlameWeapon` PrimaryDamageRadius.
pub const MOAB_FLAME_RADIUS: f32 = 100.0;
/// Retail CruiseMissileWeapon ProjectileObject residual.
pub const CRUISE_MISSILE_PROJECTILE_OBJECT: &str = "CruiseMissile";
/// Retail FireWeaponWhenDead DeathWeapon residual.
pub const CRUISE_MISSILE_DEATH_WEAPON: &str = "MOABDetonationWeapon";
/// Retail MOABDetonationWeapon FireFX residual.
pub const CRUISE_MISSILE_MOAB_FIRE_FX: &str = "WeaponFX_MOAB_Blast";
/// Retail NeutronMissileUpdate DistanceToTravelBeforeTurning residual.
pub const CRUISE_MISSILE_DISTANCE_BEFORE_TURNING: f32 = 200.0;
/// SpecialSpeedTime frames residual (ceil 1500*30/1000 = 45).
pub const CRUISE_MISSILE_SPECIAL_SPEED_TIME_FRAMES: u32 = 45;
/// HeightDie InitialDelay frames residual (1000 ms → 30).
pub const CRUISE_MISSILE_HEIGHT_DIE_INITIAL_DELAY_FRAMES: u32 = 30;
/// DoorOpenTime frames residual (8000 ms → 240).
pub const CRUISE_MISSILE_DOOR_OPEN_TIME_FRAMES: u32 = 240;
/// DoorWaitOpenTime frames residual (2000 ms → 60).
pub const CRUISE_MISSILE_DOOR_WAIT_OPEN_TIME_FRAMES: u32 = 60;
/// Retail SupW_CruiseMissile ReloadTime residual (msec).
pub const CRUISE_MISSILE_RELOAD_MS: u32 = 120000;
/// Retail SupW_CruiseMissile InitiateSound residual.
pub const CRUISE_MISSILE_INITIATE_SOUND: &str = "AirRaidSiren";
/// Retail SupW_CruiseMissile InitiateAtLocationSound residual (Wave 77 audio name table).
pub const CRUISE_MISSILE_INITIATE_AT_LOCATION_SOUND: &str = "AirRaidSiren";
/// Retail MOABDetonationWeapon ShockWaveAmount residual.
pub const MOAB_SHOCKWAVE_AMOUNT: f32 = 250.0;
/// Retail MOABDetonationWeapon ShockWaveRadius residual.
pub const MOAB_SHOCKWAVE_RADIUS: f32 = 200.0;
/// Retail MOABDetonationWeapon ShockWaveTaperOff residual.
pub const MOAB_SHOCKWAVE_TAPER_OFF: f32 = 0.33;
/// Host residual loft composition: SpecialSpeedTime + HeightDie InitialDelay
/// (door times deferred; impact delay stays CRUISE_MISSILE_IMPACT_DELAY_FRAMES).
pub const CRUISE_MISSILE_LOFT_COMPOSITE_FRAMES: u32 =
    CRUISE_MISSILE_SPECIAL_SPEED_TIME_FRAMES + CRUISE_MISSILE_HEIGHT_DIE_INITIAL_DELAY_FRAMES;

// --- DaisyCutter special-power residual pack (Wave 72, SpecialPower.ini + Weapon.ini) ---

/// Retail SuperweaponDaisyCutter / SuperweaponMOAB ReloadTime residual (msec).
pub const DAISY_CUTTER_RELOAD_MS: u32 = 360_000;
/// Retail SuperweaponDaisyCutter RadiusCursorRadius residual (shared by MOAB).
pub const DAISY_CUTTER_RADIUS_CURSOR: f32 = 170.0;
/// Retail DaisyCutterDetonationWeapon PrimaryDamage residual.
pub const DAISY_CUTTER_PRIMARY_DAMAGE: f32 = 2000.0;
/// Retail DaisyCutterDetonationWeapon PrimaryDamageRadius residual.
pub const DAISY_CUTTER_PRIMARY_RADIUS: f32 = 100.0;
/// Host residual outer damage radius (RadiusCursorRadius residual for falloff).
pub const DAISY_CUTTER_OUTER_RADIUS: f32 = 170.0;
/// FuelAirBombPower residual impact delay frames (3.0s @ 30 FPS).
pub const DAISY_CUTTER_IMPACT_DELAY_FRAMES: u32 = 90;
/// Retail DaisyCutterDetonationWeapon residual name.
pub const DAISY_CUTTER_WEAPON_NAME: &str = "DaisyCutterDetonationWeapon";

