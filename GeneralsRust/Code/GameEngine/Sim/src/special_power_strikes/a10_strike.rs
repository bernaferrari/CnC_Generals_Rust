//! A10 Thunderbolt science-tier residual constants and helpers.

pub use crate::a10_delivery::{
    A10_FORMATIONION_SIZE_L1, A10_FORMATIONION_SIZE_L2, A10_FORMATIONION_SIZE_L3,
    A10_OCL_TIER1, A10_OCL_TIER2, A10_OCL_TIER3, A10_SCIENCE_TIER1, A10_SCIENCE_TIER2,
    A10_SCIENCE_TIER3, A10StrikeScienceTier,
};

// --- A10 Thunderbolt special-power residual pack (Wave 72) ---

/// Retail SuperweaponA10ThunderboltMissileStrike ReloadTime residual (msec).
pub const A10_STRIKE_RELOAD_MS: u32 = 240_000;
/// Retail SpecialPower template residual name.
pub const A10_STRIKE_SPECIAL_POWER: &str = "SuperweaponA10ThunderboltMissileStrike";
/// Host residual aggregate max damage at epicenter (multi-missile residual path).
pub const A10_STRIKE_HOST_MAX_DAMAGE: f32 = 500.0;
/// Host residual outer damage radius for multi-missile residual path.
pub const A10_STRIKE_HOST_RADIUS: f32 = 100.0;
/// Host residual inner falloff radius.
pub const A10_STRIKE_HOST_INNER_RADIUS: f32 = 40.0;
/// A-10 flight/approach residual frames (shorter than full aircraft OCL).
pub const A10_STRIKE_IMPACT_DELAY_FRAMES: u32 = 60;
/// Retail A10ThunderboltMissileWeapon PrimaryDamage residual (per missile).
pub const A10_MISSILE_PRIMARY_DAMAGE: f32 = 200.0;
/// Retail A10ThunderboltMissileWeapon PrimaryDamageRadius residual.
pub const A10_MISSILE_PRIMARY_RADIUS: f32 = 50.0;
/// Retail A10ThunderboltVulcan PrimaryDamage residual.
pub const A10_VULCAN_PRIMARY_DAMAGE: f32 = 10.0;
/// Retail A10ThunderboltVulcan PrimaryDamageRadius residual.
pub const A10_VULCAN_PRIMARY_RADIUS: f32 = 4.0;
/// C++ has no consolidated A10 impact cue (per-missile FX_A10ThunderboltMissileExplosion).
pub const A10_STRIKE_IMPACT_AUDIO: &str = "";

// --- Wave 76: A10 science-tier FormationSize residual pack ---

/// Retail FormationSpacing residual (all tiers).
pub const A10_FORMATIONION_SPACING: f32 = 35.0;
/// Retail DeliveryDistance residual (all tiers).
pub const A10_DELIVERY_DISTANCE: f32 = 450.0;
/// Retail PreOpenDistance residual: SUPERWEAPON_A10ThunderboltMissileStrike1/2/3
/// do not set PreOpenDistance (defaults 0), so the inbound band expansion of
/// C++ isCloseEnoughToTarget is the identity here.
pub const A10_PRE_OPEN_DISTANCE: f32 = 0.0;
/// DropDelay 500ms → 15 frames @ 30 FPS.
pub const A10_DROP_DELAY_FRAMES: u32 = 15;
/// Retail VisibleNumBones residual (missile bones on A10).
pub const A10_VISIBLE_NUM_BONES: u32 = 6;
/// Retail VisibleItemsDroppedPerInterval residual.
pub const A10_VISIBLE_ITEMS_DROPPED_PER_INTERVAL: u32 = 2;
/// Retail DiveStartDistance residual.
pub const A10_DIVE_START_DISTANCE: f32 = 500.0;
/// Retail DiveEndDistance residual.
pub const A10_DIVE_END_DISTANCE: f32 = 300.0;
/// Retail DeliveryDecal Texture residual.
pub const A10_DELIVERY_DECAL_TEXTURE: &str = "SCCA10Strike_USA";
/// Retail DeliveryDecal Color residual (R:255 G:156 B:0 A:255).
pub const A10_DELIVERY_DECAL_COLOR: (u8, u8, u8, u8) = (255, 156, 0, 255);
/// Retail DeliveryDecalRadius residual (matches RadiusCursor).
pub const A10_DELIVERY_DECAL_RADIUS: f32 = 50.0;
/// Retail Transport residual.
pub const A10_TRANSPORT: &str = "AmericaJetA10Thunderbolt";
/// Retail VisiblePayloadTemplateName residual.
pub const A10_PAYLOAD_TEMPLATE: &str = "A10ThunderboltMissile";
/// Retail VisiblePayloadWeaponTemplate residual.
pub const A10_PAYLOAD_WEAPON: &str = "A10ThunderboltMissileWeapon";
