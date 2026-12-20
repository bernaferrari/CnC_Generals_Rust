//! Wave 97 residual peels: Radar residual deepen / Spotter residual peels /
//! Stealth residual deepen / Detector residual deepen / Vision residual peels.
//!
//! Orthogonal to Waves 63 (radar provider/van), 72 (radar scan), 79 (StealthLook
//! ordinals), 93 (drawable opacity/shroud), and unit-level stealth packs.
//! Host-testable packs for radar/spotter/stealth/detector/vision residual honesty.
//!
//! Sources (retail ZH C++ / INI):
//! - Common/Radar.h RadarEventType / RadarPriorityType / RADAR_CELL_* / MAX_RADAR_EVENTS
//! - Common/System/Radar.cpp color table / createEvent / tryEvent residual
//! - RadarUpdate / RadarUpgrade (RadarExtendTime **4000**ms CC residual)
//! - StealthUpdate.h StealthLevel bits + ctor defaults + INVALID_OPACITY
//! - StealthDetectorUpdate.h ctor defaults + DetectionRate/Range residual
//! - StealthDetectorUpdate.cpp markAsDetected(updateRate+1/+2) + radar spot feedback
//! - Drawable.h StealthLookType ordinals; GlobalData StealthFriendlyOpacity **50%**
//! - ThingTemplate VisionRange / ShroudClearingRange / ShroudRevealToAll defaults
//! - AI.h AI_VISIONFACTOR_* + AIData.ini Guard/Alert/Aggressive vision modifiers
//! - DynamicShroudClearingRangeUpdate defaults + GRID_FX_DECAL_COUNT **30**
//!
//! Fail-closed:
//! - Not full W3DRadar GPU atlas / event marker draw residual
//! - Not full StealthUpdate exclusive allowedToStealth matrix / disguise path
//! - Not full StealthDetectorUpdate partition iterate / IR particle GPU residual
//! - Not full PartitionManager looker refresh / FOW multi-layer streaming
//! - Shell `playable_claim` stays false; network deferred

// ---------------------------------------------------------------------------
// Shared residual helpers
// ---------------------------------------------------------------------------

/// Logic frames per second residual (host fixed step).
/// C++ MiscAudio m_radarInfiltrationSound residual honesty.
pub const RADAR_INFILTRATION_AUDIO: &str = "RadarInfiltration";

/// C++ RADAR:UnitUnderAttack residual.
pub const RADAR_MSG_UNIT_UNDER_ATTACK: &str = "RADAR:UnitUnderAttack";
/// C++ RADAR:HarvesterUnderAttack residual.
pub const RADAR_MSG_HARVESTER_UNDER_ATTACK: &str = "RADAR:HarvesterUnderAttack";
/// C++ RADAR:StructureUnderAttack residual.
pub const RADAR_MSG_STRUCTURE_UNDER_ATTACK: &str = "RADAR:StructureUnderAttack";
/// C++ RADAR:UnderAttack residual (generic).
pub const RADAR_MSG_UNDER_ATTACK: &str = "RADAR:UnderAttack";
/// C++ MiscAudio m_radarStructureUnderAttackSound (MiscAudio.ini:5
/// RadarNotifyStructureUnderAttackSound = RadarNotifyStructureUnderAttack).
pub const RADAR_AUDIO_STRUCTURE_UNDER_ATTACK: &str = "RadarNotifyStructureUnderAttack";
/// C++ MiscAudio m_radarHarvesterUnderAttackSound (MiscAudio.ini:4).
pub const RADAR_AUDIO_HARVESTER_UNDER_ATTACK: &str = "RadarNotifyHarvesterUnderAttack";

pub const RADAR_STEALTH_VISION_LOGIC_FPS: f32 = 30.0;

/// Convert msec residual → logic frames @ 30 FPS (exact for multiples of 100/1000).
#[inline]
pub fn residual_ms_to_frames(ms: u32) -> u32 {
    crate::game_logic::host_types::host_ms_to_frames_round_mul(ms)
}

/// Lookup residual name index (exact match).
pub fn residual_name_index(table: &[&str], name: &str) -> Option<usize> {
    table.iter().position(|&n| n == name)
}

// ---------------------------------------------------------------------------
// 1. Radar residual deepen (beyond Wave 63 provider / Wave 72 scan)
// ---------------------------------------------------------------------------

/// C++ `createEvent` default `secondsToLive` residual.
pub const RADAR_EVENT_DEFAULT_SECONDS_TO_LIVE_RESIDUAL: f32 = 4.0;

/// Wave 97 radar residual deepen honesty pack.

// ---------------------------------------------------------------------------
// 2. Spotter residual peels (stealth discovery feedback path)
// ---------------------------------------------------------------------------

/// UI message residual when detector spots enemy stealth (local detector player).
pub const SPOTTER_MESSAGE_STEALTH_DISCOVERED: &str = "MESSAGE:StealthDiscovered";
/// UI message residual when own stealth is neutralized (local owner player).
pub const SPOTTER_MESSAGE_STEALTH_NEUTRALIZED: &str = "MESSAGE:StealthNeutralized";
/// MiscAudio residual key for discover feedback.
pub const SPOTTER_AUDIO_STEALTH_DISCOVERED: &str = "StealthDiscoveredSound";
/// MiscAudio residual key for neutralize feedback.
pub const SPOTTER_AUDIO_STEALTH_NEUTRALIZED: &str = "StealthNeutralizedSound";

/// C++ `tryEvent` framesBetweenEvents residual (10 seconds @ 30 FPS).
pub const SPOTTER_TRY_EVENT_FRAMES_BETWEEN_EVENTS_RESIDUAL: u32 = 300;

/// Detector primary markAsDetected frames residual: `updateRate + 1`.
#[cfg(test)]
#[inline]
pub fn spotter_mark_detected_primary_frames_residual(update_rate_frames: u32) -> u32 {
    update_rate_frames.saturating_add(1)
}

/// Garrisoned rider markAsDetected frames residual: `updateRate + 2`.
#[inline]
pub fn spotter_mark_detected_garrison_rider_frames_residual(update_rate_frames: u32) -> u32 {
    update_rate_frames.saturating_add(2)
}

/// Wave 97 spotter residual honesty pack.

/// C++ mine / demo-trap StealthDelay residual (immediate cloak).
#[cfg(test)]
pub const MINE_STEALTH_DELAY_FRAMES_RESIDUAL: u32 = 0;
/// C++ StealthUpdate::update mine special-case `setEffectiveOpacity(0, 0)`.
pub const MINE_STEALTH_OPACITY_RESIDUAL: f32 = 0.0;

/// Whether a mine-kind object should use the 0-opacity stealth residual.
#[inline]
pub fn is_mine_stealth_kind_residual(
    is_mine: bool,
    is_demo_trap: bool,
    has_mine_data: bool,
) -> bool {
    is_mine || is_demo_trap || has_mine_data
}

// ---------------------------------------------------------------------------
// 3. Stealth residual deepen (StealthUpdate ctor + level bits + samples)
// ---------------------------------------------------------------------------

/// Wave 97 stealth residual deepen honesty pack.

// ---------------------------------------------------------------------------
// 4. Detector residual deepen (StealthDetectorUpdate defaults + samples)
// ---------------------------------------------------------------------------

/// C++ StealthDetectorUpdateModuleData ctor residual defaults.
#[cfg(test)]
pub const DETECTOR_UPDATE_RATE_CTOR_DEFAULT_RESIDUAL: u32 = 1;
#[cfg(test)]
pub const DETECTOR_RANGE_CTOR_DEFAULT_RESIDUAL: f32 = 0.0;
#[cfg(test)]
pub const DETECTOR_INITIALLY_DISABLED_CTOR_DEFAULT_RESIDUAL: bool = false;

/// Common DetectionRate residual (msec) — most infantry/vehicle detectors.
#[cfg(test)]
pub const DETECTOR_RATE_COMMON_MS_RESIDUAL: u32 = 500;
/// Common DetectionRate frames residual (500 ms → 15).
#[cfg(test)]
pub const DETECTOR_RATE_COMMON_FRAMES_RESIDUAL: u32 = 15;
/// Listening Outpost / mine DetectionRate residual (msec).
#[cfg(test)]
pub const DETECTOR_RATE_SLOW_MS_RESIDUAL: u32 = 900;
/// Slow DetectionRate frames residual (900 ms → 27).
#[cfg(test)]
pub const DETECTOR_RATE_SLOW_FRAMES_RESIDUAL: u32 = 27;

/// Sample detector residual rows.
#[derive(Debug, Clone, Copy)]
pub struct DetectorUnitSampleResidual {
    pub template: &'static str,
    pub rate_ms: u32,
    pub rate_frames: u32,
    /// 0.0 means fallback to VisionRange residual.
    pub detection_range: f32,
    pub vision_range_fallback: f32,
    pub can_garrisoned: bool,
    pub can_transported: bool,
}

/// Representative retail StealthDetectorUpdate residual samples.
#[cfg(test)]
pub const DETECTOR_UNIT_SAMPLE_TABLE_RESIDUAL: &[DetectorUnitSampleResidual] = &[
    // AmericaInfantry Pathfinder — DetectionRange unset → Vision 200
    DetectorUnitSampleResidual {
        template: "AmericaInfantryPathfinder",
        rate_ms: 500,
        rate_frames: 15,
        detection_range: 0.0,
        vision_range_fallback: 200.0,
        can_garrisoned: false,
        can_transported: false,
    },
    // GLAInfantry Hijacker — DetectionRange 200
    DetectorUnitSampleResidual {
        template: "GLAInfantryHijacker",
        rate_ms: 500,
        rate_frames: 15,
        detection_range: 200.0,
        vision_range_fallback: 150.0,
        can_garrisoned: false,
        can_transported: false,
    },
    // ChinaVehicleListeningOutpost — DetectionRate 900, range unset → Vision
    DetectorUnitSampleResidual {
        template: "ChinaVehicleListeningOutpost",
        rate_ms: 900,
        rate_frames: 27,
        detection_range: 0.0,
        vision_range_fallback: 175.0,
        can_garrisoned: false,
        can_transported: false,
    },
    // AmericaVehicleSentryDrone — DetectionRate 900 / range 225 residual
    DetectorUnitSampleResidual {
        template: "AmericaVehicleSentryDrone",
        rate_ms: 900,
        rate_frames: 27,
        detection_range: 225.0,
        vision_range_fallback: 150.0,
        can_garrisoned: false,
        can_transported: false,
    },
    // ChinaStrategyCenter ModuleTag_16 — DetectionRate 500 / range 150
    DetectorUnitSampleResidual {
        template: "ChinaStrategyCenter",
        rate_ms: 500,
        rate_frames: 15,
        detection_range: 150.0,
        vision_range_fallback: 300.0,
        can_garrisoned: false,
        can_transported: false,
    },
    // RadarVanPing OCL residual — DetectionRate 500 / range = Vision 150
    DetectorUnitSampleResidual {
        template: "RadarVanPing",
        rate_ms: 500,
        rate_frames: 15,
        detection_range: 0.0,
        vision_range_fallback: 150.0,
        can_garrisoned: false,
        can_transported: false,
    },
];

/// C++ `KindOf.h` bit for one live host KindOf token.
#[inline]
pub const fn live_kind_of_cpp_mask(kind: crate::game_logic::KindOf) -> u128 {
    use crate::game_logic::KindOf;
    use game_engine::common::system::kind_of::KindOfMask as M;
    match kind {
        KindOf::Structure => M::STRUCTURE.bits(),
        KindOf::Infantry => M::INFANTRY.bits(),
        KindOf::Vehicle => M::VEHICLE.bits(),
        KindOf::Aircraft => M::AIRCRAFT.bits(),
        KindOf::Projectile => M::PROJECTILE.bits(),
        KindOf::Selectable => M::SELECTABLE.bits(),
        KindOf::Attackable => M::CAN_ATTACK.bits(),
        KindOf::CommandCenter => M::COMMANDCENTER.bits(),
        KindOf::Hero => M::HERO.bits(),
        KindOf::SupplyCenter => M::FS_SUPPLY_CENTER.bits(),
        KindOf::PowerPlant => M::FS_POWER.bits(),
        KindOf::FSBarracks => M::FS_BARRACKS.bits(),
        KindOf::FSWarFactory => M::FS_WARFACTORY.bits(),
        KindOf::FSAirfield => M::FS_AIRFIELD.bits(),
        KindOf::FSInternetCenter => M::FS_INTERNET_CENTER.bits(),
        KindOf::FSPower => M::FS_POWER.bits(),
        KindOf::FSBaseDefense => M::FS_BASE_DEFENSE.bits(),
        KindOf::FSSupplyDropzone => M::FS_SUPPLY_DROPZONE.bits(),
        KindOf::FSSupplyCenter => M::FS_SUPPLY_CENTER.bits(),
        KindOf::FSSuperweapon => M::FS_SUPERWEAPON.bits(),
        KindOf::FSStrategyCenter => M::FS_STRATEGY_CENTER.bits(),
        KindOf::FSFake => M::FS_FAKE.bits(),
        KindOf::FSTechnology => M::FS_TECHNOLOGY.bits(),
        KindOf::FSBlackMarket => M::FS_BLACK_MARKET.bits(),
        KindOf::FSAdvancedTech => M::FS_ADVANCED_TECH.bits(),
        KindOf::Powered => M::POWERED.bits(),
        KindOf::AttackNeedsLineOfSight => M::ATTACK_NEEDS_LINE_OF_SIGHT.bits(),
        KindOf::Immobile => M::IMMOBILE.bits(),
        KindOf::CanBeRepulsed => M::CAN_BE_REPULSED.bits(),
        KindOf::CannotRetaliate => M::CANNOT_RETALIATE.bits(),
        KindOf::Drone => M::DRONE.bits(),
        KindOf::IgnoredInGui => M::IGNORED_IN_GUI.bits(),
        KindOf::Salvager => M::SALVAGER.bits(),
        KindOf::WeaponSalvager => M::WEAPON_SALVAGER.bits(),
        KindOf::ArmorSalvager => M::ARMOR_SALVAGER.bits(),
        KindOf::AircraftPathAround => M::AIRCRAFT_PATH_AROUND.bits(),
        KindOf::WaveGuide => M::WAVEGUIDE.bits(),
        KindOf::Dozer => M::DOZER.bits(),
        KindOf::Harvester => M::HARVESTER.bits(),
        KindOf::Unattackable => M::UNATTACKABLE.bits(),
        KindOf::Mine => M::MINE.bits(),
        KindOf::DemoTrap => M::DEMOTRAP.bits(),
        KindOf::SmallMissile => M::SMALL_MISSILE.bits(),
        KindOf::BallisticMissile => M::BALLISTIC_MISSILE.bits(),
        KindOf::Parachute => M::PARACHUTE.bits(),
        KindOf::Disguiser => M::DISGUISER.bits(),
        KindOf::RepairPad => M::REPAIR_PAD.bits(),
        KindOf::HealPad => M::HEAL_PAD.bits(),
        KindOf::MoneyHacker => M::MONEY_HACKER.bits(),
        KindOf::SupplySource => M::SUPPLY_SOURCE.bits(),
        KindOf::CannotBuildNearSupplies => M::CANNOT_BUILD_NEAR_SUPPLIES.bits(),
        KindOf::Crate => M::CRATE.bits(),
        KindOf::IgnoresSelectAll => M::IGNORES_SELECT_ALL.bits(),
        KindOf::AlwaysSelectable => M::ALWAYS_SELECTABLE.bits(),
        KindOf::MpCountForVictory => M::MP_COUNT_FOR_VICTORY.bits(),
        KindOf::Score => M::SCORE.bits(),
        KindOf::ScoreCreate => M::SCORE_CREATE.bits(),
        KindOf::ScoreDestroy => M::SCORE_DESTROY.bits(),
        KindOf::CanSeeThrough => M::CAN_SEE_THROUGH_STRUCTURE.bits(),
        KindOf::NoGarrison => M::NO_GARRISON.bits(),
        KindOf::GarrisonableUntilDestroyed => M::GARRISONABLE_UNTIL_DESTROYED.bits(),
        KindOf::Boat => M::BOAT.bits(),
        KindOf::Transport => M::TRANSPORT.bits(),
        KindOf::ImmuneToCapture => M::IMMUNE_TO_CAPTURE.bits(),
        KindOf::DefensiveWall => M::DEFENSIVE_WALL.bits(),
        KindOf::WalkOnTopOfWall => M::WALK_ON_TOP_OF_WALL.bits(),
        KindOf::Bridge => M::BRIDGE.bits(),
        KindOf::BridgeTower => M::BRIDGE_TOWER.bits(),
        KindOf::StealthGarrison => M::STEALTH_GARRISON.bits(),
        KindOf::TechBuilding => M::TECH_BUILDING.bits(),
        KindOf::LandmarkBridge => M::LANDMARK_BRIDGE.bits(),
        KindOf::AutoRallypoint => M::AUTO_RALLYPOINT.bits(),
        KindOf::MobNexus => M::MOB_NEXUS.bits(),
        KindOf::NoCollide => M::NO_COLLIDE.bits(),
        KindOf::ForceAttackable => M::FORCEATTACKABLE.bits(),
        KindOf::Shrubbery => M::SHRUBBERY.bits(),
        KindOf::ClearedByBuild => M::CLEARED_BY_BUILD.bits(),
        KindOf::Inert => M::INERT.bits(),
        KindOf::BlastCrater => M::BLAST_CRATER.bits(),
        KindOf::HugeVehicle => M::HUGE_VEHICLE.bits(),
        KindOf::CliffJumper => M::CLIFF_JUMPER.bits(),
        KindOf::CleanupHazard => M::CLEANUP_HAZARD.bits(),
        KindOf::LineBuild => M::LINEBUILD.bits(),
        KindOf::Hulk => M::HULK.bits(),
        KindOf::RejectUnmanned => M::REJECT_UNMANNED.bits(),
        KindOf::SpawnsAreTheWeapons => M::SPAWNS_ARE_THE_WEAPONS.bits(),
        KindOf::PortableStructure => M::PORTABLE_STRUCTURE.bits(),
        KindOf::BoobyTrap => M::BOOBY_TRAP.bits(),
        KindOf::ProducedAtHelipad => M::PRODUCED_AT_HELIPAD.bits(),
        KindOf::EmpHardened => M::EMP_HARDENED.bits(),
        KindOf::RevealsEnemyPaths => M::REVEALS_ENEMY_PATHS.bits(),
        KindOf::IgnoreDockingBones => 1u128 << super::host_enum_table_residual::KINDOF_IGNORE_DOCKING_BONES,
        KindOf::TechBaseDefense => M::TECH_BASE_DEFENSE.bits(),
        KindOf::CanRappel => M::CAN_RAPPEL.bits(),

        KindOf::Resource | KindOf::Worker | KindOf::Harvestable => 0,
    }
}

/// C++ `ThingTemplate::m_kindof` mask from live host KindOf bits.
#[inline]
pub fn live_object_kind_of_cpp_mask<'a>(
    kinds: impl IntoIterator<Item = &'a crate::game_logic::KindOf>,
) -> u128 {
    kinds
        .into_iter()
        .fold(0u128, |acc, k| acc | live_kind_of_cpp_mask(*k))
}

/// C++ `KindOf.h` bit for each host `KindOf` discriminant, built at compile
/// time so a template's `m_kindof` mask is a walk over its set bits only
/// (C++ `ThingTemplate::isKindOf` is a bit test, not an enum scan).
const LIVE_KIND_OF_CPP_MASK_BY_DISCRIMINANT: [u128; 128] = {
    let mut table = [0u128; 128];
    let all = crate::game_logic::KindOf::ALL_KIND_OF;
    let mut i = 0;
    while i < all.len() {
        table[all[i] as u8 as usize] = live_kind_of_cpp_mask(all[i]);
        i += 1;
    }
    table
};

/// C++ `ThingTemplate::m_kindof` mask for a host KindOf set.
#[inline]
pub fn kind_of_set_cpp_mask(kinds: &crate::game_logic::KindOfSet) -> u128 {
    let mut bits = kinds.bits();
    let mut mask = 0u128;
    while bits != 0 {
        let index = bits.trailing_zeros() as usize;
        mask |= LIVE_KIND_OF_CPP_MASK_BY_DISCRIMINANT[index];
        bits &= bits - 1;
    }
    mask
}

// ---------------------------------------------------------------------------
// 5. Vision residual peels (VisionRange / AI vision factors / DSCRU)
// ---------------------------------------------------------------------------

/// Retail AIData.ini GuardOuterModifierAI residual.
pub const VISION_GUARD_OUTER_MODIFIER_AI_RESIDUAL: f32 = 1.333;
/// Retail AIData.ini GuardChaseUnitsDuration residual (4s × 30 fps).
pub const GUARD_CHASE_UNIT_FRAMES_RESIDUAL: u32 = 120;

/// Wave 97 vision residual honesty pack.

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kind_of_set_mask_table_matches_the_per_kind_mapping() {
        use crate::game_logic::{KindOf, KindOfSet};
        for kind in KindOf::ALL_KIND_OF {
            let set: KindOfSet = [*kind].into_iter().collect();
            assert_eq!(kind_of_set_cpp_mask(&set), live_kind_of_cpp_mask(*kind), "{kind:?}");
        }
        let all: KindOfSet = KindOf::ALL_KIND_OF.iter().copied().collect();
        assert_eq!(kind_of_set_cpp_mask(&all), live_object_kind_of_cpp_mask(all.iter()));
    }

    #[test]
    fn detectors_apply_range_and_reveal_duration() {
        assert!({
            DETECTOR_UPDATE_RATE_CTOR_DEFAULT_RESIDUAL == 1
                && (DETECTOR_RANGE_CTOR_DEFAULT_RESIDUAL - 0.0).abs() < 1e-6
                && !DETECTOR_INITIALLY_DISABLED_CTOR_DEFAULT_RESIDUAL
                && DETECTOR_RATE_COMMON_MS_RESIDUAL == 500
                && DETECTOR_RATE_COMMON_FRAMES_RESIDUAL
                    == residual_ms_to_frames(DETECTOR_RATE_COMMON_MS_RESIDUAL)
                && DETECTOR_RATE_COMMON_FRAMES_RESIDUAL == 15
                && DETECTOR_RATE_SLOW_MS_RESIDUAL == 900
                && DETECTOR_RATE_SLOW_FRAMES_RESIDUAL == residual_ms_to_frames(DETECTOR_RATE_SLOW_MS_RESIDUAL)
                && DETECTOR_RATE_SLOW_FRAMES_RESIDUAL == 27
                && DETECTOR_UNIT_SAMPLE_TABLE_RESIDUAL.len() == 6
                && DETECTOR_UNIT_SAMPLE_TABLE_RESIDUAL[0].template == "AmericaInfantryPathfinder"
                && (generals_sim::stealth_detector::effective_detection_range(
                    DETECTOR_UNIT_SAMPLE_TABLE_RESIDUAL[0].detection_range,
                    DETECTOR_UNIT_SAMPLE_TABLE_RESIDUAL[0].vision_range_fallback,
                ) - 200.0)
                    .abs()
                    < 1e-6
                && (generals_sim::stealth_detector::effective_detection_range(
                    DETECTOR_UNIT_SAMPLE_TABLE_RESIDUAL[1].detection_range,
                    DETECTOR_UNIT_SAMPLE_TABLE_RESIDUAL[1].vision_range_fallback,
                ) - 200.0)
                    .abs()
                    < 1e-6
                && (generals_sim::stealth_detector::effective_detection_range(0.0, 150.0) - 150.0).abs() < 1e-6
                && residual_ms_to_frames(DETECTOR_UNIT_SAMPLE_TABLE_RESIDUAL[2].rate_ms)
                    == DETECTOR_UNIT_SAMPLE_TABLE_RESIDUAL[2].rate_frames
                && (DETECTOR_UNIT_SAMPLE_TABLE_RESIDUAL[3].detection_range - 225.0).abs() < 1e-6
                && (DETECTOR_UNIT_SAMPLE_TABLE_RESIDUAL[4].detection_range - 150.0).abs() < 1e-6
                // Spotter cross-link: detector scan keeps target detected until next wake.
                && spotter_mark_detected_primary_frames_residual(DETECTOR_RATE_COMMON_FRAMES_RESIDUAL)
                    == 16
        });
    }

    #[test]
    fn mine_cloak_residuals() {
        assert_eq!(MINE_STEALTH_DELAY_FRAMES_RESIDUAL, 0);
        assert!((MINE_STEALTH_OPACITY_RESIDUAL - 0.0).abs() < 1e-6);
        assert!(is_mine_stealth_kind_residual(true, false, false));
        assert!(is_mine_stealth_kind_residual(false, true, false));
        assert!(is_mine_stealth_kind_residual(false, false, true));
        assert!(!is_mine_stealth_kind_residual(false, false, false));
    }

    #[test]
    fn contained_detector_residuals() {
        assert!(generals_sim::stealth_detector::detector_can_scan_while_contained(
            false, false, false, false
        ));
        assert!(!generals_sim::stealth_detector::detector_can_scan_while_contained(
            true, true, false, false
        ));
        assert!(!generals_sim::stealth_detector::detector_can_scan_while_contained(
            true, false, false, false
        ));
        assert!(generals_sim::stealth_detector::detector_can_scan_while_contained(
            true, true, true, false
        ));
        assert!(generals_sim::stealth_detector::detector_can_scan_while_contained(
            true, false, false, true
        ));
    }
}
