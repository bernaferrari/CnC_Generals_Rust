//! Field-shader preset selection and blend/geometry compatibility guards.

use super::*;

pub(super) fn sprite_shader(system: &ParticleSystem) -> FieldShader {
    let info = system.info();
    let template = system.template();
    // Enhanced streaks use the atlas lane for a 3D segment and starting width.
    if template.field_shader == FieldShader::Auto
        && info.particle_type_name.eq_ignore_ascii_case(&template.info().particle_type_name)
    {
        match (info.particle_type, info.shader_type, template.artwork_shader) {
            (ParticleType::Streak, ParticleShaderType::Additive | ParticleShaderType::Alpha,
                FieldShader::Trail | FieldShader::Spray { .. }) => return FieldShader::Trail,
            (ParticleType::VolumeParticle, ParticleShaderType::Additive, FieldShader::Glow { .. }) =>
                return FieldShader::VolumeGlow,
            _ => {}
        }
    }
    if info.particle_type != ParticleType::Particle
        || info.particle_type_name.is_empty()
        || info.particle_type_name.eq_ignore_ascii_case("default")
    {
        return FieldShader::Classic;
    }
    // Cleanup and radiation share this texture. Match complete retail names
    // here and verify the artwork on upload, after mod overrides resolve.
    const MIST_FIELDS: &[&str] = &[
        "AnthraxFieldLarge",
        "AnthraxFieldMedium",
        "AnthraxFieldSmall",
        "AnthraxGammaPuddleContinuous",
        "AnthraxGammaPuddleLarge",
        "AnthraxPuddle",
        "AnthraxPuddleContinuous",
        "AnthraxPuddleLarge",
        "BombTruckAnthraxContamination",
        "BombTruckBioContamination",
        "GC_Chem_AnthraxFieldGammaLarge",
        "GC_Chem_AnthraxFieldGammaMedium",
        "GC_Chem_AnthraxGammaFieldLarge",
        "GC_Chem_AnthraxGammaFieldMedium",
        "GC_Chem_AnthraxGammaFieldSmall",
        "GC_Chem_ToxinPuddle",
        "GLAViralOutbreakClouds",
        "PoisonFieldLarge",
        "PoisonFieldMedium",
        "PoisonFieldSmall",
        "ScudMissleLauncherAnthraxContaminationShort",
        "ScudMissleContamination",
        "ScudMissleContaminationShort",
        "ToxinPuddle",
        "ToxinPuddleContinuous",
        "ToxinPuddleLarge",
        "ToxinTankPuddle",
    ];
    const RADIANT_FIELDS: &[&str] = &[
        "RadiationFieldSmall",
        "RadiationFieldMedium",
        "RadiationFieldLarge",
        "NukeRadiationInitial",
        "NukeCannonContamination",
        "NukeGLAContamination",
        "NukeGLAContaminationShort",
    ];
    let matches = |names: &[&str]| names.iter().any(|n| n.eq_ignore_ascii_case(template.name()));
    let texture = |file: &str| info.particle_type_name.eq_ignore_ascii_case(file);
    let style = if template.field_shader != FieldShader::Auto {
        template.field_shader
    } else if texture("EXexplo03.tga") && matches(&[
        "NukeMushroomExplosion", "NukeMushroomRing", "NukeMushroomRingSmall",
        "NukeGLAMushroomExplosion", "NukeGLAMushroomRing", "NukeCannonMushroomExplosion",
        "NukeCannonMushroomRing", "NukeBaikonurMushroomExplosion", "NukeBaikonurMushroomRing",
        "NeutronMushroomExplosion", "MOABExplosionArms", "MOABRing",
    ]) {
        FieldShader::Fireball
    } else if texture("EXCloud01.tga") && matches(&[
        "NukeMushroomStem", "NukeGLAMushroomStem", "NukeCannonMushroomStem",
        "NukeBaikonurMushroomStem", "MOABMushroomStem",
    ]) {
        FieldShader::Column
    } else if texture("EXCloud01.tga") && matches(&[
        "NukeMushroomCloudRing", "NukeMushroomRingInverted", "NukeGLAMushroomCloudRing",
        "NukeCannonMushroomCloudRing", "NukeBaikonurMushroomCloudRing",
    ]) {
        FieldShader::Crown
    } else if texture("EXCloud01.tga") && matches(&[
        "NukeShockwave", "NukeShockwaveInverted", "NukeGLAShockwave", "NukeGLAShockwaveInverted",
        "NukeCannonShockwave", "NukeCannonShockwaveInverted", "NukeBaikonurShockwave",
        "NukeBaikonurShockwaveInverted", "MOABDustWave", "NeutronDustRingDust",
    ]) {
        FieldShader::DustFront
    } else if texture("EXPuddle.tga") && matches(RADIANT_FIELDS) {
        FieldShader::Radiance { motion: 1., density: 1. }
    } else if texture("EXPuddle.tga") && matches(MIST_FIELDS) {
        FieldShader::Mist { motion: 1., density: 1. }
    // ShellMapMD's beach impact pairs lingering dust with a much shorter
    // spray of dirt. Keep each emitter's color, trajectory and timing.
    } else if impact::ImpactDust::matches(system) {
        FieldShader::Plume { motion: 0.7, density: 0.94 }
    } else if system.is_impact_grit() {
        FieldShader::Grit { motion: 0.8, density: 0.9 }
    } else if texture("EXShockWav.tga") && matches(&[
        "airCarrierDeathRipple", "DrainPipeWaterRipples", "AirCarrierWaterRipples",
        "HelixRotorWashRing", "RiverRippleHiLite", "BattleShipWaterRipples",
        "RiverRippleHiLiteDelay398",
    ]) {
        FieldShader::Ripple { motion: 1., density: 1. }
    } else if texture("EXCloud01.tga") && matches(&[
        "StructureCollapseInitialShockwave", "StructureCollapseDelayShockwave",
        "StructureCollapseFinalShockwave", "StructureCollapseBurstShockwave",
        "LargeStructureExplosionShockwave",
    ]) {
        FieldShader::Grit { motion: 0.85, density: 1. }
    } else if (texture("EXFireball03.tga") && matches(&[
        "StructureCollapseDelayExplosion", "StructureCollapseFinalExplosion",
    ])) || (texture("EXFire01.tga") && matches(&["StructureCollapseBurstExplosion", "StructureDamagedFlash"]))
        || (texture("EXexplo03.tga") && matches(&[
        "Explosion", "BuggyMissileExplosion", "SpectreHowitzerExplosion",
        "BattleMasterTransitionExplosion", "BattleMasterTransitionExplosionSmall",
        "DragonTransitionExplosion", "PatriotMissileDetonationExplosion",
        "JetExplosion", "JetBigExplosionInitial", "JetExplosionGround",
        "ScoutDroneExplosion", "BattleDroneExplosion", "ScudMissleExplosion",
        "StructureTransitionSmallExplosion", "StructureTransitionMediumExplosion",
        "StructureTransitionLargeExplosion", "StructureTransitionTinyExplosion",
        "StructureToppleSecondaryExplosion", "StructureToppleStartTopExplosion",
        "StructureToppleStartExplosion", "StructureToppleCrushingTopExplosion",
        "airCarrierJetExplosion1",
        "airCarrierJetExplosion2", "airCarrierJetExplosion3",
    ])) {
        FieldShader::Burst { motion: 1., density: 1. }
    } else if texture("EXFire01.tga") && matches(&[
        "FireLarge01", "GLATowerFlame", "AutoFireSmall01", "FireSmallContinuous",
        "FireTankSmall", "AutoFireLarge01", "FireBuildingSmall", "AutoFireMedium01",
        "GLAPowerPlantFlame", "FireSmall",
    ]) {
        FieldShader::Flame { motion: 1., density: 1. }
    } else if (texture("EXWave01.tga") && matches(&[
        "AirCarrierBowWake", "AirCarrierPropWake", "AirCarrierSideWake",
        "TrainWreckSplashWave", "TsingMaSplashWave",
    ])) || (texture("EXWater04.tga") && matches(&[
        "WaveSplashRight01", "WaveSplashLeft01", "RiverSplashLarge", "DrainPipeSplash",
        "RiverSplashLargeDelay398", "RiverSplashBroadDelay440", "airCarrierMidShipSplash",
    ])) {
        FieldShader::Foam { motion: 1., density: 1. }
    } else if (texture("EXCloud01.tga") && matches(&[
        "BuggyMissileExplosionSmoke", "InfantryDustTrails", "ChimneySmokeSmall", "ChimneySmoke", "SmokeSmall",
        "SmokeFactionLarge", "SmokeFactionMedium", "SmokeFactionSmall", "SmokeLarge01",
        "DozerSmokeLight", "DozerSmokeHeavy", "GLAPowerPlantDamagedSmoke", "GLAPowerPlantSmoke",
        "StructureDamagedSmoke", "CoolingTowerSteam", "SteamVentTower", "SteamVent",
        "StructureTransitionTinySmoke", "StructureTransitionSmallSmoke",
        "StructureTransitionMediumSmoke", "StructureTransitionLargeSmoke",
        "StructureToppleCrushingSmoke", "StructureToppleDelayExplosion",
        "StructureToppleSmokeTrail", "StructureTransitionMediumTrail",
        "CombatBikeSmokeLight", "CombatBikeSmokeHeavy", "CombatBikeDust", "RocketBuggyDust",
        "GLATowerSmoke", "SmokeRubble01", "SmallLightSmokeColumn", "SmoulderSmoke",
    ])) || (texture("EXCloud02.tga") && matches(&[
        "BuildingDustChina", "BuildingDust", "BuildUpSmoke", "BuildUpSmokeChina",
        "BuildUpSmokeRed", "SteamLarge", "SteamMedium", "SteamSmall",
        "LocomotiveSteamRight", "LocomotiveSteamLeft", "BuildingSnowDust",
    ])) || (texture("EXSmokNew1.tga") && matches(&[
        "PatriotMissileDetonationExplosionSmk", "AutoSmokeSmall01", "AutoSmokeMedium01", "AutoSmokeLarge01", "SmokeDamaged",
        "SmokeBuildingSmall", "SmokeSmallContinuous01", "SmokeSmallContinuousBlack",
        "SmokeBurningBarricade01", "SmokeBurningBarricade02", "airCarrierSmoke", "airCarrierDeckSmoke",
    ])) || (texture("EXSmokePuf07.tga") && matches(&[
        "SootySmokeColumn", "SootySmokeColumn02", "SootySmokeColumn03", "LocomotiveSteam",
        "TreeBounceDust", "TechnicalDust", "QuadCannonDust", "AircraftCarrierCatapultSteam",
        "StructureSubExplosionSmoke", "StructureExplosionSmoke",
    ])) || (texture("EXSmokNew2.tga") && matches(&[
        "CrushingBuildingExplosion", "StructureToppleStartShockwave",
    ])) || (texture("EXFireball03.tga") && matches(&["StructureCollapseInitialExplosion"])) {
        FieldShader::Plume { motion: 1., density: 1. }
    // A few stock definitions have no corresponding image in either BIG.
    // These analytic masks are admitted only on a real texture miss. A mod
    // supplying the image automatically gets the full, unmodified sprite.
    } else if (texture("EXSateliteHack1.tga") && matches(&["SatelliteHackI", "SatelliteHackII"]))
        || (texture("EXthunderRadar.tga") && matches(&["ThunderBoltRadarRange"]))
        || (texture("EXthunderWave.tga") && matches(&["ThunderBoltMicroRange"])) {
        FieldShader::Beacon { motion: 1., density: 1. }
    } else if texture("EXDots.tga") && matches(&["JetExplosionTrail"]) {
        FieldShader::Point { motion: 1., density: 1. }
    } else if texture("EXRedSmokePuff.tga") && matches(&["LandingZoneSmoke"]) {
        FieldShader::Puff { motion: 1., density: 1. }
    } else if system.fragment_material().is_some()
        || (info.shader_type == ParticleShaderType::Alpha && system.uses_debris_contact())
    {
        // Excavated earth shares the debris contact mask. Its alpha card
        // fades at the soil surface without the heat of an impact emitter.
        FieldShader::Grit { motion: 1., density: 1. }
    } else if info.particle_type_name.eq_ignore_ascii_case(&template.info().particle_type_name) {
        // Named presets above take precedence over the shared material. Some
        // retail images are also used with the opposite blend mode.
        match (template.artwork_shader, info.shader_type) {
            (FieldShader::Classic | FieldShader::Trail, _) => FieldShader::Classic,
            (_, ParticleShaderType::AlphaTest) => FieldShader::Cutout { motion: 1., density: 1. },
            (_, ParticleShaderType::Multiply) => FieldShader::Soot { motion: 1., density: 1. },
            (FieldShader::Plume { .. }, ParticleShaderType::Additive) =>
                FieldShader::Combustion { motion: 0.6, density: 1. },
            (FieldShader::Combustion { .. }, ParticleShaderType::Alpha) =>
                FieldShader::Plume { motion: 0.7, density: 1. },
            (style, _) => style,
        }
    } else {
        FieldShader::Classic
    };
    // Never change blend state or geometry to force a preset onto a sprite.
    let compatible = match style {
        FieldShader::Column | FieldShader::Crown | FieldShader::DustFront =>
            info.shader_type == ParticleShaderType::Alpha && !info.is_ground_aligned,
        FieldShader::Fireball => info.shader_type == ParticleShaderType::Additive && !info.is_ground_aligned,
        FieldShader::Cutout { .. } => info.shader_type == ParticleShaderType::AlphaTest,
        FieldShader::Soot { .. } => info.shader_type == ParticleShaderType::Multiply,
        FieldShader::Puff { .. } |
        FieldShader::Spray { .. } |
        FieldShader::Frost { .. } |
        FieldShader::Oil { .. } |
        FieldShader::Fragment { .. } |
        FieldShader::Plume { .. } | FieldShader::Foam { .. } =>
            info.shader_type == ParticleShaderType::Alpha,
        FieldShader::Grit { .. } =>
            info.shader_type == ParticleShaderType::Alpha
                || (info.shader_type == ParticleShaderType::AlphaTest
                    && system.fragment_material().is_some()),
        FieldShader::Beacon { .. } | FieldShader::Point { .. } |
        FieldShader::Glow { .. } |
        FieldShader::Spark { .. } |
        FieldShader::Wave { .. } |
        FieldShader::Combustion { .. } |
        FieldShader::Signal { .. } |
        FieldShader::Flame { .. } | FieldShader::Burst { .. } => info.shader_type == ParticleShaderType::Additive,
        _ => info.shader_type == ParticleShaderType::Additive && info.is_ground_aligned,
    };
    if compatible { style } else { FieldShader::Classic }
}
