//! Authored enum and mask from C++ SpecialPowerType.h.

use bitflags::bitflags;
pub use game_engine::common::rts::special_power::SpecialPowerType;

bitflags! {
    /// Special power mask type for bit flag operations
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    pub struct SpecialPowerMask: u128 {
        const DAISY_CUTTER = 1 << 1;
        const PARADROP_AMERICA = 1 << 2;
        const CARPET_BOMB = 1 << 3;
        const CLUSTER_MINES = 1 << 4;
        const EMP_PULSE = 1 << 5;
        const NAPALM_STRIKE = 1 << 6;
        const CASH_HACK = 1 << 7;
        const NEUTRON_MISSILE = 1 << 8;
        const SPY_SATELLITE = 1 << 9;
        const DEFECTOR = 1 << 10;
        const TERROR_CELL = 1 << 11;
        const AMBUSH = 1 << 12;
        const BLACK_MARKET_NUKE = 1 << 13;
        const ANTHRAX_BOMB = 1 << 14;
        const SCUD_STORM = 1 << 15;
        const DEMORALIZE = 1 << 16;
        const CRATE_DROP = 1 << 17;
        const A10_THUNDERBOLT_STRIKE = 1 << 18;
        const DETONATE_DIRTY_NUKE = 1 << 19;
        const ARTILLERY_BARRAGE = 1 << 20;
        const MISSILE_DEFENDER_LASER_GUIDED_MISSILES = 1 << 21;
        const REMOTE_CHARGES = 1 << 22;
        const TIMED_CHARGES = 1 << 23;
        const HELIX_NAPALM_BOMB = 1 << 24;
        const HACKER_DISABLE_BUILDING = 1 << 25;
        const TANKHUNTER_TNT_ATTACK = 1 << 26;
        const BLACKLOTUS_CAPTURE_BUILDING = 1 << 27;
        const BLACKLOTUS_DISABLE_VEHICLE_HACK = 1 << 28;
        const BLACKLOTUS_STEAL_CASH_HACK = 1 << 29;
        const INFANTRY_CAPTURE_BUILDING = 1 << 30;
        const RADAR_VAN_SCAN = 1 << 31;
        const SPY_DRONE = 1 << 32;
        const DISGUISE_AS_VEHICLE = 1 << 33;
        const BOOBY_TRAP = 1 << 34;
        const REPAIR_VEHICLES = 1 << 35;
        const PARTICLE_UPLINK_CANNON = 1 << 36;
        const CASH_BOUNTY = 1 << 37;
        const CHANGE_BATTLE_PLANS = 1 << 38;
        const CIA_INTELLIGENCE = 1 << 39;
        const CLEANUP_AREA = 1 << 40;
        const LAUNCH_BAIKONUR_ROCKET = 1 << 41;
        const SPECTRE_GUNSHIP = 1 << 42;
        const GPS_SCRAMBLER = 1 << 43;
        const FRENZY = 1 << 44;
        const SNEAK_ATTACK = 1 << 45;
        const CHINA_CARPET_BOMB = 1 << 46;
        const EARLY_CHINA_CARPET_BOMB = 1 << 47;
        const LEAFLET_DROP = 1 << 48;
        const EARLY_LEAFLET_DROP = 1 << 49;
        const EARLY_FRENZY = 1 << 50;
        const COMMUNICATIONS_DOWNLOAD = 1 << 51;
        const EARLY_REPAIR_VEHICLES = 1 << 52;
        const TANK_PARADROP = 1 << 53;
        const SUPW_PARTICLE_UPLINK_CANNON = 1 << 54;
        const AIRF_DAISY_CUTTER = 1 << 55;
        const NUKE_CLUSTER_MINES = 1 << 56;
        const NUKE_NEUTRON_MISSILE = 1 << 57;
        const AIRF_A10_THUNDERBOLT_STRIKE = 1 << 58;
        const AIRF_SPECTRE_GUNSHIP = 1 << 59;
        const INFA_PARADROP_AMERICA = 1 << 60;
        const SLTH_GPS_SCRAMBLER = 1 << 61;
        const AIRF_CARPET_BOMB = 1 << 62;
        const SUPR_CRUISE_MISSILE = 1 << 63;
        const LAZR_PARTICLE_UPLINK_CANNON = 1 << 64;
        const SUPW_NEUTRON_MISSILE = 1 << 65;
        const BATTLESHIP_BOMBARDMENT = 1 << 66;
    }
}

impl Default for SpecialPowerMask {
    fn default() -> Self {
        SpecialPowerMask::empty()
    }
}

impl SpecialPowerMask {
    const fn flag_for(power_type: SpecialPowerType) -> Option<Self> {
        match power_type {
            SpecialPowerType::Invalid | SpecialPowerType::Count => None,
            SpecialPowerType::DaisyCutter => Some(SpecialPowerMask::DAISY_CUTTER),
            SpecialPowerType::ParadropAmerica => Some(SpecialPowerMask::PARADROP_AMERICA),
            SpecialPowerType::CarpetBomb => Some(SpecialPowerMask::CARPET_BOMB),
            SpecialPowerType::ClusterMines => Some(SpecialPowerMask::CLUSTER_MINES),
            SpecialPowerType::EmpPulse => Some(SpecialPowerMask::EMP_PULSE),
            SpecialPowerType::NapalmStrike => Some(SpecialPowerMask::NAPALM_STRIKE),
            SpecialPowerType::CashHack => Some(SpecialPowerMask::CASH_HACK),
            SpecialPowerType::NeutronMissile => Some(SpecialPowerMask::NEUTRON_MISSILE),
            SpecialPowerType::SpySatellite => Some(SpecialPowerMask::SPY_SATELLITE),
            SpecialPowerType::Defector => Some(SpecialPowerMask::DEFECTOR),
            SpecialPowerType::TerrorCell => Some(SpecialPowerMask::TERROR_CELL),
            SpecialPowerType::Ambush => Some(SpecialPowerMask::AMBUSH),
            SpecialPowerType::BlackMarketNuke => Some(SpecialPowerMask::BLACK_MARKET_NUKE),
            SpecialPowerType::AnthraxBomb => Some(SpecialPowerMask::ANTHRAX_BOMB),
            SpecialPowerType::ScudStorm => Some(SpecialPowerMask::SCUD_STORM),
            SpecialPowerType::Demoralize => Some(SpecialPowerMask::DEMORALIZE),
            SpecialPowerType::CrateDrop => Some(SpecialPowerMask::CRATE_DROP),
            SpecialPowerType::A10ThunderboltStrike => {
                Some(SpecialPowerMask::A10_THUNDERBOLT_STRIKE)
            }
            SpecialPowerType::DetonateDirtyNuke => Some(SpecialPowerMask::DETONATE_DIRTY_NUKE),
            SpecialPowerType::ArtilleryBarrage => Some(SpecialPowerMask::ARTILLERY_BARRAGE),
            SpecialPowerType::MissileDefenderLaserGuidedMissiles => {
                Some(SpecialPowerMask::MISSILE_DEFENDER_LASER_GUIDED_MISSILES)
            }
            SpecialPowerType::RemoteCharges => Some(SpecialPowerMask::REMOTE_CHARGES),
            SpecialPowerType::TimedCharges => Some(SpecialPowerMask::TIMED_CHARGES),
            SpecialPowerType::HelixNapalmBomb => Some(SpecialPowerMask::HELIX_NAPALM_BOMB),
            SpecialPowerType::HackerDisableBuilding => {
                Some(SpecialPowerMask::HACKER_DISABLE_BUILDING)
            }
            SpecialPowerType::TankHunterTntAttack => Some(SpecialPowerMask::TANKHUNTER_TNT_ATTACK),
            SpecialPowerType::BlackLotusCaptureBuilding => {
                Some(SpecialPowerMask::BLACKLOTUS_CAPTURE_BUILDING)
            }
            SpecialPowerType::BlackLotusDisableVehicleHack => {
                Some(SpecialPowerMask::BLACKLOTUS_DISABLE_VEHICLE_HACK)
            }
            SpecialPowerType::BlackLotusStealCashHack => {
                Some(SpecialPowerMask::BLACKLOTUS_STEAL_CASH_HACK)
            }
            SpecialPowerType::InfantryCaptureBuilding => {
                Some(SpecialPowerMask::INFANTRY_CAPTURE_BUILDING)
            }
            SpecialPowerType::RadarVanScan => Some(SpecialPowerMask::RADAR_VAN_SCAN),
            SpecialPowerType::SpyDrone => Some(SpecialPowerMask::SPY_DRONE),
            SpecialPowerType::DisguiseAsVehicle => Some(SpecialPowerMask::DISGUISE_AS_VEHICLE),
            SpecialPowerType::BoobyTrap => Some(SpecialPowerMask::BOOBY_TRAP),
            SpecialPowerType::RepairVehicles => Some(SpecialPowerMask::REPAIR_VEHICLES),
            SpecialPowerType::ParticleUplinkCannon => {
                Some(SpecialPowerMask::PARTICLE_UPLINK_CANNON)
            }
            SpecialPowerType::CashBounty => Some(SpecialPowerMask::CASH_BOUNTY),
            SpecialPowerType::ChangeBattlePlans => Some(SpecialPowerMask::CHANGE_BATTLE_PLANS),
            SpecialPowerType::CiaIntelligence => Some(SpecialPowerMask::CIA_INTELLIGENCE),
            SpecialPowerType::CleanupArea => Some(SpecialPowerMask::CLEANUP_AREA),
            SpecialPowerType::LaunchBaikonurRocket => {
                Some(SpecialPowerMask::LAUNCH_BAIKONUR_ROCKET)
            }
            SpecialPowerType::SpectreGunship => Some(SpecialPowerMask::SPECTRE_GUNSHIP),
            SpecialPowerType::GpsScrambler => Some(SpecialPowerMask::GPS_SCRAMBLER),
            SpecialPowerType::Frenzy => Some(SpecialPowerMask::FRENZY),
            SpecialPowerType::SneakAttack => Some(SpecialPowerMask::SNEAK_ATTACK),
            SpecialPowerType::ChinaCarpetBomb => Some(SpecialPowerMask::CHINA_CARPET_BOMB),
            SpecialPowerType::EarlyChinaCarpetBomb => {
                Some(SpecialPowerMask::EARLY_CHINA_CARPET_BOMB)
            }
            SpecialPowerType::LeafletDrop => Some(SpecialPowerMask::LEAFLET_DROP),
            SpecialPowerType::EarlyLeafletDrop => Some(SpecialPowerMask::EARLY_LEAFLET_DROP),
            SpecialPowerType::EarlyFrenzy => Some(SpecialPowerMask::EARLY_FRENZY),
            SpecialPowerType::CommunicationsDownload => {
                Some(SpecialPowerMask::COMMUNICATIONS_DOWNLOAD)
            }
            SpecialPowerType::EarlyRepairVehicles => {
                Some(SpecialPowerMask::EARLY_REPAIR_VEHICLES)
            }
            SpecialPowerType::TankParadrop => Some(SpecialPowerMask::TANK_PARADROP),
            SpecialPowerType::SupwParticleUplinkCannon => {
                Some(SpecialPowerMask::SUPW_PARTICLE_UPLINK_CANNON)
            }
            SpecialPowerType::AirfDaisyCutter => Some(SpecialPowerMask::AIRF_DAISY_CUTTER),
            SpecialPowerType::NukeClusterMines => Some(SpecialPowerMask::NUKE_CLUSTER_MINES),
            SpecialPowerType::NukeNeutronMissile => Some(SpecialPowerMask::NUKE_NEUTRON_MISSILE),
            SpecialPowerType::AirfA10ThunderboltStrike => {
                Some(SpecialPowerMask::AIRF_A10_THUNDERBOLT_STRIKE)
            }
            SpecialPowerType::AirfSpectreGunship => Some(SpecialPowerMask::AIRF_SPECTRE_GUNSHIP),
            SpecialPowerType::InfaParadropAmerica => Some(SpecialPowerMask::INFA_PARADROP_AMERICA),
            SpecialPowerType::SlthGpsScrambler => Some(SpecialPowerMask::SLTH_GPS_SCRAMBLER),
            SpecialPowerType::AirfCarpetBomb => Some(SpecialPowerMask::AIRF_CARPET_BOMB),
            SpecialPowerType::SuprCruiseMissile => Some(SpecialPowerMask::SUPR_CRUISE_MISSILE),
            SpecialPowerType::LazrParticleUplinkCannon => {
                Some(SpecialPowerMask::LAZR_PARTICLE_UPLINK_CANNON)
            }
            SpecialPowerType::SupwNeutronMissile => Some(SpecialPowerMask::SUPW_NEUTRON_MISSILE),
            SpecialPowerType::BattleshipBombardment => {
                Some(SpecialPowerMask::BATTLESHIP_BOMBARDMENT)
            }
        }
    }

    /// Test if a specific special power type is set
    pub fn test_power(&self, power_type: SpecialPowerType) -> bool {
        match Self::flag_for(power_type) {
            Some(flag) => self.contains(flag),
            None => false,
        }
    }

    /// Set a specific special power type
    pub fn set_power(&mut self, power_type: SpecialPowerType, value: bool) {
        if let Some(flag) = Self::flag_for(power_type) {
            self.set(flag, value);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{SpecialPowerMask, SpecialPowerType};
    use bitflags::Flags;

    const ALL_VALID_POWERS: [SpecialPowerType; 66] = [
        SpecialPowerType::DaisyCutter,
        SpecialPowerType::ParadropAmerica,
        SpecialPowerType::CarpetBomb,
        SpecialPowerType::ClusterMines,
        SpecialPowerType::EmpPulse,
        SpecialPowerType::NapalmStrike,
        SpecialPowerType::CashHack,
        SpecialPowerType::NeutronMissile,
        SpecialPowerType::SpySatellite,
        SpecialPowerType::Defector,
        SpecialPowerType::TerrorCell,
        SpecialPowerType::Ambush,
        SpecialPowerType::BlackMarketNuke,
        SpecialPowerType::AnthraxBomb,
        SpecialPowerType::ScudStorm,
        SpecialPowerType::Demoralize,
        SpecialPowerType::CrateDrop,
        SpecialPowerType::A10ThunderboltStrike,
        SpecialPowerType::DetonateDirtyNuke,
        SpecialPowerType::ArtilleryBarrage,
        SpecialPowerType::MissileDefenderLaserGuidedMissiles,
        SpecialPowerType::RemoteCharges,
        SpecialPowerType::TimedCharges,
        SpecialPowerType::HelixNapalmBomb,
        SpecialPowerType::HackerDisableBuilding,
        SpecialPowerType::TankHunterTntAttack,
        SpecialPowerType::BlackLotusCaptureBuilding,
        SpecialPowerType::BlackLotusDisableVehicleHack,
        SpecialPowerType::BlackLotusStealCashHack,
        SpecialPowerType::InfantryCaptureBuilding,
        SpecialPowerType::RadarVanScan,
        SpecialPowerType::SpyDrone,
        SpecialPowerType::DisguiseAsVehicle,
        SpecialPowerType::BoobyTrap,
        SpecialPowerType::RepairVehicles,
        SpecialPowerType::ParticleUplinkCannon,
        SpecialPowerType::CashBounty,
        SpecialPowerType::ChangeBattlePlans,
        SpecialPowerType::CiaIntelligence,
        SpecialPowerType::CleanupArea,
        SpecialPowerType::LaunchBaikonurRocket,
        SpecialPowerType::SpectreGunship,
        SpecialPowerType::GpsScrambler,
        SpecialPowerType::Frenzy,
        SpecialPowerType::SneakAttack,
        SpecialPowerType::ChinaCarpetBomb,
        SpecialPowerType::EarlyChinaCarpetBomb,
        SpecialPowerType::LeafletDrop,
        SpecialPowerType::EarlyLeafletDrop,
        SpecialPowerType::EarlyFrenzy,
        SpecialPowerType::CommunicationsDownload,
        SpecialPowerType::EarlyRepairVehicles,
        SpecialPowerType::TankParadrop,
        SpecialPowerType::SupwParticleUplinkCannon,
        SpecialPowerType::AirfDaisyCutter,
        SpecialPowerType::NukeClusterMines,
        SpecialPowerType::NukeNeutronMissile,
        SpecialPowerType::AirfA10ThunderboltStrike,
        SpecialPowerType::AirfSpectreGunship,
        SpecialPowerType::InfaParadropAmerica,
        SpecialPowerType::SlthGpsScrambler,
        SpecialPowerType::AirfCarpetBomb,
        SpecialPowerType::SuprCruiseMissile,
        SpecialPowerType::LazrParticleUplinkCannon,
        SpecialPowerType::SupwNeutronMissile,
        SpecialPowerType::BattleshipBombardment,
    ];

    #[test]
    fn invalid_and_count_stay_unset_and_false() {
        let mut mask = SpecialPowerMask::default();
        assert!(mask.is_empty());
        assert!(!mask.test_power(SpecialPowerType::Invalid));
        assert!(!mask.test_power(SpecialPowerType::Count));

        mask.set_power(SpecialPowerType::Invalid, true);
        mask.set_power(SpecialPowerType::Count, true);
        assert!(mask.is_empty());
        assert_eq!(mask.bits(), 0);
        assert!(!mask.test_power(SpecialPowerType::Invalid));
        assert!(!mask.test_power(SpecialPowerType::Count));
    }

    #[test]
    fn all_valid_powers_round_trip_at_exact_discriminant_bit() {
        for (idx, &power) in ALL_VALID_POWERS.iter().enumerate() {
            assert_eq!(power as u32, (idx + 1) as u32);
            let expected_bits = 1u128 << (power as u32);

            let mut mask = SpecialPowerMask::default();
            assert!(!mask.test_power(power));

            mask.set_power(power, true);
            assert_eq!(mask.bits(), expected_bits);
            assert!(mask.test_power(power));
            assert!(!mask.test_power(SpecialPowerType::Invalid));
            assert!(!mask.test_power(SpecialPowerType::Count));
            for &other in &ALL_VALID_POWERS {
                assert_eq!(mask.test_power(other), other == power);
            }

            mask.set_power(power, false);
            assert!(!mask.test_power(power));
            assert!(mask.is_empty());
        }
    }

    #[test]
    fn previously_dropped_powers_round_trip_and_clear_independently() {
        let regression_powers = [
            SpecialPowerType::InfantryCaptureBuilding,
            SpecialPowerType::BlackLotusCaptureBuilding,
            SpecialPowerType::BlackLotusDisableVehicleHack,
            SpecialPowerType::BlackLotusStealCashHack,
            SpecialPowerType::HackerDisableBuilding,
            SpecialPowerType::ParticleUplinkCannon,
            SpecialPowerType::SupwParticleUplinkCannon,
            SpecialPowerType::LazrParticleUplinkCannon,
            SpecialPowerType::NukeNeutronMissile,
            SpecialPowerType::SupwNeutronMissile,
            SpecialPowerType::BattleshipBombardment,
        ];

        let mut mask = SpecialPowerMask::default();
        for &power in &ALL_VALID_POWERS {
            mask.set_power(power, true);
        }
        assert!(!mask.test_power(SpecialPowerType::Invalid));
        assert!(!mask.test_power(SpecialPowerType::Count));
        for &power in &ALL_VALID_POWERS {
            assert!(mask.test_power(power));
        }

        for &power in &regression_powers {
            mask.set_power(power, false);
            assert!(!mask.test_power(power));
        }
        for &power in &ALL_VALID_POWERS {
            let expected = !regression_powers.contains(&power);
            assert_eq!(mask.test_power(power), expected);
        }

        mask.clear();
        assert!(mask.is_empty());
        for &power in &ALL_VALID_POWERS {
            assert!(!mask.test_power(power));
        }
    }
}
