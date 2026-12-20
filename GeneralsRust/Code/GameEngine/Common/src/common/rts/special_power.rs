//! Special Power System - Full implementation
//!
//! Manages special powers/superweapons in the game, including:
//! - Power activation and cooldowns
//! - Shared/synced powers across command centers
//! - Targeting and execution
//! - Science prerequisites
//!
//! Reference: /GeneralsMD/Code/GameEngine/Source/Common/RTS/SpecialPower.cpp
//! Reference: /GeneralsMD/Code/GameEngine/Include/Common/SpecialPower.h

use crate::common::owned_lock::{ProjectedReadGuard, ProjectedWriteGuard};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::str::FromStr;
use std::sync::{OnceLock, RwLock, RwLockReadGuard, RwLockWriteGuard};

use crate::common::ini::ini::INILoadType;
use crate::common::ini::ini_science::get_science_store;

/// Default defection detection protection time limit (10 seconds at 30 FPS)
/// Reference: C++ DEFAULT_DEFECTION_DETECTION_PROTECTION_TIME_LIMIT
pub const DEFAULT_DEFECTION_DETECTION_PROTECTION_TIME_LIMIT: u32 = 30 * 10;

pub use generals_game_domain::primitives::SCIENCE_INVALID;

/// Academy classification type for tracking player behavior
/// Reference: C++ AcademyClassificationType enum (AcademyStats.h)
/// C++ defines: ACT_NONE=0, ACT_UPGRADE_RADAR=1, ACT_SUPERPOWER=2
/// Additional types added for extended gameplay tracking
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[repr(u32)]
pub enum AcademyClassificationType {
    #[default]
    None = 0,
    UpgradeRadar = 1,
    Superpower = 2,
}

impl AcademyClassificationType {
    /// Parse from string (matches C++ TheAcademyClassificationTypeNames lookup)
    pub fn from_str(s: &str) -> Self {
        match s.to_uppercase().as_str() {
            "NONE" | "ACT_NONE" => Self::None,
            "UPGRADE_RADAR" | "ACT_UPGRADE_RADAR" => Self::UpgradeRadar,
            "SUPERPOWER" | "SUPERWEAPON" | "ACT_SUPERPOWER" => Self::Superpower,
            _ => Self::None,
        }
    }
}

/// Special power types - matches C++ SpecialPowerType enum.
/// Note: These values are saved in save files, so you MUST NOT REMOVE OR CHANGE existing values!
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u32)]
pub enum SpecialPowerType {
    Invalid = 0,

    // Superweapons
    DaisyCutter = 1,
    ParadropAmerica = 2,
    CarpetBomb = 3,
    ClusterMines = 4,
    EmpPulse = 5,
    NapalmStrike = 6,
    CashHack = 7,
    NeutronMissile = 8,
    SpySatellite = 9,
    Defector = 10,
    TerrorCell = 11,
    Ambush = 12,
    BlackMarketNuke = 13,
    AnthraxBomb = 14,
    ScudStorm = 15,
    Demoralize = 16,
    CrateDrop = 17,
    A10ThunderboltStrike = 18,
    DetonateDirtyNuke = 19,
    ArtilleryBarrage = 20,

    // Special abilities
    MissileDefenderLaserGuidedMissiles = 21,
    RemoteCharges = 22,
    TimedCharges = 23,
    HelixNapalmBomb = 24,
    HackerDisableBuilding = 25,
    TankHunterTntAttack = 26,
    BlackLotusCaptureBuilding = 27,
    BlackLotusDisableVehicleHack = 28,
    BlackLotusStealCashHack = 29,
    InfantryCaptureBuilding = 30,
    RadarVanScan = 31,
    SpyDrone = 32,
    DisguiseAsVehicle = 33,
    BoobyTrap = 34,
    RepairVehicles = 35,
    ParticleUplinkCannon = 36,
    CashBounty = 37,
    ChangeBattlePlans = 38,
    CiaIntelligence = 39,
    CleanupArea = 40,
    LaunchBaikonurRocket = 41,
    SpectreGunship = 42,
    GpsScrambler = 43,
    Frenzy = 44,
    SneakAttack = 45,

    // Faction variants
    ChinaCarpetBomb = 46,
    EarlyChinaCarpetBomb = 47,
    LeafletDrop = 48,
    EarlyLeafletDrop = 49,
    EarlyFrenzy = 50,
    CommunicationsDownload = 51,
    EarlyRepairVehicles = 52,
    TankParadrop = 53,
    SupwParticleUplinkCannon = 54,
    AirfDaisyCutter = 55,
    NukeClusterMines = 56,
    NukeNeutronMissile = 57,
    AirfA10ThunderboltStrike = 58,
    AirfSpectreGunship = 59,
    InfaParadropAmerica = 60,
    SlthGpsScrambler = 61,
    AirfCarpetBomb = 62,
    SuprCruiseMissile = 63,
    LazrParticleUplinkCannon = 64,
    SupwNeutronMissile = 65,
    BattleshipBombardment = 66,

    Count = 67,
}

impl SpecialPowerType {
    /// Convert from a numeric value (matches C++ casting with bounds check).
    /// Exhaustive match — no transmute of an unchecked discriminant.
    pub const fn from_u32(value: u32) -> Option<Self> {
        match value {
            0 => Some(Self::Invalid),
            1 => Some(Self::DaisyCutter),
            2 => Some(Self::ParadropAmerica),
            3 => Some(Self::CarpetBomb),
            4 => Some(Self::ClusterMines),
            5 => Some(Self::EmpPulse),
            6 => Some(Self::NapalmStrike),
            7 => Some(Self::CashHack),
            8 => Some(Self::NeutronMissile),
            9 => Some(Self::SpySatellite),
            10 => Some(Self::Defector),
            11 => Some(Self::TerrorCell),
            12 => Some(Self::Ambush),
            13 => Some(Self::BlackMarketNuke),
            14 => Some(Self::AnthraxBomb),
            15 => Some(Self::ScudStorm),
            16 => Some(Self::Demoralize),
            17 => Some(Self::CrateDrop),
            18 => Some(Self::A10ThunderboltStrike),
            19 => Some(Self::DetonateDirtyNuke),
            20 => Some(Self::ArtilleryBarrage),
            21 => Some(Self::MissileDefenderLaserGuidedMissiles),
            22 => Some(Self::RemoteCharges),
            23 => Some(Self::TimedCharges),
            24 => Some(Self::HelixNapalmBomb),
            25 => Some(Self::HackerDisableBuilding),
            26 => Some(Self::TankHunterTntAttack),
            27 => Some(Self::BlackLotusCaptureBuilding),
            28 => Some(Self::BlackLotusDisableVehicleHack),
            29 => Some(Self::BlackLotusStealCashHack),
            30 => Some(Self::InfantryCaptureBuilding),
            31 => Some(Self::RadarVanScan),
            32 => Some(Self::SpyDrone),
            33 => Some(Self::DisguiseAsVehicle),
            34 => Some(Self::BoobyTrap),
            35 => Some(Self::RepairVehicles),
            36 => Some(Self::ParticleUplinkCannon),
            37 => Some(Self::CashBounty),
            38 => Some(Self::ChangeBattlePlans),
            39 => Some(Self::CiaIntelligence),
            40 => Some(Self::CleanupArea),
            41 => Some(Self::LaunchBaikonurRocket),
            42 => Some(Self::SpectreGunship),
            43 => Some(Self::GpsScrambler),
            44 => Some(Self::Frenzy),
            45 => Some(Self::SneakAttack),
            46 => Some(Self::ChinaCarpetBomb),
            47 => Some(Self::EarlyChinaCarpetBomb),
            48 => Some(Self::LeafletDrop),
            49 => Some(Self::EarlyLeafletDrop),
            50 => Some(Self::EarlyFrenzy),
            51 => Some(Self::CommunicationsDownload),
            52 => Some(Self::EarlyRepairVehicles),
            53 => Some(Self::TankParadrop),
            54 => Some(Self::SupwParticleUplinkCannon),
            55 => Some(Self::AirfDaisyCutter),
            56 => Some(Self::NukeClusterMines),
            57 => Some(Self::NukeNeutronMissile),
            58 => Some(Self::AirfA10ThunderboltStrike),
            59 => Some(Self::AirfSpectreGunship),
            60 => Some(Self::InfaParadropAmerica),
            61 => Some(Self::SlthGpsScrambler),
            62 => Some(Self::AirfCarpetBomb),
            63 => Some(Self::SuprCruiseMissile),
            64 => Some(Self::LazrParticleUplinkCannon),
            65 => Some(Self::SupwNeutronMissile),
            66 => Some(Self::BattleshipBombardment),
            67 => Some(Self::Count),
            _ => None,
        }
    }

    /// Get the special power type name as a string (matches C++ SpecialPowerMaskType::s_bitNameList)
    pub fn as_str(&self) -> &'static str {
        match self {
            SpecialPowerType::Invalid => "SPECIAL_INVALID",
            SpecialPowerType::DaisyCutter => "SPECIAL_DAISY_CUTTER",
            SpecialPowerType::ParadropAmerica => "SPECIAL_PARADROP_AMERICA",
            SpecialPowerType::CarpetBomb => "SPECIAL_CARPET_BOMB",
            SpecialPowerType::ClusterMines => "SPECIAL_CLUSTER_MINES",
            SpecialPowerType::EmpPulse => "SPECIAL_EMP_PULSE",
            SpecialPowerType::NapalmStrike => "SPECIAL_NAPALM_STRIKE",
            SpecialPowerType::CashHack => "SPECIAL_CASH_HACK",
            SpecialPowerType::NeutronMissile => "SPECIAL_NEUTRON_MISSILE",
            SpecialPowerType::SpySatellite => "SPECIAL_SPY_SATELLITE",
            SpecialPowerType::Defector => "SPECIAL_DEFECTOR",
            SpecialPowerType::TerrorCell => "SPECIAL_TERROR_CELL",
            SpecialPowerType::Ambush => "SPECIAL_AMBUSH",
            SpecialPowerType::BlackMarketNuke => "SPECIAL_BLACK_MARKET_NUKE",
            SpecialPowerType::AnthraxBomb => "SPECIAL_ANTHRAX_BOMB",
            SpecialPowerType::ScudStorm => "SPECIAL_SCUD_STORM",
            SpecialPowerType::Demoralize => "SPECIAL_DEMORALIZE",
            SpecialPowerType::CrateDrop => "SPECIAL_CRATE_DROP",
            SpecialPowerType::A10ThunderboltStrike => "SPECIAL_A10_THUNDERBOLT_STRIKE",
            SpecialPowerType::DetonateDirtyNuke => "SPECIAL_DETONATE_DIRTY_NUKE",
            SpecialPowerType::ArtilleryBarrage => "SPECIAL_ARTILLERY_BARRAGE",
            SpecialPowerType::MissileDefenderLaserGuidedMissiles => {
                "SPECIAL_MISSILE_DEFENDER_LASER_GUIDED_MISSILES"
            }
            SpecialPowerType::RemoteCharges => "SPECIAL_REMOTE_CHARGES",
            SpecialPowerType::TimedCharges => "SPECIAL_TIMED_CHARGES",
            SpecialPowerType::HelixNapalmBomb => "SPECIAL_HELIX_NAPALM_BOMB",
            SpecialPowerType::HackerDisableBuilding => "SPECIAL_HACKER_DISABLE_BUILDING",
            SpecialPowerType::TankHunterTntAttack => "SPECIAL_TANKHUNTER_TNT_ATTACK",
            SpecialPowerType::BlackLotusCaptureBuilding => "SPECIAL_BLACKLOTUS_CAPTURE_BUILDING",
            SpecialPowerType::BlackLotusDisableVehicleHack => {
                "SPECIAL_BLACKLOTUS_DISABLE_VEHICLE_HACK"
            }
            SpecialPowerType::BlackLotusStealCashHack => "SPECIAL_BLACKLOTUS_STEAL_CASH_HACK",
            SpecialPowerType::InfantryCaptureBuilding => "SPECIAL_INFANTRY_CAPTURE_BUILDING",
            SpecialPowerType::RadarVanScan => "SPECIAL_RADAR_VAN_SCAN",
            SpecialPowerType::SpyDrone => "SPECIAL_SPY_DRONE",
            SpecialPowerType::DisguiseAsVehicle => "SPECIAL_DISGUISE_AS_VEHICLE",
            SpecialPowerType::BoobyTrap => "SPECIAL_BOOBY_TRAP",
            SpecialPowerType::RepairVehicles => "SPECIAL_REPAIR_VEHICLES",
            SpecialPowerType::ParticleUplinkCannon => "SPECIAL_PARTICLE_UPLINK_CANNON",
            SpecialPowerType::CashBounty => "SPECIAL_CASH_BOUNTY",
            SpecialPowerType::ChangeBattlePlans => "SPECIAL_CHANGE_BATTLE_PLANS",
            SpecialPowerType::CiaIntelligence => "SPECIAL_CIA_INTELLIGENCE",
            SpecialPowerType::CleanupArea => "SPECIAL_CLEANUP_AREA",
            SpecialPowerType::LaunchBaikonurRocket => "SPECIAL_LAUNCH_BAIKONUR_ROCKET",
            SpecialPowerType::SpectreGunship => "SPECIAL_SPECTRE_GUNSHIP",
            SpecialPowerType::GpsScrambler => "SPECIAL_GPS_SCRAMBLER",
            SpecialPowerType::Frenzy => "SPECIAL_FRENZY",
            SpecialPowerType::SneakAttack => "SPECIAL_SNEAK_ATTACK",
            SpecialPowerType::ChinaCarpetBomb => "SPECIAL_CHINA_CARPET_BOMB",
            SpecialPowerType::EarlyChinaCarpetBomb => "EARLY_SPECIAL_CHINA_CARPET_BOMB",
            SpecialPowerType::LeafletDrop => "SPECIAL_LEAFLET_DROP",
            SpecialPowerType::EarlyLeafletDrop => "EARLY_SPECIAL_LEAFLET_DROP",
            SpecialPowerType::EarlyFrenzy => "EARLY_SPECIAL_FRENZY",
            SpecialPowerType::CommunicationsDownload => "SPECIAL_COMMUNICATIONS_DOWNLOAD",
            SpecialPowerType::EarlyRepairVehicles => "EARLY_SPECIAL_REPAIR_VEHICLES",
            SpecialPowerType::TankParadrop => "SPECIAL_TANK_PARADROP",
            SpecialPowerType::SupwParticleUplinkCannon => "SUPW_SPECIAL_PARTICLE_UPLINK_CANNON",
            SpecialPowerType::AirfDaisyCutter => "AIRF_SPECIAL_DAISY_CUTTER",
            SpecialPowerType::NukeClusterMines => "NUKE_SPECIAL_CLUSTER_MINES",
            SpecialPowerType::NukeNeutronMissile => "NUKE_SPECIAL_NEUTRON_MISSILE",
            SpecialPowerType::AirfA10ThunderboltStrike => "AIRF_SPECIAL_A10_THUNDERBOLT_STRIKE",
            SpecialPowerType::AirfSpectreGunship => "AIRF_SPECIAL_SPECTRE_GUNSHIP",
            SpecialPowerType::InfaParadropAmerica => "INFA_SPECIAL_PARADROP_AMERICA",
            SpecialPowerType::SlthGpsScrambler => "SLTH_SPECIAL_GPS_SCRAMBLER",
            SpecialPowerType::AirfCarpetBomb => "AIRF_SPECIAL_CARPET_BOMB",
            SpecialPowerType::SuprCruiseMissile => "SUPR_SPECIAL_CRUISE_MISSILE",
            SpecialPowerType::LazrParticleUplinkCannon => "LAZR_SPECIAL_PARTICLE_UPLINK_CANNON",
            SpecialPowerType::SupwNeutronMissile => "SUPW_SPECIAL_NEUTRON_MISSILE",
            SpecialPowerType::BattleshipBombardment => "SPECIAL_BATTLESHIP_BOMBARDMENT",
            SpecialPowerType::Count => "SPECIALPOWER_COUNT",
        }
    }

    /// Parse a special power type from its exact uppercase C++ token name.
    /// Kept separate from [`FromStr`] so `SpecialPowerType::from_str` still
    /// resolves to `<Self as FromStr>::from_str`.
    pub fn from_exact_name(s: &str) -> Option<Self> {
        match s {
            "SPECIAL_INVALID" => Some(SpecialPowerType::Invalid),
            "SPECIAL_DAISY_CUTTER" => Some(SpecialPowerType::DaisyCutter),
            "SPECIAL_PARADROP_AMERICA" => Some(SpecialPowerType::ParadropAmerica),
            "SPECIAL_CARPET_BOMB" => Some(SpecialPowerType::CarpetBomb),
            "SPECIAL_CLUSTER_MINES" => Some(SpecialPowerType::ClusterMines),
            "SPECIAL_EMP_PULSE" => Some(SpecialPowerType::EmpPulse),
            "SPECIAL_NAPALM_STRIKE" => Some(SpecialPowerType::NapalmStrike),
            "SPECIAL_CASH_HACK" => Some(SpecialPowerType::CashHack),
            "SPECIAL_NEUTRON_MISSILE" => Some(SpecialPowerType::NeutronMissile),
            "SPECIAL_SPY_SATELLITE" => Some(SpecialPowerType::SpySatellite),
            "SPECIAL_DEFECTOR" => Some(SpecialPowerType::Defector),
            "SPECIAL_TERROR_CELL" => Some(SpecialPowerType::TerrorCell),
            "SPECIAL_AMBUSH" => Some(SpecialPowerType::Ambush),
            "SPECIAL_BLACK_MARKET_NUKE" => Some(SpecialPowerType::BlackMarketNuke),
            "SPECIAL_ANTHRAX_BOMB" => Some(SpecialPowerType::AnthraxBomb),
            "SPECIAL_SCUD_STORM" => Some(SpecialPowerType::ScudStorm),
            "SPECIAL_DEMORALIZE" => Some(SpecialPowerType::Demoralize),
            "SPECIAL_CRATE_DROP" => Some(SpecialPowerType::CrateDrop),
            "SPECIAL_A10_THUNDERBOLT_STRIKE" => Some(SpecialPowerType::A10ThunderboltStrike),
            "SPECIAL_DETONATE_DIRTY_NUKE" => Some(SpecialPowerType::DetonateDirtyNuke),
            "SPECIAL_ARTILLERY_BARRAGE" => Some(SpecialPowerType::ArtilleryBarrage),
            "SPECIAL_MISSILE_DEFENDER_LASER_GUIDED_MISSILES" => {
                Some(SpecialPowerType::MissileDefenderLaserGuidedMissiles)
            }
            "SPECIAL_REMOTE_CHARGES" => Some(SpecialPowerType::RemoteCharges),
            "SPECIAL_TIMED_CHARGES" => Some(SpecialPowerType::TimedCharges),
            "SPECIAL_HELIX_NAPALM_BOMB" => Some(SpecialPowerType::HelixNapalmBomb),
            "SPECIAL_HACKER_DISABLE_BUILDING" => Some(SpecialPowerType::HackerDisableBuilding),
            "SPECIAL_TANKHUNTER_TNT_ATTACK" => Some(SpecialPowerType::TankHunterTntAttack),
            "SPECIAL_BLACKLOTUS_CAPTURE_BUILDING" => {
                Some(SpecialPowerType::BlackLotusCaptureBuilding)
            }
            "SPECIAL_BLACKLOTUS_DISABLE_VEHICLE_HACK" => {
                Some(SpecialPowerType::BlackLotusDisableVehicleHack)
            }
            "SPECIAL_BLACKLOTUS_STEAL_CASH_HACK" => Some(SpecialPowerType::BlackLotusStealCashHack),
            "SPECIAL_INFANTRY_CAPTURE_BUILDING" => Some(SpecialPowerType::InfantryCaptureBuilding),
            "SPECIAL_RADAR_VAN_SCAN" => Some(SpecialPowerType::RadarVanScan),
            "SPECIAL_SPY_DRONE" => Some(SpecialPowerType::SpyDrone),
            "SPECIAL_DISGUISE_AS_VEHICLE" => Some(SpecialPowerType::DisguiseAsVehicle),
            "SPECIAL_BOOBY_TRAP" => Some(SpecialPowerType::BoobyTrap),
            "SPECIAL_REPAIR_VEHICLES" => Some(SpecialPowerType::RepairVehicles),
            "SPECIAL_PARTICLE_UPLINK_CANNON" => Some(SpecialPowerType::ParticleUplinkCannon),
            "SPECIAL_CASH_BOUNTY" => Some(SpecialPowerType::CashBounty),
            "SPECIAL_CHANGE_BATTLE_PLANS" => Some(SpecialPowerType::ChangeBattlePlans),
            "SPECIAL_CIA_INTELLIGENCE" => Some(SpecialPowerType::CiaIntelligence),
            "SPECIAL_CLEANUP_AREA" => Some(SpecialPowerType::CleanupArea),
            "SPECIAL_LAUNCH_BAIKONUR_ROCKET" => Some(SpecialPowerType::LaunchBaikonurRocket),
            "SPECIAL_SPECTRE_GUNSHIP" => Some(SpecialPowerType::SpectreGunship),
            "SPECIAL_GPS_SCRAMBLER" => Some(SpecialPowerType::GpsScrambler),
            "SPECIAL_FRENZY" => Some(SpecialPowerType::Frenzy),
            "SPECIAL_SNEAK_ATTACK" => Some(SpecialPowerType::SneakAttack),
            "SPECIAL_CHINA_CARPET_BOMB" => Some(SpecialPowerType::ChinaCarpetBomb),
            "EARLY_SPECIAL_CHINA_CARPET_BOMB" => Some(SpecialPowerType::EarlyChinaCarpetBomb),
            "SPECIAL_LEAFLET_DROP" => Some(SpecialPowerType::LeafletDrop),
            "EARLY_SPECIAL_LEAFLET_DROP" => Some(SpecialPowerType::EarlyLeafletDrop),
            "EARLY_SPECIAL_FRENZY" => Some(SpecialPowerType::EarlyFrenzy),
            "SPECIAL_COMMUNICATIONS_DOWNLOAD" => Some(SpecialPowerType::CommunicationsDownload),
            "EARLY_SPECIAL_REPAIR_VEHICLES" => Some(SpecialPowerType::EarlyRepairVehicles),
            "SPECIAL_TANK_PARADROP" => Some(SpecialPowerType::TankParadrop),
            "SUPW_SPECIAL_PARTICLE_UPLINK_CANNON" => {
                Some(SpecialPowerType::SupwParticleUplinkCannon)
            }
            "AIRF_SPECIAL_DAISY_CUTTER" => Some(SpecialPowerType::AirfDaisyCutter),
            "NUKE_SPECIAL_CLUSTER_MINES" => Some(SpecialPowerType::NukeClusterMines),
            "NUKE_SPECIAL_NEUTRON_MISSILE" => Some(SpecialPowerType::NukeNeutronMissile),
            "AIRF_SPECIAL_A10_THUNDERBOLT_STRIKE" => {
                Some(SpecialPowerType::AirfA10ThunderboltStrike)
            }
            "AIRF_SPECIAL_SPECTRE_GUNSHIP" => Some(SpecialPowerType::AirfSpectreGunship),
            "INFA_SPECIAL_PARADROP_AMERICA" => Some(SpecialPowerType::InfaParadropAmerica),
            "SLTH_SPECIAL_GPS_SCRAMBLER" => Some(SpecialPowerType::SlthGpsScrambler),
            "AIRF_SPECIAL_CARPET_BOMB" => Some(SpecialPowerType::AirfCarpetBomb),
            "SUPR_SPECIAL_CRUISE_MISSILE" => Some(SpecialPowerType::SuprCruiseMissile),
            "LAZR_SPECIAL_PARTICLE_UPLINK_CANNON" => {
                Some(SpecialPowerType::LazrParticleUplinkCannon)
            }
            "SUPW_SPECIAL_NEUTRON_MISSILE" => Some(SpecialPowerType::SupwNeutronMissile),
            "SPECIAL_BATTLESHIP_BOMBARDMENT" => Some(SpecialPowerType::BattleshipBombardment),
            _ => None,
        }
    }
}

impl Default for SpecialPowerType {
    fn default() -> Self {
        Self::Invalid
    }
}

impl std::str::FromStr for SpecialPowerType {
    type Err = String;

    /// Parse from string (matches C++ SpecialPowerMaskType::s_bitNameList)
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        // Match against C++ bit name list (case-insensitive)
        let upper = s.to_uppercase().replace("_", "");
        match upper.as_str() {
            "SPECIALINVALID" => Ok(Self::Invalid),
            "SPECIALDAISYCUTTER" => Ok(Self::DaisyCutter),
            "SPECIALPARADROPAMERICA" => Ok(Self::ParadropAmerica),
            "SPECIALCARPETBOMB" => Ok(Self::CarpetBomb),
            "SPECIALCLUSTERMINES" => Ok(Self::ClusterMines),
            "SPECIALEMPPULSE" => Ok(Self::EmpPulse),
            "SPECIALNAPALMSTRIKE" => Ok(Self::NapalmStrike),
            "SPECIALCASHHACK" => Ok(Self::CashHack),
            "SPECIALNEUTRONMISSILE" => Ok(Self::NeutronMissile),
            "SPECIALSPYSATELLITE" => Ok(Self::SpySatellite),
            "SPECIALDEFECTOR" => Ok(Self::Defector),
            "SPECIALTERRORCELL" => Ok(Self::TerrorCell),
            "SPECIALAMBUSH" => Ok(Self::Ambush),
            "SPECIALBLACKMARKETNUKE" => Ok(Self::BlackMarketNuke),
            "SPECIALANTHRAXBOMB" => Ok(Self::AnthraxBomb),
            "SPECIALSCUDSTORM" => Ok(Self::ScudStorm),
            "SPECIALDEMORALIZE" | "SPECIALDEMORALIZEOBSOLETE" => Ok(Self::Demoralize),
            "SPECIALCRATEDROP" => Ok(Self::CrateDrop),
            "SPECIALA10THUNDERBOLTSTRIKE" => Ok(Self::A10ThunderboltStrike),
            "SPECIALDETONATEDIRTYNUKE" => Ok(Self::DetonateDirtyNuke),
            "SPECIALARTILLERYBARRAGE" => Ok(Self::ArtilleryBarrage),
            "SPECIALMISSILEDEFENDERLASERGUIDEDMISSILES" => {
                Ok(Self::MissileDefenderLaserGuidedMissiles)
            }
            "SPECIALREMOTECHARGES" => Ok(Self::RemoteCharges),
            "SPECIALTIMEDCHARGES" => Ok(Self::TimedCharges),
            "SPECIALHELIXNAPALMBOMB" => Ok(Self::HelixNapalmBomb),
            "SPECIALHACKERDISABLEBUILDING" => Ok(Self::HackerDisableBuilding),
            "SPECIALTANKHUNTERTNTATTACK" => Ok(Self::TankHunterTntAttack),
            "SPECIALBLACKLOTUSCAPTUREBUILDING" => Ok(Self::BlackLotusCaptureBuilding),
            "SPECIALBLACKLOTUSDISABLEVEHICLEHACK" => Ok(Self::BlackLotusDisableVehicleHack),
            "SPECIALBLACKLOTUSSTEALCASHHACK" => Ok(Self::BlackLotusStealCashHack),
            "SPECIALINFANTRYCAPTUREBUILDING" => Ok(Self::InfantryCaptureBuilding),
            "SPECIALRADARVANSCAN" => Ok(Self::RadarVanScan),
            "SPECIALSPYDRONE" => Ok(Self::SpyDrone),
            "SPECIALDISGUISEASVEHICLE" => Ok(Self::DisguiseAsVehicle),
            "SPECIALBOOBYTRAP" => Ok(Self::BoobyTrap),
            "SPECIALREPAIRVEHICLES" => Ok(Self::RepairVehicles),
            "SPECIALPARTICLEUPLINKCANNON" => Ok(Self::ParticleUplinkCannon),
            "SPECIALCASHBOUNTY" => Ok(Self::CashBounty),
            "SPECIALCHANGEBATTLEPLANS" => Ok(Self::ChangeBattlePlans),
            "SPECIALCIAINTELLIGENCE" => Ok(Self::CiaIntelligence),
            "SPECIALCLEANUPAREA" => Ok(Self::CleanupArea),
            "SPECIALLAUNCHBAIKONURROCKET" => Ok(Self::LaunchBaikonurRocket),
            "SPECIALSPECTREGUNSHIP" => Ok(Self::SpectreGunship),
            "SPECIALGPSSCRAMBLER" => Ok(Self::GpsScrambler),
            "SPECIALFRENZY" => Ok(Self::Frenzy),
            "SPECIALSNEAKATTACK" => Ok(Self::SneakAttack),
            "SPECIALCHINACARPETBOMB" => Ok(Self::ChinaCarpetBomb),
            "EARLYSPECIALCHINACARPETBOMB" => Ok(Self::EarlyChinaCarpetBomb),
            "SPECIALLEAFLETDROP" => Ok(Self::LeafletDrop),
            "EARLYSPECIALLEAFLETDROP" => Ok(Self::EarlyLeafletDrop),
            "EARLYSPECIALFRENZY" => Ok(Self::EarlyFrenzy),
            "SPECIALCOMMUNICATIONSDOWNLOAD" => Ok(Self::CommunicationsDownload),
            "EARLYSPECIALREPAIRVEHICLES" => Ok(Self::EarlyRepairVehicles),
            "SPECIALTANKPARADROP" => Ok(Self::TankParadrop),
            "SUPWSPECIALPARTICLEUPLINKCANNON" => Ok(Self::SupwParticleUplinkCannon),
            "AIRFSPECIALDAISYCUTTER" => Ok(Self::AirfDaisyCutter),
            "NUKESPECIALCLUSTERMINES" => Ok(Self::NukeClusterMines),
            "NUKESPECIALNEUTRONMISSILE" => Ok(Self::NukeNeutronMissile),
            "AIRFSPECIALA10THUNDERBOLTSTRIKE" => Ok(Self::AirfA10ThunderboltStrike),
            "AIRFSPECIALSPECTREGUNSHIP" => Ok(Self::AirfSpectreGunship),
            "INFASPECIALPARADROPAMERICA" => Ok(Self::InfaParadropAmerica),
            "SLTHSPECIALGPSSCRAMBLER" => Ok(Self::SlthGpsScrambler),
            "AIRFSPECIALCARPETBOMB" => Ok(Self::AirfCarpetBomb),
            "SUPRSPECIALCRUISEMISSILE" => Ok(Self::SuprCruiseMissile),
            "LAZRSPECIALPARTICLEUPLINKCANNON" => Ok(Self::LazrParticleUplinkCannon),
            "SUPWSPECIALNEUTRONMISSILE" => Ok(Self::SupwNeutronMissile),
            "SPECIALBATTLESHIPBOMBARDMENT" => Ok(Self::BattleshipBombardment),
            _ => Err(format!("Unknown SpecialPowerType: {}", s)),
        }
    }
}

/// Special power template - defines a type of special power
/// Reference: C++ SpecialPowerTemplate class
#[derive(Debug, Clone)]
pub struct SpecialPowerTemplate {
    pub name: String,
    pub id: u32,
    pub power_type: SpecialPowerType,

    // Timing - matches C++ m_reloadTime (in frames)
    pub reload_time: u32,

    // Science requirements - matches C++ m_requiredScience
    pub required_science: i32, // ScienceType, SCIENCE_INVALID = -1

    // Audio - matches C++ m_initiateSound, m_initiateAtLocationSound
    pub initiate_sound: String,
    pub initiate_at_location_sound: String,

    // Flags - matches C++ boolean fields
    pub public_timer: bool,
    pub shared_n_sync: bool, // Shared between command centers
    pub shortcut_power: bool,

    // Detection and viewing - matches C++ m_detectionTime, m_viewObjectDuration, etc.
    pub detection_time: u32, // Frames for infiltration powers
    pub view_object_duration: u32,
    pub view_object_range: f32,
    pub radius_cursor_radius: f32,

    // Academy classification - matches C++ m_academyClassificationType (line 100)
    pub academy_classification_type: AcademyClassificationType,

    // Cost
    pub cost: i32,
}

impl SpecialPowerTemplate {
    /// Create a new special power template
    /// Reference: C++ SpecialPowerTemplate::SpecialPowerTemplate()
    pub fn new(name: String, id: u32) -> Self {
        Self {
            name,
            id,
            power_type: SpecialPowerType::Invalid,
            reload_time: 0,
            required_science: SCIENCE_INVALID,
            initiate_sound: String::new(),
            initiate_at_location_sound: String::new(),
            public_timer: false,
            shared_n_sync: false,
            shortcut_power: false,
            detection_time: DEFAULT_DEFECTION_DETECTION_PROTECTION_TIME_LIMIT,
            view_object_duration: 0,
            view_object_range: 0.0,
            radius_cursor_radius: 0.0,
            academy_classification_type: AcademyClassificationType::default(),
            cost: 0,
        }
    }

    pub fn get_name(&self) -> &str {
        &self.name
    }

    pub fn get_id(&self) -> u32 {
        self.id
    }

    pub fn get_special_power_type(&self) -> SpecialPowerType {
        self.power_type
    }

    pub fn get_reload_time(&self) -> u32 {
        self.reload_time
    }

    /// Get required science type
    /// Reference: C++ SpecialPowerTemplate::getRequiredScience()
    pub fn get_required_science(&self) -> i32 {
        self.required_science
    }

    pub fn has_public_timer(&self) -> bool {
        self.public_timer
    }

    pub fn is_shared_n_sync(&self) -> bool {
        self.shared_n_sync
    }

    pub fn is_shortcut_power(&self) -> bool {
        self.shortcut_power
    }

    pub fn get_detection_time(&self) -> u32 {
        self.detection_time
    }

    /// Get academy classification type
    /// Reference: C++ m_academyClassificationType (line 100)
    pub fn get_academy_classification_type(&self) -> AcademyClassificationType {
        self.academy_classification_type
    }
}

/// Trait for objects that can use special powers
/// This allows the Common crate to check special power availability
/// without depending on the GameLogic crate's Object type
pub trait SpecialPowerObject {
    /// Check if object is disabled
    fn is_disabled(&self) -> bool;
    /// Get the object's controlling player index (for science lookup)
    fn get_controlling_player_index(&self) -> Option<i32>;
    /// Check if object has a special power module for this template
    fn has_special_power_module(&self, template: &SpecialPowerTemplate) -> bool;
}

/// Trait for players that can have sciences
pub trait SpecialPowerPlayer {
    /// Check if player has a specific science
    fn has_science(&self, science_type: i32) -> bool;
}

/// Special power store - manages all available special powers
/// Reference: C++ SpecialPowerStore class
#[derive(Debug, Clone)]
pub struct SpecialPowerStore {
    templates: Vec<SpecialPowerTemplate>,
    /// Definitions that were admitted by ordinary INI parsing. Runtime map
    /// overrides mutate `templates`, while reset restores this original
    /// catalog and drops entries introduced only by override parsing.
    base_templates: Vec<SpecialPowerTemplate>,
    next_special_power_id: u32,
}

impl SpecialPowerStore {
    /// Create a new special power store
    /// Reference: C++ SpecialPowerStore::SpecialPowerStore()
    pub fn new() -> Self {
        Self {
            templates: Vec::new(),
            base_templates: Vec::new(),
            next_special_power_id: 0,
        }
    }

    /// Find a special power template by name
    /// Reference: C++ SpecialPowerStore::findSpecialPowerTemplatePrivate()
    pub fn find_template(&self, name: &str) -> Option<&SpecialPowerTemplate> {
        self.templates
            .iter()
            .find(|t| t.name.eq_ignore_ascii_case(name))
    }

    /// Find a special power template by ID
    /// Reference: C++ SpecialPowerStore::findSpecialPowerTemplateByID()
    pub fn find_template_by_id(&self, id: u32) -> Option<&SpecialPowerTemplate> {
        self.templates.iter().find(|t| t.id == id)
    }

    /// Get a special power template by index (for WorldBuilder)
    /// Reference: C++ SpecialPowerStore::getSpecialPowerTemplateByIndex()
    pub fn get_template_by_index(&self, index: usize) -> Option<&SpecialPowerTemplate> {
        self.templates.get(index)
    }

    /// Get the number of special powers
    /// Reference: C++ SpecialPowerStore::getNumSpecialPowers()
    pub fn get_num_special_powers(&self) -> usize {
        self.templates.len()
    }

    /// Add a new template
    pub fn add_template(&mut self, template: SpecialPowerTemplate) {
        self.next_special_power_id = self.next_special_power_id.max(template.id);
        self.base_templates.push(template.clone());
        self.templates.push(template);
    }

    /// Reset the store
    /// Reference: C++ SpecialPowerStore::reset()
    pub fn reset(&mut self) {
        // C++ Overridable::deleteOverrides removes only override copies. A
        // base template remains at its original pointer/ID with original
        // fields, and the store's ID counter is deliberately not rewound.
        self.templates.clone_from(&self.base_templates);
    }

    /// Check if an object can use a special power
    /// Reference: C++ SpecialPowerStore::canUseSpecialPower() (lines 182-217)
    ///
    /// This checks:
    /// 1. Object and template are valid
    /// 2. Object has a special power module for this template
    /// 3. If required science, the player has it
    pub fn can_use_special_power(
        &self,
        obj: &dyn SpecialPowerObject,
        player: Option<&dyn SpecialPowerPlayer>,
        special_power_template: &SpecialPowerTemplate,
    ) -> bool {
        // Sanity check
        // Reference: C++ lines 184-185
        if special_power_template.get_id() == 0 {
            return false;
        }

        // As a first sanity check, the object must have a module capable of executing the power
        // Reference: C++ lines 187-188
        if !obj.has_special_power_module(special_power_template) {
            return false;
        }

        //
        // In order to execute the special powers we have attached special power modules to the objects
        // that can use them. However, just because an object has a module that is capable of
        // doing the power, does not mean the object and the player can actually execute the
        // power because some powers require a specialized science that the player must select and
        // they cannot have all of them.
        //
        // Reference: C++ comment block lines 190-197

        // Check for required science
        // Reference: C++ lines 199-207
        let required_science = special_power_template.get_required_science();
        if required_science != SCIENCE_INVALID {
            let Some(player) = player else {
                return false;
            };

            if !player.has_science(required_science) {
                return false;
            }
        }

        // I THINK THIS IS WHERE WE BAIL OUT IF A DIFFERENT CONYARD IS ALREADY CHARGING THIS SPECIAL RIGHT NOW
        // Reference: C++ comment line 210

        // All is well
        // Reference: C++ line 213
        true
    }

    /// Parse a special power definition from INI
    /// Reference: C++ SpecialPowerStore::parseSpecialPowerDefinition() (lines 35-82)
    pub fn parse_special_power_definition(
        &mut self,
        name: &str,
        properties: &HashMap<String, String>,
    ) -> Result<(), String> {
        self.parse_special_power_definition_with_load_type(name, properties, INILoadType::Overwrite)
    }

    pub fn parse_special_power_definition_with_load_type(
        &mut self,
        name: &str,
        properties: &HashMap<String, String>,
        load_type: INILoadType,
    ) -> Result<(), String> {
        self.parse_definition_with_sciences(name, properties, load_type, None)
    }

    pub fn parse_receiving_definition(
        &mut self,
        name: &str,
        properties: &HashMap<String, String>,
        load_type: INILoadType,
        sciences: &crate::common::rts::science::ScienceNameFacts,
    ) -> Result<(), String> {
        self.parse_definition_with_sciences(name, properties, load_type, Some(sciences))
    }
    fn parse_definition_with_sciences(
        &mut self,
        name: &str,
        properties: &HashMap<String, String>,
        load_type: INILoadType,
        sciences: Option<&crate::common::rts::science::ScienceNameFacts>,
    ) -> Result<(), String> {
        if let Some(index) = self
            .templates
            .iter()
            .position(|template| template.name.eq_ignore_ascii_case(name))
        {
            if load_type != INILoadType::CreateOverrides {
                return Err(format!("Special power '{}' already exists", name));
            }

            let mut template = self.templates[index].clone();
            self.apply_field_parse(&mut template, properties, sciences)?;
            self.templates[index] = template;
            return Ok(());
        }

        let id = self.next_special_power_id + 1;
        let mut template = self
            .find_template("DefaultSpecialPower")
            .cloned()
            .unwrap_or_else(|| SpecialPowerTemplate::new(name.to_string(), id));

        template.name = name.to_string();
        template.id = id;
        self.next_special_power_id = id;

        // Parse properties using the field parse array
        // Reference: C++ m_specialPowerFieldParse array (lines 85-102)
        self.apply_field_parse(&mut template, properties, sciences)?;

        if load_type != INILoadType::CreateOverrides {
            self.base_templates.push(template.clone());
        }
        self.templates.push(template);
        Ok(())
    }

    /// Apply field parse to template
    /// Reference: C++ m_specialPowerFieldParse array (lines 85-102)
    fn apply_field_parse(
        &mut self,
        template: &mut SpecialPowerTemplate,
        properties: &HashMap<String, String>,
        sciences: Option<&crate::common::rts::science::ScienceNameFacts>,
    ) -> Result<(), String> {
        for key in properties.keys() {
            if !Self::is_special_power_field(key) {
                return Err(format!("Unknown special power field '{}'", key));
            }
        }

        // Reference: C++ field parse array
        // { "ReloadTime",              INI::parseDurationUnsignedInt,  NULL, offsetof(SpecialPowerTemplate, m_reloadTime) },
        if let Some(value) = properties.get("ReloadTime") {
            template.reload_time = Self::parse_duration_frames(value)?;
        }

        // { "RequiredScience",         INI::parseScience,              NULL, offsetof(SpecialPowerTemplate, m_requiredScience) },
        if let Some(value) = properties.get("RequiredScience") {
            template.required_science = if let Some(facts) = sciences {
                facts
                    .science(value.trim())
                    .ok_or_else(|| format!("Unknown receiving science {value}"))?
            } else {
                Self::parse_science(value)?
            };
        }

        // { "InitiateSound",           INI::parseAudioEventRTS,        NULL, offsetof(SpecialPowerTemplate, m_initiateSound) },
        if let Some(value) = properties.get("InitiateSound") {
            template.initiate_sound = value.clone();
        }

        // { "InitiateAtLocationSound", INI::parseAudioEventRTS,        NULL, offsetof(SpecialPowerTemplate, m_initiateAtLocationSound) },
        if let Some(value) = properties.get("InitiateAtLocationSound") {
            template.initiate_at_location_sound = value.clone();
        }

        // { "PublicTimer",             INI::parseBool,                 NULL, offsetof(SpecialPowerTemplate, m_publicTimer) },
        if let Some(value) = properties.get("PublicTimer") {
            template.public_timer = Self::parse_bool(value)?;
        }

        // { "Enum",                    INI::parseIndexList,            SpecialPowerMaskType::getBitNames(), offsetof(SpecialPowerTemplate, m_type) },
        if let Some(value) = properties.get("Enum") {
            template.power_type = Self::parse_special_power_enum(value)?;
        }

        // { "DetectionTime",           INI::parseDurationUnsignedInt,  NULL, offsetof(SpecialPowerTemplate, m_detectionTime) },
        if let Some(value) = properties.get("DetectionTime") {
            template.detection_time = Self::parse_duration_frames(value)?;
        }

        // { "SharedSyncedTimer",       INI::parseBool,                 NULL, offsetof(SpecialPowerTemplate, m_sharedNSync) },
        if let Some(value) = properties.get("SharedSyncedTimer") {
            template.shared_n_sync = Self::parse_bool(value)?;
        }

        // { "ViewObjectDuration",      INI::parseDurationUnsignedInt,  NULL, offsetof(SpecialPowerTemplate, m_viewObjectDuration) },
        if let Some(value) = properties.get("ViewObjectDuration") {
            template.view_object_duration = Self::parse_duration_frames(value)?;
        }

        // { "ViewObjectRange",         INI::parseReal,                 NULL, offsetof(SpecialPowerTemplate, m_viewObjectRange) },
        if let Some(value) = properties.get("ViewObjectRange") {
            template.view_object_range = Self::parse_real(value)?;
        }

        // { "RadiusCursorRadius",      INI::parseReal,                 NULL, offsetof(SpecialPowerTemplate, m_radiusCursorRadius) },
        if let Some(value) = properties.get("RadiusCursorRadius") {
            template.radius_cursor_radius = Self::parse_real(value)?;
        }

        // { "ShortcutPower",           INI::parseBool,                 NULL, offsetof(SpecialPowerTemplate, m_shortcutPower) },
        if let Some(value) = properties.get("ShortcutPower") {
            template.shortcut_power = Self::parse_bool(value)?;
        }

        // { "AcademyClassify",         INI::parseIndexList,            TheAcademyClassificationTypeNames, offsetof(SpecialPowerTemplate, m_academyClassificationType) },
        // Reference: C++ line 100
        if let Some(value) = properties.get("AcademyClassify") {
            template.academy_classification_type = Self::parse_academy_classification(value)?;
        }

        Ok(())
    }

    fn is_special_power_field(key: &str) -> bool {
        matches!(
            key,
            "ReloadTime"
                | "RequiredScience"
                | "InitiateSound"
                | "InitiateAtLocationSound"
                | "PublicTimer"
                | "Enum"
                | "DetectionTime"
                | "SharedSyncedTimer"
                | "ViewObjectDuration"
                | "ViewObjectRange"
                | "RadiusCursorRadius"
                | "ShortcutPower"
                | "AcademyClassify"
        )
    }

    /// Parse duration in milliseconds and convert to frames.
    ///
    /// Matches C++ `INI::parseDurationUnsignedInt`, which scans an unsigned integer
    /// millisecond value and rounds the frame conversion up.
    fn parse_duration_frames(value: &str) -> Result<u32, String> {
        let millis = value
            .trim()
            .parse::<u32>()
            .map_err(|err| format!("Invalid duration '{}': {}", value, err))?;

        Ok(((millis as f32) * 30.0 / 1000.0).ceil() as u32)
    }

    /// Parse real (matches C++ INI::parseReal failure semantics)
    fn parse_real(value: &str) -> Result<f32, String> {
        value
            .trim()
            .trim_end_matches(['f', 'F'])
            .parse::<f32>()
            .map_err(|err| format!("Invalid real '{}': {}", value, err))
    }

    /// Parse boolean (matches C++ INI::parseBool)
    fn parse_bool(value: &str) -> Result<bool, String> {
        match value.trim().to_ascii_lowercase().as_str() {
            "yes" => Ok(true),
            "no" => Ok(false),
            _ => Err(format!(
                "invalid boolean token {} -- expected Yes or No",
                value
            )),
        }
    }

    /// Parse science type (matches C++ INI::parseScience)
    fn parse_science(value: &str) -> Result<i32, String> {
        let value = value.trim();
        if value.is_empty() {
            return Err("Science name is empty".to_string());
        }

        get_science_store()
            .friend_lookup_science(value)
            .map(|science| science.0)
            .map_err(|err| err.to_string())
    }

    /// Parse special power enum (matches C++ INI::parseIndexList with SpecialPowerMaskType::getBitNames())
    fn parse_special_power_enum(value: &str) -> Result<SpecialPowerType, String> {
        let value = value.trim();
        SpecialPowerType::from_str(value)
    }

    fn parse_academy_classification(value: &str) -> Result<AcademyClassificationType, String> {
        match value.trim().to_ascii_uppercase().as_str() {
            "ACT_NONE" => Ok(AcademyClassificationType::None),
            "ACT_UPGRADE_RADAR" => Ok(AcademyClassificationType::UpgradeRadar),
            "ACT_SUPERPOWER" => Ok(AcademyClassificationType::Superpower),
            _ => Err(format!(
                "token {} is not a valid member of the academy classification list",
                value
            )),
        }
    }
}

impl Default for SpecialPowerStore {
    fn default() -> Self {
        Self::new()
    }
}


fn rts_special_power_cell() -> crate::common::owned_lock::ProjectedRwLock<
    crate::common::ini_stores::GameplayIniDefs,
    SpecialPowerStore,
> {
    crate::common::common_services::common_services()
        .ini
        .rts_special_power_handle()
}

pub fn get_special_power_store()
-> ProjectedReadGuard<crate::common::ini_stores::GameplayIniDefs, SpecialPowerStore> {
    let cell = rts_special_power_cell();
    cell.read_arc()
}

pub fn get_special_power_store_mut()
-> ProjectedWriteGuard<crate::common::ini_stores::GameplayIniDefs, SpecialPowerStore> {
    let cell = rts_special_power_cell();
    cell.write_arc()
}

pub fn reset_special_power_store() {
    get_special_power_store_mut().reset();
}

/// Special power module - runtime instance of a special power
/// Reference: C++ SpecialPowerModule class
#[derive(Debug, Clone)]
pub struct SpecialPowerModule {
    /// Template this module uses
    template: SpecialPowerTemplate,

    /// Frame when this power becomes available
    /// Reference: C++ m_availableOnFrame
    available_on_frame: u32,

    /// Pause reference count
    /// Reference: C++ m_pausedCount
    paused_count: i32,

    /// Frame when paused
    /// Reference: C++ m_pausedOnFrame
    paused_on_frame: u32,

    /// Percent ready when paused
    /// Reference: C++ m_pausedPercent
    paused_percent: f32,

    /// Update module starts attack flag
    _update_module_starts_attack: bool,

    /// Starts paused flag
    _starts_paused: bool,

    /// Script only flag
    scripted_special_power_only: bool,
}

impl SpecialPowerModule {
    /// Create a new special power module
    /// Reference: C++ SpecialPowerModule::SpecialPowerModule()
    pub fn new(template: SpecialPowerTemplate) -> Self {
        Self {
            template,
            available_on_frame: 0,
            paused_count: 0,
            paused_on_frame: 0,
            paused_percent: 0.0,
            _update_module_starts_attack: false,
            _starts_paused: false,
            scripted_special_power_only: false,
        }
    }

    /// Check if this module is for a specific power
    /// Reference: C++ SpecialPowerModule::isModuleForPower()
    pub fn is_module_for_power(&self, template: &SpecialPowerTemplate) -> bool {
        self.template.id == template.id
    }

    /// Check if the power is ready
    /// Reference: C++ SpecialPowerModule::isReady()
    pub fn is_ready(&self, current_frame: u32) -> bool {
        self.paused_count == 0 && current_frame >= self.available_on_frame
    }

    /// Get the percentage ready (0.0 to 1.0)
    /// Reference: C++ SpecialPowerModule::getPercentReady()
    pub fn get_percent_ready(&self, current_frame: u32) -> f32 {
        // Don't consider it ready if paused
        if self.paused_count > 0 && self.paused_percent == 1.0 {
            return 0.99999;
        }

        // Easy case - is ready
        if self.is_ready(current_frame) {
            return 1.0;
        }

        if self.paused_count > 0 {
            return self.paused_percent;
        }

        // Sanity check
        if self.template.reload_time == 0 {
            return 0.0;
        }

        // Calculate the percent
        let ready_frame = self.available_on_frame;
        if ready_frame <= current_frame {
            return 1.0;
        }

        let percent =
            1.0 - ((ready_frame - current_frame) as f32 / self.template.reload_time as f32);
        percent.max(0.0).min(1.0)
    }

    /// Get the ready frame
    /// Reference: C++ SpecialPowerModule::getReadyFrame()
    pub fn get_ready_frame(&self) -> u32 {
        self.available_on_frame
    }

    /// Set the ready frame
    /// Reference: C++ SpecialPowerModule::setReadyFrame()
    pub fn set_ready_frame(&mut self, frame: u32, current_frame: u32) {
        self.available_on_frame = frame;
        // Update paused frame if changed
        self.paused_on_frame = current_frame;
    }

    /// Start power recharge
    /// Reference: C++ SpecialPowerModule::startPowerRecharge()
    pub fn start_power_recharge(&mut self, current_frame: u32) {
        // Set the frame we will be 100% available on
        self.available_on_frame = current_frame + self.template.reload_time;
    }

    /// Pause or unpause the countdown
    /// Reference: C++ SpecialPowerModule::pauseCountdown()
    pub fn pause_countdown(&mut self, pause: bool, current_frame: u32) {
        if pause {
            if self.paused_count == 0 {
                // First pause - save current state
                self.paused_on_frame = current_frame;
                self.paused_percent = self.get_percent_ready(current_frame);
            }
            self.paused_count += 1;
        } else {
            self.paused_count -= 1;
            if self.paused_count == 0 {
                // Last unpause - restore state
                let elapsed = current_frame - self.paused_on_frame;
                self.available_on_frame += elapsed;
            }
        }
    }

    /// Check if this is a script-only power
    /// Reference: C++ SpecialPowerModule::isScriptOnly()
    pub fn is_script_only(&self) -> bool {
        self.scripted_special_power_only
    }

    /// Get the power name
    /// Reference: C++ SpecialPowerModule::getPowerName()
    pub fn get_power_name(&self) -> &str {
        &self.template.name
    }

    /// Get the template
    pub fn get_template(&self) -> &SpecialPowerTemplate {
        &self.template
    }
}

/// Player power state - tracks power availability for a player
/// Reference: C++ Player class special power methods
#[derive(Debug, Clone)]
pub struct PlayerPowerState {
    /// Shared power ready frames - for powers with shared_n_sync=true
    shared_power_frames: HashMap<u32, u32>,
}

impl PlayerPowerState {
    pub fn new() -> Self {
        Self {
            shared_power_frames: HashMap::new(),
        }
    }

    /// Get or start the ready frame for a shared power
    /// Reference: C++ Player::getOrStartSpecialPowerReadyFrame()
    pub fn get_or_start_special_power_ready_frame(
        &mut self,
        template: &SpecialPowerTemplate,
        current_frame: u32,
    ) -> u32 {
        *self
            .shared_power_frames
            .entry(template.id)
            .or_insert_with(|| current_frame + template.reload_time)
    }

    /// Reset or start the ready frame for a shared power
    /// Reference: C++ Player::resetOrStartSpecialPowerReadyFrame()
    pub fn reset_or_start_special_power_ready_frame(
        &mut self,
        template: &SpecialPowerTemplate,
        current_frame: u32,
    ) {
        self.shared_power_frames
            .insert(template.id, current_frame + template.reload_time);
    }

    /// Express the ready frame for a shared power
    /// Reference: C++ Player::expressSpecialPowerReadyFrame()
    pub fn express_special_power_ready_frame(
        &mut self,
        template: &SpecialPowerTemplate,
        frame: u32,
    ) {
        self.shared_power_frames.insert(template.id, frame);
    }
}

impl Default for PlayerPowerState {
    fn default() -> Self {
        Self::new()
    }
}

/// Special power execution parameters
#[derive(Debug, Clone)]
pub struct SpecialPowerExecution {
    pub power_id: u32,
    pub target_position: Option<(f32, f32, f32)>,
    pub target_object_id: Option<u32>,
    pub angle: f32,
    pub command_options: u32,
}

impl SpecialPowerExecution {
    pub fn new(power_id: u32) -> Self {
        Self {
            power_id,
            target_position: None,
            target_object_id: None,
            angle: 0.0,
            command_options: 0,
        }
    }

    pub fn with_location(mut self, x: f32, y: f32, z: f32) -> Self {
        self.target_position = Some((x, y, z));
        self
    }

    pub fn with_object(mut self, object_id: u32) -> Self {
        self.target_object_id = Some(object_id);
        self
    }

    pub fn with_angle(mut self, angle: f32) -> Self {
        self.angle = angle;
        self
    }

    pub fn with_options(mut self, options: u32) -> Self {
        self.command_options = options;
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::ascii_string::AsciiString;
    use crate::common::ini::ini_science::{ScienceInfo, ScienceType, get_science_store_mut};

    #[test]
    fn test_special_power_template_creation() {
        let template = SpecialPowerTemplate::new("TestPower".to_string(), 1);
        assert_eq!(template.get_name(), "TestPower");
        assert_eq!(template.get_id(), 1);
        assert_eq!(template.get_special_power_type(), SpecialPowerType::Invalid);
        assert!(!template.has_public_timer());
        assert!(!template.is_shared_n_sync());
        // Default detection time is 300 frames (10 seconds at 30 FPS)
        assert_eq!(
            template.get_detection_time(),
            DEFAULT_DEFECTION_DETECTION_PROTECTION_TIME_LIMIT
        );
        // Default academy classification is ACT_NONE.
        assert_eq!(
            template.get_academy_classification_type(),
            AcademyClassificationType::None
        );
        // Default required science is SCIENCE_INVALID
        assert_eq!(template.get_required_science(), SCIENCE_INVALID);
    }

    #[test]
    fn test_special_power_store() {
        let mut store = SpecialPowerStore::new();

        let template = SpecialPowerTemplate::new("TestPower".to_string(), 1);
        store.add_template(template);

        assert_eq!(store.get_num_special_powers(), 1);

        let found = store.find_template("TestPower");
        assert!(found.is_some());
        assert_eq!(found.unwrap().get_id(), 1);

        let found_by_id = store.find_template_by_id(1);
        assert!(found_by_id.is_some());
        assert_eq!(found_by_id.unwrap().get_name(), "TestPower");
    }

    #[test]
    fn test_can_use_special_power() {
        // Mock object that implements SpecialPowerObject
        struct MockObject {
            disabled: bool,
            has_module: bool,
        }
        impl SpecialPowerObject for MockObject {
            fn is_disabled(&self) -> bool {
                self.disabled
            }
            fn get_controlling_player_index(&self) -> Option<i32> {
                Some(0)
            }
            fn has_special_power_module(&self, _template: &SpecialPowerTemplate) -> bool {
                self.has_module
            }
        }

        // Mock player that implements SpecialPowerPlayer
        struct MockPlayer {
            sciences: Vec<i32>,
        }
        impl SpecialPowerPlayer for MockPlayer {
            fn has_science(&self, science: i32) -> bool {
                self.sciences.contains(&science)
            }
        }

        let store = SpecialPowerStore::new();
        let template = SpecialPowerTemplate::new("TestPower".to_string(), 1);

        // Object with module, no science required
        let obj = MockObject {
            disabled: false,
            has_module: true,
        };
        assert!(store.can_use_special_power(&obj, None, &template));

        // Object without module
        let obj_no_module = MockObject {
            disabled: false,
            has_module: false,
        };
        assert!(!store.can_use_special_power(&obj_no_module, None, &template));

        // Disabled object
        let obj_disabled = MockObject {
            disabled: true,
            has_module: true,
        };
        // Note: can_use_special_power doesn't check is_disabled in C++ (that's done by callers)
        // So this should still return true since the module exists
        assert!(store.can_use_special_power(&obj_disabled, None, &template));

        // With required science - player doesn't have it
        let mut template_with_science = SpecialPowerTemplate::new("SciencePower".to_string(), 2);
        template_with_science.required_science = 100; // Some science ID
        let player_no_science = MockPlayer { sciences: vec![] };
        assert!(!store.can_use_special_power(
            &obj,
            Some(&player_no_science),
            &template_with_science
        ));

        // With required science - player has it
        let player_with_science = MockPlayer {
            sciences: vec![100],
        };
        assert!(store.can_use_special_power(
            &obj,
            Some(&player_with_science),
            &template_with_science
        ));
    }

    #[test]
    fn test_parse_special_power_definition() {
        let mut store = SpecialPowerStore::new();
        let mut props = HashMap::new();
        props.insert("ReloadTime".to_string(), "5000".to_string());
        props.insert("PublicTimer".to_string(), "Yes".to_string());
        props.insert("Enum".to_string(), "SPECIAL_DAISY_CUTTER".to_string());
        props.insert("AcademyClassify".to_string(), "ACT_SUPERPOWER".to_string());
        props.insert("ViewObjectRange".to_string(), "225.5".to_string());
        props.insert("RadiusCursorRadius".to_string(), "80.0".to_string());

        let result = store.parse_special_power_definition("TestPower", &props);
        assert!(result.is_ok());

        let template = store
            .find_template("TestPower")
            .expect("Template should exist");
        assert_eq!(template.reload_time, 150); // 5.0s * 30 fps
        assert!(template.public_timer);
        assert_eq!(template.power_type, SpecialPowerType::DaisyCutter);
        assert_eq!(
            template.academy_classification_type,
            AcademyClassificationType::Superpower
        );
        assert_eq!(template.view_object_range, 225.5);
        assert_eq!(template.radius_cursor_radius, 80.0);
    }

    #[test]
    fn special_power_required_science_uses_science_store_id() {
        let science_name = "SCIENCE_SpecialPowerParseTest";
        let science_type = ScienceType(0x5A17);
        {
            let mut science_store = get_science_store_mut();
            science_store
                .add_science(
                    AsciiString::from(science_name),
                    ScienceInfo::new(science_type),
                )
                .unwrap();
        }

        let mut store = SpecialPowerStore::new();
        let mut props = HashMap::new();
        props.insert("RequiredScience".to_string(), science_name.to_string());

        store
            .parse_special_power_definition("ScienceBackedPower", &props)
            .unwrap();

        let template = store.find_template("ScienceBackedPower").unwrap();
        assert_eq!(template.required_science, science_type.0);
    }

    #[test]
    fn special_power_required_science_rejects_unknown_names() {
        let mut store = SpecialPowerStore::new();
        let mut props = HashMap::new();
        props.insert(
            "RequiredScience".to_string(),
            "SCIENCE_MissingSpecialPowerParseTest".to_string(),
        );

        let result = store.parse_special_power_definition("BadSciencePower", &props);

        assert!(result.is_err());
        assert!(store.find_template("BadSciencePower").is_none());
    }

    #[test]
    fn special_power_bool_fields_reject_non_cpp_tokens() {
        let mut store = SpecialPowerStore::new();
        let mut props = HashMap::new();
        props.insert("PublicTimer".to_string(), "true".to_string());

        let result = store.parse_special_power_definition("BadBoolPower", &props);

        assert!(result.is_err());
        assert!(store.find_template("BadBoolPower").is_none());
    }

    #[test]
    fn special_power_enum_field_rejects_unknown_tokens() {
        let mut store = SpecialPowerStore::new();
        let mut props = HashMap::new();
        props.insert("Enum".to_string(), "SPECIAL_NOT_A_POWER".to_string());

        let result = store.parse_special_power_definition("BadEnumPower", &props);

        assert!(result.is_err());
        assert!(store.find_template("BadEnumPower").is_none());
    }

    #[test]
    fn special_power_rejects_fields_outside_cpp_parse_table() {
        let mut store = SpecialPowerStore::new();
        let mut props = HashMap::new();
        props.insert("Enum".to_string(), "SPECIAL_DAISY_CUTTER".to_string());
        props.insert("RechargeTime".to_string(), "5000".to_string());

        let result = store.parse_special_power_definition("UnknownFieldPower", &props);

        assert!(result.is_err());
        assert!(store.find_template("UnknownFieldPower").is_none());
    }

    #[test]
    fn special_power_create_overrides_updates_existing_template() {
        let mut store = SpecialPowerStore::new();
        let mut props = HashMap::new();
        props.insert("Enum".to_string(), "SPECIAL_DAISY_CUTTER".to_string());

        store
            .parse_special_power_definition("OverridePower", &props)
            .unwrap();

        let id = store.find_template("OverridePower").unwrap().id;
        let mut override_props = HashMap::new();
        override_props.insert("Enum".to_string(), "SPECIAL_SCUD_STORM".to_string());
        override_props.insert("PublicTimer".to_string(), "Yes".to_string());

        store
            .parse_special_power_definition_with_load_type(
                "OverridePower",
                &override_props,
                INILoadType::CreateOverrides,
            )
            .unwrap();

        let template = store.find_template("OverridePower").unwrap();
        assert_eq!(template.id, id);
        assert_eq!(template.power_type, SpecialPowerType::ScudStorm);
        assert!(template.public_timer);
        assert_eq!(store.get_num_special_powers(), 1);
    }

    #[test]
    fn special_power_academy_field_uses_cpp_index_list_tokens() {
        let mut store = SpecialPowerStore::new();
        let mut props = HashMap::new();
        props.insert("AcademyClassify".to_string(), "ACT_SUPERPOWER".to_string());

        store
            .parse_special_power_definition("AcademyPower", &props)
            .unwrap();

        assert_eq!(
            store
                .find_template("AcademyPower")
                .unwrap()
                .academy_classification_type,
            AcademyClassificationType::Superpower
        );

        let mut bad_props = HashMap::new();
        bad_props.insert("AcademyClassify".to_string(), "SUPERWEAPON".to_string());

        let result = store.parse_special_power_definition("BadAcademyPower", &bad_props);

        assert!(result.is_err());
        assert!(store.find_template("BadAcademyPower").is_none());
    }

    #[test]
    fn test_academy_classification_type() {
        assert_eq!(
            AcademyClassificationType::from_str("TACTICAL"),
            AcademyClassificationType::None
        );
        assert_eq!(
            AcademyClassificationType::from_str("strategic"),
            AcademyClassificationType::None
        );
        assert_eq!(
            AcademyClassificationType::from_str("SUPERWEAPON"),
            AcademyClassificationType::Superpower
        );
        assert_eq!(
            AcademyClassificationType::from_str("SUPERPOWER"),
            AcademyClassificationType::Superpower
        );
        assert_eq!(
            AcademyClassificationType::from_str("defensive"),
            AcademyClassificationType::None
        );
        assert_eq!(
            AcademyClassificationType::from_str("economic"),
            AcademyClassificationType::None
        );
        assert_eq!(
            AcademyClassificationType::from_str("unknown"),
            AcademyClassificationType::None
        );
    }

    #[test]
    fn test_special_power_type_from_str() {
        use std::str::FromStr;
        assert_eq!(
            SpecialPowerType::from_str("SPECIAL_DAISY_CUTTER").unwrap(),
            SpecialPowerType::DaisyCutter
        );
        assert_eq!(
            SpecialPowerType::from_str("SPECIAL_CLUSTER_MINES").unwrap(),
            SpecialPowerType::ClusterMines
        );
        assert_eq!(
            SpecialPowerType::from_str("SPECIAL_NEUTRON_MISSILE").unwrap(),
            SpecialPowerType::NeutronMissile
        );
        assert_eq!(
            SpecialPowerType::from_str("SPECIAL_SCUD_STORM").unwrap(),
            SpecialPowerType::ScudStorm
        );
        assert_eq!(
            SpecialPowerType::from_str("SPECIAL_TANKHUNTER_TNT_ATTACK").unwrap(),
            SpecialPowerType::TankHunterTntAttack
        );
        assert_eq!(
            SpecialPowerType::from_str("NUKE_SPECIAL_CLUSTER_MINES").unwrap(),
            SpecialPowerType::NukeClusterMines
        );
        assert!(SpecialPowerType::from_str("INVALID_TYPE").is_err());
    }

    #[test]
    fn test_special_power_module_ready_state() {
        let mut template = SpecialPowerTemplate::new("TestPower".to_string(), 1);
        template.reload_time = 100; // 100 frames

        let mut module = SpecialPowerModule::new(template);

        // Start recharge at frame 0
        module.start_power_recharge(0);

        // At frame 0, should not be ready
        assert!(!module.is_ready(0));
        assert_eq!(module.get_percent_ready(0), 0.0);

        // At frame 50, should be 50% ready
        assert!(!module.is_ready(50));
        assert!((module.get_percent_ready(50) - 0.5).abs() < 0.01);

        // At frame 100, should be ready
        assert!(module.is_ready(100));
        assert_eq!(module.get_percent_ready(100), 1.0);

        // After frame 100, should still be ready
        assert!(module.is_ready(150));
        assert_eq!(module.get_percent_ready(150), 1.0);
    }

    #[test]
    fn test_special_power_module_pause() {
        let mut template = SpecialPowerTemplate::new("TestPower".to_string(), 1);
        template.reload_time = 100;

        let mut module = SpecialPowerModule::new(template);
        module.start_power_recharge(0);

        // Pause at frame 50 (50% ready)
        module.pause_countdown(true, 50);
        assert!(!module.is_ready(50));

        // At frame 100, still paused so not ready
        assert!(!module.is_ready(100));

        // Unpause at frame 100
        module.pause_countdown(false, 100);

        // Should now be ready at frame 150 (50 frames paused + 100 original)
        assert!(!module.is_ready(100));
        assert!(module.is_ready(150));
    }

    #[test]
    fn test_player_power_state_shared_powers() {
        let mut state = PlayerPowerState::new();

        let mut template = SpecialPowerTemplate::new("SharedPower".to_string(), 1);
        template.reload_time = 100;
        template.shared_n_sync = true;

        // First call should start the timer
        let ready_frame = state.get_or_start_special_power_ready_frame(&template, 0);
        assert_eq!(ready_frame, 100);

        // Second call should return the same frame
        let ready_frame2 = state.get_or_start_special_power_ready_frame(&template, 50);
        assert_eq!(ready_frame2, 100);

        // Reset should update the frame
        state.reset_or_start_special_power_ready_frame(&template, 50);
        let ready_frame3 = state.get_or_start_special_power_ready_frame(&template, 60);
        assert_eq!(ready_frame3, 150);
    }

    #[test]
    fn test_special_power_execution() {
        let exec = SpecialPowerExecution::new(1)
            .with_location(100.0, 200.0, 0.0)
            .with_angle(45.0)
            .with_options(0x1);

        assert_eq!(exec.power_id, 1);
        assert_eq!(exec.target_position, Some((100.0, 200.0, 0.0)));
        assert_eq!(exec.angle, 45.0);
        assert_eq!(exec.command_options, 0x1);
    }

    #[test]
    fn test_multiple_pause_unpause() {
        let mut template = SpecialPowerTemplate::new("TestPower".to_string(), 1);
        template.reload_time = 100;

        let mut module = SpecialPowerModule::new(template);
        module.start_power_recharge(0);

        // Multiple pauses
        module.pause_countdown(true, 50);
        module.pause_countdown(true, 50);
        assert!(!module.is_ready(100));

        // First unpause - still paused
        module.pause_countdown(false, 100);
        assert!(!module.is_ready(100));

        // Second unpause - now unpaused
        module.pause_countdown(false, 100);
        assert!(module.is_ready(150));
    }

    #[test]
    fn test_parse_duration_frames() {
        assert_eq!(
            SpecialPowerStore::parse_duration_frames("1500").unwrap(),
            45
        );
        assert_eq!(
            SpecialPowerStore::parse_duration_frames("5000").unwrap(),
            150
        );
        assert_eq!(SpecialPowerStore::parse_duration_frames("1").unwrap(), 1);
        assert_eq!(SpecialPowerStore::parse_duration_frames("34").unwrap(), 2);
        assert!(SpecialPowerStore::parse_duration_frames("1.5s").is_err());
        assert!(SpecialPowerStore::parse_duration_frames("-100").is_err());
    }

    #[test]
    fn special_power_invalid_duration_rejects_template() {
        let mut store = SpecialPowerStore::new();
        let mut props = HashMap::new();
        props.insert("ReloadTime".to_string(), "5.0s".to_string());

        let result = store.parse_special_power_definition("BadDurationPower", &props);

        assert!(result.is_err());
        assert!(store.find_template("BadDurationPower").is_none());
    }

    #[test]
    fn special_power_invalid_real_fields_reject_template() {
        let mut store = SpecialPowerStore::new();
        let mut props = HashMap::new();
        props.insert("ViewObjectRange".to_string(), "nearby".to_string());

        let result = store.parse_special_power_definition("BadRangePower", &props);

        assert!(result.is_err());
        assert!(store.find_template("BadRangePower").is_none());

        let mut radius_props = HashMap::new();
        radius_props.insert("RadiusCursorRadius".to_string(), "wide".to_string());

        let result = store.parse_special_power_definition("BadRadiusPower", &radius_props);

        assert!(result.is_err());
        assert!(store.find_template("BadRadiusPower").is_none());
    }

    #[test]
    fn test_parse_bool() {
        assert!(SpecialPowerStore::parse_bool("Yes").unwrap());
        assert!(SpecialPowerStore::parse_bool("yes").unwrap());
        assert!(!SpecialPowerStore::parse_bool("No").unwrap());
        assert!(!SpecialPowerStore::parse_bool("no").unwrap());
        assert!(SpecialPowerStore::parse_bool("TRUE").is_err());
        assert!(SpecialPowerStore::parse_bool("true").is_err());
        assert!(SpecialPowerStore::parse_bool("1").is_err());
        assert!(SpecialPowerStore::parse_bool("0").is_err());
        assert!(SpecialPowerStore::parse_bool("false").is_err());
    }
}
