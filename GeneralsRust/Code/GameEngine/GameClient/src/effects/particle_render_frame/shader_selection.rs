//! Field-shader preset selection and blend/geometry compatibility guards.

use super::*;

#[derive(Clone, Copy)]
pub(super) struct SpriteClassification {
    pub(super) field: FieldShader,
    pub(super) is_impact_grit: bool,
    pub(super) fragment: Option<generals_sim::material::Material>,
    pub(super) heated: bool,
    pub(super) is_impact_dust: bool,
}

impl SpriteClassification {
    const fn classic() -> Self {
        Self {
            field: FieldShader::Classic,
            is_impact_grit: false,
            fragment: None,
            heated: false,
            is_impact_dust: false,
        }
    }

    const fn field(field: FieldShader) -> Self {
        Self {
            field,
            is_impact_grit: false,
            fragment: None,
            heated: false,
            is_impact_dust: false,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TexKey {
    ExExplo03,
    ExCloud01,
    ExCloud02,
    ExPuddle,
    ExSmokePuff,
    ExDrtExp01,
    ExDirtDebris,
    ExDebrisContact,
    ExShockWav,
    ExFireball03,
    ExFire01,
    ExWave01,
    ExWater04,
    ExSmokNew1,
    ExSmokNew2,
    ExSmokePuf07,
    ExSateliteHack1,
    ExThunderRadar,
    ExThunderWave,
    ExDots,
    ExRedSmokePuff,
    Other,
}

#[inline]
fn classify_texture(tex: &str) -> TexKey {
    match tex.len() {
        10 if tex.eq_ignore_ascii_case("EXDots.tga") => TexKey::ExDots,
        12 => {
            if tex.eq_ignore_ascii_case("EXFire01.tga") {
                TexKey::ExFire01
            } else if tex.eq_ignore_ascii_case("EXPuddle.tga") {
                TexKey::ExPuddle
            } else if tex.eq_ignore_ascii_case("EXWave01.tga") {
                TexKey::ExWave01
            } else {
                TexKey::Other
            }
        }
        13 => {
            if tex.eq_ignore_ascii_case("EXCloud01.tga") {
                TexKey::ExCloud01
            } else if tex.eq_ignore_ascii_case("EXexplo03.tga") {
                TexKey::ExExplo03
            } else if tex.eq_ignore_ascii_case("EXCloud02.tga") {
                TexKey::ExCloud02
            } else if tex.eq_ignore_ascii_case("EXWater04.tga") {
                TexKey::ExWater04
            } else {
                TexKey::Other
            }
        }
        14 => {
            if tex.eq_ignore_ascii_case("EXDrtExp01.tga") {
                TexKey::ExDrtExp01
            } else if tex.eq_ignore_ascii_case("EXSmokNew1.tga") {
                TexKey::ExSmokNew1
            } else if tex.eq_ignore_ascii_case("EXShockWav.tga") {
                TexKey::ExShockWav
            } else if tex.eq_ignore_ascii_case("EXSmokNew2.tga") {
                TexKey::ExSmokNew2
            } else {
                TexKey::Other
            }
        }
        15 if tex.eq_ignore_ascii_case("EXSmokePuff.tga") => TexKey::ExSmokePuff,
        16 => {
            if tex.eq_ignore_ascii_case("EXSmokePuf07.tga") {
                TexKey::ExSmokePuf07
            } else if tex.eq_ignore_ascii_case("EXFireball03.tga") {
                TexKey::ExFireball03
            } else if tex.eq_ignore_ascii_case("EXDirtDebris.tga") {
                TexKey::ExDirtDebris
            } else if tex.eq_ignore_ascii_case("EXSnowChunks.tga") {
                TexKey::ExDebrisContact
            } else {
                TexKey::Other
            }
        }
        17 if tex.eq_ignore_ascii_case("EXthunderWave.tga") => TexKey::ExThunderWave,
        18 => {
            if tex.eq_ignore_ascii_case("EXthunderRadar.tga") {
                TexKey::ExThunderRadar
            } else if tex.eq_ignore_ascii_case("EXRedSmokePuff.tga") {
                TexKey::ExRedSmokePuff
            } else {
                TexKey::Other
            }
        }
        19 => {
            if tex.eq_ignore_ascii_case("EXSateliteHack1.tga") {
                TexKey::ExSateliteHack1
            } else if tex.eq_ignore_ascii_case("EXDirtDebrisBig.tga") {
                TexKey::ExDebrisContact
            } else {
                TexKey::Other
            }
        }
        20 if tex.eq_ignore_ascii_case("EXDirtDebrisSnow.tga") => TexKey::ExDebrisContact,
        21 if tex.eq_ignore_ascii_case("EXSmallDirtDebris.tga") => TexKey::ExDebrisContact,
        23 if tex.eq_ignore_ascii_case("EXDirtDebrisBigSnow.tga") => TexKey::ExDebrisContact,
        _ => TexKey::Other,
    }
}

#[inline]
fn is_explo03_fireball(name: &str) -> bool {
    match name.len() {
        8 => name.eq_ignore_ascii_case("MOABRing"),
        16 => name.eq_ignore_ascii_case("NukeMushroomRing"),
        17 => name.eq_ignore_ascii_case("MOABExplosionArms"),
        19 => name.eq_ignore_ascii_case("NukeGLAMushroomRing"),
        21 => {
            name.eq_ignore_ascii_case("NukeMushroomExplosion")
                || name.eq_ignore_ascii_case("NukeMushroomRingSmall")
        }
        22 => name.eq_ignore_ascii_case("NukeCannonMushroomRing"),
        24 => {
            name.eq_ignore_ascii_case("NukeGLAMushroomExplosion")
                || name.eq_ignore_ascii_case("NukeBaikonurMushroomRing")
                || name.eq_ignore_ascii_case("NeutronMushroomExplosion")
        }
        27 => name.eq_ignore_ascii_case("NukeCannonMushroomExplosion"),
        29 => name.eq_ignore_ascii_case("NukeBaikonurMushroomExplosion"),
        _ => false,
    }
}

#[inline]
fn is_explo03_burst(name: &str) -> bool {
    match name.len() {
        9 => name.eq_ignore_ascii_case("Explosion"),
        12 => name.eq_ignore_ascii_case("JetExplosion"),
        18 => name.eq_ignore_ascii_case("JetExplosionGround"),
        19 => {
            name.eq_ignore_ascii_case("ScoutDroneExplosion")
                || name.eq_ignore_ascii_case("ScudMissleExplosion")
        }
        20 => name.eq_ignore_ascii_case("BattleDroneExplosion"),
        21 => name.eq_ignore_ascii_case("BuggyMissileExplosion"),
        22 => name.eq_ignore_ascii_case("JetBigExplosionInitial"),
        23 => {
            name.eq_ignore_ascii_case("airCarrierJetExplosion1")
                || name.eq_ignore_ascii_case("airCarrierJetExplosion2")
                || name.eq_ignore_ascii_case("airCarrierJetExplosion3")
        }
        24 => name.eq_ignore_ascii_case("SpectreHowitzerExplosion"),
        25 => name.eq_ignore_ascii_case("DragonTransitionExplosion"),
        29 => name.eq_ignore_ascii_case("StructureToppleStartExplosion"),
        31 => name.eq_ignore_ascii_case("BattleMasterTransitionExplosion"),
        32 => {
            name.eq_ignore_ascii_case("StructureTransitionTinyExplosion")
                || name.eq_ignore_ascii_case("StructureToppleStartTopExplosion")
        }
        33 => {
            name.eq_ignore_ascii_case("PatriotMissileDetonationExplosion")
                || name.eq_ignore_ascii_case("StructureTransitionSmallExplosion")
                || name.eq_ignore_ascii_case("StructureTransitionLargeExplosion")
                || name.eq_ignore_ascii_case("StructureToppleSecondaryExplosion")
        }
        34 => name.eq_ignore_ascii_case("StructureTransitionMediumExplosion"),
        35 => name.eq_ignore_ascii_case("StructureToppleCrushingTopExplosion"),
        36 => name.eq_ignore_ascii_case("BattleMasterTransitionExplosionSmall"),
        _ => false,
    }
}

#[inline]
fn classify_cloud01(name: &str) -> Option<FieldShader> {
    match name.len() {
        9 if name.eq_ignore_ascii_case("SteamVent") => {
            Some(FieldShader::Plume { motion: 1., density: 1. })
        }
        10 if name.eq_ignore_ascii_case("SmokeSmall") => {
            Some(FieldShader::Plume { motion: 1., density: 1. })
        }
        12 => {
            if name.eq_ignore_ascii_case("MOABDustWave") {
                Some(FieldShader::DustFront)
            } else if name.eq_ignore_ascii_case("ChimneySmoke")
                || name.eq_ignore_ascii_case("SmokeLarge01")
            {
                Some(FieldShader::Plume { motion: 1., density: 1. })
            } else {
                None
            }
        }
        13 => {
            if name.eq_ignore_ascii_case("NukeShockwave") {
                Some(FieldShader::DustFront)
            } else if name.eq_ignore_ascii_case("GLATowerSmoke")
                || name.eq_ignore_ascii_case("SmokeRubble01")
                || name.eq_ignore_ascii_case("SmoulderSmoke")
            {
                Some(FieldShader::Plume { motion: 1., density: 1. })
            } else {
                None
            }
        }
        14 if name.eq_ignore_ascii_case("SteamVentTower")
            || name.eq_ignore_ascii_case("CombatBikeDust") =>
        {
            Some(FieldShader::Plume { motion: 1., density: 1. })
        }
        15 if name.eq_ignore_ascii_case("DozerSmokeLight")
            || name.eq_ignore_ascii_case("DozerSmokeHeavy")
            || name.eq_ignore_ascii_case("RocketBuggyDust") =>
        {
            Some(FieldShader::Plume { motion: 1., density: 1. })
        }
        16 => {
            if name.eq_ignore_ascii_case("NukeMushroomStem")
                || name.eq_ignore_ascii_case("MOABMushroomStem")
            {
                Some(FieldShader::Column)
            } else if name.eq_ignore_ascii_case("NukeGLAShockwave") {
                Some(FieldShader::DustFront)
            } else {
                None
            }
        }
        17 if name.eq_ignore_ascii_case("ChimneySmokeSmall")
            || name.eq_ignore_ascii_case("SmokeFactionLarge")
            || name.eq_ignore_ascii_case("SmokeFactionSmall")
            || name.eq_ignore_ascii_case("CoolingTowerSteam") =>
        {
            Some(FieldShader::Plume { motion: 1., density: 1. })
        }
        18 if name.eq_ignore_ascii_case("InfantryDustTrails")
            || name.eq_ignore_ascii_case("SmokeFactionMedium")
            || name.eq_ignore_ascii_case("GLAPowerPlantSmoke") =>
        {
            Some(FieldShader::Plume { motion: 1., density: 1. })
        }
        19 => {
            if name.eq_ignore_ascii_case("NukeGLAMushroomStem") {
                Some(FieldShader::Column)
            } else if name.eq_ignore_ascii_case("NukeCannonShockwave")
                || name.eq_ignore_ascii_case("NeutronDustRingDust")
            {
                Some(FieldShader::DustFront)
            } else {
                None
            }
        }
        20 if name.eq_ignore_ascii_case("CombatBikeSmokeLight")
            || name.eq_ignore_ascii_case("CombatBikeSmokeHeavy") =>
        {
            Some(FieldShader::Plume { motion: 1., density: 1. })
        }
        21 => {
            if name.eq_ignore_ascii_case("NukeMushroomCloudRing") {
                Some(FieldShader::Crown)
            } else if name.eq_ignore_ascii_case("NukeShockwaveInverted")
                || name.eq_ignore_ascii_case("NukeBaikonurShockwave")
            {
                Some(FieldShader::DustFront)
            } else if name.eq_ignore_ascii_case("StructureDamagedSmoke")
                || name.eq_ignore_ascii_case("SmallLightSmokeColumn")
            {
                Some(FieldShader::Plume { motion: 1., density: 1. })
            } else {
                None
            }
        }
        22 if name.eq_ignore_ascii_case("NukeCannonMushroomStem") => Some(FieldShader::Column),
        24 => {
            if name.eq_ignore_ascii_case("NukeBaikonurMushroomStem") {
                Some(FieldShader::Column)
            } else if name.eq_ignore_ascii_case("NukeMushroomRingInverted")
                || name.eq_ignore_ascii_case("NukeGLAMushroomCloudRing")
            {
                Some(FieldShader::Crown)
            } else if name.eq_ignore_ascii_case("NukeGLAShockwaveInverted") {
                Some(FieldShader::DustFront)
            } else {
                None
            }
        }
        25 if name.eq_ignore_ascii_case("GLAPowerPlantDamagedSmoke")
            || name.eq_ignore_ascii_case("StructureToppleSmokeTrail") =>
        {
            Some(FieldShader::Plume { motion: 1., density: 1. })
        }
        26 if name.eq_ignore_ascii_case("BuggyMissileExplosionSmoke") => {
            Some(FieldShader::Plume { motion: 1., density: 1. })
        }
        27 => {
            if name.eq_ignore_ascii_case("NukeCannonMushroomCloudRing") {
                Some(FieldShader::Crown)
            } else if name.eq_ignore_ascii_case("NukeCannonShockwaveInverted") {
                Some(FieldShader::DustFront)
            } else {
                None
            }
        }
        28 if name.eq_ignore_ascii_case("StructureTransitionTinySmoke")
            || name.eq_ignore_ascii_case("StructureToppleCrushingSmoke") =>
        {
            Some(FieldShader::Plume { motion: 1., density: 1. })
        }
        29 => {
            if name.eq_ignore_ascii_case("NukeBaikonurMushroomCloudRing") {
                Some(FieldShader::Crown)
            } else if name.eq_ignore_ascii_case("NukeBaikonurShockwaveInverted") {
                Some(FieldShader::DustFront)
            } else if name.eq_ignore_ascii_case("StructureTransitionSmallSmoke")
                || name.eq_ignore_ascii_case("StructureTransitionLargeSmoke")
                || name.eq_ignore_ascii_case("StructureToppleDelayExplosion")
            {
                Some(FieldShader::Plume { motion: 1., density: 1. })
            } else {
                None
            }
        }
        30 if name.eq_ignore_ascii_case("StructureTransitionMediumSmoke")
            || name.eq_ignore_ascii_case("StructureTransitionMediumTrail") =>
        {
            Some(FieldShader::Plume { motion: 1., density: 1. })
        }
        31 if name.eq_ignore_ascii_case("StructureCollapseDelayShockwave")
            || name.eq_ignore_ascii_case("StructureCollapseFinalShockwave")
            || name.eq_ignore_ascii_case("StructureCollapseBurstShockwave") =>
        {
            Some(FieldShader::Grit { motion: 0.85, density: 1. })
        }
        32 if name.eq_ignore_ascii_case("LargeStructureExplosionShockwave") => {
            Some(FieldShader::Grit { motion: 0.85, density: 1. })
        }
        33 if name.eq_ignore_ascii_case("StructureCollapseInitialShockwave") => {
            Some(FieldShader::Grit { motion: 0.85, density: 1. })
        }
        _ => None,
    }
}

#[inline]
fn is_radiant_field(name: &str) -> bool {
    match name.len() {
        19 => {
            name.eq_ignore_ascii_case("RadiationFieldSmall")
                || name.eq_ignore_ascii_case("RadiationFieldLarge")
        }
        20 => {
            name.eq_ignore_ascii_case("RadiationFieldMedium")
                || name.eq_ignore_ascii_case("NukeRadiationInitial")
                || name.eq_ignore_ascii_case("NukeGLAContamination")
        }
        23 => name.eq_ignore_ascii_case("NukeCannonContamination"),
        25 => name.eq_ignore_ascii_case("NukeGLAContaminationShort"),
        _ => false,
    }
}

#[inline]
fn is_mist_field(name: &str) -> bool {
    match name.len() {
        11 => name.eq_ignore_ascii_case("ToxinPuddle"),
        13 => name.eq_ignore_ascii_case("AnthraxPuddle"),
        15 => name.eq_ignore_ascii_case("ToxinTankPuddle"),
        16 => {
            name.eq_ignore_ascii_case("PoisonFieldLarge")
                || name.eq_ignore_ascii_case("PoisonFieldSmall")
                || name.eq_ignore_ascii_case("ToxinPuddleLarge")
        }
        17 => {
            name.eq_ignore_ascii_case("AnthraxFieldLarge")
                || name.eq_ignore_ascii_case("AnthraxFieldSmall")
                || name.eq_ignore_ascii_case("PoisonFieldMedium")
        }
        18 => {
            name.eq_ignore_ascii_case("AnthraxFieldMedium")
                || name.eq_ignore_ascii_case("AnthraxPuddleLarge")
        }
        19 => name.eq_ignore_ascii_case("GC_Chem_ToxinPuddle"),
        21 => name.eq_ignore_ascii_case("ToxinPuddleContinuous"),
        22 => name.eq_ignore_ascii_case("GLAViralOutbreakClouds"),
        23 => {
            name.eq_ignore_ascii_case("AnthraxGammaPuddleLarge")
                || name.eq_ignore_ascii_case("AnthraxPuddleContinuous")
                || name.eq_ignore_ascii_case("ScudMissleContamination")
        }
        25 => name.eq_ignore_ascii_case("BombTruckBioContamination"),
        28 => {
            name.eq_ignore_ascii_case("AnthraxGammaPuddleContinuous")
                || name.eq_ignore_ascii_case("ScudMissleContaminationShort")
        }
        29 => name.eq_ignore_ascii_case("BombTruckAnthraxContamination"),
        30 => {
            name.eq_ignore_ascii_case("GC_Chem_AnthraxFieldGammaLarge")
                || name.eq_ignore_ascii_case("GC_Chem_AnthraxGammaFieldLarge")
                || name.eq_ignore_ascii_case("GC_Chem_AnthraxGammaFieldSmall")
        }
        31 => {
            name.eq_ignore_ascii_case("GC_Chem_AnthraxFieldGammaMedium")
                || name.eq_ignore_ascii_case("GC_Chem_AnthraxGammaFieldMedium")
        }
        43 => name.eq_ignore_ascii_case("ScudMissleLauncherAnthraxContaminationShort"),
        _ => false,
    }
}

#[inline]
fn is_cloud02_plume(name: &str) -> bool {
    match name.len() {
        10 => name.eq_ignore_ascii_case("SteamLarge") || name.eq_ignore_ascii_case("SteamSmall"),
        11 => name.eq_ignore_ascii_case("SteamMedium"),
        12 => name.eq_ignore_ascii_case("BuildingDust") || name.eq_ignore_ascii_case("BuildUpSmoke"),
        15 => name.eq_ignore_ascii_case("BuildUpSmokeRed"),
        16 => name.eq_ignore_ascii_case("BuildingSnowDust"),
        17 => {
            name.eq_ignore_ascii_case("BuildingDustChina")
                || name.eq_ignore_ascii_case("BuildUpSmokeChina")
        }
        19 => name.eq_ignore_ascii_case("LocomotiveSteamLeft"),
        20 => name.eq_ignore_ascii_case("LocomotiveSteamRight"),
        _ => false,
    }
}

#[inline]
fn is_smok_new1_plume(name: &str) -> bool {
    match name.len() {
        12 => name.eq_ignore_ascii_case("SmokeDamaged"),
        15 => name.eq_ignore_ascii_case("airCarrierSmoke"),
        16 => {
            name.eq_ignore_ascii_case("AutoSmokeSmall01")
                || name.eq_ignore_ascii_case("AutoSmokeLarge01")
        }
        17 => name.eq_ignore_ascii_case("AutoSmokeMedium01"),
        18 => name.eq_ignore_ascii_case("SmokeBuildingSmall"),
        19 => name.eq_ignore_ascii_case("airCarrierDeckSmoke"),
        22 => name.eq_ignore_ascii_case("SmokeSmallContinuous01"),
        23 => {
            name.eq_ignore_ascii_case("SmokeBurningBarricade01")
                || name.eq_ignore_ascii_case("SmokeBurningBarricade02")
        }
        25 => name.eq_ignore_ascii_case("SmokeSmallContinuousBlack"),
        36 => name.eq_ignore_ascii_case("PatriotMissileDetonationExplosionSmk"),
        _ => false,
    }
}

#[inline]
fn is_smoke_puf07_plume(name: &str) -> bool {
    match name.len() {
        13 => name.eq_ignore_ascii_case("TechnicalDust"),
        14 => {
            name.eq_ignore_ascii_case("TreeBounceDust")
                || name.eq_ignore_ascii_case("QuadCannonDust")
        }
        15 => name.eq_ignore_ascii_case("LocomotiveSteam"),
        16 => name.eq_ignore_ascii_case("SootySmokeColumn"),
        18 => {
            name.eq_ignore_ascii_case("SootySmokeColumn02")
                || name.eq_ignore_ascii_case("SootySmokeColumn03")
        }
        23 => name.eq_ignore_ascii_case("StructureExplosionSmoke"),
        26 => name.eq_ignore_ascii_case("StructureSubExplosionSmoke"),
        28 => name.eq_ignore_ascii_case("AircraftCarrierCatapultSteam"),
        _ => false,
    }
}

#[inline]
fn is_fire01_flame(name: &str) -> bool {
    match name.len() {
        9 => name.eq_ignore_ascii_case("FireSmall"),
        11 => name.eq_ignore_ascii_case("FireLarge01"),
        13 => name.eq_ignore_ascii_case("GLATowerFlame") || name.eq_ignore_ascii_case("FireTankSmall"),
        15 => {
            name.eq_ignore_ascii_case("AutoFireSmall01")
                || name.eq_ignore_ascii_case("AutoFireLarge01")
        }
        16 => name.eq_ignore_ascii_case("AutoFireMedium01"),
        17 => name.eq_ignore_ascii_case("FireBuildingSmall"),
        18 => name.eq_ignore_ascii_case("GLAPowerPlantFlame"),
        19 => name.eq_ignore_ascii_case("FireSmallContinuous"),
        _ => false,
    }
}

#[inline]
fn is_water04_foam(name: &str) -> bool {
    match name.len() {
        15 => name.eq_ignore_ascii_case("DrainPipeSplash"),
        16 => {
            name.eq_ignore_ascii_case("WaveSplashLeft01")
                || name.eq_ignore_ascii_case("RiverSplashLarge")
        }
        17 => name.eq_ignore_ascii_case("WaveSplashRight01"),
        23 => name.eq_ignore_ascii_case("airCarrierMidShipSplash"),
        24 => {
            name.eq_ignore_ascii_case("RiverSplashLargeDelay398")
                || name.eq_ignore_ascii_case("RiverSplashBroadDelay440")
        }
        _ => false,
    }
}

#[inline]
fn is_wave01_foam(name: &str) -> bool {
    match name.len() {
        17 => {
            name.eq_ignore_ascii_case("AirCarrierBowWake")
                || name.eq_ignore_ascii_case("TsingMaSplashWave")
        }
        18 => {
            name.eq_ignore_ascii_case("AirCarrierPropWake")
                || name.eq_ignore_ascii_case("AirCarrierSideWake")
        }
        20 => name.eq_ignore_ascii_case("TrainWreckSplashWave"),
        _ => false,
    }
}

#[inline]
fn is_shockwav_ripple(name: &str) -> bool {
    match name.len() {
        17 => name.eq_ignore_ascii_case("RiverRippleHiLite"),
        18 => name.eq_ignore_ascii_case("HelixRotorWashRing"),
        21 => {
            name.eq_ignore_ascii_case("airCarrierDeathRipple")
                || name.eq_ignore_ascii_case("DrainPipeWaterRipples")
        }
        22 => {
            name.eq_ignore_ascii_case("AirCarrierWaterRipples")
                || name.eq_ignore_ascii_case("BattleShipWaterRipples")
        }
        25 => name.eq_ignore_ascii_case("RiverRippleHiLiteDelay398"),
        _ => false,
    }
}

pub(super) fn classify_sprite(system: &ParticleSystem) -> SpriteClassification {
    let info = system.info();
    let template = system.template();
    let tex = info.particle_type_name.as_str();
    let is_auto = template.field_shader == FieldShader::Auto;
    // Enhanced streaks use the atlas lane for a 3D segment and starting width.
    if info.particle_type != ParticleType::Particle {
        if is_auto {
            let special = match (info.particle_type, info.shader_type, template.artwork_shader) {
                (
                    ParticleType::Streak,
                    ParticleShaderType::Additive | ParticleShaderType::Alpha,
                    FieldShader::Trail | FieldShader::Spray { .. },
                ) => Some(FieldShader::Trail),
                (
                    ParticleType::VolumeParticle,
                    ParticleShaderType::Additive,
                    FieldShader::Glow { .. },
                ) => Some(FieldShader::VolumeGlow),
                _ => None,
            };
            if let Some(field) = special {
                if tex.eq_ignore_ascii_case(&template.info().particle_type_name) {
                    return SpriteClassification::field(field);
                }
            }
        }
        return SpriteClassification::classic();
    }
    if tex.is_empty() || tex.eq_ignore_ascii_case("default") {
        return SpriteClassification::classic();
    }

    let name = template.name();
    let mut is_impact_grit = false;
    let mut fragment = None;
    let mut is_impact_dust = false;

    let style = if !is_auto {
        template.field_shader
    } else {
        // Cleanup and radiation share this texture. Match complete retail names
        // here and verify the artwork on upload, after mod overrides resolve.
        // Dispatch by texture once so unrelated textures skip every name list.
        let named = match classify_texture(tex) {
            TexKey::ExExplo03 => {
                if is_explo03_fireball(name) {
                    Some(FieldShader::Fireball)
                } else if is_explo03_burst(name) {
                    Some(FieldShader::Burst { motion: 1., density: 1. })
                } else {
                    None
                }
            }
            TexKey::ExCloud01 => classify_cloud01(name),
            TexKey::ExPuddle => {
                if is_radiant_field(name) {
                    Some(FieldShader::Radiance { motion: 1., density: 1. })
                } else if is_mist_field(name) {
                    Some(FieldShader::Mist { motion: 1., density: 1. })
                } else {
                    None
                }
            }
            // ShellMapMD's beach impact pairs lingering dust with a much shorter
            // spray of dirt. Keep each emitter's color, trajectory and timing.
            TexKey::ExSmokePuff => {
                if impact::ImpactDust::matches(system) {
                    is_impact_dust = true;
                    Some(FieldShader::Plume { motion: 0.7, density: 0.94 })
                } else {
                    None
                }
            }
            TexKey::ExDrtExp01 => {
                if system.is_impact_grit() {
                    is_impact_grit = true;
                    Some(FieldShader::Grit { motion: 0.8, density: 0.9 })
                } else {
                    fragment = system.fragment_material();
                    fragment.map(|_| FieldShader::Grit { motion: 1., density: 1. })
                }
            }
            TexKey::ExDirtDebris => {
                fragment = system.fragment_material();
                if fragment.is_some()
                    || (info.shader_type == ParticleShaderType::Alpha
                        && !(info.gravity >= 0.0)
                        && !info.is_ground_aligned)
                {
                    // Excavated earth shares the debris contact mask. Its alpha card
                    // fades at the soil surface without the heat of an impact emitter.
                    Some(FieldShader::Grit { motion: 1., density: 1. })
                } else {
                    None
                }
            }
            TexKey::ExDebrisContact => {
                if info.shader_type == ParticleShaderType::Alpha
                    && !(info.gravity >= 0.0)
                    && !info.is_ground_aligned
                {
                    Some(FieldShader::Grit { motion: 1., density: 1. })
                } else {
                    None
                }
            }
            TexKey::ExShockWav => is_shockwav_ripple(name)
                .then_some(FieldShader::Ripple { motion: 1., density: 1. }),
            TexKey::ExFireball03 => {
                if name.eq_ignore_ascii_case("StructureCollapseDelayExplosion")
                    || name.eq_ignore_ascii_case("StructureCollapseFinalExplosion")
                {
                    Some(FieldShader::Burst { motion: 1., density: 1. })
                } else if name.eq_ignore_ascii_case("StructureCollapseInitialExplosion") {
                    Some(FieldShader::Plume { motion: 1., density: 1. })
                } else {
                    None
                }
            }
            TexKey::ExFire01 => {
                if name.eq_ignore_ascii_case("StructureCollapseBurstExplosion")
                    || name.eq_ignore_ascii_case("StructureDamagedFlash")
                {
                    Some(FieldShader::Burst { motion: 1., density: 1. })
                } else if is_fire01_flame(name) {
                    Some(FieldShader::Flame { motion: 1., density: 1. })
                } else {
                    None
                }
            }
            TexKey::ExWave01 => is_wave01_foam(name)
                .then_some(FieldShader::Foam { motion: 1., density: 1. }),
            TexKey::ExWater04 => is_water04_foam(name)
                .then_some(FieldShader::Foam { motion: 1., density: 1. }),
            TexKey::ExCloud02 => is_cloud02_plume(name)
                .then_some(FieldShader::Plume { motion: 1., density: 1. }),
            TexKey::ExSmokNew1 => is_smok_new1_plume(name)
                .then_some(FieldShader::Plume { motion: 1., density: 1. }),
            TexKey::ExSmokePuf07 => is_smoke_puf07_plume(name)
                .then_some(FieldShader::Plume { motion: 1., density: 1. }),
            TexKey::ExSmokNew2 => (name.eq_ignore_ascii_case("CrushingBuildingExplosion")
                || name.eq_ignore_ascii_case("StructureToppleStartShockwave"))
                .then_some(FieldShader::Plume { motion: 1., density: 1. }),
            // A few stock definitions have no corresponding image in either BIG.
            // These analytic masks are admitted only on a real texture miss. A mod
            // supplying the image automatically gets the full, unmodified sprite.
            TexKey::ExSateliteHack1 => (name.eq_ignore_ascii_case("SatelliteHackI")
                || name.eq_ignore_ascii_case("SatelliteHackII"))
                .then_some(FieldShader::Beacon { motion: 1., density: 1. }),
            TexKey::ExThunderRadar => name
                .eq_ignore_ascii_case("ThunderBoltRadarRange")
                .then_some(FieldShader::Beacon { motion: 1., density: 1. }),
            TexKey::ExThunderWave => name
                .eq_ignore_ascii_case("ThunderBoltMicroRange")
                .then_some(FieldShader::Beacon { motion: 1., density: 1. }),
            TexKey::ExDots => name
                .eq_ignore_ascii_case("JetExplosionTrail")
                .then_some(FieldShader::Point { motion: 1., density: 1. }),
            TexKey::ExRedSmokePuff => name
                .eq_ignore_ascii_case("LandingZoneSmoke")
                .then_some(FieldShader::Puff { motion: 1., density: 1. }),
            TexKey::Other => None,
        };
        if let Some(style) = named {
            style
        } else if tex.eq_ignore_ascii_case(&template.info().particle_type_name) {
            // Named presets above take precedence over the shared material. Some
            // retail images are also used with the opposite blend mode.
            match (template.artwork_shader, info.shader_type) {
                (FieldShader::Classic | FieldShader::Trail, _) => FieldShader::Classic,
                (_, ParticleShaderType::AlphaTest) => {
                    FieldShader::Cutout { motion: 1., density: 1. }
                }
                (_, ParticleShaderType::Multiply) => FieldShader::Soot { motion: 1., density: 1. },
                (FieldShader::Plume { .. }, ParticleShaderType::Additive) => {
                    FieldShader::Combustion { motion: 0.6, density: 1. }
                }
                (FieldShader::Combustion { .. }, ParticleShaderType::Alpha) => {
                    FieldShader::Plume { motion: 0.7, density: 1. }
                }
                (style, _) => style,
            }
        } else {
            FieldShader::Classic
        }
    };

    // Never change blend state or geometry to force a preset onto a sprite.
    let compatible = match style {
        FieldShader::Column | FieldShader::Crown | FieldShader::DustFront => {
            info.shader_type == ParticleShaderType::Alpha && !info.is_ground_aligned
        }
        FieldShader::Fireball => {
            info.shader_type == ParticleShaderType::Additive && !info.is_ground_aligned
        }
        FieldShader::Cutout { .. } => info.shader_type == ParticleShaderType::AlphaTest,
        FieldShader::Soot { .. } => info.shader_type == ParticleShaderType::Multiply,
        FieldShader::Puff { .. }
        | FieldShader::Spray { .. }
        | FieldShader::Frost { .. }
        | FieldShader::Oil { .. }
        | FieldShader::Fragment { .. }
        | FieldShader::Plume { .. }
        | FieldShader::Foam { .. } => info.shader_type == ParticleShaderType::Alpha,
        FieldShader::Grit { .. } => {
            info.shader_type == ParticleShaderType::Alpha
                || (info.shader_type == ParticleShaderType::AlphaTest
                    && (fragment.is_some() || (!is_auto && system.fragment_material().is_some())))
        }
        FieldShader::Beacon { .. }
        | FieldShader::Point { .. }
        | FieldShader::Glow { .. }
        | FieldShader::Spark { .. }
        | FieldShader::Wave { .. }
        | FieldShader::Combustion { .. }
        | FieldShader::Signal { .. }
        | FieldShader::Flame { .. }
        | FieldShader::Burst { .. } => info.shader_type == ParticleShaderType::Additive,
        _ => info.shader_type == ParticleShaderType::Additive && info.is_ground_aligned,
    };
    if !compatible {
        return SpriteClassification::classic();
    }

    if !is_auto {
        // Explicit FieldShader::Grit still applies grain UV/tail/contact rules
        // when the emitter is an authored impact grit system.
        let is_impact_grit = matches!(style, FieldShader::Grit { .. }) && system.is_impact_grit();
        return SpriteClassification {
            field: style,
            is_impact_grit,
            fragment: None,
            heated: false,
            is_impact_dust: false,
        };
    }

    let heated = if matches!(style, FieldShader::Grit { .. }) {
        if is_impact_grit && fragment.is_none() {
            fragment = system.fragment_material();
        }
        let hot_fragment = fragment.is_some()
            && !name.eq_ignore_ascii_case("CarCrushDebris")
            && !name.eq_ignore_ascii_case("StructureDamagedDebris");
        hot_fragment || (is_impact_grit && !name.eq_ignore_ascii_case("InfantryMortarDebris"))
    } else {
        false
    };

    SpriteClassification {
        field: style,
        is_impact_grit,
        fragment,
        heated,
        is_impact_dust,
    }
}

pub(super) fn sprite_shader(system: &ParticleSystem) -> FieldShader {
    classify_sprite(system).field
}
