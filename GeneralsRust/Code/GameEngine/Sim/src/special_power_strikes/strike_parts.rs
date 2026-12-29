#[derive(Debug, Clone, PartialEq)]
pub struct StrikeResult {
    /// Honesty: Nuke radiation residual pack applications (on parent strike).
    pub nuke_radiation_residual_pack_applications: u32,
    /// Honesty: Anthrax toxin residual pack applications (on parent strike).
    pub anthrax_toxin_residual_pack_applications: u32,
    /// Total damage dealt across all hit objects at impact.
    pub total_damage_applied: f32,
    /// Number of enemy/neutral objects that received damage.
    pub objects_hit: u32,
    /// Number of objects destroyed by this strike.
    pub objects_destroyed: u32,
    /// Multi-strike residual: how many shells/bombs have already applied damage.
    /// One-shot kinds leave this at 0 and complete in a single wave.
    pub multi_strike_applied: u32,
    /// Formation indices already committed, independent of delivery order.
    pub committed_deliveries: Vec<u32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParticleCharge {
    /// ParticleCannon ready-countdown anchor: absolute frame the owning
    /// structure's special power becomes ready
    /// (C++ `m_specialPowerModule->isReady() ? now : getReadyFrame()`).
    /// Stamped by the host each frame before the intensity schedule advances;
    /// initialized to `impact_frame` at queue as a pre-stamp placeholder.
    /// Ignored for non-ParticleCannon kinds.
    pub ready_frame: u32,
    /// ParticleCannon intensity-schedule status residual (pre-fire countdown).
    /// Ignored for non-ParticleCannon kinds.
    pub status: ParticleUplinkStatus,
    /// Highest ParticleCannon status observed (honesty residual).
    pub status_peak: ParticleUplinkStatus,
    /// ParticleCannon intensity schedule transitions (pre-fire residual).
    pub intensity_transitions: u32,
    /// Honesty: CHARGING Light outer-node residual applications.
    pub charging_applications: u32,
    /// Honesty: PREPARING Medium outer-node + UNPACKING model-condition residual.
    pub preparing_applications: u32,
    /// Honesty: ALMOST_READY Medium connector residual applications.
    pub almost_ready_applications: u32,
    /// Honesty: READY_TO_FIRE laser-base Light residual applications.
    pub ready_applications: u32,
    /// Honesty: MODELCONDITION_UNPACKING residual sets (PREPARING).
    pub model_unpacking_sets: u32,
    /// Honesty: MODELCONDITION_DEPLOYED residual sets (ALMOST_READY/READY/FIRING).
    pub model_deployed_sets: u32,
    /// Honesty: MODELCONDITION_PACKING residual sets (PACKING).
    pub model_packing_sets: u32,
    /// Honesty: PoweringUpSoundLoop residual applications (STATUS_CHARGING).
    pub powerup_audio_applications: u32,
    /// Honesty: UnpackToIdleSoundLoop residual applications (STATUS_PREPARING).
    pub unpack_audio_applications: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ScudSalvo {
    /// ScudStorm PreAttack residual active (PER_CLIP first-missile window).
    pub pre_attack_active: bool,
    /// Honesty: PreAttack residual frames observed.
    pub pre_attack_frames: u32,
    /// Honesty: Chem FXBone goo residual systems (FXBone01..03).
    pub chem_fx_bones: u32,
    /// Honesty: FireFX residual applications (WeaponFX_ScudStormMissile).
    pub fire_fx_applications: u32,
    /// Honesty: detonation FX residual applications (ScudStormMissileDetonation).
    pub detonation_fx_applications: u32,
    /// Honesty: launch-bone residual (WeaponA shown during clip).
    pub launch_bone_applications: u32,
    /// Honesty: ScudStormMissile loft residual applications (MissileAIUpdate path).
    pub missile_loft_applications: u32,
    /// Honesty: IgnitionFX residual applications (FX_ScudStormIgnition).
    pub ignition_fx_applications: u32,
    /// Honesty: FireSound residual applications (ScudStormLaunch).
    pub launch_sound_applications: u32,
    /// Honesty: ProjectileExhaust residual applications (ScudMissileExhaust).
    pub exhaust_applications: u32,
    /// Honesty: HeightDieUpdate residual applications (TargetHeight 15 / InitialDelay).
    pub height_die_applications: u32,
    /// Honesty: SpecialPowerCompletionDie residual applications.
    pub special_power_completion_applications: u32,
    /// Honesty: Scud PreferredHeight spawn residual applications.
    pub spawn_height_applications: u32,
    /// Honesty: PreferredHeight spring residual applications (per missile wave).
    pub preferred_height_spring_applications: u32,
    /// Honesty: peak loft phase observed (Loft/Turn/Dive/HeightDie residual).
    pub loft_phase_peak: ScudMissileLoftPhase,
    /// Honesty: last sampled PreferredHeight spring height residual.
    pub last_spring_height: f32,
    /// Honesty: Scud ballistic flight residual samples (locomotor path).
    pub ballistic_flight_applications: u32,
    /// Honesty: OnlyWhenMovingDown residual applications.
    pub only_moving_down_applications: u32,
    /// Honesty: SnapToGroundOnDeath residual applications.
    pub snap_to_ground_applications: u32,
    /// Honesty: W3DModelDraw model residual applications (`UBScudStrm_M`).
    pub model_draw_applications: u32,
    /// Honesty: last ballistic flight distance traveled residual.
    pub last_flight_distance: f32,
    /// Honesty: peak ballistic flight distance residual.
    pub peak_flight_distance: f32,
    /// Honesty: last ballistic sample height residual (pre-snap).
    pub last_flight_height: f32,
    /// Honesty: ThrustRoll / ThrustWobble residual applications.
    pub thrust_wobble_applications: u32,
    /// Honesty: last thrust wobble residual sample.
    pub last_thrust_wobble: f32,
    /// Honesty: peak |thrust wobble| residual.
    pub peak_abs_thrust_wobble: f32,
    /// Honesty: Geometry residual applications (Cylinder / IsSmall / major+height / mass).
    pub geometry_applications: u32,
    /// Honesty: VisionRange / KindOf / Armor / TransportSlot residual applications.
    pub object_params_applications: u32,
    /// Honesty: MissileAIUpdate residual applications (TryToFollow/Fuel/DistTurning).
    pub missile_ai_applications: u32,
    /// Honesty: FireWeaponWhenDead death-weapon matrix residual applications.
    pub fire_weapon_when_dead_applications: u32,
    /// Honesty: InitialHealth / EditorSorting / OkToChangeModelColor residual applications.
    pub body_draw_params_applications: u32,
    /// Honesty: Locomotor Surfaces/Appearance/AllowAirborne/Braking residual applications.
    pub locomotor_appearance_applications: u32,
    /// Honesty: DestroyDie + Locomotor template name + Armor DamageFX residual applications.
    pub destroy_die_locomotor_name_applications: u32,
    /// Honesty: DeathWeapon FireOCL PoisonField residual applications.
    pub death_fire_ocl_applications: u32,
    /// Honesty: Locomotor SpeedDamaged/MinSpeed/MaxThrustAngle residual applications.
    pub locomotor_speed_table_applications: u32,
    /// Honesty: DeathWeapon Primary/Secondary damage table residual applications.
    pub death_damage_table_applications: u32,
    /// Honesty: ScudStormWeapon launch residual applications (Clip/Scatter/AutoReload).
    pub weapon_launch_applications: u32,
    /// Honesty: ScudStormWeapon special residual applications (unused Primary/Speed/PreAttackType).
    pub weapon_special_applications: u32,
    /// Honesty: MissileAIUpdate defaults residual applications.
    pub missile_ai_defaults_applications: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StrikePattern {
    /// Once-at-queue multi-strike OCL residual epicenters (Artillery/Carpet/Scud).
    ///
    /// Drawn via pure ADC at queue time so plan_due reuses the same offsets
    /// (retail once-at-create GameLogic stream residual). Empty for one-shot kinds.
    pub points: Vec<Vec3>,
    /// Once-at-queue absolute impact frames per multi-strike shell/bomb/missile.
    pub shell_frames: Vec<u32>,
    /// Honesty: once-at-queue OCL residual armed (1 when multi-strike plan stored).
    pub once_at_queue_armed: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CarpetBombRun {
    /// Honesty: CarpetBomb residual pack armed at queue (Wave 56).
    pub residual_pack_armed: u32,
    /// Honesty: AmericaJetB52 PreferredHeight residual applications.
    pub preferred_height_applications: u32,
    /// Honesty: DropDelay stagger residual applications.
    pub drop_delay_applications: u32,
    /// Honesty: DropVariance residual applications.
    pub drop_variance_applications: u32,
    /// Honesty: bomb-count / line-length residual applications.
    pub bomb_count_applications: u32,
    /// Honesty: FireFX FX_CarpetBomb residual applications (per bomb wave).
    pub fire_fx_applications: u32,
    /// Honesty: DeliveryDistance residual applications.
    pub delivery_distance_applications: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ArtillerySalvo {
    /// Honesty: ArtilleryBarrage residual pack armed at queue (Wave 56).
    pub residual_pack_armed: u32,
    /// Honesty: ChinaArtilleryCannon transport residual applications.
    pub cannon_transport_applications: u32,
    /// Honesty: FormationSize residual applications.
    pub formation_size_applications: u32,
    /// Honesty: DelayDeliveryMin/Max residual applications.
    pub delay_delivery_applications: u32,
    /// Honesty: WeaponErrorRadius residual applications.
    pub weapon_error_radius_applications: u32,
    /// Honesty: PreferredHeight residual applications.
    pub preferred_height_applications: u32,
    /// Honesty: shell detonation FireFX residual applications (per shell wave).
    pub fire_fx_applications: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CruiseFlight {
    /// Honesty: CruiseMissile residual pack armed at queue (Wave 56).
    pub residual_pack_armed: u32,
    /// Honesty: loft residual applications (SpecialSpeedTime / DistanceToTravel).
    pub loft_applications: u32,
    /// Honesty: HeightDie residual applications.
    pub height_die_applications: u32,
    /// Honesty: projectile object residual applications.
    pub projectile_applications: u32,
    /// Honesty: MOABDetonationWeapon residual applications.
    pub moab_weapon_applications: u32,
    /// Honesty: MOABFlameWeapon secondary residual applications.
    pub moab_flame_applications: u32,
    /// Honesty: MOAB FireFX residual applications.
    pub moab_fire_fx_applications: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StrikeSteering {
    /// C++ `initiateIntentToDoSpecialPower` `!COMMAND_FIRED_BY_SCRIPT`:
    /// human fire arms `m_manualTargetMode` so the beam holds the click
    /// instead of walking SwathOfDeath. Script-without-waypoint stays false.
    pub manual_beam_hold: bool,
    /// C++ `m_scriptedWaypointMode` — script waypoint fire drives the chain
    /// instead of SwathOfDeath. `manual_beam_hold` stays false.
    pub scripted_waypoint_mode: bool,
    /// C++ `m_nextDestWaypointID` after initiate first-link pick.
    pub next_dest_waypoint_id: u32,
    /// C++ `m_overrideTargetDestination` (first outgoing link, leftover Z-up
    /// converted to host Y-up).
    pub waypoint_override: Vec3,
}
