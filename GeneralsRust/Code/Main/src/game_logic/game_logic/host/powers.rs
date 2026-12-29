/// Special powers that place troops, leaflets and tunnel entrances.
pub(crate) struct PowerDeployments {
    /// Host America Paradrop / Airborne.
    /// Queues on DoSpecialPower and spawns infantry after approach delay — fail-closed vs full OCL plane.
    pub(crate) host_paradrops: crate::game_logic::host_paradrop::HostParadropRegistry,
    /// Host GLA Rebel Ambush.
    /// C++ OCLSpecialPower::doSpecialPowerAtLocation creates on the fire frame.
    /// Science UpgradeOCL selects Ambush1/2/3 and Chem/Demo/Slth rebel templates.
    pub(super) host_ambushes: crate::game_logic::host_ambush::HostAmbushRegistry,
    /// Host USA Leaflet Drop.
    /// Queues on DoSpecialPower; after Delay disables enemy infantry/vehicles
    /// (DISABLED_EMP residual) — fail-closed vs full OCL B52 / LeafletContainer path.
    pub(crate) host_leaflet_drops: crate::game_logic::host_leaflet_drop::HostLeafletDropRegistry,
    /// Host GLA Sneak Attack.
    /// Queues on DoSpecialPower; after Lifetime delay spawns tunnel structure +
    /// residual shockwave damage — fail-closed vs full OCL Start animation / TunnelContain.
    pub(crate) host_sneak_attacks: generals_sim::sneak_attack::HostSneakAttackRegistry,
}

impl PowerDeployments {
    pub(super) fn clear_reinforcements(&mut self) {
        self.host_paradrops.clear();
        self.host_ambushes.clear();
    }

    pub(super) fn clear_leaflets_and_tunnels(&mut self) {
        self.host_leaflet_drops.clear();
        self.host_sneak_attacks.clear();
    }
}

/// Pending casts, active power effects and completion callbacks.
pub(crate) struct TacticalPowers {
    /// Host China EMP Pulse (DISABLED_EMP on vehicles/structures).
    /// Fail-closed: not full OCL EMPPulseBomb / EMPPulseEffectSpheroid drawable path.
    pub(super) emp_pulses: crate::game_logic::host_emp_pulse::HostEmpPulseRegistry,
    /// Host BaikonurLaunchPower (door open + detonation multi-blast).
    pub(super) baikonur_launches:
        crate::game_logic::host_baikonur_launch::HostBaikonurLaunchRegistry,
    /// Host DefectorSpecialPower.
    pub(super) defector_special:
        crate::game_logic::host_defector_special_power::HostDefectorSpecialPowerRegistry,
    /// Host China Frenzy ("Rage") residual — temporary ally attack buff in radius.
    /// Frenzy_InvisibleMarker + DeletionUpdate residual closed; fail-closed vs FrenzyCloud GPU.
    pub(super) frenzies: crate::game_logic::host_frenzy::HostFrenzyRegistry,
    /// Host USA Strategy Center battle-plan (Bombardment / HoldTheLine / S&D).
    /// Fail-closed: not full BattlePlanUpdate pack/unpack / paralyze / turret matrix.
    pub(super) battle_plans: crate::game_logic::host_strategy_center::HostBattlePlanRegistry,
    /// Host Emergency Repair residual — SingleBurst ally vehicle heal in radius.
    /// Fail-closed: not full OCL RepairVehicles invisible marker / RepairCloud path.
    pub(super) emergency_repairs:
        crate::game_logic::host_emergency_repair::HostEmergencyRepairRegistry,
    /// Host Cleanup Area residual — clear toxin/radiation fields + mines at location.
    /// Fail-closed: not full CleanupHazardUpdate projectile stream / scan loop.
    pub(crate) cleanup_areas: crate::game_logic::host_cleanup_area::HostCleanupAreaRegistry,
    /// Host GLA GPS Scrambler residual — GrantStealth ally vehicles/infantry in radius.
    /// Fail-closed: not full OCL GPSScrambler_InvisibleMarker grow-radius pulse path.
    pub(crate) gps_scramblers: crate::game_logic::host_gps_scrambler::HostGpsScramblerRegistry,
    /// Host Bunker Buster (Stealth Fighter + Upgrade_AmericaBunkerBusters).
    /// DetonationFX on the bunker + CrashThroughBunkerFX while MISSILE_KILLING_SELF.
    /// Fail-closed: not full seismic sim path.
    pub(super) bunker_buster: crate::game_logic::host_bunker_buster::HostBunkerBusterRegistry,
    pub(super) pending_special_abilities: HashMap<ObjectId, PendingSpecialAbility>,
    /// C++ SpecialPowerCompletionDie + PowerPlantUpdate residual log.
    pub(crate) special_power_completion_log:
        crate::game_logic::host_special_power_completion_die::HostSpecialPowerCompletionLog,
}

impl TacticalPowers {
    pub(super) fn reset_offensive_powers(&mut self) {
        self.emp_pulses.clear();
        self.baikonur_launches =
            crate::game_logic::host_baikonur_launch::HostBaikonurLaunchRegistry::new();
        self.defector_special =
            crate::game_logic::host_defector_special_power::HostDefectorSpecialPowerRegistry::new();
    }

    pub(super) fn clear_area_effects(&mut self) {
        self.frenzies.clear();
        self.cleanup_areas.clear();
        self.bunker_buster.clear();
    }
}

/// Radar, satellites and intelligence granted to the participating players.
pub(crate) struct Reconnaissance {
    /// Host RadarScan / RadarVanScan FOW temporary-reveal.
    /// RadarVanPing object residual closed; fail-closed vs grid decal GPU path.
    pub(crate) radar_scans: crate::game_logic::host_radar_scan::HostRadarScanRegistry,
    pub(crate) spy_satellites: crate::game_logic::host_spy_satellite::HostSpySatelliteRegistry,
    /// Draw handles are local to this world and are never transferred by a save.
    #[cfg(feature = "game_client")]
    pub(crate) spy_grid_decals: crate::game_logic::host_spy_satellite::SpyGridRoster,
    pub(crate) spy_drones: crate::game_logic::host_spy_drone::HostSpyDroneRegistry,
    /// Host CIA Intelligence / SpyVision (setUnitsVisionSpied).
    /// Fail-closed: not full SpyVisionUpdate module / kindof filter / sabotage path.
    pub(super) cia_intelligence:
        crate::game_logic::host_cia_intelligence::HostCiaIntelligenceRegistry,
    /// Host CommandCenter / RadarVan radar-online (Player::hasRadar).
    /// Fail-closed: not full RadarUpgrade/RadarUpdate grant matrix / power-disable proof.
    pub(crate) host_radar: crate::game_logic::host_radar::HostRadarRegistry,
}

impl Reconnaissance {
    pub(super) fn clear_scans(&mut self) {
        self.radar_scans.clear();
        self.spy_satellites.clear();
        #[cfg(feature = "game_client")]
        {
            self.spy_grid_decals = Default::default();
        }
        self.spy_drones.clear();
    }
}
