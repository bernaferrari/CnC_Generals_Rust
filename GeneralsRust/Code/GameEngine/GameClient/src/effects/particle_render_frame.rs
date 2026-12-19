//! CPU preparation at the original post-scene particle boundary.
//! Prepared batches own vertices and immutable submission facts, never systems.

use super::*;

#[path = "particle_airflow.rs"]
mod airflow;
#[path = "particle_impact.rs"]
mod impact;
#[path = "particle_ground_memory.rs"]
mod ground_memory;
pub use ground_memory::{CollapseDust, COLLAPSE_DUST_SECONDS, collapse_jets};
#[path = "particle_crash_breakup.rs"]
mod crash_breakup;
pub use crash_breakup::{CrashBreakup, CRASH_BREAKUP_SECONDS};
#[path = "particle_slide_spray.rs"]
mod slide_spray;
pub use slide_spray::{SlideSpray, SprayKind, slide_spray_puffs};
use impact::Impact;

// Flame cools before the smoke disperses. Use initial width, never
// the growing billboard diameter or the number of overlapping hits.
fn weapon_burst_duration(width: f32) -> f32 {
    (12. + 1.6 * width).clamp(18., 90.)
}

#[test]
fn small_shots_cool_before_heavy_shells() {
    assert_eq!(weapon_burst_duration(10.), 28.);
    assert!(weapon_burst_duration(30.) > weapon_burst_duration(10.));
    assert_eq!(weapon_burst_duration(0.), 18.);
}

fn sprite_shader(system: &ParticleSystem) -> FieldShader {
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

/// Maximum distinct lobes kept inside one voxel cell; further overlapping
/// lobes fold their density into the cell's second lobe.
const MAX_VOLUMETRIC_LOBES_PER_CELL: usize = 2;

/// Merge heavily overlapping giant volumetric explosion lobes that share
/// the same world voxel. Simultaneous blasts otherwise stack dozens of
/// interior lobes that all shade the same air; folding them into one
/// interacting atmosphere preserves the combined optical density while
/// cutting the instance count the half-res pass shades.
///
/// Only giant billboarded lobes (`size >= 20`) inside batches larger than
/// 24 instances are eligible, so small or sparse puffs pass through
/// untouched. Surviving vertices keep their exact relative order.
pub(super) fn coalesce_overlapping_volumetric_lobes(batches: &mut [PreparedParticleBatch]) {
    use std::collections::HashMap;
    for batch in batches.iter_mut() {
        if batch.vertices.len() <= 24 {
            continue;
        }
        if !matches!(
            batch.field,
            FieldShader::Plume { .. }
                | FieldShader::Column
                | FieldShader::Crown
                | FieldShader::DustFront
                | FieldShader::Fireball
        ) {
            continue;
        }
        let max_size = batch
            .vertices
            .iter()
            .map(|v| v.size[0].max(v.size[1]))
            .fold(0.0_f32, f32::max);
        if max_size < 20.0 {
            continue;
        }
        let cell = (max_size * 0.45).max(12.0);

        // First pass: assign every giant lobe to its voxel cell and age
        // bucket, remembering the scan position of each kept lobe.
        let mut cell_members: HashMap<(i32, i32, i32, u32), Vec<usize>> = HashMap::new();
        for (index, v) in batch.vertices.iter().enumerate() {
            if v.billboard <= 0.5 || v.size[0].max(v.size[1]) < 20.0 {
                continue;
            }
            let key = (
                (v.position[0] / cell).floor() as i32,
                (v.position[1] / cell).floor() as i32,
                (v.position[2] / cell).floor() as i32,
                (v.uv_rect[2].clamp(0.0, 1.0) * 4.0) as u32,
            );
            cell_members.entry(key).or_default().push(index);
        }

        // Decide which vertices fold away. The first MAX lobes survive;
        // every further lobe in the same cell merges into the second one.
        let mut fold_into: HashMap<usize, usize> = HashMap::new();
        for members in cell_members.values() {
            if members.len() <= MAX_VOLUMETRIC_LOBES_PER_CELL {
                continue;
            }
            let target = members[1];
            for &index in &members[MAX_VOLUMETRIC_LOBES_PER_CELL..] {
                fold_into.insert(index, target);
            }
        }
        if fold_into.is_empty() {
            continue;
        }

        // Apply folds in scan order so repeated merges accumulate onto the
        // same survivor deterministically, capping growth against each
        // survivor's initial size rather than compounding per fold.
        let initial_sizes: HashMap<usize, [f32; 2]> = fold_into
            .values()
            .copied()
            .map(|t| (t, batch.vertices[t].size))
            .collect();
        let mut order: Vec<(usize, usize)> = fold_into.iter().map(|(&a, &t)| (a, t)).collect();
        order.sort_unstable();
        for (index, target) in order {
            let add = batch.vertices[index];
            let survivor = &mut batch.vertices[target];
            let a_old = survivor.alpha.clamp(0.0, 1.0);
            let a_add = add.alpha.clamp(0.0, 1.0);
            let a_out = (1.0 - (1.0 - a_old) * (1.0 - a_add * 0.55)).min(1.0);
            // Energy-weighted color: the denser lobe dominates the mixture.
            let e_old = a_old.max(1e-4);
            let e_add = (a_add * 0.55).max(1e-4);
            for channel in 0..3 {
                survivor.color[channel] = ((survivor.color[channel] * e_old
                    + add.color[channel] * e_add)
                    / (e_old + e_add))
                    .min(1.0);
            }
            let original_size = initial_sizes[&target];
            survivor.size[0] = survivor.size[0].max(add.size[0]).min(original_size[0] * 1.15);
            survivor.size[1] = survivor.size[1].max(add.size[1]).min(original_size[1] * 1.15);
            survivor.alpha = a_out;
        }

        // Remove folded vertices, preserving the exact relative order of
        // the survivors.
        let mut write = 0usize;
        for read in 0..batch.vertices.len() {
            if fold_into.contains_key(&read) {
                continue;
            }
            if write != read {
                batch.vertices[write] = batch.vertices[read];
            }
            write += 1;
        }
        batch.vertices.truncate(write);
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct PreparedParticleBatch {
    heat: Option<HeatSource>,
    impact: Option<Impact>,
    plume_base: Option<f32>,
    emits_heat: bool,
    pub(super) shader_type: ParticleShaderType,
    pub(super) field: FieldShader,
    pub(super) verify_artwork: bool,
    pub(super) texture_name: String,
    pub(super) vertices: Vec<ParticleVertex>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParticleRenderFrame {
    preloaded_texture_assets: Arc<[String]>,
    pub(super) uniforms: ParticleUniforms,
    pub(super) batches: Vec<PreparedParticleBatch>,
    pub(super) particles_rendered: usize,
    /// C++ W3DParticleSys.cpp:328 — capped source point-group count (not layer instances).
    pub(super) source_particle_count: usize,
    pub(super) preparation_time: std::time::Duration,
    pub(super) scatter: SurfacePulses,
    heat_smudges: Vec<crate::effects::heat_haze::HeatHazeSmudge>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum HeatSource {
    Jet,
    Wreck,
}

impl HeatSource {
    fn from_system(system: &ParticleSystem) -> Option<Self> {
        let info = system.info();
        let template = system.template();
        if info.particle_type != ParticleType::Particle || info.is_ground_aligned
            || template.field_shader != FieldShader::Auto
            || info.shader_type != ParticleShaderType::Additive
        {
            return None;
        }
        let named = |a: &str, b: &str| template.name().eq_ignore_ascii_case(a)
            || template.name().eq_ignore_ascii_case(b);
        if info.particle_type_name.eq_ignore_ascii_case("EXLnzFlar2.tga")
            && named("JetExhaust", "CINE_U06_JetExhaust")
        {
            Some(Self::Jet)
        } else if info.particle_type_name.eq_ignore_ascii_case("EXexplo03.tga")
            && named("SmolderingFire", "SmolderingFireTower")
        {
            Some(Self::Wreck)
        } else {
            None
        }
    }
}

impl ParticleRenderer {
    /// Main camera only. Resolve texture overrides before lighting the world,
    /// using the same upload cache as the later sprite draw.
    pub fn scene_accents(
        &mut self,
        frame: &mut ParticleRenderFrame,
        mirror: Option<&mut ParticleRenderFrame>,
        authored: &[crate::fx_list::DisplayDynamicLight],
        tick: u32,
        heat: bool,
    ) -> Vec<crate::fx_list::DisplayDynamicLight> {
        let lights = frame.scene_accents(authored, tick, heat, |name| {
            self.ensure_authored_texture_loaded(name);
            self.retail_field_textures.contains(name)
        });
        // A reflected particle receives the same world light. Do not emit
        // another flash, reselect sources or duplicate heat distortion.
        if let Some(mirror) = mirror {
            mirror.scatter = frame.scatter;
        }
        lights
    }
}

impl ParticleRenderFrame {
    fn scene_accents(
        &mut self,
        authored: &[crate::fx_list::DisplayDynamicLight],
        tick: u32,
        heat: bool,
        mut retail: impl FnMut(&str) -> bool,
    ) -> Vec<crate::fx_list::DisplayDynamicLight> {
        use crate::fx_list::DisplayDynamicLight;
        use crate::effects::heat_haze::HeatHazeSmudge;
        let mut lights: Vec<DisplayDynamicLight> = Vec::new();
        let heat_limit = self.heat_smudges.len() + 12;
        // Bound synthetic emitters separately from the authored scene.
        const MAX_ACCENTS: usize = 12;
        for batch in &self.batches {
            let fireball = batch.field == FieldShader::Fireball;
            let burst = fireball || matches!(batch.field, FieldShader::Burst { .. });
            // Shared combustion materials used to glow without lighting the
            // ground or their own smoke. Exclude additive fog conversions.
            let combustion = batch.emits_heat && matches!(batch.field, FieldShader::Combustion { .. });
            let luminous = batch.verify_artwork
                && (burst || combustion || matches!(batch.field, FieldShader::Flame { .. }));
            let shimmer = heat && (batch.heat.is_some() || (burst && batch.verify_artwork)) && self.heat_smudges.len() < heat_limit;
            if !(shimmer || (luminous && lights.len() < MAX_ACCENTS)) || !retail(&batch.texture_name) {
                continue;
            }
            // One representative per emitter. Old, transparent debris cannot
            // keep a flash alive. No scene tick, snapshot or RNG is consumed.
            let Some((v, strength)) = batch.vertices.iter().filter_map(|v| {
                let age = v.uv_rect[2].clamp(0., 1.);
                let envelope = if burst {
                    (1. - age * 1.8).max(0.).powi(2)
                } else if combustion {
                    (1. - age).powi(2)
                } else {
                    1.
                };
                // W3D additive emitters animate RGB and can leave all alpha keys zero.
                let power = v.color[0] * envelope * if burst { 1. } else { v.color[3] };
                (v.size[0].is_finite() && v.size[0] > 0. && Vec3::from(v.position).is_finite()
                    && power.is_finite() && power > 0.015).then_some((v, power.min(1.)))
            }).max_by(|a, b| a.1.total_cmp(&b.1)) else { continue };
            let mut composed = *v;
            batch.compose_vertex(&mut composed);
            let v = &composed;
            let mut pos = Vec3::from(v.position);
            let phase = tick as f32 * 0.32 + pos.x * 0.077 + pos.y * 0.09;
            if shimmer {
                let jet = batch.heat == Some(HeatSource::Jet);
                let size = (v.size[0] * 1.8).clamp(4., if fireball { 96. } else { 34. });
                let center = if jet { pos } else { pos + Vec3::Z * (size * 0.37) };
                self.heat_smudges.push(HeatHazeSmudge {
                    world_pos: center.to_array(), size,
                    offset: [0.057 * phase.sin(), 0.035 * phase.cos()],
                    opacity: strength * if jet { 0.32 } else { 0.22 },
                });
            }
            if !luminous || lights.len() >= MAX_ACCENTS { continue; }
            let range = if fireball { (v.size[0] * 3.2).clamp(88., 280.) }
                        else if burst || combustion { (v.size[0] * 2.4).clamp(28., 96.) }
                        else { (v.size[0] * 1.7).clamp(22., 52.) };
            pos.z += range * 0.12;
            if authored.iter().chain(&lights).any(|l| l.enabled &&
                Vec3::from(l.pos).distance(pos) < 0.42 * range.min(l.far_atten_end)) {
                continue;
            }
            let tint = if fireball {
                Vec3::new(1., 0.87, 0.65).lerp(Vec3::new(0.86, 0.32, 0.09), 1. - strength)
            } else if burst || combustion { Vec3::new(0.64, 0.32, 0.11) }
                else { Vec3::new(0.21, 0.085, 0.023) * (0.91 + 0.09 * phase.sin()) };
            let color = (tint * strength).to_array();
            lights.push(DisplayDynamicLight {
                pos: pos.to_array(), color, far_atten_start: range * 0.18,
                far_atten_end: range, increase_frames: 0, decay_frames: 0,
                cur_increase_frames: 0, cur_decay_frames: 0,
                target_color: color, target_far_atten_end: range,
                decay_range: false, decay_color: false, far_attenuation: true, enabled: true,
            });
        }
        // Use the same short-lived lights as the terrain. Rebuild on every
        // submission so paused frames and camera changes never accumulate tint.
        self.scatter = SurfacePulses::collect(authored.iter().chain(&lights), self.uniforms.camera_position);
        lights
    }

    /// Native frame preparation owns its SMUD output. No process manager,
    /// TLS, active-client lookup, or ambient random stream is consulted.
    pub fn prepare_owned(
        systems: &[&ParticleSystem],
        uniforms: &ParticleUniforms,
        use_heat: bool,
        random: &mut dyn FnMut(f32, f32) -> f32,
    ) -> Self {
        let started = crate::ClientInstant::now();
        let mut frame = Self {
            preloaded_texture_assets: Arc::default(),
            uniforms: *uniforms,
            batches: Vec::new(),
            particles_rendered: 0,
            source_particle_count: 0,
            preparation_time: std::time::Duration::ZERO,
            scatter: Default::default(),
            heat_smudges: Vec::new(),
        };
        for system in systems {
            if matches!(
                system.info().particle_type,
                ParticleType::Invalid | ParticleType::Drawable
            ) {
                continue;
            }
            if system_is_heat_smudge(system) {
                if use_heat {
                    for particle in system
                        .particles()
                        .iter()
                        .filter(|particle| particle.is_draw_alive())
                    {
                        // Preserve two source draws even for an invisible-size
                        // smudge; collection filters after authored generation.
                        let offset = [random(-0.06, 0.06), random(-0.03, 0.03)];
                        if particle.size > 0. && particle.alpha > 0. {
                            frame
                                .heat_smudges
                                .push(crate::effects::heat_haze::HeatHazeSmudge {
                                    world_pos: [
                                        particle.position.x,
                                        particle.position.y,
                                        particle.position.z,
                                    ],
                                    size: particle.size,
                                    offset,
                                    opacity: particle.alpha,
                                });
                        }
                    }
                }
            } else {
                frame.collect_system_particles(system, uniforms.camera_position);
            }
        }
        coalesce_overlapping_volumetric_lobes(&mut frame.batches);
        frame.preparation_time = started.elapsed();
        frame
    }

    /// Call at the existing DoParticles phase after culling, using the
    /// receiving client's explicit smudge owner. SMUD reset and RNG
    /// consumption retain their original order relative to each system.
    pub fn prepare_with_smudge_manager(
        systems: &[&ParticleSystem],
        uniforms: &ParticleUniforms,
        client_random: &mut game_engine::common::random_value::RandomState,
        smudge_manager: &Arc<std::sync::Mutex<crate::system::smudge::SmudgeManager>>,
    ) -> Self {
        let preparation_started = crate::ClientInstant::now();
        begin_particle_heat_smudge_frame_on(smudge_manager);
        let mut frame = Self {
            preloaded_texture_assets: Arc::default(),
            uniforms: *uniforms,
            batches: Vec::new(),
            particles_rendered: 0,
            source_particle_count: 0,
            preparation_time: std::time::Duration::ZERO,
            scatter: Default::default(),
            heat_smudges: Vec::new(),
        };
        for system in systems {
            frame.collect_system_particles_with_smudge_manager(
                system,
                uniforms.camera_position,
                &mut |lo, hi| client_random.next_real(lo, hi),
                smudge_manager,
            );
        }
        frame.heat_smudges = smudge_manager
            .lock()
            .map(|manager| {
                crate::effects::heat_haze::collect_heat_haze_smudges(
                    &manager.collect_used_smudges(),
                )
            })
            .unwrap_or_default();
        coalesce_overlapping_volumetric_lobes(&mut frame.batches);
        frame.preparation_time = preparation_started.elapsed();
        frame
    }

    /// Ownerless harness compatibility for the original ambient manager.
    pub fn prepare(
        systems: &[&ParticleSystem],
        uniforms: &ParticleUniforms,
        client_random: &mut game_engine::common::random_value::RandomState,
    ) -> Self {
        Self::prepare_with_smudge_manager(
            systems,
            uniforms,
            client_random,
            &get_smudge_manager(),
        )
    }

    pub fn heat_smudges(&self) -> &[crate::effects::heat_haze::HeatHazeSmudge] {
        &self.heat_smudges
    }

    fn collect_system_particles_with_smudge_manager(
        &mut self,
        system: &ParticleSystem,
        camera_position: [f32; 3],
        random: &mut dyn FnMut(f32, f32) -> f32,
        smudge_manager: &Arc<std::sync::Mutex<crate::system::smudge::SmudgeManager>>,
    ) {
        let info = system.info();
        if matches!(
            info.particle_type,
            ParticleType::Invalid | ParticleType::Drawable
        ) {
            return;
        }
        // C++ DWORD "SMUD" prefix: convert visible particles
        // into heat smudges and continue — never submit as sprites
        // (`W3DParticleSys.cpp:142-172`).
        if system_is_heat_smudge(system) {
            let _ = feed_system_heat_smudges_on(system, random, smudge_manager);
            return;
        }
        self.collect_system_particles(system, camera_position);
    }

    /// Both callers already dispatched SMUD. Sprite collection requires
    /// neither a smudge manager nor access to the live presentation RNG.
    fn collect_system_particles(&mut self, system: &ParticleSystem, camera_position: [f32; 3]) {
        let info = system.info();
        if info.shader_type == ParticleShaderType::Invalid {
            return;
        }

        let field = sprite_shader(system);
        // Weapon exhaust uses the same optical artwork as beacons and jets.
        // Only the enhanced point pipeline interprets a negative phase as
        // motor light. Preserve the original size and tint for texture fallbacks.
        let motor_light = matches!(field, FieldShader::Glow { .. })
            && info.priority == ParticlePriorityType::WeaponTrail
            && system.template().field_shader == FieldShader::Auto
            && !info.is_ground_aligned
            && info.particle_type_name.get(..9).is_some_and(|s| s.eq_ignore_ascii_case("EXLnzFlar"));
        let cooling = if matches!(field, FieldShader::Burst { .. })
            && info.priority == ParticlePriorityType::WeaponExplosion
            && system.template().field_shader == FieldShader::Auto
        {
            weapon_burst_duration(info.start_size.max)
        } else {
            f32::INFINITY
        };
        let afterglow = matches!(field, FieldShader::Glow { .. })
            && system.template().field_shader == FieldShader::Auto
            && info.particle_type_name.eq_ignore_ascii_case("EXLnzFlar2.tga")
            && ["NukeFlare", "NukeGLAFlare", "NukeBaikonurFlare", "NukeCannonFlare"]
                .iter().any(|name| system.template().name().eq_ignore_ascii_case(name));
        let grit = matches!(field, FieldShader::Grit { .. }) && system.is_impact_grit();
        let fragment = if matches!(field, FieldShader::Grit { .. })
            && system.template().field_shader == FieldShader::Auto
        {
            system.fragment_material()
        } else {
            None
        };
        let heated = system.template().field_shader == FieldShader::Auto
            && ((fragment.is_some() && system.emits_hot_fragments())
                || (grit && !system.template().name().eq_ignore_ascii_case("InfantryMortarDebris")));
        let (motion, density) = match field {
            FieldShader::Mist { motion, density }
            | FieldShader::Plume { motion, density }
            | FieldShader::Grit { motion, density }
            | FieldShader::Ripple { motion, density }
            | FieldShader::Cutout { motion, density }
            | FieldShader::Soot { motion, density }
            | FieldShader::Beacon { motion, density }
            | FieldShader::Point { motion, density }
            | FieldShader::Puff { motion, density }
            | FieldShader::Glow { motion, density }
            | FieldShader::Spark { motion, density }
            | FieldShader::Wave { motion, density }
            | FieldShader::Combustion { motion, density }
            | FieldShader::Signal { motion, density }
            | FieldShader::Spray { motion, density }
            | FieldShader::Frost { motion, density }
            | FieldShader::Oil { motion, density }
            | FieldShader::Fragment { motion, density }
            | FieldShader::Foam { motion, density }
            | FieldShader::Burst { motion, density }
            | FieldShader::Flame { motion, density }
            | FieldShader::Radiance { motion, density } => (motion, density),
            _ => (1., 1.),
        };
        // Many luminous lobes are emitted at the same origin. Share the
        // exposure budget across each burst without touching particle state.
        let density = if field == FieldShader::Fireball {
            density / (1. + 0.055 * system.particle_count().saturating_sub(1) as f32).sqrt()
        } else {
            density
        };
        let texture_name = if info.particle_type_name.is_empty() {
            "default".to_string()
        } else {
            info.particle_type_name.clone()
        };

        // `W3DParticleSystemManager::doParticles` renders every live system
        // immediately in `m_allParticleSystemList` order.  Keep a separate
        // submission even when adjacent systems share a texture/shader.
        let mut batch = ParticleBatch::new(info.shader_type, texture_name);

        if info.particle_type == ParticleType::Streak {
            let before = batch.vertices.len();
            let source_before = system
                .particles()
                .iter()
                .filter(|p| p.is_draw_alive())
                .count();
            append_streak_polyline(&mut batch.vertices, system, field == FieldShader::Trail);
            self.particles_rendered += batch.vertices.len().saturating_sub(before);
            self.source_particle_count += source_before;
        } else if info.particle_type == ParticleType::VolumeParticle {
            // One bounded source group expands layer-major, not one complete
            // stack per particle. The 512-source cap does not cap layer instances.
            let source_count = system
                .particles()
                .iter()
                .filter(|p| p.is_draw_alive())
                .take(MAX_PARTICLES_PER_BATCH)
                .count();
            let before = batch.vertices.len();
            batch.add_volume_system(system, camera_position);
            self.particles_rendered += batch.vertices.len().saturating_sub(before);
            // C++ W3DParticleSys.cpp:328 adds the source `count`, not expanded layers.
            self.source_particle_count += source_count;
        } else {
            for particle in system.particles() {
                if !particle.is_draw_alive() {
                    continue;
                }
                match info.particle_type {
                    ParticleType::Particle if field != FieldShader::Classic => {
                        if batch.vertices.len() >= MAX_PARTICLES_PER_BATCH {
                            break;
                        }
                        let mut vertex = particle_billboard_vertex(particle, system);
                        // The field shader uses full UVs. Reuse the atlas
                        // attribute for stable phase and normalized simulation
                        // age. Pauses, save/load and extra presents stay still.
                        let seed = particle.personality.wrapping_mul(0x9e37_79b9)
                            ^ particle.create_timestamp.wrapping_mul(0x85eb_ca6b);
                        let age = particle.lifetime.saturating_sub(particle.lifetime_left);
                        vertex.uv_rect = [
                            (seed & 65535) as f32 / 65536.,
                            (seed >> 16) as f32 / 65536.,
                            motion * age as f32 / particle.lifetime.max(1) as f32,
                            density,
                        ];
                        if cooling.is_finite() {
                            let hot_frames = cooling.min(particle.lifetime.max(1) as f32);
                            vertex.uv_rect[2] = age as f32 / hot_frames;
                            // Keep the first flash, then let the surrounding smoke show through.
                            vertex.uv_rect[3] *= 1. - 0.54 * (vertex.uv_rect[2] * 4.).min(1.);
                        }
                        if motor_light {
                            vertex.uv_rect[0] = -1. - vertex.uv_rect[0];
                        }
                        if afterglow {
                            // Short optical afterglow independent of the long smoke lifetime.
                            vertex.uv_rect[3] *= 0.58 / (1. + (age as f32 / 17.).powi(2));
                        }
                        if matches!(field, FieldShader::Spark { .. }) && vertex.billboard > 0.5 {
                            let local = impact::sprite_travel(&self.uniforms, vertex.rotation, particle.velocity);
                            let trail = (local / particle.size.max(0.01)).clamp_length_max(1.);
                            vertex.uv_rect[..2].copy_from_slice(&trail.to_array());
                        }
                        if grit || fragment.is_some() {
                            vertex.uv_rect[1] = particle.fineness();
                            if heated {
                                if fragment.is_some() {
                                    impact::heat_fragment(&mut vertex, particle, &self.uniforms, age);
                                } else {
                                    impact::heat_grain(&mut vertex, particle, &self.uniforms, age);
                                }
                            }
                            if grit {
                                // The retail MortarDebris alpha ramp ends at 150,
                                // fifty ticks after its entire burst expires. Stagger
                                // the visible tail without changing lifetime or RNG.
                                if particle.lifetime > 1 {
                                    let remaining = particle.lifetime_left.saturating_sub(1) as f32;
                                    let tail = particle.lifetime as f32 * if particle.resting_normal.is_some() {
                                        0.22 + 0.20 * vertex.uv_rect[0]
                                    } else {
                                        0.06 + 0.08 * vertex.uv_rect[0]
                                    };
                                    let t = (remaining / tail).min(1.);
                                    vertex.uv_rect[3] *= t * t * (3. - 2. * t);
                                }
                            }
                            if let Some(n) = particle.resting_normal {
                                // Carry the solver's contact through preparation. A
                                // second bare-heightmap query would lose raised decks.
                                vertex.contact_plane = [n.x, n.y, n.z, 1.];
                            }
                        }
                        batch.vertices.push(vertex);
                    }
                    ParticleType::Particle => batch.add_particle(particle, system),
                    ParticleType::VolumeParticle
                    | ParticleType::Streak
                    | ParticleType::Invalid
                    | ParticleType::Drawable
                    | ParticleType::Smudge => continue,
                }
                self.particles_rendered += 1;
                self.source_particle_count += 1;
            }
        }

        // C++ skips texture lookup and draw submission for an empty system.
        if !batch.vertices.is_empty() {
            self.batches.push(PreparedParticleBatch {
                heat: HeatSource::from_system(system),
                plume_base: matches!(field, FieldShader::Plume { .. }).then(|| system.position().z),
                emits_heat: matches!(system.template().artwork_shader, FieldShader::Combustion { .. }),
                impact: if matches!(field, FieldShader::Burst { .. }) && system.template().field_shader == FieldShader::Auto {
                    let structure = system.template().name().get(..9).is_some_and(|s| s.eq_ignore_ascii_case("Structure"));
                    Some(Impact::Burst { structure })
                } else if let Some(material) = fragment {
                    let size = system.info().start_size;
                    let max_size = size.max.max(size.min);
                    let origin = system.position();
                    let burst_age = system.particles().front().filter(|_| heated)
                        .map(|p| p.lifetime.saturating_sub(p.lifetime_left));
                    let energy = impact::burst_energy(system.info());
                    Some(Impact::Fragment { max_size, material, origin, burst_age, energy })
                } else if grit && system.template().field_shader == FieldShader::Auto {
                    let origin = system.position();
                    let burst_age = system.particles().front().filter(|_| heated)
                        .map(|p| p.lifetime.saturating_sub(p.lifetime_left));
                    let energy = impact::burst_energy(system.info());
                    Some(Impact::Grains { origin, burst_age, energy })
                } else if matches!(field, FieldShader::Plume { .. }) {
                    impact::ImpactDust::observe(system).map(Impact::Dust)
                } else { None },
                shader_type: batch.shader_type,
                field,
                verify_artwork: field != FieldShader::Classic
                    && system.template().field_shader == FieldShader::Auto,
                texture_name: batch.texture_name,
                vertices: batch.vertices,
            });
        }
    }
}

#[cfg(test)]
mod owned_info_tests {
    use super::*;
    use crate::system::particle_sys::ParticleInfo;

    #[test]
    fn only_weapon_optics_get_a_compact_motor_and_classic_restores_the_atlas() {
        let render = |priority, original| {
            let mut template = ParticleSystemTemplate::new("Optics".into());
            template.artwork_shader = FieldShader::Glow { motion: 1., density: 1. };
            let info = template.info_mut();
            info.priority = priority;
            info.particle_type_name = "EXLnzFlar2.tga".into();
            info.particle_type = ParticleType::Particle;
            info.shader_type = ParticleShaderType::Additive;
            info.is_ground_aligned = false;
            let mut system = ParticleSystem::new_with_random(
                Arc::new(template), 1, false, &mut |lo, _| lo,
            );
            let mut p = Particle::new(&ParticleInfo::default(), 7, 60);
            p.lifetime = 3;
            p.lifetime_left = 2;
            p.size = 80.;
            system.push_particle(p);
            let mut frame = ParticleRenderFrame::prepare_owned(
                &[&system], &ParticleUniforms::default(), false, &mut |_, _| unreachable!(),
            );
            frame.apply_sprite_preferences(original, false);
            frame.batches[0].vertices[0]
        };
        let motor = render(ParticlePriorityType::WeaponTrail, false);
        assert!(motor.uv_rect[0] < 0.);
        assert!(render(ParticlePriorityType::Critical, false).uv_rect[0] >= 0.);
        let classic = render(ParticlePriorityType::WeaponTrail, true);
        assert_eq!(classic.size, [80.; 2]);
        assert_eq!(classic.uv_rect, [0., 0., 1., 1.]);
    }

    #[test]
    fn custom_mist_requires_an_additive_ground_sprite() {
        let mut template = ParticleSystemTemplate::new("MapCloud".into());
        let mist = FieldShader::Mist { motion: 0.6, density: 0.85 };
        template.field_shader = mist;
        let info = template.info_mut();
        info.particle_type_name = "MapMask.tga".into();
        info.particle_type = ParticleType::Particle;
        info.shader_type = ParticleShaderType::Additive;
        info.is_ground_aligned = true;
        let resolve = |template: &ParticleSystemTemplate| {
            let system = ParticleSystem::new_with_random(
                Arc::new(template.clone()), 1, false, &mut |lo, _| lo,
            );
            sprite_shader(&system)
        };
        assert_eq!(resolve(&template), mist);
        template.info_mut().is_ground_aligned = false;
        assert_eq!(resolve(&template), FieldShader::Classic);
        template.info_mut().is_ground_aligned = true;
        template.info_mut().shader_type = ParticleShaderType::Alpha;
        assert_eq!(resolve(&template), FieldShader::Classic);
    }

    fn impact_sprite(
        name: &str,
        texture: &str,
        blend: ParticleShaderType,
        ground: bool,
    ) -> ParticleSystem {
        impact_sprite_with_artwork(name, texture, blend, ground, FieldShader::Classic)
    }

    fn impact_sprite_with_artwork(
        name: &str,
        texture: &str,
        blend: ParticleShaderType,
        ground: bool,
        artwork: FieldShader,
    ) -> ParticleSystem {
        impact_sprite_with_size(name, texture, blend, ground, artwork, 10.)
    }

    fn impact_sprite_with_size(
        name: &str,
        texture: &str,
        blend: ParticleShaderType,
        ground: bool,
        artwork: FieldShader,
        size: f32,
    ) -> ParticleSystem {
        let mut template = ParticleSystemTemplate::new(name.into());
        template.artwork_shader = artwork;
        let info = template.info_mut();
        // Generic artwork fixtures use lifetime phase. Weapon explosions have a shorter heat clock.
        info.priority = ParticlePriorityType::Critical;
        info.particle_type_name = texture.into();
        info.particle_type = ParticleType::Particle;
        info.shader_type = blend;
        info.is_ground_aligned = ground;
        info.start_size.min = size;
        info.start_size.max = size;
        let mut system =
            ParticleSystem::new_with_random(Arc::new(template), 1, false, &mut |lo, _| lo);
        let mut particle = Particle::new(&ParticleInfo::default(), 7, 60);
        particle.lifetime = 100;
        particle.lifetime_left = 75;
        particle.size = size;
        particle.position = Vec3::new(3., 5., 7.);
        system.push_particle(particle);
        system
    }

    #[test]
    fn excavation_uses_the_cold_contact_mask() {
        let mut template = ParticleSystemTemplate::new("DozerDirtFall".into());
        let info = template.info_mut();
        info.particle_type_name = "EXDirtDebris.tga".into();
        info.particle_type = ParticleType::Particle;
        info.shader_type = ParticleShaderType::Alpha;
        info.gravity = -0.5;
        let soil = ParticleSystem::new_with_random(Arc::new(template), 1, false, &mut |lo, _| lo);
        assert!(matches!(sprite_shader(&soil), FieldShader::Grit { .. }));
        assert!(!soil.is_impact_grit() && !soil.emits_hot_fragments());
    }

    #[test]
    fn fragment_material_covers_vehicle_and_structure_debris_without_claiming_soil() {
        use generals_sim::material::Material;
        use ParticleShaderType::{Alpha, AlphaTest};
        for (name, texture, blend, expected) in [
            ("TankStruckDebris", "EXDrtExp01.tga", Alpha, Some(Material::Metal)),
            ("JetDebris", "EXDrtExp01.tga", AlphaTest, Some(Material::Metal)),
            ("OverlordTankExplosionDebris", "EXDirtDebris.tga", AlphaTest, Some(Material::Metal)),
            ("StructureExplosionDebris", "EXDirtDebris.tga", AlphaTest, Some(Material::Concrete)),
            ("StructureExplosionSmallDebris", "EXDirtDebris.tga", AlphaTest, Some(Material::Concrete)),
            ("StructureDamagedDebris", "EXDrtExp01.tga", Alpha, Some(Material::Concrete)),
            ("MortarDebris", "EXDrtExp01.tga", Alpha, None),
            ("AvalncheExplosionDebris", "EXDrtExp01.tga", Alpha, None),
            ("TankStruckDebris", "Replacement.tga", Alpha, None),
        ] {
            let system = impact_sprite(name, texture, blend, false);
            assert_eq!(system.fragment_material(), expected, "{name}");
        }
        let jet = impact_sprite("JetDebris", "EXDrtExp01.tga", AlphaTest, false);
        assert!(matches!(sprite_shader(&jet), FieldShader::Grit { .. }));
        assert!(impact_sprite("TankStruckDebris", "EXDrtExp01.tga", Alpha, false).emits_hot_fragments());
        assert!(impact_sprite("StructureExplosionDebris", "EXDirtDebris.tga", AlphaTest, false).emits_hot_fragments());
        assert!(!impact_sprite("CarCrushDebris", "EXDrtExp01.tga", Alpha, false).emits_hot_fragments());
        assert!(!impact_sprite("StructureDamagedDebris", "EXDrtExp01.tga", Alpha, false).emits_hot_fragments());
    }

    #[test]
    fn tank_struck_sparks_keep_their_brief_directional_highlight_and_classic_is_unchanged() {
        let mut system = impact_sprite_with_artwork(
            "TankStruckSparks", "EXSpark02.tga", ParticleShaderType::Additive, false,
            FieldShader::Spark { motion: 1., density: 1. },
        );
        {
            let particle = &mut system.particles_mut()[0];
            particle.lifetime = 5;
            particle.lifetime_left = 3;
            particle.velocity = Vec3::new(2., 0., 1.);
        }
        let uniforms = ParticleUniforms::default();
        let mut frame = ParticleRenderFrame::prepare_owned(
            &[&system], &uniforms, false, &mut |_, _| unreachable!(),
        );
        assert!(matches!(frame.batches[0].field, FieldShader::Spark { .. }));
        let uv = frame.batches[0].vertices[0].uv_rect;
        assert!(uv[0] > 0. && uv[1].abs() < 0.001, "spark travel lane: {uv:?}");
        assert!((uv[2] - 0.4).abs() < 0.001, "five-tick highlight age: {uv:?}");
        frame.apply_sprite_preferences(true, false);
        assert_eq!(frame.batches[0].vertices[0].uv_rect, [0., 0., 1., 1.]);
    }

    #[test]
    fn crushed_metal_fragments_stay_cold() {
        use crate::terrain::scorch_mesh::ImpactSurface;
        let mut system = impact_sprite("CarCrushDebris", "EXDrtExp01.tga", ParticleShaderType::Alpha, false);
        {
            let particle = &mut system.particles_mut()[0];
            particle.personality = 2;
            particle.create_timestamp = 0;
            particle.lifetime = 25;
            particle.lifetime_left = 20;
            particle.size = 7.5;
            particle.velocity = Vec3::new(1.5, 0.25, 0.0);
            particle.last_position = particle.position - particle.velocity;
        }
        let mut frame = ParticleRenderFrame::prepare_owned(
            &[&system], &ParticleUniforms::default(), false, &mut |_, _| unreachable!(),
        );
        assert!(matches!(frame.batches[0].impact, Some(Impact::Fragment { material: generals_sim::material::Material::Metal, .. })));
        frame.apply_impact_surfaces(|_, _| ImpactSurface::Concrete);
        let vertex = frame.batches[0].vertices[0];
        assert_eq!(vertex.color[3], 1.);
        assert!(vertex.color[2] > vertex.color[0]);
    }

    #[test]
    fn tank_struck_metal_debris_becomes_heated_steel_fragments_and_classic_is_unchanged() {
        use crate::terrain::scorch_mesh::ImpactSurface;
        let mut system = impact_sprite("TankStruckDebris", "EXDrtExp01.tga", ParticleShaderType::Alpha, false);
        {
            let particle = &mut system.particles_mut()[0];
            particle.personality = 2;
            particle.create_timestamp = 0;
            particle.lifetime = 15;
            particle.lifetime_left = 10;
            particle.size = 30.;
            particle.velocity = Vec3::new(1.5, 0.25, 0.0);
            particle.last_position = particle.position - particle.velocity;
        }
        let uniforms = ParticleUniforms::default();
        let prepare = |system: &ParticleSystem| ParticleRenderFrame::prepare_owned(
            &[system], &uniforms, false, &mut |_, _| unreachable!(),
        );
        let mut frame = prepare(&system);
        assert!(matches!(frame.batches[0].field, FieldShader::Grit { .. }));
        assert!(matches!(frame.batches[0].impact, Some(Impact::Fragment { material: generals_sim::material::Material::Metal, .. })));
        assert!(frame.batches[0].vertices[0].color[3] > 1.);

        let mut classic = prepare(&system);
        classic.apply_sprite_preferences(true, false);
        let before = classic.batches.clone();
        classic.apply_impact_surfaces(|_, _| ImpactSurface::Sand);
        assert_eq!(classic.batches, before);

        let mut gentle = prepare(&system);
        gentle.apply_sprite_preferences(false, true);
        assert_eq!(gentle.batches[0].vertices[0].color[3], 1.);
        gentle.apply_impact_surfaces(|_, _| ImpactSurface::Sand);
        assert_eq!(gentle.batches[0].vertices[0].color[3], 1.);

        let samples = std::cell::Cell::new(0);
        frame.apply_impact_surfaces(|_, _| {
            samples.set(samples.get() + 1);
            ImpactSurface::Sand
        });
        // One lookup per hot burst: only to find water to ring.
        assert_eq!(samples.get(), 1);
        let v = frame.batches[0].vertices[0];
        assert!((2.4..4.8).contains(&v.size[0]), "metal shard width: {}", v.size[0]);
        assert!(v.size[1] < v.size[0] * 0.7, "metal shard size: {:?}", v.size);
        assert!(v.color[2] > v.color[0], "heat-tempered steel color: {:?}", v.color);
        assert!(v.color[3] > 1., "impact heat should survive cooling resolution");
    }

    #[test]
    fn structure_explosion_debris_becomes_masonry_fragments_and_damage_stays_cool() {
        use crate::terrain::scorch_mesh::ImpactSurface;
        use generals_sim::material::Material;
        let prepare = |system: &ParticleSystem| ParticleRenderFrame::prepare_owned(
            &[system], &ParticleUniforms::default(), false, &mut |_, _| unreachable!(),
        );
        let hot_particle = |system: &mut ParticleSystem| {
            let particle = &mut system.particles_mut()[0];
            particle.personality = 2;
            particle.create_timestamp = 0;
            particle.lifetime = 15;
            particle.lifetime_left = 10;
            particle.size = 30.;
            particle.velocity = Vec3::new(1.5, 0.25, 0.0);
            particle.last_position = particle.position - particle.velocity;
        };

        // The explosion hurls heated masonry: pale neutral mineral fragments,
        // chunky rather than flaked, never the blue of heat-tempered steel
        // and never the brown of thrown soil.
        let mut system = impact_sprite(
            "StructureExplosionDebris", "EXDirtDebris.tga", ParticleShaderType::AlphaTest, false,
        );
        hot_particle(&mut system);
        let mut frame = prepare(&system);
        assert!(matches!(frame.batches[0].field, FieldShader::Grit { .. }));
        assert!(matches!(
            frame.batches[0].impact,
            Some(Impact::Fragment { material: Material::Concrete, .. })
        ));
        let mut classic = prepare(&system);
        classic.apply_sprite_preferences(true, false);
        let before = classic.batches.clone();
        classic.apply_impact_surfaces(|_, _| ImpactSurface::Sand);
        assert_eq!(classic.batches, before);
        frame.apply_impact_surfaces(|_, _| ImpactSurface::Sand);
        let v = frame.batches[0].vertices[0];
        assert!(v.color[0] > v.color[2], "masonry is warm-neutral, never steel blue: {:?}", v.color);
        assert!(
            v.color[0] - v.color[2] < 0.12,
            "masonry is nearly neutral, never saturated soil brown: {:?}", v.color,
        );
        assert!(v.color[3] > 1., "the explosion flash catches fast fragments");
        assert!(v.size[1] >= v.size[0] * 0.45, "masonry breaks into chunks, not flakes: {:?}", v.size);

        // Debris shed by mechanical damage is the same masonry, but cold.
        let mut damaged = impact_sprite(
            "StructureDamagedDebris", "EXDrtExp01.tga", ParticleShaderType::Alpha, false,
        );
        hot_particle(&mut damaged);
        let mut frame = prepare(&damaged);
        assert!(matches!(
            frame.batches[0].impact,
            Some(Impact::Fragment { material: Material::Concrete, .. })
        ));
        frame.apply_impact_surfaces(|_, _| ImpactSurface::Sand);
        let v = frame.batches[0].vertices[0];
        assert_eq!(v.color[3], 1.);
        assert!(v.color[0] > v.color[2], "cold masonry stays warm-neutral: {:?}", v.color);
    }

    #[test]
    fn field_shader_combustion_cools_and_additive_fog_stays_dark() {
        let sprite = impact_sprite("Explosion", "EXexplo03.tga", ParticleShaderType::Additive, false);
        let mut frame = ParticleRenderFrame::prepare_owned(
            &[&sprite], &ParticleUniforms::default(), false, &mut |_, _| panic!("unexpected RNG"),
        );
        let batch = &mut frame.batches[0];
        batch.field = FieldShader::Combustion { motion: 1., density: 1. };
        batch.vertices[0].color = [1.; 4];
        batch.emits_heat = false;
        assert!(frame.scene_accents(&[], 1, false, |_| true).is_empty());
        frame.batches[0].emits_heat = true;
        assert_eq!(frame.scene_accents(&[], 1, false, |_| true).len(), 1);
        frame.batches[0].vertices[0].uv_rect[2] = 0.99;
        assert!(frame.scene_accents(&[], 2, false, |_| true).is_empty());
    }

    #[test]
    fn field_shader_scene_accents_obey_artwork_budget_and_existing_lights() {
        use ParticleShaderType::Additive;
        let burst = impact_sprite("Explosion", "EXexplo03.tga", Additive, false);
        let fire = impact_sprite("FireLarge01", "EXFire01.tga", Additive, false);
        let jet = impact_sprite("JetExhaust", "EXLnzFlar2.tga", Additive, false);
        let wreck = impact_sprite("SmolderingFire", "EXexplo03.tga", Additive, false);
        let mut frame = ParticleRenderFrame::prepare_owned(
            &[&burst, &fire, &jet, &wreck], &ParticleUniforms::default(), false,
            &mut |_, _| panic!("unexpected RNG"),
        );
        for b in &mut frame.batches {
            b.vertices[0].alpha = 0.;
            b.vertices[0].color = [1.; 4];
        }
        assert!(frame.scene_accents(&[], 1, true, |_| false).is_empty());
        assert!(frame.heat_smudges.is_empty());
        let lights = frame.scene_accents(&[], 1, false, |_| true);
        assert_eq!(lights.len(), 1);
        let flash = frame.scatter;
        assert_eq!(flash.lights[0].rgb[..3], lights[0].color);
        assert_eq!(flash.lights[1], ScatterLight::default());
        let mut invalid = lights[0].clone();
        invalid.far_atten_end = f32::NAN;
        frame.scene_accents(&[invalid], 1, false, |_| false);
        assert_eq!(frame.scatter, SurfacePulses::default());
        assert!(frame.heat_smudges.is_empty());
        assert!(frame.scene_accents(&lights, 1, true, |_| true).is_empty());
        assert_eq!(frame.scatter, flash);
        assert_eq!(frame.heat_smudges.len(), 3);
        assert!(frame.heat_smudges[2].world_pos[2] > frame.heat_smudges[1].world_pos[2]);
        frame.batches[0].vertices[0].uv_rect[2] = 0.9;
        let fire_only = frame.scene_accents(&[], 1, false, |_| true);
        assert_eq!(fire_only.len(), 1);
        assert_ne!(fire_only, frame.scene_accents(&[], 2, false, |_| true));
        let sources = frame.batches.clone();
        for i in 1..16 {
            for mut b in sources.clone() {
                b.vertices[0].position[0] += i as f32 * 100.;
                frame.batches.push(b);
            }
        }
        frame.heat_smudges.clear();
        assert_eq!(frame.scene_accents(&[], 1, true, |_| true).len(), 12);
        assert_eq!(frame.heat_smudges.len(), 12);
    }

    #[test]
    fn large_cloud_stages_respect_artwork_and_classic_preferences() {
        use ParticleShaderType::{Additive, Alpha};
        for (name, image, blend, expected) in [
            ("NukeMushroomExplosion", "EXexplo03.tga", Additive, FieldShader::Fireball),
            ("NukeGLAMushroomStem", "EXCloud01.tga", Alpha, FieldShader::Column),
            ("NukeMushroomCloudRing", "EXCloud01.tga", Alpha, FieldShader::Crown),
            ("NukeShockwave", "EXCloud01.tga", Alpha, FieldShader::DustFront),
        ] {
            let system = impact_sprite(name, image, blend, false);
            assert_eq!(sprite_shader(&system), expected);
            assert_eq!(sprite_shader(&impact_sprite(name, "Custom.tga", blend, false)), FieldShader::Classic);
            assert_eq!(sprite_shader(&impact_sprite(name, image, blend, true)), FieldShader::Classic);
            let mut frame = ParticleRenderFrame::prepare_owned(
                &[&system], &ParticleUniforms::default(), false, &mut |_, _| panic!("unexpected RNG"),
            );
            frame.apply_sprite_preferences(true, false);
            assert_eq!(frame.batches[0].field, FieldShader::Classic);
        }
    }

    #[test]
    fn overlapping_impacts_share_coverage_without_relighting_old_or_distant_bursts() {
        use crate::terrain::scorch_mesh::ImpactSurface;
        let render = |name, count, delta: Vec3, age, classic| {
            let system = impact_sprite(name, "EXexplo03.tga", ParticleShaderType::Additive, false);
            let mut frame = ParticleRenderFrame::prepare_owned(
                &vec![&system; count], &ParticleUniforms::default(), false, &mut |_, _| unreachable!(),
            );
            for (i, batch) in frame.batches.iter_mut().enumerate().skip(1) {
                let v = &mut batch.vertices[0];
                v.position = (Vec3::from(v.position) + delta * i as f32).to_array();
                v.uv_rect[2] = age;
            }
            frame.apply_sprite_preferences(classic, false);
            frame.apply_impact_surfaces(|_, _| ImpactSurface::Sand);
            let once = frame.clone();
            frame.apply_impact_surfaces(|_, _| unreachable!());
            assert_eq!(once, frame);
            let b = &frame.batches[0];
            let mut v = b.vertices[0];
            b.compose_vertex(&mut v);
            v
        };
        let hit = |n, d| render("BuggyMissileExplosion", n, d, 0.25, false);
        let one = hit(1, Vec3::ZERO);
        let five = hit(5, Vec3::ZERO);
        assert_eq!(one, hit(5, Vec3::X * 60.));
        assert_eq!(one, hit(5, Vec3::Z * 60.));
        assert_eq!(one, render("Explosion", 5, Vec3::ZERO, 0.9, false));
        assert!(five.size[0] > hit(5, Vec3::X * 5.).size[0]);
        assert!(five.size[0] > one.size[0] * 1.1 && five.color[3] < 0.6);
        let crowd = hit(1000, Vec3::ZERO);
        assert!(crowd.size[0] < one.size[0] * 1.5 && crowd.color[3] < 0.01);
        assert!(render("StructureTransitionLargeExplosion", 1, Vec3::ZERO, 0., false).position[2] > one.position[2]);
        assert_eq!(render("Explosion", 1, Vec3::ZERO, 0., true), render("Explosion", 5, Vec3::ZERO, 0., true));
    }

    #[test]
    fn impact_burst_respects_sprite_artwork_blend_and_preferences() {
        use ParticleShaderType::{Additive, Alpha};
        let burst = impact_sprite("Explosion", "EXexplo03.tga", Additive, false);
        let mut frame = ParticleRenderFrame::prepare_owned(
            &[&burst], &ParticleUniforms::default(), false, &mut |_, _| panic!("unexpected RNG"),
        );
        assert!(matches!(frame.batches[0].field, FieldShader::Burst { .. }));
        assert!(frame.batches[0].verify_artwork);
        frame.apply_sprite_preferences(false, true);
        assert_eq!(frame.batches[0].vertices[0].uv_rect[2..], [0.25, 0.65]);
        frame.apply_sprite_preferences(true, false);
        assert_eq!(frame.batches[0].field, FieldShader::Classic);
        assert_eq!(frame.batches[0].vertices[0].uv_rect, [0., 0., 1., 1.]);
        for other in [
            impact_sprite("Custom", "EXexplo03.tga", Additive, false),
            impact_sprite("Explosion", "Custom.tga", Additive, false),
            impact_sprite("Explosion", "EXexplo03.tga", Alpha, false),
        ] {
            assert_eq!(sprite_shader(&other), FieldShader::Classic);
        }
    }

    #[test]
    fn collapse_stages_keep_dust_separate_from_luminous_bursts() {
        use ParticleShaderType::{Additive, Alpha};
        for (name, image) in [
            ("StructureCollapseDelayExplosion", "EXFireball03.tga"),
            ("StructureCollapseFinalExplosion", "EXFireball03.tga"),
            ("StructureCollapseBurstExplosion", "EXFire01.tga"),
            ("StructureDamagedFlash", "EXFire01.tga"),
            ("StructureToppleSecondaryExplosion", "EXexplo03.tga"),
            ("StructureTransitionTinyExplosion", "EXexplo03.tga"),
        ] {
            assert!(matches!(sprite_shader(&impact_sprite(name, image, Additive, false)), FieldShader::Burst { .. }));
            assert_eq!(sprite_shader(&impact_sprite(name, image, Alpha, false)), FieldShader::Classic);
        }
        for (name, image) in [
            ("StructureCollapseInitialExplosion", "EXFireball03.tga"),
            ("StructureTransitionLargeSmoke", "EXCloud01.tga"),
            ("StructureExplosionSmoke", "EXSmokePuf07.tga"),
            ("CrushingBuildingExplosion", "EXSmokNew2.tga"),
        ] {
            assert!(matches!(sprite_shader(&impact_sprite(name, image, Alpha, false)), FieldShader::Plume { .. }));
            assert_eq!(sprite_shader(&impact_sprite(name, image, Additive, false)), FieldShader::Classic);
        }
        let cloud = impact_sprite("StructureCollapseFinalShockwave", "EXCloud01.tga", Alpha, false);
        assert!(matches!(sprite_shader(&cloud), FieldShader::Grit { .. }));
    }

    #[test]
    fn airborne_grit_keeps_coverage_until_the_short_expiry_tail() {
        let mut system = impact_sprite("MortarDebris", "EXDrtExp01.tga", ParticleShaderType::Alpha, false);
        let mut sample = |left, personality| {
            let p = &mut system.particles_mut()[0];
            p.personality = personality;
            p.lifetime_left = left;
            p.size_rate = 1.;
            p.alpha = 0.4;
            let mut frame = ParticleRenderFrame::prepare_owned(
                &[&system], &ParticleUniforms::default(), false, &mut |_, _| panic!("unexpected RNG"),
            );
            let density = frame.batches[0].vertices[0].uv_rect[3];
            frame.apply_sprite_preferences(true, false);
            let classic = &frame.batches[0].vertices[0];
            assert_eq!(classic.alpha, 0.4);
            assert_eq!(classic.uv_rect[3], 1.);
            density
        };
        assert_eq!(sample(90, 1), 0.9);
        assert_ne!(sample(5, 1), sample(5, 2));
        for seed in 1..=3 {
            assert_eq!(sample(20, seed), 0.9);
            assert!(sample(10, seed) > sample(2, seed));
            assert_eq!(sample(1, seed), 0.);
        }
    }

    #[test]
    fn grit_deposits_only_after_rest_on_a_confirmed_surface() {
        let mut system = impact_sprite("MortarDebris", "EXDrtExp01.tga", ParticleShaderType::Alpha, false);
        let sample = |system: &ParticleSystem, height, classic| {
            let mut frame = ParticleRenderFrame::prepare_owned(
                &[system], &ParticleUniforms { source_z_up: 1, ..Default::default() },
                false, &mut |_, _| panic!("unexpected RNG"),
            );
            frame.apply_sprite_preferences(classic, false);
            frame.soften_ground_contacts(|_, _| (height, [-0.6, 0., 0.8]));
            frame.batches[0].vertices[0]
        };
        let p = &mut system.particles_mut()[0];
        p.size_rate = 0.;
        p.size = 0.01;
        assert_eq!(sample(&system, 7., false).billboard, 1., "still moving");
        let p = &mut system.particles_mut()[0];
        p.resting_normal = Some(Vec3::new(-0.6, 0., 0.8));
        assert_eq!(sample(&system, 5., false).billboard, 0., "supported above bare terrain");
        let classic = sample(&system, 7., true);
        assert_eq!((classic.billboard, classic.size), (1., [0.01; 2]));
        let patch = sample(&system, 7., false);
        assert_eq!(patch.billboard, 0.);
        assert_eq!(patch.contact_plane, [-0.6, 0., 0.8, 1.]);
        assert!(patch.size[0] >= 2.2 && patch.uv_rect[3] > 0.3);
        system.particles_mut()[0].lifetime_left = 1;
        let end = sample(&system, 7., false);
        assert_eq!(end.size, patch.size);
        assert_eq!(end.uv_rect[3], 0.);
    }

    #[test]
    fn ground_grit_uses_launch_surface_and_preserves_fire() {
        use crate::terrain::scorch_mesh::ImpactSurface;
        use ParticleShaderType::{Additive, Alpha};
        let grit = impact_sprite("MortarDebris", "EXDrtExp01.tga", Alpha, false);
        let fire = impact_sprite("Explosion", "EXexplo03.tga", Additive, false);
        let mut frame = ParticleRenderFrame::prepare_owned(
            &[&grit, &fire], &ParticleUniforms::default(), false, &mut |_, _| panic!("RNG"),
        );
        assert_eq!(frame.batches[0].impact, Some(Impact::Grains { origin: Vec3::ZERO, burst_age: Some(25), energy: impact::burst_energy(grit.info()) }));
        let mut beach = frame.clone();
        frame.apply_impact_surfaces(|_, _| ImpactSurface::from_tile("GrassMediumType37a"));
        beach.apply_impact_surfaces(|_, _| ImpactSurface::from_tile("BeachSand"));
        assert!(frame.batches[0].vertices[0].size[0] < beach.batches[0].vertices[0].size[0]);
        assert_eq!(frame.batches[1], beach.batches[1]);
        let mut large = impact_sprite("MortarDebris", "EXDrtExp01.tga", Alpha, false);
        large.particles_mut()[0].size = 70.;
        let mut spray = ParticleRenderFrame::prepare_owned(
            &[&large], &ParticleUniforms::default(), false, &mut |_, _| panic!("RNG"),
        );
        spray.apply_impact_surfaces(|_, _| ImpactSurface::Sand);
        let clump = spray.batches[0].vertices[0];
        assert!(clump.size[0] <= 5. && clump.size[1] < clump.size[0]);
        assert_eq!(clump.size, beach.batches[0].vertices[0].size);
        let p = &mut large.particles_mut()[0];
        p.size = 0.01;
        p.resting_normal = Some(Vec3::new(-0.6, 0., 0.8));
        let mut landed = ParticleRenderFrame::prepare_owned(
            &[&large], &ParticleUniforms { source_z_up: 1, ..Default::default() },
            false, &mut |_, _| panic!("RNG"),
        );
        landed.apply_impact_surfaces(|_, _| ImpactSurface::Sand);
        landed.soften_ground_contacts(|_, _| (7., [0., 0., 1.]));
        // A resting clump stops at its contact. The airborne fraction
        // continues to disperse without inheriting the ground decal plane.
        assert!(landed.batches[1].soil_cloud());
        let cloud = landed.batches[1].vertices[0];
        assert!(cloud.position[2] > 7. && cloud.billboard > 0.5 && cloud.alpha > 0.);
        let patch = landed.batches[0].vertices[0];
        assert_eq!(patch.size, clump.size);
        assert_eq!(patch.billboard, 0.);
        assert_eq!(patch.uv_rect, clump.uv_rect);
        assert_eq!(patch.rotation, clump.rotation);
        assert_eq!(clump.position, [3., 5., 7.]);
        assert_eq!(large.particles()[0].size, 0.01);
    }

    #[test]
    fn loose_sediment_follows_live_grains_and_respects_surface_and_preferences() {
        use crate::terrain::scorch_mesh::ImpactSurface::{Concrete, Sand, Snow, Soil, Stone, Turf};
        let draw = |age: u32, surface, water, classic, gentle, count| {
            let mut grit = impact_sprite("MortarDebris", "EXDrtExp01.tga", ParticleShaderType::Alpha, false);
            grit.particles_mut()[0].lifetime_left = 100 - age;
            let mut frame = ParticleRenderFrame::prepare_owned(
                &vec![&grit; count], &ParticleUniforms::default(), false, &mut |_, _| panic!("RNG"),
            );
            frame.apply_sprite_preferences(classic, gentle);
            frame.apply_impact_contacts(|_| (surface, water));
            let resolved = frame.batches.clone();
            frame.apply_impact_contacts(|_| panic!("already resolved"));
            assert_eq!(frame.batches, resolved);
            assert_eq!(frame.source_particle_count, count);
            frame.batches
        };
        let sand = draw(4, Sand, None, false, false, 1);
        assert_eq!(sand.len(), 2);
        assert!(sand[1].soil_cloud());
        let puff = sand[1].vertices[0];
        assert!(puff.position[0] > 0. && puff.position[0] < 3.);
        assert!(puff.position[1] > 0. && puff.position[1] < 5.);
        let late = draw(25, Sand, None, false, false, 1)[1].vertices[0];
        assert!(late.color[3] == 0. && late.alpha < puff.alpha);
        assert!(late.position[2] > puff.position[2]);
        assert!(late.alpha < puff.alpha * 0.4);
        let salvo = draw(4, Sand, None, false, false, 5)[5].vertices[0];
        assert!(salvo.size[0] > puff.size[0] && salvo.alpha < puff.alpha);
        let settling = draw(34, Sand, None, false, false, 1)[1].vertices[0];
        assert!(settling.alpha > 0. && settling.alpha < late.alpha);
        let fine = draw(55, Sand, None, false, false, 1)[1].vertices[0];
        assert!(fine.alpha > 0. && fine.alpha < settling.alpha && fine.color[3] == 0.);
        let mut air = crate::terrain::terrain_visual::SurfaceAirflow::default();
        air.wind = glam::Vec2::X;
        let drift = |age| {
            let mut frame = ParticleRenderFrame::prepare_owned(
                &[], &ParticleUniforms { source_z_up: 1, ..Default::default() },
                false, &mut |_, _| panic!("unexpected RNG"),
            );
            frame.batches = draw(age, Sand, None, false, false, 1);
            let x = frame.batches[1].vertices[0].position[0];
            frame.apply_airflow(&air, |_, _| true);
            frame.batches[1].vertices[0].position[0] - x
        };
        assert!(drift(65) > drift(55) && drift(55) > 0.);
        assert_eq!(draw(64, Turf, None, false, false, 1).len(), 1);
        assert_eq!(draw(64, Sand, None, false, false, 1).len(), 2);
        assert_eq!(draw(75, Sand, None, false, false, 1).len(), 1);
        assert_eq!(draw(90, Sand, None, false, false, 1).len(), 1);
        let soil_batch = draw(4, Soil, None, false, false, 1);
        let turf_batch = draw(4, Turf, None, false, false, 1);
        let soil = soil_batch[1].vertices[0];
        let turf = turf_batch[1].vertices[0];
        let soil_clump = soil_batch[0].vertices[0];
        let turf_clump = turf_batch[0].vertices[0];
        let snow_batch = draw(4, Snow, None, false, false, 1);
        let snow = snow_batch[1].vertices[0];
        let sand_clump = sand[0].vertices[0];
        let snow_clump = snow_batch[0].vertices[0];
        assert!(puff.alpha > soil.alpha && soil.alpha > turf.alpha);
        assert!(puff.size[0] > soil.size[0] && soil.size[0] > turf.size[0]);
        assert!(
            turf_clump.size[0] > soil_clump.size[0],
            "turf clump {}, soil clump {}", turf_clump.size[0], soil_clump.size[0],
        );
        assert!(snow.color[2] > puff.color[2]);
        assert!(
            snow_clump.size[0] < sand_clump.size[0],
            "snow clump {}, sand clump {}", snow_clump.size[0], sand_clump.size[0],
        );
        let concrete_batch = draw(4, Concrete, None, false, false, 1);
        assert_eq!(concrete_batch.len(), 2);
        let mineral = concrete_batch[1].vertices[0];
        assert!(mineral.alpha < soil.alpha);
        assert!(mineral.size[0] < soil.size[0]);
        assert!(mineral.color[2] > soil.color[2]);
        let concrete_fragment = concrete_batch[0].vertices[0];
        let stone_fragment = draw(4, Stone, None, false, false, 1)[0].vertices[0];
        let aspect = |v: crate::effects::particle_renderer::ParticleVertex| v.size[1] / v.size[0];
        assert!(aspect(concrete_fragment) < aspect(stone_fragment));
        let splash = draw(4, Sand, Some(5.), false, false, 1);
        assert_eq!(splash.len(), 2, "a hot burst in water rings the surface");
        assert_eq!(splash[1].texture_name, "EXShockWav.tga");
        assert_eq!(draw(4, Stone, None, false, false, 1).len(), 1);
        assert_eq!(draw(4, Sand, None, true, false, 1).len(), 1);
        assert_eq!(draw(4, Sand, None, false, true, 1).len(), 1);
    }

    #[test]
    fn dust_cools_by_event_time_even_when_a_new_puff_replaces_the_first() {
        use crate::terrain::scorch_mesh::ImpactSurface::{Concrete, Sand, Snow, Stone};
        let draw = |name, birth, surface, original, gentle| {
            let mut system = impact_sprite(name, "EXSmokePuff.tga", ParticleShaderType::Alpha, false);
            let p = &mut system.particles_mut()[0];
            p.create_timestamp = birth;
            p.lifetime_left = 99;
            p.alpha = 0.4;
            let mut frame = ParticleRenderFrame::prepare_owned(
                &[&system], &ParticleUniforms::default(), false, &mut |_, _| panic!("RNG"),
            );
            frame.apply_sprite_preferences(original, gentle);
            frame.apply_impact_surfaces(|_, _| surface);
            assert_eq!(frame.source_particle_count, 1);
            frame.batches[0].vertices[0]
        };
        for name in ["MortarDust", "ArtilleryBarrageDust", "StrategyCenterBarrageDust"] {
            let hot = draw(name, 0, Sand, false, false);
            let cold = draw(name, 30, Sand, false, false);
            assert!(hot.color[3] > 0.7 && cold.color[3] == 0.);
            assert!(hot.alpha > cold.alpha);
            assert!(cold.position[2] > hot.position[2], "cooling fines should rise");
            assert_eq!(hot, draw(name, 0, Sand, false, false));
            assert!(draw(name, 0, Sand, false, true).color[3] == 0.);
            assert!(draw(name, 30, Snow, false, false).color[2] > cold.color[2]);
            assert!(draw(name, 30, Stone, false, false).size[0] < cold.size[0]);
            let mineral = draw(name, 30, Concrete, false, false);
            let stone = draw(name, 30, Stone, false, false);
            assert!(mineral.alpha >= stone.alpha);
            assert!(mineral.size[0] > stone.size[0]);
            assert!(mineral.color[2] > stone.color[2]);
            assert_eq!(draw(name, 0, Sand, true, false), draw(name, 30, Stone, true, false));
        }
        assert!(draw("InfantryMortarDust", 0, Sand, false, false).color[3] == 0.);
    }

    #[test]
    fn water_impact_expands_a_ripple_from_the_waterline() {
        let ring_sized = |size: f32, ticks: u32| {
            let mut system = impact_sprite_with_size(
                "MortarDust",
                "EXSmokePuff.tga",
                ParticleShaderType::Alpha,
                false,
                FieldShader::Classic,
                size,
            );
            {
                let particle = &mut system.particles_mut()[0];
                particle.personality = 6;
                particle.create_timestamp = 0;
                particle.lifetime = 100;
                particle.lifetime_left = 100 - ticks;
            }
            let mut frame = ParticleRenderFrame::prepare_owned(
                &[&system],
                &ParticleUniforms::default(),
                false,
                &mut |_, _| panic!("unexpected RNG"),
            );
            frame.apply_impact_contacts(|_| {
                (crate::terrain::scorch_mesh::ImpactSurface::Sand, Some(10.))
            });
            frame.batches
        };
        let ring_at = |ticks| ring_sized(10., ticks);
        let early_batch = ring_at(4);
        assert_eq!(early_batch.len(), 3);
        let mist = &early_batch[1];
        assert_eq!(mist.shader_type, ParticleShaderType::Alpha);
        assert!(matches!(mist.field, FieldShader::Spray { .. }));
        assert_eq!(mist.texture_name, "EXWater05.tga");
        assert_eq!(mist.vertices.len(), 1);
        assert!(mist.vertices[0].color[3] > 0.);
        let ripple = &early_batch[2];
        let early = ripple.vertices[0];
        assert_eq!(ripple.shader_type, ParticleShaderType::Additive);
        assert!(matches!(ripple.field, FieldShader::Ripple { .. }));
        assert_eq!(ripple.texture_name, "EXShockWav.tga");
        assert_eq!(early.billboard, 0.);
        assert!(early.position[2] > 10. && early.position[2] < 10.2);
        let late = ring_at(20)[2].vertices[0];
        assert!(late.size[0] > early.size[0]);
        assert!(late.alpha < early.alpha);
        assert_eq!(ring_at(16), ring_at(16));
        // Larger authored shells carry the pressure wave farther. Duration
        // scales with reach, so the wave speed stays constant.
        let small_shell = ring_sized(8., 20)[2].vertices[0];
        let large_shell = ring_sized(16., 20)[2].vertices[0];
        assert!(large_shell.size[0] > small_shell.size[0] * 1.1);
        assert!(
            ring_sized(16., 60)
                .iter()
                .any(|batch| matches!(batch.field, FieldShader::Ripple { .. }))
        );
        let expired = ring_at(60);
        assert_eq!(expired.len(), 2);
        assert!(
            !expired
                .iter()
                .any(|batch| matches!(batch.field, FieldShader::Ripple { .. }))
        );
    }

    #[test]
    fn water_impact_detail_is_bounded_by_sprite_preferences() {
        let draw = |original: bool, gentle: bool| {
            let mut system = impact_sprite(
                "MortarDust",
                "EXSmokePuff.tga",
                ParticleShaderType::Alpha,
                false,
            );
            {
                let particle = &mut system.particles_mut()[0];
                particle.create_timestamp = 0;
                particle.lifetime = 100;
                particle.lifetime_left = 94;
                particle.alpha = 0.8;
            }
            let mut frame = ParticleRenderFrame::prepare_owned(
                &[&system],
                &ParticleUniforms::default(),
                false,
                &mut |_, _| panic!("unexpected RNG"),
            );
            // Production applies display preferences before resolving impacts.
            frame.apply_sprite_preferences(original, gentle);
            frame.apply_impact_contacts(|_| {
                (crate::terrain::scorch_mesh::ImpactSurface::Sand, Some(10.))
            });
            frame.batches
        };
        let enhanced = draw(false, false);
        assert_eq!(enhanced.len(), 3);
        assert!(
            enhanced
                .iter()
                .any(|batch| matches!(batch.field, FieldShader::Ripple { .. }))
        );
        let original = draw(true, false);
        assert_eq!(original.len(), 1);
        assert!(!original.iter().any(|batch| matches!(
            batch.field,
            FieldShader::Spray { .. } | FieldShader::Ripple { .. }
        )));
        let gentle = draw(false, true);
        assert_eq!(gentle.len(), 3);
        let energetic = enhanced
            .iter()
            .find(|batch| matches!(batch.field, FieldShader::Ripple { .. }))
            .unwrap();
        let reduced = gentle
            .iter()
            .find(|batch| matches!(batch.field, FieldShader::Ripple { .. }))
            .unwrap();
        assert!(reduced.vertices[0].alpha < energetic.vertices[0].alpha);
        assert!(reduced.vertices[0].size[0] < energetic.vertices[0].size[0]);
    }

    #[test]
    fn water_quenches_grains_and_drives_spray_from_the_waterline() {
        let systems = ["MortarDebris", "MortarDust"].map(|name| impact_sprite(name,
            if name == "MortarDust" { "EXSmokePuff.tga" } else { "EXDrtExp01.tga" },
            ParticleShaderType::Alpha, false));
        let mut frame = ParticleRenderFrame::prepare_owned(
            &[&systems[0], &systems[1]], &ParticleUniforms::default(), false, &mut |_, _| panic!("RNG"),
        );
        let sample = |_| (crate::terrain::scorch_mesh::ImpactSurface::Sand, Some(10.));
        frame.apply_impact_contacts(sample);
        let grain = frame.batches[0].vertices[0];
        assert_eq!(grain.alpha, 0.);
        let spray = frame.batches[1].vertices[0];
        assert!(spray.position[2] >= 10. && spray.color[2] > spray.color[0]);
        let prepared = frame.batches.clone();
        frame.apply_impact_contacts(|_| panic!("second surface pass"));
        assert_eq!(frame.batches, prepared);
    }

    #[test]
    fn beach_impacts_require_matching_retail_names_images_and_blends() {
        use ParticleShaderType::{Additive, Alpha};
        for (name, texture, expected) in [
            ("MortarDust", "EXSmokePuff.tga", FieldShader::Plume { motion: 0.7, density: 0.94 }),
            ("MortarDebris", "EXDrtExp01.tga", FieldShader::Grit { motion: 0.8, density: 0.9 }),
            ("ArtilleryBarrageDebris", "EXDrtExp01.tga", FieldShader::Grit { motion: 0.8, density: 0.9 }),
            ("StrategyCenterBarrageDebris", "EXDrtExp01.tga", FieldShader::Grit { motion: 0.8, density: 0.9 }),
        ] {
            let system = impact_sprite(name, texture, Alpha, false);
            let mut frame = ParticleRenderFrame::prepare_owned(
                &[&system], &ParticleUniforms::default(), false, &mut |_, _| panic!("unexpected RNG"),
            );
            assert_eq!(frame.batches[0].field, expected);
            assert!(frame.batches[0].verify_artwork);
            frame.apply_sprite_preferences(true, false);
            assert_eq!(frame.batches[0].field, FieldShader::Classic);
            assert_eq!(frame.batches[0].vertices[0].uv_rect, [0., 0., 1., 1.]);
            for other in [
                impact_sprite("Custom", texture, Alpha, false),
                impact_sprite(name, "Custom.tga", Alpha, false),
                impact_sprite(name, texture, Additive, false),
            ] {
                assert_eq!(sprite_shader(&other), FieldShader::Classic);
            }
        }
    }

    #[test]
    fn rotor_dust_tracks_clearance_material_shoreline_and_paused_time() {
        use crate::terrain::scorch_mesh::ImpactSurface::{Concrete, Sand, Stone, Snow};
        let exposed = |tick, altitude, material, shore: f32, roof: f32| {
            let mut frame = ParticleRenderFrame::prepare_owned(
                &[], &ParticleUniforms { source_z_up: 1, ..Default::default() },
                false, &mut |_, _| panic!("unexpected RNG"),
            );
            let mut wakes = [[0.; 4]; 4];
            wakes[0] = [0., altitude, 0., 40.];
            wakes[1] = [0., 13., 0., -16.];
            let mut map = crate::terrain::terrain_visual::TerrainVisualImpl::new();
            map.set_surface_detail(true, false);
            for frame in [tick - 12, tick - 6, tick] {
                map.admit_surface_wakes(wakes.map(|w| [w, w]), frame);
            }
            frame.lift_surface_particles(None, &map.surface_airflow(glam::Vec2::ZERO),
                |from, to| !(from.z > roof && to.z < roof),
                |p| {
                    assert_eq!(p.z, altitude);
                    (p.x < shore).then_some((10., RotorSurface::Ground(material)))
                });
            frame.batches
        };
        assert!(exposed(60, 25., Sand, 100., 18.).is_empty());
        let render = |tick, altitude, material, shore| exposed(tick, altitude, material, shore, f32::INFINITY);
        let low = render(60, 25., Sand, 100.);
        assert_eq!(low, render(60, 25., Sand, 100.));
        assert_ne!(low, render(61, 25., Sand, 100.));
        assert_eq!(low[0].vertices.len(), 18);
        assert!(render(60, 25., Stone, 100.).is_empty());
        assert!(render(60, 25., Concrete, 100.).is_empty());
        assert!(render(60, 25., Sand, -100.).is_empty());
        assert!(render(60, 150., Sand, 100.).is_empty());
        let high = render(60, 95., Sand, 100.);
        let snow = render(60, 25., Snow, 100.);
        assert!(low[0].vertices[0].alpha > high[0].vertices[0].alpha);
        assert!(snow[0].vertices[0].color[2] > low[0].vertices[0].color[2]);
        let coast = render(60, 25., Sand, 0.);
        assert!(coast[0].vertices.iter().all(|v| v.position[0] < 0. && v.position[2] >= 10.));
    }

    #[test]
    fn rotor_disc_straddling_water_and_sand_keeps_the_same_budget() {
        use crate::terrain::{scorch_mesh::ImpactSurface::Sand, terrain_visual::TerrainVisualImpl};
        let mut map = TerrainVisualImpl::new();
        map.set_surface_detail(true, false);
        let rotor = [0., 25., 0., 40.];
        for tick in [48, 54, 60] {
            map.admit_surface_wakes([[rotor, rotor]], tick);
        }
        let render = |shelter: bool| {
            let mut frame = ParticleRenderFrame::prepare_owned(
                &[], &ParticleUniforms { source_z_up: 1, ..Default::default() },
                false, &mut |_, _| panic!("unexpected RNG"),
            );
            let mut mirror = frame.clone();
            frame.lift_surface_particles(Some(&mut mirror), &map.surface_airflow(glam::Vec2::ZERO),
                |_, to| !shelter || to.x < 0., |p| {
                    Some(if p.x < 0. { (10., RotorSurface::Ground(Sand)) }
                         else { (11., RotorSurface::Water) })
                });
            assert_eq!(frame.batches, mirror.batches);
            frame.batches.remove(0).vertices
        };
        let mixed = render(false);
        assert_eq!(mixed.len(), 18);
        let (mist, sand): (Vec<&ParticleVertex>, Vec<&ParticleVertex>) = mixed.iter().partition(|p| p.color[2] > p.color[0]);
        assert!(!mist.is_empty() && !sand.is_empty());
        assert!(mist.iter().any(|p| p.alpha > 0.05));
        assert!(mist.iter().all(|p| p.position[2] >= 11. && p.size[1] < p.size[0] * 0.4));
        assert_eq!(render(true), sand.into_iter().cloned().collect::<Vec<_>>());
    }

    #[test]
    fn rotor_dust_loses_momentum_at_a_bank_instead_of_crossing_or_climbing_it() {
        use crate::terrain::{scorch_mesh::ImpactSurface::Sand, terrain_visual::TerrainVisualImpl};
        let mut map = TerrainVisualImpl::new();
        map.set_surface_detail(true, false);
        let rotor = [0., 25., 0., 40.];
        map.admit_surface_wakes([[rotor, rotor]], 60);
        map.admit_surface_wakes([[rotor, rotor]], 72);
        let render = |bank: Option<f32>, wall: f32| {
            let mut frame = ParticleRenderFrame::prepare_owned(
                &[], &ParticleUniforms { source_z_up: 1, ..Default::default() },
                false, &mut |_, _| panic!("unexpected RNG"),
            );
            let mut mirror = frame.clone();
            frame.lift_surface_particles(Some(&mut mirror), &map.surface_airflow(glam::Vec2::ZERO),
                |_, to| to.x.hypot(to.y) < wall, |p| {
                assert_eq!(p.z, rotor[1]);
                let distance = p.x.hypot(p.y);
                let height = if (20.0..30.0).contains(&distance) { bank? } else { 0. };
                Some((height, RotorSurface::Ground(Sand)))
            });
            assert_eq!(frame.batches, mirror.batches);
            assert_eq!(frame.particles_rendered, mirror.particles_rendered);
            frame.batches.remove(0).vertices
        };
        let flat = render(Some(0.), f32::INFINITY);
        let blocked = render(Some(0.), 17.);
        assert!(blocked.iter().all(|v| v.position[0].hypot(v.position[1]) < 17.));
        assert!(flat.iter().any(|v| v.position[0].hypot(v.position[1]) > 30.));
        for bank in [None, Some(45.), Some(-45.)] {
            let stopped = render(bank, f32::INFINITY);
            assert_eq!(flat.len(), stopped.len());
            for (before, after) in flat.iter().zip(stopped) {
                assert!(after.position[0].hypot(after.position[1]) < 20.);
                assert_eq!(after.position[2], before.position[2]);
                if before.alpha > 0. {
                    assert!(after.alpha < before.alpha);
                }
            }
        }
    }

    #[test]
    fn smoke_can_escape_beyond_a_deck_edge_without_moving_the_emitter() {
        let smoke = impact_sprite("SmokeSmall", "EXCloud01.tga", ParticleShaderType::Alpha, false);
        let sample = |x| {
            let mut frame = ParticleRenderFrame::prepare_owned(
                &[&smoke], &ParticleUniforms { source_z_up: 1, ..Default::default() },
                false, &mut |_, _| panic!("unexpected RNG"),
            );
            let v = &mut frame.batches[0].vertices[0];
            v.position = [x, 5., 21.];
            v.size = [12.; 2];
            frame.shelter_plumes(|from, to| {
                assert!(from.z < 10. && to.z > 21.);
                (from.x < 5.).then_some(crate::effects::particle_manager::DeckHit {
                    point: from.with_z(10.), normal: -Vec3::Z,
                })
            });
            frame.batches[0].vertices[0]
        };
        let under = sample(0.);
        assert!(under.position[2] < 10. && under.ceiling_plane[2] < 0.);
        let clear = sample(6.);
        assert_eq!(clear.position[2], 21.);
        assert_eq!(clear.ceiling_plane, [0., 0., 0., 1.]);
        assert_eq!(smoke.particles()[0].position.z, 7.);
    }

    #[test]
    fn hot_ground_lifts_and_lights_smoke_in_still_air_without_crossing_a_deck() {
        use crate::terrain::terrain_visual::SurfaceAirflow;
        let smoke = impact_sprite("SmokeSmall", "EXCloud01.tga", ParticleShaderType::Alpha, false);
        let sample = |heat, ceiling| {
            let mut frame = ParticleRenderFrame::prepare_owned(
                &[&smoke], &ParticleUniforms { source_z_up: 1, ..Default::default() },
                false, &mut |_, _| panic!("unexpected RNG"),
            );
            let v = &mut frame.batches[0].vertices[0];
            v.position = [0., 5., 6.];
            v.color = [0.2; 4];
            v.size = [38.; 2];
            v.uv_rect[2] = 0.8;
            frame.apply_environment(&SurfaceAirflow::default(), |_, to| to.z < ceiling,
                |_| Some(generals_sim::environment::EnvSample { heat, ..Default::default() }));
            let v = &frame.batches[0].vertices[0];
            (v.position[2], v.color)
        };
        assert_eq!(sample(0., 30.), (6., [0.2; 4]));
        let (height, color) = sample(1., 30.);
        assert!(height > 6. && color[0] > color[1] && color[1] > color[2]);
        assert_eq!(sample(1., 7.).0, 6.);
    }

    #[test]
    fn fire_glow_reaches_airborne_particles_by_their_scattering_surface() {
        use crate::terrain::terrain_visual::SurfaceAirflow;
        let lit = |field: FieldShader, name: &str| {
            let system = impact_sprite_with_artwork(
                name, "EXCloud01.tga", ParticleShaderType::Alpha, false, field,
            );
            let mut frame = ParticleRenderFrame::prepare_owned(
                &[&system], &ParticleUniforms { source_z_up: 1, ..Default::default() },
                false, &mut |_, _| panic!("unexpected RNG"),
            );
            let v = &mut frame.batches[0].vertices[0];
            v.position = [0., 5., 6.];
            v.color = [0.2; 4];
            v.size = [30.; 2];
            v.uv_rect[2] = 0.8;
            frame.apply_environment(&SurfaceAirflow::default(), |_, _| true,
                |_| Some(generals_sim::environment::EnvSample { heat: 1., ..Default::default() }));
            frame.batches[0].vertices[0].color
        };
        // Non-emissive airborne material is lit warm by the fire below, with
        // smoke remaining the strongest because its pale surface scatters
        // the most light.
        let plume = lit(FieldShader::Plume { motion: 1., density: 1. }, "LitSmoke");
        for (label, field) in [
            ("dust front", FieldShader::DustFront),
            ("grit", FieldShader::Grit { motion: 1., density: 1. }),
            ("spray", FieldShader::Spray { motion: 1., density: 1. }),
        ] {
            let c = lit(field, label);
            assert!(
                c[0] > 0.2 && c[0] > c[1] && c[1] > c[2],
                "{label} near fire is lit warm, not left dark: {c:?}"
            );
            assert!(
                c[0] <= plume[0] + 1e-6,
                "{label} scatters no more than pale smoke: {c:?} vs {plume:?}"
            );
        }
        assert!(plume[0] > 0.2, "smoke itself is lit: {plume:?}");
        // Emissive material is its own light source; adding fire light to it
        // would only wash out the burn.
        for (label, field) in [
            ("flame", FieldShader::Flame { motion: 1., density: 1. }),
            ("spark", FieldShader::Spark { motion: 1., density: 1. }),
            ("fireball", FieldShader::Fireball),
        ] {
            assert_eq!(lit(field, label), [0.2; 4], "{label} stays emissive-only");
        }
    }

    /// One airflow field, every reader: a rotor arriving over a burning hull
    /// bends its smoke away, leans its flames less, lifts dust under the
    /// disc, is blocked by a building, and leaves still air once it departs.
    #[test]
    fn a_rotor_over_a_burning_hull_bends_smoke_and_flame_then_settles() {
        use crate::terrain::terrain_visual::TerrainVisualImpl;
        let smoke = impact_sprite("SmokeSmall", "EXCloud01.tga", ParticleShaderType::Alpha, false);
        let flame = impact_sprite_with_artwork(
            "FireSmall", "EXFire01.tga", ParticleShaderType::Additive, false,
            FieldShader::Flame { motion: 1., density: 1. },
        );
        let mut map = TerrainVisualImpl::new();
        map.set_surface_detail(true, false);
        let rotor = [10., 30., 20., 30.];
        map.admit_surface_wakes([[rotor, rotor]], 6);
        let wind = glam::Vec2::ZERO;
        // A wall across x = 15 shelters anything whose path to the rotor crosses it.
        let walled = |from: glam::Vec3, to: glam::Vec3| (from.x - 15.).signum() == (to.x - 15.).signum();
        let shift = |system: &ParticleSystem, air: &crate::terrain::terrain_visual::SurfaceAirflow,
                     at: [f32; 3], clear: &dyn Fn(glam::Vec3, glam::Vec3) -> bool| {
            let mut frame = ParticleRenderFrame::prepare_owned(
                &[system], &ParticleUniforms { source_z_up: 1, ..Default::default() },
                false, &mut |_, _| panic!("unexpected RNG"),
            );
            let v = &mut frame.batches[0].vertices[0];
            v.position = at;
            v.size = [20.; 2];
            v.uv_rect[2] = 0.8;
            frame.apply_airflow(air, |a, b| clear(a, b));
            let p = frame.batches[0].vertices[0].position;
            glam::Vec3::from(p) - glam::Vec3::from(at)
        };
        let open = |_: glam::Vec3, _: glam::Vec3| true;
        let air = map.surface_airflow(wind);
        let fire = [22., 20., 4.];
        let smoke_shift = shift(&smoke, &air, fire, &open);
        let flame_shift = shift(&flame, &air, fire, &open);
        assert!(smoke_shift.x > 0., "smoke is pushed out from under the disc: {smoke_shift:?}");
        assert!(smoke_shift.z < 0., "and pressed down by the wash");
        assert!(flame_shift.x > 0. && flame_shift.x < smoke_shift.x, "flames lean, smoke bends more");
        assert!(air.dust_sources().next().is_some(), "dust rises under the rotor");
        // The same field, read past a building: sheltered smoke holds still.
        let sheltered = shift(&smoke, &air, fire, &walled);
        assert!(sheltered.x.abs() < 0.25 * smoke_shift.x, "{sheltered:?}");
        // After the aircraft leaves, the remembered wash decays to still air.
        map.admit_surface_wakes([], 12);
        let echo = shift(&smoke, &map.surface_airflow(wind), fire, &open);
        assert!(echo.x > 0. && echo.x < smoke_shift.x, "residual wash fades: {echo:?}");
        map.admit_surface_wakes([], 60);
        let calm = map.surface_airflow(wind);
        assert_eq!(shift(&smoke, &calm, fire, &open), glam::Vec3::ZERO, "settled");
        assert_eq!(shift(&flame, &calm, fire, &open), glam::Vec3::ZERO);
    }

    #[test]
    fn wind_checks_intervening_banks_and_carries_rising_smoke_over_them() {
        let smoke = impact_sprite("SmokeSmall", "EXCloud01.tga", ParticleShaderType::Alpha, false);
        let mut air = crate::terrain::terrain_visual::SurfaceAirflow::default();
        air.wind = glam::Vec2::X;
        let sample = |height, age| {
            let mut frame = ParticleRenderFrame::prepare_owned(
                &[&smoke], &ParticleUniforms { source_z_up: 1, ..Default::default() },
                false, &mut |_, _| panic!("unexpected RNG"),
            );
            let v = &mut frame.batches[0].vertices[0];
            v.position = [0., 5., height];
            v.size = [38.; 2];
            v.uv_rect[2] = age;
            frame.apply_airflow(&air, |from, to| {
                assert_eq!(from, glam::Vec3::new(0., 5., height));
                to.z >= 9. || !(12.0..22.0).contains(&to.x)
            });
            frame.batches[0].vertices[0].position
        };
        let low = sample(7., 0.9);
        assert!((11.3..12.).contains(&low[0]), "{low:?}");
        assert_eq!(low[1..], [5., 7.]);
        assert_eq!(sample(7., 0.6), low);
        assert_eq!(sample(7., 0.9), low);
        assert!(sample(10., 0.9)[0] > 22.);
    }

    #[test]
    fn passing_wing_carries_cooling_material_but_leaves_flash_and_fragments_in_place() {
        use crate::terrain::terrain_visual::SurfaceAirflow;
        use generals_sim::airflow::WingWake;
        use glam::Vec3;
        let wake = WingWake::new(Vec3::new(35., 15., 5.), Vec3::X * 100., 14.).unwrap();
        let air = SurfaceAirflow::default().with_wings(std::iter::once(wake));
        let smoke = impact_sprite("SmokeSmall", "EXCloud01.tga", ParticleShaderType::Alpha, false);
        let exposed = |field, age, sheltered: bool| {
            let mut frame = ParticleRenderFrame::prepare_owned(
                &[&smoke], &ParticleUniforms { source_z_up: 1, ..Default::default() },
                false, &mut |_, _| panic!("unexpected RNG"),
            );
            frame.batches[0].field = field;
            let v = &mut frame.batches[0].vertices[0];
            v.position = [10., 5., 7.];
            v.uv_rect[2] = age;
            frame.apply_airflow(&air, |from, to| {
                if from.z > to.z {
                    assert_eq!(from, Vec3::new(35., 5., 15.));
                    return !sheltered;
                }
                true
            });
            frame.batches[0].vertices[0].position
        };
        let cooling = FieldShader::Combustion { motion: 1., density: 1. };
        assert_eq!(exposed(cooling, 0.7, true), [10., 5., 7.]);
        let sample = |field, age| exposed(field, age, false);
        assert_eq!(sample(cooling, 0.), [10., 5., 7.]);
        assert!(sample(cooling, 0.7)[0] > 10.);
        for fixed in [FieldShader::Burst { motion: 1., density: 1. },
                      FieldShader::Fragment { motion: 1., density: 1. }, FieldShader::Classic] {
            assert_eq!(sample(fixed, 0.7), [10., 5., 7.]);
        }
    }

    #[test]
    fn airflow_uses_height_and_radius_and_keeps_fresh_smoke_anchored() {
        let smoke = impact_sprite("SmokeSmall", "EXCloud01.tga", ParticleShaderType::Alpha, false);
        let sample = |age, altitude, x| {
            let mut frame = ParticleRenderFrame::prepare_owned(
                &[&smoke], &ParticleUniforms { source_z_up: 1, ..Default::default() },
                false, &mut |_, _| panic!("unexpected RNG"),
            );
            let v = &mut frame.batches[0].vertices[0];
            v.position = [10., 5., 7.];
            v.uv_rect[2] = age;
            let mut wakes = [[0.; 4]; 4];
            wakes[0] = [x, altitude, 5., 30.];
            frame.apply_airflow(&crate::terrain::terrain_visual::SurfaceAirflow::test_sources(wakes), |_, _| true);
            frame.batches[0].vertices[0].position
        };
        let origin = [10., 5., 7.];
        assert_eq!(sample(0., 37., 0.), origin);
        assert_eq!(sample(0.7, 6., 0.), origin);
        assert_eq!(sample(0.7, 37., 80.), origin);
        let moved = sample(0.7, 37., 0.);
        assert!(moved[0] > origin[0]);
        assert_eq!(moved[1], origin[1]);
        assert!(moved[2] < origin[2]);
        assert_eq!(sample(0.7, 37., 0.), moved);
    }

    #[test]
    fn rotor_center_disperses_smoke_even_without_lateral_flow() {
        let mut smoke = impact_sprite("SmokeSmall", "EXCloud01.tga", ParticleShaderType::Alpha, false);
        smoke.particles_mut()[0].alpha = 1.;
        let sample = |radius, floor| {
            let mut frame = ParticleRenderFrame::prepare_owned(
                &[&smoke], &ParticleUniforms { source_z_up: 1, ..Default::default() },
                false, &mut |_, _| panic!("RNG"),
            );
            let mut sources = [[0.; 4]; 4];
            sources[0] = [3., 28., 5., radius];
            let air = crate::terrain::terrain_visual::SurfaceAirflow::test_sources(sources);
            frame.apply_airflow(&air, |_, to| to.z >= floor);
            frame.batches[0].vertices[0]
        };
        let quiet = sample(0., 0.);
        assert_eq!(quiet, sample(-50., 0.));
        let mixed = sample(50., 0.);
        assert!(mixed.position[2] < 7. && mixed.alpha < quiet.alpha);
        assert!(mixed.size[0] > quiet.size[0] && mixed.size[1] < quiet.size[1]);
        assert_eq!(sample(50., 7.).position, quiet.position);
    }

    #[test]
    fn spray_meets_the_exposed_surface_after_airflow_while_grains_sink() {
        use crate::effects::particle_manager::ParticleSurface;
        use crate::terrain::terrain_visual::SurfaceAirflow;
        let spray = impact_sprite("AmphibMistSide", "EXWater05.tga", ParticleShaderType::Alpha, false);
        let mut grit = impact_sprite("MortarDebris", "EXDrtExp01.tga", ParticleShaderType::Alpha, false);
        grit.particles_mut()[0].position.z = 4.;
        let mut frame = ParticleRenderFrame::prepare_owned(
            &[&spray, &grit], &ParticleUniforms { source_z_up: 1, ..Default::default() },
            false, &mut |_, _| panic!("unexpected RNG"),
        );
        let batch = &mut frame.batches[0];
        batch.field = FieldShader::Spray { motion: 1., density: 1. };
        let mut above = batch.vertices[0];
        above.position[2] = 13.;
        batch.vertices.push(above);
        let mut sources = [[0.; 4]; 4];
        sources[0] = [0., 7., 5., -24.];
        frame.apply_impact_contacts(|_| (crate::terrain::scorch_mesh::ImpactSurface::Sand, Some(6.)));
        frame.apply_airflow(&SurfaceAirflow::test_sources(sources), |_, _| true);
        let sample = |p: Vec3| {
            if p.z >= 6. {
                assert!(p.x > 3. && p.y == 5., "expected drift before contact: {p:?}");
            }
            let deck = p.z >= 12.;
            ParticleSurface {
                height: if deck { 12. } else { 1. },
                normal: if deck { Vec3::Z } else { Vec3::new(-0.6, 0., 0.8) },
                water: Some(6.),
            }
        };
        frame.soften_surface_contacts(sample);
        for v in &frame.batches[0].vertices {
            assert_eq!(v.contact_plane[0], 0.);
            assert!((v.contact_plane[3] - 1. / 2.4).abs() < 1e-5);
        }
        let submerged = frame.batches[1].vertices[0].contact_plane;
        assert!(submerged[0] < 0. && submerged[3] > 1.);
        assert_eq!(spray.particles()[0].position, Vec3::new(3., 5., 7.));
    }

    #[test]
    fn ground_clearance_follows_the_slope_and_skips_decals_and_custom_glows() {
        use ParticleShaderType::{Additive, Alpha};
        let dust = impact_sprite("MortarDust", "EXSmokePuff.tga", Alpha, false);
        let ground = impact_sprite("Ground", "Mark.tga", Alpha, true);
        let glow = impact_sprite("Glow", "Light.tga", Additive, false);
        let mut frame = ParticleRenderFrame::prepare_owned(
            &[&dust, &ground, &glow],
            &ParticleUniforms { source_z_up: 1, ..Default::default() },
            false, &mut |_, _| panic!("unexpected RNG"),
        );
        let original = frame.batches.clone();
        let mut samples = 0;
        frame.soften_ground_contacts(|x, y| {
            samples += 1;
            assert_eq!((x, y), (3., 5.));
            (5.5, [-0.6, 0., 0.8])
        });
        assert_eq!(samples, 1);
        assert_eq!(frame.batches.len(), 3);
        assert_eq!(frame.batches[1..], original[1..]);
        // Size 10 gives a 2.4-unit fade. From 1.5 units above this slope
        // the center has half clearance and an offset of +2 in X touches it.
        let [x, y, z, center] = frame.batches[0].vertices[0].contact_plane;
        assert!((center - 0.5).abs() < 1e-5);
        assert!((center + x * 2.).abs() < 1e-5);
        assert_eq!(y, 0.);
        assert!((z - 1. / 3.).abs() < 1e-5);
        frame.uniforms.source_z_up = 0;
        frame.soften_ground_contacts(|_, _| panic!("unconverted scene space"));
    }

    #[test]
    fn collapse_fade_scales_with_expanding_clouds() {
        let dust = impact_sprite("StructureCollapseFinalShockwave", "EXCloud01.tga",
            ParticleShaderType::Alpha, false);
        let mut frame = ParticleRenderFrame::prepare_owned(
            &[&dust], &ParticleUniforms { source_z_up: 1, ..Default::default() },
            false, &mut |_, _| panic!("unexpected RNG"),
        );
        frame.batches[0].vertices[0].size = [125.; 2];
        frame.soften_ground_contacts(|_, _| (0., [0., 0., 1.]));
        let v = frame.batches[0].vertices[0];
        assert!((v.contact_plane[3] - 7. / 30.).abs() < 1e-5);
        assert_eq!(v.position, [3., 5., 7.]);
    }

    #[test]
    fn impact_contacts_preserve_the_simulated_center_and_skip_classic_bursts() {
        let burst = impact_sprite(
            "BuggyMissileExplosion", "EXexplo03.tga", ParticleShaderType::Additive, false,
        );
        let mut frame = ParticleRenderFrame::prepare_owned(
            &[&burst], &ParticleUniforms { source_z_up: 1, ..Default::default() },
            false, &mut |_, _| panic!("unexpected RNG"),
        );
        let mut original = frame.clone();
        original.apply_sprite_preferences(true, false);
        original.soften_ground_contacts(|_, _| panic!("Classic should skip impact sampling"));
        frame.soften_ground_contacts(|_, _| (7., [0., 0., 1.]));
        let v = &frame.batches[0].vertices[0];
        assert_eq!(v.position, [3., 5., 7.]);
        assert_eq!(v.contact_plane[3], 0.);
        assert!((v.contact_plane[2] * 2.4 - 1.).abs() < 1e-5);
    }

    #[test]
    fn field_shader_preserves_positions_and_uses_particle_age_without_new_random_draws() {
        for (name, field) in [
            ("AnthraxFieldLarge", true), ("GC_Chem_AnthraxGammaFieldMedium", true),
            ("PoisonFieldSmall", true), ("ToxinPuddle", true),
            ("RadiationFieldLarge", true), ("CleanupPuddle", false), ("MyAnthraxCloud", false),
        ] {
            let mut template = ParticleSystemTemplate::new(name.into());
            let info = template.info_mut();
            info.particle_type = ParticleType::Particle;
            info.shader_type = ParticleShaderType::Additive;
            info.is_ground_aligned = true;
            info.particle_type_name = "EXPuddle.tga".into();
            let mut system = ParticleSystem::new_with_random(Arc::new(template), 1, false, &mut |lo, _| lo);
            for id in 1..=2 {
                let mut particle = Particle::new(&ParticleInfo::default(), id, 20);
                particle.lifetime = 80;
                particle.lifetime_left = 60;
                particle.size = 10.;
                particle.position = Vec3::new(3., 5., 7.);
                system.push_particle(particle);
            }
            let capture = || ParticleRenderFrame::prepare_owned(
                &[&system], &ParticleUniforms::default(), false, &mut |_, _| panic!("unexpected RNG"),
            );
            let frame = capture();
            assert_eq!(frame.batches, capture().batches);
            let batch = &frame.batches[0];
            assert_eq!(batch.verify_artwork, field);
            let expected = match name {
                "RadiationFieldLarge" => FieldShader::Radiance { motion: 1., density: 1. },
                _ if field => FieldShader::Mist { motion: 1., density: 1. },
                _ => FieldShader::Classic,
            };
            assert_eq!(batch.field, expected);
            assert_eq!(batch.vertices.len(), 2);
            let first = batch.vertices[0];
            assert_eq!(first.position, [3., 5., 7.]);
            assert_eq!(first.size, [10.; 2]);
            if field {
                assert_eq!(first.uv_rect[2], 0.25);
                assert_ne!(first.uv_rect, batch.vertices[1].uv_rect);
                let mut adjusted = capture();
                adjusted.apply_sprite_preferences(false, true);
                assert_eq!(adjusted.batches[0].vertices[0].uv_rect[2], 0.0625);
                adjusted.apply_sprite_preferences(true, false);
                assert_eq!(adjusted.batches[0].field, FieldShader::Classic);
                assert!(!adjusted.batches[0].verify_artwork);
                assert_eq!(adjusted.batches[0].vertices[0].uv_rect, [0., 0., 1., 1.]);
                assert_eq!(frame.batches, capture().batches);
            } else {
                assert_eq!(first.uv_rect, [0., 0., 1., 1.]);
            }
        }
    }

    #[test]
    fn owned_particle_info_load_drives_emission_and_prepared_vertices() {
        crate::test_support::ensure_ambient_host();
        let mut authored = ParticleSystemTemplate::new("OwnedInfo".into());
        authored.info_mut().particle_type = ParticleType::Particle;
        authored.info_mut().shader_type = ParticleShaderType::Alpha;
        authored.info_mut().particle_type_name = "SavedTexture".into();
        authored.info_mut().alpha_keys[0].min_value = 1.0;
        authored.info_mut().alpha_keys[0].max_value = 1.0;
        authored.info_mut().color_keys[0].color = [1.0, 0.5, 0.25];
        authored.info_mut().color_keys[1].color = [1.0, 0.5, 0.25];
        authored.info_mut().color_keys[1].frame = 10;
        let authored = Arc::new(authored);
        let mut saved =
            ParticleSystem::new_with_random(authored.clone(), 7, false, &mut |lo, _| lo);
        saved.set_lifetime_range(99.0, 99.0);
        saved.tint_all_colors([0.25, 0.5, 1.0]);
        let archive = saved.capture_archive();
        let receiving = Arc::new(ParticleSystemTemplate::new("OwnedInfo".into()));
        let sibling = ParticleSystem::new_with_random(receiving.clone(), 8, false, &mut |lo, _| lo);
        let mut loaded = ParticleSystem::restore_archive(
            receiving.clone(),
            &archive,
            &mut game_engine::common::random_value::RandomState::default(),
        )
        .unwrap();
        assert!(Arc::ptr_eq(loaded.template(), &receiving));
        assert!(Arc::ptr_eq(sibling.template(), &receiving));
        assert_eq!(receiving.info().particle_type_name, "");
        assert_eq!(sibling.info().particle_type_name, "");
        let emitted = loaded
            .generate_particle_info(0, 1, &mut game_engine::common::random_value::RandomState::default())
            .unwrap();
        assert_eq!(emitted.lifetime, 99);
        assert_eq!(emitted.color_keys[1].color, [0.25, 0.25, 0.25]);
        assert_eq!(emitted.alpha_keys[0].value, 1.0);
        loaded.push_particle(Particle::new(&emitted, 1, 0));
        let mut frame = ParticleRenderFrame {
            preloaded_texture_assets: Arc::default(),
            uniforms: ParticleUniforms::default(),
            batches: Vec::new(),
            particles_rendered: 0,
            source_particle_count: 0,
            preparation_time: std::time::Duration::ZERO,
            scatter: Default::default(),
            heat_smudges: Vec::new(),
        };
        // Exercise the actual CPU collector without unrelated global SMUD
        // reset/collection: this is an ordinary sprite system.
        frame.collect_system_particles(&loaded, [0.0; 3]);
        assert_eq!(frame.particles_rendered, 1);
        assert_eq!(frame.source_particle_count, 1);
        assert_eq!(frame.batches.len(), 1);
        assert_eq!(frame.batches[0].shader_type, ParticleShaderType::Alpha);
        assert_eq!(frame.batches[0].texture_name, "SavedTexture");
        assert_eq!(frame.batches[0].vertices.len(), 1);
        assert_eq!(frame.batches[0].vertices[0].color, [1.0, 0.5, 0.25, 1.0]);
        assert!(Arc::ptr_eq(saved.template(), &authored));
    }

    fn contrail_system(blend: ParticleShaderType, texture: &str) -> ParticleSystem {
        let mut template = ParticleSystemTemplate::new("MissileDefenderMissileExhaust".into());
        template.artwork_shader = FieldShader::Trail;
        let info = template.info_mut();
        info.priority = ParticlePriorityType::WeaponTrail;
        info.particle_type_name = texture.into();
        info.particle_type = ParticleType::Streak;
        info.shader_type = blend;
        info.is_ground_aligned = false;
        let mut system =
            ParticleSystem::new_with_random(Arc::new(template), 1, false, &mut |lo, _| lo);
        for (id, x, color) in [
            (0, 0., [1.0, 0.2, 0.0]),
            (1, 4., [1.0, 0.6, 0.1]),
            (2, 8., [1.0, 0.9, 0.3]),
        ] {
            let mut info = ParticleInfo::default();
            info.position = Vec3::new(x, 0., 2.);
            info.size = 0.5;
            info.color_keys[0].color = color;
            system.push_particle(Particle::new(&info, id, 0));
        }
        system
    }

    fn prepare_contrails(count: usize) -> ParticleRenderFrame {
        let systems = (0..count)
            .map(|_| contrail_system(ParticleShaderType::Additive, "EXContrail.tga"))
            .collect::<Vec<_>>();
        let refs = systems.iter().collect::<Vec<_>>();
        let frame = ParticleRenderFrame::prepare_owned(
            &refs,
            &ParticleUniforms::default(),
            false,
            &mut |_, _| unreachable!(),
        );
        assert!(frame.batches.iter().all(|batch| batch.field == FieldShader::Trail));
        frame
    }

    #[test]
    fn contrail_single_ribbon_is_identical_at_default_exposure() {
        let mut frame = prepare_contrails(1);
        let before = frame.clone();
        frame.apply_sprite_preferences(false, false);
        assert_eq!(frame, before);
    }

    #[test]
    fn contrail_crowd_dims_every_ribbon_endpoint_without_compounding() {
        let mut frame = prepare_contrails(20);
        frame.apply_sprite_preferences(false, false);
        for batch in &frame.batches {
            assert_eq!(batch.vertices.len(), 2);
            assert!((batch.vertices.first().unwrap().contact_plane[3] - 0.58).abs() < 1e-6);
            assert!((batch.vertices.last().unwrap().contact_plane[3] - 0.58).abs() < 1e-6);
        }
        let once = frame.clone();
        frame.apply_sprite_preferences(false, false);
        assert_eq!(frame, once);
    }

    #[test]
    fn contrail_gentle_preference_dims_even_a_single_ribbon() {
        let mut frame = prepare_contrails(1);
        frame.apply_sprite_preferences(false, true);
        assert!(frame
            .batches
            .iter()
            .flat_map(|batch| &batch.vertices)
            .all(|vertex| vertex.contact_plane[3] == 0.52));
    }

    #[test]
    fn contrail_dimming_leaves_alpha_and_other_trails_unchanged() {
        let mut systems = (0..5)
            .map(|_| contrail_system(ParticleShaderType::Additive, "EXContrail.tga"))
            .collect::<Vec<_>>();
        systems.push(contrail_system(ParticleShaderType::Alpha, "EXContrail.tga"));
        systems.push(contrail_system(ParticleShaderType::Additive, "EXOtherTrail.tga"));
        let refs = systems.iter().collect::<Vec<_>>();
        let mut frame = ParticleRenderFrame::prepare_owned(
            &refs,
            &ParticleUniforms::default(),
            false,
            &mut |_, _| unreachable!(),
        );
        frame.apply_sprite_preferences(false, false);
        let dimmed = 1.0 - 0.42 / 16.;
        for batch in &frame.batches[..5] {
            assert!(batch
                .vertices
                .iter()
                .all(|vertex| (vertex.contact_plane[3] - dimmed).abs() < 1e-6));
        }
        for batch in &frame.batches[5..] {
            assert!(batch
                .vertices
                .iter()
                .all(|vertex| vertex.contact_plane[3] == 1.));
        }
    }

    #[test]
    fn contrail_original_preference_restores_neutral_exposure_and_the_atlas() {
        let mut frame = prepare_contrails(20);
        frame.apply_sprite_preferences(false, false);
        assert!((frame.batches[0].vertices[0].contact_plane[3] - 0.58).abs() < 1e-6);
        frame.apply_sprite_preferences(true, false);
        for batch in &frame.batches {
            assert_eq!(batch.field, FieldShader::Classic);
            for vertex in &batch.vertices {
                assert_eq!(vertex.contact_plane, [0., 0., 0., 1.]);
                assert_eq!(vertex.uv_rect, [0., 0., 1., 1.]);
            }
        }
    }

    #[test]
    fn volume_source_count_excludes_layer_instances() {
        // hq-twhpt — on-screen diagnostic uses source points, not 6x layers.
        let mut authored = ParticleSystemTemplate::new("VolSrcCount".into());
        authored.info_mut().particle_type = ParticleType::VolumeParticle;
        authored.info_mut().shader_type = ParticleShaderType::Alpha;
        authored.info_mut().particle_type_name = "vol.tga".into();
        let template = Arc::new(authored);
        let mut system =
            ParticleSystem::new_with_random(template, 1, false, &mut |lo, _| lo);
        let base = ParticleInfo::default();
        for i in 0..8 {
            let mut particle = Particle::new(&base, i, 0);
            particle.size = 1.0;
            particle.alpha = 1.0;
            system.push_particle(particle);
        }
        let uniforms = ParticleUniforms::default();
        let frame =
            ParticleRenderFrame::prepare_owned(&[&system], &uniforms, false, &mut |a, _| a);
        assert_eq!(frame.source_particle_count, 8);
        assert_eq!(
            frame.particles_rendered,
            8 * OPTIMUM_VOLUME_PARTICLE_DEPTH as usize
        );
    }
}

#[cfg(test)]
#[path = "particle_render_frame/volume_tests.rs"]
mod volume_tests;

impl ParticleRenderFrame {
    /// Apply accessibility and display preferences to this view only. The
    /// simulation, replay state and the mod's authored template are unchanged.
    pub fn apply_sprite_preferences(&mut self, original: bool, gentle: bool) {
        if !original {
            // Hot additive trails carry the previous endpoint RGB in
            // contact_plane.xyz; reserve w for their shared exposure. Classic
            // restoration below returns the whole lane to its neutral plane.
            let is_contrail = |batch: &PreparedParticleBatch| {
                batch.field == FieldShader::Trail
                    && batch.shader_type == ParticleShaderType::Additive
                    && batch.texture_name.eq_ignore_ascii_case("EXContrail.tga")
                    && !batch.vertices.is_empty()
            };
            let count = self.batches.iter().filter(|batch| is_contrail(batch)).count();
            if count > 0 {
                let exposure = if gentle {
                    0.52
                } else {
                    1.0 - 0.42 * ((count.saturating_sub(4) as f32) / 16.).min(1.)
                };
                for batch in self.batches.iter_mut().filter(|batch| is_contrail(batch)) {
                    for vertex in &mut batch.vertices {
                        vertex.contact_plane[3] = exposure;
                    }
                }
            }
        }
        if !original && !gentle {
            return;
        }
        for batch in &mut self.batches {
            if batch.field == FieldShader::Classic {
                continue;
            }
            if original {
                let ribbon = batch.shader_type == ParticleShaderType::Additive && batch.field == FieldShader::Trail;
                batch.field = FieldShader::Classic;
                batch.verify_artwork = false;
                let impact = batch.impact.take();
                for vertex in &mut batch.vertices {
                    vertex.uv_rect = [0., 0., 1., 1.];
                    if ribbon { vertex.contact_plane = [0., 0., 0., 1.]; }
                    if impact.is_some() {
                        vertex.color[3] = 1.;
                        vertex.contact_plane = [0., 0., 0., 1.];
                    }
                }
            } else if !matches!(batch.field, FieldShader::Trail | FieldShader::VolumeGlow) {
                if let Some(Impact::Dust(dust)) = &mut batch.impact {
                    dust.explosive = false;
                }
                if let Some(Impact::Grains { burst_age, .. } | Impact::Fragment { burst_age, .. }) = &mut batch.impact {
                    *burst_age = None;
                }
                for vertex in &mut batch.vertices {
                    if matches!(batch.impact, Some(Impact::Grains { .. }) | Some(Impact::Fragment { .. })) {
                        vertex.color[3] = 1.;
                    } else if matches!(batch.field, FieldShader::Burst { .. } | FieldShader::Fireball) {
                        // Gentle effects attenuate the flash without prolonging it.
                        vertex.uv_rect[3] *= 0.65;
                    } else {
                        vertex.uv_rect[2] *= 0.25;
                    }
                }
            }
        }
    }

    /// One terrain lookup per emitter. Dirt keeps its launch material as
    /// it crosses a tile boundary. Never recolor fire or collapse smoke.
    pub fn apply_impact_surfaces(
        &mut self,
        sample: impl Fn(f32, f32) -> crate::terrain::scorch_mesh::ImpactSurface,
    ) {
        self.apply_impact_contacts(|pos| (sample(pos.x, pos.y), None));
    }

    /// Receives Z-up launch points so an intact deck can cover water below it.
    pub fn apply_impact_contacts(
        &mut self,
        sample: impl Fn(Vec3) -> (crate::terrain::scorch_mesh::ImpactSurface, Option<f32>),
    ) {
        let field = impact::Overlap::collect(&self.batches);
        for i in 0..self.batches.len() {
            let batch = &mut self.batches[i];
            for cloud in batch.resolve_impact(field.neighbors(batch), &sample) {
                self.particles_rendered += cloud.vertices.len();
                self.batches.push(cloud);
            }
        }
    }

    /// Heightmap-only callers have no water or elevated support layers.
    pub fn soften_ground_contacts(&mut self, mut sample: impl FnMut(f32, f32) -> (f32, [f32; 3])) {
        self.soften_surface_contacts(|p| {
            let (height, normal) = sample(p.x, p.y);
            crate::effects::particle_manager::ParticleSurface {
                height, normal: Vec3::from(normal), water: None,
            }
        });
    }

    /// Sample the final Z-up position after wind displacement. Use the same
    /// deck, wall and submerged floor selection as falling particles.
    pub fn soften_surface_contacts(
        &mut self,
        mut sample: impl FnMut(Vec3) -> crate::effects::particle_manager::ParticleSurface,
    ) {
        if self.uniforms.source_z_up == 0 {
            return;
        }
        for batch in &mut self.batches {
            let impact = batch.shader_type == ParticleShaderType::Additive
                && matches!(batch.field,
                    FieldShader::Fireball | FieldShader::Burst { .. } | FieldShader::Combustion { .. } | FieldShader::Glow { .. });
            if batch.shader_type != ParticleShaderType::Alpha && !impact {
                continue;
            }
            let solid = batch.solid_grains();
            for vertex in &mut batch.vertices {
                if vertex.billboard < 0.5 {
                    continue;
                }
                if batch.impact.is_some() && vertex.contact_plane[2] > 0.
                    && matches!(batch.field, FieldShader::Grit { .. })
                {
                    vertex.billboard = 0.;
                    vertex.position[2] += 0.06;
                    if !solid {
                        let patch = 2.2 + 2.6 * vertex.uv_rect[1];
                        let width = vertex.size[0].clamp(patch, 2. * patch);
                        vertex.size = [width, width * 0.78];
                        vertex.uv_rect[2] = 0.;
                        vertex.uv_rect[3] *= 0.82;
                    }
                    continue;
                }
                let z = vertex.position[2];
                let surface = sample(Vec3::from(vertex.position));
                let (height, normal) = if solid {
                    (surface.height, surface.normal)
                } else {
                    surface.air_boundary()
                };
                let [nx, ny, nz] = normal.to_array();
                if nz > 0.1 && height.is_finite() && nx.is_finite() && ny.is_finite() {
                    if solid {
                        // Keep the solid center above the surface during a bounce.
                        let radius = vertex.size[1] * 0.11;
                        vertex.position[2] += radius;
                        let inv = (0.45 * radius).recip();
                        vertex.contact_plane = [nx * inv, ny * inv, nz * inv,
                            (z + radius - height) * nz * inv];
                        continue;
                    }
                    // Local plane with upward normal. Interpolate distance,
                    // then evaluate smoothstep per pixel, even on rotated puffs.
                    // A collapse can expand past 120 units. A seven-unit
                    // fade leaves a stack of visible cut lines across it.
                    let band = if matches!(batch.field, FieldShader::Grit { .. }
                        | FieldShader::Plume { .. } | FieldShader::DustFront
                        | FieldShader::Column | FieldShader::Crown)
                    {
                        36.
                    } else {
                        7.
                    };
                    let inv = (vertex.size[1] * 0.24).clamp(0.4, band).recip();
                    vertex.contact_plane = [nx * inv, ny * inv, nz * inv, (z - height) * nz * inv];
                }
            }
        }
    }

    /// Apply the same clip transform as decals and heat haze after scene culling.
    pub fn set_attachment_projection(&mut self, projection: [[f32; 4]; 4]) {
        self.uniforms.projection_matrix = projection;
    }

    pub fn needs_soft_depth(&self) -> bool {
        self.batches.iter().any(|b| b.field != FieldShader::Classic
            && matches!(b.shader_type, ParticleShaderType::Alpha | ParticleShaderType::Additive)
            && b.vertices.iter().any(|v| v.billboard > 0.5))
    }

    pub fn preloaded_texture_assets(&self) -> &[String] {
        &self.preloaded_texture_assets
    }
    pub(crate) fn with_preloaded_texture_assets(mut self, names: Arc<[String]>) -> Self {
        self.preloaded_texture_assets = names;
        self
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[test]
#[ignore = "requires a native GPU adapter"]
fn water_impact_ripple_expands_on_native_gpu() {
    use crate::system::particle_sys::ParticleInfo;
    use wgpu::*;
    crate::test_support::ensure_ambient_host();
    if let Some(base) = std::env::var_os("GENERALS_BASE_DIR") {
        use game_engine::common::system::big_file_system::BigArchiveBackend;
        use game_engine::common::system::file_system::{FileSystemBackend, get_file_system};
        let fs = get_file_system();
        let mut files = fs.lock().unwrap();
        let big = files.ensure_backend(BigArchiveBackend::new);
        if let Some(zh) = std::env::var_os("GENERALS_RETAIL_CONTENT_ROOT") {
            big.add_search_path(zh);
        }
        big.add_search_path(base);
        big.init();
    }
    let instance = Instance::default();
    let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
    let (device, queue) = pollster::block_on(adapter.request_device(&Default::default())).unwrap();
    let (device, queue) = (Arc::new(device), Arc::new(queue));
    let format = TextureFormat::Rgba8Unorm;
    let mut renderer = ParticleRenderer::new(device.clone(), queue.clone(), format).unwrap();
    for texture in [
        "EXSmokePuff.tga",
        "EXWater04.tga",
        "EXWater05.tga",
        "EXShockWav.tga",
    ] {
        renderer.ensure_authored_texture_loaded(texture);
        assert!(
            renderer.retail_field_textures.contains(texture),
            "{texture} missing"
        );
    }
    let size = Extent3d {
        width: 256,
        height: 256,
        depth_or_array_layers: 1,
    };
    let color = device.create_texture(&TextureDescriptor {
        label: None,
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format,
        usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let depth = device.create_texture(&TextureDescriptor {
        label: None,
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format: ww3d_gpu::SCENE_DEPTH_FORMAT,
        usage: TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let projection = Mat4::orthographic_rh(-80., 80., -80., 80., -30., 30.).to_cols_array_2d();
    let mut render = |ticks: u32, ripple_only: bool, clear: Color, split: bool| {
        let mut template = ParticleSystemTemplate::new("MortarDust".into());
        let info = template.info_mut();
        info.particle_type = ParticleType::Particle;
        info.shader_type = ParticleShaderType::Alpha;
        info.particle_type_name = "EXSmokePuff.tga".into();
        info.start_size.min = 8.;
        info.start_size.max = 8.;
        let mut system =
            ParticleSystem::new_with_random(Arc::new(template), 1, false, &mut |lo, _| lo);
        for (i, personality) in [1, 2, 3, 4, 5, 6, 7, 8].into_iter().enumerate() {
            let mut particle = Particle::new(&ParticleInfo::default(), personality, 0);
            particle.lifetime = 100;
            particle.lifetime_left = 100 - ticks;
            let angle = personality as f32 * 0.77;
            let radius = 1.4 + 1.1 * (i % 3) as f32;
            particle.position = Vec3::new(
                angle.cos() * radius,
                angle.sin() * radius * 0.7,
                -3. + 0.3 * i as f32,
            );
            particle.size = 8.;
            particle.alpha = 0.8;
            system.push_particle(particle);
        }
        let uniforms = ParticleUniforms {
            source_z_up: 1,
            projection_matrix: projection,
            ..Default::default()
        };
        let mut frame =
            ParticleRenderFrame::prepare_owned(&[&system], &uniforms, false, &mut |lo, _| lo);
        frame.apply_impact_contacts(|_| {
            (crate::terrain::scorch_mesh::ImpactSurface::Sand, Some(0.))
        });
        assert_eq!(frame.batches.len(), 4);
        if ripple_only {
            frame
                .batches
                .retain(|batch| matches!(batch.field, FieldShader::Ripple { .. }));
        }
        if split {
            let index = frame.batches.iter().position(|b| b.vertices.len() >= 2).unwrap();
            let mut tail = frame.batches[index].clone();
            tail.vertices = frame.batches[index].vertices.split_off(1);
            frame.batches.insert(index + 1, tail);
        }
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: &color.create_view(&Default::default()),
                    depth_slice: None,
                    resolve_target: None,
                    ops: Operations {
                        load: LoadOp::Clear(clear),
                        store: StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
                    view: &depth.create_view(&Default::default()),
                    depth_ops: Some(Operations {
                        load: LoadOp::Clear(1.),
                        store: StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            renderer.render_prepared_particles(&mut pass, &frame);
        }
        if split {
            let logical = frame.batches.iter().filter(|b| !b.vertices.is_empty()).count();
            assert_eq!(renderer.stats.batches_rendered, logical);
            assert!(renderer.stats.draw_calls < renderer.stats.batches_rendered);
        }
        let buffer = device.create_buffer(&BufferDescriptor {
            label: None,
            size: 256 * 1024,
            usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            color.as_image_copy(),
            TexelCopyBufferInfo {
                buffer: &buffer,
                layout: TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(1024),
                    rows_per_image: None,
                },
            },
            size,
        );
        queue.submit([encoder.finish()]);
        let (tx, rx) = std::sync::mpsc::channel();
        buffer
            .slice(..)
            .map_async(MapMode::Read, move |result| tx.send(result).unwrap());
        device.poll(PollType::wait_indefinitely()).unwrap();
        rx.recv().unwrap().unwrap();
        buffer.slice(..).get_mapped_range().unwrap().to_vec()
    };
    let early = render(4, true, Color::BLACK, false);
    let late = render(20, true, Color::BLACK, false);
    let unsplit = render(4, false, Color::BLACK, false);
    let split = render(4, false, Color::BLACK, true);
    assert!(unsplit == split);
    assert_eq!(early, render(4, true, Color::BLACK, false));
    if let Some(dir) = std::env::var_os("WATER_IMPACT_REVIEW_DIR") {
        std::fs::create_dir_all(&dir).unwrap();
        let dir = std::path::Path::new(&dir);
        image::save_buffer(
            dir.join("water-ripple-early.png"),
            &early,
            256,
            256,
            image::ColorType::Rgba8,
        )
        .unwrap();
        image::save_buffer(
            dir.join("water-ripple-late.png"),
            &late,
            256,
            256,
            image::ColorType::Rgba8,
        )
        .unwrap();
        let water = Color {
            r: 0.025,
            g: 0.10,
            b: 0.18,
            a: 1.0,
        };
        for ticks in [6, 20] {
            let scene = render(ticks, false, water, false);
            image::save_buffer(
                dir.join(format!("water-impact-{ticks}.png")),
                &scene,
                256,
                256,
                image::ColorType::Rgba8,
            )
            .unwrap();
        }
    }
    let footprint = |pixels: &[u8]| {
        let lit: Vec<usize> = pixels
            .chunks_exact(4)
            .enumerate()
            .filter_map(|(i, px)| {
                (u16::from(px[0]) + u16::from(px[1]) + u16::from(px[2]) > 8).then_some(i)
            })
            .collect();
        let width = lit
            .iter()
            .map(|i| i % 256)
            .max()
            .unwrap_or(0)
            .saturating_sub(lit.iter().map(|i| i % 256).min().unwrap_or(0));
        (lit.len(), width)
    };
    let (early_count, early_width) = footprint(&early);
    let (late_count, late_width) = footprint(&late);
    assert!(early_count > 50, "early ripple is invisible: {early_count}");
    assert!(
        late_width > early_width + 12,
        "ripple did not expand: {early_width} -> {late_width}"
    );
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[test]
#[ignore = "requires a native GPU adapter"]
fn field_shader_fades_at_edges_and_moves_inside_a_stationary_footprint() {
    use crate::system::particle_sys::ParticleInfo;
    use wgpu::*;
    crate::test_support::ensure_ambient_host();
    let instance = Instance::default();
    let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
    let (device, queue) = pollster::block_on(adapter.request_device(&Default::default())).unwrap();
    let (device, queue) = (Arc::new(device), Arc::new(queue));
    let format = TextureFormat::Rgba8Unorm;
    let mut renderer = ParticleRenderer::new(device.clone(), queue.clone(), format).unwrap();
    let size = Extent3d { width: 256, height: 256, depth_or_array_layers: 1 };
    let target = |format, usage| device.create_texture(&TextureDescriptor {
        label: None, size, mip_level_count: 1, sample_count: 1, dimension: TextureDimension::D2,
        format, usage, view_formats: &[],
    });
    let color = target(format, TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC);
    let depth = target(ww3d_gpu::SCENE_DEPTH_FORMAT, TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING);
    // Main mounts base Generals after Zero Hour. The client-only test host
    // otherwise lacks Textures.big, which contains the original EXPuddle.
    if let Some(base) = std::env::var_os("GENERALS_BASE_DIR") {
        use game_engine::common::system::big_file_system::BigArchiveBackend;
        use game_engine::common::system::file_system::{FileSystemBackend, get_file_system};
        {
            let fs = get_file_system();
            let mut files = fs.lock().unwrap();
            let big = files.ensure_backend(BigArchiveBackend::new);
            if let Some(zh) = std::env::var_os("GENERALS_RETAIL_CONTENT_ROOT") {
                big.add_search_path(zh);
            }
            big.add_search_path(base);
            big.init();
        }
        if let Some(source) = std::env::var_os("GENERALS_PARTICLE_INI") {
            let mut catalog = ParticleSystemManager::new();
            let parser = crate::effects::particle_ini_loader::ParticleSystemINIParser::default();
            let count = parser.load_particle_system_definitions(source, &mut catalog).unwrap();
            let mut selected = 0;
            let mut procedural = 0;
            let mut heat = 0;
            let mut materials = HashSet::new();
            let mut fallback = Vec::new();
            for template in catalog.templates.values() {

                let system = ParticleSystem::new_with_random(template.clone(), 1, false, &mut |lo, _| lo);
                let name = &system.info().particle_type_name;
                if system_is_heat_smudge(&system) {
                    heat += 1;
                    continue;
                }
                let style = sprite_shader(&system);
                if style.is_analytic() {
                    renderer.ensure_authored_texture_loaded(name);
                    assert!(renderer.unavailable_textures.contains(name), "{name}");
                    procedural += 1;
                    continue;
                }
                if style == FieldShader::Classic {
                    fallback.push(template.name());
                    continue;
                }
                if materials.insert(name.to_ascii_lowercase()) {
                    renderer.ensure_authored_texture_loaded(name);
                    assert!(renderer.retail_field_textures.contains(name), "{name}");
                }
                selected += 1;
            }
            fallback.sort_unstable();
            eprintln!("Retail coverage: {selected} textured, {procedural} analytic, {heat} heat, {} textures, {count} total definitions. Fallbacks: {fallback:?}", materials.len());
            assert_eq!(materials.len(), 74);
            assert_eq!((selected,heat), (1078,2));
            assert_eq!(procedural, 6);
            assert_eq!(fallback, ["CarCrushGlassDebris"]);
        }
        for name in [
            "EXLnzFlar2.tga", "EXexplo03.tga", "EXPuddle.tga", "EXCloud01.tga", "EXCloud02.tga", "EXSmokNew1.tga",
            "EXSmokePuff.tga", "EXDrtExp01.tga", "EXSmokePuf07.tga", "EXFire01.tga", "EXShockWav.tga", "EXWave01.tga", "EXWater04.tga",
        ] {
            renderer.ensure_authored_texture_loaded(name);
            assert!(renderer.retail_field_textures.contains(name), "{name}");
        }
    }
    let mask = image::RgbaImage::from_fn(128, 128, |x, y| {
        let l = ((x * 3 + y) % 256) as u8;
        image::Rgba([l, l, l, 255])
    });
    let image = DynamicImage::ImageRgba8(mask);
    let before = renderer.stats.gpu_memory_used;
    renderer.load_texture_image("decal-test", &image, true).unwrap();
    assert_eq!(renderer.texture_atlas["decal-test"].mip_level_count(), 1);
    renderer.load_texture_image("decal-test", &image, false).unwrap();
    assert_eq!(renderer.texture_atlas["decal-test"].mip_level_count(), 8);
    let chain_bytes = (0..8).map(|i| 4usize << (2 * i)).sum::<usize>();
    assert_eq!(renderer.stats.gpu_memory_used - before, chain_bytes);
    renderer.load_texture_image("EXPuddle.tga", &image, false).unwrap();
    // A reflected view shares the main world's field and clears with it.
    let mut scene = crate::fx_list::DisplayLightScene::default();
    for i in 0..5 {
        assert!(scene.create_pulse(crate::fx_list::DisplayLightPulse {
            pos: [64. * i as f32, 0., 5.],
            color: [0.3, 0.2, 0.1],
            inner_radius: 10.,
            outer_radius: 20.,
            increase_frames: 0,
            decay_frames: 5,
        }));
    }
    let mut main = ParticleRenderFrame::prepare_owned(
        &[], &ParticleUniforms::default(), false, &mut |_, _| unreachable!(),
    );
    let mut mirror = main.clone();
    assert!(renderer.scene_accents(&mut main, Some(&mut mirror), scene.lights(), 2, true).is_empty());
    assert_eq!(main.scatter, mirror.scatter);
    assert_eq!(mirror.scatter.lights[4].center_inv_range[0], 256.);
    assert!(renderer.scene_accents(&mut main, Some(&mut mirror), &[], 3, true).is_empty());
    assert_eq!(mirror.scatter, SurfacePulses::default());

    let preceding = std::cell::Cell::new(0usize);
    let coincident = std::cell::Cell::new(1usize);
    let light = std::cell::Cell::new(ScatterLight::default());
    let hillside = std::cell::Cell::new(false);
    let copies = std::cell::Cell::new(1);
    let sources = std::cell::Cell::new(1);
    let backdrop = std::cell::Cell::new(Color::BLACK);
    let soft = std::cell::Cell::new(false);
    let occluder = std::cell::Cell::new(1.0_f32);
    let sediment_only = std::cell::Cell::new(false);
    let ceiling = std::cell::Cell::new(false);
    let mut draw = |remaining, style, name: &str| {
        let mut template = ParticleSystemTemplate::new(name.into());
        template.field_shader = style;
        let info = template.info_mut();
        info.particle_type = ParticleType::Particle;
        info.shader_type = match style {
            _ if matches!(name, "MortarDebris" | "MortarDust" | "TankStruckDebris") => ParticleShaderType::Alpha,
            _ if name == "JetDebris" => ParticleShaderType::AlphaTest,
            _ if name == "exfthrower05.tga" => ParticleShaderType::Multiply,
            _ if name == "exgenbit02.tga" => ParticleShaderType::AlphaTest,
            _ if matches!(name,"exwater01.tga" | "exavalanche02.tga" | "exoilslick.tga" | "exleaflets1.tga") => ParticleShaderType::Alpha,
            _ if matches!(name, "NukeMushroomStem" | "NukeMushroomCloudRing" | "NukeShockwave" | "SmokeSmall" | "AirCarrierBowWake" | "StructureCollapseFinalShockwave") => ParticleShaderType::Alpha,
            FieldShader::Cutout { .. } => ParticleShaderType::AlphaTest,
            FieldShader::Soot { .. } => ParticleShaderType::Multiply,
            FieldShader::Puff { .. } |
            FieldShader::Spray { .. } |
            FieldShader::Frost { .. } |
            FieldShader::Oil { .. } |
            FieldShader::Fragment { .. } |
            FieldShader::Plume { .. } | FieldShader::Grit { .. } | FieldShader::Foam { .. } => ParticleShaderType::Alpha,
            _ => ParticleShaderType::Additive,
        };
        info.is_ground_aligned = !matches!(name, "MortarDebris" | "MortarDust" | "TankStruckDebris" | "JetDebris")
            && !name.starts_with("Nuke") && !hillside.get() && occluder.get() == 1.0;
        info.particle_type_name = match name {
            "MortarDebris" | "TankStruckDebris" | "JetDebris" => "EXDrtExp01.tga",
            "MortarDust" => "EXSmokePuff.tga",
            "FireLarge01" => "EXFire01.tga",
            "AirCarrierBowWake" => "EXWave01.tga",
            "Explosion" | "NukeMushroomExplosion" => "EXexplo03.tga",
            "NukeMushroomStem" | "NukeMushroomCloudRing" | "NukeShockwave" => "EXCloud01.tga",
            "SmokeSmall" | "StructureCollapseFinalShockwave" => "EXCloud01.tga",
            "StructureCollapseFinalExplosion" => "EXFireball03.tga",
            "StructureCollapseBurstExplosion" => "EXFire01.tga",
            _ if name.ends_with(".tga") => name,
            _ => "EXPuddle.tga",
        }.into();
        match name {
            "TankStruckDebris" => {
                template.info_mut().start_size.min = 10.;
                template.info_mut().start_size.max = 10.;
            }
            "JetDebris" => {
                template.info_mut().start_size.min = 0.25;
                template.info_mut().start_size.max = 1.;
            }
            _ => {}
        }
        let mut system = ParticleSystem::new_with_random(Arc::new(template), 1, false, &mut |lo, _| lo);
        let mut particle = Particle::new(&ParticleInfo::default(), 7, 60);
        if name == "MortarDust" { particle.create_timestamp = 0; }
        particle.lifetime = 90;
        particle.lifetime_left = remaining;
        particle.position = Vec3::new(0., 0., 0.5);
        particle.size = 2.;
        if matches!(name, "TankStruckDebris" | "JetDebris") {
            particle.personality = 2;
            particle.create_timestamp = 0;
            particle.size = if name == "TankStruckDebris" { 10. } else { 0.75 };
            particle.velocity = Vec3::new(1.5, 0.25, if name == "JetDebris" { 2. } else { 0. });
            particle.last_position = particle.position - particle.velocity;
        }
        particle.color = match name {
            "FireLarge01" => [1., 0.83, 0.57],
            "AirCarrierBowWake" => [0.86, 0.95, 1.],
            "Explosion" => [1., 0.68, 0.36],
            "StructureCollapseFinalExplosion" | "StructureCollapseBurstExplosion" => [1.; 3],
            "StructureCollapseFinalShockwave" => [233./255., 227./255., 224./255.],
            "SmokeSmall" => [0.9, 0.86, 0.8],
            "TankStruckDebris" => [173./255.; 3],
            "JetDebris" => [83./255.; 3],
            "exfireball04.tga" => [1.,0.64,0.27],
            "exspark01.tga" => [1.,0.8,0.34],
            _ if name.ends_with(".tga") => [0.72,0.87,1.],
            _ => [0.32, 0.52, 1.],
        };
        particle.alpha = if name == "FireLarge01" && style == FieldShader::Auto { 0. } else { 1. };
        system.push_particle(particle);
        let uniforms = ParticleUniforms { source_z_up: 1, ..Default::default() };
        let mut frame = ParticleRenderFrame::prepare_owned(&vec![&system; sources.get()], &uniforms, false, &mut |lo, _| lo);
        if sources.get() > 1 || matches!(name, "MortarDebris" | "MortarDust" | "TankStruckDebris" | "JetDebris") {
            frame.apply_impact_surfaces(|_, _| crate::terrain::scorch_mesh::ImpactSurface::Sand);
        }
        if hillside.get() {
            frame.soften_ground_contacts(|_, _| (0.5, [0., 0.8, 0.6]));
        }
        // The identity projection only covers z=0..1. Follow the rising
        // puff so both ceiling coverage and incident light are measured
        // at the same camera depth. The motion test checks world height.
        if name == "MortarDust" {
            frame.batches[0].vertices[0].position[2] = 0.5;
        }
        if sediment_only.get() {
            // Frame the cloud alone in the identity camera. Leave actual
            // shader time, pigment and optical density untouched.
            frame.batches.retain(|batch| batch.soil_cloud());
            let v = &mut frame.batches[0].vertices[0];
            v.position = [0., 0., 0.5];
            v.size = [1.5; 2];
        }
        if ceiling.get() {
            frame.batches[0].vertices[0].ceiling_plane = [0., -4., 0., 0.];
        }
        let first = frame.batches[0].vertices[0];
        frame.batches[0].vertices.resize(copies.get(), first);
        frame.scatter.lights[..preceding.get()].fill(ScatterLight {
            center_inv_range: [512., 0., 0., 0.25],
            rgb: [0., 1., 0., 0.],
        });
        frame.scatter.lights[preceding.get()..preceding.get() + coincident.get()].fill(light.get());
        frame.scatter.index();
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: &color.create_view(&Default::default()), depth_slice: None, resolve_target: None,
                    ops: Operations { load: LoadOp::Clear(if name=="exfthrower05.tga" || name=="exoilslick.tga" { Color::WHITE } else { backdrop.get() }), store: StoreOp::Store },
                })],
                depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
                    view: &depth.create_view(&Default::default()),
                    depth_ops: Some(Operations { load: LoadOp::Clear(occluder.get()), store: StoreOp::Store }),
                    stencil_ops: None,
                }), ..Default::default()
            });
            if soft.get() {
                drop(pass);
                renderer.render_soft_particles(&mut encoder, &color.create_view(&Default::default()),
                    &depth.create_view(&Default::default()), &frame);
            } else {
                renderer.render_prepared_particles(&mut pass, &frame);
            }
        }
        let buffer = device.create_buffer(&BufferDescriptor {
            label: None, size: 256 * 1024, usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ, mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(color.as_image_copy(), TexelCopyBufferInfo {
            buffer: &buffer, layout: TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(1024), rows_per_image: None },
        }, size);
        queue.submit([encoder.finish()]);
        let (tx, rx) = std::sync::mpsc::channel();
        buffer.slice(..).map_async(MapMode::Read, move |result| tx.send(result).unwrap());
        device.poll(PollType::wait_indefinitely()).unwrap();
        rx.recv().unwrap().unwrap();
        let pixels = buffer.slice(..).get_mapped_range().unwrap().to_vec();
        pixels
    };
    if std::env::var_os("GENERALS_BASE_DIR").is_some() {
        let ignition = draw(89, FieldShader::Auto, "MortarDust");
        ceiling.set(true);
        let sheltered = draw(89, FieldShader::Auto, "MortarDust");
        ceiling.set(false);
        let coverage = |data: &[u8]| data.chunks_exact(4).filter(|px| px[0] > 0).count();
        assert!((1..coverage(&ignition)).contains(&coverage(&sheltered)));
        let cooling = draw(55, FieldShader::Auto, "MortarDust");
        assert_eq!(ignition, draw(89, FieldShader::Auto, "MortarDust"));
        let peak = |image: &[u8]| image.chunks_exact(4).map(|p| p[0]).max().unwrap();
        assert!(peak(&ignition) > peak(&cooling) && peak(&cooling) > 0);
        // A passing flash lights cooled sediment without restarting its
        // ignition clock, adding coverage or leaking into the other channels.
        light.set(ScatterLight { center_inv_range: [0., 0., 0.5, 0.12], rgb: [1., 0., 0., 0.] });
        let scattered = draw(55, FieldShader::Auto, "MortarDust");
        let mut gain = 0;
        for (lit, dark) in scattered.chunks_exact(4).zip(cooling.chunks_exact(4)) {
            assert_eq!(lit[1..], dark[1..]);
            gain = gain.max(lit[0].saturating_sub(dark[0]));
        }
        assert!(gain > 0);
        light.set(ScatterLight::default());
        assert_eq!(cooling, draw(55, FieldShader::Auto, "MortarDust"));
        sediment_only.set(true);
        let suspended = draw(35, FieldShader::Auto, "MortarDebris");
        let thinning = draw(25, FieldShader::Auto, "MortarDebris");
        assert!(peak(&suspended) > peak(&thinning) && peak(&thinning) > 0);
        sediment_only.set(false);
        let chip = draw(70, FieldShader::Auto, "MortarDebris");
        let area = chip.chunks_exact(4).filter(|px| px[0] > 0).count();
        assert!((30..16000).contains(&area), "unexpected grain footprint: {area}");
        assert_eq!(chip, draw(35, FieldShader::Auto, "MortarDebris"));
        assert_ne!(chip, draw(70, FieldShader::Classic, "MortarDebris"));
        let hot_shard = draw(85, FieldShader::Auto, "TankStruckDebris");
        let cool_shard = draw(60, FieldShader::Auto, "TankStruckDebris");
        let stock_shard = draw(85, FieldShader::Classic, "TankStruckDebris");
        assert_ne!(hot_shard, stock_shard);
        assert_eq!(hot_shard, draw(85, FieldShader::Auto, "TankStruckDebris"));
        assert!(peak(&hot_shard) > peak(&cool_shard) && peak(&cool_shard) > 0);
        let channel = |pixels: &[u8], channel: usize| pixels.chunks_exact(4)
            .map(|px| u32::from(px[channel])).sum::<u32>();
        assert!(channel(&cool_shard, 2) > channel(&cool_shard, 0));
        let jet_shard = draw(85, FieldShader::Auto, "JetDebris");
        assert!(jet_shard.chunks_exact(4).any(|px| px[..3].iter().any(|c| *c > 0)));
        assert_ne!(jet_shard, draw(85, FieldShader::Classic, "JetDebris"));
        assert_eq!(jet_shard, draw(85, FieldShader::Auto, "JetDebris"));
        for (name,style) in [
            ("exlnzflar2.tga", FieldShader::Glow { motion: 1., density: 1. }),
            ("exspark01.tga", FieldShader::Spark { motion: 1., density: 1. }),
            ("exshockwav.tga", FieldShader::Wave { motion: 1., density: 1. }),
            ("exfireball04.tga", FieldShader::Combustion { motion: 1., density: 1. }),
            ("exhack0.tga", FieldShader::Signal { motion: 1., density: 1. }),
            ("exwater01.tga", FieldShader::Spray { motion: 1., density: 1. }),
            ("exavalanche02.tga", FieldShader::Frost { motion: 1., density: 1. }),
            ("exoilslick.tga", FieldShader::Oil { motion: 1., density: 1. }),
            ("exleaflets1.tga", FieldShader::Fragment { motion: 1., density: 1. }),
            ("exgenbit02.tga", FieldShader::Cutout { motion: 1., density: 1. }),
            ("exfthrower05.tga", FieldShader::Soot { motion: 1., density: 1. }),
        ] {
            let base = draw(60, FieldShader::Classic, name);
            let enhanced = draw(60, style, name);
            assert!(base != enhanced, "unchanged material {name}");
            assert_eq!(enhanced, draw(60, style, name), "unstable material {name}");
        }
        for name in [
            "NukeMushroomExplosion", "NukeMushroomStem", "NukeMushroomCloudRing", "NukeShockwave",
            "FireLarge01", "AirCarrierBowWake", "StructureCollapseFinalShockwave",
            "StructureCollapseFinalExplosion", "StructureCollapseBurstExplosion",
        ] {
            let original = draw(60, FieldShader::Classic, name);
            let enhanced = draw(60, FieldShader::Auto, name);
            assert!(enhanced.chunks_exact(4).any(|px| px[0] > 0), "empty {name}");
            assert!(original != enhanced, "no visible change for {name}");
            assert_eq!(enhanced, draw(60, FieldShader::Auto, name));
            assert_ne!(enhanced, draw(25, FieldShader::Auto, name));
        }
        let cloud = draw(60, FieldShader::Auto, "SmokeSmall");
        let stock = draw(60, FieldShader::Classic, "SmokeSmall");
        assert_ne!(cloud, stock);
        assert_eq!(cloud, draw(60, FieldShader::Auto, "SmokeSmall"));
        assert_ne!(cloud, draw(20, FieldShader::Auto, "SmokeSmall"));
        let original = draw(80, FieldShader::Classic, "Explosion");
        let impact = draw(80, FieldShader::Auto, "Explosion");
        let cooling = draw(15, FieldShader::Auto, "Explosion");
        let core_light = |pixels: &[u8]| -> u32 {
            pixels.chunks_exact(4).enumerate()
                .filter(|(i, _)| (96..160).contains(&(i % 256)) && (96..160).contains(&(i / 256)))
                .map(|(_, rgba)| u32::from(rgba[0]) + u32::from(rgba[1]) + u32::from(rgba[2]))
                .sum()
        };
        assert!(core_light(&impact) > core_light(&original));
        assert!(core_light(&impact) > core_light(&cooling));
        assert_eq!(impact, draw(80, FieldShader::Auto, "Explosion"));
        sources.set(5);
        let volley = draw(80, FieldShader::Auto, "Explosion");
        sources.set(1);
        let area = |pixels: &[u8]| pixels.chunks_exact(4).filter(|p| p[0] > 28).count();
        assert!(area(&volley) > area(&impact));
        assert!(area(&volley) < 3 * area(&impact));
        assert!(core_light(&volley) < core_light(&impact) * 2);
        if let Some(dir) = std::env::var_os("GENERALS_IMPACT_CAPTURE_DIR") {
            let dir = std::path::Path::new(&dir);
            for (file, pixels) in [("single.png", impact), ("cluster.png", volley)] {
                let mut image = image::RgbaImage::from_raw(256, 256, pixels).unwrap();
                for pixel in image.pixels_mut() { pixel[3] = 255; }
                image.save(dir.join(file)).unwrap();
            }
        }
    }
    // Hold the soot geometry fixed. A fifth local light still contributes,
    // with diminishing returns, and never thickens the smoke.
    let mut last_energy = 0;
    let mut previous_gain = u64::MAX;
    let mut coverage = None;
    light.set(ScatterLight { center_inv_range: [0., 0., 0., 0.25], rgb: [0.28, 0.09, 0.02, 0.] });
    for count in 0..=5 {
        coincident.set(count);
        let pixels = draw(80, FieldShader::Plume { motion: 1., density: 1. }, "SmokeSmall");
        let energy = pixels.chunks_exact(4).map(|p| p[0] as u64).sum::<u64>();
        let alpha: Vec<_> = pixels.chunks_exact(4).map(|p| p[3]).collect();
        assert_eq!(&alpha, coverage.get_or_insert_with(|| alpha.clone()));
        if count > 0 {
            assert!(energy > last_energy, "missing light {count}");
            assert!(energy - last_energy < previous_gain);
            previous_gain = energy - last_energy;
        }
        last_energy = energy;
        if [0, 1, 5].contains(&count) && let Some(dir) = std::env::var_os("GENERALS_IMPACT_CAPTURE_DIR") {
            let mut image = image::RgbaImage::from_raw(256, 256, pixels).unwrap();
            for pixel in image.pixels_mut() { pixel[3] = 255; }
            image.save(std::path::Path::new(&dir).join(format!("smoke-{count}.png"))).unwrap();
        }
    }
    coincident.set(1);
    light.set(ScatterLight::default());
    for style in [FieldShader::Plume { motion: 1., density: 1. }, FieldShader::Grit { motion: 1., density: 1. }] {
        let unlit = draw(80, style, "AnthraxFieldLarge");
        let mut flash = ScatterLight { center_inv_range: [0., 0., 0., 0.25], rgb: [1., 0., 0., 0.] };
        light.set(flash);
        let lit = draw(80, style, "AnthraxFieldLarge");
        preceding.set(31);
        assert_eq!(lit, draw(80, style, "AnthraxFieldLarge"));
        preceding.set(0);
        assert!(lit.chunks_exact(4).zip(unlit.chunks_exact(4)).any(|(a,b)| a[0] > b[0]));
        // A red light adds no green or blue. Where it saturates, the highlight
        // rolloff may only scale them down to keep the hue (Enhanced lighting).
        assert!(lit.chunks_exact(4).zip(unlit.chunks_exact(4)).all(|(a,b)| a[1] <= b[1] && a[2] <= b[2] && a[3] == b[3]));
        flash.center_inv_range[0] = 20.;
        light.set(flash);
        assert_eq!(unlit, draw(80, style, "AnthraxFieldLarge"));
        light.set(ScatterLight::default());
    }
    let burst = FieldShader::Burst { motion: 1., density: 1. };
    // Overlapping premultiplied lobes absorb the background in proportion to coverage.
    backdrop.set(Color::TRANSPARENT);
    occluder.set(0.99); // Standing sprites, clear depth behind both lobes.
    for style in [burst, FieldShader::Fireball] {
        let one = draw(80, style, "AnthraxFieldLarge");
        copies.set(2);
        let pair = draw(80, style, "AnthraxFieldLarge");
        copies.set(1);
        let mut samples = 0;
        for (a, b) in one.chunks_exact(4).zip(pair.chunks_exact(4)) {
            if (36..200).contains(&a[2]) {
                let v = f32::from(a[2]);
                let used = f32::from(a[3]);
                assert!((f32::from(b[2]) - v * (2. - used / 255.)).abs() <= 2., "{style:?} {v} -> {}", b[2]);
                samples += 1;
            }
        }
        assert!(samples > 50, "no visible overlap for {style:?}");
    }
    // A screen-only blend would leave this white background unchanged.
    backdrop.set(Color::WHITE);
    let impact = draw(80, burst, "AnthraxFieldLarge");
    assert!(impact.chunks_exact(4).filter(|p| p[0] > p[2].saturating_add(20)).count() > 100);
    let snow = draw(80, FieldShader::Fireball, "AnthraxFieldLarge");
    assert!(snow.chunks_exact(4).any(|p| p[0].abs_diff(p[2]) > 10));
    assert_eq!(&snow[..3], &[255; 3]);
    backdrop.set(Color::BLACK);
    // A roof at increasing distances behind a puff should reveal it gradually.
    soft.set(true);
    // Validate the debris pipeline against a read-only scene depth attachment.
    let _ = draw(80, FieldShader::Cutout { motion: 1., density: 1. }, "exgenbit02.tga");
    let mut previous = 0;
    occluder.set(0.5);
    let touching = draw(80, FieldShader::Auto, "StructureCollapseFinalShockwave");
    assert!(touching.chunks_exact(4).all(|p| p[0] == 0));
    for z in [0.58, 0.71, 0.92] {
        occluder.set(z);
        let puff = draw(80, FieldShader::Auto, "StructureCollapseFinalShockwave");
        let energy: u64 = puff.chunks_exact(4).map(|p| u64::from(p[0])).sum();
        assert!(energy > previous, "depth {z} produced {energy} after {previous}");
        previous = energy;
    }
    soft.set(false);
    // A wall in front of the sprite center (z = 0.5) must occlude the rim
    // without hiding the part of a fireball projecting through the wall.
    let lit_count = |pixels: &[u8]| pixels.chunks_exact(4).filter(|p| p[2] > 0).count();
    occluder.set(0.6);
    let uncovered = draw(80, burst, "AnthraxFieldLarge");
    occluder.set(0.14);
    let exposed = draw(80, burst, "AnthraxFieldLarge");
    assert!(lit_count(&exposed) > 0 && lit_count(&exposed) < lit_count(&uncovered));
    assert_eq!(lit_count(&draw(80, FieldShader::Classic, "AnthraxFieldLarge")), 0);
    occluder.set(1.0);
    // Face a sloped bank with the center at ground level. The hot center
    // must survive, with a smooth falloff below it before depth rejection.
    for style in [
        FieldShader::Burst { motion: 1., density: 1. },
        FieldShader::Glow { motion: 1., density: 1. },
        FieldShader::Combustion { motion: 1., density: 1. },
    ] {
        let free = draw(80, style, "AnthraxFieldLarge");
        hillside.set(true);
        let contact = draw(80, style, "AnthraxFieldLarge");
        hillside.set(false);
        let blue = |pixels: &[u8], y: usize| pixels[y * 1024 + 4 * 128 + 2];
        assert_eq!(blue(&contact, 64), blue(&free, 64));
        assert!(blue(&contact, 128) > 0);
        assert!(blue(&contact, 144) < blue(&free, 144));
        assert_eq!(blue(&contact, 175), 0);
    }
    let mut render = |remaining, style| draw(remaining, style, "AnthraxFieldLarge");
    // Same filename, different pixels. Auto must preserve the authored UVs.
    let classic = render(80, FieldShader::Classic);
    assert_eq!(classic, render(80, FieldShader::Auto));
    let still = FieldShader::Mist { motion: 0., density: 1. };
    assert_eq!(render(80, still), render(15, still));
    let mist = FieldShader::Mist { motion: 1., density: 1. };
    let start = render(80, mist);
    assert_ne!(start, classic);
    assert_ne!(start, render(80, FieldShader::Mist { motion: 1., density: 0.5 }));
    assert_eq!(start, render(80, mist));
    let end = render(15, mist);
    assert_ne!(start, end);
    let radiance = FieldShader::Radiance { motion: 1., density: 1. };
    let glow = render(80, radiance);
    assert_ne!(glow, start);
    assert_eq!(glow, render(80, radiance));
    assert_ne!(glow, render(15, radiance));
    for style in [
        FieldShader::Plume { motion: 1., density: 1. },
        FieldShader::Grit { motion: 1., density: 1. },
        FieldShader::Burst { motion: 1., density: 1. },
        FieldShader::Flame { motion: 1., density: 1. },
        FieldShader::Ripple { motion: 1., density: 1. },
        FieldShader::Cutout { motion: 1., density: 1. },
        FieldShader::Point { motion: 1., density: 1. },
        FieldShader::Puff { motion: 1., density: 1. },
        FieldShader::Beacon { motion: 1., density: 1. },
        FieldShader::Glow { motion: 1., density: 1. },
        FieldShader::Spark { motion: 1., density: 1. },
        FieldShader::Wave { motion: 1., density: 1. },
        FieldShader::Combustion { motion: 1., density: 1. },
        FieldShader::Signal { motion: 1., density: 1. },
        FieldShader::Spray { motion: 1., density: 1. },
        FieldShader::Frost { motion: 1., density: 1. },
        FieldShader::Oil { motion: 1., density: 1. },
        FieldShader::Fragment { motion: 1., density: 1. },
        FieldShader::Foam { motion: 1., density: 1. },
    ] {
        let first = render(80, style);
        assert_eq!(first, render(80, style), "{style:?}");
        assert_ne!(first, render(15, style), "{style:?}");
        assert!(first.chunks_exact(4).any(|rgba| rgba[2] > 30));
    }
    for pixels in [start, end, glow] {
        let blue = |x: usize, y: usize| pixels[y * 1024 + 4 * x + 2];
        assert!(blue(128, 128) > 30);
        for i in 0..256 {
            assert_eq!([blue(i, 0), blue(i, 255), blue(0, i), blue(255, i)], [0; 4]);
        }
    }
}


#[cfg(all(test, not(target_arch = "wasm32")))]
#[test]
#[ignore = "requires a native GPU adapter"]
fn collapse_dust_vents_above_the_settling_skirt_on_native_gpu() {
    use wgpu::*;
    crate::test_support::ensure_ambient_host();
    if let Some(base) = std::env::var_os("GENERALS_BASE_DIR") {
        use game_engine::common::system::big_file_system::BigArchiveBackend;
        use game_engine::common::system::file_system::{FileSystemBackend, get_file_system};
        let fs = get_file_system();
        let mut files = fs.lock().unwrap();
        let big = files.ensure_backend(BigArchiveBackend::new);
        if let Some(zh) = std::env::var_os("GENERALS_RETAIL_CONTENT_ROOT") {
            big.add_search_path(zh);
        }
        big.add_search_path(base);
        big.init();
    }
    let instance = Instance::default();
    let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
    let (device, queue) = pollster::block_on(adapter.request_device(&Default::default())).unwrap();
    let (device, queue) = (Arc::new(device), Arc::new(queue));
    let format = TextureFormat::Rgba8Unorm;
    let mut renderer = ParticleRenderer::new(device.clone(), queue.clone(), format).unwrap();
    renderer.ensure_authored_texture_loaded("EXSmokePuff.tga");
    assert!(renderer.retail_field_textures.contains("EXSmokePuff.tga"));
    let size = Extent3d { width: 256, height: 256, depth_or_array_layers: 1 };
    let color = device.create_texture(&TextureDescriptor {
        label: None,
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format,
        usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let depth = device.create_texture(&TextureDescriptor {
        label: None,
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format: ww3d_gpu::SCENE_DEPTH_FORMAT,
        usage: TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    // Side elevation: a horizontal camera looking along the world Y axis with
    // world Z as screen-up, so storey height reads as vertical image position.
    let view = Mat4::look_at_rh(
        Vec3::new(0., -90., 12.),
        Vec3::new(0., 0., 10.),
        Vec3::new(0., 0., 1.),
    )
    .to_cols_array_2d();
    let projection = Mat4::orthographic_rh(-60., 60., -60., 60., -200., 200.).to_cols_array_2d();
    let source = |height: f32, depth_sink: f32| CollapseDust {
        center: glam::Vec2::ZERO,
        ground: 0.,
        radius: 20.,
        age: 1.0,
        seed: 7,
        height,
        depth: depth_sink,
        opening: glam::Vec2::ZERO,
    };
    let mut render_in_view = |height: f32, depth_sink: f32, clear: Color, view: [[f32; 4]; 4]| {
        let uniforms = ParticleUniforms {
            source_z_up: 1,
            view_matrix: view,
            projection_matrix: projection,
            ..Default::default()
        };
        let mut frame =
            ParticleRenderFrame::prepare_owned(&[], &uniforms, false, &mut |lo, _| lo);
        frame.add_collapse_dust(
            None,
            &[source(height, depth_sink)],
            |_| generals_sim::environment::EnvSample::default(),
            0.,
        );
        assert!(!frame.batches.is_empty(), "the cloud batch is prepared");
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: &color.create_view(&Default::default()),
                    depth_slice: None,
                    resolve_target: None,
                    ops: Operations { load: LoadOp::Clear(clear), store: StoreOp::Store },
                })],
                depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
                    view: &depth.create_view(&Default::default()),
                    depth_ops: Some(Operations {
                        load: LoadOp::Clear(1.),
                        store: StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            renderer.render_prepared_particles(&mut pass, &frame);
        }
        let buffer = device.create_buffer(&BufferDescriptor {
            label: None,
            size: 256 * 1024,
            usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            color.as_image_copy(),
            TexelCopyBufferInfo {
                buffer: &buffer,
                layout: TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(1024), rows_per_image: None },
            },
            size,
        );
        queue.submit([encoder.finish()]);
        let (tx, rx) = std::sync::mpsc::channel();
        buffer
            .slice(..)
            .map_async(MapMode::Read, move |result| tx.send(result).unwrap());
        device.poll(PollType::wait_indefinitely()).unwrap();
        rx.recv().unwrap().unwrap();
        buffer.slice(..).get_mapped_range().unwrap().to_vec()
    };
    // Same cloud, same age: one mid-sink with surviving storeys, one settled.
    let black = Color::BLACK;
    let venting = render_in_view(40., 8., black, view);
    let settled = render_in_view(0., 0., black, view);
    assert_eq!(venting, render_in_view(40., 8., black, view), "the evaluation is deterministic");
    if let Some(dir) = std::env::var_os("COLLAPSE_DUST_REVIEW_DIR") {
        std::fs::create_dir_all(&dir).unwrap();
        let dir = std::path::Path::new(&dir);
        let backdrop = Color { r: 0.42, g: 0.36, b: 0.28, a: 1.0 };
        image::save_buffer(dir.join("collapse-venting.png"), &render_in_view(40., 8., backdrop, view), 256, 256, image::ColorType::Rgba8).unwrap();
        image::save_buffer(dir.join("collapse-settled.png"), &render_in_view(0., 0., backdrop, view), 256, 256, image::ColorType::Rgba8).unwrap();
        image::save_buffer(dir.join("collapse-crushed.png"), &render_in_view(40., 40., backdrop, view), 256, 256, image::ColorType::Rgba8).unwrap();
        // The view the player actually gets: the oblique RTS pitch.
        let rts = Mat4::look_at_rh(
            Vec3::new(0., -70., 55.),
            Vec3::new(0., 0., 5.),
            Vec3::new(0., 0., 1.),
        )
        .to_cols_array_2d();
        for (name, h, d) in [("rts-venting", 40., 8.), ("rts-crushed", 40., 40.)] {
            image::save_buffer(
                dir.join(format!("collapse-{name}.png")),
                &render_in_view(h, d, backdrop, rts),
                256,
                256,
                image::ColorType::Rgba8,
            )
            .unwrap();
        }
    }
    // Screen rows map to world height through the elevation camera: row 0 is
    // the top of the image, so a smaller minimum row means dust higher up.
    let footprint = |pixels: &[u8]| {
        let lit: Vec<usize> = pixels
            .chunks_exact(4)
            .enumerate()
            .filter_map(|(i, px)| {
                (u16::from(px[0]) + u16::from(px[1]) + u16::from(px[2]) > 8).then_some(i)
            })
            .collect();
        let rows = lit.iter().map(|i| i / 256);
        (lit.len(), rows.clone().min().unwrap_or(256))
    };
    let (venting_count, venting_top) = footprint(&venting);
    let (settled_count, settled_top) = footprint(&settled);
    assert!(settled_count > 50, "the settling skirt renders at all: {settled_count}");
    assert!(
        venting_count > settled_count + 200,
        "venting storeys add their own dust: {settled_count} -> {venting_count}"
    );
    assert!(
        venting_top + 12 < settled_top,
        "the jets vent above the skirt in the elevation view: top rows {venting_top} vs {settled_top}"
    );
    let crushed = render_in_view(40., 40., black, view);
    let (crushed_count, _) = footprint(&crushed);
    assert!(
        crushed_count < venting_count - 200,
        "a fully crushed structure keeps only the skirt: {venting_count} -> {crushed_count}"
    );
}

/// Renders the canonical retail explosion fireball at six points along its
/// authored hundred-frame life, so the cooling and dissipation curve can be
/// inspected as frames rather than inferred from shader constants. PNGs land
/// in GENERALS_EXPLOSION_REVIEW_DIR or /tmp/explosion-review.
#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "requires a native GPU adapter"]
fn explosion_fireball_cools_gradually_and_dissipates_before_dying() {
    use crate::system::particle_sys::ParticleInfo;
    use wgpu::*;
    crate::test_support::ensure_ambient_host();
    let Some(base) = std::env::var_os("GENERALS_BASE_DIR") else {
        eprintln!("explosion review skips without GENERALS_BASE_DIR");
        return;
    };
    {
        use game_engine::common::system::big_file_system::BigArchiveBackend;
        use game_engine::common::system::file_system::{FileSystemBackend, get_file_system};
        let fs = get_file_system();
        let mut files = fs.lock().unwrap();
        let big = files.ensure_backend(BigArchiveBackend::new);
        if let Some(zh) = std::env::var_os("GENERALS_RETAIL_CONTENT_ROOT") {
            big.add_search_path(zh);
        }
        big.add_search_path(base);
        big.init();
    }
    let instance = Instance::default();
    let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
    let (device, queue) = pollster::block_on(adapter.request_device(&Default::default())).unwrap();
    let (device, queue) = (Arc::new(device), Arc::new(queue));
    let format = TextureFormat::Rgba8Unorm;
    let mut renderer = ParticleRenderer::new(device.clone(), queue.clone(), format).unwrap();
    renderer.ensure_authored_texture_loaded("EXexplo03.tga");
    assert!(
        renderer.retail_field_textures.contains("EXexplo03.tga"),
        "retail EXexplo03 missing"
    );
    let size = Extent3d { width: 256, height: 256, depth_or_array_layers: 1 };
    let color = device.create_texture(&TextureDescriptor {
        label: None, size, mip_level_count: 1, sample_count: 1, dimension: TextureDimension::D2,
        format, usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC, view_formats: &[],
    });
    let depth = device.create_texture(&TextureDescriptor {
        label: None, size, mip_level_count: 1, sample_count: 1, dimension: TextureDimension::D2,
        format: ww3d_gpu::SCENE_DEPTH_FORMAT, usage: TextureUsages::RENDER_ATTACHMENT, view_formats: &[],
    });
    let projection = Mat4::orthographic_rh(-30., 30., -30., 30., -30., 30.).to_cols_array_2d();
    let mut render = |lifetime_left: u32, style| {
        let mut template = ParticleSystemTemplate::new("Explosion".into());
        template.field_shader = style;
        let info = template.info_mut();
        info.particle_type = ParticleType::Particle;
        info.shader_type = ParticleShaderType::Additive;
        info.particle_type_name = "EXexplo03.tga".into();
        info.is_ground_aligned = false;
        let mut system = ParticleSystem::new_with_random(Arc::new(template), 1, false, &mut |lo, _| lo);
        let mut particle = Particle::new(&ParticleInfo::default(), 3, 60);
        particle.lifetime = 100;
        particle.lifetime_left = lifetime_left;
        particle.position = Vec3::new(0., 0., 0.);
        particle.size = 22.;
        particle.color = [1., 0.68, 0.36];
        particle.alpha = 1.;
        system.push_particle(particle);
        let uniforms = ParticleUniforms { source_z_up: 1, projection_matrix: projection, ..Default::default() };
        let mut frame = ParticleRenderFrame::prepare_owned(&[&system], &uniforms, false, &mut |lo, _| lo);
        frame.scatter.index();
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: &color.create_view(&Default::default()), depth_slice: None, resolve_target: None,
                    ops: Operations { load: LoadOp::Clear(Color::BLACK), store: StoreOp::Store },
                })],
                depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
                    view: &depth.create_view(&Default::default()),
                    depth_ops: Some(Operations { load: LoadOp::Clear(1.), store: StoreOp::Store }),
                    stencil_ops: None,
                }), ..Default::default()
            });
            renderer.render_prepared_particles(&mut pass, &frame);
        }
        let buffer = device.create_buffer(&BufferDescriptor {
            label: None, size: 256 * 1024, usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ, mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(color.as_image_copy(), TexelCopyBufferInfo {
            buffer: &buffer, layout: TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(1024), rows_per_image: None },
        }, size);
        queue.submit([encoder.finish()]);
        let (tx, rx) = std::sync::mpsc::channel();
        buffer.slice(..).map_async(MapMode::Read, move |result| tx.send(result).unwrap());
        device.poll(PollType::wait_indefinitely()).unwrap();
        rx.recv().unwrap().unwrap();
        buffer.slice(..).get_mapped_range().unwrap().to_vec()
    };
    let directory = std::env::var_os("GENERALS_EXPLOSION_REVIEW_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("/tmp/explosion-review"));
    std::fs::create_dir_all(&directory).unwrap();
    for remaining in [100u32, 98, 96] {
        let pixels = render(remaining, FieldShader::Auto);
        image::save_buffer(
            directory.join(format!("explosion-flash-{remaining}.png")),
            &pixels, 256, 256, image::ColorType::Rgba8,
        ).unwrap();
    }
    let mut frames = Vec::new();
    for remaining in [95u32, 75, 55, 35, 15, 3] {
        let pixels = render(remaining, FieldShader::Auto);
        image::save_buffer(
            directory.join(format!("explosion-life-{remaining}.png")),
            &pixels, 256, 256, image::ColorType::Rgba8,
        ).unwrap();
        frames.push((remaining, pixels));
    }
    let classic = render(75, FieldShader::Classic);
    image::save_buffer(directory.join("explosion-life-75-classic.png"), &classic, 256, 256, image::ColorType::Rgba8).unwrap();

    // Cooling is gradual and monotonic: once the flash settles, the fireball
    // never rebrightens and never pops. Mid-life keeps a sustained rolling
    // flame instead of crashing to black, and the tail dissipates fully
    // before the particle dies so nothing vanishes at the lifetime edge.
    let luminosity = |pixels: &[u8]| {
        let mut total = 0u64;
        let mut lit = 0u32;
        let mut peak = 0u32;
        for px in pixels.chunks_exact(4) {
            let l = u32::from(px[0]) + u32::from(px[1]) + u32::from(px[2]);
            total += u64::from(l);
            lit += u32::from(l > 24);
            peak = peak.max(l);
        }
        (total, lit, peak)
    };
    let curve: Vec<(u32, u64, u32, u32)> = frames.iter()
        .map(|(remaining, pixels)| {
            let (total, lit, peak) = luminosity(pixels);
            (*remaining, total, lit, peak)
        })
        .collect();
    // The flash is bright but tiny, so total light physically grows a little
    // as the fireball expands past it; decay is monotonic once the rolling
    // fireball phase begins.
    for (young, old) in curve[1..].iter().zip(&curve[2..]) {
        assert!(
            young.1 >= old.1,
            "cooling never rebrightens: life {} total {} -> life {} total {}",
            young.0, young.1, old.0, old.1,
        );
    }
    let sustained = curve[2].1;
    let rolling = curve[1].1;
    assert!(
        sustained * 2 > rolling,
        "the fireball sustains its rolling flame through mid-life: {sustained} vs {rolling}"
    );
    assert!(
        curve[4].1 < sustained / 4,
        "the tail cools toward embers: life {} total {} vs mid-life {sustained}",
        curve[4].0, curve[4].1,
    );
    assert_eq!(curve[5].1, 0, "dissipation completes before the particle dies");
    // The flame color cools red-ward: the young core is yellow-white while
    // mid-life embers are dominated by red.
    let hue = |pixels: &[u8]| {
        let mut red = 0u64;
        let mut green = 0u64;
        for px in pixels.chunks_exact(4) {
            red += u64::from(px[0]);
            green += u64::from(px[1]);
        }
        red as f64 / green.max(1) as f64
    };
    let young_hue = hue(&frames[0].1);
    let mid_hue = hue(&frames[2].1);
    assert!(
        mid_hue > young_hue + 0.15,
        "cooling shifts the flame red-ward: young {young_hue:.2} -> mid {mid_hue:.2}"
    );
    // Classic keeps the stock flat sprite: it neither cools nor dissipates
    // through the field shader, so its mid-life frame stays byte-stable.
    assert_eq!(classic, render(75, FieldShader::Classic));
    assert_ne!(classic, frames[1].1);
}

/// Renders four personalities of the same authored smoke system at matched
/// age side by side, so repetition can be judged rather than inferred. PNGs
/// land in GENERALS_SMOKE_REVIEW_DIR or /tmp/smoke-review.
#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "requires a native GPU adapter"]
fn smoke_personalities_differ_across_most_of_their_visible_content() {
    use crate::system::particle_sys::ParticleInfo;
    use wgpu::*;
    crate::test_support::ensure_ambient_host();
    let Some(base) = std::env::var_os("GENERALS_BASE_DIR") else {
        eprintln!("smoke review skips without GENERALS_BASE_DIR");
        return;
    };
    {
        use game_engine::common::system::big_file_system::BigArchiveBackend;
        use game_engine::common::system::file_system::{FileSystemBackend, get_file_system};
        let fs = get_file_system();
        let mut files = fs.lock().unwrap();
        let big = files.ensure_backend(BigArchiveBackend::new);
        if let Some(zh) = std::env::var_os("GENERALS_RETAIL_CONTENT_ROOT") {
            big.add_search_path(zh);
        }
        big.add_search_path(base);
        big.init();
    }
    let instance = Instance::default();
    let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
    let (device, queue) = pollster::block_on(adapter.request_device(&Default::default())).unwrap();
    let (device, queue) = (Arc::new(device), Arc::new(queue));
    let format = TextureFormat::Rgba8Unorm;
    let mut renderer = ParticleRenderer::new(device.clone(), queue.clone(), format).unwrap();
    renderer.ensure_authored_texture_loaded("EXCloud01.tga");
    assert!(renderer.retail_field_textures.contains("EXCloud01.tga"), "retail EXCloud01 missing");
    let size = Extent3d { width: 512, height: 256, depth_or_array_layers: 1 };
    let color = device.create_texture(&TextureDescriptor {
        label: None, size, mip_level_count: 1, sample_count: 1, dimension: TextureDimension::D2,
        format, usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC, view_formats: &[],
    });
    let depth = device.create_texture(&TextureDescriptor {
        label: None, size, mip_level_count: 1, sample_count: 1, dimension: TextureDimension::D2,
        format: ww3d_gpu::SCENE_DEPTH_FORMAT, usage: TextureUsages::RENDER_ATTACHMENT, view_formats: &[],
    });
    let projection = Mat4::orthographic_rh(-60., 60., -30., 30., -30., 30.).to_cols_array_2d();
    let mut render = |lifetime_left: u32, classic| {
        let mut template = ParticleSystemTemplate::new("StructureTransitionLargeSmoke".into());
        if classic { template.field_shader = FieldShader::Classic; }
        let info = template.info_mut();
        info.particle_type = ParticleType::Particle;
        info.shader_type = ParticleShaderType::Alpha;
        info.particle_type_name = "EXCloud01.tga".into();
        info.is_ground_aligned = false;
        let mut system = ParticleSystem::new_with_random(Arc::new(template), 1, false, &mut |lo, _| lo);
        for (i, personality) in [3u32, 11, 47, 102].into_iter().enumerate() {
            let mut particle = Particle::new(&ParticleInfo::default(), personality, 60);
            particle.lifetime = 200;
            particle.lifetime_left = lifetime_left;
            particle.position = Vec3::new(-45. + 30. * i as f32, 0., 0.);
            particle.size = 24.;
            particle.color = [0.62, 0.58, 0.55];
            particle.alpha = 0.85;
            system.push_particle(particle);
        }
        let uniforms = ParticleUniforms { source_z_up: 1, projection_matrix: projection, ..Default::default() };
        let mut frame = ParticleRenderFrame::prepare_owned(&[&system], &uniforms, false, &mut |lo, _| lo);
        frame.scatter.index();
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: &color.create_view(&Default::default()), depth_slice: None, resolve_target: None,
                    ops: Operations { load: LoadOp::Clear(Color { r: 0.35, g: 0.42, b: 0.5, a: 1. }), store: StoreOp::Store },
                })],
                depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
                    view: &depth.create_view(&Default::default()),
                    depth_ops: Some(Operations { load: LoadOp::Clear(1.), store: StoreOp::Store }),
                    stencil_ops: None,
                }), ..Default::default()
            });
            renderer.render_prepared_particles(&mut pass, &frame);
        }
        let buffer = device.create_buffer(&BufferDescriptor {
            label: None, size: 512 * 1024, usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ, mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(color.as_image_copy(), TexelCopyBufferInfo {
            buffer: &buffer, layout: TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(2048), rows_per_image: None },
        }, size);
        queue.submit([encoder.finish()]);
        let (tx, rx) = std::sync::mpsc::channel();
        buffer.slice(..).map_async(MapMode::Read, move |result| tx.send(result).unwrap());
        device.poll(PollType::wait_indefinitely()).unwrap();
        rx.recv().unwrap().unwrap();
        buffer.slice(..).get_mapped_range().unwrap().to_vec()
    };
    let directory = std::env::var_os("GENERALS_SMOKE_REVIEW_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("/tmp/smoke-review"));
    std::fs::create_dir_all(&directory).unwrap();
    for remaining in [170u32, 100, 40] {
        let pixels = render(remaining, false);
        image::save_buffer(directory.join(format!("smoke-personalities-{remaining}.png")), &pixels, 512, 256, image::ColorType::Rgba8).unwrap();
    }
    let classic = render(100, true);
    image::save_buffer(directory.join("smoke-personalities-100-classic.png"), &classic, 512, 256, image::ColorType::Rgba8).unwrap();

    // Repetition is measurable: compare the four strips pairwise. Classic
    // renders the authored sprite four times literally unchanged — zero
    // diversity is the retail baseline the row complains about. Enhanced
    // smoke draws its silhouette and shading from per-personality noise, so
    // most of the visible content differs between any two puffs.
    let strips = |pixels: &[u8]| {
        let mut out = Vec::new();
        for k in 0..4usize {
            let x0 = k * 128;
            let mut strip = Vec::new();
            for y in 40..216usize {
                for x in x0 + 20..x0 + 108 {
                    let i = (y * 512 + x) * 4;
                    strip.push((pixels[i], pixels[i + 1], pixels[i + 2]));
                }
            }
            out.push(strip);
        }
        out
    };
    let diversity = |pixels: &[u8]| {
        let strips = strips(pixels);
        let mut total = 0u64;
        let mut pairs = 0u32;
        for a in 0..4 {
            for b in a + 1..4 {
                pairs += 1;
                for i in 0..strips[0].len() {
                    let (x, y) = (strips[a][i], strips[b][i]);
                    total += u64::from(x.0.abs_diff(y.0))
                        + u64::from(x.1.abs_diff(y.1))
                        + u64::from(x.2.abs_diff(y.2));
                }
            }
        }
        total / pairs.max(1) as u64
    };
    let backdrop = [89u8, 107, 128];
    let signal = |pixels: &[u8]| {
        let mut total = 0u64;
        let mut count = 0u64;
        for y in 40..216usize {
            for x in 20..108usize {
                let i = (y * 512 + x) * 4;
                total += (0..3).map(|c| pixels[i + c].abs_diff(backdrop[c]) as u64).sum::<u64>();
                count += 1;
            }
        }
        total / count.max(1)
    };
    let young = render(170, false);
    let mid = render(100, false);
    assert_eq!(mid, render(100, false), "enhanced smoke is deterministic");
    let mid_diversity = diversity(&mid) as f64 / signal(&mid).max(1) as f64;
    let young_diversity = diversity(&young) as f64 / signal(&young).max(1) as f64;
    assert_eq!(diversity(&classic), 0, "classic repetition is the invariant retail baseline");
    assert!(
        mid_diversity > 0.35,
        "any two enhanced puffs differ across most of their visible content: {mid_diversity:.2}"
    );
    assert!(
        young_diversity > 0.35,
        "young puffs are just as diverse as mid-life ones: {young_diversity:.2}"
    );
}

#[cfg(test)]
mod volumetric_coalesce_tests {
    use super::*;

    fn lobe(x: f32, y: f32, z: f32, size: f32, alpha: f32, age: f32) -> super::super::ParticleVertex {
        super::super::ParticleVertex {
            position: [x, y, z],
            size: [size, size],
            color: [0.4, 0.38, 0.36, 1.0],
            uv_rect: [0.0, 0.0, age, 1.0],
            rotation: 0.0,
            alpha,
            billboard: 1.0,
            contact_plane: [0.0, 0.0, 0.0, 1.0],
            ceiling_plane: [0.0, 0.0, 0.0, 1.0],
        }
    }

    fn batch(field: FieldShader, vertices: Vec<super::super::ParticleVertex>) -> PreparedParticleBatch {
        PreparedParticleBatch {
            heat: None,
            plume_base: None,
            emits_heat: false,
            impact: None,
            shader_type: ParticleShaderType::Alpha,
            field,
            verify_artwork: false,
            texture_name: "EXSmoke.tga".into(),
            vertices,
        }
    }

    #[test]
    fn overlapping_volumetric_lobes_coalesce_density_and_cut_instances() {
        // Three simultaneous nuclear blasts: dozens of giant interior lobes
        // stacked into the same world voxel at the same age.
        let mut vertices: Vec<_> = (0..30)
            .map(|i| {
                let wobble = (i % 3) as f32 * 0.5;
                lobe(100.0 + wobble, 200.0 + wobble, 10.0 + wobble, 40.0, 0.5, 0.5)
            })
            .collect();
        // Small sparse puffs interleaved in the same batch must survive
        // untouched even though the batch is large.
        vertices.push(lobe(100.0, 200.0, 10.0, 4.0, 0.3, 0.5));
        vertices.push(lobe(100.0, 200.0, 10.0, 4.0, 0.3, 0.5));
        let small_before = vertices[30];
        // A giant lobe in a different voxel stays independent.
        vertices.push(lobe(500.0, 500.0, 10.0, 40.0, 0.5, 0.5));
        // A giant lobe in the same voxel but a different age bucket stays.
        vertices.push(lobe(100.0, 200.0, 10.0, 40.0, 0.5, 0.05));

        let mut batches = vec![batch(FieldShader::Plume { motion: 1.0, density: 1.0 }, vertices)];
        coalesce_overlapping_volumetric_lobes(&mut batches);
        let out = &batches[0].vertices;
        // 2 survivors in the hot voxel, plus the 2 small puffs, the distant
        // lobe, and the differently-aged lobe.
        assert_eq!(out.len(), 6, "stacked interior lobes fold away: {}", out.len());
        let hot: Vec<_> = out.iter().filter(|v| v.size[0] >= 20.0 && v.position[0] < 200.0 && v.uv_rect[2] > 0.2).collect();
        assert_eq!(hot.len(), 2, "at most MAX_PER_CELL lobes survive per voxel");
        // The second surviving lobe carries the combined optical density of
        // every folded lobe, so the merged atmosphere is denser than any
        // single original lobe.
        assert!(
            hot[1].alpha > 0.5,
            "folded lobes increase combined optical opacity: {}",
            hot[1].alpha
        );
        assert!(hot[1].alpha <= 1.0, "opacity stays saturated: {}", hot[1].alpha);
        assert!(
            hot[1].size[0] <= 40.0 * 1.15 + 1e-3,
            "merged clouds do not bloat: {}",
            hot[1].size[0]
        );
        // The small sparse puffs are bit-exact survivors.
        assert!(
            out.iter().any(|v| *v == small_before),
            "small sparse puffs pass through untouched"
        );
        // Relative order of survivors is scan order.
        assert!(out[0].size[0] >= 20.0, "the first lobe keeps the lead position");

        // Fireball batches coalesce too.
        let fire: Vec<_> = (0..30).map(|_| lobe(0.0, 0.0, 0.0, 30.0, 0.6, 0.5)).collect();
        let mut batches = vec![batch(FieldShader::Fireball, fire)];
        coalesce_overlapping_volumetric_lobes(&mut batches);
        assert_eq!(batches[0].vertices.len(), 2, "fireball interiors merge");

        // Small batches below the 24-instance floor pass through untouched.
        let sparse: Vec<_> = (0..10).map(|_| lobe(0.0, 0.0, 0.0, 40.0, 0.5, 0.5)).collect();
        let before = sparse.clone();
        let mut batches = vec![batch(FieldShader::Plume { motion: 1.0, density: 1.0 }, sparse)];
        coalesce_overlapping_volumetric_lobes(&mut batches);
        assert_eq!(batches[0].vertices, before, "small batches stay exact");

        // Non-volumetric fields never coalesce, however large the batch.
        let many: Vec<_> = (0..40).map(|_| lobe(0.0, 0.0, 0.0, 40.0, 0.5, 0.5)).collect();
        let before = many.clone();
        let mut batches = vec![batch(FieldShader::Grit { motion: 1.0, density: 1.0 }, many)];
        coalesce_overlapping_volumetric_lobes(&mut batches);
        assert_eq!(batches[0].vertices, before, "grit is not volumetric");
    }
}
