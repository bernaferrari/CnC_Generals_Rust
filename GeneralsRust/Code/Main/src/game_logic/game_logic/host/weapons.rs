/// Weapon discharge ordering, flight history and building hits.
pub(crate) struct Gunnery {
    /// Next unused sequence for an actual accepted WeaponSet discharge.
    ///
    /// This is logical-world state, not renderer cadence. Sequence zero stays
    /// reserved for an Object with no accepted discharge marker.
    pub(super) next_weapon_discharge_sequence: u64,
    /// Recent and pending rounds, also heard by bystanders.
    pub(crate) rounds: Vec<crate::game_logic::gunnery::Round>,
    /// Heavy shells in flight, saved in landing order with deadline, source and impact point.
    pub(in crate::game_logic) falling: Vec<(u32, ObjectId, Vec3)>,
    /// Recent muzzle and warhead energy, including blasts heard by bystanders.
    pub(crate) charges: Vec<crate::game_logic::gunnery::Charge>,
    /// Paths of rocket motors. Presentation only, never saved.
    pub(crate) wakes: Vec<crate::game_logic::gunnery::Flown>,
    /// Building hits used to determine whether a collapse ignites stored fuel.
    pub(crate) knocks: Vec<crate::game_logic::gunnery::Knock>,
    /// Recent collapses, including those that replace authored debris and survivors.
    pub(crate) falls: Vec<crate::game_logic::gunnery::Fall>,
    /// Host-only, presentation-facing accepted-discharge queue. It is not
    /// serialized: the durable Object marker + counter establish restore
    /// baselines, while pre-save transient cues must not replay after load.
    pub(super) weapon_discharge_log:
        crate::game_logic::host_weapon_discharge_log::HostWeaponDischargeLog,
}

impl Default for Gunnery {
    fn default() -> Self {
        Self {
            next_weapon_discharge_sequence: 1,
            rounds: Vec::new(),
            falling: Vec::new(),
            charges: Vec::new(),
            wakes: Vec::new(),
            knocks: Vec::new(),
            falls: Vec::new(),
            weapon_discharge_log:
                crate::game_logic::host_weapon_discharge_log::HostWeaponDischargeLog::default(),
        }
    }
}

impl Gunnery {
    pub(super) fn reset_discharges(&mut self) {
        self.next_weapon_discharge_sequence = 1;
        self.weapon_discharge_log.clear();
    }

    pub(super) fn clear_ballistics(&mut self) {
        self.rounds.clear();
        self.falling.clear();
        self.charges.clear();
        self.wakes.clear();
        self.knocks.clear();
        self.falls.clear();
    }
}

/// Weapon behavior modules for missile flight and area effects.
pub(in crate::game_logic) struct WarheadModules {
    /// C++ SpectreGunshipDeploymentUpdate residual counters.
    pub(super) spectre_gunship_deployment_reg:
        crate::game_logic::host_spectre_gunship_deployment::HostSpectreGunshipDeploymentRegistry,
    /// C++ SmartBombTargetHomingUpdate residual counters.
    pub(super) smart_bomb_target_homing_reg:
        crate::game_logic::host_smart_bomb_target_homing::HostSmartBombTargetHomingRegistry,
    /// C++ OCLSpecialPower residual counters.
    pub(super) ocl_special_power_reg:
        crate::game_logic::host_ocl_special_power::HostOclSpecialPowerRegistry,
    /// Dynamic debris LOD for this world’s parsed ObjectCreationList entries.
    pub(in crate::game_logic) debris_lod: generals_sim::debris::DebrisLodState,
    /// C++ OCL FireWeaponNugget + AttackNugget.
    pub(super) ocl_fire_weapon_attack_reg:
        crate::game_logic::host_ocl_fire_weapon_attack::HostOclFireWeaponAttackRegistry,
    /// C++ FuelAir gas SlowDeathBehavior.
    pub(super) fuel_air_gas_reg:
        crate::game_logic::host_fuel_air_gas_slow_death::HostFuelAirGasRegistry,
    /// C++ NeutronMissileUpdate residual counters.
    pub(super) neutron_missile_update_reg:
        crate::game_logic::host_neutron_missile_update::HostNeutronMissileUpdateRegistry,
    /// C++ ScudStormMissile ballistic flight residual counters.
    pub(super) scud_storm_missile_flight_reg:
        crate::game_logic::host_scud_storm_missile_flight::HostScudStormMissileFlightRegistry,
    pub(super) mine_manual_detonations: u32,
    /// Host America Microwave Tank (DISABLED_SUBDUED on structures).
    /// Fail-closed: not full subdual accumulate/heal / laser stream / emitter field.
    pub(super) microwaves: crate::game_logic::host_microwave::HostMicrowaveRegistry,
}

impl WarheadModules {
    pub(super) fn clear_flights(&mut self) {
        self.spectre_gunship_deployment_reg.clear();
        self.smart_bomb_target_homing_reg.clear();
        self.ocl_special_power_reg.clear();
        self.debris_lod.clear();
        self.ocl_fire_weapon_attack_reg.clear();
        self.fuel_air_gas_reg.clear();
        self.neutron_missile_update_reg.clear();
        self.scud_storm_missile_flight_reg.clear();
    }
}

/// Explosive and incendiary weapon effects, including chained detonations.
pub(crate) struct BombAndFireEffects {
    /// Host GLA Hijack / ConvertToCarBomb.
    /// Fail-closed: not full HijackerUpdate hide-in-vehicle / WeaponSet chooser matrix.
    pub(super) car_bomb: crate::game_logic::host_car_bomb::HostCarBombRegistry,
    /// Host China Nuclear Tanks (death blast + speed + radiation).
    /// Fail-closed: not full FireWeaponWhenDead exclusive / locomotor visual matrix.
    pub(super) nuclear_tanks: crate::game_logic::host_nuclear_tanks::HostNuclearTanksRegistry,
    /// Host GLA Rebel BoobyTrap (plant + capture/death detonate).
    /// Fail-closed: not full StickyBombUpdate SpecialObject / MaxSpecialObjects matrix.
    pub(super) booby_trap: generals_sim::combat::booby_trap::BoobyTrapRegistry,
    /// Synchronous per-target sticky bomb guard; never serialized as gameplay state.
    pub(super) sticky_bomb_detonations_in_progress: std::collections::HashSet<u32>,
    /// Host China Helix NapalmBomb special ability (blast + FirestormSmall).
    /// Fail-closed: not full SpecialObject NapalmBomb fall / expand animation.
    pub(crate) helix_napalm: crate::game_logic::host_helix_napalm::HostHelixNapalmRegistry,
    #[cfg(feature = "game_client")]
    pub(crate) firestorm_particles: game_client::effects::particle_manager::FirestormParticleBindings,
    /// Host China FireWall / Firestorm (Dragon Tank line of fire zones).
    /// FireWallSegment OCL spawn + InchForwardLocomotor crawl residual closed.
    pub(crate) fire_walls: crate::game_logic::host_firewall::HostFireWallRegistry,
    /// Host China Inferno Cannon residual fire zones (FireFieldSmall DoT).
    /// Fail-closed: not full InfernoTankShell projectile / OCL_FireFieldSmall object spawn.
    pub(crate) inferno_fire_zones:
        crate::game_logic::host_inferno_cannon::HostInfernoFireZoneRegistry,
    /// Host America Aurora dive bomb (delayed FuelAir / AuroraBomb area damage).
    /// FuelAir CreateObjectDie gas SpecialObject residual closed.
    pub(crate) aurora_bombs: crate::game_logic::host_aurora_bomb::HostAuroraBombRegistry,
}

impl BombAndFireEffects {
    pub(super) fn clear_explosives(&mut self) {
        self.nuclear_tanks.clear();
        self.booby_trap.clear();
        self.sticky_bomb_detonations_in_progress.clear();
        self.helix_napalm.clear();
        #[cfg(feature = "game_client")]
        { self.firestorm_particles = Default::default(); }
        self.fire_walls.clear();
        self.inferno_fire_zones.clear();
        self.aurora_bombs.clear();
    }
}

/// Creation and cleanup of radiation and poison fields.
pub(super) struct ContaminationWeapons {
    /// Synthetic blast and poison state used by residual combat fixtures.
    #[cfg(test)]
    pub(super) scud_poison_zones: crate::game_logic::host_scud_launcher::HostScudPoisonRegistry,
    /// Host Nuke Cannon primary (area + medium radiation).
    pub(super) nuke_cannon_registry: crate::game_logic::host_nuke_cannon::HostNukeCannonRegistry,
    /// Host residual: GLA Toxin Tractor stream/spray/death poison fields.
    pub(super) toxin_tractor: crate::game_logic::host_toxin_tractor::HostToxinTractorRegistry,
    /// Honesty: CleanupStreamProjectile spawned residual.
    pub(super) cleanup_stream_missiles_spawned: u32,
}

impl Default for ContaminationWeapons {
    fn default() -> Self {
        Self {
            #[cfg(test)]
            scud_poison_zones: crate::game_logic::host_scud_launcher::HostScudPoisonRegistry::new(),
            nuke_cannon_registry: crate::game_logic::host_nuke_cannon::HostNukeCannonRegistry::new(
            ),
            toxin_tractor: crate::game_logic::host_toxin_tractor::HostToxinTractorRegistry::new(),
            cleanup_stream_missiles_spawned: 0,
        }
    }
}

/// Active beam and stream weapons and pending coordinated fire.
pub(crate) struct WeaponFire {
    /// Weapon.ini LaserName residual beams (combat fire → presentation freeze).
    pub(super) weapon_lasers: Vec<crate::game_logic::host_weapon_laser::WeaponLaserBeam>,
    /// C++ ProjectileStreamUpdate residual registry.
    pub(crate) projectile_streams:
        generals_sim::combat::projectile_stream::ProjectileStreamRegistry,
    /// Pending AssistingClipSize residual clips (DelayBetweenShots cadence).
    pub(super) pending_patriot_assists:
        Vec<crate::game_logic::host_base_defense::PendingPatriotAssist>,
}

impl Default for WeaponFire {
    fn default() -> Self {
        Self {
            weapon_lasers: Vec::new(),
            projectile_streams:
                generals_sim::combat::projectile_stream::ProjectileStreamRegistry::new(),
            pending_patriot_assists: Vec::new(),
        }
    }
}
