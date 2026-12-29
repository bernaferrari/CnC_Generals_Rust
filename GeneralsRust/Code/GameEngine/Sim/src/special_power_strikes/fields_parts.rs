#[derive(Debug, Clone, PartialEq)]
pub struct BeamPulses {
    /// Next absolute frame at which beam damage pulses apply.
    pub next_tick_frame: u32,
    /// Pulses applied so far (retail TotalDamagePulses cap residual).
    pub pulses_made: u32,
    /// Total residual beam damage applied across all pulses.
    pub total_damage_applied: f32,
    /// Number of distinct damage applications (object×pulse).
    pub damage_applications: u32,
    /// Objects destroyed by this residual beam field.
    pub objects_destroyed: u32,
    /// Last residual SwathOfDeath epicenter used for a damage pulse.
    pub last_swath_position: Vec3,
    /// Max |swath offset| seen this beam (honesty for SwathOfDeath residual).
    pub max_swath_offset: f32,
    /// Honesty: number of pulses that used a non-zero swath offset.
    pub swath_applications: u32,
    /// Honesty: doShroudReveal residual applications (RevealRange).
    pub reveal_applications: u32,
    /// Honesty: GroundHitFX residual applications (matches scorch cadence).
    pub ground_hit_fx_applications: u32,
    /// Honesty: last residual damage radius used (WidthGrow × retail 44.2).
    pub last_damage_radius: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BeamScorch {
    /// Next absolute frame for TotalScorchMarks residual (GroundHitFX + reveal).
    pub next_scorch_frame: u32,
    /// Scorch marks applied so far (retail TotalScorchMarks cap residual).
    pub scorch_marks_made: u32,
    /// Last residual scorch epicenter (swath position at scorch).
    pub last_scorch_position: Vec3,
    /// Honesty: last residual scorch radius.
    pub last_scorch_radius: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BeamWidth {
    /// Honesty: peak width scalar reached this beam (WidthGrow residual).
    pub peak_width_scalar: f32,
    /// Honesty: last sampled width scalar (grow/hold/decay residual).
    pub last_width_scalar: f32,
    /// Honesty: lowest width scalar observed during decay phase (starts 1.0).
    pub trough_width_scalar: f32,
    /// Honesty: frames sampled while in WidthGrow decay (after TotalFiringTime).
    pub decay_samples: u32,
    /// Honesty: peak OuterBeamWidth × width_scalar draw width (visual residual).
    pub peak_outer_beam_draw_width: f32,
    /// Honesty: last OuterBeamWidth × width_scalar draw width.
    pub last_outer_beam_draw_width: f32,
    /// Honesty: peak retail getCurrentLaserRadius (OuterBeamWidth×0.5×scalar).
    pub peak_retail_laser_radius: f32,
    /// Honesty: last retail getCurrentLaserRadius residual.
    pub last_retail_laser_radius: f32,
    /// Honesty: peak retail damage radius formula (laser radius × DamageRadiusScalar).
    pub peak_retail_damage_radius: f32,
    /// Honesty: last retail damage radius formula residual.
    pub last_retail_damage_radius: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BeamSteering {
    /// Manual beam driving residual (`setSpecialPowerOverridableDestination`).
    ///
    /// When true, epicenter follows [`current_target_position`] toward
    /// [`override_destination`] instead of SwathOfDeath S-curve. Retail human
    /// fire (`!COMMAND_FIRED_BY_SCRIPT`) starts in this mode so the beam holds
    /// the click. Script/AI residual and direct `spawn_beam_field` stay swath
    /// until an override is applied.
    pub manual_target_mode: bool,
    /// Player-requested beam destination residual.
    pub override_destination: Vec3,
    /// Canonical live beam target for swath, manual and scripted modes.
    pub current_target_position: Vec3,
    /// Last override click frame (double-click fast-drive residual).
    pub last_driving_click_frame: u32,
    /// Second-last override click frame.
    pub second_last_driving_click_frame: u32,
    /// Last frame the common steering/grounding phase ran. Serialized so restore
    /// cannot replay a completed frame or take a second scripted waypoint link.
    pub last_drive_update_frame: u32,
    /// Honesty: sum of configured path steps before the terrain snap.
    pub manual_drive_distance_total: f32,
    /// Honesty: number of advance steps that moved the beam.
    pub manual_drive_applications: u32,
    /// Honesty: advance steps that used ManualFastDrivingSpeed.
    pub fast_drive_applications: u32,
    /// C++ `m_scriptedWaypointMode` — leftover chain drive, not SwathOfDeath.
    pub scripted_waypoint_mode: bool,
    /// C++ `m_nextDestWaypointID` (leftover terrain waypoint id).
    pub next_dest_waypoint_id: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BeamEmitters {
    /// Honesty: outer-node particle systems created at STATUS_FIRING residual
    /// (retail OuterEffectNumBones × Intense flare).
    pub outer_node_systems_created: u32,
    /// Honesty: connector lasers created at STATUS_FIRING residual
    /// (retail OuterEffectNumBones × Intense connector laser).
    pub connector_lasers_created: u32,
    /// Honesty: laser-base flare systems created (STATUS_FIRING Intense).
    pub laser_base_flare_created: u32,
    /// Honesty: ground-to-orbit orbital laser residual created at STATUS_FIRING.
    pub ground_to_orbit_laser_created: u32,
    /// Honesty: connector flare residual applications (ALMOST_READY+).
    pub connector_flare_created: u32,
    /// Honesty: outer-node bone layout residual positions computed.
    pub outer_node_bone_layout_applications: u32,
    /// Honesty: last outer-node bone residual position (FX01).
    pub last_outer_node_bone_position: Vec3,
    /// Honesty: connector bone residual position applications.
    pub connector_bone_layout_applications: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BeamCycle {
    /// Live intensity-schedule status residual (FIRING → POSTFIRE → PACKING).
    pub status: ParticleUplinkStatus,
    /// Outer-node intensity residual for current status (Light/Medium/Intense).
    pub outer_intensity: ParticleIntensity,
    /// Connector laser intensity residual for current status.
    pub connector_intensity: ParticleIntensity,
    /// Laser-base flare intensity residual for current status.
    pub laser_base_intensity: ParticleIntensity,
    /// Honesty: BeamLaunchFX residual applications (STATUS_FIRING refresh).
    pub beam_launch_fx_applications: u32,
    /// Next absolute frame for BeamLaunchFX residual refresh.
    pub next_launch_fx_frame: u32,
    /// Honesty: times status transitioned into POSTFIRE residual.
    pub postfire_applications: u32,
    /// Honesty: times status transitioned into PACKING residual.
    pub packing_applications: u32,
    /// Honesty: intensity schedule status transitions observed this beam.
    pub intensity_transitions: u32,
    /// C++ `m_startDecayFrame`. 0 means spawn + TotalFiringTime (legacy snapshot).
    pub start_decay_frame: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BeamOptics {
    /// Honesty: orbital laser W3DLaserDraw param residual armed at STATUS_FIRING.
    pub orbital_laser_draw_params_armed: u32,
    /// Honesty: intense connector OuterBeamWidth residual armed at STATUS_FIRING.
    pub connector_outer_beam_width_armed: u32,
    /// Honesty: multi-beam NumBeams residual armed at STATUS_FIRING (retail 12).
    pub num_beams_armed: u32,
    /// Honesty: TilingScalar residual armed at STATUS_FIRING.
    pub tiling_scalar_armed: u32,
    /// Honesty: last ScrollRate UV offset residual (toward muzzle negative).
    pub last_scroll_uv: f32,
    /// Honesty: peak |ScrollRate UV| residual observed this beam.
    pub peak_abs_scroll_uv: f32,
    /// Honesty: multi-beam scroll samples taken (update_width_and_scroll residual).
    pub scroll_uv_samples: u32,
    /// Honesty: OrbitalLaser KindOf IMMOBILE residual armed.
    pub orbital_kindof_immobile_armed: u32,
    /// Honesty: W3DLaserDraw Segments residual armed (default 1).
    pub orbital_segments_armed: u32,
    /// Honesty: W3DLaserDraw ArcHeight residual armed (default 0).
    pub orbital_arc_height_armed: u32,
    /// Honesty: connector KindOf IMMOBILE residual armed.
    pub connector_kindof_immobile_armed: u32,
    /// Honesty: connector W3DLaserDraw Segments residual armed (default 1).
    pub connector_segments_armed: u32,
    /// Honesty: connector MaxIntensity/FadeLifetime residual defaults armed.
    pub connector_max_intensity_fade_armed: u32,
    /// Honesty: connector Tile=No residual armed.
    pub connector_tile_no_armed: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BeamEdges {
    /// Honesty: multi-beam soft-edge residual samples (width/alpha lerp).
    pub soft_edge_samples: u32,
    /// Honesty: peak soft-edge outer cylinder width residual.
    pub peak_soft_edge_outer_width: f32,
    /// Honesty: last soft-edge outer cylinder width residual.
    pub last_soft_edge_outer_width: f32,
    /// Honesty: last soft-edge outer alpha residual.
    pub last_soft_edge_outer_alpha: f32,
    /// Honesty: last soft-edge tile-factor residual (unit-length outer cylinder).
    pub last_soft_edge_tile_factor: f32,
    /// Honesty: soft-edge color residual armed (Inner/Outer color constants).
    pub soft_edge_color_armed: u32,
    /// Honesty: soft-edge RGB innerAlpha premultiply residual samples.
    pub soft_edge_premul_samples: u32,
    /// Honesty: last soft-edge premul outer red residual.
    pub last_soft_edge_premul_outer_r: f32,
    /// Honesty: connector soft-edge RGB innerAlpha premul residual samples.
    pub connector_soft_edge_premul_samples: u32,
    /// Honesty: last intense connector soft-edge premul outer red residual.
    pub last_connector_soft_edge_premul_outer_r: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BeamConnectors {
    /// Honesty: intense connector soft-edge residual armed at STATUS_FIRING.
    pub connector_soft_edge_armed: u32,
    /// Honesty: peak intense connector soft-edge outer width residual.
    pub peak_connector_soft_edge_outer_width: f32,
    /// Honesty: connector laser segments residual (outer-node → connector).
    pub connector_laser_segments_created: u32,
    /// Honesty: last connector laser segment start residual (outer node 0).
    pub last_connector_segment_start: Vec3,
    /// Honesty: last connector laser segment end residual (connector bone).
    pub last_connector_segment_end: Vec3,
    /// Honesty: medium connector soft-edge residual armed (POSTFIRE Medium intensity).
    pub medium_connector_soft_edge_armed: u32,
    /// Honesty: peak medium connector soft-edge outer width residual.
    pub peak_medium_connector_soft_edge_outer_width: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BeamSight {
    /// Honesty: OrbitalLaser VisionRange / ShroudClearing residual armed.
    pub orbital_vision_shroud_armed: u32,
    /// Honesty: last VisionRange residual sample.
    pub last_orbital_vision_range: f32,
    /// Honesty: last ShroudClearingRange residual sample.
    pub last_orbital_shroud_clearing_range: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BeamGrowth {
    /// Honesty: LaserUpdate initLaser residual applications (ground-to-orbit + orbit-to-target).
    pub init_applications: u32,
    /// Honesty: LaserUpdate m_dirty residual after init/update.
    pub dirty: bool,
    /// Honesty: LaserUpdate sizeDeltaFrames residual (WidthGrow frames at init).
    pub growth_frames: u32,
    /// Honesty: LaserUpdate m_currentWidthScalar residual sample.
    pub current_width_scalar: f32,
    /// Honesty: LaserUpdate widening residual active.
    pub widening: bool,
    /// Honesty: LaserUpdate decaying residual active (POSTFIRE setDecayFrames).
    pub decaying: bool,
    /// Honesty: last LaserUpdate start residual (orbit-to-target start = target+500).
    pub last_laser_update_start: Vec3,
    /// Honesty: last LaserUpdate end residual (orbit-to-target end = target).
    pub last_laser_update_end: Vec3,
    /// Honesty: last LaserUpdate drawable midpoint residual.
    pub last_laser_update_drawable_mid: Vec3,
    /// Honesty: last LaserUpdate getCurrentLaserRadius residual.
    pub last_laser_update_radius: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BeamCues {
    /// Honesty: GroundAnnihilationSoundLoop residual applications (STATUS_FIRING).
    pub ground_annihilation_audio_applications: u32,
    /// Honesty: FiringToPackSoundLoop residual applications (STATUS_FIRING).
    pub firing_to_pack_audio_applications: u32,
    /// Honesty: full PUC sound residual pack armed at beam spawn (names + FX).
    pub sound_residual_pack_armed: u32,
    /// Honesty: ScorchMarkScalar residual pack armed (scorch radius formula).
    pub scorch_scalar_pack_armed: u32,
    /// Honesty: OuterNodes Light/Medium/Intense + LaserBase + connector name pack
    /// armed at STATUS_FIRING residual (FactionBuilding.ini particle systems).
    pub outer_node_flare_pack_armed: u32,
    /// Honesty: PUC SlowDeath / InstantDeath residual pack armed (building death
    /// design params; fail-closed vs live SlowDeathBehavior Object die).
    pub death_pack_armed: u32,
}
