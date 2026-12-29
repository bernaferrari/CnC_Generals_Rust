//! Radiation, toxin, neutron, Spectre orbit, Particle beam, and remnant field records.
use super::types::*;
use super::*;
/// C++ `SpecialPowerModule::createViewObject` residual (range 250 / 30-40s).
#[derive(Debug, Clone, PartialEq)]
pub struct HostViewObjectReveal {
    pub source_object: ObjectId,
    pub player_id: u32,
    pub position: Vec3,
    pub range: f32,
    pub spawn_frame: u32,
    pub expires_frame: u32,
    pub object_id: Option<ObjectId>,
    pub fow_reveal_ok: bool,
}

impl HostViewObjectReveal {
    pub fn duration_frames(&self) -> u32 {
        self.expires_frame.saturating_sub(self.spawn_frame)
    }
}

/// Residual radiation field spawned by NuclearMissile impact
/// (`OCL_NukeRadiationField` / `NukeRadiationFieldWeapon` residual).
/// Epicenter metadata for a NeutronMissileSlowDeath residual field.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HostNeutronSlowDeathMeta {
    pub id: u32,
    pub source_object: ObjectId,
    pub source_team: Team,
    pub position: Vec3,
    pub parent_strike_id: u32,
    pub scorch_size: f32,
    pub fx_list: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HostRadiationField {
    pub id: u32,
    pub source_object: ObjectId,
    pub source_team: Team,
    /// Host GameLogic ObjectId for NukeRadiationFieldWeapon residual.
    pub object_id: Option<ObjectId>,
    pub position: Vec3,
    pub spawn_frame: u32,
    pub expires_frame: u32,
    /// Next absolute frame at which radiation damage ticks apply.
    pub next_tick_frame: u32,
    /// Total residual radiation damage applied across all ticks.
    pub total_damage_applied: f32,
    /// Number of distinct damage applications (object×tick).
    pub damage_applications: u32,
    /// Objects destroyed by this residual field.
    pub objects_destroyed: u32,
    /// Parent NuclearMissile strike id (0 if spawned without a strike).
    pub parent_strike_id: u32,
    /// Honesty: radiation residual pack armed (SuspendFX / FireFX / OCL).
    #[serde(default)]
    pub radiation_residual_pack_armed: u32,
    /// Honesty: SuspendFXDelay residual applications.
    #[serde(default)]
    pub radiation_suspend_fx_applications: u32,
    /// Honesty: FireFX residual applications.
    #[serde(default)]
    pub radiation_fire_fx_applications: u32,
}

impl HostRadiationField {
    pub fn is_expired(&self, current_frame: u32) -> bool {
        current_frame >= self.expires_frame
    }

    pub fn is_due_tick(&self, current_frame: u32) -> bool {
        !self.is_expired(current_frame) && current_frame >= self.next_tick_frame
    }
}

/// Damage application plan for a single radiation victim this tick.
#[derive(Debug, Clone, Copy)]
pub struct HostRadiationDamageHit {
    pub target_id: ObjectId,
    pub damage: f32,
    pub field_id: u32,
}

/// Result of resolving one radiation field's damage tick.
#[derive(Debug, Clone)]
pub struct HostRadiationTickPlan {
    pub field_id: u32,
    pub source_object: ObjectId,
    pub source_team: Team,
    pub position: Vec3,
    pub hits: Vec<HostRadiationDamageHit>,
}

/// Residual toxin / anthrax / scud poison field spawned by AnthraxBomb or
/// ScudStorm impact (`OCL_PoisonFieldAnthraxBomb` / `OCL_PoisonFieldLarge` residual).
fn default_toxin_object_template() -> String {
    ANTHRAX_TOXIN_OBJECT_NAME.to_string()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HostToxinField {
    pub id: u32,
    pub source_object: ObjectId,
    pub source_team: Team,
    /// Host GameLogic ObjectId for poison field residual object.
    pub object_id: Option<ObjectId>,
    /// ThingFactory template residual (PoisonFieldAnthraxBomb / PoisonFieldLarge).
    #[serde(default = "default_toxin_object_template")]
    pub object_template: String,
    pub position: Vec3,
    pub spawn_frame: u32,
    pub expires_frame: u32,
    /// Next absolute frame at which toxin damage ticks apply.
    pub next_tick_frame: u32,
    /// Total residual toxin damage applied across all ticks.
    pub total_damage_applied: f32,
    /// Number of distinct damage applications (object×tick).
    pub damage_applications: u32,
    /// Objects destroyed by this residual field.
    pub objects_destroyed: u32,
    /// Parent strike id (0 if spawned without a strike).
    pub parent_strike_id: u32,
    /// Honesty: anthrax/scud poison residual pack armed (FireFX / DeathType / OCL).
    #[serde(default)]
    pub toxin_residual_pack_armed: u32,
    /// Honesty: poison FireFX residual applications.
    #[serde(default)]
    pub toxin_fire_fx_applications: u32,
    /// Honesty: DeathType / DamageType residual applications.
    #[serde(default)]
    pub toxin_damage_type_applications: u32,
    /// Damage per residual tick (Anthrax 40 / Scud LargePoison 15).
    #[serde(default = "default_toxin_damage_per_tick")]
    pub damage_per_tick: f32,
    /// Residual damage radius (Anthrax 300 / Scud LargePoison 140).
    #[serde(default = "default_toxin_radius")]
    pub radius: f32,
    /// Tick interval frames (Anthrax / LargePoison both 15 = 500 ms).
    #[serde(default = "default_toxin_tick_interval")]
    pub tick_interval_frames: u32,
}

fn default_toxin_damage_per_tick() -> f32 {
    ANTHRAX_TOXIN_DAMAGE_PER_TICK
}
fn default_toxin_radius() -> f32 {
    ANTHRAX_TOXIN_RADIUS
}
fn default_toxin_tick_interval() -> u32 {
    ANTHRAX_TOXIN_TICK_INTERVAL_FRAMES
}

impl HostToxinField {
    pub fn is_expired(&self, current_frame: u32) -> bool {
        current_frame >= self.expires_frame
    }

    pub fn is_due_tick(&self, current_frame: u32) -> bool {
        !self.is_expired(current_frame) && current_frame >= self.next_tick_frame
    }
}

/// Damage application plan for a single toxin victim this tick.
#[derive(Debug, Clone, Copy)]
pub struct HostToxinDamageHit {
    pub target_id: ObjectId,
    pub damage: f32,
    pub field_id: u32,
}

/// Result of resolving one toxin field's damage tick.
#[derive(Debug, Clone)]
pub struct HostToxinTickPlan {
    pub field_id: u32,
    pub source_object: ObjectId,
    pub source_team: Team,
    pub position: Vec3,
    pub hits: Vec<HostToxinDamageHit>,
    /// Weapon.ini DeathType residual (POISONED / BETA / GAMMA).
    pub death_type: HostDeathType,
}

/// Residual Spectre orbit field spawned when gunship reaches target
/// (`SpectreGunshipUpdate` GUNSHIP_STATUS_ORBITING / `SpectreHowitzerGun` residual).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HostSpectreOrbitField {
    pub id: u32,
    pub source_object: ObjectId,
    pub source_team: Team,
    pub position: Vec3,
    /// C++ `m_overrideTargetDestination`. Clamped to AttackAreaRadius-Reticle
    /// from `position` (`m_initialTargetPosition`). Override clicks never
    /// rewrite `position`.
    #[serde(default)]
    pub override_destination: Vec3,
    /// C++ `m_gattlingTargetPosition`. Howitzer fires here after StrafingIncrement wind.
    #[serde(default)]
    pub gattling_target_position: Vec3,
    /// C++ `m_positionToShootAt` (reticle / AI-wide acquire).
    #[serde(default)]
    pub position_to_shoot_at: Vec3,
    /// C++ `m_okToFireHowitzerCounter`. Increments on-target, resets while winding.
    #[serde(default)]
    pub ok_to_fire_howitzer_counter: u32,

    pub spawn_frame: u32,
    pub expires_frame: u32,
    /// Next absolute frame at which howitzer residual ticks apply.
    pub next_tick_frame: u32,
    /// Next absolute frame at which gattling strafe residual ticks apply.
    #[serde(default)]
    pub next_gattling_tick_frame: u32,
    /// Total residual orbit damage applied across all ticks.
    pub total_damage_applied: f32,
    /// Number of distinct damage applications (object×tick).
    pub damage_applications: u32,
    /// Objects destroyed by this residual field.
    pub objects_destroyed: u32,
    /// Parent SpectreGunship strike id (0 if spawned without a strike).
    pub parent_strike_id: u32,
    /// Honesty: howitzer residual ticks applied.
    #[serde(default)]
    pub howitzer_ticks: u32,
    /// Honesty: gattling residual ticks applied.
    #[serde(default)]
    pub gattling_ticks: u32,
    /// Consecutive gattling shots residual (ContinuousFire One/Two ramp).
    #[serde(default)]
    pub gattling_consecutive: u32,
    /// Consecutive howitzer shots residual (ContinuousFire One/Two ramp).
    #[serde(default)]
    pub howitzer_consecutive: u32,
    /// Current gattling continuous-fire level (0 base / 1 mean / 2 fast).
    /// Cleared to base on ContinuousFireCoast cool-down residual.
    #[serde(default)]
    pub gattling_fire_level: u8,
    /// Current howitzer continuous-fire level (0 base / 1 mean / 2 fast).
    /// Cleared to base on ContinuousFireCoast cool-down residual.
    #[serde(default)]
    pub howitzer_fire_level: u8,
    /// Absolute frame after which gattling ContinuousFireCoast cool-down applies.
    #[serde(default)]
    pub gattling_coast_until_frame: u32,
    /// Absolute frame after which howitzer ContinuousFireCoast cool-down applies.
    #[serde(default)]
    pub howitzer_coast_until_frame: u32,
    /// Honesty: gattling ContinuousFireCoast cool-down applications this orbit.
    #[serde(default)]
    pub gattling_coast_applications: u32,
    /// Honesty: howitzer ContinuousFireCoast cool-down applications this orbit.
    #[serde(default)]
    pub howitzer_coast_applications: u32,
    /// Honesty: VoiceRapidFire residual cues when entering FAST (gattling or howitzer).
    #[serde(default)]
    pub rapid_fire_voice_cues: u32,
    /// Honesty: MODELCONDITION_CONTINUOUS_FIRE_MEAN residual sets (FiringTracker::speedUp).
    #[serde(default)]
    pub model_condition_mean_sets: u32,
    /// Honesty: MODELCONDITION_CONTINUOUS_FIRE_FAST residual sets (FiringTracker::speedUp).
    #[serde(default)]
    pub model_condition_fast_sets: u32,
    /// Honesty: MODELCONDITION_CONTINUOUS_FIRE_SLOW residual sets (FiringTracker::coolDown).
    #[serde(default)]
    pub model_condition_slow_sets: u32,
    /// Honesty: SpectreHowitzerShell projectile residual spawns (not full Object).
    #[serde(default)]
    pub howitzer_shells_spawned: u32,
    /// Honesty: SpectreHowitzerGun FireFX residual applications.
    #[serde(default)]
    pub howitzer_shell_fire_fx: u32,
    /// Honesty: SpectreHowitzerShell ProjectileDetonationFX residual applications.
    #[serde(default)]
    pub howitzer_shell_detonation_fx: u32,
    /// Honesty: HeightDie InitialDelay residual applications (pad-safe loft).
    #[serde(default)]
    pub howitzer_shell_height_die_delays: u32,
    /// Honesty: FireSound residual applications (StrategyCenter_ArtilleryRound).
    #[serde(default)]
    pub howitzer_shell_fire_sounds: u32,
    /// Honesty: DumbProjectileBehavior residual applications (per shell).
    #[serde(default)]
    pub howitzer_shell_dumb_projectile_applications: u32,
    /// Honesty: PhysicsBehavior mass residual applications (Mass=1).
    #[serde(default)]
    pub howitzer_shell_physics_mass_applications: u32,
    /// Honesty: InstantDeath DETONATED path residual applications.
    #[serde(default)]
    pub howitzer_shell_death_detonated_applications: u32,
    /// Honesty: InstantDeath LASERED path residual applications (armed).
    #[serde(default)]
    pub howitzer_shell_death_lasered_applications: u32,
    /// Honesty: InstantDeath LASERED OCL residual applications (OCL_GenericMissileDisintegrate).
    #[serde(default)]
    pub howitzer_shell_death_lasered_ocl_applications: u32,
    /// Honesty: InstantDeath GENERIC residual applications (FX_GenericMissileDeath).
    #[serde(default)]
    pub howitzer_shell_death_generic_applications: u32,
    /// Honesty: KindOf / VisionRange / Armor residual applications.
    #[serde(default)]
    pub howitzer_shell_object_params_applications: u32,
    /// Honesty: TargetHeightIncludesStructures / InitialHealth / DisplayName residual.
    #[serde(default)]
    pub howitzer_shell_design_params_applications: u32,
    /// Honesty: HeightDie OnlyWhenMovingDown residual applications.
    #[serde(default)]
    pub howitzer_shell_only_moving_down_applications: u32,
    /// Honesty: W3D ModelDraw residual applications (`AVSpectreShell1`).
    #[serde(default)]
    pub howitzer_shell_model_draw_applications: u32,
    /// Honesty: Scale residual applications (0.6).
    #[serde(default)]
    pub howitzer_shell_scale_applications: u32,
    /// Honesty: Shadow residual applications (`SHADOW_DECAL`).
    #[serde(default)]
    pub howitzer_shell_shadow_applications: u32,
    /// Honesty: Geometry residual applications (Cylinder / IsSmall / major+height).
    #[serde(default)]
    pub howitzer_shell_geometry_applications: u32,
    /// Honesty: ActiveBody MaxHealth residual applications.
    #[serde(default)]
    pub howitzer_shell_max_health_applications: u32,
    /// Honesty: shell loft flight residual applications (pad-safe delay path).
    #[serde(default)]
    pub howitzer_shell_loft_flight_applications: u32,
    /// Honesty: last shell loft height residual sample.
    #[serde(default)]
    pub howitzer_shell_last_loft_height: f32,
    /// Honesty: shell loft height-die residual applications.
    #[serde(default)]
    pub howitzer_shell_loft_height_die_applications: u32,
    /// Honesty: SpectreHowitzerShellLocomotor template residual applications.
    #[serde(default)]
    pub howitzer_shell_locomotor_template_applications: u32,
    /// Honesty: Armor DamageFX=None residual applications.
    #[serde(default)]
    pub howitzer_shell_damage_fx_applications: u32,
    /// Honesty: SpectreHowitzerGun AcceptableAimDelta/AttackRange residual applications.
    #[serde(default)]
    pub howitzer_gun_aim_params_applications: u32,
    /// Honesty: SpectreHowitzerGun fire residual (Delay/DamageType/FireFX/Clip/GroupPriority) applications.
    #[serde(default)]
    pub howitzer_gun_fire_params_applications: u32,
    /// Honesty: SpectreHowitzerGun anti residual applications (AntiAir*/ProjectileObject/Coast).
    #[serde(default)]
    pub howitzer_gun_anti_params_applications: u32,
    /// Honesty: SpectreGattlingGun anti/fire residual applications.
    #[serde(default)]
    pub gattling_gun_params_applications: u32,
    /// Honesty: ContinuousFire WeaponBonus MEAN ROF residual applications
    /// (ticks that used RATE_OF_FIRE 200% interval residual).
    #[serde(default)]
    pub gattling_rof_mean_applications: u32,
    /// Honesty: ContinuousFire WeaponBonus FAST ROF residual applications
    /// (ticks that used RATE_OF_FIRE 300% interval residual).
    #[serde(default)]
    pub gattling_rof_fast_applications: u32,
    /// Live gunship world position for `isFairDistanceFromShip` (hq-2ulfq).
    /// `None` until the host binds a living gunship — acquire then fail-closes.
    #[serde(default)]
    pub gunship_position: Option<Vec3>,
}

impl HostSpectreOrbitField {
    pub fn is_expired(&self, current_frame: u32) -> bool {
        current_frame >= self.expires_frame
    }

    pub fn is_due_howitzer(&self, current_frame: u32) -> bool {
        !self.is_expired(current_frame) && current_frame >= self.next_tick_frame
    }

    pub fn is_due_gattling(&self, current_frame: u32) -> bool {
        !self.is_expired(current_frame) && current_frame >= self.next_gattling_tick_frame
    }

    pub fn is_due_tick(&self, current_frame: u32) -> bool {
        self.is_due_howitzer(current_frame) || self.is_due_gattling(current_frame)
    }

    /// C++ clamped reticle / howitzer aim (`m_overrideTargetDestination`).
    /// Falls back to the orbit epicenter when no override has been stored.
    pub fn override_aim(&self) -> Vec3 {
        if self.override_destination == Vec3::ZERO && self.position != Vec3::ZERO {
            self.position
        } else {
            self.override_destination
        }
    }

    /// C++ `setSpecialPowerOverridableDestination` + update clamp split
    /// (SpectreGunshipUpdate.cpp:268-283, 422-439).
    ///
    /// The click writes ONLY `m_overrideTargetDestination` (host
    /// `override_destination`); the update clamps it against the FIXED
    /// `m_initialTargetPosition` (host `position`) with
    /// `constraintRadius = AttackAreaRadius - TargetingReticleRadius`.
    /// The epicenter never moves, and the gattling / howitzer aim chain is
    /// NOT snapped — `m_positionToShootAt` re-evaluates on the howitzer-rate
    /// gate (.cpp:496) and `m_gattlingTargetPosition` walks there at
    /// StrafingIncrement (.cpp:609-623).
    pub fn apply_override_destination(&mut self, destination: Vec3) {
        self.override_destination = clamp_spectre_override_destination(
            self.position,
            destination,
            SPECTRE_ORBIT_RADIUS,
            SPECTRE_TARGETING_RETICLE_RADIUS,
        );
    }

    /// C++ lagged gattling / howitzer aim. Falls back to the orbit epicenter.
    pub fn gattling_aim(&self) -> Vec3 {
        if self.gattling_target_position == Vec3::ZERO && self.position != Vec3::ZERO {
            self.position
        } else {
            self.gattling_target_position
        }
    }

    /// C++ `m_positionToShootAt`. Falls back to the clamped reticle.
    pub fn shoot_at_aim(&self) -> Vec3 {
        if self.position_to_shoot_at == Vec3::ZERO && self.position != Vec3::ZERO {
            self.override_aim()
        } else {
            self.position_to_shoot_at
        }
    }

    /// C++ `m_okToFireHowitzerCounter > HowitzerFollowLag` (12f).
    pub fn howitzer_follow_ready(&self) -> bool {
        spectre_howitzer_follow_ready(self.ok_to_fire_howitzer_counter)
    }

    /// C++ howitzer-rate re-eval: `m_positionToShootAt = m_overrideTargetDestination`.
    pub fn refresh_position_to_shoot_at(&mut self) {
        self.position_to_shoot_at = self.override_aim();
    }

    /// C++ gattling wind: step toward shoot-at by StrafingIncrement, reset/inc lag.
    pub fn wind_gattling_aim(&mut self) {
        let (next, counter) = spectre_wind_gattling_aim(
            self.gattling_aim(),
            self.shoot_at_aim(),
            SPECTRE_STRAFING_INCREMENT,
            self.ok_to_fire_howitzer_counter,
        );
        self.gattling_target_position = next;
        self.ok_to_fire_howitzer_counter = counter;
    }
}

/// Deterministic residual RandomOffsetForHowitzer for howitzer tick index.
///
/// C++: random offset in [-RandomOffsetForHowitzer, +RandomOffsetForHowitzer] on
/// X/Y. Host residual: golden-ratio phase in ±offset (C++ X/Y → host X/Z).
pub fn spectre_howitzer_offset(tick_index: u32) -> Vec3 {
    if SPECTRE_HOWITZER_RANDOM_OFFSET <= 0.0 {
        return Vec3::ZERO;
    }
    let phase = (tick_index as f32 + 1.0) * 0.618_034;
    let ox = (phase.fract() * 2.0 - 1.0) * SPECTRE_HOWITZER_RANDOM_OFFSET;
    let oz = ((phase + 0.37).fract() * 2.0 - 1.0) * SPECTRE_HOWITZER_RANDOM_OFFSET;
    Vec3::new(ox, 0.0, oz)
}

/// Residual gattling ContinuousFire ROF interval frames for consecutive shots.
///
/// Retail: DelayBetweenShots 100 ms → 3 frames base; CONTINUOUS_FIRE_MEAN 200%
/// → floor(3/2)=1; CONTINUOUS_FIRE_FAST 300% → floor(3/3)=1.
/// Thresholds: ContinuousFireOne=1 / ContinuousFireTwo=2 (exclusive `>`).
pub fn spectre_gattling_interval_frames(consecutive_shots: u32) -> u32 {
    let mult = if consecutive_shots > SPECTRE_GATTLING_CONTINUOUS_FIRE_TWO {
        SPECTRE_GATTLING_FAST_ROF_MULT
    } else if consecutive_shots > SPECTRE_GATTLING_CONTINUOUS_FIRE_ONE {
        SPECTRE_GATTLING_MEAN_ROF_MULT
    } else {
        1.0
    };
    ((SPECTRE_GATTLING_TICK_INTERVAL_FRAMES as f32) / mult)
        .floor()
        .max(1.0) as u32
}

/// Effective orbit howitzer cadence — FIXED every 9 frames.
///
/// C++ truth (SpectreGunshipUpdate.cpp:493, 583): the fire gate is
/// `frame % HowitzerFiringRate(300 ms → 9f) < 1` and each shot calls
/// `createAndFireTempWeapon` — a FRESH temp weapon per shot. The
/// `SpectreHowitzerGun` template's ContinuousFire fields therefore NEVER
/// engage: there is no ROF ramp on the orbit howitzer. The MEAN (150% → 6f)
/// / FAST (200% → 4f) multipliers and the consecutive / level counters stay
/// as documented honesty residuals only (`SPECTRE_HOWITZER_*`).
pub fn spectre_howitzer_interval_frames(_consecutive_shots: u32) -> u32 {
    SPECTRE_ORBIT_TICK_INTERVAL_FRAMES
}

/// Which Spectre orbit residual stream produced this hit (transient plan tag).
///
/// C++: howitzer = the shell's 25-radius `SpectreHowitzerGun` EXPLOSION blast
/// (RadiusDamageAffects ALLIES ENEMIES NEUTRALS, aircraft exempt); gattling =
/// single-target `SpectreGattlingGun` acquire behind the full filter chain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostSpectreOrbitDamageStream {
    Howitzer,
    Gattling,
}

/// Damage application plan for a single Spectre orbit victim this tick.
#[derive(Debug, Clone, Copy)]
pub struct HostSpectreOrbitDamageHit {
    pub target_id: ObjectId,
    pub damage: f32,
    pub field_id: u32,
    pub stream: HostSpectreOrbitDamageStream,
}

/// Result of resolving one Spectre orbit field's damage tick.
#[derive(Debug, Clone)]
pub struct HostSpectreOrbitTickPlan {
    pub field_id: u32,
    pub source_object: ObjectId,
    pub source_team: Team,
    pub position: Vec3,
    pub hits: Vec<HostSpectreOrbitDamageHit>,
    /// C++ AI wide-acquire steer (SpectreGunshipUpdate.cpp:530-556): when the
    /// reticle had no valid target and the non-human wide search acquired one,
    /// `m_positionToShootAt` snaps to the acquired position so both streams
    /// track it. `None` for human-controlled ships and reticle picks.
    pub wide_acquire_position: Option<Vec3>,
}

include!("fields_parts.rs");

/// Residual Particle Uplink continuous beam field spawned when charge residual
/// completes (`ParticleUplinkCannonUpdate` STATUS_FIRING / TotalDamagePulses).
#[derive(Debug, Clone, PartialEq)]
pub struct HostParticleBeamField {
    pub id: u32,
    pub source_object: ObjectId,
    pub source_team: Team,
    /// Host GameLogic ObjectId for ParticleUplinkCannon_OrbitalLaser residual.
    pub object_id: Option<ObjectId>,
    /// Host GameLogic ObjectIds for Medium/Intense connector lasers residual.
    pub connector_object_ids: Vec<ObjectId>,
    /// Click / initial target epicenter residual (swath walks around this).
    pub position: Vec3,
    /// PUC building world position for SwathOfDeath axis (C++ `me->getPosition`).
    pub source_position: Vec3,
    /// True when [`source_position`] is the live cannon (not an unset default).
    pub source_axis_set: bool,
    pub spawn_frame: u32,
    pub expires_frame: u32,
    pub pulse: BeamPulses,
    /// Parent ParticleCannon strike id (0 if spawned without a strike).
    pub parent_strike_id: u32,
    /// Settings captured by the source ParticleUplinkCannonUpdate at queue
    /// time. The beam retains them after its source is destroyed.
    pub uplink_settings: ParticleUplinkSettings,
    pub scorch: BeamScorch,
    pub width: BeamWidth,
    pub drive: BeamSteering,
    pub emitters: BeamEmitters,
    pub cycle: BeamCycle,
    pub optics: BeamOptics,
    pub edges: BeamEdges,
    pub connectors: BeamConnectors,
    pub sight: BeamSight,
    pub laser: BeamGrowth,
    pub cues: BeamCues,
}

include!("fields_archive.rs");

fn default_trough_width_scalar() -> f32 {
    1.0
}

impl HostParticleBeamField {
    /// True when the orbital laser has finished the WidthGrow decay tail.
    ///
    /// Beam fields remain alive after TotalDamagePulses / TotalFiringTime so
    /// the decay shrink residual can still be sampled (retail LASERSTATUS_DECAYING).
    pub fn is_expired(&self, current_frame: u32) -> bool {
        current_frame >= self.expires_frame
    }

    /// C++ `m_startDecayFrame` (0 on legacy snapshots → spawn + TotalFiringTime).
    pub fn live_decay_start_frame(&self) -> u32 {
        if self.cycle.start_decay_frame == 0 {
            particle_decay_start_frame(self.spawn_frame)
        } else {
            self.cycle.start_decay_frame
        }
    }

    /// C++ abort (ParticleUplinkCannonUpdate.cpp:405-419): `m_startDecayFrame
    /// = now` on the attack clock, so the beam-clock visual decay starts at
    /// `orbitalDecayStart = now + beamTravelFrames` and the orbital laser dies
    /// at `orbitalDeathFrame = now + beamTravelFrames + widthGrowFrames`.
    /// The host `start_decay_frame` is the beam-clock decay start (C++
    /// `orbitalDecayStart`), so the attack-clock guard `m_startDecayFrame >
    /// now` becomes `decay_start > now + beamTravelFrames`.
    pub fn begin_abort_decay(&mut self, now: u32) {
        if self.live_decay_start_frame() > now.saturating_add(PARTICLE_BEAM_TRAVEL_FRAMES) {
            self.cycle.start_decay_frame = now.saturating_add(PARTICLE_BEAM_TRAVEL_FRAMES);
            self.expires_frame = now
                .saturating_add(PARTICLE_BEAM_TRAVEL_FRAMES)
                .saturating_add(PARTICLE_WIDTH_GROW_FRAMES);
        }
    }

    /// Width scalar for this beam, including an early owner-disable decay.
    /// C++ `LaserUpdate::setDecayFrames` starts that decay at scalar 1.0.
    pub fn width_scalar_at(&self, current_frame: u32) -> f32 {
        let decay_start = self.live_decay_start_frame();
        if current_frame < decay_start {
            return particle_width_scalar(self.spawn_frame, current_frame);
        }
        if self.is_expired(current_frame) {
            return 0.0;
        }
        laser_update_width_scalar_decay(
            current_frame.saturating_sub(decay_start),
            PARTICLE_WIDTH_GROW_FRAMES,
        )
    }

    /// True when a damage pulse residual is due.
    ///
    /// C++ ParticleUplinkCannonUpdate.cpp:477/622-667: the damage block is
    /// gated only by `orbitalBirthFrame <= now <= orbitalDeathFrame` — an
    /// owner-disable abort shortens the death frame but never suppresses the
    /// remaining pulses, which are re-timed against the shortened
    /// `orbitalDeathFrame`.
    pub fn is_due_tick(&self, current_frame: u32) -> bool {
        !self.is_expired(current_frame)
            && self.pulse.pulses_made < PARTICLE_BEAM_TOTAL_PULSES
            && current_frame >= self.pulse.next_tick_frame
    }

    /// True when a scorch mark residual is due (and marks remain).
    ///
    /// Scorch schedule is independent of damage-pulse cap; it runs for the
    /// beam orbital lifetime — including after an owner-disable abort, which
    /// only shortens `orbitalDeathFrame` — excluding the frame where the
    /// decaying beam is destroyed before the scorch effect block (C++
    /// update:460–477).
    pub fn is_due_scorch(&self, current_frame: u32) -> bool {
        self.scorch.scorch_marks_made < PARTICLE_TOTAL_SCORCH_MARKS
            && current_frame >= self.scorch.next_scorch_frame
            && current_frame < self.expires_frame
    }

    /// Update beam width and texture scroll at `current_frame`.
    pub fn update_width_and_scroll(&mut self, current_frame: u32) {
        let width_scalar = self.width_scalar_at(current_frame);
        self.width.last_width_scalar = width_scalar;
        if width_scalar > self.width.peak_width_scalar {
            self.width.peak_width_scalar = width_scalar;
        }
        // OuterBeamWidth × scalar draw + retail laser/damage formula residual.
        let draw_w = PARTICLE_ORBITAL_LASER_OUTER_BEAM_WIDTH * width_scalar;
        self.width.last_outer_beam_draw_width = draw_w;
        if draw_w > self.width.peak_outer_beam_draw_width {
            self.width.peak_outer_beam_draw_width = draw_w;
        }
        let laser_r = laser_update_current_radius(width_scalar);
        self.width.last_retail_laser_radius = laser_r;
        if laser_r > self.width.peak_retail_laser_radius {
            self.width.peak_retail_laser_radius = laser_r;
        }
        let retail_dmg = laser_r * PARTICLE_DAMAGE_RADIUS_SCALAR;
        self.width.last_retail_damage_radius = retail_dmg;
        if retail_dmg > self.width.peak_retail_damage_radius {
            self.width.peak_retail_damage_radius = retail_dmg;
        }
        // Multi-beam NumBeams + ScrollRate UV residual (W3DLaserDraw honesty).
        let scroll = particle_orbital_laser_scroll_uv(self.spawn_frame, current_frame);
        self.optics.last_scroll_uv = scroll;
        self.optics.scroll_uv_samples = self.optics.scroll_uv_samples.saturating_add(1);
        let abs_scroll = scroll.abs();
        if abs_scroll > self.optics.peak_abs_scroll_uv {
            self.optics.peak_abs_scroll_uv = abs_scroll;
        }
        // Multi-beam soft-edge width/alpha/tile residual (W3DLaserDraw cylinders).
        let outer_idx = PARTICLE_ORBITAL_LASER_NUM_BEAMS.saturating_sub(1);
        let edge_scale = particle_orbital_soft_edge_scale(outer_idx);
        let soft_base = PARTICLE_ORBITAL_LASER_INNER_BEAM_WIDTH
            + edge_scale
                * (PARTICLE_ORBITAL_LASER_OUTER_BEAM_WIDTH
                    - PARTICLE_ORBITAL_LASER_INNER_BEAM_WIDTH);
        let soft_w = soft_base * width_scalar;
        self.edges.last_soft_edge_outer_width = soft_w;
        if soft_w > self.edges.peak_soft_edge_outer_width {
            self.edges.peak_soft_edge_outer_width = soft_w;
        }
        self.edges.last_soft_edge_outer_alpha = particle_orbital_soft_edge_alpha(outer_idx);
        // Unit-length outer cylinder tile-factor residual (aspect × TilingScalar).
        self.edges.last_soft_edge_tile_factor =
            particle_orbital_soft_edge_tile_factor(1.0, soft_w.max(f32::EPSILON));
        self.edges.soft_edge_samples = self.edges.soft_edge_samples.saturating_add(1);
        // Soft-edge RGB innerAlpha premultiply residual (W3DLaserDraw channel delta).
        let (_pr, _pg, _pb, _) = particle_orbital_soft_edge_color_premul(0);
        let (or_p, _og_p, _ob_p, _) = particle_orbital_soft_edge_color_premul(outer_idx);
        self.edges.last_soft_edge_premul_outer_r = or_p;
        self.edges.soft_edge_premul_samples = self.edges.soft_edge_premul_samples.saturating_add(1);
        // Intense connector soft-edge RGB premul residual (W3DLaserDraw channel delta).
        let conn_idx = PARTICLE_CONNECTOR_INTENSE_NUM_BEAMS.saturating_sub(1);
        let (cr_p, _cg_p, _cb_p, _) = particle_connector_intense_soft_edge_color_premul(conn_idx);
        self.edges.last_connector_soft_edge_premul_outer_r = cr_p;
        self.edges.connector_soft_edge_premul_samples =
            self.edges.connector_soft_edge_premul_samples.saturating_add(1);
        // LaserUpdate client residual: currentWidthScalar widen/decay samples.
        // Retail createOrbitToTargetLaser(sizeDelta = WidthGrow) then setDecayFrames
        // at POSTFIRE. Host residual mirrors the same scalar schedule.
        let elapsed = current_frame.saturating_sub(self.spawn_frame);
        let decay_start = self.live_decay_start_frame();
        if current_frame >= decay_start {
            let decay_elapsed = current_frame.saturating_sub(decay_start);
            self.laser.current_width_scalar =
                laser_update_width_scalar_decay(decay_elapsed, PARTICLE_WIDTH_GROW_FRAMES);
            self.laser.widening = false;
            self.laser.decaying = true;
        } else {
            self.laser.current_width_scalar =
                laser_update_width_scalar_widen(elapsed, PARTICLE_WIDTH_GROW_FRAMES);
            self.laser.widening = elapsed < PARTICLE_WIDTH_GROW_FRAMES;
            self.laser.decaying = false;
        }
        self.laser.dirty = true;
        self.laser.last_laser_update_radius =
            laser_update_current_radius(self.laser.current_width_scalar);
        if current_frame > decay_start && current_frame < self.expires_frame {
            self.width.decay_samples = self.width.decay_samples.saturating_add(1);
            if width_scalar < self.width.trough_width_scalar {
                self.width.trough_width_scalar = width_scalar;
            }
        }
    }

    /// The positioned/grounded target owned by this beam for the current frame.
    /// C++ positions once before laser, scorch, reveal, damage and remnant work.
    pub fn residual_epicenter(&self) -> Vec3 {
        self.drive.current_target_position
    }

    /// Stamp the live cannon position so SwathOfDeath rotates onto cannon→click.
    pub fn bind_source_axis(&mut self, building: Vec3) {
        self.source_position = building;
        self.source_axis_set = true;
    }
}

/// Damage application plan for a single Particle Uplink beam victim this pulse.
#[derive(Debug, Clone, Copy)]
pub struct HostParticleBeamDamageHit {
    pub target_id: ObjectId,
    pub damage: f32,
    pub field_id: u32,
}

/// Result of resolving one Particle Uplink beam field's damage pulse.
#[derive(Debug, Clone)]
pub struct HostParticleBeamTickPlan {
    pub field_id: u32,
    pub source_object: ObjectId,
    pub source_team: Team,
    pub position: Vec3,
    pub damage_type: crate::damage::CombatDamage,
    pub death_type: crate::damage::DeathOutcome,
    pub hits: Vec<HostParticleBeamDamageHit>,
    /// Residual WidthGrow damage radius used for this pulse.
    pub damage_radius: f32,
    /// Residual width scalar used for this pulse.
    pub width_scalar: f32,
}

/// Result of resolving one Particle Uplink scorch / reveal residual event.
#[derive(Debug, Clone)]
pub struct HostParticleScorchRevealEvent {
    pub field_id: u32,
    pub source_object: ObjectId,
    pub source_team: Team,
    pub position: Vec3,
    pub scorch_radius: f32,
    pub ground_hit_fx: Option<Box<str>>,
    pub reveal_range: f32,
    pub scorch_mark_index: u32,
}

/// Residual DamagePulseRemnant trail field (`ParticleUplinkCannonTrailRemnant`).
///
/// Retail: each beam damage pulse spawns an immortal remnant Object with
/// FireWeaponUpdate (PrimaryDamage 15 / radius 10 / DelayBetweenShots 250 ms)
/// and DeletionUpdate lifetime 4000 ms. Host residual is a compact field that
/// ticks residual PARTICLE_BEAM damage at the pulse epicenter (fail-closed vs
/// full ThingFactory Object / ImmortalBody / DeletionUpdate module stack).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HostParticleRemnantField {
    pub id: u32,
    pub source_object: ObjectId,
    pub source_team: Team,
    /// Host GameLogic ObjectId for ParticleUplinkCannonTrailRemnant residual.
    pub object_id: Option<ObjectId>,
    /// Pulse epicenter residual (swath position at spawn).
    pub position: Vec3,
    pub spawn_frame: u32,
    pub expires_frame: u32,
    /// Next absolute frame at which remnant damage ticks apply.
    pub next_tick_frame: u32,
    /// Total residual remnant damage applied across all ticks.
    pub total_damage_applied: f32,
    /// Number of distinct damage applications (object×tick).
    pub damage_applications: u32,
    /// Objects destroyed by this residual remnant field.
    pub objects_destroyed: u32,
    /// Parent ParticleCannon beam field id (0 if spawned without a beam).
    pub parent_beam_id: u32,
    /// Parent ParticleCannon strike id (0 if unknown).
    pub parent_strike_id: u32,
    /// Honesty: TrailRemnant KindOf / ImmortalBody residual applications.
    #[serde(default)]
    pub remnant_object_params_applications: u32,
    /// Honesty: TrailRemnant FireWeaponUpdate + DeletionUpdate residual applications.
    #[serde(default)]
    pub remnant_fire_deletion_applications: u32,
    /// Honesty: ImmortalBody health-floor residual applications.
    #[serde(default)]
    pub remnant_immortal_body_applications: u32,
}

impl HostParticleRemnantField {
    pub fn is_expired(&self, current_frame: u32) -> bool {
        current_frame >= self.expires_frame
    }

    pub fn is_due_tick(&self, current_frame: u32) -> bool {
        !self.is_expired(current_frame) && current_frame >= self.next_tick_frame
    }
}

/// Damage application plan for a single remnant trail victim this tick.
#[derive(Debug, Clone, Copy)]
pub struct HostParticleRemnantDamageHit {
    pub target_id: ObjectId,
    pub damage: f32,
    pub field_id: u32,
}

/// Result of resolving one remnant trail field's damage tick.
#[derive(Debug, Clone)]
pub struct HostParticleRemnantTickPlan {
    pub field_id: u32,
    pub source_object: ObjectId,
    pub source_team: Team,
    pub position: Vec3,
    pub hits: Vec<HostParticleRemnantDamageHit>,
}
