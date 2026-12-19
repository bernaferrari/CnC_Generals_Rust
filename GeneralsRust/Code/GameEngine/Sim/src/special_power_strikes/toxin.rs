//! Anthrax toxin residual constants.
use super::types::*;
// --- Anthrax toxin residual (retail AnthraxBombPoisonFieldWeapon / LifetimeUpdate) ---

/// Retail `AnthraxBombPoisonFieldWeapon` PrimaryDamage.
pub const ANTHRAX_TOXIN_DAMAGE_PER_TICK: f32 = 40.0;
/// Retail `AnthraxBombPoisonFieldWeapon` PrimaryDamageRadius.
pub const ANTHRAX_TOXIN_RADIUS: f32 = 300.0;
/// Retail DelayBetweenShots = 500 ms → 15 frames @ 30 FPS.
pub const ANTHRAX_TOXIN_TICK_INTERVAL_FRAMES: u32 = 15;
/// Retail PoisonFieldAnthraxBomb LifetimeUpdate Min/MaxLifetime = 60000 ms @ 30 FPS.
pub const ANTHRAX_TOXIN_DURATION_FRAMES: u32 = 1800;
/// Residual ambient cue for the anthrax pool (`PoisonFieldAnthraxBomb.SoundAmbient`).
pub const ANTHRAX_TOXIN_AUDIO: &str = "AnthraxPoolAmbientLoop";
/// Retail `AnthraxBombPoisonFieldWeapon` FireFX residual.
pub const ANTHRAX_TOXIN_FIRE_FX: &str = "WeaponFX_LargePoisonFieldWeaponUpgraded";
/// Retail `AnthraxBombPoisonFieldWeapon` DeathType residual.
pub const ANTHRAX_TOXIN_DEATH_TYPE: &str = "POISONED_BETA";
/// Retail `AnthraxBombPoisonFieldWeapon` WeaponSpeed residual (dist/sec).
pub const ANTHRAX_TOXIN_WEAPON_SPEED: f32 = 600.0;
/// Retail AnthraxBombWeapon FireOCL residual.
pub const ANTHRAX_TOXIN_OCL: &str = "OCL_PoisonFieldAnthraxBomb";
/// Retail OCL_PoisonFieldAnthraxBomb CreateObject residual.
pub const ANTHRAX_TOXIN_OBJECT_NAME: &str = "PoisonFieldAnthraxBomb";
/// Retail OCL_PoisonFieldAnthraxGammaBomb CreateObject residual.
pub const ANTHRAX_TOXIN_OBJECT_NAME_GAMMA: &str = "PoisonFieldAnthraxGammaBomb";

/// Retail PoisonFieldAnthraxBomb MaxHealth residual.
pub const ANTHRAX_TOXIN_FIELD_MAX_HEALTH: f32 = 120.0;
/// Retail AnthraxBombWeapon impact blast residual name.
pub const ANTHRAX_BOMB_WEAPON_NAME: &str = "AnthraxBombWeapon";
/// Retail AnthraxBombWeapon PrimaryDamage residual (impact blast only).
pub const ANTHRAX_BOMB_IMPACT_DAMAGE: f32 = 200.0;
/// Retail AnthraxBombWeapon PrimaryDamageRadius residual.
pub const ANTHRAX_BOMB_IMPACT_RADIUS: f32 = 100.0;

/// C++ `AnthraxBombPoisonFieldWeapon` / LargePoisonField DeathType from template.
pub fn toxin_field_death_type_for_template(
    object_template: &str,
) -> HostDeathType {
    let t = object_template.to_ascii_lowercase();
    if t.contains("gamma") {
        HostDeathType::PoisonedGamma
    } else if t.contains("anthrax") || t.contains("upgraded") || t.contains("beta") {
        HostDeathType::PoisonedBeta
    } else {
        HostDeathType::Poisoned
    }
}

